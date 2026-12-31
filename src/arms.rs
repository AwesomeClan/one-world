//! The guest's own weapons and bullets: what they had the last time instead of
//! what the host's save has.

use crate::garage::Someone;
use crate::hook::hook_guns::{self as guns, Arm, Owned};
use crate::hook::{self, Handle};
use crate::say;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arms {
    pub guns: Vec<Arm>,
    /// Kinds of bullets and how many.
    pub bullets: Vec<[u32; 2]>,
}

/// More than anybody carries, for what a file may say.
pub const MOST_GUNS: usize = 200;
pub const MOST_BULLETS: u32 = 100_000;

/// The numbers of weapons that are made for us, away from those of the friend.
pub const OURS: u32 = 0xFFFF_0000;
/// The game needs a moment for each.
const EACH: Duration = Duration::from_millis(500);
const LATE: Duration = Duration::from_secs(15);
/// What was only made to be copied goes after that.
const COPIED: Duration = Duration::from_secs(2);
/// Metres below us, where nobody sees them.
const BELOW: f32 = 40.0;

/// What is there too much, and what is missing.
pub fn compare(have: &[Owned], want: &[Arm]) -> (Vec<[u32; 4]>, Vec<Arm>) {
    let mut missing = want.to_vec();
    let mut extra = Vec::new();
    for one in have {
        match missing.iter().position(|m| *m == one.arm) {
            Some(at) => {
                missing.swap_remove(at);
            }
            None => extra.push(one.id),
        }
    }
    (extra, missing)
}

struct Made {
    number: u32,
    arm: Arm,
    since: Instant,
}

#[derive(Default)]
pub struct Back {
    want: Option<Arms>,
    /// Still to be given, once it is known what is missing.
    missing: Option<Vec<Arm>>,
    waits: Option<Made>,
    /// Only there to be copied.
    copied: Vec<(Handle, Instant)>,
    /// What the game did not take: kept for the next time.
    lost: Vec<Arm>,
    last: Option<Instant>,
    numbers: u32,
    /// Nothing at all was there the last time we looked.
    bare: bool,
}

impl Back {
    pub fn begin(&mut self, want: Option<Arms>) {
        let copied = std::mem::take(&mut self.copied);
        *self = Back {
            want,
            copied,
            numbers: self.numbers,
            ..Back::default()
        };
    }

    /// Everything is as it was the last time, and may be kept.
    fn is_done(&self) -> bool {
        self.want.is_none()
    }

    /// # Safety
    /// In place of the game's scripts step, with a person of this frame.
    pub unsafe fn step(&mut self, me: Someone) {
        unsafe {
            for (number, thing) in hook::made_guns(|n| n >= OURS) {
                match self.waits.take_if(|w| w.number == number) {
                    Some(made) => {
                        let done = guns::own_gun(me.handle, made.arm.kind, Some(thing), 0);
                        self.given(made.arm, done);
                    }
                    // Too late.
                    None => say("me: a weapon came too late"),
                }
                self.copied.push((thing, Instant::now()));
            }
            self.copied.retain(|(thing, since)| {
                if since.elapsed() < COPIED {
                    return true;
                }
                // Unless the game took this very one.
                if !hook::object(*thing).is_null() && !hook::hangs_on(*thing, me.handle) {
                    hook::delete_object(*thing);
                }
                false
            });
            if let Some(late) = self.waits.take_if(|w| w.since.elapsed() >= LATE) {
                // Rather without its parts than not at all.
                let done = guns::own_gun(me.handle, late.arm.kind, None, 0);
                self.given(late.arm, done);
            }
            if self.waits.is_some() || self.last.is_some_and(|t| t.elapsed() < EACH) {
                return;
            }
            self.last = Some(Instant::now());
            self.go_on(me);
        }
    }

    fn given(&mut self, arm: Arm, done: bool) {
        if !done {
            say(&format!(
                "me: the weapon {:08x} did not come back",
                arm.kind
            ));
            self.lost.push(arm);
        }
    }

    unsafe fn go_on(&mut self, me: Someone) {
        let Some(want) = &self.want else { return };
        unsafe {
            let Some(missing) = &mut self.missing else {
                let Some((have, _)) = guns::arms(me.person) else {
                    return;
                };
                let (extra, missing) = compare(&have, &want.guns);
                say(&format!(
                    "me: weapons from last time {}, here {}, {} go and {} come",
                    want.guns.len(),
                    have.len(),
                    extra.len(),
                    missing.len()
                ));
                extra
                    .into_iter()
                    .for_each(|id| guns::take_gun(me.handle, id));
                self.missing = Some(missing);
                return;
            };
            if let Some(arm) = missing.pop() {
                if arm.parts.is_empty() {
                    // Of what is thrown there has to be one.
                    let done = guns::own_gun(me.handle, arm.kind, None, 1);
                    self.given(arm, done);
                    return;
                }
                self.numbers = (self.numbers + 1) % 0xFFFF;
                let number = OURS + self.numbers;
                let [x, y, z] = crate::car::place_of(&hook::matrix(me.person));
                if hook::order_parts(number, [x, y, z - BELOW], (arm.kind, 0), &arm.parts, false) {
                    self.waits = Some(Made {
                        number,
                        arm,
                        since: Instant::now(),
                    });
                } else {
                    let done = guns::own_gun(me.handle, arm.kind, None, 0);
                    self.given(arm, done);
                }
                return;
            }
            let Some((_, kinds)) = guns::arms(me.person) else {
                return;
            };
            for [kind, many] in &want.bullets {
                guns::set_bullets(me.handle, *kind, *many);
            }
            for kind in kinds {
                if want.bullets.iter().all(|b| b[0] != kind) {
                    guns::set_bullets(me.handle, kind, 0);
                }
            }
            say("me: the weapons and bullets from last time are back");
            self.want = None;
        }
    }

    /// What to keep for the next time, `None` while that is not known.
    ///
    /// # Safety
    /// See `step`.
    pub unsafe fn now(&mut self, me: Someone, before: Option<&Arms>) -> Option<Arms> {
        if !self.is_done() {
            return None;
        }
        unsafe {
            let (have, kinds) = guns::arms(me.person)?;
            let bare = have.is_empty() && before.is_some_and(|b| !b.guns.is_empty());
            // Once may be a moment of the game's in which nothing is there.
            if bare && !std::mem::replace(&mut self.bare, true) {
                return None;
            }
            self.bare = bare;
            let mut all: Vec<Arm> = have.into_iter().map(|h| h.arm).collect();
            all.extend(self.lost.iter().cloned());
            all.sort_by(|a, b| (a.kind, &a.parts).cmp(&(b.kind, &b.parts)));
            all.truncate(MOST_GUNS);
            let count = |kind: u32| [kind, guns::bullets(me.handle, kind).min(MOST_BULLETS)];
            let bullets = kinds.into_iter().map(count).filter(|b| b[1] != 0);
            Some(Arms {
                guns: all,
                bullets: bullets.take(MOST_GUNS).collect(),
            })
        }
    }
}
