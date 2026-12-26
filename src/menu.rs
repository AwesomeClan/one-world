//! The test menu: what is on it, which keys move it, and flying around. Nothing
//! in here touches the game or the screen.

use crate::Order;
use crate::common;
use std::time::{Duration, Instant};

/// What the lines are about, as it is now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now {
    pub host: bool,
    pub on: bool,
    pub flying: bool,
}

pub const LINES: [(&str, Order); 20] = [
    ("Noclip (fly through walls)", Order::Fly),
    ("Go to friend", Order::Friend),
    ("Get into friend's car", Order::Ride),
    ("Take friend's car", Order::Take),
    ("Bring friend here", Order::Bring),
    ("Go to my map marker", Order::Marker),
    ("Get a car", Order::GetCar),
    ("Repair my car", Order::Repair),
    ("Full health", Order::Heal),
    ("One more star", Order::Star),
    ("No stars", Order::NoStars),
    ("Three hours later", Order::Later),
    ("Next weather", Order::Weather),
    ("Test the join message", Order::Toast),
    (
        "Shops and events for the guest",
        Order::World(common::STARTS),
    ),
    ("Same clerks in both games", Order::World(common::CLERKS)),
    ("Shared tills and loot", Order::World(common::LOOT)),
    ("Doors and marks of the guest", Order::World(common::PLACES)),
    ("Friend counts as a real player", Order::Second),
    ("Mod on / off", Order::Toggle),
];

/// The guest has the host's time and weather.
pub fn usable(order: Order, now: Now) -> bool {
    match order {
        Order::Toggle => true,
        Order::Bring => now.host && now.on,
        Order::Later | Order::Weather => now.host || !now.on,
        Order::Friend | Order::Ride | Order::Take => now.on,
        _ => true,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Open,
    Up,
    Down,
    Choose,
    Back,
}

/// True once for every time a key goes down.
pub fn newly(held: &mut bool, now: bool) -> bool {
    !std::mem::replace(held, now) && now
}

#[derive(Default)]
pub struct Menu {
    pub open: bool,
    pub at: usize,
}

impl Menu {
    pub fn press(&mut self, key: Key, now: Now) -> Option<Order> {
        if key == Key::Open {
            self.open = !self.open;
            return None;
        }
        if !self.open {
            return None;
        }
        match key {
            Key::Up => self.at = (self.at + LINES.len() - 1) % LINES.len(),
            Key::Down => self.at = (self.at + 1) % LINES.len(),
            Key::Back => self.open = false,
            Key::Choose => return Some(LINES[self.at].1).filter(|o| usable(*o, now)),
            Key::Open => {}
        }
        None
    }
}

/// Who came and went, told once each.
#[derive(Default)]
pub struct Visits {
    here: bool,
    since: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Visit {
    Joined,
    Left,
}

/// A friend who loads something is quiet for a moment.
const STAYS: Duration = Duration::from_secs(2);
const GONE: Duration = Duration::from_secs(8);

impl Visits {
    /// `there`: they are in the game. Only asked while we are in it too.
    pub fn step(&mut self, there: bool, now: Instant) -> Option<Visit> {
        if there == self.here {
            self.since = None;
            return None;
        }
        let wait = if there { STAYS } else { GONE };
        if now - *self.since.get_or_insert(now) < wait {
            return None;
        }
        self.since = None;
        self.here = there;
        Some(if there { Visit::Joined } else { Visit::Left })
    }
}

/// The keys that fly, as they are held now.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    pub ahead: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub fast: bool,
    pub slow: bool,
}

/// Metres a second.
const SPEED: f32 = 12.0;
const FAST: f32 = 60.0;
const SLOW: f32 = 3.0;
/// The world has an end in every direction.
const LOW: f32 = -150.0;
const HIGH: f32 = 2_000.0;

/// Where somebody is after `time`, who looks along `turn` (radians, up and
/// around as in x and z).
pub fn fly(from: [f32; 3], turn: [f32; 3], held: Held, time: f32) -> [f32; 3] {
    let one = |plus: bool, minus: bool| f32::from(i8::from(plus) - i8::from(minus));
    let (ahead, side, up) = (
        one(held.ahead, held.back),
        one(held.right, held.left),
        one(held.up, held.down),
    );
    let (tilt, level) = turn[0].sin_cos();
    let (sin, cos) = turn[2].sin_cos();
    let way = [
        -sin * level * ahead + cos * side,
        cos * level * ahead + sin * side,
        tilt * ahead + up,
    ];
    let long = way.iter().map(|v| v * v).sum::<f32>().sqrt();
    if long < 1e-3 {
        return from;
    }
    let speed = match (held.fast, held.slow) {
        (true, _) => FAST,
        (_, true) => SLOW,
        _ => SPEED,
    };
    let far = speed * time.clamp(0.0, 0.1) / long;
    let mut to = [0, 1, 2].map(|i| from[i] + way[i] * far);
    to[2] = to[2].clamp(LOW, HIGH);
    to
}

/// What the scripts of the game call them.
pub const WEATHERS: [&str; 6] = [
    "sunny",
    "am_clear",
    "overcast",
    "rain",
    "thunderstorm",
    "fog",
];

/// The game's number for a name.
pub fn number_of(name: &str) -> u32 {
    let mut sum = 0u32;
    for b in name.bytes() {
        sum = sum.wrapping_add(b.to_ascii_lowercase().into());
        sum = sum.wrapping_add(sum << 10);
        sum ^= sum >> 6;
    }
    sum = sum.wrapping_add(sum << 3);
    sum ^= sum >> 11;
    sum.wrapping_add(sum << 15)
}
