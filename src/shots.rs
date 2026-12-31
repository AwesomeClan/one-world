//! Shots on their way to the other PC. Each has a number, goes out again until
//! the other side says it has it, and is shown once. Unlike events they do not
//! wait for one another: a lost one must not hold up those behind it.

use crate::fight::{MINE, MOST_PLACE, Shot};
use crate::wire::Reader;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const BYTES: usize = 44;
/// Shots in one message, behind the number of the oldest.
pub const MOST: usize = (crate::wire::PART - 4) / BYTES;
/// How far the numbers on the way lie apart at most: the answer has a bit for
/// each of them.
const SPAN: u32 = 64;
/// A fight of many people has some 50 a second.
const MOST_WAITING: usize = 256;
/// The game may be loading and take none for a while.
const MOST_HERE: usize = 256;
/// Later than this a shot is no shot any more: nobody sends or shows it.
pub const LIFE: Duration = Duration::from_millis(1500);
/// Without an answer for this long something goes out again.
const AGAIN: [Duration; 2] = [Duration::from_millis(50), Duration::from_millis(250)];

/// The same, by how long it takes there and back.
pub fn patience(round_trip: Duration) -> Duration {
    (round_trip + round_trip / 2).clamp(AGAIN[0], AGAIN[1])
}

/// A shot with its number and when it was fired, in thousandths of a second by
/// the clock both games share, 0 when that is not known.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Numbered {
    pub id: u32,
    pub at: u32,
    pub shot: Shot,
}

/// Whether the other side would take these places.
pub fn is_sane(shot: &Shot) -> bool {
    let places = shot.from.iter().chain(&shot.to);
    // Not a number is not below anything.
    places.into_iter().all(|v| v.abs() <= MOST_PLACE)
}

/// How long ago that was, by the shared clock.
pub fn age(at: u32, now: u32) -> Option<Duration> {
    let past = now.wrapping_sub(at) as i32;
    (at != 0 && now != 0).then(|| Duration::from_millis(past.max(0) as u64))
}

fn pack(out: &mut Vec<u8>, one: &Numbered) {
    let Shot {
        shooter,
        from,
        to,
        weapon,
        quiet,
    } = one.shot;
    for word in [one.id, one.at, shooter, weapon, quiet] {
        out.extend(word.to_le_bytes());
    }
    for v in from.into_iter().chain(to) {
        out.extend(v.to_le_bytes());
    }
}

struct Waiting {
    one: Numbered,
    since: Instant,
    sent: Option<Instant>,
}

/// What became of the shots since the last look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sent {
    pub first: u32,
    pub again: u32,
    /// Never answered in time.
    pub given_up: u32,
}

/// Shots wait here until the other side has them.
#[derive(Default)]
pub struct ShotsOut {
    next: u32,
    waiting: VecDeque<Waiting>,
    pub sent: Sent,
}

impl ShotsOut {
    /// The number it got, `None` when there is no room.
    pub fn add(&mut self, shot: Shot, at: u32, now: Instant) -> Option<u32> {
        if self.waiting.len() >= MOST_WAITING {
            return None;
        }
        let id = self.next;
        self.next = self.next.wrapping_add(1);
        self.waiting.push_back(Waiting {
            one: Numbered { id, at, shot },
            since: now,
            sent: None,
        });
        Some(id)
    }

    /// The next message: the oldest number that still counts, and the shots
    /// that are new or were not answered in time. `None` when nothing is due.
    pub fn send(&mut self, now: Instant, round_trip: Duration) -> Option<(u32, Vec<u8>)> {
        let before = self.waiting.len();
        self.waiting.retain(|w| now - w.since < LIFE);
        self.sent.given_up += (before - self.waiting.len()) as u32;
        let oldest = self.waiting.front()?.one.id;
        let again = patience(round_trip);
        let due = self
            .waiting
            .iter_mut()
            .take_while(|w| w.one.id.wrapping_sub(oldest) <= SPAN)
            .filter(|w| w.sent.is_none_or(|t| now - t >= again))
            .take(MOST);
        let mut out = Vec::new();
        for w in due {
            match w.sent.replace(now) {
                None => self.sent.first += 1,
                Some(_) => self.sent.again += 1,
            }
            pack(&mut out, &w.one);
        }
        (!out.is_empty()).then_some((oldest, out))
    }

    /// The other side has all before `next`, and those after it whose bit is
    /// set. Gives back how long each took.
    pub fn got(&mut self, next: u32, more: u64, now: Instant) -> Vec<Duration> {
        let mut took = Vec::new();
        self.waiting.retain(|w| {
            // Below 0 when it is one of those before.
            let past = w.one.id.wrapping_sub(next) as i32;
            let here = past < 0 || (1..=64).contains(&past) && more >> (past - 1) & 1 == 1;
            if here {
                took.push(now - w.since);
            }
            !here
        });
        took
    }

    /// How many are on the way, and for how long the oldest is.
    pub fn waits(&self, now: Instant) -> Option<(usize, Duration)> {
        Some((self.waiting.len(), now - self.waiting.front()?.since))
    }

    /// Nobody is there. The numbers go on, so that the other side can tell old
    /// shots from new ones when they are back.
    pub fn clear(&mut self) {
        self.waiting.clear();
    }
}

/// What one message brought.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Come {
    pub new: Vec<Numbered>,
    /// Were here before.
    pub double: u32,
    /// Places that can't be.
    pub bad: u32,
    /// Found no room.
    pub full: Vec<Numbered>,
}

/// The other end of `ShotsOut`.
#[derive(Default)]
pub struct ShotsIn {
    begun: bool,
    /// All before this one are here, or the sender gave them up.
    next: u32,
    /// Those after it that are here, the lowest bit for the one right behind.
    more: u64,
    list: Vec<Numbered>,
}

impl ShotsIn {
    /// `None` for what is no list of shots. A single bad shot is left out and
    /// counts as here: it would be as bad the next time.
    pub fn add(&mut self, oldest: u32, bytes: &[u8]) -> Option<Come> {
        if !bytes.len().is_multiple_of(BYTES) || bytes.len() > MOST * BYTES {
            return None;
        }
        self.move_to(oldest);
        let mut come = Come::default();
        let mut r = Reader(bytes);
        while !r.0.is_empty() {
            let [id, at, shooter, weapon, quiet] = r.words()?;
            let [a, b, c, x, y, z] = r.words()?.map(f32::from_bits);
            let one = Numbered {
                id,
                at,
                shot: Shot {
                    shooter,
                    from: [a, b, c],
                    to: [x, y, z],
                    weapon,
                    quiet,
                },
            };
            match self.note(id) {
                None => {}
                Some(false) => come.double += 1,
                Some(true) if !is_sane(&one.shot) => come.bad += 1,
                Some(true) if self.list.len() >= MOST_HERE => come.full.push(one),
                Some(true) => {
                    self.list.push(one);
                    come.new.push(one);
                }
            }
        }
        Some(come)
    }

    /// Whether it is a new one; `None` when it is too far ahead to remember,
    /// then it has to come again.
    fn note(&mut self, id: u32) -> Option<bool> {
        let past = id.wrapping_sub(self.next) as i32;
        match past {
            ..0 => Some(false),
            0 => {
                self.pass();
                Some(true)
            }
            1..=64 => {
                let bit = 1 << (past - 1);
                let new = self.more & bit == 0;
                self.more |= bit;
                Some(new)
            }
            _ => None,
        }
    }

    /// `next` itself is here: on to the first one that is not.
    fn pass(&mut self) {
        loop {
            self.next = self.next.wrapping_add(1);
            let here = self.more & 1 == 1;
            self.more >>= 1;
            if !here {
                return;
            }
        }
    }

    /// The sender does not wait for anything before `oldest` any more.
    fn move_to(&mut self, oldest: u32) {
        let by = oldest.wrapping_sub(self.next);
        if !std::mem::replace(&mut self.begun, true) {
            self.next = oldest;
            return;
        }
        if by == 0 || by >= 1 << 31 {
            return;
        }
        let here = by <= 64 && self.more >> (by - 1) & 1 == 1;
        self.more = self.more.checked_shr(by).unwrap_or(0);
        self.next = oldest;
        if here {
            self.pass();
        }
    }

    /// What to answer with.
    pub fn answer(&self) -> (u32, u64) {
        (self.next, self.more)
    }

    /// The next ones to show, at most so many, the other player's first; the
    /// rest waits for the next frame. And those that are too old to show.
    pub fn take(&mut self, most: usize, now: u32) -> (Vec<Numbered>, Vec<Numbered>) {
        let is_late = |n: &Numbered| age(n.at, now).is_some_and(|a| a > LIFE);
        let late = self.list.extract_if(.., |n| is_late(n)).collect();
        let next = self.next;
        self.list
            .sort_by_key(|n| (n.shot.shooter != MINE, n.id.wrapping_sub(next) as i32));
        let rest = self.list.split_off(most.min(self.list.len()));
        (std::mem::replace(&mut self.list, rest), late)
    }
}
