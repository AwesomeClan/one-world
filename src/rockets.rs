//! Rockets on their way, with flame, smoke and sound. A rocket is a thing that
//! flies, and as such it is told and shown like all others; but a thing has no
//! flame. So whoever fires one tells that too, as a shot, and the other game
//! fires the same weapon once more. What it makes of that hurts nobody: where
//! the real one goes off comes as a message. The plain thing is left out for as
//! long as the real one flies here.

use crate::hook::{self, CaughtShot, Flier, Handle};
use std::time::{Duration, Instant};

/// Metres a second. Nobody throws anything so fast.
const LAUNCHED: f32 = 33.0;
/// Something slower than that for so long was thrown.
const SPEEDS_UP: Duration = Duration::from_millis(400);
/// How far ahead the shot is said to go, only for its way.
const AHEAD: f32 = 200.0;
/// A shot from which no rocket came by then did not work here.
const COMES: Duration = Duration::from_millis(500);
/// The plain thing may be told for a moment longer.
const AFTER: Duration = Duration::from_millis(700);
/// What the friend still holds, in metres from them.
const HELD: f32 = 1.5;
/// Lines for the log.
const MOST_SAID: u32 = 24;

struct Seen {
    thing: Handle,
    place: [f32; 3],
    when: Instant,
    since: Instant,
    /// It was told, or it was thrown.
    done: bool,
}

/// One that we fired for somebody.
struct Shown {
    who: usize,
    weapon: u32,
    since: Instant,
    /// The thing that came of it, and when it was there last.
    flies: Option<(Handle, u64, Instant)>,
}

#[derive(Default)]
pub struct Rockets {
    seen: Vec<Seen>,
    shown: Vec<Shown>,
    said: u32,
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    let all = (0..3).map(|i| (a[i] - b[i]).powi(2));
    all.sum::<f32>().sqrt()
}

impl Rockets {
    fn say(&mut self, line: impl FnOnce() -> String) {
        if self.said < MOST_SAID {
            self.said += 1;
            crate::say(&format!("rocket: {}", line()));
        }
    }

    /// We have just fired this for `who`.
    pub fn fired(&mut self, who: usize, weapon: u32) {
        self.shown.push(Shown {
            who,
            weapon,
            since: Instant::now(),
            flies: None,
        });
    }

    /// One frame: tells the new ones and says which things are ours to tell.
    /// `me`: only theirs, `None` for everybody's.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn step(&mut self, me: Option<*const u8>) -> Vec<Handle> {
        let now = Instant::now();
        let all = unsafe { hook::flying() };
        self.follow(&all, now);
        let ours: Vec<&Flier> = all
            .iter()
            .filter(|f| me.is_none_or(|me| f.owner == me))
            .filter(|f| !self.is_shown(f.thing))
            .collect();
        for flier in &ours {
            unsafe { self.look(flier, now) };
        }
        self.seen.retain(|s| all.iter().any(|f| f.thing == s.thing));
        ours.iter().map(|f| f.thing).collect()
    }

    fn is_shown(&self, thing: Handle) -> bool {
        let of = |s: &Shown| s.flies.is_some_and(|f| f.0 == thing);
        self.shown.iter().any(of)
    }

    /// Those we fired for somebody else.
    fn follow(&mut self, all: &[Flier], now: Instant) {
        let mut lines = Vec::new();
        for i in 0..self.shown.len() {
            let one = &self.shown[i];
            let found = match one.flies {
                Some((thing, ..)) => all.iter().find(|f| f.thing == thing),
                None => all.iter().find(|f| {
                    let known = self.seen.iter().any(|s| s.thing == f.thing);
                    f.owner as usize == one.who && !known && !self.is_shown(f.thing)
                }),
            };
            if let Some(f) = found {
                if one.flies.is_none() {
                    lines.push(format!(
                        "weapon {:x}, fired by the friend, flies here as a real one",
                        one.weapon
                    ));
                }
                self.shown[i].flies = Some((f.thing, f.model, now));
            }
        }
        self.shown.retain(|s| match s.flies {
            Some((.., last)) => now - last < AFTER,
            None if now - s.since < COMES => true,
            None => {
                lines.push(format!(
                    "weapon {:x}, fired by the friend, did NOT fly here, only the plain thing is seen",
                    s.weapon
                ));
                false
            }
        });
        for line in lines {
            self.say(|| line);
        }
    }

    /// One of ours: fired or thrown?
    unsafe fn look(&mut self, flier: &Flier, now: Instant) {
        let Some(at) = self.seen.iter().position(|s| s.thing == flier.thing) else {
            self.seen.push(Seen {
                thing: flier.thing,
                place: flier.place,
                when: now,
                since: now,
                done: flier.owner.is_null(),
            });
            return;
        };
        let one = &mut self.seen[at];
        if one.done {
            return;
        }
        let took = (now - one.when).as_secs_f32();
        let far = apart(one.place, flier.place);
        if took <= 0.0 || far <= 0.0 {
            return;
        }
        let way = [0, 1, 2].map(|i| (flier.place[i] - one.place[i]) / far);
        (one.place, one.when) = (flier.place, now);
        let fast = far / took.max(0.004);
        one.done = fast >= LAUNCHED || now - one.since >= SPEEDS_UP;
        if fast < LAUNCHED {
            return;
        }
        if !unsafe { hook::hook_fire::launches(flier.weapon) } {
            let weapon = flier.weapon;
            self.say(|| format!("NOT TOLD: {weapon:x} is no weapon that fires things"));
            return;
        }
        hook::rocket_fired(CaughtShot {
            shooter: flier.owner as usize,
            from: flier.place,
            to: [0, 1, 2].map(|i| flier.place[i] + way[i] * AHEAD),
            weapon: flier.weapon,
            quiet: 0,
        });
        let weapon = flier.weapon;
        self.say(|| format!("ours, weapon {weapon:x}, {fast:.0} m/s, told as a shot"));
    }

    /// Whether this thing of the friend's is left out: the same flies here as a
    /// real one.
    pub fn hides(&self, model: u64, place: [f32; 3], friend: Option<[f32; 3]>) -> bool {
        let same = |s: &Shown| s.flies.is_some_and(|f| f.1 == model);
        self.shown.iter().any(same) && friend.is_none_or(|f| apart(f, place) > HELD)
    }
}
