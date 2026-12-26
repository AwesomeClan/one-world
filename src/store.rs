//! Stores that can be robbed. So far only the log hears of them: what the game
//! says of a store and its tills while one is robbed decides how both games can
//! have the same.

use crate::hook::{self, Store};
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(500);
/// Metres around our player.
const NEAR: f32 = 40.0;
const MOST_LINES: u32 = 300;

#[derive(Default)]
pub struct Seen {
    last: Option<(Store, [Option<i64>; 2])>,
    looked: Option<Instant>,
    lines: u32,
}

impl Seen {
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self, me: [f32; 3]) {
        if self.lines >= MOST_LINES || self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        let now = unsafe { hook::store_near(me, NEAR) }.map(|store| {
            let carries = [hook::JASON, hook::LUCIA]
                .map(|who| unsafe { hook::money(who, hook::WALLET) }.map(|w| w.sum()));
            (store, carries)
        });
        if now == self.last {
            return;
        }
        self.lines += 1;
        crate::say(&match &now {
            Some((s, carries)) => format!(
                "store: {:08x}, state {}, safes, tills, cabinets {:?}, tills (all, left, .., .., \
                 stacks) {:?}, both carry {carries:?}",
                s.which, s.state, s.has, s.tills
            ),
            None => "store: none near".to_string(),
        });
        self.last = now;
    }
}
