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
static SENT: Mutex<Option<(Instant, u8)>> = Mutex::new(None);
static THEIRS: Mutex<Option<(Instant, Told)>> = Mutex::new(None);
/// How Jason and Lucia are in our game, as places in `WORDS`.
static STATUS: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];

/// Health, and how the character is, with what is on the screen.
pub type Told = (Amounts, u8);

/// What somebody has on their screen in place of the game.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(u8)]
pub enum Screen {
    #[default]
    Game,
    /// The menu, or anything else that lets the game stand still.
    Paused,
    Map,
    /// The game takes no steps: it loads, or hangs.
    Waits,
    Photo,
}

impl Screen {
    const ALL: [Screen; 5] = [
        Screen::Game,
        Screen::Paused,
        Screen::Map,
        Screen::Waits,
        Screen::Photo,
    ];

    fn word(self) -> &'static str {
        match self {
            Screen::Game => "",
            Screen::Paused => "Paused",
            Screen::Map => "In the map",
            Screen::Waits => "Loading",
            Screen::Photo => "Taking a photo",
        }
    }
}

/// The lower half of the told byte is how they are, the upper one the screen.
const HOW: u8 = 15;
const SCREEN_AT: u32 = 4;
/// What was on our screen in the last step.
static SCREEN: AtomicU8 = AtomicU8::new(0);
/// Without a step for so long the game does not go on.
const NO_STEP: Duration = Duration::from_millis(900);
/// Waits that long at most for a friend whose game does not go on: longer than
/// any loading.
const PATIENCE: Duration = Duration::from_secs(180);
/// They have to go on saying so.
const SAYS_SO: Duration = Duration::from_secs(2);

/// What is on our screen, once in each step.
pub fn screen_is(now: Screen) {
    let was = SCREEN.swap(now as u8, Ordering::Relaxed);
    if was != now as u8 {
        crate::say(&format!("screen: {now:?}, the friend is told"));
    }
}

/// The same for the sender, which also goes on while the game does not.
fn our_screen() -> Screen {
    let last = SCREEN.load(Ordering::Relaxed);
    let last = Screen::ALL
        .get(usize::from(last))
        .copied()
        .unwrap_or_default();
    match crate::stands_still() > NO_STEP {
        true if last != Screen::Game => last,
        true if crate::hook::hook_screens::stands() => Screen::Paused,
        true => Screen::Waits,
        false => last,
    }
}

fn screen_of(status: u8) -> Screen {
    let at = usize::from(status >> SCREEN_AT);
    Screen::ALL.get(at).copied().unwrap_or_default()
}

/// Since when the friend's game does not go on.
static THEY_WAIT: Mutex<Option<Instant>> = Mutex::new(None);

/// The friend's game stands still, and they still say so: what is known of them
/// and their world stays until it goes on.
pub fn friend_waits() -> bool {
    let says_so = locked(&THEIRS)
        .is_some_and(|t| t.0.elapsed() < SAYS_SO && screen_of(t.1.1) != Screen::Game);
    says_so && locked(&THEY_WAIT).is_some_and(|t| t.elapsed() < PATIENCE)
}

/// The same, for so long already.
pub fn friend_waits_for(long: Duration) -> bool {
    friend_waits() && locked(&THEY_WAIT).is_some_and(|t| t.elapsed() >= long)
}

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
    let (amounts, how) = (*locked(&OURS))?;
    let status = how & HOW | (our_screen() as u8) << SCREEN_AT;
    let mut sent = locked(&SENT);
    // A change goes out at once.
    if sent.is_some_and(|(t, was)| was == status && t.elapsed() < OFTEN) {
        return None;
    }
    *sent = Some((Instant::now(), status));
    Some((amounts, status))
}

pub fn heard((amounts, status): Told) {
    let before = locked(&THEIRS).replace((Instant::now(), (sane(amounts), status)));
    let (was, now) = (before.map(|b| screen_of(b.1.1)), screen_of(status));
    if was != Some(now) && (was.is_some() || now != Screen::Game) {
        crate::say(&format!("screen: the friend has {now:?}"));
    }
    let mut waits = locked(&THEY_WAIT);
    match now {
        Screen::Game => *waits = None,
        _ => {
            waits.get_or_insert_with(Instant::now);
        }
    }
}

fn theirs() -> Option<Told> {
    let theirs = locked(&THEIRS).filter(|t| t.0.elapsed() < STALE);
    theirs.map(|t| t.1)
}

/// For the log: ours and theirs.
pub fn told() -> String {
    let of = |all: Option<Told>| match all {
        Some(([now, most], status)) => {
            let word = WORDS.get(usize::from(status & HOW)).map_or("?", |w| w.0);
            format!("{now}/{most} {word} {}", screen_of(status).word())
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
                // What they do now says more than how they feel.
                status: match screen_of(status) {
                    Screen::Game => WORDS.get(usize::from(status & HOW)).map_or("", |w| w.1),
                    other => other.word(),
                },
                long: long.round() as i32,
                full: full.round() as i32,
                hit: self.hit.is_some_and(|t| t.elapsed() < RED),
                low: health < LOW,
            }),
            ..View::default()
        })
    }
}
