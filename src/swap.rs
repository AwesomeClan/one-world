//! Really playing the other main character while the host is ours. The story
//! keeps that one locked for long stretches, but only its scripts ask for the
//! lock: the game's own change of characters works all the same, and the story
//! uses it itself in its scenes meanwhile. Only for a guest on the host's saves:
//! their own stay out of it, and what this one saved as the other character is
//! put back at the next start, see `saves.rs`.

use crate::garage::Someone;
use crate::hook;
use crate::{FAR, Step, say};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The saves of this start are kept, so nothing can get lost.
static SAFE: AtomicBool = AtomicBool::new(false);

pub fn is_safe(safe: bool) {
    SAFE.store(safe, Ordering::Release);
}

/// The real change will come, so nobody has to look like the other one only.
static COMING: AtomicBool = AtomicBool::new(false);

pub fn is_coming() -> bool {
    COMING.load(Ordering::Relaxed)
}

/// The host is the same one for so long, and we are at ease.
const STEADY: Duration = Duration::from_secs(6);
/// From the order to the other one being played.
const LATE: Duration = Duration::from_secs(40);
/// A change that held for so long was a good one.
const HOLDS: Duration = Duration::from_secs(60);
/// So many times it did not work, or the game took it back: never mind then.
const TRIES: u8 = 2;
/// The other one comes beside us first. Metres.
const BESIDE: f32 = 0.8;
const THERE: f32 = 4.0;
/// So long they may take to come to us.
const COMES: Duration = Duration::from_secs(4);
/// Farther from where we were than this, we go back there.
const AWAY: f32 = 6.0;
/// The friend's real body does not come: they get one of their own again.
const BODILESS: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
pub struct Now {
    pub me: Option<Someone>,
    pub played: u32,
    /// Who the friend is, while they are there.
    pub friend: Option<u32>,
    /// The story has the other one locked.
    pub locked: bool,
    /// On foot, alive, and nothing else is going on.
    pub calm: bool,
    /// The other one is in the world.
    pub body: bool,
}

/// An order for a change that was given.
struct Order {
    from: u32,
    to: u32,
    place: [f32; 3],
    since: Instant,
}

#[derive(Default)]
pub struct Swap {
    /// Who we were before the first change that the story did not allow.
    own: Option<u32>,
    order: Option<Order>,
    /// The last change that worked.
    done: Option<(u32, Instant)>,
    failed: u8,
    steady: Option<(u32, u32, Instant)>,
    comes: Option<Instant>,
    bodiless: Option<Instant>,
}

impl Swap {
    /// Whether the other character can be played here whatever the story says.
    pub fn is_free(&self) -> bool {
        SAFE.load(Ordering::Acquire) && crate::twin::is_on() && self.failed < TRIES
    }

    /// Whether the friend has the other character's real body here. It may not
    /// come while the story has them locked.
    pub fn has_body(&self) -> bool {
        self.bodiless.is_none_or(|t| t.elapsed() < BODILESS)
    }

    /// Whether we are somebody here whom the story has locked.
    pub fn is_done(&self) -> bool {
        self.own.is_some()
    }

    /// The game has no such character at all.
    pub fn is_hopeless(&mut self) {
        self.failed = TRIES;
        say("swap: this game does not have the other character yet, we only look like them");
    }

    /// One frame: how the last change went. Returns who we became, and where to
    /// go back to.
    pub fn see(&mut self, now: &Now) -> Option<(u32, Option<[f32; 3]>)> {
        let differ = now.friend.is_some_and(|f| f != now.played);
        if !differ || now.body {
            self.bodiless = None;
        } else {
            self.bodiless.get_or_insert_with(Instant::now);
        }
        let key = (now.played, now.friend.unwrap_or(0));
        if !now.calm || self.steady.is_none_or(|s| (s.0, s.1) != key) {
            self.steady = now.calm.then(|| (key.0, key.1, Instant::now()));
        }
        let mut became = None;
        if let Some(me) = now.me
            && let Some(order) = self.order.take_if(|o| o.to == now.played)
        {
            say(&format!(
                "swap: we are {} now, after {:.1} s",
                crate::name_of(order.to),
                order.since.elapsed().as_secs_f32()
            ));
            self.done = Some((order.to, Instant::now()));
            self.own.get_or_insert(order.from);
            self.own.take_if(|o| *o == order.to);
            let here = unsafe { crate::place_of(me.person) };
            let away = crate::skeleton::apart(here, order.place) > AWAY;
            became = Some((order.to, away.then_some(order.place)));
        }
        if self.order.take_if(|o| o.since.elapsed() >= LATE).is_some() {
            self.fails("the change did not come");
        }
        // Nobody here asked for that.
        if hook::other_than(now.played).is_some()
            && self.order.is_none()
            && let Some((to, when)) = self.done
            && to != now.played
        {
            self.done = None;
            self.own = None;
            if when.elapsed() < HOLDS {
                self.fails("the story took it back");
            }
        }
        COMING.store(self.is_free(), Ordering::Relaxed);
        became
    }

    fn fails(&mut self, why: &str) {
        self.failed += 1;
        say(&format!(
            "swap: {why}, {}",
            match self.failed < TRIES {
                true => "once more",
                false => "so we stay who we are and only look like the other one",
            }
        ));
    }

    /// Whom to become now, if anybody.
    pub fn wants(&self, now: &Now) -> Option<u32> {
        let calm = self.steady.is_some_and(|s| s.2.elapsed() >= STEADY);
        if !now.locked || !calm || self.order.is_some() {
            return None;
        }
        let other = hook::other_than(now.played)?;
        let same = now.friend? == now.played;
        let back = !crate::twin::is_on() && self.own == Some(other);
        (same && self.is_free() || back).then_some(other)
    }

    /// The next step of a change. The other one comes to us first, so that we
    /// stay where we are. Returns `true` once it can begin.
    pub(crate) fn bring(&mut self, me: Someone, real: Someone) -> (bool, Option<Step>) {
        let [from, to] = [me, real].map(|p| unsafe { crate::place_of(p.person) });
        let far = crate::skeleton::apart(from, to);
        if far <= THERE || self.comes.is_some_and(|t| t.elapsed() >= COMES) {
            self.comes = None;
            return (true, None);
        }
        self.comes.get_or_insert_with(Instant::now);
        let heading = unsafe { crate::heading_of(me.person) };
        let (sin, cos) = heading.sin_cos();
        let to = [from[0] + BESIDE * cos, from[1] + BESIDE * sin, from[2]];
        let step = Step::Move {
            person: real.person,
            to,
            heading,
            lean: None,
            far: far >= FAR,
            stays: false,
        };
        (false, Some(step))
    }

    /// The change begins. False if what was saved could not be kept apart.
    pub fn begin(&mut self, me: Option<Someone>, from: u32, to: u32) -> bool {
        if let Err(e) = crate::mark_saves() {
            say(&format!("swap: no mark for the saves, so no change: {e}"));
            self.failed = TRIES;
            return false;
        }
        say(&format!(
            "swap: from {} to {} though the story has them locked",
            crate::name_of(from),
            crate::name_of(to)
        ));
        let place = me.map_or([0.0; 3], |m| unsafe { crate::place_of(m.person) });
        self.order = Some(Order {
            from,
            to,
            place,
            since: Instant::now(),
        });
        true
    }
}
