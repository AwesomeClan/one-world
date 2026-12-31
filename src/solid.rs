//! A car of the other game that is really there: it has its speed, its spin and
//! its weight here, so it knocks over what it hits and gives way when it is
//! hit. It is steered to where it really is by its speed alone, and only put
//! there when it got too far off.
//!
//! Before 0.17.3 such a car was put in its place in every frame and stood still
//! for the physics: it went through poles, and was a wall for other cars.

use crate::car::{self, Car, Matrix, place_of};
use crate::hook::{self, Handle};
use crate::skeleton::apart;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Metres around our player where the ground is there for sure.
const NEAR: f32 = 70.0;
const LEAVES: f32 = 85.0;
/// Next to the mod this file turns it off: cars are put in place as before.
const NOT: &str = "one-world-placed-cars.txt";

/// Metres a second within one step: a crash, and not the road.
const HIT: f32 = 1.5;
/// After a crash with a car it goes where the crash sends it for this long, and
/// is back under way after some more.
const GIVES: Duration = Duration::from_millis(450);
const COMES_BACK: Duration = Duration::from_millis(700);
/// How hard it is held to its way, metres a second each second: always, and
/// just after a crash. Radians for its turning.
const HOLDS: [f32; 2] = [45.0, 90.0];
const YIELDS: [f32; 2] = [6.0, 4.0];
/// How much of what it is off by goes away: in each step, and in a second just
/// after a crash.
const CLOSER: f32 = 0.5;
const CLOSER_SLOWLY: f32 = 2.0;
/// Never catches up faster than this, metres and radians a second.
const CATCHES_UP: [f32; 2] = [12.0, 6.0];
/// Nothing on wheels is faster: it was put somewhere else.
const JUMPS: f32 = 130.0;
/// So far off it is put back at once, or after a while.
const LOST: f32 = 6.0;
const OFF: f32 = 1.5;
const OFF_FOR: Duration = Duration::from_secs(1);
/// Put back so often in so long, something here holds it: it is put in place
/// in every frame for a while.
const MOST_PUT: usize = 5;
const PUT_WITHIN: Duration = Duration::from_secs(20);
const RESTS: Duration = Duration::from_secs(30);
/// Another car this close is what it hit.
const BESIDE: f32 = 9.0;
/// What keeps it from its way for so long is somewhere else in the other game.
/// If that is a car it goes through it, for so long after they are apart, but not
/// for ever. Before, it was put back into the middle of that car, which threw it
/// out again.
const STUCK: Duration = Duration::from_millis(500);
const THROUGH: Duration = Duration::from_millis(600);
const THROUGH_MOST: Duration = Duration::from_secs(5);
/// Closer than this they may be in each other.
const TOUCHES: f32 = 4.5;
/// Tyres that hardly hold: what the real ones do is in its speed already.
const GLIDES: f32 = 0.05;
/// Of a car on the hook: whoever sits in it may stand on the brake there.
const PULLS: f32 = 0.35;
/// The game's own tyres.
const HOLD: f32 = -1.0;
/// A step of the game that is worth moving anything in, in seconds.
const STEP: std::ops::Range<f32> = 0.002..0.2;
const SAYS: Duration = Duration::from_secs(10);

/// It is let go of when nobody drove it for so many steps.
const LEFT_FOR: u32 = 3;

#[derive(Default)]
struct Counts {
    frames: u32,
    off: f32,
    most: f32,
    fastest: f32,
    hits: u32,
    hardest: f32,
    put: u32,
    through: u32,
}

impl Counts {
    fn add(&mut self, c: Counts) {
        self.frames += c.frames;
        self.off += c.off;
        self.most = self.most.max(c.most);
        self.fastest = self.fastest.max(c.fastest);
        self.hits += c.hits;
        self.hardest = self.hardest.max(c.hardest);
        self.put += c.put;
        self.through += c.through;
    }

    fn say(&self, who: &str) {
        if self.fastest > 1.0 || self.hits > 0 {
            crate::say(&format!(
                "solid: {who}: {} frames, {:.0} m/s at most, {:.3} m off on average, {:.2} at \
                 most, {} hits, the hardest {:.1} m/s, put back {} times, {} frames through \
                 other cars",
                self.frames,
                self.fastest,
                self.off / self.frames.max(1) as f32,
                self.most,
                self.hits,
                self.hardest,
                self.put,
                self.through
            ));
        }
    }
}

struct Solid {
    vehicle: usize,
    handle: Handle,
    number: u32,
    id: u32,
    /// The step it was driven in last.
    used: u32,
    /// Where it was to be in the last step, and how fast.
    told: Matrix,
    speed: [f32; 3],
    spin: [f32; 3],
    /// Where the game had it then, and how long that step was.
    was: Matrix,
    step: f32,
    /// The speed we gave it.
    gave: Option<[f32; 3]>,
    hit: Option<Instant>,
    off: Option<Instant>,
    put: Vec<Instant>,
    placed: Option<Instant>,
    /// Since when it is not where it belongs, however hard it is held.
    behind: Option<Instant>,
    /// It goes through the cars around it: since when, and when one was in it.
    through: Option<(Instant, Instant)>,
    /// The game was asked to let it move.
    freed: Instant,
    counts: Counts,
    said: Instant,
    said_hit: Option<Instant>,
}

static ALL: Mutex<Vec<Solid>> = Mutex::new(Vec::new());
static STEPS: AtomicU32 = AtomicU32::new(0);

fn long(v: [f32; 3]) -> f32 {
    v.iter().map(|v| v * v).sum::<f32>().sqrt()
}

fn minus(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn at_most(v: [f32; 3], most: f32) -> [f32; 3] {
    let far = long(v);
    if !far.is_finite() {
        return [0.0; 3];
    }
    v.map(|v| if far > most { v * most / far } else { v })
}

/// The turn from one to the other, in radians around the world's axes.
fn turned(from: &Matrix, to: &Matrix) -> [f32; 3] {
    let around = |j: usize, k: usize| {
        let rows = from.iter().zip(to).take(3);
        rows.map(|(a, b)| a[j] * b[k] - a[k] * b[j]).sum::<f32>()
    };
    [around(1, 2), around(2, 0), around(0, 1)].map(|v| v / 2.0)
}

/// How it is to go on: from what it does now towards `to` and what is left of
/// the way, no faster than it is held.
fn steered(now: [f32; 3], to: [f32; 3], rest: [f32; 3], how: How) -> [f32; 3] {
    // No faster than it can stop again where it belongs.
    let stops = (1.4 * how.holds * long(rest)).sqrt();
    let up = at_most(rest.map(|v| v * how.closer), how.catches_up.min(stops));
    let want: [f32; 3] = std::array::from_fn(|i| to[i] + up[i]);
    let change = at_most(minus(want, now), how.most);
    std::array::from_fn(|i| now[i] + change[i])
}

#[derive(Clone, Copy)]
struct How {
    /// Part of the rest, for each second.
    closer: f32,
    catches_up: f32,
    /// For each second as well, and what it may be at once.
    holds: f32,
    most: f32,
}

/// 0 just after a crash with a car, 1 long after it.
fn held(hit: Option<Duration>) -> f32 {
    hit.map_or(1.0, |t| {
        let back = t.saturating_sub(GIVES).as_secs_f32();
        (back / COMES_BACK.as_secs_f32()).min(1.0)
    })
}

/// Whether this one goes by its own weight now.
pub fn is(vehicle: *const u8) -> bool {
    let all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().any(|s| s.vehicle == vehicle as usize)
}

/// Whether this one may be a real one here now.
///
/// # Safety
/// `vehicle` is a car of this frame. See `hook::set_clock`.
pub unsafe fn may(
    vehicle: *const u8,
    handle: Handle,
    here: Option<[f32; 3]>,
    place: [f32; 3],
) -> bool {
    static PLACED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let placed = *PLACED.get_or_init(|| {
        let there = crate::beside_dll(NOT).exists();
        if there {
            crate::say(&format!("{NOT} is there: cars are only put in place"));
        }
        there
    });
    let most = if is(vehicle) { LEAVES } else { NEAR };
    !placed
        && here.is_some_and(|h| apart(h, place) < most)
        && !crate::scenes::watches()
        && unsafe { hook::ground_loaded(handle) }
}

/// The car is on its way there, by its own weight. `street`: nobody plays in it.
///
/// # Safety
/// `vehicle` and `riders` are of this frame. In place of the game's scripts
/// step.
pub unsafe fn drive(
    handle: Handle,
    vehicle: *const u8,
    to: &Car,
    riders: &[*const u8],
    street: bool,
) {
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    let step = unsafe { hook::frame_time() };
    let number = unsafe { hook::number_of(vehicle) };
    let is = unsafe { hook::matrix(vehicle) };
    let goal = car::moved(&is, to.place, to.turn);
    let known = all
        .iter()
        .position(|s| s.vehicle == vehicle as usize && s.number == number);
    let Some(at) = known else {
        all.retain(|s| s.vehicle != vehicle as usize);
        all.push(Solid {
            vehicle: vehicle as usize,
            handle,
            number,
            id: to.id,
            used: STEPS.load(Ordering::Relaxed),
            told: goal,
            speed: unsafe { hook::push_of(vehicle) },
            spin: [0.0; 3],
            was: is,
            step,
            gave: None,
            hit: None,
            off: None,
            put: Vec::new(),
            placed: None,
            behind: None,
            through: None,
            freed: now,
            counts: Counts::default(),
            said: now,
            said_hit: None,
        });
        hook::set_rolling(all.iter().map(|s| s.vehicle).collect());
        unsafe { hook::grip(handle, GLIDES) };
        // One that is there already goes on from where it is.
        if apart(place_of(&is), to.place) > OFF {
            unsafe { hook::drive(vehicle, to, riders) };
        }
        return;
    };
    let solid = &mut all[at];
    solid.used = STEPS.load(Ordering::Relaxed);
    if !STEP.contains(&step) {
        // The game stands still, or was gone for a moment.
        if step >= STEP.end {
            unsafe { hook::drive(vehicle, to, riders) };
            (solid.told, solid.was, solid.gave) = (goal, goal, None);
        }
        return;
    }
    let speed = minus(place_of(&goal), place_of(&solid.told)).map(|v| v / step);
    let spin = turned(&solid.told, &goal).map(|v| v / step);
    let jumps = long(speed) > JUMPS;
    let (speed, spin) = if jumps {
        ([0.0; 3], [0.0; 3])
    } else {
        (speed, at_most(spin, 20.0))
    };
    let new = [
        long(minus(speed, solid.speed)),
        long(minus(spin, solid.spin)),
    ];
    let was = std::mem::replace(&mut solid.was, is);
    let took = std::mem::replace(&mut solid.step, step);
    (solid.told, solid.speed, solid.spin) = (goal, speed, spin);

    // Still held by the game, as it was made or as we asked before.
    if unsafe { hook::is_fixed(vehicle) } {
        if now - solid.freed > OFF_FOR {
            solid.freed = now;
            unsafe { hook::freeze(handle, false) };
        }
        unsafe { hook::drive(vehicle, to, riders) };
        (solid.was, solid.gave) = (goal, None);
        return;
    }

    let goes = unsafe { hook::push_of(vehicle) };
    if let Some(gave) = solid.gave {
        let [x, y, _] = minus(goes, gave);
        let hard = x.hypot(y);
        if hard > HIT && hard.is_finite() {
            let beside = unsafe { hook::everyone(hook::CARS) }.iter().any(|c| {
                c.1 != vehicle
                    && apart(place_of(&unsafe { hook::matrix(c.1) }), place_of(&is)) < BESIDE
            });
            if beside && solid.through.is_none() && solid.hit.is_none_or(|t| now - t > GIVES) {
                solid.hit = Some(now);
            }
            solid.counts.hits += 1;
            solid.counts.hardest = solid.counts.hardest.max(hard);
            if solid
                .said_hit
                .is_none_or(|t| now - t > Duration::from_secs(2))
            {
                solid.said_hit = Some(now);
                crate::say(&format!(
                    "solid: car {:x} hit something at {:.1} m/s, {hard:.1} m/s lost or gained, {}",
                    solid.id,
                    long(gave),
                    if beside {
                        "a car is beside it"
                    } else {
                        "no car is beside it"
                    }
                ));
            }
        }
    }
    let hold = held(solid.hit.map(|t| now - t));
    let off = minus(place_of(&goal), place_of(&is));
    let lean = turned(&is, &goal);
    // What this step's own way does not cover.
    let rest = std::array::from_fn(|i| off[i] - speed[i] * step);
    let rest_lean = std::array::from_fn(|i| lean[i] - spin[i] * step);
    let far = long(rest);
    let counts = &mut solid.counts;
    counts.frames += 1;
    counts.off += far;
    counts.most = counts.most.max(far);
    counts.fastest = counts.fastest.max(long(speed));

    // Upside down against the other game, or stuck behind something.
    let alike = |i: usize| (0..3).map(|k| goal[i][k] * is[i][k]).sum::<f32>();
    let over = alike(1) < 0.3 || alike(2) < 0.3;
    let astray = hold >= 1.0 && (far > OFF || over);
    if !astray {
        solid.off = None;
    }
    let since = *solid.off.get_or_insert(now);
    let lost = far > LOST || astray && now - since > OFF_FOR;
    solid.put.retain(|t| now - *t < PUT_WITHIN);
    if lost && !jumps {
        counts.put += 1;
        solid.put.push(now);
        if solid.put.len() >= MOST_PUT && solid.placed.is_none_or(|t| now - t > RESTS) {
            solid.placed = Some(now);
            crate::say(&format!(
                "solid: car {:x} can't get where it belongs, it is put in place for a while",
                solid.id
            ));
        }
    }
    let placed = solid.placed.is_some_and(|t| now - t < RESTS);
    if far <= OFF {
        solid.behind = None;
    } else if now - *solid.behind.get_or_insert(now) > STUCK || lost && !jumps {
        solid.through.get_or_insert((now, now));
    }
    if let Some((begun, last)) = &mut solid.through {
        counts.through += 1;
        solid.hit = None;
        for (_, other) in unsafe { hook::everyone(hook::CARS) } {
            if other == vehicle {
                continue;
            }
            let away = apart(place_of(&unsafe { hook::matrix(other) }), place_of(&is));
            if away < BESIDE {
                unsafe { hook::pass_through(handle, hook::handle(other)) };
            }
            if away < TOUCHES && now - *begun < THROUGH_MOST {
                *last = now;
            }
        }
        if now - *last > THROUGH {
            solid.through = None;
        }
    }
    if jumps || lost || placed {
        // The rest of the way it goes by itself in this step.
        let from: [f32; 3] = std::array::from_fn(|i| to.place[i] - speed[i] * step);
        let from = Car { place: from, ..*to };
        unsafe {
            hook::drive(vehicle, &from, riders);
            hook::set_velocity(handle, speed);
            hook::set_spin(handle, spin);
        }
        (solid.was, solid.gave, solid.off, solid.hit) = (goal, None, None, None);
    } else {
        let between = |a: f32, b: f32| a + (b - a) * hold;
        let turns = turned(&was, &is).map(|v| v / took.max(STEP.start));
        let how = |i: usize| How {
            closer: between(CLOSER_SLOWLY, CLOSER / step),
            catches_up: CATCHES_UP[i],
            holds: between(YIELDS[i], HOLDS[i]),
            // What really happened to it over there may happen here at once.
            most: between(YIELDS[i], HOLDS[i]) * step + new[i] * 1.2,
        };
        let goes = steered(goes, speed, rest, how(0));
        let turns = steered(turns, spin, rest_lean, how(1));
        unsafe {
            hook::set_velocity(handle, goes);
            hook::set_spin(handle, turns);
        }
        solid.gave = Some(goes);
    }
    if now - solid.said > SAYS {
        solid.said = now;
        let counts = std::mem::take(&mut solid.counts);
        if street {
            let mut all = STREET.lock().unwrap_or_else(PoisonError::into_inner);
            all.get_or_insert_with(|| (now, Counts::default()))
                .1
                .add(counts);
        } else {
            counts.say(&format!("car {:x}", solid.id));
        }
    }
}

/// A car with somebody in it that hangs on our hook: it goes where that pulls
/// it, and its wheels turn. In every step.
///
/// # Safety
/// See `hook::set_clock`.
pub unsafe fn pulled(handle: Handle) {
    let mut all = PULLED.lock().unwrap_or_else(PoisonError::into_inner);
    let now = STEPS.load(Ordering::Relaxed);
    match all.iter_mut().find(|p| p.0 == handle) {
        Some(known) => known.1 = now,
        None => {
            all.push((handle, now));
            unsafe {
                hook::freeze(handle, false);
                hook::grip(handle, PULLS);
            }
        }
    }
}

static PULLED: Mutex<Vec<(Handle, u32)>> = Mutex::new(Vec::new());

/// Of the cars of the street, told together.
static STREET: Mutex<Option<(Instant, Counts)>> = Mutex::new(None);

/// Once in every step, after they were driven: whatever nobody drives any more
/// gets its own tyres back, whoever has it now.
///
/// # Safety
/// See `hook::set_clock`.
pub unsafe fn tidy() {
    let step = STEPS.fetch_add(1, Ordering::Relaxed);
    let old = |used: u32| step.wrapping_sub(used) > LEFT_FOR;
    let mut all = ALL.lock().unwrap_or_else(PoisonError::into_inner);
    let mut pulled = PULLED.lock().unwrap_or_else(PoisonError::into_inner);
    let mut left: Vec<Handle> = Vec::new();
    left.extend(all.iter().filter(|s| old(s.used)).map(|s| s.handle));
    left.extend(pulled.iter().filter(|p| old(p.1)).map(|p| p.0));
    if !left.is_empty() {
        all.retain(|s| !old(s.used));
        pulled.retain(|p| !old(p.1));
        hook::set_rolling(all.iter().map(|s| s.vehicle).collect());
        // One may have gone from one kind to the other.
        for handle in left {
            let how = if all.iter().any(|s| s.handle == handle) {
                GLIDES
            } else if pulled.iter().any(|p| p.0 == handle) {
                PULLS
            } else {
                HOLD
            };
            unsafe { hook::grip(handle, how) };
        }
    }
    drop((all, pulled));
    let mut street = STREET.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, counts)) = street.take_if(|s| s.0.elapsed() > SAYS) {
        counts.say("cars of the street around ours");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRM: How = How {
        closer: CLOSER / 0.02,
        catches_up: 12.0,
        holds: 45.0,
        most: 45.0 * 0.02,
    };

    #[test]
    fn it_keeps_its_speed_when_it_is_where_it_belongs() {
        let v = steered([10.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0; 3], FIRM);
        assert_eq!(v, [10.0, 0.0, 0.0]);
    }

    #[test]
    fn it_comes_back_to_its_way() {
        // Half a metre off, at ten metres a second.
        let (mut off, mut v) = (0.5f32, [10.0, 0.0, 0.0]);
        for _ in 0..100 {
            v = steered(v, [10.0, 0.0, 0.0], [off, 0.0, 0.0], FIRM);
            off -= (v[0] - 10.0) * 0.02;
            assert!(off > -0.05, "it swings: {off}");
        }
        assert!(off.abs() < 0.01, "{off}");
    }

    #[test]
    fn a_crash_moves_it_before_it_is_held_again() {
        assert_eq!(held(Some(Duration::ZERO)), 0.0);
        assert_eq!(held(Some(GIVES)), 0.0);
        assert_eq!(held(Some(GIVES + COMES_BACK)), 1.0);
        assert_eq!(held(None), 1.0);
        let soft = How {
            closer: CLOSER_SLOWLY,
            catches_up: 12.0,
            holds: YIELDS[0],
            most: YIELDS[0] * 0.02,
        };
        let v = steered([8.0, 0.0, 0.0], [0.0; 3], [0.0; 3], soft);
        assert!(v[0] > 7.8);
    }

    #[test]
    fn the_turn_is_around_the_worlds_axes() {
        let (s, c) = 0.1f32.sin_cos();
        let one = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0; 4],
        ];
        let left = [
            [c, s, 0.0, 0.0],
            [-s, c, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0; 4],
        ];
        let [x, y, z] = turned(&one, &left);
        assert!(
            x.abs() < 1e-6 && y.abs() < 1e-6 && (z - 0.1).abs() < 1e-3,
            "{z}"
        );
    }
}
