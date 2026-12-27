//! For the log: what this game does, so that it can be laid beside what the
//! other game did at the same time. Whatever happens in one of them only is
//! something that is not shared yet, or did not arrive.
//!
//! - which functions scripts call and which the game runs by itself, when they
//!   begin and when they are quiet again (`hook_tiny.rs`);
//! - what kinds of news the game tells itself;
//! - what our character and the friend's body begin to do;
//! - cars on hooks and trailers, and why not;
//! - what appears near us and goes away.
//!
//! Both games write all of it down the whole time, always as `what time: which`,
//! with the time that both count. The guest's log goes to the host while they
//! play, so that the two can be laid side by side.

use crate::hook::{self, hook_tiny};
use crate::{place_of, say};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_secs(1);
/// Looks without a call until something counts as quiet.
const QUIET: u8 = 20;
/// Looks between two lists of all that ran.
const LATELY: usize = 10;
/// In one line of the log.
const EACH: usize = 40;
/// Each second. Counting those costs more than it tells, when it lasts for a few
/// looks.
const TOO_OFTEN: f32 = 60_000.0;
const OFTEN: u8 = 3;

/// When things begin and when they are over, out of how often each was counted.
#[derive(Default)]
pub struct Tracks {
    last: Vec<u32>,
    /// Looks until it is quiet, 0 when it is.
    left: Vec<u8>,
    /// What ran since the last list, and in how many looks.
    lately: HashMap<usize, u32>,
    looks: usize,
}

/// What a look showed: what began and how often it ran, and what is quiet now.
#[derive(Debug, Default, PartialEq)]
pub struct Change {
    pub begun: Vec<(usize, u32)>,
    pub over: Vec<usize>,
    /// All that ran since the last look.
    pub now: Vec<(usize, u32)>,
    /// Now and then: all that ran since the last time, and how often.
    pub ran: Vec<(usize, u32)>,
}

impl Tracks {
    pub fn look(&mut self, counts: impl Iterator<Item = u32>) -> Change {
        let mut out = Change::default();
        for (at, count) in counts.enumerate() {
            if at == self.last.len() {
                self.last.push(0);
                self.left.push(0);
            }
            let many = count.wrapping_sub(self.last[at]);
            self.last[at] = count;
            let left = &mut self.left[at];
            if many > 0 {
                if *left == 0 {
                    out.begun.push((at, many));
                }
                *left = QUIET;
                *self.lately.entry(at).or_default() += many;
                out.now.push((at, many));
            } else if *left > 0 {
                *left -= 1;
                if *left == 0 {
                    out.over.push(at);
                }
            }
        }
        self.looks += 1;
        if self.looks >= LATELY {
            self.looks = 0;
            out.ran = self.lately.drain().collect();
            out.ran.sort_unstable();
        }
        out
    }
}

/// What somebody does, by the game's own numbers.
#[derive(Default)]
struct Deeds {
    /// When each was last seen: many come and go in every step.
    seen: HashMap<u16, Instant>,
}

impl Deeds {
    /// What they do now and did not do for a while.
    fn fresh(&mut self, now: Instant, does: &[u16]) -> Vec<u16> {
        const WHILE: Duration = Duration::from_secs(10);
        self.seen.retain(|_, since| now - *since < WHILE);
        let fresh = does.iter().filter(|d| !self.seen.contains_key(d));
        let mut fresh: Vec<u16> = fresh.copied().collect();
        fresh.sort_unstable();
        fresh.dedup();
        self.seen.extend(does.iter().map(|d| (*d, now)));
        fresh
    }
}

#[derive(Default)]
struct Seen {
    looked: Option<Instant>,
    code: Tracks,
    news: Tracks,
    deeds: [Deeds; 2],
    /// Cars, people and things near us by their numbers, and what they are.
    near: Option<[HashMap<u32, String>; 3]>,
    place: [f32; 3],
    run_from: usize,
    /// How many looks found each of them running too often.
    often: Vec<u8>,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

fn time() -> u64 {
    crate::link_time()
}

fn lines(what: &str, all: Vec<String>) {
    for some in all.chunks(EACH) {
        say(&format!("{what} {}: {}", time(), some.join(" ")));
    }
}

fn hex(all: &[u16]) -> String {
    let all: Vec<String> = all.iter().map(|d| format!("{d:x}")).collect();
    all.join(" ")
}

/// Once in each frame.
///
/// # Safety
/// In place of the game's scripts step.
pub unsafe fn step() {
    let now = Instant::now();
    let mut seen = SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    let seen = seen.get_or_insert_default();
    for held in hook_tiny::take_held() {
        say(&told(held));
    }
    let facts = unsafe { hook::facts() };
    let bodies = [facts.me, facts.person].map(|p| p as *const u8);
    let whose = ["we begin", "the friend's body here begins"];
    for ((body, deeds), who) in bodies.into_iter().zip(&mut seen.deeds).zip(whose) {
        if body.is_null() {
            continue;
        }
        let does = unsafe { hook::doing(body) };
        let fresh = deeds.fresh(now, &does);
        if !fresh.is_empty() {
            say(&format!("{who} {}: {}", time(), hex(&fresh)));
        }
    }
    if seen.looked.is_none_or(|t| now - t >= LOOK) {
        let long = seen.looked.map_or(0.0, |t| (now - t).as_secs_f32());
        seen.looked = Some(now);
        seen.count(long);
        if !bodies[0].is_null() {
            unsafe { seen.look_around(place_of(bodies[0]), long) };
        }
    }
}

/// A car on a hook or a trailer, and the game's answer.
fn told(hook_tiny::Held { how, cars, answer }: hook_tiny::Held) -> String {
    let [a, b] = cars;
    let what = [
        "puts it on its hook",
        "looks for its hook near it",
        "hitches it",
    ][how];
    let why = match (how, answer) {
        (_, 0) => "done",
        (0 | 1, 1) => "it has nothing that holds",
        (1, 2) => "nothing of it can be hooked",
        (_, 3) if how < 2 => "it is not a kind that can",
        (1, 4) => "the hook is too far from it",
        (0 | 1, 5) => "it has no hook",
        (0 | 1, 6) => "it has no such hook",
        (0 | 1, 7) => "something else holds it",
        (0 | 1, 8) => "the hook has something already, or this game may not move it",
        (0 | 1, 9) => "it is the same car",
        (0 | 1, 0xD) => "it has no body to hold",
        (2, 3) => "it has no hitch",
        (2, 6) => "it has a trailer already",
        (2, 7) => "this game may not move it",
        _ => "refused",
    };
    format!(
        "hold {}: {a:x} and {b:x}: {what}: {why} ({answer:x})",
        time()
    )
}

impl Seen {
    /// `long`: seconds since the last time.
    fn count(&mut self, long: f32) {
        let change = self.code.look(hook_tiny::counts());
        self.often.resize(hook_tiny::many(), 0);
        for (at, many) in &change.now {
            if *many as f32 <= TOO_OFTEN * long.max(1.0) {
                continue;
            }
            self.often[*at] = self.often[*at].saturating_add(1);
            if self.often[*at] == OFTEN {
                hook_tiny::leave_out(*at);
                let place = hook_tiny::place(*at);
                say(&format!("code left out {}: {place:x}*{many}", time()));
            }
        }
        let begun = change.begun.iter();
        let begun = begun.map(|&(at, many)| {
            format!("{:x}*{many}{}", hook_tiny::place(at), hook_tiny::caller(at))
        });
        lines("code begins", begun.collect());
        let over = change.over.iter().map(|&at| {
            hook_tiny::ask(at);
            format!("{:x}", hook_tiny::place(at))
        });
        lines("code quiet", over.collect());
        let ran = change.ran.iter();
        let ran = ran.map(|&(at, many)| format!("{:x}*{many}", hook_tiny::place(at)));
        lines("code ran", ran.collect());
        let change = self.news.look(hook_tiny::news_counts());
        let begun = change.begun.iter();
        let begun = begun.map(|&(at, many)| format!("{:x}*{many}", hook_tiny::news_kind(at)));
        lines("news begins", begun.collect());
        let over = change.over.iter();
        let over = over.map(|&at| format!("{:x}", hook_tiny::news_kind(at)));
        lines("news quiet", over.collect());
        let ran = change.ran.iter();
        let ran = ran.map(|&(at, many)| format!("{:x}*{many}", hook_tiny::news_kind(at)));
        lines("news ran", ran.collect());
        let from = hook_tiny::run_from();
        if from.len() != self.run_from && !from.is_empty() {
            self.run_from = from.len();
            let from: Vec<String> = from.iter().take(EACH).map(|f| format!("{f:x}")).collect();
            say(&format!("code: scripts are run from {}", from.join(" ")));
        }
    }

    /// What appeared near us since the last time, and what is gone.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn look_around(&mut self, here: [f32; 3], long: f32) {
        /// Metres. Of things there are many, most of them part of the map.
        const NEAR: [f32; 3] = [60.0, 60.0, 25.0];
        const KINDS: [(usize, &str); 3] = [(2, "car"), (3, "person"), (4, "thing")];
        /// What passes by faster than this, in m/s, only appears for us.
        const FAST: f32 = 9.0;
        const MOST: usize = 12;
        let far = |a: [f32; 3], b: [f32; 3]| {
            let off = a.iter().zip(b).map(|(a, b)| (a - b).powi(2));
            off.sum::<f32>().sqrt()
        };
        let fast = far(here, self.place) > FAST * long.max(0.1);
        self.place = here;
        // Whatever leaves a little later than it came is not told twice.
        let mut now = <[HashMap<u32, String>; 3]>::default();
        let mut around = <[HashSet<u32>; 3]>::default();
        for (i, (kind, _)) in KINDS.into_iter().enumerate() {
            for (number, at) in unsafe { hook::everyone(kind) } {
                let place = unsafe { place_of(at) };
                let off = far(place, here);
                if off > NEAR[i] + 15.0 {
                    continue;
                }
                around[i].insert(number);
                let known = self.near.as_ref().and_then(|n| n[i].get(&number));
                let name = match known {
                    Some(name) => name.clone(),
                    None if off > NEAR[i] => continue,
                    None => {
                        let model = unsafe { hook::entity_model(at) } as u32;
                        let [x, y, z] = place;
                        format!("{number:x} {model:08x} at {x:.0} {y:.0} {z:.0}")
                    }
                };
                now[i].insert(number, name);
            }
        }
        let before = self.near.replace(now);
        let (Some(before), Some(now)) = (before, &self.near) else {
            return;
        };
        if fast {
            return;
        }
        for (i, (_, what)) in KINDS.into_iter().enumerate() {
            let new = now[i].iter().filter(|(n, _)| !before[i].contains_key(n));
            // Those that only went out of reach are still there.
            let gone = before[i].iter().filter(|(n, _)| !around[i].contains(n));
            for (how, some) in [
                ("appears", new.collect::<Vec<_>>()),
                ("is gone", gone.collect()),
            ] {
                if some.is_empty() {
                    continue;
                }
                let names: Vec<&str> = some.iter().take(MOST).map(|(_, n)| n.as_str()).collect();
                let more = match some.len().saturating_sub(MOST) {
                    0 => String::new(),
                    more => format!("; and {more} more"),
                };
                let names = names.join("; ");
                say(&format!("{what} {how} {}: {names}{more}", time()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn begins_once_and_is_quiet_later() {
        let mut tracks = Tracks::default();
        assert_eq!(tracks.look([0, 0].into_iter()).begun, []);
        assert_eq!(tracks.look([3, 0].into_iter()).begun, [(0, 3)]);
        assert_eq!(tracks.look([5, 1].into_iter()).begun, [(1, 1)]);
        let quiet = (1..QUIET).map(|_| tracks.look([5, 1].into_iter()));
        let quiet: Vec<_> = quiet.collect();
        assert!(
            quiet
                .iter()
                .all(|c| c.begun.is_empty() && c.over.is_empty())
        );
        let ran: Vec<_> = quiet.into_iter().flat_map(|c| c.ran).collect();
        assert_eq!(ran, [(0, 5), (1, 1)]);
        assert_eq!(tracks.look([5, 1].into_iter()).over, [0, 1]);
        assert_eq!(tracks.look([6, 1].into_iter()).begun, [(0, 1)]);
    }

    #[test]
    fn says_only_what_is_new() {
        let mut deeds = Deeds::default();
        let now = Instant::now();
        assert_eq!(deeds.fresh(now, &[4, 1, 4]), [1, 4]);
        let later = now + Duration::from_secs(9);
        assert_eq!(deeds.fresh(later, &[1, 7]), [7]);
        assert_eq!(deeds.fresh(later + Duration::from_secs(5), &[1, 4]), [4]);
    }
}
