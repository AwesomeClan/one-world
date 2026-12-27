//! What the two players call themselves. Everybody picks their own name in the
//! menu; it is kept in a file next to the mod, goes to the other side, and is
//! shown above the head there.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Letters in a name, and bytes of them on the way.
pub const LONGEST: usize = 16;
const MOST_BYTES: usize = LONGEST * 4;
const FILE: &str = "one-world-my-name.txt";

static MINE: Mutex<String> = Mutex::new(String::new());
static THEIRS: Mutex<String> = Mutex::new(String::new());
/// Where on the screen the friend's head is, and when that was.
static SPOT: Mutex<Option<Track>> = Mutex::new(None);

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// As it may be shown: one line, not too long. `None` when nothing is left.
pub fn clean(text: &str) -> Option<String> {
    let text = crate::chat::clean(text)?;
    let text: String = text.chars().take(LONGEST).collect();
    Some(text.trim_end().to_owned())
}

pub fn load() {
    let text = std::fs::read_to_string(crate::beside_dll(FILE)).unwrap_or_default();
    let line = text.trim_start_matches('\u{feff}').lines().next();
    *locked(&MINE) = line.and_then(clean).unwrap_or_default();
}

/// Empty when none was picked.
pub fn mine() -> String {
    locked(&MINE).clone()
}

pub fn pick(text: &str) {
    let Some(name) = clean(text) else {
        return;
    };
    if let Err(e) = std::fs::write(crate::beside_dll(FILE), &name) {
        crate::say(&format!("our name can't be kept: {e}"));
    }
    crate::say("we picked a name");
    *locked(&MINE) = name;
}

/// The friend's, as they sent it.
pub fn heard(bytes: &[u8]) {
    let Some(name) = std::str::from_utf8(bytes)
        .ok()
        .filter(|t| t.len() <= MOST_BYTES)
        .and_then(clean)
    else {
        return;
    };
    let mut theirs = locked(&THEIRS);
    if *theirs != name {
        *theirs = name;
        crate::say("the friend has a name now");
    }
}

/// What the friend calls themselves, else `other`.
pub fn theirs(other: &str) -> String {
    let theirs = locked(&THEIRS);
    match theirs.is_empty() {
        true => other.to_owned(),
        false => theirs.clone(),
    }
}

/// One update per game frame. Polling the overlay more often must not
/// change the motion. Coordinates below are measured in a 1080p picture.
const OLD: Duration = Duration::from_millis(110);
const SCALE: [f32; 2] = [1920., 1080.];

#[derive(Clone, Copy)]
struct Track {
    point: [f32; 2],
    last: Instant,
    jump: Option<[f32; 2]>,
    pan: [f32; 2],
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]) * SCALE[0]).hypot((a[1] - b[1]) * SCALE[1])
}

fn update(track: &mut Option<Track>, next: [f32; 2], now: Instant) {
    if !next.iter().all(|v| (0.0..=1.0).contains(v)) {
        *track = None;
        return;
    }
    let Some(t) = track.as_mut().filter(|t| now.duration_since(t.last) < OLD) else {
        *track = Some(Track {
            point: next,
            last: now,
            jump: None,
            pan: [0.; 2],
        });
        return;
    };
    let d = distance(t.point, next);
    // Ignore a single wild projection. A camera cut or a fast pan
    // is confirmed by the next frame in the same direction.
    let delta = [next[0] - t.point[0], next[1] - t.point[1]];
    let continuing = distance(delta, t.pan) < d * 0.65;
    if d > 18. && !continuing {
        let confirmed = t
            .jump
            .is_some_and(|p| distance(next, p) < d.max(distance(p, t.point)));
        if confirmed {
            let p = t.jump.unwrap_or(t.point);
            t.pan = [next[0] - p[0], next[1] - p[1]];
            t.point = next;
            t.last = now;
            t.jump = None;
        } else {
            t.jump = Some(next);
        }
        return;
    }
    t.jump = None;
    t.pan = delta;
    let dt = now.duration_since(t.last).as_secs_f32();
    t.last = now;
    // Rest within a small radius, ease small movements and follow pans
    // immediately. The lag is capped at three reference pixels.
    if d <= 1.5 {
        return;
    }
    let tau = 0.045 / (1. + (d / 6.).powi(2));
    let fraction = (1. - (-dt / tau).exp()).max(1. - 3. / d);
    for (v, target) in t.point.iter_mut().zip(next) {
        *v += (target - *v) * fraction;
    }
}

pub fn head_at(spot: Option<[f32; 2]>) {
    let mut track = locked(&SPOT);
    match spot {
        Some(point) => update(&mut track, point, Instant::now()),
        None => *track = None,
    }
}

pub fn head() -> Option<[f32; 2]> {
    locked(&SPOT)
        .as_ref()
        .filter(|t| t.last.elapsed() < OLD)
        .map(|t| t.point)
}
