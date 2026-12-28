//! Doors of buildings that the host's missions open, close and lock: the guest
//! gets the same orders, or one of the two would stand outside.

use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use crate::skeleton::apart;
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
/// How often the doors around us are searched, and how often it is looked how
/// far they are open.
const SEARCH: Duration = Duration::from_millis(200);
const SWINGS: Duration = Duration::from_millis(50);
/// It moves when it is so much further, and we have it when it is this much.
const MOVED: f32 = 0.005;
const STARTS: f32 = 0.03;
/// Less than this is not worth a word while it moves.
const STEP: f32 = 0.02;
const SHUT: f32 = 0.02;
/// One that has not moved for so long stands still, and is nobody's again.
const STILL: Duration = Duration::from_millis(300);
/// Without a word for so long the other side's stands still.
const QUIET: Duration = Duration::from_millis(500);
/// After that it may move here by itself for a while.
const SETTLES: Duration = Duration::from_millis(200);
/// How far a door here is behind what was told, in seconds: the words come in
/// steps, the door must not.
const SMOOTH: f32 = 0.1;
/// As good as there, and as good as still, in doors a second.
const THERE: f32 = 0.004;
const SLOW: f32 = 0.05;
/// How often it is said that a door is left alone.
const SAID: Duration = Duration::from_secs(5);

/// A door near us: how far it is open and whether it is ours to tell of.
pub type Near = (u64, f32, bool);

struct Swung {
    open: f32,
    /// What the other side knows.
    told: f32,
    /// When it moved last.
    moved: Instant,
    ours: bool,
}

/// A door here that follows the other player's.
struct Follows {
    to: f32,
    open: f32,
    /// How fast it goes, so that it neither starts nor stops with a jerk.
    speed: f32,
    began: Instant,
    heard: Instant,
    stepped: Instant,
    words: u32,
    /// The longest time without a word while it moved.
    gap: Duration,
    opened: bool,
    /// It is where it has to be: nothing holds it against whoever comes next.
    rests: bool,
}

impl Follows {
    fn new(open: f32, now: Instant) -> Self {
        Self {
            to: open,
            open,
            speed: 0.0,
            began: now,
            heard: now,
            stepped: now,
            words: 0,
            gap: Duration::ZERO,
            opened: false,
            rests: false,
        }
    }

    /// The other side has it `to`, here it `is`.
    fn hear(&mut self, to: f32, is: f32, now: Instant) {
        if self.words > 0 {
            self.gap = self.gap.max(now.saturating_duration_since(self.heard));
        }
        if self.rests {
            self.open = is;
            self.speed = 0.0;
            self.stepped = now;
            self.rests = false;
        }
        self.to = to;
        self.heard = now;
        self.words += 1;
    }

    /// How far it is to be open now, if it is not there yet.
    fn step(&mut self, now: Instant) -> Option<f32> {
        if self.rests {
            return None;
        }
        let passed = now.saturating_duration_since(self.stepped).as_secs_f32();
        self.stepped = now;
        let pull = 2.0 / SMOOTH;
        let left = (-pull * passed).exp();
        let off = self.open - self.to;
        let change = (self.speed + pull * off) * passed;
        self.speed = (self.speed - pull * change) * left;
        self.open = (self.to + (off + change) * left).clamp(-1.0, 1.0);
        if (self.open - self.to).abs() < THERE && self.speed.abs() < SLOW {
            self.open = self.to;
            self.rests = true;
        }
        Some(self.open)
    }

    fn done(&self, now: Instant) -> bool {
        self.rests && now.saturating_duration_since(self.heard) >= QUIET
    }
}

/// Doors that the players push: whose player moved one tells the other game,
/// and there it follows without a jump. A door is one player's at a time.
#[derive(Default)]
pub struct Swings {
    known: HashMap<u64, Swung>,
    follows: HashMap<u64, Follows>,
    /// Those that followed until just now.
    settles: Vec<(u64, Instant)>,
    /// The doors around us, and which of them are in our hands.
    near: Vec<(u64, bool)>,
    searched: Option<Instant>,
    looked: Option<Instant>,
    said: HashMap<u64, Instant>,
}

impl Swings {
    /// The doors within `WATCHED`; back comes what the other side has to hear.
    pub fn look(&mut self, near: &[Near], held: &[u64], now: Instant) -> Vec<Event> {
        let mut events = Vec::new();
        let mut tell = |door: u64, open: f32| {
            events.push(Event::Swing(door, (open * 100.0).round() as i8));
        };
        self.settles
            .retain(|s| now.saturating_duration_since(s.1) < SETTLES);
        for &(door, open, hands) in near {
            let known = self.known.entry(door).or_insert(Swung {
                open,
                told: open,
                moved: now,
                ours: false,
            });
            let theirs =
                self.follows.contains_key(&door) || self.settles.iter().any(|s| s.0 == door);
            if theirs || held.contains(&door) {
                *known = Swung {
                    open,
                    told: open,
                    moved: now,
                    ours: false,
                };
                continue;
            }
            if (open - known.open).abs() > MOVED {
                known.open = open;
                known.moved = now;
            }
            if !known.ours {
                if !hands {
                    known.told = open;
                    continue;
                }
                if (open - known.told).abs() < STARTS {
                    continue;
                }
                known.ours = true;
                known.moved = now;
            }
            let still = now.saturating_duration_since(known.moved) >= STILL;
            let open = if open.abs() < SHUT { 0.0 } else { open };
            let off = (open - known.told).abs();
            // The last bit counts as well, or theirs would stay ajar.
            if off >= STEP || (still && off >= 0.01) {
                known.told = open;
                tell(door, open);
            }
            if still {
                known.ours = false;
                known.told = known.open;
            }
        }
        self.known.retain(|door, known| {
            let stays = near.iter().any(|n| n.0 == *door);
            if !stays && known.ours {
                tell(*door, 0.0);
            }
            stays
        });
        events
    }

    /// The other side tells of a door that is `is` open here. False when we
    /// have it in our own hands: of the two the host keeps it.
    pub fn heard(&mut self, door: u64, to: f32, is: f32, host: bool, now: Instant) -> bool {
        if let Some(known) = self.known.get_mut(&door).filter(|k| k.ours) {
            if host {
                return false;
            }
            known.ours = false;
        }
        if self.follows.len() >= MOST && !self.follows.contains_key(&door) {
            return false;
        }
        let follows = self.follows.entry(door);
        follows
            .or_insert_with(|| Follows::new(is, now))
            .hear(to, is, now);
        true
    }

    /// Where the doors that follow have to be now.
    pub fn follow(&mut self, now: Instant) -> Vec<(u64, f32)> {
        let done = self.follows.extract_if(|_, f| f.done(now));
        for (door, was) in done {
            self.settles.push((door, now));
            crate::say(&format!(
                "door {door:x}: followed the friend's to {:.2}: {} words in {} ms, longest gap {} ms",
                was.to,
                was.words,
                was.heard.saturating_duration_since(was.began).as_millis(),
                was.gap.as_millis()
            ));
        }
        let all = self.follows.iter_mut();
        all.filter_map(|(door, f)| Some((*door, f.step(now)?)))
            .collect()
    }

    /// Tells of the doors we push and moves those that they push, in every
    /// frame.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self, link: &Link, me: [f32; 3], friend: [f32; 3], held: &[u64]) {
        let now = Instant::now();
        self.follows
            .retain(|door, _| !held.contains(door) && unsafe { hook::door_there(*door) });
        for (door, open) in self.follow(now) {
            unsafe { push(door, open) };
        }
        if self.looked.is_some_and(|t| now - t < SWINGS) {
            return;
        }
        self.looked = Some(now);
        if self.searched.is_none_or(|t| now - t >= SEARCH) {
            self.searched = Some(now);
            let near = unsafe { hook::doors_near(me, WATCHED) };
            // One that both stand at is whose player is nearer: theirs moves
            // here too, by their body.
            let hands = |place| {
                let far = apart(place, me);
                far < HANDS && far <= apart(place, friend)
            };
            self.near = near.into_iter().map(|(d, at)| (d, hands(at))).collect();
        }
        let doors: Vec<u64> = self.near.iter().map(|n| n.0).collect();
        let open = unsafe { hook::doors_open(&doors) };
        let near: Vec<Near> = self
            .near
            .iter()
            .zip(open)
            .filter_map(|(&(door, hands), open)| Some((door, open?, hands)))
            .collect();
        self.look(&near, held, now)
            .iter()
            .for_each(|event| link.tell(event));
    }

    /// The other player moved a door.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn swing(&mut self, door: u64, to: i8, host: bool, held: &[u64]) {
        let (to, now) = (f32::from(to) / 100.0, Instant::now());
        let mut is = None;
        let why = if held.contains(&door) {
            Some("a mission has it")
        } else {
            is = unsafe { hook::doors_open(&[door]) }.pop().flatten();
            match is {
                None => Some("it is not here"),
                Some(is) if self.heard(door, to, is, host, now) => None,
                Some(_) => Some("our own player pushes it"),
            }
        };
        self.said.retain(|_, t| now - *t < SAID);
        if let Some(why) = why {
            if self.said.insert(door, now).is_none() {
                crate::say(&format!(
                    "door {door:x}: the friend has it {to:.2} open, left alone here: {why}"
                ));
            }
            return;
        }
        let follows = self.follows.get_mut(&door);
        if let Some(follows) = follows.filter(|f| !f.opened && to.abs() > SHUT) {
            follows.opened = true;
            // Broken open over there, it is still locked here.
            let order = Order {
                door,
                what: FLAGS,
                with: [1, LOCKED, 0, 0],
            };
            unsafe { hook::order_door(&order) };
            crate::say(&format!(
                "door {door:x}: the friend pushes it, it is unlocked and follows from {:.2}",
                is.unwrap_or(0.0)
            ));
        }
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
