//! The connection in numbers, for the log: how long things wait here, how long
//! they are on the way, what is refused and why.

use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long something took: the mean and the longest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Meter {
    many: u32,
    sum: Duration,
    most: Duration,
}

impl Meter {
    pub fn add(&mut self, took: Duration) {
        self.many += 1;
        self.sum += took;
        self.most = self.most.max(took);
    }

    /// The same from two readings of one clock, in millionths of a second.
    pub fn between(&mut self, from: u64, to: u64) {
        self.add(Duration::from_micros(to.saturating_sub(from)));
    }
}

/// `mean/longest`, in milliseconds.
impl fmt::Display for Meter {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.many == 0 {
            return f.write_str("-");
        }
        let ms = |d: Duration| d.as_secs_f32() * 1000.0;
        write!(f, "{:.0}/{:.0}", ms(self.sum / self.many), ms(self.most))
    }
}

/// Why something that came in was thrown away.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// No packet of this mod.
    Foreign,
    Version,
    /// Another key, changed on the way, or taken before.
    Locked,
    /// Not to be read: the packet, or what it carries.
    Packet,
    Street,
    Player,
    Shots,
    /// A player that can't be put together from what is here.
    Moment,
}

const KINDS: usize = Why::Moment as usize + 1;
const WHYS: [&str; KINDS] = [
    "foreign", "version", "locked", "packet", "street", "player", "shots", "moment",
];

/// The player's moments and those of the street, in this order.
pub const PLAYER: usize = 0;
pub const STREET: usize = 1;

#[derive(Default)]
pub struct Meters {
    /// From the moment itself until it went out.
    pub queue: [Meter; 2],
    /// Found no room in the queue.
    pub skipped: [u32; 2],
    /// From the moment itself over there until it was whole here.
    pub way: [Meter; 2],
    /// Between two that came in.
    pub gap: [Meter; 2],
    refused: [u32; KINDS],
    /// Our own moments: how many, how many of them stood for themselves, and
    /// their bytes before and after they were made small.
    moments: [u32; 2],
    bytes: [u64; 2],
    /// Messages about our street that did not come in over there.
    pub streets_lost: u32,
    /// Shots: until the friend's answer, until they came here, and until they
    /// were shown here, always from when they were fired.
    pub answered: Meter,
    pub came: Meter,
    pub shown: Meter,
    /// Shots of ours that found no room or have places that can't be.
    pub no_room: u32,
    pub unfit: u32,
    /// Shots of the friend's.
    pub new: u32,
    pub double: u32,
    pub bad: u32,
    pub late: u32,
    pub full: u32,
}

static METERS: Mutex<Meters> = Mutex::new(Meters {
    queue: [EMPTY; 2],
    skipped: [0; 2],
    way: [EMPTY; 2],
    gap: [EMPTY; 2],
    refused: [0; KINDS],
    moments: [0; 2],
    bytes: [0; 2],
    streets_lost: 0,
    answered: EMPTY,
    came: EMPTY,
    shown: EMPTY,
    no_room: 0,
    unfit: 0,
    new: 0,
    double: 0,
    bad: 0,
    late: 0,
    full: 0,
});
const EMPTY: Meter = Meter {
    many: 0,
    sum: Duration::ZERO,
    most: Duration::ZERO,
};

pub fn meters() -> MutexGuard<'static, Meters> {
    METERS.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Meters {
    pub fn squeezed(&mut self, from: usize, to: usize, whole: bool) {
        self.moments[0] += 1;
        self.moments[1] += u32::from(whole);
        self.bytes[0] += from as u64;
        self.bytes[1] += to as u64;
    }

    /// Our moments, for the log: `None` without any.
    pub fn moments(&self) -> Option<String> {
        let [many, whole] = self.moments;
        let [from, to] = self.bytes.map(|b| b as f32 / 1000.0 / many as f32);
        (many > 0).then(|| {
            format!(
                "  our moments: {many}, each {from:.1} KB made to {to:.1} KB, {whole} told whole; \
                 street messages that did not come in {}",
                self.streets_lost
            )
        })
    }

    pub fn refuse(&mut self, why: Why) {
        self.refused[why as usize] += 1;
    }

    /// What was refused, by reason, or `None` when nothing was.
    pub fn refusals(&self) -> Option<String> {
        let all = WHYS.iter().zip(self.refused).filter(|w| w.1 > 0);
        let all: Vec<_> = all.map(|(why, many)| format!("{why} {many}")).collect();
        (!all.is_empty()).then(|| all.join(", "))
    }
}
