//! What the host's missions put into the world, like crates and barriers: the
//! guest's game has no mission of its own, so it would drive through what the
//! host sees. The host tells of each one, and the guest makes one like it.

use crate::car::{self, place_of, turn_of};
use crate::fight::Event;
use crate::hook::{self, Handle, hook_stage};
use crate::link::Link;
use crate::skeleton::{apart, put_to, seen_from};
use crate::wire::Thing;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// How often the host looks, and says again what did not change: the guest may
/// have come later.
const LOOK: Duration = Duration::from_millis(100);
const AGAIN: Duration = Duration::from_secs(6);
const SAYS: Duration = Duration::from_secs(10);
/// Without a word for so long it is gone.
const OLD: Duration = Duration::from_secs(20);
/// Metres from the nearer player: from here on one is told, and up to there
/// it stays.
const NEAR: f32 = 130.0;
const LEAVES: f32 = 170.0;
/// The nearest ones, when there are more.
const MOST: usize = 90;
/// What can be lifted and carried is no longer only shown from this close on:
/// both games have it as a thing that either player picks up, see `props.rs`.
/// So many at once, and up to there.
const LIFTS: f32 = 14.0;
const LIFTS_ENDS: f32 = 20.0;
const LIFTED: usize = 8;
/// A copy stays this long after it is said to be gone: the one that can be
/// lifted takes its place, and needs a moment to come.
const LINGERS: Duration = Duration::from_millis(600);
/// Told in one look: the rest comes with the next ones.
const AT_ONCE: usize = 16;
/// Metres, and part of a turn, that count as moved.
const MOVED: f32 = 0.015;
const TURNED: f32 = 0.004;
/// The way from one word to the next takes a little longer than the words.
const GLIDE: Duration = Duration::from_millis(130);
/// Farther than this it was put there.
const JUMP: f32 = 6.0;
/// One that is moved faster than this does not push anybody, in m/s.
const FAST: f32 = 3.0;
/// As near as this the guest's own one is the same.
const SAME: f32 = 0.6;
/// Made in one frame, and how long one may take to come.
const MAKES: usize = 2;
const LATE: Duration = Duration::from_secs(10);
/// Set in the numbers these are asked for by. The other things of the friend
/// have the highest bit or stay far below.
pub const STAGE: u32 = 1 << 30;

/// One of them. Fastened to a car it stands to that as this says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub model: u64,
    pub place: [f32; 3],
    pub turn: [f32; 4],
    pub tint: u8,
    /// The number of that car, 0 for none.
    pub on: u32,
}

impl Piece {
    fn moved_from(&self, was: &Piece) -> bool {
        let same: f32 = (0..4).map(|i| self.turn[i] * was.turn[i]).sum();
        apart(self.place, was.place) > MOVED || same.abs() < 1.0 - TURNED * TURNED
    }

    fn is_other(&self, was: &Piece) -> bool {
        (self.model, self.on, self.tint) != (was.model, was.on, was.tint)
    }
}

/// The host's side.
#[derive(Default)]
pub struct Told {
    looked: Option<Instant>,
    told: HashMap<u32, (Piece, Instant)>,
    others: usize,
    /// The game's numbers of those either player can lift now.
    lifted: Vec<u32>,
    /// For the log.
    changed: bool,
    said: Option<Instant>,
}

/// What of `now` has to be told, the nearest first, and what is gone.
/// `now` is the number, how far it is, and how it stands.
fn news(
    told: &mut HashMap<u32, (Piece, Instant)>,
    mut now: Vec<(u32, f32, Piece)>,
    at: Instant,
) -> Vec<Event> {
    now.retain(|n| n.1 < NEAR || n.1 < LEAVES && told.contains_key(&n.0));
    now.sort_by(|a, b| a.1.total_cmp(&b.1));
    now.truncate(MOST);
    let gone = |id: &u32| !now.iter().any(|n| n.0 == *id);
    let mut out: Vec<Event> = Vec::new();
    told.retain(|id, _| {
        let gone = gone(id);
        if gone {
            out.push(Event::NoPiece(*id));
        }
        !gone
    });
    let mut left = AT_ONCE;
    // First what is new or moved, then what is only said again.
    for again in [false, true] {
        for (id, _, piece) in &now {
            if left == 0 {
                break;
            }
            let due = match told.get(id) {
                None => !again,
                Some((was, when)) if again => at.duration_since(*when) >= AGAIN && was == piece,
                Some((was, when)) => {
                    piece.is_other(was)
                        || piece.moved_from(was)
                        || was != piece && at.duration_since(*when) >= AGAIN
                }
            };
            if due {
                left -= 1;
                told.insert(*id, (*piece, at));
                out.push(Event::Piece(*id, *piece));
            }
        }
    }
    out
}

impl Told {
    /// The host's side, once a frame. `spots` are the players, `not` what is
    /// told in another way.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn tell(
        &mut self,
        link: &Link,
        spots: &[[f32; 3]],
        not: &[*const u8],
        car: impl Fn(*const u8) -> Option<u32>,
    ) {
        let now = Instant::now();
        if self.looked.is_some_and(|t| now - t < LOOK) {
            return;
        }
        self.looked = Some(now);
        let far = |p: [f32; 3]| {
            let all = spots.iter().map(|s| apart(*s, p));
            all.fold(f32::INFINITY, f32::min)
        };
        let known = self.told.keys().chain(&self.lifted);
        let known: Vec<u32> = known.copied().collect();
        let found = unsafe { hook_stage::mission_things(|p| far(p) < LEAVES, &known) };
        if found.is_none() && self.told.is_empty() && self.lifted.is_empty() {
            return;
        }
        let (mut found, others) = found.unwrap_or_default();
        let had = self.told.len();
        let mut lifted = Vec::new();
        found.sort_by(|a, b| far(a.place).total_cmp(&far(b.place)));
        found.retain(|f| {
            let ends = match self.lifted.contains(&f.number) {
                true => LIFTS_ENDS,
                false => LIFTS,
            };
            if f.carry == 0 || far(f.place) > ends || lifted.len() >= LIFTED {
                return true;
            }
            if !crate::with_props(|p| p.offer(f.handle, false)) {
                return true;
            }
            if !self.lifted.contains(&f.number) {
                crate::say(&format!(
                    "stage: {:x} of the mission can be lifted (way {:x}): either of us can take it",
                    f.model, f.carry
                ));
            }
            lifted.push(f.number);
            false
        });
        self.lifted = lifted;
        let pieces = found.into_iter().filter(|f| !not.contains(&f.at));
        let pieces = pieces
            .map(|f| {
                let on = Some(f.on).filter(|c| !c.is_null());
                let on = on.and_then(|c| Some((car(c)?, unsafe { hook::matrix(c) })));
                let (place, turn) = match &on {
                    Some((_, its)) => seen_from((place_of(its), turn_of(its)), f.place, f.turn),
                    None => (f.place, f.turn),
                };
                let piece = Piece {
                    model: f.model,
                    place,
                    turn,
                    tint: unsafe { hook::tint(f.handle) },
                    on: on.map_or(0, |o| o.0),
                };
                (f.number, far(f.place), piece)
            })
            .collect();
        for event in news(&mut self.told, pieces, now) {
            if let Event::Piece(id, p) = &event
                && !p.place.iter().chain(&p.turn).all(|v| v.is_finite())
            {
                crate::say(&format!("stage: {id:x} stands nowhere, not told"));
                continue;
            }
            link.tell(&event);
        }
        self.changed |= had != self.told.len() || self.others != others;
        self.others = others;
        // Not each one of a long drive.
        if self.changed && self.said.is_none_or(|t| now - t >= SAYS) {
            (self.changed, self.said) = (false, Some(now));
            crate::say(&format!(
                "stage: the mission has {} things here that the friend is told of; \
                 {others} belong to other scripts",
                self.told.len()
            ));
        }
    }
}

/// One of the guest's.
struct Copy {
    /// The host's number, and the one it was asked for by.
    id: u32,
    key: u32,
    piece: Piece,
    /// Where it was when that was told, and when, and how long the way takes.
    from: ([f32; 3], [f32; 4]),
    since: Instant,
    long: Duration,
    heard: Instant,
    handle: Option<Handle>,
    /// This game has it by itself: it is moved with theirs, never taken away.
    own: bool,
    asked: Option<Instant>,
    solid: bool,
    rests: bool,
    /// Since when it is said to be gone.
    gone: Option<Instant>,
}

/// The guest's side.
#[derive(Default)]
pub struct Copies {
    all: Vec<Copy>,
    refused: crate::props::Refused,
}

/// Of the last one that was asked for. It goes on through every connection: one
/// that is made late must not be taken for another.
static NUMBER: AtomicU32 = AtomicU32::new(0);

fn made() -> Vec<(u32, Handle)> {
    hook::made_objects(|id| id & (STAGE | crate::GUNS) == STAGE)
}

impl Copies {
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn show(&mut self, id: u32, piece: Piece) {
        let now = Instant::now();
        if let Some(copy) = self.all.iter_mut().find(|c| c.id == id)
            && !piece.is_other(&copy.piece)
        {
            copy.gone = None;
            copy.heard = now;
            if piece == copy.piece {
                return;
            }
            let was = copy.at(now);
            let way = apart(was.0, piece.place);
            copy.long = if way > JUMP { Duration::ZERO } else { GLIDE };
            copy.solid = piece.on == 0 && way < FAST * GLIDE.as_secs_f32();
            (copy.from, copy.since, copy.piece) = (was, now, piece);
            copy.rests = false;
            return;
        }
        unsafe { self.keep(|c| c.id != id) };
        if self.all.len() < MOST * 2 {
            let number = NUMBER.fetch_add(1, Ordering::Relaxed) % (STAGE - 1) + 1;
            self.all.push(Copy {
                id,
                key: number | STAGE,
                piece,
                from: (piece.place, piece.turn),
                since: now,
                long: Duration::ZERO,
                heard: now,
                handle: None,
                own: false,
                asked: None,
                solid: piece.on == 0,
                rests: false,
                gone: None,
            });
        }
    }

    /// It goes in a moment, see `LINGERS`.
    pub fn hide(&mut self, id: u32) {
        if let Some(copy) = self.all.iter_mut().find(|c| c.id == id) {
            copy.gone.get_or_insert_with(Instant::now);
            // Nobody bumps into two of them.
            if let Some(handle) = copy.handle.filter(|_| !copy.own) {
                copy.solid = false;
                unsafe { hook::bump(handle, false) };
            }
        }
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn clear(&mut self) {
        unsafe { self.keep(|_| false) };
        // Those that were still on the way.
        for (_, handle) in made() {
            unsafe { hook::delete_object(handle) };
        }
    }

    unsafe fn keep(&mut self, stays: impl Fn(&Copy) -> bool) {
        self.all.retain(|copy| {
            let stays = stays(copy);
            if let Some(handle) = copy.handle.filter(|_| !stays && !copy.own) {
                unsafe { hook::delete_object(handle) };
            }
            stays
        });
    }

    /// Once a frame, after the cars were moved. `not` are the things of the
    /// two players.
    ///
    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn step(&mut self, not: &[*const u8], car: impl Fn(u32) -> Option<*const u8>) {
        let now = Instant::now();
        if !crate::bars::friend_waits() {
            unsafe { self.keep(|c| c.heard.elapsed() < OLD) };
        }
        unsafe { self.keep(|c| c.gone.is_none_or(|t| t.elapsed() < LINGERS)) };
        for (key, handle) in made() {
            match self.all.iter_mut().find(|c| c.key == key) {
                Some(copy) if copy.handle.is_none() => {
                    unsafe { hook::hold_still(handle) };
                    (copy.handle, copy.rests, copy.asked) = (Some(handle), false, None);
                    unsafe { hook::bump(handle, copy.solid) };
                    if unsafe { hook::tint(handle) } != copy.piece.tint {
                        unsafe { hook::set_tint(handle, copy.piece.tint) };
                    }
                }
                _ => unsafe { hook::delete_object(handle) },
            }
        }
        let mut makes = if hook::waits_for_loading() { 0 } else { MAKES };
        // Two alike may stand close together: none is taken for the other.
        let ours = self.all.iter().filter_map(|c| c.handle);
        let mut taken: Vec<_> = ours.map(|h| unsafe { hook::object(h) }).collect();
        taken.extend(not);
        for copy in &mut self.all {
            let Some(handle) = copy.handle else {
                let waits = copy.asked.is_some_and(|t| now - t < LATE);
                // Without its car there is no place for it yet.
                let nowhere = copy.piece.on != 0 && car(copy.piece.on).is_none();
                if makes > 0 && !waits && !nowhere && !self.refused.has(copy.piece.model) {
                    makes -= 1;
                    copy.asked = Some(now);
                    let again = self.refused.knows(copy.piece.model);
                    match unsafe { copy.make(&taken, &car, again) } {
                        Ok(()) => self.refused.made("stage", copy.piece.model),
                        Err(why) => {
                            copy.asked = None;
                            self.refused.add("stage", copy.piece.model, why);
                        }
                    }
                    taken.extend(copy.handle.map(|h| unsafe { hook::object(h) }));
                }
                continue;
            };
            let object = unsafe { hook::object(handle) };
            if object.is_null() {
                // The game took it away: it is made again.
                (copy.handle, copy.own, copy.asked) = (None, false, None);
                continue;
            }
            if copy.rests || copy.gone.is_some() {
                continue;
            }
            let (mut place, mut turn) = copy.at(now);
            if copy.piece.on != 0 {
                let Some(on) = car(copy.piece.on) else {
                    continue;
                };
                let its = unsafe { hook::matrix(on) };
                (place, turn) = put_to((place_of(&its), turn_of(&its)), place, turn);
            }
            let over = now - copy.since >= copy.long;
            unsafe {
                hook::move_object(object, place, turn);
                if over {
                    copy.solid = copy.piece.on == 0;
                    hook::bump(handle, copy.solid);
                    copy.rests = copy.piece.on == 0;
                } else if !copy.solid {
                    hook::bump(handle, false);
                }
            }
        }
    }

    /// How many are to be here, and are.
    pub fn count(&self) -> [usize; 2] {
        let here = self.all.iter().filter(|c| c.handle.is_some()).count();
        [self.all.len(), here]
    }
}

impl Copy {
    /// Where it is on its way.
    fn at(&self, now: Instant) -> ([f32; 3], [f32; 4]) {
        let to = (self.piece.place, self.piece.turn);
        let part = match self.long.is_zero() {
            true => 1.0,
            false => (now - self.since).as_secs_f32() / self.long.as_secs_f32(),
        };
        if part >= 1.0 {
            return to;
        }
        let place = [0, 1, 2].map(|i| self.from.0[i] + (to.0[i] - self.from.0[i]) * part);
        (place, car::turn_between(self.from.1, to.1, part))
    }

    /// Finds the one this game has, or asks for one. Not the first time when
    /// `again`.
    unsafe fn make(
        &mut self,
        taken: &[*const u8],
        car: impl Fn(u32) -> Option<*const u8>,
        again: bool,
    ) -> Result<(), hook::NotMade> {
        let piece = &self.piece;
        let (mut place, mut turn) = (piece.place, piece.turn);
        if piece.on != 0 {
            let Some(on) = car(piece.on) else {
                return Ok(());
            };
            let its = unsafe { hook::matrix(on) };
            (place, turn) = put_to((place_of(&its), turn_of(&its)), place, turn);
        } else if let Some(own) = unsafe { hook_stage::same_there(piece.model, place, SAME, taken) }
        {
            self.handle = Some(unsafe { hook::handle(own) });
            // It stands where theirs does until theirs moves.
            (self.own, self.rests) = (true, true);
            crate::say(&format!("stage: {:x} is here too", piece.model));
            return Ok(());
        }
        let made = unsafe {
            hook::order_object(&Thing {
                id: self.key,
                model: piece.model,
                place,
                turn,
                tint: piece.tint,
                carry: 0,
                turns: 0,
                yours: false,
                away: false,
                gun: None,
                arm: None,
                lit: false,
                on: None,
            })
        };
        if made.is_ok() || !again {
            crate::say(&format!(
                "stage: {:x} of the friend's mission {}",
                piece.model,
                if made.is_ok() {
                    "is made here"
                } else {
                    "can't be made"
                }
            ));
        }
        made
    }
}
