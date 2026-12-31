//! Who points a gun at the guest. The police and other people of a script stay
//! in the host's game, and there they aim at the body that stands for the
//! guest: where the guest was a moment ago. So on the guest's screen they would
//! aim behind whoever runs. The host tells who aims and where that body is, and
//! the guest's game turns them, and what they fire, to where the guest is.

use crate::car::place_of;
use crate::crowd::Shown;
use crate::fight::{Event, Shot};
use crate::hook;
use crate::link::Link;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many are told at most.
pub const MOST: usize = 24;
/// How often the host looks and tells, and for how long that counts.
const EVERY: Duration = Duration::from_millis(100);
const OLD: Duration = Duration::from_millis(900);
/// Metres up to which somebody aims at the friend, and how exactly, in radians.
const FAR: f32 = 80.0;
const AT: f32 = 0.6;
/// Closer than this the way they look says nothing, and nobody is turned
/// further than so many radians.
const NEAR: f32 = 1.5;
const MOST_TURN: f32 = 0.6;
/// Somebody turns over in about so many seconds.
const SOFT: f32 = 0.08;

/// The host's side.
#[derive(Default)]
pub struct Told {
    looked: Option<Instant>,
    who: Vec<u32>,
    arrested: bool,
    pub times: u32,
}

/// Which way it is from one place to another, turning to the left.
fn way(from: [f32; 3], to: [f32; 3]) -> f32 {
    (to[1] - from[1]).atan2(to[0] - from[0])
}

/// The short way round.
fn round(angle: f32) -> f32 {
    let whole = std::f32::consts::TAU;
    (angle + whole / 2.0).rem_euclid(whole) - whole / 2.0
}

/// How much further round `now` is than `was` from there.
fn turned(from: [f32; 3], was: [f32; 3], now: [f32; 3]) -> f32 {
    if flat(from, was) < NEAR || flat(from, now) < NEAR {
        return 0.0;
    }
    round(way(from, now) - way(from, was)).clamp(-MOST_TURN, MOST_TURN)
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Told {
    /// Once a frame. `body` is the living body that stands for the friend.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn tell(&mut self, link: &Link, me: *const u8, body: Option<*const u8>) {
        let now = Instant::now();
        if self.looked.is_some_and(|t| now - t < EVERY) {
            return;
        }
        self.looked = Some(now);
        let Some(body) = body else {
            self.who.clear();
            return;
        };
        let (at, who, arrested) = unsafe {
            let at = place_of(&hook::matrix(body));
            let who: Vec<u32> = hook::everyone(3)
                .into_iter()
                .filter(|p| p.1 != me && p.1 != body)
                .filter(|p| crate::street::aims_at(p.1, body, at, FAR, AT))
                .map(|p| p.0)
                .take(MOST)
                .collect();
            (at, who, hook::arrested(body))
        };
        if arrested != self.arrested {
            self.arrested = arrested;
            let what = if arrested {
                "arrest"
            } else {
                "no longer arrest"
            };
            crate::say(&format!("police: they {what} the friend in our game"));
        }
        if who.is_empty() && self.who.is_empty() {
            return;
        }
        if self.who.is_empty() || who.is_empty() {
            crate::say(&format!("aim: {} aim at the friend, told", who.len()));
        }
        self.times += 1;
        link.tell(&Event::Aimed(at, who.clone()));
        self.who = who;
    }
}

/// The guest's side.
#[derive(Default)]
struct Aimers {
    /// Who aims at us, and where we stand in the host's game.
    who: Vec<u32>,
    at: [f32; 3],
    heard: Option<Instant>,
    /// How far each is turned now.
    turns: HashMap<u32, f32>,
    last: Option<Instant>,
    /// The furthest since the log was last written, and in how many frames.
    most: f32,
    frames: u32,
}

static AIMERS: Mutex<Option<Aimers>> = Mutex::new(None);

fn aimers() -> MutexGuard<'static, Option<Aimers>> {
    AIMERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The host told who aims at us.
pub fn heard(at: [f32; 3], who: Vec<u32>) {
    let mut guard = aimers();
    let all = guard.get_or_insert_default();
    if all.who.is_empty() != who.is_empty() {
        crate::say(&format!("aim: {} aim at us in the host's game", who.len()));
    }
    (all.at, all.who, all.heard) = (at, who, Some(Instant::now()));
}

/// Turns those who aim at us to where we are.
pub fn turn(people: &mut [Shown], us: [f32; 3]) {
    let mut guard = aimers();
    let Some(all) = guard.as_mut() else {
        return;
    };
    if all.heard.is_none_or(|t| t.elapsed() >= OLD) {
        all.who.clear();
    }
    if all.who.is_empty() && all.turns.is_empty() {
        return;
    }
    let now = Instant::now();
    let passed = all
        .last
        .replace(now)
        .map_or(0.0, |t| (now - t).as_secs_f32());
    let part = 1.0 - (-passed.min(0.5) / SOFT).exp();
    all.turns.retain(|id, _| people.iter().any(|p| p.id == *id));
    for one in people.iter_mut() {
        let aims = all.who.contains(&one.id) && !one.dead && one.lean.is_none();
        let to = if aims {
            turned(one.place, all.at, us)
        } else {
            0.0
        };
        if !aims && !all.turns.contains_key(&one.id) {
            continue;
        }
        let by = all.turns.entry(one.id).or_default();
        *by += (to - *by) * part;
        if !aims && by.abs() < 0.005 {
            all.turns.remove(&one.id);
            continue;
        }
        if one.lean.is_none() && !one.dead {
            one.heading = round(one.heading + *by);
            all.most = all.most.max(by.abs());
            all.frames += 1;
        }
    }
}

/// The same for what one of them fires, who stands at `place` here.
pub fn bend(shot: &mut Shot, place: [f32; 3]) {
    let guard = aimers();
    let by = guard.as_ref().and_then(|a| a.turns.get(&shot.shooter));
    let Some(by) = by else {
        return;
    };
    let (sin, cos) = by.sin_cos();
    for end in [&mut shot.from, &mut shot.to] {
        let (x, y) = (end[0] - place[0], end[1] - place[1]);
        end[0] = place[0] + x * cos - y * sin;
        end[1] = place[1] + x * sin + y * cos;
    }
}

/// For the log: the furthest anybody was turned, in degrees, and how often.
pub fn take_counts() -> Option<(f32, u32)> {
    let mut guard = aimers();
    let all = guard.as_mut().filter(|a| a.frames > 0)?;
    let out = (all.most.to_degrees(), all.frames);
    (all.most, all.frames) = (0.0, 0);
    Some(out)
}

pub fn clear() {
    *aimers() = None;
}
