//! How much health the friend has, under our own bars at the top left and drawn
//! like our health, as long as that player's strength makes it. How full it is
//! comes with every step, the numbers behind it a few times a second.

use crate::overlay::View;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Health and the most of it, in the game's own numbers.
pub type Amounts = [f32; 2];

const OFTEN: Duration = Duration::from_millis(200);
/// Older than this it isn't shown any more.
const STALE: Duration = Duration::from_secs(5);
/// How long it stays red after a hit.
const RED: Duration = Duration::from_millis(700);
/// Of 255: below it the health is red all the time.
const LOW: u8 = 64;

/// How long the host's bar is on the screen, 1080 high, from a picture. What
/// that is for each of the game's numbers is not known yet: the host's amount
/// stands for this length, and the friend's is measured against it.
const LONG: f32 = 62.5;
const SHORTEST: f32 = 20.0;
pub const LONGEST: f32 = 260.0;

/// What the window draws, in pixels of a screen 1080 high.
#[derive(Clone, Debug, PartialEq)]
pub struct Bars {
    pub name: String,
    /// How long the whole bar is and how much of it is full.
    pub long: i32,
    pub full: i32,
    /// Tired and the like, empty for nothing to say.
    pub status: &'static str,
    pub hit: bool,
    pub low: bool,
}

static OURS: Mutex<Option<Told>> = Mutex::new(None);
static SENT: Mutex<Option<Instant>> = Mutex::new(None);
static THEIRS: Mutex<Option<(Instant, Told)>> = Mutex::new(None);
/// How Jason and Lucia are in our game, as places in `WORDS`.
static STATUS: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];

/// Health, and how the character is.
pub type Told = (Amounts, u8);

/// The script's word, and what is shown for it. The first is for not knowing.
const WORDS: [(&str, &str); 5] = [
    ("", ""),
    ("healthy", ""),
    ("hungry", "Hungry"),
    ("tired", "Tired"),
    ("unhealthy", "Hungry, tired"),
];

/// The game's script said how somebody is: 0 for Jason, 1 for Lucia.
pub fn status_is(who: u32, word: u32) {
    let of = |w: &(&str, &str)| crate::menu::number_of(w.0) == word;
    let which = WORDS.iter().skip(1).position(of).map_or(0, |i| i + 1);
    if let Some(one) = STATUS.get(who as usize)
        && one.swap(which as u8, Ordering::Relaxed) != which as u8
    {
        let name = ["Jason", "Lucia"][who as usize];
        crate::say(&format!("status: {name} is {} ({word:x})", WORDS[which].0));
    }
}

fn status_of(character: u32) -> u8 {
    let who = [crate::hook::JASON, crate::hook::LUCIA];
    let at = who.iter().position(|w| *w == character);
    at.map_or(0, |i| STATUS[i].load(Ordering::Relaxed))
}

fn locked<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

fn sane([now, most]: Amounts) -> Amounts {
    const MOST: f32 = 1e6;
    match now.is_finite() && (0.0..MOST).contains(&most) {
        true => [now.clamp(0.0, most), most],
        false => [0.0; 2],
    }
}

pub fn ours(amounts: Amounts, character: u32) {
    *locked(&OURS) = Some((sane(amounts), status_of(character)));
}

/// What is to be told now, if it is time for it.
pub fn next() -> Option<Told> {
    let told = (*locked(&OURS))?;
    let mut sent = locked(&SENT);
    if sent.is_some_and(|t| t.elapsed() < OFTEN) {
        return None;
    }
    *sent = Some(Instant::now());
    Some(told)
}

pub fn heard((amounts, status): Told) {
    *locked(&THEIRS) = Some((Instant::now(), (sane(amounts), status)));
}

fn theirs() -> Option<Told> {
    let theirs = locked(&THEIRS).filter(|t| t.0.elapsed() < STALE);
    theirs.map(|t| t.1)
}

/// For the log: ours and theirs.
pub fn told() -> String {
    let of = |all: Option<Told>| match all {
        Some(([now, most], status)) => {
            let word = WORDS.get(usize::from(status)).map_or("?", |w| w.0);
            format!("{now}/{most} {word}")
        }
        None => "nothing".into(),
    };
    let ours = *locked(&OURS);
    format!("we {}; the friend {}", of(ours), of(theirs()))
}

/// How long it is for somebody with that much, next to the host's.
pub fn long([_, most]: Amounts, [_, by]: Amounts) -> f32 {
    match most > 0.0 && by > 0.0 {
        true => (LONG * most / by).clamp(SHORTEST, LONGEST),
        false => LONG,
    }
}

/// What to call the friend: the first line of a file next to the mod, or their
/// number.
pub fn name(file: &std::path::Path, we_host: bool) -> String {
    const MOST: usize = 16;
    let text = std::fs::read_to_string(file).ok();
    let line = text.as_deref().and_then(|t| t.lines().next());
    let line = line.unwrap_or_default().trim_start_matches('\u{feff}');
    let own: String = line.trim().chars().take(MOST).collect();
    match own.is_empty() {
        true => if we_host { "PLAYER 2" } else { "PLAYER 1" }.into(),
        false => own.to_uppercase(),
    }
}

/// Notices when they lose health.
#[derive(Default)]
pub struct Watch {
    before: Option<u8>,
    hit: Option<Instant>,
}

impl Watch {
    pub fn view(&mut self, we_host: bool, name: &str, health: Option<u8>) -> Option<View> {
        let Some(health) = health else {
            *self = Watch::default();
            return None;
        };
        if self.before.is_some_and(|b| health < b) {
            self.hit = Some(Instant::now());
        }
        self.before = Some(health);
        let (all, status) = theirs().unwrap_or_default();
        let host = match we_host {
            true => (*locked(&OURS)).unwrap_or_default().0,
            false => all,
        };
        let long = long(all, host);
        let full = long * f32::from(health) / 255.0;
        Some(View {
            bars: Some(Bars {
                name: name.into(),
                status: WORDS.get(usize::from(status)).map_or("", |w| w.1),
                long: long.round() as i32,
                full: full.round() as i32,
                hit: self.hit.is_some_and(|t| t.elapsed() < RED),
                low: health < LOW,
            }),
            ..View::default()
        })
    }
}
