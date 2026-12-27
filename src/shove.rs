//! Cars that the other game moves push whoever walks here. They are put where
//! they are in every frame, and for the physics such a car stands still.

use crate::car::{Matrix, place_of};
use crate::fight::{Hit, MINE, NOBODY};
use crate::garage::Someone;
use crate::hook;
use crate::skeleton::apart;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Half the width and length of a car and of who stands there, together.
const REACH: [f32; 2] = [1.2, 2.65];
/// How far the middle of a person may be below and above that of the car:
/// whoever stands on the roof is higher.
const HIGH: std::ops::Range<f32> = -0.8..1.35;
/// The same for a car that moves by its own weight: it touches them before they
/// are in it. Its way in seconds counts to that, up to so many metres.
const TOUCHES: [f32; 2] = [1.35, 2.75];
const COMES: f32 = 0.05;
const COMES_MOST: f32 = 1.2;
const NEAR: f32 = 12.0;
/// Metres a second. A slower one only pushes on whom it already touched.
const STARTS: f32 = 0.5;
/// From here on it throws them.
const THROWS: f32 = 4.0;
/// Faster than this it was put somewhere else.
const JUMPS: f32 = 90.0;
/// Out of a car that hardly moves, metres a second.
const LEAVES: f32 = 2.0;
/// Up, when thrown.
const LIFT: f32 = 2.0;
/// Whoever is thrown lies for so long, milliseconds: the least, and more for
/// every metre a second.
const LIES: f32 = 700.0;
const LIES_MORE: f32 = 60.0;
const LIES_MOST: f32 = 2500.0;
/// The body is the physics' within this, or never.
const LIMP: Duration = Duration::from_millis(250);
/// Whoever just got out of a car is not hit by it.
const OUT: Duration = Duration::from_millis(1500);
/// From here on a car of the street does harm, metres a second. The friend's
/// never does: the players do not hurt each other.
const HARMS: f32 = 9.0;
/// The game's name for being hit by a car.
const BY_CAR: u32 = 0x2335_D2E1;

#[derive(Default)]
pub struct Shove {
    cars: HashMap<usize, ([f32; 3], [f32; 3], Instant)>,
    /// The one that pushes now, since when, and whether it threw us.
    by: Option<(usize, Instant, bool)>,
    /// Thrown just now, and how fast: given to them once they are limp.
    flies: Option<([f32; 3], Instant)>,
    /// When we were in a car last.
    rode: Option<Instant>,
}

/// What a car does to somebody at this speed, as the game has it for its own.
fn harm(fast: f32) -> f32 {
    let part = ((fast - HARMS) / 33.0).clamp(0.0, 1.0);
    30.0 * (0.85 * part * part + 0.15)
}

/// The way out of a car for somebody at `from`, or nothing when they are not in
/// it. `speed` is the car's, `reach` half of what it takes up with them.
pub fn way_out(car: &Matrix, speed: [f32; 3], from: [f32; 3], reach: [f32; 2]) -> Option<[f32; 3]> {
    let place = place_of(car);
    let off: [f32; 3] = std::array::from_fn(|i| from[i] - place[i]);
    if !HIGH.contains(&off[2]) {
        return None;
    }
    let along = |side: usize, v: [f32; 3]| (0..3).map(|i| v[i] * car[side][i]).sum::<f32>();
    let (x, y) = (along(0, off), along(1, off));
    if x.abs() >= reach[0] || y.abs() >= reach[1] {
        return None;
    }
    let goes = along(1, speed);
    let left = [reach[0] - x.abs(), reach[1] - y.abs()];
    // In front of a moving car they go ahead of it, else out at the nearer side.
    let ahead = goes.abs() > 1.0 && y * goes > 0.0 && x.abs() < reach[0] * 0.8;
    let (side, far) = if ahead || left[1] < left[0] {
        (1, left[1].copysign(y))
    } else {
        (0, left[0].copysign(x))
    };
    Some([car[side][0] * far, car[side][1] * far, 0.0])
}

fn reach(solid: bool, fast: f32) -> [f32; 2] {
    let [wide, long] = TOUCHES;
    match solid {
        true => [wide, long + (fast * COMES).min(COMES_MOST)],
        false => REACH,
    }
}

impl Shove {
    /// # Safety
    /// In place of the game's scripts step, with cars and people of this frame.
    pub unsafe fn step(&mut self, me: Someone, cars: &[*const u8], friends: *const u8) {
        let now = Instant::now();
        if let Some((speed, when)) = self.flies {
            let limp = unsafe { hook::is_limp(me.handle) };
            if limp || now - when > LIMP {
                self.flies = None;
                unsafe { hook::set_velocity(me.handle, speed) };
                crate::say(match limp {
                    true => "a car of the other game knocked us down",
                    false => "a car of the other game hit us, but we did not fall",
                });
            }
        }
        let from = place_of(&unsafe { hook::matrix(me.person) });
        let mut push = None;
        let mut seen = HashMap::new();
        for car in cars.iter().filter(|c| !c.is_null()) {
            let shape = unsafe { hook::matrix(*car) };
            let place = place_of(&shape);
            if apart(place, from) > NEAR {
                continue;
            }
            let mut speed = [0.0; 3];
            if let Some((was, before, when)) = self.cars.get(&(*car as usize)) {
                let time = (now - *when).as_secs_f32().max(0.001);
                let new: [f32; 3] = std::array::from_fn(|i| (place[i] - was[i]) / time);
                speed = match new.iter().map(|v| v * v).sum::<f32>().sqrt() < JUMPS {
                    // Not every frame moves it alike.
                    true => std::array::from_fn(|i| before[i] * 0.6 + new[i] * 0.4),
                    false => [0.0; 3],
                };
                let fast = speed.iter().map(|v| v * v).sum::<f32>().sqrt();
                let goes_on = self.by.is_some_and(|b| b.0 == *car as usize);
                if (fast > STARTS || goes_on)
                    && let Some(out) =
                        way_out(&shape, speed, from, reach(crate::solid::is(*car), fast))
                {
                    push = Some((*car as usize, out, speed, fast, time));
                }
            }
            seen.insert(*car as usize, (place, speed, now));
        }
        self.cars = seen;
        let Some((car, out, speed, fast, time)) = push else {
            self.by = None;
            return;
        };
        let id = unsafe { me.person.add(0x9C).cast::<u32>().read() };
        // At the wheel, getting in or dead: that is the game's.
        let rides = unsafe { !hook::vehicle_of(id).is_null() || hook::seat_of(me.person) >= -1 };
        if rides {
            self.rode = Some(now);
        }
        if rides || unsafe { hook::dead(me.person) } {
            self.by = None;
            return;
        }
        if self.by.is_none_or(|b| b.0 != car) {
            crate::say(&format!("a car of the other game pushes us, {fast:.1} m/s"));
            self.by = Some((car, now, false));
        }
        let long = out.iter().map(|v| v * v).sum::<f32>().sqrt().max(0.001);
        // By their speed, never by their place: that put our player twice as far
        // from the middle of the map, 900 m away. No faster than out in this frame.
        let away = (fast * 1.2 + LEAVES).min(long / time.clamp(0.01, 0.1));
        let to = std::array::from_fn(|i| out[i] / long * away);
        // Whoever lies there is moved by the physics, and so is whoever a car with
        // weight pushes.
        if !crate::solid::is(car as *const u8) && !unsafe { hook::is_limp(me.handle) } {
            unsafe { hook::set_velocity(me.handle, to) };
        }
        let got_out = self.rode.is_some_and(|t| now - t < OUT);
        if let Some((_, _, thrown)) = &mut self.by
            && fast >= THROWS
            && !got_out
            && !std::mem::replace(thrown, true)
        {
            let [x, y, z] = speed;
            let harms = fast > HARMS && car != friends as usize;
            unsafe {
                if harms {
                    let hit = Hit {
                        victim: MINE,
                        attacker: NOBODY,
                        amount: harm(fast),
                        weapon: BY_CAR,
                        bone: 0,
                        flags: 1 << 32,
                    };
                    hook::hurt(me.person, car as *const u8, &hit);
                }
                if hook::dead(me.person) {
                    return;
                }
                let lies = (LIES + fast * LIES_MORE).min(LIES_MOST) as u32;
                let falls = hook::go_limp(me.handle, lies);
                crate::say(&format!(
                    "hit by {} at {fast:.1} m/s: falls {falls}, harm {:.0}",
                    match car == friends as usize {
                        true => "the friend's car",
                        false => "a car of the street",
                    },
                    if harms { harm(fast) } else { 0.0 }
                ));
            }
            self.flies = Some(([x * 1.1, y * 1.1, z.max(0.0) + LIFT], now));
        }
    }
}
