//! Where a car is and how it is turned, for the network and for the game.

use crate::fight::Hurt;
use crate::skeleton::metres;
use crate::wire::Reader;

/// One car, known by the same number on both PCs. Whoever sits at the wheel
/// says where it is; the other game only shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Car {
    pub id: u32,
    /// The game's number for the model's name.
    pub model: u64,
    pub place: [f32; 3],
    /// x, y, z, w, of length one.
    pub turn: [f32; 4],
    pub look: Look,
    pub hurt: Hurt,
    pub lamps: Lamps,
}

/// Which groups of lamps are on, by the game's own numbers, the siren,
/// whether the engine runs, the radio's station, 0 when it is off, and
/// how much dust and mud is on it, 15 at most, and whether the horn sounds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lamps {
    pub on: u64,
    pub siren: u8,
    pub engine: bool,
    pub radio: u32,
    pub dirt: [u8; 2],
    pub horn: bool,
}

impl Lamps {
    /// Most cars have nothing on by day.
    pub fn pack(&self, out: &mut Vec<u8>) {
        let more = u8::from(self.radio != 0) << 5
            | u8::from(self.dirt != [0; 2]) << 6
            | u8::from(self.horn) << 7;
        out.push(self.siren & 7 | u8::from(self.on != 0) << 3 | u8::from(self.engine) << 4 | more);
        if self.on != 0 {
            out.extend(self.on.to_le_bytes());
        }
        if self.radio != 0 {
            out.extend(self.radio.to_le_bytes());
        }
        if self.dirt != [0; 2] {
            out.push(self.dirt[0] & 15 | self.dirt[1] << 4);
        }
    }

    pub(crate) fn read(r: &mut Reader) -> Option<Lamps> {
        let how = r.byte().filter(|b| b & 7 < 6)?;
        let on = if how & 8 != 0 {
            u64::from_le_bytes(r.take()?)
        } else {
            0
        };
        let radio = if how & 32 != 0 {
            u32::from_le_bytes(r.take()?)
        } else {
            0
        };
        let dirt = if how & 64 != 0 { r.byte()? } else { 0 };
        Some(Lamps {
            dirt: [dirt & 15, dirt >> 4],
            radio,
            on,
            siren: how & 7,
            engine: how & 16 != 0,
            horn: how & 128 != 0,
        })
    }
}

/// What a car looks like, as the game writes it down for a new one: its group
/// of looks, colours and so on.
pub type Look = [u32; 19];
/// Where the ready-made look is in there, 0 for none.
pub const PRESET: usize = 18;

/// Which car, and the game's number of the seat: -1 is at the wheel.
pub type Seat = (u32, i8);
pub const WHEEL: i8 = -1;

type Rows = [[f32; 3]; 3];

/// The four rows the game keeps for everything in the world: right, forward,
/// up and place.
pub type Matrix = [[f32; 4]; 4];

fn three(v: [f32; 4]) -> [f32; 3] {
    [v[0], v[1], v[2]]
}

pub fn place_of(m: &Matrix) -> [f32; 3] {
    metres(m[3])
}

/// A place the way the game keeps it: the reverse of `metres`.
pub fn packed([x, y, z]: [f32; 3]) -> [f32; 4] {
    let [cx, cy] = [x, y].map(|v| (v / 32.0).round() as i16);
    let cell = u32::from(cx as u16) | u32::from(cy as u16) << 16;
    [
        x - f32::from(cx) * 32.0,
        y - f32::from(cy) * 32.0,
        z,
        f32::from_bits(cell),
    ]
}

pub fn turn_of(m: &Matrix) -> [f32; 4] {
    let [a, b, c] = [m[0], m[1], m[2]].map(three);
    // The largest of the four is worked out first, it divides the others.
    let sizes = [
        1.0 + a[0] - b[1] - c[2],
        1.0 - a[0] + b[1] - c[2],
        1.0 - a[0] - b[1] + c[2],
        1.0 + a[0] + b[1] + c[2],
    ];
    let most = (0..4)
        .max_by(|i, j| sizes[*i].total_cmp(&sizes[*j]))
        .unwrap_or(3);
    let (yz, zx, xy) = (b[2] + c[1], c[0] + a[2], a[1] + b[0]);
    let (wx, wy, wz) = (b[2] - c[1], c[0] - a[2], a[1] - b[0]);
    let q = match most {
        0 => [sizes[0], xy, zx, wx],
        1 => [xy, sizes[1], yz, wy],
        2 => [zx, yz, sizes[2], wz],
        _ => [wx, wy, wz, sizes[3]],
    };
    normal(q).unwrap_or([0.0, 0.0, 0.0, 1.0])
}

/// The turn of somebody who does not stand upright.
pub fn lean_of(m: &Matrix) -> Option<[f32; 4]> {
    (m[2][2] < 0.995).then(|| turn_of(m))
}

pub fn normal(q: [f32; 4]) -> Option<[f32; 4]> {
    let size = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    (size.is_finite() && size > 1e-3).then(|| q.map(|v| v / size))
}

fn rows([x, y, z, w]: [f32; 4]) -> Rows {
    [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y + z * w),
            2.0 * (x * z - y * w),
        ],
        [
            2.0 * (x * y - z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z + x * w),
        ],
        [
            2.0 * (x * z + y * w),
            2.0 * (y * z - x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ]
}

/// `old` with another place and turn. The spare lanes stay as they are.
pub fn moved(old: &Matrix, place: [f32; 3], turn: [f32; 4]) -> Matrix {
    let mut out = *old;
    for (to, from) in out.iter_mut().zip(rows(turn)) {
        to[..3].copy_from_slice(&from);
    }
    out[3] = packed(place);
    out
}

/// Someone who sits in a car that goes from `before` to `after`.
pub fn carried(rider: &Matrix, before: &Matrix, after: &Matrix) -> Matrix {
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // Into the car's own directions, and out again in the new ones.
    let turned = |v: [f32; 3]| {
        let own = [0, 1, 2].map(|i| dot(v, three(before[i])));
        [0, 1, 2].map(|k| (0..3).map(|i| own[i] * after[i][k]).sum::<f32>())
    };
    let mut out = *rider;
    for i in 0..3 {
        out[i][..3].copy_from_slice(&turned(three(rider[i])));
    }
    let (from, seat, to) = (place_of(before), place_of(rider), place_of(after));
    let away = turned([0, 1, 2].map(|i| seat[i] - from[i]));
    out[3] = packed([0, 1, 2].map(|i| to[i] + away[i]));
    out
}

pub fn turn_between(a: [f32; 4], b: [f32; 4], part: f32) -> [f32; 4] {
    // A turn and its negative are the same: take the short way.
    let same: f32 = (0..4).map(|i| a[i] * b[i]).sum();
    let sign = if same < 0.0 { -1.0 } else { 1.0 };
    normal([0, 1, 2, 3].map(|i| a[i] + (b[i] * sign - a[i]) * part)).unwrap_or(a)
}
