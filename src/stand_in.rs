//! A body of the friend's own, for while the story keeps the other main
//! character to itself: someone new with the right looks.

use crate::hook::{self, Handle};
use std::time::{Duration, Instant};

/// A body that was ordered and did not come.
const LATE: Duration = Duration::from_secs(10);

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

#[derive(Default)]
pub struct StandIn {
    /// Whose looks the body has.
    character: u32,
    body: Option<Handle>,
    ordered: Option<Instant>,
    number: u32,
}

impl StandIn {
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
            self.number = self.number.wrapping_add(1);
        }
        for (number, handle) in hook::made_people() {
            if number == self.number && wanted.is_some() && self.body.is_none() {
                self.body = Some(handle);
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
        }
        if self.ordered.is_none_or(|t| t.elapsed() >= LATE) {
            let model = unsafe { hook::model_of(character) };
            if model != 0 && unsafe { hook::model_loaded(model) } {
                self.number = self.number.wrapping_add(1);
                self.ordered = Some(Instant::now());
                work.push(Make::Order(self.number, model, place));
            } else if model != 0 {
                work.push(Make::Load(model));
            }
        }
        (std::ptr::null(), work)
    }
}
