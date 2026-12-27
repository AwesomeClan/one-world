//! Groans and screams: whoever gets hurt does so in the game that decides
//! about them, and the other one has them do the same, unless the hit they
//! know there already made them.

use crate::hook;
use crate::say;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// One that is told and one they gave by themselves within this are the same.
const SAME: Duration = Duration::from_millis(900);
/// For the same person not more often than this.
const APART: Duration = Duration::from_millis(400);
const MOST_SECOND: u32 = 12;
/// What scripts may ask for goes up to here.
pub const KINDS: u32 = 14;

/// A sound of pain: which kind, and how much it hurt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pain {
    pub kind: u8,
    pub hurt: f32,
}

#[derive(Default)]
pub struct Voices {
    /// Whom we heard here last, by their number in this game.
    here: HashMap<u32, Instant>,
    told: HashMap<u32, Instant>,
    /// Told ones wait a moment for the hit that makes them here anyway.
    waits: Vec<(u32, u32, Pain, Instant)>,
    second: Option<(Instant, u32)>,
}

/// How long a told one waits.
const WAIT: Duration = Duration::from_millis(120);

fn note(text: &str) {
    say(&format!("voice {}: {text}", crate::link_time()));
}

impl Voices {
    /// Somebody groaned here. `who` is their name for both games when it is
    /// this one that decides about them. Whether to tell it.
    pub fn groaned(&mut self, person: u32, who: Option<u32>, pain: Pain, now: Instant) -> bool {
        self.here.retain(|_, t| now.duration_since(*t) < SAME);
        self.here.insert(person, now);
        self.waits.retain(|w| w.0 != person);
        self.told.retain(|_, t| now.duration_since(*t) < APART);
        let Some(who) = who else { return false };
        if u32::from(pain.kind) >= KINDS || self.told.contains_key(&who) {
            return false;
        }
        let (since, many) = self
            .second
            .filter(|s| now.duration_since(s.0).as_secs() == 0)
            .unwrap_or((now, 0));
        self.second = Some((since, many + 1));
        if many >= MOST_SECOND {
            return false;
        }
        self.told.insert(who, now);
        note(&format!(
            "{who:x} groans, kind {}, hurt {:.0}; told",
            pain.kind, pain.hurt
        ));
        true
    }

    /// Whether they groaned a moment ago: what they said last is still the same
    /// then, and nobody said it again.
    pub fn just(&self, person: u32) -> bool {
        self.here.get(&person).is_some_and(|t| t.elapsed() < SAME)
    }

    pub fn heard(&mut self, person: u32, who: u32, pain: Pain, now: Instant) {
        let known = self.here.get(&person);
        if known.is_some_and(|t| now.duration_since(*t) < SAME) {
            return;
        }
        if self.waits.len() < 32 {
            self.waits.push((person, who, pain, now));
        }
    }

    /// Those that nobody made here in the meantime.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn step(&mut self, now: Instant) {
        let due = |w: &(u32, u32, Pain, Instant)| now.duration_since(w.3) >= WAIT;
        let (due, wait) = std::mem::take(&mut self.waits).into_iter().partition(due);
        self.waits = wait;
        for (person, who, pain, _) in due {
            let one = unsafe { hook::by_number(person) };
            if one.is_null() {
                note(&format!("NOT DONE: {who:x} groans there, but is gone here"));
                continue;
            }
            unsafe { hook::groan(hook::handle(one), pain) };
            self.here.insert(person, now);
            note(&format!("{who:x} groans here too, kind {}", pain.kind));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUCH: Pain = Pain {
        kind: 3,
        hurt: 20.0,
    };

    #[test]
    fn a_hit_both_games_know_is_heard_once() {
        let now = Instant::now();
        let mut voices = Voices::default();
        assert!(!voices.groaned(7, None, OUCH, now));
        voices.heard(7, 1, OUCH, now + Duration::from_millis(200));
        assert!(voices.waits.is_empty());
        // Or the other way round: told first.
        voices.heard(8, 2, OUCH, now);
        assert_eq!(voices.waits.len(), 1);
        voices.groaned(8, None, OUCH, now + Duration::from_millis(50));
        assert!(voices.waits.is_empty());
    }

    #[test]
    fn nobody_is_told_of_too_often() {
        let now = Instant::now();
        let mut voices = Voices::default();
        assert!(voices.groaned(7, Some(1), OUCH, now));
        assert!(!voices.groaned(7, Some(1), OUCH, now + Duration::from_millis(100)));
        assert!(voices.groaned(7, Some(1), OUCH, now + Duration::from_millis(500)));
    }
}
