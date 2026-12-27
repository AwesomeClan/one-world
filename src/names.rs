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

/// The game may stand still for so long, and the name stays where it is.
const OLD: Duration = Duration::from_millis(400);
/// So long the head may be off the picture before the name goes: the game's
/// answer can fail for a frame or two.
const MISSED: Duration = Duration::from_millis(120);
/// Coordinates below are measured in a 1080p picture.
const SCALE: [f32; 2] = [1920., 1080.];
/// What moves less than this shakes; more than this is followed at once.
const SHAKES: f32 = 5.;

#[derive(Clone, Copy)]
struct Track {
    point: [f32; 2],
    /// When we were told last, and when that was a place.
    told: Instant,
    seen: Instant,
}

/// One for each frame of the game. Nothing is ever held back: a camera that
/// turns fast is no mistake.
fn update(track: &mut Option<Track>, next: [f32; 2], now: Instant) {
    if !next.iter().all(|v| (0.0..=1.0).contains(v)) {
        miss(track, now);
        return;
    }
    let point = match track.as_ref() {
        Some(t) => {
            let off = [next[0] - t.point[0], next[1] - t.point[1]];
            let far = (off[0] * SCALE[0]).hypot(off[1] * SCALE[1]);
            let part = (far / SHAKES).clamp(0.35, 1.);
            [t.point[0] + off[0] * part, t.point[1] + off[1] * part]
        }
        None => next,
    };
    *track = Some(Track {
        point,
        told: now,
        seen: now,
    });
}

fn miss(track: &mut Option<Track>, now: Instant) {
    if let Some(t) = track {
        t.told = now;
    }
    track.take_if(|t| now - t.seen >= MISSED);
}

/// `None` when the head is not on the picture right now.
pub fn head_at(spot: Option<[f32; 2]>) {
    let (mut track, now) = (locked(&SPOT), Instant::now());
    match spot {
        Some(point) => update(&mut track, point, now),
        None => miss(&mut track, now),
    }
}

/// Nobody is there to have a name.
pub fn no_head() {
    *locked(&SPOT) = None;
}

pub fn head() -> Option<[f32; 2]> {
    locked(&SPOT)
        .as_ref()
        .filter(|t| t.told.elapsed() < OLD)
        .map(|t| t.point)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_turn_is_followed_at_once() {
        let now = Instant::now();
        let mut track = None;
        for (i, x) in [0.2, 0.3, 0.25, 0.6].into_iter().enumerate() {
            update(
                &mut track,
                [x, 0.5],
                now + Duration::from_millis(33) * i as u32,
            );
            assert!((track.unwrap().point[0] - x).abs() < 1e-6);
        }
    }

    #[test]
    fn one_missed_frame_does_not_hide_it() {
        let now = Instant::now();
        let mut track = None;
        update(&mut track, [0.5; 2], now);
        miss(&mut track, now + Duration::from_millis(40));
        assert!(track.is_some());
        miss(&mut track, now + Duration::from_millis(200));
        assert!(track.is_none());
    }
}
