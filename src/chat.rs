//! The chat: what is being typed, what was said, and how it looks. Nothing in
//! here touches the game, the screen or the keyboard.

use crate::overlay::View;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Letters in one message, and bytes of them on the way.
pub const LONGEST: usize = 160;
pub const MOST_BYTES: usize = LONGEST * 4;
/// Letters that fit in one line of the window.
const LINE: usize = 48;
/// Lines shown while it is open, and while it is not.
const OPEN_LINES: usize = 10;
const SHUT_LINES: usize = 5;
const KEPT: usize = 50;
/// How long the last words stay on the screen.
const STAYS: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    Us,
    Friend,
    /// The mod itself.
    Note,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed {
    Letter(char),
    Back,
    Send,
    Close,
}

#[derive(Default)]
pub struct Chat {
    open: bool,
    /// It is not a message that is typed but our name.
    naming: bool,
    text: String,
    said: VecDeque<(Who, String, Instant)>,
}

/// As it may go to the other side and be shown: one line, not too long.
pub fn clean(text: &str) -> Option<String> {
    let seen = |c: char| {
        !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}')
    };
    let text: String = text.chars().filter(|c| seen(*c)).take(LONGEST).collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// In lines, between words where that is possible.
fn lines(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_inclusive(' ') {
        let mut word: Vec<char> = word.chars().collect();
        let used = out.last().map_or(0, |l| l.chars().count());
        if used > 0 && used + word.len() > LINE {
            out.push(String::new());
        }
        while word.len() > LINE {
            let rest = word.split_off(LINE);
            out.last_mut().unwrap().extend(word);
            out.push(String::new());
            word = rest;
        }
        out.last_mut().unwrap().extend(word);
    }
    out
}

impl Chat {
    pub const fn new() -> Chat {
        Chat {
            open: false,
            naming: false,
            text: String::new(),
            said: VecDeque::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        self.open = true;
    }

    /// For our name, with the one we have to begin with.
    pub fn open_name(&mut self, now: &str) {
        self.open = true;
        self.naming = true;
        self.text = now.to_string();
    }

    pub fn is_naming(&self) -> bool {
        self.naming
    }

    fn longest(&self) -> usize {
        match self.naming {
            true => crate::names::LONGEST,
            false => LONGEST,
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.naming = false;
        self.text.clear();
    }

    /// What is to be sent, if anything. Sending closes it, also when nothing
    /// was typed.
    pub fn press(&mut self, key: Typed) -> Option<String> {
        if !self.open {
            return None;
        }
        match key {
            Typed::Letter(c) => {
                if !c.is_control() && self.text.chars().count() < self.longest() {
                    self.text.push(c);
                }
                None
            }
            Typed::Back => {
                self.text.pop();
                None
            }
            Typed::Close => {
                self.close();
                None
            }
            Typed::Send => {
                let text = clean(&self.text);
                self.close();
                text
            }
        }
    }

    pub fn add(&mut self, who: Who, text: &str, now: Instant) {
        if self.said.len() == KEPT {
            self.said.pop_front();
        }
        self.said.push_back((who, text.to_string(), now));
    }

    /// `None` when there is nothing to show.
    pub fn view(&self, now: Instant) -> Option<View> {
        let mut shown = Vec::new();
        for (who, text, when) in &self.said {
            if !self.open && now - *when > STAYS {
                continue;
            }
            let name = match who {
                Who::Us => "You: ",
                Who::Friend => "Friend: ",
                Who::Note => "",
            };
            let bold = *who == Who::Friend;
            let all = lines(&format!("{name}{text}"));
            shown.extend(all.into_iter().map(|l| (l, bold, *who != Who::Note)));
        }
        let most = if self.open { OPEN_LINES } else { SHUT_LINES };
        shown.drain(..shown.len().saturating_sub(most));
        if shown.is_empty() && !self.open {
            return None;
        }
        let mut foot = Vec::new();
        if self.open {
            let what = if self.naming { "Your name: " } else { "> " };
            foot = lines(&format!("{what}{}_", self.text));
            foot.push(
                match self.naming {
                    true => "Enter keeps it, Esc closes",
                    false => "Enter sends, Esc closes",
                }
                .into(),
            );
        }
        Some(View {
            title: String::new(),
            lines: shown,
            foot,
            talk: true,
            ..View::default()
        })
    }
}
