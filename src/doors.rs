//! Doors of buildings that the host's missions open, close and lock: the guest
//! gets the same orders, or one of the two would stand outside.

use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How often one that did not change is told: the guest may have come later.
const AGAIN: Duration = Duration::from_secs(5);
/// Without a word for so long the mission is over.
const OLD: Duration = Duration::from_secs(16);
/// How often the guest looks whether a door has come or gone.
const LOOK: Duration = Duration::from_millis(500);
pub const MOST: usize = 256;

/// What a script may do with a door, in the order of the hooks.
pub const OPEN: u8 = 0;
pub const FLAGS: u8 = 1;
pub const FREE: u8 = 2;
pub const USE: u8 = 3;

/// One order of a script, with the numbers it gave. The door's own number is
/// from the map and the same in every game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub door: u64,
    pub what: u8,
    pub with: [u32; 4],
}

impl Order {
    /// Nothing is left of the other once this is given.
    pub fn replaces(&self, other: &Order) -> bool {
        self.door == other.door
            && match self.what {
                FREE => other.what != USE,
                // Which of the flags, and for what.
                FLAGS => {
                    other.what == FLAGS
                        && (self.with[1], self.with[3]) == (other.with[1], other.with[3])
                }
                what => other.what == what,
            }
    }

    pub fn is_good(&self) -> bool {
        let open = f32::from_bits(self.with[0]);
        self.door != 0 && self.what <= USE && (self.what != OPEN || (-1.0..=1.0).contains(&open))
    }
}

/// Which of the host's are to be told now.
#[derive(Default)]
pub struct Told(Vec<(u32, Instant)>);

impl Told {
    pub fn step(&mut self, now: &[(u32, Order)]) -> Vec<Event> {
        self.0.retain(|t| now.iter().any(|n| n.0 == t.0));
        let mut events = Vec::new();
        for (number, order) in now {
            match self.0.iter_mut().find(|t| t.0 == *number) {
                Some(told) if told.1.elapsed() < AGAIN => continue,
                Some(told) => told.1 = Instant::now(),
                None => self.0.push((*number, Instant::now())),
            }
            events.push(Event::Door(*number, *order));
        }
        events
    }
}

struct Kept {
    number: u32,
    order: Order,
    told: Instant,
    done: bool,
}

/// What the guest was told, in order.
#[derive(Default)]
pub struct Doors {
    kept: Vec<Kept>,
    looked: Option<Instant>,
}

impl Doors {
    pub fn told(&mut self, number: u32, order: Order) {
        if let Some(known) = self.kept.iter_mut().find(|k| k.number == number) {
            known.told = Instant::now();
            return;
        }
        self.kept.retain(|k| !order.replaces(&k.order));
        if self.kept.len() < MOST {
            self.kept.push(Kept {
                number,
                order,
                told: Instant::now(),
                done: false,
            });
            // The numbers count up, and some may be told anew before others.
            self.kept.sort_by_key(|k| k.number);
            self.looked = None;
        }
    }

    /// The doors that a mission has a say in.
    pub fn held(&self) -> Vec<u64> {
        self.kept.iter().map(|k| k.order.door).collect()
    }

    /// Carries out what is new, and everything for a door that came back.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        unsafe { self.keep(|k| k.told.elapsed() < OLD) };
        for kept in &mut self.kept {
            if !unsafe { hook::door_there(kept.order.door) } {
                kept.done = false;
            } else if !kept.done {
                unsafe { hook::order_door(&kept.order) };
                kept.done = true;
            }
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn clear(&mut self) {
        unsafe { self.keep(|_| false) };
    }

    /// A door nothing is wanted of any more is the game's again.
    unsafe fn keep(&mut self, stays: impl Fn(&Kept) -> bool) {
        let held = |all: &[Kept]| {
            let ours = all.iter().filter(|k| [OPEN, FLAGS].contains(&k.order.what));
            ours.map(|k| k.order.door).collect::<Vec<_>>()
        };
        let mut before = held(&self.kept);
        self.kept.retain(stays);
        let after = held(&self.kept);
        before.dedup();
        before.retain(|door| !after.contains(door));
        for door in before {
            let free = Order {
                door,
                what: FREE,
                with: [1, 0, 0, 0],
            };
            if unsafe { hook::door_there(door) } {
                unsafe { hook::order_door(&free) };
            }
        }
    }
}

/// The orders of the host's missions, for the friend.
pub fn tell(told: &mut Told, link: &Link) {
    changes(told).iter().for_each(|event| link.tell(event));
}

pub fn changes(told: &mut Told) -> Vec<Event> {
    told.step(&hook::door_orders())
}

/// Whoever pushes a door stands this near to it.
const HANDS: f32 = 3.0;
/// And one they left open is watched for this long a way.
const WATCHED: f32 = 15.0;
const SWINGS: Duration = Duration::from_millis(200);
/// Less than this is not worth a word.
const MOVED: f32 = 0.1;
const SHUT: f32 = 0.02;
/// A door that was told moves by itself for a while.
const SETTLES: Duration = Duration::from_secs(2);

struct Swung {
    open: f32,
    /// When the other side last told about it.
    heard: Option<Instant>,
    ours: bool,
}

/// Doors that the players push: whose player moved one tells the other game.
#[derive(Default)]
pub struct Swings {
    known: HashMap<u64, Swung>,
    /// Unlocked for the other player: opened once more when that has happened.
    again: Vec<(u64, f32, Instant)>,
    looked: Option<Instant>,
}

impl Swings {
    /// The doors within `WATCHED`, each with whether it is in reach of hands;
    /// back comes what the other side has to hear.
    pub fn look(&mut self, near: &[(u64, f32, bool)], held: &[u64]) -> Vec<Event> {
        let mut events = Vec::new();
        let mut tell = |door: u64, open: f32| {
            events.push(Event::Swing(door, (open * 100.0).round() as i8));
        };
        for &(door, open, hands) in near {
            let known = self.known.entry(door).or_insert(Swung {
                open,
                heard: None,
                ours: false,
            });
            let told = known.heard.is_some_and(|t| t.elapsed() < SETTLES);
            if told || held.contains(&door) {
                known.open = open;
                known.ours = false;
                continue;
            }
            let shut = open.abs() < SHUT && known.open.abs() >= SHUT;
            if (hands || known.ours) && ((open - known.open).abs() > MOVED || shut) {
                known.open = open;
                known.ours = !shut;
                tell(door, open);
            }
        }
        self.known.retain(|door, known| {
            let stays = near.iter().any(|n| n.0 == *door);
            if !stays && known.ours {
                tell(*door, 0.0);
            }
            stays || known.heard.is_some_and(|t| t.elapsed() < SETTLES)
        });
        events
    }

    pub fn heard(&mut self, door: u64, open: f32) {
        let known = Swung {
            open,
            heard: Some(Instant::now()),
            ours: false,
        };
        if self.known.len() < MOST {
            self.known.insert(door, known);
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn tell(&mut self, link: &Link, me: [f32; 3], held: &[u64]) {
        if self.looked.is_some_and(|t| t.elapsed() < SWINGS) {
            return;
        }
        self.looked = Some(Instant::now());
        self.again.retain(|(door, open, since)| {
            if since.elapsed() < SWINGS {
                return true;
            }
            if !held.contains(door) && unsafe { hook::door_there(*door) } {
                unsafe { push(*door, *open) };
            }
            false
        });
        let hands: Vec<u64> = unsafe { hook::doors_near(me, HANDS) }
            .iter()
            .map(|d| d.0)
            .collect();
        let near: Vec<_> = unsafe { hook::doors_near(me, WATCHED) }
            .into_iter()
            .map(|(door, open)| (door, open, hands.contains(&door)))
            .collect();
        self.look(&near, held)
            .iter()
            .for_each(|event| link.tell(event));
    }

    /// Moves a door here as the other player moved theirs.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn swing(&mut self, door: u64, open: i8, held: &[u64]) {
        let open = f32::from(open) / 100.0;
        let there = unsafe { hook::door_there(door) };
        if held.contains(&door) || !there {
            crate::say(&format!(
                "door {door:x}: the friend has it {open:.2} open, left alone here: {}",
                if there {
                    "a mission has it"
                } else {
                    "it is not here"
                }
            ));
            return;
        }
        self.heard(door, open);
        self.again.retain(|a| a.0 != door);
        if open.abs() > SHUT {
            // Broken open over there, it is still locked here.
            let order = Order {
                door,
                what: FLAGS,
                with: [1, LOCKED, 0, 0],
            };
            unsafe { hook::order_door(&order) };
            self.again.push((door, open, Instant::now()));
            crate::say(&format!(
                "door {door:x}: the friend has it {open:.2} open, unlocked and opened here"
            ));
        }
        unsafe { push(door, open) };
    }
}

/// Of the flags of a door: which one keeps it shut.
const LOCKED: u32 = 1;

/// # Safety
/// See `hook::set_clock`.
unsafe fn push(door: u64, open: f32) {
    let order = Order {
        door,
        what: OPEN,
        with: [open.to_bits(), 1, 0, 0],
    };
    unsafe { hook::order_door(&order) };
}
