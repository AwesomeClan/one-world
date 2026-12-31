//! Shows the other player a moment late, so that late and lost packets don't
//! make them jerk.

use crate::car;
use crate::pace::Pace;
use crate::skeleton::{Bone, SIZE};
use crate::wire::{Film, Player};
use std::collections::VecDeque;

/// How much slower and faster than life they may go, so that nobody sees it. A
/// pose that is not there yet is worse than one that is a little old.
const SLOWER: f64 = 0.06;
const FASTER: f64 = 0.03;
/// How long to go on in the same direction when nothing new is there, in
/// millionths of a second.
const AHEAD: f64 = 100_000.0;
/// A game that loads something is quiet for a moment: they stand still in
/// their last pose until this is over.
const SILENT: f64 = 5_000_000.0;
/// Farther than this between two moments is a jump, not a walk.
const JUMP: f32 = 5.0;
/// The same in a car: 100 metres a second with some packets lost.
const CAR_JUMP: f32 = 30.0;
/// The same for the body in a cutscene.
const CUT: f32 = 1.0;

struct Shot {
    sent: f64,
    player: Player,
}

#[derive(Default)]
pub struct Playback {
    shots: VecDeque<Shot>,
    pace: Pace,
    /// Our time minus the time shown.
    behind: Option<f64>,
    last_now: f64,
    /// The moment of the friend that was shown last.
    shown: Option<f64>,
    /// Moments shown past the newest one.
    pub guessed: u32,
}

impl Playback {
    /// Moment `number` came in, by our clock at `now`.
    pub fn add(&mut self, now: u64, sent: u64, number: u32, player: Player) {
        let (now, sent) = (now as f64, sent as f64);
        self.pace.add(now, sent, number);
        let at = self.shots.partition_point(|s| s.sent < sent);
        if self.shots.get(at).is_none_or(|s| s.sent != sent) {
            self.shots.insert(at, Shot { sent, player });
        }
        // Without anyone looking, keep no more than is ever shown.
        while self.shots.len() > 64 {
            self.shots.pop_front();
        }
    }

    /// How late they are shown behind the fastest packets, in milliseconds.
    pub fn delay(&self) -> f64 {
        let fastest = self.pace.fastest();
        let both = self.behind.zip(fastest);
        both.map_or(0.0, |(b, fastest)| (b - fastest) / 1000.0)
    }

    /// Our time minus the moment that was shown last.
    pub fn behind(&self) -> Option<f64> {
        self.behind
    }

    pub fn shown(&self) -> Option<f64> {
        self.shown
    }

    /// The other player as they are to be shown now, `None` when they are gone.
    pub fn at(&mut self, now: u64) -> Option<Player> {
        let now = now as f64;
        let wanted = self.pace.wanted()?;
        let passed = (now - self.last_now).max(0.0);
        self.last_now = now;
        let behind = match self.behind {
            Some(b) if (wanted - b).abs() < 400_000.0 => {
                b + (wanted - b).clamp(-FASTER * passed, SLOWER * passed)
            }
            _ => wanted,
        };
        self.behind = Some(behind);
        let time = now - behind;
        self.shown = Some(time);

        let next = self.shots.partition_point(|s| s.sent <= time);
        // One before the moment shown, and one more to go on from.
        self.shots.drain(..next.saturating_sub(2));
        let next = next.min(2);
        let Some(after) = self.shots.get(next) else {
            let last = self.shots.back()?;
            if time - last.sent > SILENT && !crate::bars::friend_waits() {
                self.shots.clear();
                self.pace.clear();
                self.behind = None;
                self.shown = None;
                return None;
            }
            self.guessed += 1;
            let mut shown = last.player.clone();
            if let Some(before) = self.shots.len().checked_sub(2).map(|i| &self.shots[i])
                && !jumps(&before.player, &last.player)
            {
                let past = time - last.sent;
                let gap = last.sent - before.sent;
                let part = past.min(AHEAD) / gap;
                // The pose goes on a little and comes back: nobody freezes in
                // the middle of a step because of one late moment.
                let on = past.min(AHEAD - past).max(0.0) / gap;
                let (was, is) = (&before.player.body, &last.player.body);
                if was.slots == is.slots && was.pieces == is.pieces {
                    shown.body.pose.clone_from(&was.pose);
                    blend(&mut shown.body.pose, &is.pose, 1.0 + on.min(0.5) as f32);
                }
                for i in 0..3 {
                    let step = last.player.place[i] - before.player.place[i];
                    shown.place[i] += step * part as f32;
                }
                for thing in &mut shown.things {
                    let was = before
                        .player
                        .things
                        .iter()
                        .find(|t| (t.id, t.yours) == (thing.id, thing.yours));
                    if let Some(was) = was.filter(|w| flat(w.place, thing.place) < CAR_JUMP) {
                        for i in 0..3 {
                            thing.place[i] += (thing.place[i] - was.place[i]) * part as f32;
                        }
                    }
                }
                if let Some((was, is)) = before.player.car.zip(last.player.car)
                    && let Some(car) = shown.car.as_mut().filter(|_| was.id == is.id)
                {
                    for i in 0..3 {
                        car.place[i] += (is.place[i] - was.place[i]) * part as f32;
                    }
                }
            }
            return Some(shown);
        };
        let Some(before) = next.checked_sub(1).map(|i| &self.shots[i]) else {
            return Some(after.player.clone());
        };
        let part = (time - before.sent) / (after.sent - before.sent);
        Some(between(&before.player, &after.player, part as f32))
    }
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

fn jumps(a: &Player, b: &Player) -> bool {
    let most = if a.seat.is_some() { CAR_JUMP } else { JUMP };
    flat(a.place, b.place) > most
}

fn between(a: &Player, b: &Player, part: f32) -> Player {
    use std::f32::consts::{PI, TAU};
    // Then only the pose has to wait for the next moment: a car must not.
    let same = a.body.slots == b.body.slots && a.body.pieces == b.body.pieces;
    if jumps(a, b) || a.seat != b.seat || a.character != b.character {
        return Player {
            shot: shot_between(a.shot.as_ref(), b.shot.as_ref(), part),
            ..a.clone()
        };
    }
    let mut out = a.clone();
    out.shot = shot_between(a.shot.as_ref(), b.shot.as_ref(), part);
    for i in 0..3 {
        out.place[i] += (b.place[i] - a.place[i]) * part;
    }
    if let (Some(car), Some(to)) = (out.car.as_mut(), b.car)
        && car.id == to.id
        && flat(car.place, to.place) < CAR_JUMP
    {
        for i in 0..3 {
            car.place[i] += (to.place[i] - car.place[i]) * part;
        }
        car.turn = car::turn_between(car.turn, to.turn, part);
        if let (Some(parts), Some(to)) = (out.parts.as_mut(), &b.parts)
            && parts.slots == to.slots
        {
            blend(&mut parts.pose, &to.pose, part);
        }
    }
    if let (Some(towed), Some(to)) = (out.trailer.as_mut(), b.trailer)
        && towed.id == to.id
        && flat(towed.place, to.place) < CAR_JUMP
    {
        for i in 0..3 {
            towed.place[i] += (to.place[i] - towed.place[i]) * part;
        }
        towed.turn = car::turn_between(towed.turn, to.turn, part);
    }
    if let (Some(ride), Some(to)) = (out.ride.as_mut(), b.ride)
        && (ride.train, ride.carriage) == (to.train, to.carriage)
    {
        for i in 0..3 {
            ride.place[i] += (to.place[i] - ride.place[i]) * part;
        }
        ride.turn = car::turn_between(ride.turn, to.turn, part);
    }
    if let (Some(lean), Some(to)) = (out.lean.as_mut(), b.lean) {
        *lean = car::turn_between(*lean, to, part);
    }
    out.heading += ((b.heading - a.heading + PI).rem_euclid(TAU) - PI) * part;
    if same {
        blend(&mut out.body.pose, &b.body.pose, part);
    }
    for thing in &mut out.things {
        let to = b
            .things
            .iter()
            .find(|t| (t.id, t.yours) == (thing.id, thing.yours));
        if let Some(to) = to.filter(|t| flat(t.place, thing.place) < CAR_JUMP) {
            for i in 0..3 {
                thing.place[i] += (to.place[i] - thing.place[i]) * part;
            }
            thing.turn = car::turn_between(thing.turn, to.turn, part);
        }
    }
    out
}

fn shot_between(a: Option<&Film>, b: Option<&Film>, part: f32) -> Option<Film> {
    use std::f32::consts::{PI, TAU};
    let mut out = a?.clone();
    let Some(b) = b else { return Some(out) };
    let way = |from: f32, to: f32| (to - from + PI).rem_euclid(TAU) - PI;
    let turns = [0, 1, 2].map(|i| way(out.turn[i], b.turn[i]));
    let view = |f: &Film| (f.place, f.turn, f.wide);
    if !crate::hook::is_cut(view(&out), view(b)) {
        for (i, turn) in turns.into_iter().enumerate() {
            out.place[i] += (b.place[i] - out.place[i]) * part;
            out.turn[i] += turn * part;
        }
        out.wide += (b.wide - out.wide) * part;
    }
    if let (Some((own, at)), Some((next, to))) = (&mut out.plays, b.plays)
        && *own == next
    {
        *at += (to - *at) * part;
    }
    if let (Some(you), Some(to)) = (&mut out.you, &b.you)
        && flat(you.place, to.place) < CUT
        && you.body.slots == to.body.slots
        && you.body.pieces == to.body.pieces
    {
        for i in 0..3 {
            you.place[i] += (to.place[i] - you.place[i]) * part;
        }
        you.heading += way(you.heading, to.heading) * part;
        if let (Some(lean), Some(to)) = (you.lean.as_mut(), to.lean) {
            *lean = car::turn_between(*lean, to, part);
        }
        blend(&mut you.body.pose, &to.body.pose, part);
    }
    Some(out)
}

fn blend(pose: &mut [Bone], to: &[Bone], part: f32) {
    for (bone, to) in pose.iter_mut().zip(to) {
        *bone = bone_between(bone, to, part);
    }
}

fn bone_between(a: &Bone, b: &Bone, part: f32) -> Bone {
    let mut out = *a;
    // A turn and its negative are the same: take the short way.
    let same = (0..4).map(|i| a[i] * b[i]).sum::<f32>();
    let sign = if same < 0.0 { -1.0 } else { 1.0 };
    for i in 0..4 {
        out[i] += (b[i] * sign - a[i]) * part;
    }
    let size = (0..4)
        .map(|i| out[i] * out[i])
        .sum::<f32>()
        .sqrt()
        .max(1e-6);
    for v in &mut out[..4] {
        *v /= size;
    }
    for i in (4..7).chain(SIZE) {
        out[i] += (b[i] - a[i]) * part;
    }
    out
}
