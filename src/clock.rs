//! When a moment was. The game moves its cars by its own clock: how long the
//! frame before took. The frames of a full street take now 40 and now 60 ms, so
//! by the clock of the PC a fast car is half a metre too far or not far enough,
//! and shown with those times it jerks. The slower one goes, the less it is
//! seen: on foot it is centimetres.
//!
//! But the game never takes a frame for longer than 66.7 ms (`0x2226040`), and
//! its clock stands while it waits: what is lost then is made up for at once.
//! Told with an older time, everything would look late to the other game.

use crate::skeleton::apart;

/// The game's clock is never farther from the PC's than this, in millionths of a
/// second: more than how early or late in a frame we look, so it was lost.
const LOST: f64 = 10_000.0;
/// How fast the rest of it is brought back.
const BACK: f64 = 0.05;
/// Metres a frame from which on a car tells something about the clocks.
const GOES: f32 = 0.2;
const JUMPS: f32 = 10.0;
/// So many frames of driving are enough to say which clock is right.
const ENOUGH: u32 = 40;
/// Metres a second from which on it is looked at how even a car goes.
const FAST: f32 = 5.0;

/// The PC's clock, the game's, and the game's as it was one frame ago. Scripts
/// come before anything moves, so what they see is from the frame before.
const WAYS: [&str; 3] = ["the PC's clock", "the game's", "the game's a frame ago"];
const PC: usize = 0;
const GAME: usize = 1;
const BEFORE: usize = 2;

/// All in millionths of a second, near the clock of the PC.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// Of what is in the world as this frame begins: goes to the other game.
    pub world: u64,
    /// Of what will be seen when this frame is drawn.
    pub drawn: u64,
}

#[derive(Clone, Copy)]
struct Way {
    raw: f64,
    /// Near the PC's clock.
    at: f64,
    /// Metres a second in the frame before, by this clock.
    pace: Option<f32>,
    /// How uneven the car goes by this clock, in metres a frame.
    uneven: f32,
}

pub struct Clock {
    ways: Option<[Way; 3]>,
    timer: f64,
    /// What to add to the game's clock to be near the PC's.
    ahead: f64,
    /// How long a frame takes by the game's clock, on average.
    frame: f64,
    best: usize,
    car: Option<(u32, [f32; 3])>,
    frames: u32,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock {
            ways: None,
            timer: 0.0,
            ahead: 0.0,
            frame: 0.0,
            // So it was each time somebody drove.
            best: GAME,
            car: None,
            frames: 0,
        }
    }
}

impl Clock {
    /// One frame: the clock of the PC in millionths and the game's in
    /// thousandths of a second, and the car this game itself moves.
    pub fn step(&mut self, pc: u64, game: i32, car: Option<(u32, [f32; 3])>) -> Moment {
        let (pc, game) = (pc as f64, f64::from(game) * 1000.0);
        let before = std::mem::replace(&mut self.timer, game);
        let Some(ways) = &mut self.ways else {
            self.ahead = pc - game;
            self.ways = Some([pc, game, game].map(|raw| Way {
                raw,
                at: pc,
                pace: None,
                uneven: 0.0,
            }));
            self.car = car;
            return self.moment();
        };
        let went = car.zip(self.car).filter(|(a, b)| a.0 == b.0);
        let went = went.map(|(a, b)| apart(a.1, b.1));
        let went = went.filter(|m| (GOES..JUMPS).contains(m));
        self.car = car;
        // It starts anew with another save.
        let goes = (0.0..1e6).contains(&(game - before));
        let before = if goes { before } else { game };
        let late = pc - (game + self.ahead);
        let near = late.clamp(-LOST, LOST);
        self.ahead += late - near + near * BACK;
        self.frame += (game - before - self.frame) * BACK;
        // It is told as even as the game went, also a frame later.
        let frame = if game == before { 0.0 } else { self.frame };
        let mut known = 0;
        let now = [(pc, 0.0), (game, self.ahead), (before, self.ahead + frame)];
        for (way, (raw, ahead)) in ways.iter_mut().zip(now) {
            let took = (raw - std::mem::replace(&mut way.raw, raw)) as f32 / 1e6;
            // Never backwards.
            way.at = (raw + ahead).max(way.at + 1.0);
            let pace = went.filter(|_| took > 0.001).map(|m| m / took);
            if let Some((now, was)) = pace.zip(way.pace) {
                let off = (now - was).abs() * took;
                way.uneven += (off.min(JUMPS) - way.uneven) * 0.05;
                known += 1;
            }
            way.pace = pace;
        }
        if known == ways.len() {
            self.frames = self.frames.saturating_add(1);
        }
        if self.frames >= ENOUGH {
            let least = [PC, GAME, BEFORE]
                .into_iter()
                .min_by(|a, b| ways[*a].uneven.total_cmp(&ways[*b].uneven))
                .unwrap_or(BEFORE);
            // Not back and forth between two that are as good.
            if ways[least].uneven < 0.7 * ways[self.best].uneven {
                self.best = least;
            }
        }
        self.moment()
    }

    fn moment(&self) -> Moment {
        let at = |way: usize| self.ways.map_or(0.0, |w| w[way].at) as u64;
        // One that goes by the PC's clock is drawn by it as well.
        let drawn = if self.best == PC { PC } else { GAME };
        Moment {
            world: at(self.best),
            drawn: at(drawn),
        }
    }

    /// For the log, once we have driven.
    pub fn told(&self) -> Option<String> {
        let ways = self.ways.filter(|_| self.frames >= ENOUGH)?;
        let all: Vec<_> = WAYS
            .iter()
            .zip(ways)
            .map(|(name, way)| format!("{name} {:.3}", way.uneven))
            .collect();
        Some(format!(
            "  moments go by {}; a car we drove was uneven, in m a frame, by {}",
            WAYS[self.best],
            all.join(", ")
        ))
    }
}

/// How even the friend's car goes here, for the log.
#[derive(Default)]
pub struct Glide {
    last: Option<(u32, [f32; 3], u64)>,
    was: Option<[f32; 3]>,
    frames: u32,
    fastest: f32,
    uneven: f32,
    most: f32,
    back: u32,
    /// How far the game itself had it from where we put it.
    moved: f32,
}

impl Glide {
    /// It goes to `place` in the frame drawn at `now`; `here` is where the game
    /// has it from the frame before.
    pub fn step(&mut self, id: u32, place: [f32; 3], here: [f32; 3], now: u64) {
        let last = self.last.replace((id, place, now));
        let was = self.was.take();
        let Some((_, from, then)) = last.filter(|l| l.0 == id && l.2 < now) else {
            return;
        };
        let took = (now - then) as f32 / 1e6;
        let speed: [f32; 3] = std::array::from_fn(|i| (place[i] - from[i]) / took);
        let fast = speed.iter().map(|v| v * v).sum::<f32>().sqrt();
        // A jump, or nothing to see.
        if fast < FAST && was.is_none() || fast * took > 3.0 * JUMPS {
            return;
        }
        self.was = (fast >= FAST).then_some(speed);
        let Some(was) = was else { return };
        self.frames += 1;
        self.fastest = self.fastest.max(fast);
        let uneven = apart(speed, was) * took;
        self.uneven += uneven;
        self.most = self.most.max(uneven);
        self.back += u32::from((0..3).map(|i| speed[i] * was[i]).sum::<f32>() < 0.0);
        self.moved = self.moved.max(apart(here, from));
    }

    /// Where it was put last.
    pub fn put(&self) -> Option<[f32; 3]> {
        self.last.map(|l| l.1)
    }

    /// Since the last time, `None` when it was not fast.
    pub fn told(&mut self) -> Option<String> {
        let all = std::mem::take(self);
        (self.last, self.was) = (all.last, all.was);
        (all.frames > 0).then(|| {
            format!(
                "  the friend's car as shown here: {} frames, {:.0} m/s at most, uneven by {:.3} m \
                 a frame on average, {:.3} at most, {} times backwards; the game moved it {:.2} m \
                 at most in between",
                all.frames,
                all.fastest,
                all.uneven / all.frames as f32,
                all.most,
                all.back,
                all.moved
            )
        })
    }
}
