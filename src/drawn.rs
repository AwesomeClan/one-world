//! The friend's health as a picture with soft edges, as the game draws our own.

use crate::bars::{Bars, LONGEST};

type Point = [f32; 2];
type Color = [f32; 3];

/// In pixels of a screen 1080 high, measured in a picture of the game.
pub const WIDE: f32 = ROW_LEFT + LONGEST + 4.0;
pub const HIGH: f32 = 50.0;
/// The name's place and how tall its letters are.
pub const NAME: [f32; 3] = [1.0, 0.0, 17.0];
const FIRST: f32 = 34.0;
const ROUND: Point = [13.7, 12.0];
const ROW_LEFT: f32 = 31.5;
const TALL: f32 = 13.0;
const EDGE: f32 = 1.2;

const DARK: Color = [0.10, 0.08, 0.11];
const DISC: Color = [0.224, 0.224, 0.224];
const RED: Color = [0.93, 0.16, 0.18];
/// As the phone writes it.
const ORANGE: Color = [0.96, 0.58, 0.16];
const PINK: Color = [0.910, 0.663, 0.757];

/// Seen from the middle of the disc.
fn heart([x, y]: Point) -> bool {
    let (x, y) = (x.abs() / 5.7, -(y - 0.6) / 5.4);
    let round = x * x + y * y - 1.0;
    round.powi(3) < 1.6 * x * x * y.powi(3)
}

/// What is at a point, and how much it covers what is behind.
fn at(bars: &Bars, [x, y]: Point) -> Option<(Color, f32)> {
    let [long, full] = [bars.long, bars.full].map(|v| v as f32);
    let from = [x - ROUND[0], y - FIRST];
    let color = if bars.hit || bars.low { RED } else { PINK };
    if from[0].hypot(from[1]) <= ROUND[1] {
        return Some((if heart(from) { color } else { DISC }, 1.0));
    }
    let along = x - ROW_LEFT;
    let off = from[1].abs() - TALL / 2.0;
    if off > EDGE || along < -EDGE || along > long + EDGE {
        return None;
    }
    if off > 0.0 || along < 0.0 || along > long {
        return Some((DARK, 0.9));
    }
    // It is in two halves.
    if (along - long / 2.0).abs() < 1.0 {
        return Some((DARK, 0.9));
    }
    match along <= full {
        true => Some((color, 1.0)),
        false => Some((DARK, 0.55)),
    }
}

/// How big the picture is.
pub fn size(scale: f32) -> [i32; 2] {
    [WIDE, HIGH].map(|v| (v * scale).ceil() as i32)
}

/// Blue, green, red and cover for each pixel, as Windows wants it. `name` says
/// how much of each pixel the letters cover, of 255, and `status` the same for
/// the word after it.
pub fn picture(bars: &Bars, scale: f32, name: &[u8], status: &[u8]) -> Vec<u8> {
    const FINE: usize = 4;
    let [wide, high] = size(scale).map(|v| v as usize);
    let mut out = Vec::with_capacity(wide * high * 4);
    let white: Color = if bars.hit { RED } else { [1.0; 3] };
    let letter = |of: &[u8], x: usize, y: usize| {
        let at = of.get(y * wide + x);
        at.map_or(0.0, |v| f32::from(*v) / 255.0)
    };
    let both = |x: usize, y: usize| letter(name, x, y).max(letter(status, x, y));
    for y in 0..high {
        for x in 0..wide {
            let mut sum = [0.0f32; 4];
            for i in 0..FINE * FINE {
                let fine = |v: usize, i: usize| (v as f32 + (i as f32 + 0.5) / FINE as f32) / scale;
                let spot = [fine(x, i % FINE), fine(y, i / FINE)];
                if let Some((color, cover)) = at(bars, spot) {
                    (0..3).for_each(|c| sum[c] += color[c] * cover);
                    sum[3] += cover;
                }
            }
            let mut sum = sum.map(|v| v / (FINE * FINE) as f32);
            // The shadow of the letters, then the letters.
            let shade = match x > 0 && y > 0 {
                true => both(x - 1, y - 1).max(both(x, y - 1)) * 0.8,
                false => 0.0,
            };
            let over = letter(name, x, y);
            let after = letter(status, x, y);
            for (color, cover) in [([0.0; 3], shade), (white, over), (ORANGE, after)] {
                (0..3).for_each(|c| sum[c] = sum[c] * (1.0 - cover) + color[c] * cover);
                sum[3] = sum[3] * (1.0 - cover) + cover;
            }
            let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
            out.extend([sum[2], sum[1], sum[0], sum[3]].map(byte));
        }
    }
    out
}
