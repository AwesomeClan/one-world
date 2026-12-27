//! Whom a player holds or carries: what the other game has to know of it, and
//! all of it for the log.

use std::time::{Duration, Instant};

/// Told again while it lasts.
const REPEATS: Duration = Duration::from_millis(500);
/// Without a word for so long the friend holds them no more.
const LAPSES: Duration = Duration::from_secs(2);

/// Somebody in the hands of our own player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    /// The number both games know them by.
    pub id: u32,
    /// Their life is in this game.
    pub ours: bool,
    /// The game says so of them as well.
    pub sure: bool,
}

/// Our own player's hold, looked at in every frame.
#[derive(Default)]
pub struct Grip {
    now: Option<(Held, Instant)>,
    told: Option<(u32, Instant)>,
}

impl Grip {
    /// What the friend is to be told, and a line for the log.
    pub fn step(&mut self, held: Option<Held>, now: Instant) -> (Vec<(u32, bool)>, Vec<String>) {
        let (mut tell, mut say) = (Vec::new(), Vec::new());
        let was = self.now;
        if was.map(|w| w.0) != held {
            match (was, held) {
                (Some((was, since)), None) => say.push(format!(
                    "grab: we hold {} no more, after {} ms",
                    was.id,
                    now.saturating_duration_since(since).as_millis()
                )),
                (_, Some(is)) => say.push(format!(
                    "grab: we hold {}, {}, {}",
                    is.id,
                    if is.ours {
                        "who lives in our game"
                    } else {
                        "who lives in the friend's game: not ours to hold"
                    },
                    if is.sure {
                        "both agree"
                    } else {
                        "they do not say so themselves"
                    }
                )),
                (None, None) => {}
            }
            let same = was.zip(held).is_some_and(|((w, _), h)| w.id == h.id);
            let since = was.filter(|_| same).map_or(now, |w| w.1);
            self.now = held.map(|h| (h, since));
        }
        // Only a hold that is real protects anybody.
        let real = held.filter(|h| h.ours && h.sure).map(|h| h.id);
        if let Some((id, _)) = self.told.take_if(|t| real != Some(t.0)) {
            tell.push((id, false));
        }
        if let Some(id) = real
            && self
                .told
                .is_none_or(|(_, at)| now.saturating_duration_since(at) >= REPEATS)
        {
            self.told = Some((id, now));
            tell.push((id, true));
        }
        (tell, say)
    }
}

/// What the friend told of theirs.
#[derive(Default)]
pub struct Theirs(Option<(u32, Instant)>);

impl Theirs {
    /// Whether this is news.
    pub fn heard(&mut self, id: u32, holds: bool, now: Instant) -> bool {
        let was = self.holds(id, now);
        if holds {
            self.0 = Some((id, now));
        } else {
            self.0.take_if(|h| h.0 == id);
        }
        was != holds
    }

    pub fn holds(&self, id: u32, now: Instant) -> bool {
        self.0
            .is_some_and(|(held, at)| held == id && now.saturating_duration_since(at) < LAPSES)
    }

    /// Whom they said they hold, when they fell silent about it. Once.
    pub fn lapsed(&mut self, now: Instant) -> Option<u32> {
        let old = |h: &mut (u32, Instant)| now.saturating_duration_since(h.1) >= LAPSES;
        self.0.take_if(old).map(|h| h.0)
    }

    pub fn ended(&mut self, id: u32) -> bool {
        self.0.take_if(|h| h.0 == id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELD: Held = Held {
        id: 7,
        ours: true,
        sure: true,
    };

    #[test]
    fn a_hold_is_told_repeated_and_ended() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut grip = Grip::default();
        assert_eq!(grip.step(Some(HELD), start).0, [(7, true)]);
        assert_eq!(grip.step(Some(HELD), after(100)).0, []);
        assert_eq!(grip.step(Some(HELD), after(500)).0, [(7, true)]);
        let other = Held { id: 8, ..HELD };
        assert_eq!(
            grip.step(Some(other), after(600)).0,
            [(7, false), (8, true)]
        );
        let (tell, say) = grip.step(None, after(700));
        assert_eq!((tell, say.len()), (vec![(8, false)], 1));
        assert_eq!(grip.step(None, after(800)), (vec![], vec![]));
    }

    #[test]
    fn only_a_real_hold_is_told() {
        let mut grip = Grip::default();
        for held in [
            Held {
                ours: false,
                ..HELD
            },
            Held {
                sure: false,
                ..HELD
            },
        ] {
            let (tell, say) = grip.step(Some(held), Instant::now());
            assert_eq!((tell.len(), say.len()), (0, 1));
        }
    }

    #[test]
    fn silence_ends_their_hold() {
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let mut theirs = Theirs::default();
        assert!(theirs.heard(7, true, start));
        assert!(!theirs.heard(7, true, after(500)));
        assert!(theirs.holds(7, after(2_400)));
        assert!(!theirs.holds(8, after(600)));
        assert_eq!(theirs.lapsed(after(2_400)), None);
        assert!(!theirs.holds(7, after(2_500)));
        assert_eq!(theirs.lapsed(after(2_500)), Some(7));
        assert_eq!(theirs.lapsed(after(2_600)), None);
        // A late word about somebody else ends nothing.
        theirs.heard(9, true, start);
        assert!(!theirs.heard(7, false, start));
        assert!(theirs.holds(9, start));
    }
}
