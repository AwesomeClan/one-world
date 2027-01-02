//! A body of the friend's own, for while the story keeps the other main
//! character to itself: someone new with the right looks.

use crate::hook::{self, Handle};
use std::time::{Duration, Instant};

/// A body that was ordered and did not come.
const LATE: Duration = Duration::from_secs(10);
/// So often one is ordered before it is somebody else's turn.
const TRIES: u8 = 2;
/// And so long its model may take to load.
const LOADS: Duration = Duration::from_secs(20);
/// How long a body waits while nothing comes from the friend: a new one can
/// take longer than the game hung.
const PATIENCE: Duration = Duration::from_secs(5);

pub enum Make {
    Load(u64),
    Order(u32, u64, [f32; 3]),
    /// The same for the body we see in place of our own.
    OrderTwin(u32, u64, [f32; 3]),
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
                Make::OrderTwin(number, model, place) => {
                    if !hook::order_twin(number, model, place) {
                        crate::say("the game can't make a twin for us now");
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
    /// It is the body we see in place of our own.
    ours: bool,
    /// The model the body has or is to have.
    model: u64,
    /// Those that did not come: the friend is not shown with them again.
    never: Vec<u64>,
    tries: u8,
    /// Since when the model loads.
    loads: Option<Instant>,
    body: Option<Handle>,
    ordered: Option<Instant>,
    orders: Orders,
    /// Since when we don't know where the friend is.
    unsure: Option<Instant>,
}

impl StandIn {
    pub fn ours() -> Self {
        /// The game tells of orders that failed by their number only.
        const OTHERS: u32 = 1 << 30;
        Self {
            ours: true,
            orders: Orders {
                last: OTHERS,
                many: 0,
            },
            ..Self::default()
        }
    }

    fn name(&self) -> &'static str {
        if self.ours {
            "our twin"
        } else {
            "the friend's body"
        }
    }

    /// Whether what we have stays through a frame in which we don't know where
    /// the friend is.
    pub fn waits(&mut self, unsure: bool, now: Instant) -> bool {
        if !unsure {
            self.unsure = None;
            return false;
        }
        now - *self.unsure.get_or_insert(now) < PATIENCE
    }

    /// Whether the friend can be shown with this model.
    pub fn can_be(&self, model: u64) -> bool {
        model != 0 && !self.never.contains(&model)
    }

    /// The body that is there is of no use.
    pub fn refuse(&mut self, why: &str) {
        let model = self.model;
        if self.can_be(model) {
            crate::say(&format!("{} can't be {model:x}: {why}", self.name()));
            self.never.push(model);
        }
    }

    /// One frame: the body if it is there, and what has to be done. `wanted`:
    /// which model, and where.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn step(&mut self, wanted: Option<(u64, [f32; 3])>) -> (*const u8, Vec<Make>) {
        let mut work = Vec::new();
        let model = wanted.map_or(0, |w| w.0);
        if model != self.model {
            work.extend(self.body.take().map(Make::Delete));
            self.model = model;
            self.ordered = None;
            (self.tries, self.loads) = (0, None);
            // What is still on its way is not for us any more.
            self.orders.forget();
        }
        if let Some((number, why)) = hook::failed_person().filter(|f| self.orders.has(f.0)) {
            crate::say(&format!(
                "{} {number} did not come, reason {why}",
                self.name()
            ));
        }
        let made = match self.ours {
            true => hook::made_twins(),
            false => hook::made_people(),
        };
        for (number, handle) in made {
            if self.orders.has(number) && wanted.is_some() && self.body.is_none() {
                self.body = Some(handle);
                crate::say(&format!("{} {number} is here", self.name()));
                self.ordered = None;
                self.tries = 0;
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
            crate::say(&format!("the game took {} away", self.name()));
        }
        // An order would be thrown away behind a loading screen.
        if !hook::waits_for_loading() && self.ordered.is_none_or(|t| t.elapsed() >= LATE) {
            let loaded = model != 0 && unsafe { hook::model_loaded(model) };
            // What it is for the game knows only once it is there.
            let why = if self.tries >= TRIES {
                Some("it did not come")
            } else if loaded && !unsafe { hook::for_people(model) } {
                Some("it is no model for people")
            } else if !loaded && self.loads.is_some_and(|t| t.elapsed() >= LOADS) {
                Some("it does not load")
            } else {
                None
            };
            if let Some(why) = why {
                crate::say(&format!("{} can't be {model:x}: {why}", self.name()));
                if self.can_be(model) {
                    self.never.push(model);
                }
                (self.tries, self.loads) = (0, None);
                return (std::ptr::null(), work);
            }
            if loaded {
                self.loads = None;
                let number = self.orders.another();
                self.ordered = Some(Instant::now());
                self.tries += 1;
                crate::say(&format!(
                    "{} {number} is ordered, model {model:x}",
                    self.name()
                ));
                work.push(match self.ours {
                    true => Make::OrderTwin(number, model, place),
                    false => Make::Order(number, model, place),
                });
            } else if model != 0 {
                self.loads.get_or_insert_with(Instant::now);
                work.push(Make::Load(model));
            }
        }
        (std::ptr::null(), work)
    }
}
