//! When the friend's body is a second player for the game, and when it is not.

use crate::garage::Someone;
use crate::hook::{self, hook_player};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(true);

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn turn() {
    let on = !ON.fetch_xor(true, Ordering::Relaxed);
    crate::say(&format!(
        "second player: turned {}",
        if on { "on" } else { "off" }
    ));
}

/// A body has to stay the friend's for so long first.
const STAYS: Duration = Duration::from_secs(3);
/// And one that could not be a player is not asked again before.
const AGAIN: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Second {
    /// Whose body it is now, and since when.
    body: Option<(u32, Instant)>,
    refused: Option<(u32, Instant)>,
}

/// Whatever the police here have on this body is over.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn forgive(who: hook::Handle) {
    unsafe {
        if hook::record(who).is_some_and(|r| r.stars > 0) {
            hook::put_stars(who, 0);
        }
    }
}

static SECOND: Mutex<Option<Second>> = Mutex::new(None);

/// See `Second::step`.
///
/// # Safety
/// In place of the game's scripts step, and nothing of the mod is locked: the
/// game tells all parts of a body whose it is.
pub unsafe fn step(body: Option<Someone>, host: bool) {
    let mut second = SECOND.lock().unwrap_or_else(PoisonError::into_inner);
    unsafe { second.get_or_insert_default().step(body, host) };
}

impl Second {
    /// Whether this body is to be made a player now.
    pub fn due(&mut self, body: Option<u32>, now: Instant) -> bool {
        let Some(id) = body else {
            self.body = None;
            return false;
        };
        let (_, since) = *self.body.insert(
            self.body
                .filter(|(known, _)| *known == id)
                .unwrap_or((id, now)),
        );
        let refused = |(who, at): (u32, Instant)| who == id && now - at < AGAIN;
        now - since >= STAYS && !self.refused.is_some_and(refused)
    }

    /// `body`: the friend's, alive, and no story has a say in it. `host`: the
    /// police are ours.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn step(&mut self, body: Option<Someone>, host: bool) {
        let now = Instant::now();
        let body = body.filter(|b| is_on() && unsafe { hook::person(b.handle) } == b.person);
        let is = hook_player::second();
        if is != 0 && body.is_none_or(|b| b.person as usize != is) {
            unsafe { hook_player::end_second() };
            crate::say("second player: the friend's body is an ordinary one again");
        }
        // What the host does here is known to the host's police already.
        if !host && let Some(body) = body.filter(|_| hook_player::second() != 0) {
            unsafe { forgive(body.handle) };
        }
        let due = self.due(body.map(|b| b.id), now);
        let Some(body) = body.filter(|_| due && hook_player::second() == 0) else {
            return;
        };
        match unsafe { hook_player::make_second(body.person) } {
            Ok(()) => {
                // The game set its own ways for players anew.
                unsafe {
                    hook::mirror_body(body.handle);
                    if hook::vehicle_of(body.id).is_null() {
                        hook::stand_still(body.handle);
                    }
                }
                let record = unsafe { hook::record(body.handle) };
                crate::say(&format!(
                    "second player: the friend's body {} is a player now, police record {record:?}",
                    body.id
                ));
            }
            Err(why) => {
                self.refused = Some((body.id, now));
                crate::say(&format!("second player: not possible, {why}"));
            }
        }
    }
}
