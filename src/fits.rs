//! Paint and parts a shop put on a car, in both games.
//!
//! Each car is a real one in one of the two games and a copy in the other. The
//! copy is made without what a shop fitted, so its list says nothing about the
//! real one: whoever has the real one tells all that is on it, and who drives a
//! copy tells only what was changed since.

use crate::hook::hook_fit as game;
use crate::hook::{self, Handle};
use crate::wire::MOST_FITTED;
use std::time::{Duration, Instant};

/// Names of parts of one car, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fit {
    pub car: u32,
    /// `on` is all there is on it. If not: what came on, and in `off` what went.
    pub all: bool,
    pub on: Vec<u32>,
    pub off: Vec<u32>,
}

/// One of the cars both games have here.
#[derive(Clone, Copy)]
pub struct Here {
    pub id: u32,
    pub handle: Handle,
    pub vehicle: *const u8,
    pub copy: bool,
}

const LOOK: Duration = Duration::from_millis(400);
/// So long one car is told of before the next.
const TURN: Duration = Duration::from_secs(3);
/// What we changed on a copy is still told so long after that, once we left it.
const AFTER: Duration = Duration::from_secs(20);
/// Real ones we sat in last are told of too, for their copies in the street.
const MOST_DRIVEN: usize = 4;
/// How long after one try the next comes, and how many there are: some parts
/// need their models first, and one the game does not take now is not asked for
/// forever.
const AGAIN: Duration = Duration::from_secs(4);
const TRIES: u8 = 4;
const MOST_DONE: usize = 16;

/// A copy we drive or drove last.
struct Changed {
    car: u32,
    /// What is on it, `None` until that is known, also after we made it like the
    /// real one.
    now: Option<Vec<u32>>,
    /// Everything that came on or went since: also what is as it was again, or
    /// the real one would keep what was only tried.
    touched: Vec<u32>,
    /// Since when we are out of it, or when it was last changed after that.
    left: Option<Instant>,
}

impl Changed {
    fn news(&self) -> Option<Fit> {
        let now = self.now.as_ref()?;
        let (on, off) = self.touched.iter().partition(|n| now.contains(n));
        (!self.touched.is_empty()).then_some(Fit {
            car: self.car,
            all: false,
            on,
            off,
        })
    }

    fn is_now(&mut self, now: Vec<u32>) {
        let Some(was) = self.now.replace(now) else {
            return;
        };
        let now = self.now.as_deref().unwrap_or_default();
        let (on, mut off) = game::news(&was, now);
        // A shop puts something in its place. What only goes may have broken
        // off, and the real one does not lose it for that.
        if on.is_empty() {
            off.retain(|n| self.touched.contains(n));
        }
        if on.is_empty() && off.is_empty() {
            return;
        }
        say(self.car, &on, &off);
        for name in on.into_iter().chain(off) {
            if !self.touched.contains(&name) {
                self.touched.push(name);
            }
        }
        let many = self.touched.len().saturating_sub(MOST_FITTED);
        self.touched.drain(..many);
        if let Some(left) = &mut self.left {
            *left = Instant::now();
        }
    }
}

/// What was asked for on one of ours.
struct Done {
    handle: Handle,
    to: Fit,
    at: Instant,
    tries: u8,
}

#[derive(Default)]
pub struct Fits {
    looked: Option<Instant>,
    turned: Option<Instant>,
    turn: usize,
    told: Option<Fit>,
    ours: Option<Changed>,
    driven: Vec<(u32, Handle)>,
    /// The real one we drive, for the log.
    was: Option<Fit>,
    done: Vec<Done>,
}

impl Fits {
    /// What the friend is told now. `at` is the car we are at the wheel of.
    ///
    /// # Safety
    /// `here` are living cars of this frame. See `hook::set_clock`.
    pub unsafe fn tell(&mut self, at: Option<u32>, here: &[Here]) -> Option<Fit> {
        let now = Instant::now();
        if self.looked.is_some_and(|t| now - t < LOOK) {
            return self.told.clone();
        }
        self.looked = Some(now);
        let drives = at.and_then(|id| here.iter().find(|h| h.id == id));
        // Some shops change it with nobody at the wheel.
        let last = self.ours.as_ref().map(|o| o.car);
        let last = here.iter().find(|h| h.copy && Some(h.id) == last);
        unsafe { self.watch(drives, last, now) };

        let mut real: Vec<(u32, *const u8)> = here
            .iter()
            .filter(|h| !h.copy)
            .map(|h| (h.id, h.vehicle))
            .collect();
        self.driven
            .retain(|d| !unsafe { hook::vehicle(d.1) }.is_null());
        for (id, handle) in &self.driven {
            // As a copy it is somebody else's now.
            if here.iter().all(|h| h.id != *id) {
                real.push((*id, unsafe { hook::vehicle(*handle) }));
            }
        }
        let news = self.ours.as_ref().and_then(Changed::news);
        let count = real.len() + usize::from(news.is_some());
        if self.turned.is_none_or(|t| now - t >= TURN) {
            self.turned = Some(now);
            self.turn = self.turn.wrapping_add(1);
        }
        self.told = match self.turn.checked_rem(count) {
            None => None,
            Some(i) if i == real.len() => news,
            Some(i) => {
                let (car, vehicle) = real[i];
                unsafe { game::fitted(vehicle) }.map(|on| Fit {
                    car,
                    all: true,
                    on,
                    off: Vec::new(),
                })
            }
        };
        self.told.clone()
    }

    unsafe fn watch(&mut self, drives: Option<&Here>, last: Option<&Here>, now: Instant) {
        if let Some(known) = &mut self.ours
            && drives.is_none_or(|d| d.id != known.car)
        {
            if let Some(on) = last.and_then(|l| unsafe { game::fitted(l.vehicle) }) {
                known.is_now(on);
            }
            // By then the other game has it.
            if now - *known.left.get_or_insert(now) >= AFTER {
                known.touched.clear();
            }
        }
        self.ours
            .take_if(|o| last.is_none() && o.touched.is_empty() && o.left.is_some());
        let Some(car) = drives else {
            self.was = None;
            return;
        };
        let on = unsafe { game::fitted(car.vehicle) };
        if car.copy {
            self.was = None;
            self.driven.retain(|d| d.0 != car.id);
            if self.ours.as_ref().is_none_or(|o| o.car != car.id) {
                self.ours = Some(Changed {
                    car: car.id,
                    now: None,
                    touched: Vec::new(),
                    left: None,
                });
            }
            if let Some(ours) = &mut self.ours {
                ours.left = None;
            }
            if let (Some(ours), Some(on)) = (&mut self.ours, on) {
                ours.is_now(on);
            }
            return;
        }
        // Ours is the real one again: what we did to a copy is old.
        self.ours.take_if(|o| o.car == car.id);
        if self.driven.last().is_none_or(|d| d.0 != car.id) {
            self.driven.retain(|d| d.0 != car.id);
            self.driven.push((car.id, car.handle));
            if self.driven.len() > MOST_DRIVEN {
                self.driven.remove(0);
            }
        }
        if let Some(on) = on {
            if let Some(was) = self.was.as_ref().filter(|w| w.car == car.id && w.on != on) {
                let (came, went) = game::news(&was.on, &on);
                say(car.id, &came, &went);
            }
            self.was = Some(Fit {
                car: car.id,
                on,
                ..Fit::default()
            });
        }
    }

    /// Whether what the friend tells has to be made so on `ours` now, the same
    /// car here. `drives`: we are at its wheel.
    pub fn takes(&mut self, told: &Fit, ours: &Here, drives: bool) -> bool {
        // Nobody knows better than who has the real one, and what we just did
        // to it in a shop is not undone.
        let mine = self.ours.as_ref();
        let changed = mine.is_some_and(|o| o.car == told.car && o.news().is_some());
        if told.all && (!ours.copy || changed) || !told.all && drives {
            return false;
        }
        let now = Instant::now();
        let known = self.done.iter().position(|d| d.handle == ours.handle);
        let was = known.map(|i| self.done.remove(i));
        let was = was.filter(|d| d.to == *told);
        let (at, tries) = was.map_or((None, 0), |d| (Some(d.at), d.tries));
        let due = at.is_none_or(|t| now - t >= AGAIN) && tries < TRIES;
        self.done.push(Done {
            handle: ours.handle,
            to: told.clone(),
            at: at.filter(|_| !due).unwrap_or(now),
            tries: tries + u8::from(due),
        });
        if self.done.len() > MOST_DONE {
            self.done.remove(0);
        }
        // What we do to it now is no change of ours.
        if due
            && let Some(mine) = &mut self.ours
            && mine.car == told.car
        {
            mine.now = None;
            mine.touched.clear();
        }
        due
    }

    /// Nobody to tell any more. What ours were stays: they are still here.
    pub fn alone(&mut self) {
        *self = Fits {
            driven: std::mem::take(&mut self.driven),
            ..Fits::default()
        };
    }
}

fn say(car: u32, on: &[u32], off: &[u32]) {
    crate::say(&format!(
        "cars: {car:x}, which we drive, was changed in a shop, on it {on:x?}, off it {off:x?}"
    ));
}
