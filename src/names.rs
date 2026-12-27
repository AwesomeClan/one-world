//! What the two players call themselves. Everybody picks their own name in the
//! menu; it is kept in a file next to the mod, goes to the other side, and is
//! shown above the head there.

use std::sync::{Mutex, MutexGuard, PoisonError};

/// Letters in a name, and bytes of them on the way.
pub const LONGEST: usize = 16;
const MOST_BYTES: usize = LONGEST * 4;
const FILE: &str = "one-world-my-name.txt";

static MINE: Mutex<String> = Mutex::new(String::new());
static THEIRS: Mutex<String> = Mutex::new(String::new());
/// Where on the screen the friend's head is, and when that was.
static SPOT: Mutex<Option<([f32; 2], std::time::Instant)>> = Mutex::new(None);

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

/// The friend's head is there on the screen now, from 0 to 1.
pub fn head_at(spot: Option<[f32; 2]>) {
    *locked(&SPOT) = spot.map(|s| (s, std::time::Instant::now()));
}

/// Not when it is old: the game stands still or shows nobody.
pub fn head() -> Option<[f32; 2]> {
    const OLD: std::time::Duration = std::time::Duration::from_millis(250);
    let spot = *locked(&SPOT);
    spot.filter(|s| s.1.elapsed() < OLD).map(|s| s.0)
}
