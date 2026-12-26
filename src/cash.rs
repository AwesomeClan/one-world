//! The money of Jason and Lucia. The host's story earns and spends it; the
//! guest's game is brought to the same amounts. The host's own is only read:
//! it goes into their save.

use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use std::time::{Duration, Instant};

/// Whose, in this order.
const WHO: [u32; 2] = [hook::JASON, hook::LUCIA];
const LOOK: Duration = Duration::from_secs(1);
/// How often one that did not change is told: the guest may have come later.
const AGAIN: Duration = Duration::from_secs(5);
/// The game needs a moment for a change.
const PATIENCE: Duration = Duration::from_secs(2);
/// It is left alone when it does not do as asked so often.
const TRIES: u8 = 3;
/// More than anybody can have.
pub const MOST: i64 = 1 << 40;

/// Some of the money, as the game keeps it: many of these can make up all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    pub id: [u32; 4],
    pub amount: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Give(i32),
    Use([u32; 4], i32),
}

/// The next step from what there is to what there should be.
pub fn next(stacks: &[Stack], wanted: i64) -> Option<Change> {
    let there: i64 = stacks.iter().map(|s| s.amount).sum();
    let few = |v: i64| i32::try_from(v).unwrap_or(i32::MAX);
    let most = stacks.iter().max_by_key(|s| s.amount);
    match wanted - there {
        0 => None,
        more if more > 0 => Some(Change::Give(few(more))),
        less => most
            .filter(|s| s.amount > 0)
            .map(|s| Change::Use(s.id, few(s.amount.min(-less)))),
    }
}

#[derive(Default)]
struct Asked {
    /// What there was when it was asked, and what was wanted.
    at: Option<(i64, i64, Instant)>,
    tries: u8,
}

impl Asked {
    /// Whether to ask now, or once more.
    fn again(&mut self, there: i64, wanted: i64) -> bool {
        match self.at {
            Some((was, goal, when)) if (was, goal) == (there, wanted) => {
                if when.elapsed() < PATIENCE || self.tries >= TRIES {
                    return false;
                }
                self.tries += 1;
            }
            _ => self.tries = 1,
        }
        self.at = Some((there, wanted, Instant::now()));
        true
    }
}

#[derive(Default)]
pub struct Cash {
    told: Option<([i64; 2], Instant)>,
    wanted: Option<[i64; 2]>,
    asked: [Asked; 2],
    looked: Option<Instant>,
}

impl Cash {
    pub fn heard(&mut self, amounts: [i64; 2]) {
        self.wanted = Some(amounts);
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self, link: &Link, host: bool) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        let all = WHO.map(|who| unsafe { hook::cash(who) });
        let sum = |all: &[Stack]| all.iter().map(|s| s.amount).sum::<i64>();
        if host {
            let [Some(jason), Some(lucia)] = &all else {
                return;
            };
            let now = [sum(jason), sum(lucia)];
            let known = self.told.filter(|t| t.1.elapsed() < AGAIN);
            if known.is_none_or(|t| t.0 != now) {
                self.told = Some((now, Instant::now()));
                link.tell(&Event::Cash(now));
            }
            return;
        }
        let Some(wanted) = self.wanted else {
            return;
        };
        for (i, stacks) in all.iter().enumerate() {
            let Some(stacks) = stacks else { continue };
            if let Some(change) = next(stacks, wanted[i])
                && self.asked[i].again(sum(stacks), wanted[i])
            {
                unsafe { hook::change_cash(WHO[i], change) };
            }
        }
    }
}
