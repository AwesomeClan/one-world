//! Cars where they are now, and not where they were when their news went out.
//! What has wheels goes on much as it went: from its last news it is known how
//! fast it goes, how that changes and how it turns, and that holds for the
//! tenth of a second the news are old. What was guessed wrong fades.
//!
//! People turn on the spot, so for them this would only look nervous.

use crate::car::normal;
use crate::skeleton::apart;
use std::collections::HashMap;

/// Next to the mod this file turns it off: cars are shown as late as people.
const NOT: &str = "one-world-late-cars.txt";

/// So far they go on as they went, and then so much further, ever slower. All
/// in seconds.
const SURE: f64 = 0.1;
const MORE: f64 = 0.06;
/// Longer than this between two news and nothing is known about the speed.
const SILENT: f64 = 0.4;
/// Nobody tells about it any more.
const GONE: f64 = 3.0;
/// Nothing on wheels is faster, in metres a second: it was put elsewhere.
const JUMPS: f32 = 130.0;
/// Slower than this it stands, metres and radians a second.
const STANDS: [f32; 2] = [0.05, 0.02];
/// No tyre pulls or brakes like that, metres a second each second: a crash,
/// and it does not go on.
const CRASH: f32 = 25.0;
const SPINS: f32 = 6.0;
/// How much the newest speed, turn and change of speed count against what was
/// known before: with less it goes smoother, with more it follows sooner.
const NEW: f32 = 0.35;
const NEW_PULL: f32 = 0.2;
/// It nods and rolls to and fro: only so much of that goes on.
const NODS: f32 = 0.5;
/// What was guessed wrong fades in about this time, in seconds, and sooner
/// after a crash, but is jumped when it is more, in metres or radians.
const EASE: f32 = 0.25;
const EASE_CRASH: f32 = 0.08;
const EASES: [f32; 2] = [5.0, 0.8];
/// How much faster or slower than ours their clock may seem to go while it
/// becomes better known, and from where on it is another one, in seconds.
const DRIFTS: f64 = 0.005;
const OTHER: f64 = 0.1;

type Three = [f32; 3];
type Turn = [f32; 4];

/// Whose it is: the friend's own, or one of the street.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Whose {
    Friend,
    Street,
}

#[derive(Clone, Copy)]
struct State {
    sent: f64,
    place: Three,
    turn: Turn,
    /// Metres a second in the middle of the last `gap` seconds, how that
    /// changes, and radians a second.
    speed: Three,
    pulls: Three,
    spin: Three,
    gap: f32,
    crashed: bool,
}

struct Track {
    state: State,
    /// Shown last when, and what is left of what was guessed wrong.
    shown: f64,
    off: (Three, Three),
    ease: f32,
}

/// How well it went since the last look, for the log.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sums {
    /// News about cars that moved, and how far they were from what was guessed.
    pub news: u32,
    pub off: f32,
    pub most: f32,
    pub jumps: u32,
    /// How often moving ones were shown, and how old their news were then.
    pub shown: u32,
    pub old: f64,
}

#[derive(Default)]
pub struct Lead {
    pub sums: Sums,
    tracks: HashMap<(Whose, u32), Track>,
    /// How much their clock is ahead of ours, and when that was looked at.
    ahead: Option<(f64, f64)>,
}

fn long(v: Three) -> f32 {
    v.iter().map(|v| v * v).sum::<f32>().sqrt()
}

fn mix(a: Three, b: Three, how: impl Fn(f32, f32) -> f32) -> Three {
    [0, 1, 2].map(|i| how(a[i], b[i]))
}

fn times([ax, ay, az, aw]: Turn, [bx, by, bz, bw]: Turn) -> Turn {
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// The way from one turn to the other, as an axis as long as its angle.
fn way(a: Turn, b: Turn) -> Three {
    let [x, y, z, w] = times(b, [-a[0], -a[1], -a[2], a[3]]);
    let sign = if w < 0.0 { -1.0 } else { 1.0 };
    let half = long([x, y, z]);
    if half < 1e-6 {
        return [0.0; 3];
    }
    let angle = 2.0 * half.atan2(w * sign);
    [x, y, z].map(|v| v * sign * angle / half)
}

fn turned(turn: Turn, by: Three) -> Turn {
    let angle = long(by);
    if angle < 1e-6 {
        return turn;
    }
    let (sin, cos) = (angle / 2.0).sin_cos();
    let [x, y, z] = by.map(|v| v * sin / angle);
    normal(times([x, y, z, cos], turn)).unwrap_or(turn)
}

impl State {
    /// `None` when it was put elsewhere, or nothing was heard for too long.
    fn next(&self, sent: f64, place: Three, turn: Turn) -> Option<State> {
        let gap = (sent - self.sent) / 1e6;
        let speed = mix(place, self.place, |a, b| (a - b) / gap as f32);
        if gap > SILENT || long(speed) > JUMPS {
            return None;
        }
        let gap = gap as f32;
        let spin = way(self.turn, turn).map(|v| v / gap);
        let mut out = State {
            sent,
            place,
            turn,
            speed,
            pulls: [0.0; 3],
            spin: [0.0; 3],
            gap,
            crashed: false,
        };
        // Both speeds are from the middle of their gaps.
        let between = (gap + self.gap) / 2.0;
        let pulls = mix(speed, self.speed, |a, b| (a - b) / between);
        if long(speed) < STANDS[0] {
            out.speed = [0.0; 3];
            out.crashed = long(pulls) > CRASH;
        } else if self.gap > 0.0 {
            out.crashed = long(pulls) > CRASH;
            if !out.crashed {
                let expected = mix(self.speed, self.pulls, |v, a| v + a * between);
                out.speed = mix(expected, speed, |a, b| a + (b - a) * NEW);
                out.pulls = mix(self.pulls, pulls, |a, b| a + (b - a) * NEW_PULL);
            }
        }
        let fast = long(spin);
        if (STANDS[1]..SPINS).contains(&fast) {
            let spin = [spin[0] * NODS, spin[1] * NODS, spin[2]];
            out.spin = mix(self.spin, spin, |a, b| a + (b - a) * NEW);
        }
        Some(out)
    }

    /// Where it is so many seconds later.
    fn at(&self, time: f64) -> (Three, Turn) {
        let past = ((time - self.sent) / 1e6).max(-SURE);
        let past = match past - SURE {
            more if more > 0.0 => SURE + MORE * (1.0 - (-more / MORE).exp()),
            _ => past,
        } as f32;
        let goes = self.speed.map(|v| v * past);
        // Braking ends when it stands.
        let more = self
            .pulls
            .map(|v| v * (self.gap * past + past * past) / 2.0);
        let part = (long(goes) / long(more).max(1e-6)).min(1.0);
        let place = [0, 1, 2].map(|i| self.place[i] + goes[i] + more[i] * part);
        (place, turned(self.turn, self.spin.map(|v| v * past)))
    }
}

impl Track {
    fn new(sent: f64, place: Three, turn: Turn) -> Track {
        Track {
            state: State {
                sent,
                place,
                turn,
                speed: [0.0; 3],
                pulls: [0.0; 3],
                spin: [0.0; 3],
                gap: 0.0,
                crashed: false,
            },
            shown: 0.0,
            off: Default::default(),
            ease: EASE,
        }
    }

    /// As it is to be seen then, with what is left of older guesses.
    fn seen(&self, time: f64) -> (Three, Turn) {
        let (place, turn) = self.state.at(time);
        let place = mix(place, self.off.0, |a, b| a + b);
        (place, turned(turn, self.off.1))
    }

    /// New news: it goes on from where it was shown.
    fn add(&mut self, sent: f64, place: Three, turn: Turn, sums: &mut Sums) {
        let next = self.state.next(sent, place, turn);
        let next = next.unwrap_or_else(|| Track::new(sent, place, turn).state);
        if long(next.speed) > 1.0 {
            let off = apart(self.state.at(sent).0, place);
            sums.news += 1;
            sums.off += off;
            sums.most = sums.most.max(off);
        }
        let (was, was_turned) = self.seen(self.shown);
        self.state = next;
        if next.crashed {
            self.ease = EASE_CRASH;
        }
        if self.shown == 0.0 {
            return;
        }
        let (is, is_turned) = self.state.at(self.shown);
        self.off = (mix(was, is, |a, b| a - b), way(is_turned, was_turned));
        if long(self.off.0) > EASES[0] || long(self.off.1) > EASES[1] {
            sums.jumps += 1;
            self.off = Default::default();
        }
    }

    fn show(&mut self, time: f64) -> (Three, Turn) {
        let passed = ((time - self.shown) / 1e6).max(0.0) as f32;
        let left = (-passed / self.ease).exp();
        if long(self.off.0) < 0.1 {
            self.ease = EASE;
        }
        // What nobody can see is nothing: one that stands is then left alone.
        let faded = |v: Three| match long(v) < 1e-3 {
            true => [0.0; 3],
            false => v.map(|v| v * left),
        };
        self.off = (faded(self.off.0), faded(self.off.1));
        self.shown = self.shown.max(time);
        self.seen(time)
    }
}

impl Lead {
    /// Of a moment of the other game, in millionths of a second by its clock.
    pub fn add(&mut self, whose: Whose, id: u32, sent: u64, place: Three, turn: Turn) {
        let sent = sent as f64;
        match self.tracks.get_mut(&(whose, id)) {
            Some(track) if sent > track.state.sent => track.add(sent, place, turn, &mut self.sums),
            Some(_) => {}
            None => {
                let track = Track::new(sent, place, turn);
                self.tracks.insert((whose, id), track);
            }
        }
    }

    /// Their clock when ours is at `now` and theirs is `ahead` as far as is
    /// known: it goes evenly while that becomes better known.
    pub fn time(&mut self, now: u64, ahead: i64) -> f64 {
        let (now, wanted) = (now as f64, ahead as f64);
        let ahead = match self.ahead {
            Some((ahead, at)) if (wanted - ahead).abs() < OTHER * 1e6 => {
                let most = DRIFTS * (now - at).max(0.0);
                ahead + (wanted - ahead).clamp(-most, most)
            }
            _ => wanted,
        };
        if self.ahead.is_none_or(|a| now > a.1 + 1e6) {
            let old = |t: &Track| now + ahead - t.state.sent > GONE * 1e6;
            self.tracks.retain(|_, t| !old(t));
        }
        self.ahead = Some((ahead, now));
        now + ahead
    }

    /// Where it is at that moment of theirs, `None` when nothing is known.
    pub fn at(&mut self, whose: Whose, id: u32, time: f64) -> Option<(Three, Turn)> {
        let track = self.tracks.get_mut(&(whose, id))?;
        let old = time - track.state.sent;
        if old > GONE * 1e6 {
            self.tracks.remove(&(whose, id));
            return None;
        }
        if long(track.state.speed) > 1.0 {
            self.sums.shown += 1;
            self.sums.old += old / 1000.0;
        }
        Some(track.show(time))
    }

    /// For the log, `None` when nothing moved.
    pub fn told(&mut self) -> Option<String> {
        let s = std::mem::take(&mut self.sums);
        (s.news > 0 && s.shown > 0).then(|| {
            format!(
                "  cars shown where they are now: {:.0} ms after their news on average; {} news, \
                 guessed {:.3} m wrong on average, {:.2} at most, jumped {} times",
                s.old / f64::from(s.shown),
                s.news,
                s.off / s.news as f32,
                s.most,
                s.jumps
            )
        })
    }
}

/// Whether cars are shown where they are now.
pub fn is_on() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    !*OFF.get_or_init(|| {
        let there = crate::beside_dll(NOT).exists();
        if there {
            crate::say(&format!("{NOT} is there: cars are shown later"));
        }
        there
    })
}
