//! What people of the host's story say to each other: the guest's game runs
//! the same conversation with the bodies it has, and keeps to the host's line.
//! Voices and words on the screen are then its own.

use crate::fight::Event;
use std::time::{Duration, Instant};

/// How often one that goes on is told again: the guest may have come later.
const AGAIN: Duration = Duration::from_secs(1);
/// Without a word for so long it is over.
const OLD: Duration = Duration::from_millis(3_500);
/// Over there: here the last line may still be said to its end.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// How long one line of delay is nothing to worry about.
const LATE: Duration = Duration::from_millis(1_500);
/// One that the game would not take is tried again after this, a few times:
/// what it needs may still be on its way from the disk.
const RETRY: Duration = Duration::from_secs(1);
const TRIES: u8 = 5;
pub const MOST_CAST: usize = 16;
pub const MOST_LINE: u16 = 2_000;

/// In place of somebody's number: the host themself and the friend.
pub const HOST: u32 = 0;
pub const FRIEND: u32 = 1;

/// A conversation by the number the game's files have for it, the line that is
/// said, and who has which role.
#[derive(Clone, Debug, PartialEq)]
pub struct Talk {
    pub id: u32,
    pub line: u16,
    pub cast: Vec<(u32, u32)>,
}

/// One that runs in a game, and how far it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Running {
    pub id: u32,
    pub state: i32,
    pub line: u16,
}

/// From here on it can go to another line.
const LOADED: i32 = 3;
pub const SPEAKS: i32 = 6;
pub const PAUSED: i32 = 7;

/// What the host has told.
#[derive(Default)]
pub struct Told(Vec<(Talk, Instant)>);

impl Told {
    pub fn step(&mut self, now: Vec<Talk>, at: Instant) -> Vec<Event> {
        let mut out = Vec::new();
        self.0.retain(|(old, _)| {
            let goes_on = now.iter().any(|t| t.id == old.id);
            if !goes_on {
                out.push(Event::NoTalk(old.id));
            }
            goes_on
        });
        for talk in now {
            let known = self.0.iter_mut().find(|t| t.0.id == talk.id);
            match known {
                Some((old, when)) if *old == talk && at - *when < AGAIN => {}
                Some(known) => {
                    *known = (talk.clone(), at);
                    out.push(Event::Talk(talk));
                }
                None => {
                    self.0.push((talk.clone(), at));
                    out.push(Event::Talk(talk));
                }
            }
        }
        out
    }
}

/// What has to be done in the guest's game.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Make it, with this cast.
    Make(Talk),
    /// Load it and let it be said.
    Run(u32),
    Go(u32, u16),
    End(u32),
}

struct Wanted {
    talk: Talk,
    heard: Instant,
    over: Option<Instant>,
    tries: u8,
    tried: Option<Instant>,
    /// It was in our game at some time after we made it.
    came: bool,
    late: Option<Instant>,
}

/// What the guest was told.
#[derive(Default)]
pub struct Heard(Vec<Wanted>);

impl Heard {
    pub fn talk(&mut self, talk: Talk, at: Instant) {
        if let Some(known) = self.0.iter_mut().find(|w| w.talk.id == talk.id) {
            (known.talk, known.heard, known.over) = (talk, at, None);
            return;
        }
        self.0.push(Wanted {
            talk,
            heard: at,
            over: None,
            tries: 0,
            tried: None,
            came: false,
            late: None,
        });
    }

    pub fn over(&mut self, id: u32, at: Instant) {
        if let Some(known) = self.0.iter_mut().find(|w| w.talk.id == id) {
            known.over.get_or_insert(at);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn step(&mut self, here: &[Running], at: Instant) -> Vec<Act> {
        let mut out = Vec::new();
        self.0.retain_mut(|w| {
            if at - w.heard >= OLD {
                w.over.get_or_insert(at);
            }
            let id = w.talk.id;
            let Some(now) = here.iter().find(|r| r.id == id) else {
                if w.over.is_some() {
                    return false;
                }
                let again = w.tried.is_none_or(|t| at - t >= RETRY);
                // Said to the end once is enough, though the host is slower.
                if !w.came && w.tries < TRIES && again {
                    w.tries += 1;
                    w.tried = Some(at);
                    out.push(Act::Make(w.talk.clone()));
                }
                return true;
            };
            if w.tries == 0 {
                // A script of this game has it: not ours to touch.
                return w.over.is_none();
            }
            w.came = true;
            if w.over.is_some_and(|o| at - o >= LAST_WORDS) {
                out.push(Act::End(id));
                return false;
            }
            if w.over.is_none() && now.state < SPEAKS {
                out.push(Act::Run(id));
            }
            let behind = w.talk.line.saturating_sub(now.line);
            if behind == 0 || now.state < LOADED || now.state > PAUSED {
                w.late = None;
            } else {
                let since = *w.late.get_or_insert(at);
                if behind > 1 || at - since >= LATE {
                    out.push(Act::Go(id, w.talk.line));
                    w.late = None;
                }
            }
            true
        });
        out
    }

    /// Nothing is shared any more: what we made has to go.
    pub fn stop(&mut self) -> Vec<u32> {
        let made = self.0.drain(..).filter(|w| w.came);
        made.map(|w| w.talk.id).collect()
    }
}
