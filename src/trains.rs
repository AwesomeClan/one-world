//! Trains. The host tells which kind runs where and how fast; the other game
//! makes the same one, lets it run on its own rails, and puts it right when it
//! is too far off.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::car::place_of;
use crate::fight::Event;
use crate::hook::{self, Handle};
use crate::link::Link;
use crate::skeleton::apart;

/// A whole train, by its first carriage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Train {
    /// The host's number of the first carriage.
    pub id: u32,
    pub kind: u32,
    pub place: [f32; 3],
    /// In radians.
    pub heading: f32,
    /// In metres a second, below zero for backwards.
    pub speed: f32,
}

const TELLS: Duration = Duration::from_millis(500);
/// How far from one of the players they are told, and how many at most.
const NEAR: f32 = 700.0;
const MOST: usize = 6;
/// Not heard of for this long: it is gone.
const GONE: Duration = Duration::from_secs(3);
/// Further off than this it is put right, but not all the time.
const OFF: f32 = 5.0;
const PUTS: Duration = Duration::from_secs(2);
/// Until one that could not be made, or went away, is asked for again.
const AGAIN: Duration = Duration::from_secs(5);
/// Nothing on rails is faster.
pub const FASTEST: f32 = 120.0;

fn ahead(heading: f32) -> [f32; 2] {
    [-heading.sin(), heading.cos()]
}

#[derive(Default)]
pub struct Told {
    at: Option<Instant>,
    before: HashMap<u32, [f32; 3]>,
}

impl Told {
    /// What there is to say about the trains, each with its number, kind,
    /// place and heading.
    pub fn step(
        &mut self,
        all: &[(u32, u32, [f32; 3], f32)],
        players: &[[f32; 3]],
        now: Instant,
    ) -> Vec<Event> {
        let passed = self.at.map_or(0.0, |at| (now - at).as_secs_f32());
        self.at = Some(now);
        let before = std::mem::take(&mut self.before);
        let mut out = Vec::new();
        for &(id, kind, place, heading) in all {
            self.before.insert(id, place);
            // The first look only tells where it is, the next one how fast.
            let Some(was) = before.get(&id).filter(|_| passed > 0.05) else {
                continue;
            };
            if out.len() < MOST && players.iter().any(|p| apart(*p, place) < NEAR) {
                let [x, y] = ahead(heading);
                let gone = (place[0] - was[0]) * x + (place[1] - was[1]) * y;
                out.push(Event::Train(Train {
                    id,
                    kind,
                    place,
                    heading,
                    speed: (gone / passed).clamp(-FASTEST, FASTEST),
                }));
            }
        }
        out
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn tell(&mut self, link: &Link, players: &[[f32; 3]]) {
        let now = Instant::now();
        if self.at.is_some_and(|at| now - at < TELLS) {
            return;
        }
        let all = unsafe { hook::trains() };
        self.step(&all, players, now)
            .iter()
            .for_each(|train| link.tell(train));
    }
}

struct Copy {
    told: Train,
    heard: Instant,
    asked: Option<Instant>,
    order: Option<i32>,
    handle: Option<Handle>,
    put: Option<Instant>,
}

#[derive(Default)]
pub struct Shown {
    all: HashMap<u32, Copy>,
}

impl Shown {
    pub fn heard(&mut self, train: Train) {
        let now = Instant::now();
        let copy = self.all.entry(train.id).or_insert(Copy {
            told: train,
            heard: now,
            asked: None,
            order: None,
            handle: None,
            put: None,
        });
        (copy.told, copy.heard) = (train, now);
    }

    /// Takes them all away.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn clear(&mut self) {
        for (_, copy) in self.all.drain() {
            unsafe { gone(copy.handle) };
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self) {
        let now = Instant::now();
        for (order, handle) in hook::made_trains() {
            match self.all.values_mut().find(|c| c.order == Some(order)) {
                Some(copy) => (copy.order, copy.handle) = (None, Some(handle)),
                // It took too long, nobody wants it now.
                None => unsafe { gone(Some(handle)) },
            }
        }
        self.all.retain(|_, copy| {
            let stays = now - copy.heard < GONE;
            if !stays {
                unsafe { gone(copy.handle) };
            }
            stays
        });
        for copy in self.all.values_mut() {
            let told = copy.told;
            let [x, y] = ahead(told.heading);
            let far = told.speed * (now - copy.heard).as_secs_f32();
            let place = [
                told.place[0] + x * far,
                told.place[1] + y * far,
                told.place[2],
            ];
            let first = copy.handle.map(|h| unsafe { hook::vehicle(h) });
            match (copy.handle, first) {
                (Some(handle), Some(first)) if !first.is_null() => unsafe {
                    hook::run_train(handle, told.speed);
                    let is = place_of(&hook::matrix(first));
                    if apart(is, place) > OFF && copy.put.is_none_or(|at| now - at > PUTS) {
                        copy.put = Some(now);
                        hook::put_train(handle, place, told.heading);
                    }
                },
                _ if copy.asked.is_none_or(|at| now - at > AGAIN) => {
                    copy.asked = Some(now);
                    copy.handle = None;
                    copy.order =
                        unsafe { hook::order_train(told.kind, place, told.heading, told.speed) };
                }
                _ => {}
            }
        }
    }
}

unsafe fn gone(handle: Option<Handle>) {
    if let Some(handle) = handle {
        unsafe {
            let first = hook::vehicle(handle);
            if !first.is_null() {
                hook::remove_train(first);
            }
        }
    }
}
