//! Our own body as the friend sees it, on our own screen. While the host is our
//! character we are somebody else for them, but this game still plays ours: its
//! story and its save know nobody else here. So another body goes where ours is
//! and has our pose whenever it is drawn, and ours is not shown meanwhile.
//! Nothing of the player changes: when we stop asking, the game shows them again
//! in the next frame by itself.

use crate::garage::Someone;
use crate::hook::{self, Handle};
use crate::stand_in::StandIn;
use crate::wardrobe::Wardrobe;
use crate::wire::Clothes;
use crate::{car, skeleton};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static ON: AtomicBool = AtomicBool::new(true);

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn turn() {
    let on = !ON.fetch_xor(true, Ordering::Relaxed);
    crate::say(&format!(
        "swap and twin: turned {}",
        if on { "on" } else { "off" }
    ));
}

/// It is made so far below us: nobody sees it come.
const BELOW: f32 = 40.0;
/// A body that does not take our pose for so long never will.
const MISFITS: Duration = Duration::from_secs(3);
/// The friend is gone for good: we are who we play again.
const ALONE: Duration = Duration::from_secs(60);
/// Between two looks at whether all of the clothes are on.
const LOOKS: Duration = Duration::from_secs(1);
/// The camera is in our head from the one on, and out of it from the other.
const CLOSE: f32 = 0.35;
const AWAY: f32 = 0.6;
const BACK: Duration = Duration::from_millis(300);
const MOST_SAID: u32 = 60;
/// Asked for so many frames in a row, and it was seen in every one of them.
const SEEN: u32 = 60;
const SHOWN: &str = "we see ourselves as the friend does";

/// How we are in this frame.
#[derive(Clone, Copy)]
pub struct Now {
    pub me: Someone,
    /// A scene shows our own body.
    pub own: bool,
    /// The friend is there.
    pub friend: bool,
}

/// Whom to draw in our pose, for the next frame.
#[derive(Clone, Copy)]
pub struct Drawn {
    pub id: u32,
    /// Our own body, only to be recognised until the next step.
    pub me: usize,
    pub me_id: u32,
}

pub struct Twin {
    body: StandIn,
    wardrobe: Wardrobe,
    who: Option<Handle>,
    /// Whether all they wear is on, and when that was looked at.
    whole: Option<(bool, Instant)>,
    /// It took our pose when it was drawn last.
    fits: bool,
    misfit: Option<Instant>,
    /// When the camera was last seen in our head.
    close: Option<Instant>,
    alone: Option<Instant>,
    /// For how many frames our own body was seen though it was not to be.
    seen: u32,
    /// The game does not hide our own body: no second one then.
    broken: bool,
    told: &'static str,
    said: u32,
}

impl Default for Twin {
    fn default() -> Self {
        Self {
            body: StandIn::ours(),
            wardrobe: Wardrobe::ours(),
            who: None,
            whole: None,
            fits: false,
            misfit: None,
            close: None,
            alone: None,
            seen: 0,
            broken: false,
            told: "",
            said: 0,
        }
    }
}

impl Twin {
    pub fn is_idle(&self) -> bool {
        self.who.is_none()
    }

    /// One frame. `guise`: whose body the friend sees and what that one wears,
    /// `fits`: whether it took our pose since the last time. Returns whom to
    /// draw in our pose.
    ///
    /// # Safety
    /// In place of the game's scripts step, with people of this frame, and
    /// nothing of the mod that is needed to draw is locked.
    pub unsafe fn step(
        &mut self,
        now: Option<Now>,
        guise: Option<&(u64, Clothes)>,
        fits: Option<bool>,
    ) -> Option<Drawn> {
        if now.is_some_and(|n| n.friend) {
            self.alone = None;
        }
        let friend = now.is_none_or(|n| n.friend);
        let gone = !friend && self.alone.get_or_insert_with(Instant::now).elapsed() >= ALONE;
        if is_on() && self.body.waits(now.is_none(), Instant::now()) {
            // No player for a moment: nothing of it is seen until they are back.
            if let Some(body) = self.who {
                let person = unsafe { hook::person(body) };
                if !person.is_null() {
                    unsafe { hook::unseen(person) };
                }
            }
            return None;
        }
        let wanted = now
            .zip(guise)
            .filter(|(_, g)| is_on() && !gone && !self.broken && self.body.can_be(g.0));
        let order = wanted.map(|(now, guise)| {
            let [x, y, z] = car::place_of(&unsafe { hook::matrix(now.me.person) });
            (guise.0, [x, y, z - BELOW])
        });
        let (person, work) = unsafe { self.body.step(order) };
        for make in work {
            unsafe { make.run() };
        }
        let twin = unsafe { crate::someone(person) };
        let (Some(twin), Some((now, guise))) = (twin, wanted) else {
            if self.who.take().is_some() {
                hook::leave_out(0);
                unsafe { self.wardrobe.step(None, None) };
                self.say("gone, we see our own body");
            }
            return None;
        };
        // For all else in the mod there is no such person.
        hook::leave_out(twin.id);
        if self.who != Some(twin.handle) {
            self.who = Some(twin.handle);
            (self.whole, self.fits, self.misfit) = (None, false, None);
            unsafe {
                hook::hold_body(twin.handle);
                hook::protect(twin.handle, true);
                hook::stand_still(twin.handle);
            }
        }
        unsafe { self.wardrobe.step(None, Some((twin, true, &guise.1))) };
        self.takes(fits);
        unsafe { self.check_hidden(now.me) };
        unsafe { Self::follow(twin, now.me) };
        let why = if !self.wardrobe.is_dressed() {
            "not dressed yet"
        } else if !self.is_whole(twin, guise.1.items.len()) {
            "not all of the clothes are on"
        } else if !self.fits {
            "not in our pose yet"
        } else if now.own {
            "a scene shows our own body"
        } else if unsafe { self.is_close(now.me) } {
            "the camera is in our head"
        } else if !unsafe { hook::unseen(now.me.person) } {
            "the game can't hide our own body"
        } else {
            SHOWN
        };
        if why != SHOWN {
            unsafe { hook::unseen(twin.person) };
        }
        self.say(why);
        Some(Drawn {
            id: twin.id,
            me: now.me.person as usize,
            me_id: now.me.id,
        })
    }

    fn say(&mut self, what: &'static str) {
        if self.told != what && self.said < MOST_SAID {
            self.said += 1;
            crate::say(&format!("twin: {what}"));
        }
        self.told = what;
    }

    /// Whether what we asked for in the last frame was done.
    unsafe fn check_hidden(&mut self, me: Someone) {
        if self.told != SHOWN || unsafe { hook::was_unseen(me.person) } {
            self.seen = 0;
            return;
        }
        self.seen += 1;
        if self.seen >= SEEN {
            self.broken = true;
            self.say("the game goes on showing our own body, so there is no second one");
        }
    }

    fn takes(&mut self, fits: Option<bool>) {
        match fits {
            Some(true) => (self.fits, self.misfit) = (true, None),
            Some(false) => {
                self.fits = false;
                if self.misfit.get_or_insert_with(Instant::now).elapsed() >= MISFITS {
                    self.misfit = None;
                    self.body.refuse("it does not take our pose");
                }
            }
            // Not drawn, so nothing new is known.
            None => {}
        }
    }

    /// It stands where we do, or the game would not draw it. What is left of the
    /// way is made up for when it is drawn.
    unsafe fn follow(twin: Someone, me: Someone) {
        unsafe {
            let there = hook::matrix(me.person);
            let place = car::place_of(&there);
            let from = car::place_of(&hook::matrix(twin.person));
            let far = skeleton::apart(from, place) >= crate::FAR;
            let heading = crate::heading_of(me.person);
            if hook::place(twin.person, place, heading, far)
                && let Some(lean) = car::lean_of(&there)
            {
                hook::lay(twin.person, place, lean);
            }
        }
    }

    /// Whether nearly all of it is on: what does not fit is left out by the game
    /// without a word.
    fn is_whole(&mut self, twin: Someone, asked: usize) -> bool {
        if let Some((is, _)) = self.whole.filter(|w| w.1.elapsed() < LOOKS) {
            return is;
        }
        let on = unsafe { hook::worn(twin.handle) }.map_or(0, |w| w.items.len());
        let is = on * 4 >= asked * 3;
        if self.whole.is_none_or(|w| w.0 != is) && self.said < MOST_SAID {
            self.said += 1;
            crate::say(&format!("twin: {on} of {asked} pieces are on"));
        }
        self.whole = Some((is, Instant::now()));
        is
    }

    /// Whether we look out of our own eyes: another head would be in the way.
    unsafe fn is_close(&mut self, me: Someone) -> bool {
        let [x, y, z] = car::place_of(&unsafe { hook::matrix(me.person) });
        let eye = unsafe { hook::eye() };
        // From where somebody sits to the head of one who stands.
        let up = eye[2].clamp(z + 0.2, z + 0.75);
        let away = skeleton::apart(eye, [x, y, up]);
        if away < CLOSE || self.close.is_some() && away < AWAY {
            self.close = Some(Instant::now());
        }
        self.close.take_if(|t| t.elapsed() >= BACK);
        self.close.is_some()
    }
}
