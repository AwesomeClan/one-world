//! The rubber of the wheels. The rim is a bone like any other part of a car,
//! but the tyre is a soft body that hangs on the wheel in the physics. A car of
//! the friend's stands still there, so its tyres stayed where they are on level
//! ground while the rims were shown as over there: with the wheels hanging down
//! in water the tyres stuck out of the bonnet.

use crate::car::{Matrix, rows};
use crate::hook;
use crate::skeleton::Bone;
use std::collections::HashMap;

/// Bones and the physics count from the same place. Farther apart than this
/// sideways they do not, and only the way a wheel went is taken over.
const SAME: f32 = 0.1;
/// Less is not worth a write: metres, and the axle's turn.
const FINE: f32 = 0.002;
/// A wheel never goes farther than this from where it belongs.
const FAR: f32 = 0.8;

/// A car as it was drawn: the game's own bones and those shown for them.
pub struct Shown {
    /// The game's number for the car, to know it again.
    pub number: u32,
    pub own: Vec<Bone>,
    pub shown: Vec<Bone>,
}

/// A tyre before it was first moved, and the bone of its wheel then.
struct First {
    frame: Matrix,
    bone: Bone,
}

#[derive(Default)]
pub struct Tyres {
    cars: HashMap<(usize, u32), HashMap<u16, First>>,
}

fn axle(bone: &Bone) -> [f32; 3] {
    rows([bone[0], bone[1], bone[2], bone[3]])[0]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Where a tyre has to be for a wheel that is shown at `shown`: it goes along,
/// steers and leans, but does not roll. `None` when that makes no sense.
fn tread(frame: &Matrix, own: &Bone, shown: &Bone) -> Option<Matrix> {
    let way: [f32; 3] = std::array::from_fn(|i| shown[4 + i] - own[4 + i]);
    if !way.iter().all(|v| v.abs() < FAR) {
        return None;
    }
    let mut out = *frame;
    let same = (0..2).all(|i| (frame[3][i] - own[4 + i]).abs() < SAME);
    for i in 0..3 {
        out[3][i] = if same {
            shown[4 + i]
        } else {
            frame[3][i] + way[i]
        };
    }
    let (from, to) = (axle(own), axle(shown));
    let about = cross(from, to);
    let along: f32 = from.iter().zip(to).map(|(a, b)| a * b).sum();
    if along > 0.5 {
        for row in &mut out[..3] {
            let v = [row[0], row[1], row[2]];
            let once = cross(about, v);
            let twice = cross(about, once);
            for i in 0..3 {
                row[i] = v[i] + once[i] + twice[i] / (1.0 + along);
            }
        }
    }
    out.iter()
        .all(|r| r[..3].iter().all(|v| v.is_finite()))
        .then_some(out)
}

fn differs(a: &Matrix, b: &Matrix) -> bool {
    let mut both = a.iter().flatten().zip(b.iter().flatten());
    both.any(|(a, b)| (a - b).abs() > FINE)
}

impl Tyres {
    /// Puts the tyres of the cars drawn last to their wheels.
    ///
    /// # Safety
    /// In the frame's step, in place of the game's scripts.
    pub unsafe fn step(&mut self, drawn: HashMap<usize, Shown>) {
        if drawn.is_empty() && self.cars.is_empty() {
            return;
        }
        let live = unsafe { hook::everyone(hook::CARS) };
        let live: HashMap<usize, u32> = live
            .into_iter()
            .map(|c| (c.1 as usize, unsafe { hook::number_of(c.1) }))
            .collect();
        self.cars.retain(|c, _| live.get(&c.0) == Some(&c.1));
        for (car, shown) in drawn {
            if live.get(&car) != Some(&shown.number) {
                continue;
            }
            let vehicle = car as *const u8;
            let mut treads = unsafe { hook::treads(vehicle) };
            let new = !self.cars.contains_key(&(car, shown.number));
            let firsts = self.cars.entry((car, shown.number)).or_default();
            treads.retain_mut(|t| {
                let (Some(own), Some(to)) = (shown.own.get(t.bone), shown.shown.get(t.bone)) else {
                    return false;
                };
                let first = firsts.entry(t.part).or_insert(First {
                    frame: t.frame,
                    bone: *own,
                });
                let Some(frame) = tread(&first.frame, &first.bone, to) else {
                    return false;
                };
                // One look at each car that had them wrong is enough for the log.
                if new && (to[6] - own[6]).abs() > 0.05 {
                    let [x, y, z] = std::array::from_fn(|i| t.frame[3][i] - own[4 + i]);
                    crate::say(&format!(
                        "tyres: part {} of {car:x} was {x:.3} {y:.3} {z:.3} from its wheel, which is shown {:.3} higher",
                        t.part,
                        to[6] - own[6]
                    ));
                }
                let moves = differs(&t.frame, &frame);
                t.frame = frame;
                moves
            });
            if !treads.is_empty() {
                unsafe { hook::set_treads(vehicle, &treads) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bone(turn: [f32; 4], place: [f32; 3]) -> Bone {
        let mut b = [1.0; 12];
        b[..4].copy_from_slice(&turn);
        b[4..7].copy_from_slice(&place);
        b
    }

    const LEVEL: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

    fn at(place: [f32; 3]) -> Matrix {
        let [x, y, z] = place;
        [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [x, y, z, 0.0],
        ]
    }

    #[test]
    fn a_tyre_hangs_down_with_its_wheel() {
        let own = bone(LEVEL, [0.9, 1.5, 0.0]);
        let low = bone(LEVEL, [0.9, 1.5, -0.3]);
        let new = tread(&at([0.9, 1.5, 0.0]), &own, &low).unwrap();
        assert!(!differs(&new, &at([0.9, 1.5, -0.3])));
    }

    #[test]
    fn it_steers_but_does_not_roll() {
        let own = bone(LEVEL, [0.0; 3]);
        let half = std::f32::consts::FRAC_PI_4 / 2.0;
        let steers = bone([0.0, 0.0, half.sin(), half.cos()], [0.0; 3]);
        let new = tread(&at([0.0; 3]), &own, &steers).unwrap();
        assert!((new[0][1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
        let rolls = bone([half.sin(), 0.0, 0.0, half.cos()], [0.0; 3]);
        let new = tread(&at([0.0; 3]), &own, &rolls).unwrap();
        assert!(!differs(&new, &at([0.0; 3])));
    }

    #[test]
    fn a_wheel_that_is_gone_takes_no_tyre_along() {
        let own = bone(LEVEL, [0.0; 3]);
        let gone = bone(LEVEL, [0.0, 5.0, 0.0]);
        assert!(tread(&at([0.0; 3]), &own, &gone).is_none());
    }
}
