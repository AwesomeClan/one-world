//! A body of the friend's own, for while the story keeps the other main
//! character to itself: someone new with the right looks.

use crate::hook::{self, Handle};
use std::time::{Duration, Instant};

/// A body that was ordered and did not come.
const LATE: Duration = Duration::from_secs(10);
/// How long a body waits while nothing comes from the friend: a new one can
/// take longer than the game hung.
const PATIENCE: Duration = Duration::from_secs(5);

pub enum Make {
    Load(u64),
    Order(u32, u64, [f32; 3]),
    Delete(Handle),
}

impl Make {
    /// # Safety
    /// In the frame it was made in, in place of the game's scripts step.
    pub unsafe fn run(self) {
        unsafe {
            match self {
                Make::Load(model) => hook::load_model(model),
                Make::Order(number, model, place) => {
                    if !hook::order_person(number, model, place) {
                        crate::say("the game can't make a body for the friend now");
                    }
                }
                Make::Delete(body) => hook::delete_person(body),
            }
        }
    }
}

/// The numbers of the orders that still count. A slow PC brings a body after
/// the next one was ordered already, and it is as good.
#[derive(Default)]
pub struct Orders {
    last: u32,
    many: u32,
}

impl Orders {
    pub fn another(&mut self) -> u32 {
        self.last = self.last.wrapping_add(1);
        self.many += 1;
        self.last
    }

    pub fn has(&self, number: u32) -> bool {
        self.last.wrapping_sub(number) < self.many
    }

    /// What is still on its way is not for us any more.
    pub fn forget(&mut self) {
        self.many = 0;
    }
}

#[derive(Default)]
pub struct StandIn {
    /// Whose looks the body has.
    character: u32,
    body: Option<Handle>,
    ordered: Option<Instant>,
    orders: Orders,
    /// Since when we don't know where the friend is.
    unsure: Option<Instant>,
}

impl StandIn {
    /// Whether what we have stays through a frame in which we don't know where
    /// the friend is.
    pub fn waits(&mut self, unsure: bool, now: Instant) -> bool {
        if !unsure {
            self.unsure = None;
            return false;
        }
        now - *self.unsure.get_or_insert(now) < PATIENCE
    }

    /// One frame: the body if it is there, and what has to be done.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn step(&mut self, wanted: Option<(u32, [f32; 3])>) -> (*const u8, Vec<Make>) {
        let mut work = Vec::new();
        let character = wanted.map_or(0, |w| w.0);
        if character != self.character {
            work.extend(self.body.take().map(Make::Delete));
            self.character = character;
            self.ordered = None;
            // What is still on its way is not for us any more.
            self.orders.forget();
        }
        if let Some((number, why)) = hook::failed_person().filter(|f| self.orders.has(f.0)) {
            crate::say(&format!(
                "the friend's body {number} did not come, reason {why}"
            ));
        }
        for (number, handle) in hook::made_people() {
            if self.orders.has(number) && wanted.is_some() && self.body.is_none() {
                self.body = Some(handle);
                crate::say(&format!("the friend's body {number} is here"));
                self.ordered = None;
            } else {
                work.push(Make::Delete(handle));
            }
        }
        let Some((_, place)) = wanted else {
            return (std::ptr::null(), work);
        };
        if let Some(body) = self.body {
            let person = unsafe { hook::person(body) };
            if !person.is_null() {
                return (person, work);
            }
            self.body = None;
            crate::say("the game took the friend's body away");
        }
        // An order would be thrown away behind a loading screen.
        if !hook::waits_for_loading() && self.ordered.is_none_or(|t| t.elapsed() >= LATE) {
            let model = unsafe { hook::model_of(character) };
            if model != 0 && unsafe { hook::model_loaded(model) } {
                let number = self.orders.another();
                self.ordered = Some(Instant::now());
                crate::say(&format!("the friend's body {number} is ordered"));
                work.push(Make::Order(number, model, place));
            } else if model != 0 {
                work.push(Make::Load(model));
            }
        }
        (std::ptr::null(), work)
    }
}
