//! Cars that the other game moves push whoever walks here. They are put where
//! they are in every frame, and for the physics such a car stands still.

use crate::car::{Matrix, place_of};
use crate::garage::Someone;
use crate::hook;
use crate::skeleton::apart;
use std::collections::HashMap;
use std::time::Instant;

/// Half the width and length of a car and of who stands there, together.
const REACH: [f32; 2] = [1.2, 2.65];
/// How far the middle of a person may be below and above that of the car:
/// whoever stands on the roof is higher.
const HIGH: std::ops::Range<f32> = -0.8..1.35;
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

#[derive(Default)]
pub struct Shove {
    cars: HashMap<usize, ([f32; 3], [f32; 3], Instant)>,
    /// The one that pushes now, since when, and whether it threw us.
    by: Option<(usize, Instant, bool)>,
}

/// The way out of a car for somebody at `from`, or nothing when they are not in
/// it. `speed` is the car's.
pub fn way_out(car: &Matrix, speed: [f32; 3], from: [f32; 3]) -> Option<[f32; 3]> {
    let place = place_of(car);
    let off: [f32; 3] = std::array::from_fn(|i| from[i] - place[i]);
    if !HIGH.contains(&off[2]) {
        return None;
    }
    let along = |side: usize, v: [f32; 3]| (0..3).map(|i| v[i] * car[side][i]).sum::<f32>();
    let (x, y) = (along(0, off), along(1, off));
    if x.abs() >= REACH[0] || y.abs() >= REACH[1] {
        return None;
    }
    let goes = along(1, speed);
    let left = [REACH[0] - x.abs(), REACH[1] - y.abs()];
    // In front of a moving car they go ahead of it, else out at the nearer side.
    let ahead = goes.abs() > 1.0 && y * goes > 0.0 && x.abs() < REACH[0] * 0.8;
    let (side, far) = if ahead || left[1] < left[0] {
        (1, left[1].copysign(y))
    } else {
        (0, left[0].copysign(x))
    };
    Some([car[side][0] * far, car[side][1] * far, 0.0])
}

impl Shove {
    /// # Safety
    /// In place of the game's scripts step, with cars and people of this frame.
    pub unsafe fn step(&mut self, me: Someone, cars: &[*const u8]) {
        let now = Instant::now();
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
                    && let Some(out) = way_out(&shape, speed, from)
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
        let busy = unsafe {
            !hook::vehicle_of(id).is_null()
                || hook::seat_of(me.person) >= -1
                || hook::dead(me.person)
        };
        if busy {
            self.by = None;
            return;
        }
        if self.by.is_none_or(|b| b.0 != car) {
            crate::say(&format!("a car of the other game pushes us, {fast:.1} m/s"));
            self.by = Some((car, now, false));
        }
        let long = out.iter().map(|v| v * v).sum::<f32>().sqrt().max(0.001);
        let step = (fast * 1.2 + LEAVES) * time.min(0.1);
        let part = (step / long).min(1.0);
        let to = std::array::from_fn(|i| from[i] + out[i] * part);
        unsafe { hook::slide(me.person, to) };
        if let Some((_, _, thrown)) = &mut self.by
            && fast >= THROWS
            && !std::mem::replace(thrown, true)
        {
            let [x, y, z] = speed;
            unsafe { hook::set_velocity(me.handle, [x * 1.1, y * 1.1, z.max(0.0) + LIFT]) };
        }
    }
}
