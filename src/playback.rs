//! Shows the other player a moment late, so that late and lost packets don't
//! make them jerk.

use crate::car;
use crate::skeleton::{Bone, SIZE};
use crate::wire::{Film, Player};
use std::collections::VecDeque;

/// Arrivals looked at to learn how the connection behaves, about three seconds.
const WINDOW: usize = 90;
/// Millionths of a second.
const LEAST_DELAY: f64 = 40_000.0;
const MOST_DELAY: f64 = 250_000.0;
/// How long to go on in the same direction when nothing new is there.
const AHEAD: f64 = 100_000.0;
/// A game that loads something is quiet for a moment: they stand still in
/// their last pose until this is over.
const SILENT: f64 = 5_000_000.0;
/// Farther than this between two moments is a jump, not a walk.
const JUMP: f32 = 5.0;
/// The same in a car: 100 metres a second with some packets lost.
const CAR_JUMP: f32 = 30.0;
/// The same for the camera of a cutscene, and in radians: a cut, not a move.
const CUT: f32 = 1.0;
const CUT_TURN: f32 = 0.35;

struct Shot {
    sent: f64,
    player: Player,
}

#[derive(Default)]
pub struct Playback {
    shots: VecDeque<Shot>,
    /// Sent when, and how much later by our clock.
    arrivals: VecDeque<(f64, f64)>,
    /// Our time minus the time shown.
    behind: Option<f64>,
    last_now: f64,
    /// The moment of the friend that was shown last.
    shown: Option<f64>,
    /// Moments shown past the newest one.
    pub guessed: u32,
}

impl Playback {
    pub fn add(&mut self, now: u64, sent: u64, player: Player) {
        let (now, sent) = (now as f64, sent as f64);
        self.arrivals.push_back((sent, now - sent));
        if self.arrivals.len() > WINDOW {
            self.arrivals.pop_front();
        }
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
        let fastest = self
            .arrivals
            .iter()
            .map(|a| a.1)
            .fold(f64::INFINITY, f64::min);
        self.behind.map_or(0.0, |b| (b - fastest) / 1000.0)
    }

    pub fn shown(&self) -> Option<f64> {
        self.shown
    }

    fn wanted(&self) -> Option<f64> {
        let mut late: Vec<f64> = self.arrivals.iter().map(|a| a.1).collect();
        late.sort_by(f64::total_cmp);
        let fastest = *late.first()?;
        let slow = late[(late.len() - 1) * 95 / 100] - fastest;
        let (first, last) = self
            .arrivals
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x.0), b.max(x.0))
            });
        let between = (last - first) / (late.len().max(2) - 1) as f64;
        // Room for one lost moment.
        Some(fastest + (2.0 * between + slow).clamp(LEAST_DELAY, MOST_DELAY))
    }

    /// The other player as they are to be shown now, `None` when they are gone.
    pub fn at(&mut self, now: u64) -> Option<Player> {
        let now = now as f64;
        let wanted = self.wanted()?;
        let passed = (now - self.last_now).max(0.0);
        self.last_now = now;
        let behind = match self.behind {
            // Slightly slower or faster than life, so nobody sees it.
            Some(b) if (wanted - b).abs() < 400_000.0 => {
                b + (wanted - b).clamp(-0.05 * passed, 0.05 * passed)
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
            if time - last.sent > SILENT {
                self.shots.clear();
                self.arrivals.clear();
                self.behind = None;
                self.shown = None;
                return None;
            }
            self.guessed += 1;
            let mut shown = last.player.clone();
            if let Some(before) = self.shots.len().checked_sub(2).map(|i| &self.shots[i])
                && !jumps(&before.player, &last.player)
            {
                let part = (time - last.sent).min(AHEAD) / (last.sent - before.sent);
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
    if flat(out.place, b.place) < CUT && turns.iter().all(|t| t.abs() < CUT_TURN) {
        for (i, turn) in turns.into_iter().enumerate() {
            out.place[i] += (b.place[i] - out.place[i]) * part;
            out.turn[i] += turn * part;
        }
        out.wide += (b.wide - out.wide) * part;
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
