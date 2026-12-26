//! What Jason and Lucia have in the bank (BucketMe), and what each carries. Both
//! games keep the same accounts and the same two wallets; the wallets stay each
//! their own. Without that the guest's cash would be gone the next time, as they
//! play on a copy of the host's save.
//!
//! The host's amounts count: they go into the host's save. What the guest pays
//! in or spends goes to the host as one sum since the start, so that a message
//! that is lost or comes twice makes no difference.

use crate::fight::Event;
use crate::hook;
use crate::link::Link;
use std::hash::{BuildHasher, RandomState};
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
/// Nobody pays in or spends so much at once: another save was loaded.
const JUMP: i64 = 20_000_000;

/// Some of the money, as the game keeps it: many of these can make up all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    pub id: [u32; 4],
    pub amount: i64,
}

/// An account: what is in it, and where the game puts what comes in.
#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub id: [u32; 4],
    pub slot: u32,
    pub stacks: Vec<Stack>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// How much, into which account and slot.
    Give(i32, [u32; 4], u32),
    Use([u32; 4], i32),
}

impl Change {
    fn sum(self) -> i64 {
        match self {
            Change::Give(amount, ..) => amount.into(),
            Change::Use(_, amount) => -i64::from(amount),
        }
    }
}

impl Account {
    pub fn sum(&self) -> i64 {
        self.stacks.iter().map(|s| s.amount).sum()
    }

    /// The next step from what there is to what there should be.
    pub fn next(&self, wanted: i64) -> Option<Change> {
        let few = |v: i64| i32::try_from(v).unwrap_or(i32::MAX);
        let most = self.stacks.iter().max_by_key(|s| s.amount);
        match wanted - self.sum() {
            0 => None,
            more if more > 0 => Some(Change::Give(few(more), self.id, self.slot)),
            less => most
                .filter(|s| s.amount > 0)
                .map(|s| Change::Use(s.id, few(s.amount.min(-less)))),
        }
    }
}

/// What the two tell each other.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Told {
    /// What is in the two accounts of the host; the guest leaves it out.
    pub now: [Option<i64>; 2],
    /// Which start of the guest's game this is about.
    pub start: u32,
    /// What the guest paid in (or spent) since then; from the host: how much
    /// of that is in the host's accounts.
    pub sums: [i64; 2],
}

/// Tells our own changes from what the player does.
#[derive(Default)]
struct Watch {
    was: Option<i64>,
    /// What we asked for, and when.
    asked: Option<(i64, Instant)>,
    tries: u8,
    /// Asked for and given up; the game may still do it.
    late: Vec<i64>,
}

impl Watch {
    /// What the player did, and whether what we asked for is done.
    fn look(&mut self, now: i64) -> (i64, Option<i64>) {
        let Some(was) = self.was.replace(now) else {
            return (0, None);
        };
        let change = now - was;
        if change == 0 {
            return (0, None);
        }
        if let Some((ours, _)) = self.asked.take() {
            self.tries = 0;
            return (change - ours, Some(ours));
        }
        if let Some(at) = self.late.iter().position(|l| *l == change) {
            self.late.remove(at);
            return (0, None);
        }
        if change.abs() > JUMP {
            return (0, None);
        }
        (change, None)
    }

    /// Whether to ask for this now.
    fn ask(&mut self, change: i64) -> bool {
        if let Some((ours, when)) = self.asked {
            if when.elapsed() < PATIENCE {
                return false;
            }
            self.late.push(ours);
            self.asked = None;
        }
        if self.tries >= TRIES {
            return false;
        }
        self.tries += 1;
        self.asked = Some((change, Instant::now()));
        true
    }
}

#[derive(Default)]
pub struct Cash {
    told: Option<(Told, Instant)>,
    heard: Option<Told>,
    watch: [Watch; 2],
    /// The guest's: what was paid in here. The host's: how much of it is done.
    sums: [i64; 2],
    start: Option<u32>,
    looked: Option<Instant>,
}

impl Cash {
    pub fn heard(&mut self, told: Told, host: bool) {
        if host && self.start != Some(told.start) {
            // Somebody new, or this game was started again: what they did so
            // far is in our save, or it is lost. It never counts twice.
            self.start = Some(told.start);
            self.sums = told.sums;
        }
        let news = self.heard.is_none_or(|h| h != told);
        self.heard = Some(told);
        if news {
            self.watch.iter_mut().for_each(|w| w.tries = 0);
        }
    }

    /// One look at the accounts: what to do here, and what to tell.
    pub fn look(
        &mut self,
        accounts: &[Option<Account>; 2],
        host: bool,
    ) -> ([Option<Change>; 2], Option<Told>) {
        let start = *self.start.get_or_insert_with(|| {
            if host {
                0
            } else {
                RandomState::new().hash_one(0) as u32 | 1
            }
        });
        let mut changes = [None; 2];
        let mut now = [None; 2];
        for (i, account) in accounts.iter().enumerate() {
            let Some(account) = account else {
                // Another save comes: begin again with what it has.
                self.watch[i] = Watch::default();
                continue;
            };
            let there = account.sum();
            now[i] = Some(there);
            let (own, done) = self.watch[i].look(there);
            let wanted = if host {
                self.sums[i] += done.unwrap_or(0);
                let heard = self.heard.map_or(self.sums[i], |h| h.sums[i]);
                Some((there + heard - self.sums[i]).max(0))
            } else {
                self.sums[i] += own;
                let known = self.heard.filter(|h| h.start == start);
                known.and_then(|h| Some((h.now[i]? + self.sums[i] - h.sums[i]).max(0)))
            };
            let change = wanted.and_then(|wanted| account.next(wanted));
            changes[i] = change.filter(|c| self.watch[i].ask(c.sum()));
        }
        let tell = Told {
            now: if host { now } else { [None; 2] },
            start,
            sums: self.sums,
        };
        if accounts.iter().all(Option::is_none) {
            return (changes, None);
        }
        // A host that was started again has not heard of us yet.
        let new = !host && self.heard.is_some_and(|h| h.start != start);
        let known = self.told.filter(|t| t.1.elapsed() < AGAIN && !new);
        if known.is_some_and(|t| t.0 == tell) {
            return (changes, None);
        }
        self.told = Some((tell, Instant::now()));
        (changes, Some(tell))
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self, link: &Link, host: bool, wallet: bool) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        let place = if wallet { hook::WALLET } else { hook::BANK };
        let accounts = WHO.map(|who| unsafe { hook::money(who, place) });
        let (changes, tell) = self.look(&accounts, host);
        if let Some(tell) = tell {
            link.tell(&Event::Cash(wallet, tell));
        }
        for (who, change) in WHO.into_iter().zip(changes) {
            if let Some(change) = change {
                unsafe { hook::change_cash(who, change) };
            }
        }
    }
}
