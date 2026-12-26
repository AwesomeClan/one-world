//! What the host's scripts change about the map: pieces that come or go, what
//! stands in the rooms of a building, and models hidden or swapped somewhere.
//! The guest's map is the same from then on.

use crate::fight::Event;
use crate::hook;
use crate::skeleton::apart;
use std::time::{Duration, Instant};

/// Told in one step, so that everything else still gets through.
const AT_ONCE: usize = 16;
const BETWEEN: Duration = Duration::from_millis(100);
/// A building that is not there yet is looked for again after this.
const LOOK: Duration = Duration::from_secs(1);
/// Metres between two places that mean the same.
const SAME: f32 = 0.5;
pub const MOST: usize = 1_000;

/// What is done, in the order of the hooks. Each has one that undoes it.
pub const PIECE: u8 = 0;
pub const NO_PIECE: u8 = 1;
pub const SET: u8 = 2;
pub const NO_SET: u8 = 3;
pub const HIDE: u8 = 4;
pub const HIDE_OLD: u8 = 5;
pub const NO_HIDE: u8 = 6;
pub const SWAP: u8 = 7;
pub const NO_SWAP: u8 = 8;

/// One change: what is done to which thing (`a`: a piece, a set of a room or a
/// model; `b`: the building's name, or the model to have instead) and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub what: u8,
    pub a: u64,
    pub b: u64,
    pub place: [f32; 3],
    pub round: f32,
    pub flags: [bool; 2],
}

impl Change {
    fn kind(&self) -> u8 {
        match self.what {
            PIECE | NO_PIECE => 0,
            SET | NO_SET => 1,
            HIDE | HIDE_OLD | NO_HIDE => 2,
            _ => 3,
        }
    }

    pub fn is_on(&self) -> bool {
        !matches!(self.what, NO_PIECE | NO_SET | NO_HIDE | NO_SWAP)
    }

    /// Only the later one of the two counts.
    pub fn replaces(&self, other: &Change) -> bool {
        (self.kind(), self.a) == (other.kind(), other.a)
            && (self.kind() == 0 || self.b == other.b && apart(self.place, other.place) < SAME)
    }

    pub fn is_good(&self) -> bool {
        self.what <= NO_SWAP
            && self.a != 0
            && (self.b != 0 || !matches!(self.kind(), 1 | 3))
            && self.place.iter().all(|v| v.abs() < 30_000.0)
            && (0.0..1_000.0).contains(&self.round)
    }
}

/// How far the guest was told.
#[derive(Default)]
pub struct Told {
    last: u32,
    at: Option<Instant>,
}

impl Told {
    /// `all` has the newest last, and their numbers count up from one.
    pub fn step(&mut self, all: &[(u32, Change)], now: Instant) -> Vec<Event> {
        if self.at.is_some_and(|at| now - at < BETWEEN) {
            return Vec::new();
        }
        self.at = Some(now);
        let new = all.iter().filter(|c| c.0 > self.last).take(AT_ONCE);
        let new: Vec<_> = new.copied().collect();
        self.last = new.last().map_or(self.last, |c| c.0);
        new.into_iter().map(|c| Event::Map(c.1)).collect()
    }

    /// Those so far are not for the other game.
    pub fn skip(&mut self, all: &[(u32, Change)]) {
        self.last = all.last().map_or(self.last, |c| c.0.max(self.last));
    }
}

/// What the guest was told and could not do yet.
#[derive(Default)]
pub struct Waits {
    left: Vec<Change>,
    looked: Option<Instant>,
}

impl Waits {
    pub fn told(&mut self, change: Change) {
        self.left.retain(|old| !change.replaces(old));
        if self.left.len() < MOST {
            self.left.push(change);
            self.looked = None;
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self) {
        if self.left.is_empty() || self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        self.left.retain(|c| !unsafe { hook::change_map(c) });
    }
}
