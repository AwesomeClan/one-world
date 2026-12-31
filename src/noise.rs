//! Fires on the ground, and the sounds the host's scripts play in the world,
//! like the alarm of a bank: what one of the two games has by itself, the other
//! one gets as well.

use crate::fight::Event;
use crate::hook::hook_noise::{self as game, Sounding};
use crate::link::Link;
use crate::skeleton::apart;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// One sound of a script. On a car it goes along with that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sound {
    pub set: u32,
    pub name: u32,
    pub place: [f32; 3],
    /// The number of that car, 0 for none.
    pub on: u32,
    /// How the script wants it, in the game's own way.
    pub source: u32,
    pub ways: [u8; 3],
    pub more: u32,
}

impl Sound {
    fn is_like(&self, other: &Sound) -> bool {
        (self.set, self.name) == (other.set, other.name) && apart(self.place, other.place) < ALIKE
    }
}

/// How often is looked, and what goes on is said again.
const LOOK: Duration = Duration::from_millis(150);
const AGAIN: Duration = Duration::from_secs(5);
const OLD: Duration = Duration::from_secs(16);
/// Shorter ones are over before the other game has them.
const LASTS: Duration = Duration::from_millis(280);
/// Metres to the friend from which on they can't hear it.
const HEARD: f32 = 220.0;
/// Two of one name that are closer together are the same one.
const ALIKE: f32 = 30.0;
/// How long the sounds may take to load.
const LOADS: Duration = Duration::from_secs(12);
const MOST_SOUNDS: usize = 12;
/// One that ended here begins anew at most so often.
const ROUND: Duration = Duration::from_secs(4);
/// How long one may take until it is heard.
const BEGINS: Duration = Duration::from_secs(3);
/// Metres that count as moved, and how often that is told.
const MOVED: f32 = 1.5;
const FOLLOWS: Duration = Duration::from_millis(300);
static NUMBER: AtomicU32 = AtomicU32::new(1);

/// Fires: how far from the friend, how many, and how close two are one.
const SEEN: f32 = 110.0;
pub const MOST_FIRES: usize = 24;
const ONE: f32 = 1.6;
const STAYS: f32 = 0.25;
const FIRE_LOOK: Duration = Duration::from_millis(500);
/// Before one that went out is lit once more, and how often at most.
const LIGHTS: Duration = Duration::from_secs(4);
const TRIES: u8 = 5;
/// What goes out this soon after a jet was put out by it.
const SPRAYS: Duration = Duration::from_secs(2);

/// A sound of ours, by its place in the game's list.
struct Mine {
    at: u32,
    id: u32,
    sound: Sound,
    since: Instant,
    told: Option<Instant>,
    /// Told so last.
    at_place: [f32; 3],
}

/// One of the friend's.
struct Theirs {
    id: u32,
    sound: Sound,
    heard: Instant,
    since: Instant,
    set: Option<u32>,
    plays: Option<u32>,
    /// Since when it was asked for, and whether it was heard since.
    began: Instant,
    began_well: bool,
    /// It came to its end here. If it still plays there, it goes round.
    ended: Option<Instant>,
    /// The log has it.
    said: bool,
    /// It ended, or this game can't play it.
    over: bool,
}

struct Fire {
    place: [f32; 3],
    /// Lit by us, and not one this game has anyway.
    ours: bool,
    lit: Instant,
    tries: u8,
    /// It burnt here at the last look.
    burnt: bool,
}

#[derive(Default)]
pub struct Noise {
    looked: Option<Instant>,
    mine: Vec<Mine>,
    theirs: Vec<Theirs>,
    fires_looked: Option<Instant>,
    /// Where it burned at the last look: what burns and runs is no such fire.
    fires_were: Vec<[f32; 3]>,
    fires_told: Option<(Vec<[f32; 3]>, Instant)>,
    their_fires: Vec<[f32; 3]>,
    fires_heard: Option<Instant>,
    fires: Vec<Fire>,
    /// When our player last used what fires a jet.
    pub jet: Option<Instant>,
}

fn due(last: &mut Option<Instant>, every: Duration, now: Instant) -> bool {
    let due = last.is_none_or(|t| now - t >= every);
    if due {
        *last = Some(now);
    }
    due
}

/// One of each heap of fires, the nearest first.
fn heaps(mut all: Vec<[f32; 3]>, near: [f32; 3]) -> Vec<[f32; 3]> {
    all.sort_by(|a, b| apart(*a, near).total_cmp(&apart(*b, near)));
    let mut out: Vec<[f32; 3]> = Vec::new();
    for place in all {
        if out.len() < MOST_FIRES && out.iter().all(|o| apart(*o, place) >= ONE) {
            out.push(place);
        }
    }
    out
}

/// Whether the other side has to hear of the fires: another number of them, or
/// one that is elsewhere.
fn changed(was: &[[f32; 3]], now: &[[f32; 3]]) -> bool {
    let known = |p: &[f32; 3]| was.iter().any(|w| apart(*w, *p) < ONE / 2.0);
    was.len() != now.len() || !now.iter().all(known)
}

impl Noise {
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn heard(&mut self, id: u32, sound: Sound) {
        let now = Instant::now();
        if let Some(known) = self.theirs.iter_mut().find(|t| t.id == id) {
            known.heard = now;
            if known.ended.take_if(|t| now - *t >= ROUND).is_some() {
                (known.over, known.since) = (false, now);
            }
            if known.sound.on == 0 && sound.on == 0 && known.sound.place != sound.place {
                known.sound.place = sound.place;
                if let Some(plays) = known.plays {
                    unsafe { game::move_sound(plays, sound.place) };
                }
            }
            return;
        }
        if self.theirs.len() < MOST_SOUNDS {
            self.theirs.push(Theirs {
                id,
                sound,
                heard: now,
                since: now,
                set: None,
                plays: None,
                began: now,
                began_well: false,
                ended: None,
                said: false,
                over: false,
            });
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn ended(&mut self, id: u32) {
        unsafe { self.keep(|t| t.id != id) };
    }

    pub fn heard_fires(&mut self, places: Vec<[f32; 3]>) {
        self.their_fires = places;
        self.fires_heard = Some(Instant::now());
    }

    unsafe fn keep(&mut self, stays: impl Fn(&Theirs) -> bool) {
        self.theirs.retain_mut(|t| {
            let stays = stays(t);
            if !stays {
                unsafe { t.stop() };
            }
            stays
        });
    }

    /// Nothing is shared any more.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn clear(&mut self) {
        unsafe {
            self.keep(|_| false);
            for fire in self.fires.drain(..).filter(|f| f.ours) {
                game::put_out(fire.place, ONE / 2.0);
            }
        }
        *self = Noise::default();
    }

    /// Once a frame. `friend` is where they are; `car` gives the number of one
    /// of the cars, and `find` one by its number.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(
        &mut self,
        link: &Link,
        host: bool,
        friend: [f32; 3],
        car: impl Fn(*const u8) -> Option<u32>,
        find: impl Fn(u32) -> Option<*const u8>,
        not: &[*const u8],
    ) {
        let now = Instant::now();
        if due(&mut self.looked, LOOK, now) && (host || !self.theirs.is_empty()) {
            let all = unsafe { game::sounds() };
            if host {
                self.tell(link, friend, all, car, not, now);
            } else {
                unsafe { self.play(&all, find, now) };
            }
        }
        if due(&mut self.fires_looked, FIRE_LOOK, now) {
            unsafe { self.burn(link, friend, now) };
        }
    }

    fn tell(
        &mut self,
        link: &Link,
        friend: [f32; 3],
        all: Vec<Sounding>,
        car: impl Fn(*const u8) -> Option<u32>,
        not: &[*const u8],
        now: Instant,
    ) {
        // What a script plays on one of the players is for that one alone.
        let all: Vec<Sounding> = all
            .into_iter()
            .filter(|s| !not.contains(&s.on) && apart(s.sound.place, friend) < HEARD)
            .collect();
        self.mine.retain(|m| {
            let goes_on = |s: &Sounding| {
                (s.at, s.sound.set, s.sound.name) == (m.at, m.sound.set, m.sound.name)
            };
            let stays = all.iter().any(goes_on);
            if !stays && m.told.is_some() {
                link.tell(&Event::NoNoise(m.id));
            }
            stays
        });
        for one in all {
            let known = self.mine.iter().position(|m| m.at == one.at);
            let at = known.unwrap_or_else(|| {
                self.mine.push(Mine {
                    at: one.at,
                    // Never one of an earlier connection again.
                    id: NUMBER.fetch_add(1, Ordering::Relaxed),
                    sound: one.sound,
                    since: now,
                    told: None,
                    at_place: one.sound.place,
                });
                self.mine.len() - 1
            });
            let mine = &mut self.mine[at];
            let moved = apart(mine.at_place, one.sound.place) > MOVED;
            let every = if moved { FOLLOWS } else { AGAIN };
            let again = mine.told.is_none_or(|t| now - t >= every);
            if now - mine.since < LASTS || !again {
                continue;
            }
            (mine.sound, mine.at_place) = (one.sound, one.sound.place);
            mine.sound.on = match one.on.is_null() {
                true => 0,
                false => car(one.on).unwrap_or(0),
            };
            if mine.told.replace(now).is_none() {
                crate::say(&format!(
                    "sounds: a script plays {:x} of {:x} here, told",
                    mine.sound.name, mine.sound.set
                ));
            }
            link.tell(&Event::Noise(mine.id, mine.sound));
        }
    }

    unsafe fn play(
        &mut self,
        all: &[Sounding],
        find: impl Fn(u32) -> Option<*const u8>,
        now: Instant,
    ) {
        if !crate::bars::friend_waits() {
            unsafe { self.keep(|t| t.heard.elapsed() < OLD) };
        }
        let ours: Vec<u32> = self.theirs.iter().filter_map(|t| t.plays).collect();
        for one in &mut self.theirs {
            if one.over {
                continue;
            }
            // This game's own scripts may play the same, now or a little later.
            let twice = |s: &Sounding| !ours.contains(&s.at) && s.sound.is_like(&one.sound);
            let twice = all.iter().any(twice);
            if let Some(plays) = one.plays {
                let name = (one.sound.set, one.sound.name);
                let here = |s: &Sounding| s.at == plays && (s.sound.set, s.sound.name) == name;
                let here = all.iter().any(here);
                one.began_well |= here;
                // The game begins with it a little after it was asked to.
                let waits = !one.began_well && now - one.began < BEGINS;
                if twice || !here && !waits {
                    one.over = !twice;
                    one.ended = (!twice && one.began_well).then_some(now);
                    unsafe { one.stop() };
                }
                continue;
            }
            if twice {
                one.since = now;
                continue;
            }
            unsafe {
                if one.set.is_none() {
                    one.set = game::get_set(one.sound.set);
                }
                let Some(set) = one.set else {
                    continue;
                };
                if game::has_set(set) {
                    let on = Some(one.sound.on).filter(|c| *c != 0).and_then(&find);
                    let on = on.unwrap_or(std::ptr::null());
                    one.plays = game::play(set, &one.sound, on);
                    one.over = one.plays.is_none();
                    (one.began, one.began_well) = (now, false);
                } else if now - one.since < LOADS {
                    continue;
                } else {
                    one.over = true;
                }
                if !std::mem::replace(&mut one.said, true) {
                    crate::say(&format!(
                        "sounds: {:x} of {:x} from the friend's game {}",
                        one.sound.name,
                        one.sound.set,
                        if one.over { "can't play here" } else { "plays" }
                    ));
                }
                if one.over {
                    one.stop();
                }
            }
        }
    }

    unsafe fn burn(&mut self, link: &Link, friend: [f32; 3], now: Instant) {
        let found = unsafe { game::fires(|p| apart(p, friend) < SEEN * 2.0) };
        let all: Vec<_> = found.iter().map(|f| f.0).collect();
        // Those we lit for the friend are theirs already.
        let lit = |p: &[f32; 3]| {
            let mut ours = self.fires.iter().filter(|f| f.ours);
            ours.any(|f| apart(f.place, *p) < ONE)
        };
        let stays = |p: &[f32; 3]| self.fires_were.iter().any(|w| apart(*w, *p) < STAYS);
        let ground = found.iter().filter(|f| f.1).map(|f| &f.0);
        let own = ground.filter(|p| apart(**p, friend) < SEEN && stays(p) && !lit(p));
        let own = heaps(own.copied().collect(), friend);
        self.fires_were.clone_from(&all);
        let known = self.fires_told.as_ref();
        let news = match known {
            None => !own.is_empty(),
            Some((was, when)) => changed(was, &own) || !own.is_empty() && now - *when >= AGAIN,
        };
        if news {
            link.tell(&Event::Fires(own.clone()));
            self.fires_told = Some((own, now));
        }
        let silent = self.fires_heard.is_some_and(|t| now - t >= OLD);
        if silent && !crate::bars::friend_waits() {
            self.their_fires.clear();
            self.fires_heard = None;
        }
        let sprays = self.jet.is_some_and(|t| now - t < SPRAYS);
        let theirs = &self.their_fires;
        self.fires.retain(|f| {
            let stays = theirs.iter().any(|p| apart(*p, f.place) < ONE / 2.0);
            if !stays && f.ours {
                unsafe { game::put_out(f.place, ONE / 2.0) };
            }
            stays
        });
        for place in theirs {
            let burns = all.iter().any(|p| apart(*p, *place) < ONE);
            let known = self
                .fires
                .iter_mut()
                .find(|f| apart(f.place, *place) < ONE / 2.0);
            match known {
                None => {
                    let ours = !burns && unsafe { game::light(*place) };
                    if ours {
                        crate::say("fire: one burns at the friend's, lit here too");
                    }
                    self.fires.push(Fire {
                        place: *place,
                        ours,
                        lit: now,
                        tries: 0,
                        burnt: burns || ours,
                    });
                }
                // Out here as our player sprays about: it was them.
                Some(f) if !burns && f.burnt && sprays => {
                    (f.burnt, f.tries) = (false, TRIES);
                    crate::say("fire: we put one of the friend's out, told");
                    link.tell(&Event::Doused(*place));
                }
                // Out here, but not there.
                Some(f) if !burns && now - f.lit >= LIGHTS && f.tries < TRIES => {
                    (f.lit, f.tries) = (now, f.tries + 1);
                    f.ours |= unsafe { game::light(*place) };
                }
                Some(f) => f.burnt = burns,
            }
        }
    }

    /// The friend put this one out.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn doused(&mut self, place: [f32; 3]) {
        crate::say("fire: the friend put one of ours out");
        unsafe { game::put_out(place, ONE) };
    }
}

impl Theirs {
    /// # Safety
    /// See `hook::set_clock`.
    unsafe fn stop(&mut self) {
        unsafe {
            if let Some(plays) = self.plays.take() {
                game::stop(plays);
            }
            if let Some(set) = self.set.take() {
                game::end_set(set);
            }
        }
    }
}
