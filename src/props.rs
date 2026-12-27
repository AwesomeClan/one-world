//! Things people hold, carry or have dropped. Everybody says where theirs are,
//! from the moment they had them in hand until the things are gone; the other
//! game shows a copy of each.

use crate::car::{place_of, turn_of};
use crate::garage::Someone;
use crate::hook::{self, Handle};
use crate::wire::{MOST_THINGS, Thing};
use std::time::{Duration, Instant};

/// A thing that was ordered and did not come.
const LATE: Duration = Duration::from_secs(10);
/// How often the paint of a copy is looked at.
const PAINTS: Duration = Duration::from_millis(500);
/// What was let go is followed this long and this far.
const LEFT: Duration = Duration::from_secs(300);
const FAR: f32 = 60.0;
/// So long it has to lie still, within this, before somebody else can have it.
const STILL: Duration = Duration::from_millis(800);
const MOVED: f32 = 0.03;
/// Pushed away here while it still lies there in the other game: put back.
const STRAY: f32 = 1.0;
/// Whoever is this close to a weapon when it goes away has picked it up.
const REACH: f32 = 4.0;
/// A knife of ours sticks in the friend this long. The body here never dies, so
/// the game would leave it there for good.
const STUCK: Duration = Duration::from_secs(3);
/// The friend has one of ours and says no more about it.
const SILENT: Duration = Duration::from_secs(3);

pub const fn name(text: &str) -> u32 {
    let (text, mut hash, mut i) = (text.as_bytes(), 0u32, 0);
    while i < text.len() {
        hash = hash.wrapping_add(text[i] as u32);
        hash = hash.wrapping_add(hash << 10);
        hash ^= hash >> 6;
        i += 1;
    }
    hash = hash.wrapping_add(hash << 3);
    hash ^= hash >> 11;
    hash.wrapping_add(hash << 15)
}

/// Where the game keeps things on a person.
pub const SPOTS: [u32; 16] = [
    name("human_right_hand"),
    name("human_left_hand"),
    name("human_right_two_hand"),
    name("human_left_two_hand"),
    name("human_right_weapon_hand"),
    name("human_left_weapon_hand"),
    name("human_right_weapon_two_hand"),
    name("human_left_weapon_two_hand"),
    name("human_right_holster_hand"),
    name("human_left_holster_hand"),
    name("human_duffle_back"),
    name("human_rucksack_back"),
    name("human_sling_back_right"),
    name("human_chest"),
    name("human_right_shoulder"),
    name("human_left_shoulder"),
];

struct Mine {
    id: u32,
    handle: Handle,
    /// Since when it is out of their hands.
    left: Option<Instant>,
    turns: u16,
    /// When the friend last said that they have it.
    away: Option<Instant>,
    /// Since when it sticks in the friend's body.
    stuck: Option<Instant>,
    lying: Lying,
    /// The log has it.
    noted: bool,
}

struct Copy {
    id: u32,
    handle: Handle,
    /// When its paint was looked at.
    painted: Option<Instant>,
    turns: u16,
    /// We picked it up: the friend's game shows it where ours has it.
    ours: bool,
    left: Option<Instant>,
    lying: Lying,
    /// A weapon that lies there was asked for.
    asked: bool,
    /// This is that weapon, with where the friend's lay: a thing of this game
    /// that anybody picks up the usual way.
    real: Option<[f32; 3]>,
}

/// Something that the other game moves. Once it lies still it is a thing like
/// any other here, so that our player can pick it up.
#[derive(Default)]
struct Lying {
    at: Option<([f32; 3], Instant)>,
    asked: bool,
    free: bool,
}

impl Lying {
    /// # Safety
    /// `object` is what `handle` stands for in this frame.
    unsafe fn follow(&mut self, handle: Handle, object: *const u8, to: &Thing) {
        let now = Instant::now();
        let strayed =
            self.free && apart(place_of(&unsafe { hook::matrix(object) }), to.place) > STRAY;
        let same = self
            .at
            .filter(|at| !strayed && apart(at.0, to.place) < MOVED);
        let (_, since) = *self.at.insert(same.unwrap_or((to.place, now)));
        let ready = to.carry != 0 && since.elapsed() >= STILL;
        if self.free {
            if ready {
                return;
            }
            self.free = false;
            unsafe { hook::hold_still(handle) };
        }
        unsafe { hook::move_object(object, to.place, to.turn) };
        if !ready {
            return;
        }
        unsafe {
            if hook::carry_way(object) == 0 {
                if !self.asked {
                    self.asked = true;
                    hook::ask_carry(handle, to.carry);
                }
                if !hook::make_carriable(handle, to.carry) {
                    return;
                }
            }
            hook::loosen(handle);
        }
        self.free = true;
    }
}

#[derive(Default)]
pub struct Props {
    mine: Vec<Mine>,
    number: u32,
    copies: Vec<Copy>,
    ordered: Vec<(u32, Instant)>,
    /// The gun in our hand, since when, and whether the log has its parts.
    gun: Option<(Handle, Instant, bool)>,
    /// Models this game would not make.
    refused: Vec<u64>,
    /// Weapons of the friend's that our player took, as long as they are told
    /// about, and where our player is.
    took: Vec<u32>,
    here: [f32; 3],
}

/// Whether the first count is the newer one.
fn newer(a: u16, b: u16) -> bool {
    (a.wrapping_sub(b) as i16) > 0
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

impl Props {
    pub fn is_idle(&self) -> bool {
        self.copies.is_empty() && self.ordered.is_empty()
    }

    /// Everything this looks after, theirs and ours.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn all(&self) -> Vec<*const u8> {
        let ours = self.mine.iter().map(|m| m.handle);
        let theirs = self.copies.iter().map(|c| c.handle);
        ours.chain(theirs)
            .map(|thing| unsafe { hook::object(thing) })
            .filter(|thing| !thing.is_null())
            .collect()
    }

    /// Our things as they are now, with those of a scene of the story.
    ///
    /// # Safety
    /// In place of the game's scripts step, with people of this frame.
    pub unsafe fn ours(
        &mut self,
        me: Option<Someone>,
        friend: Option<Handle>,
        scene: Vec<Handle>,
    ) -> Vec<Thing> {
        let Some(me) = me else {
            return Vec::new();
        };
        for thing in &mut self.mine {
            thing.left.get_or_insert_with(Instant::now);
            if thing.away.is_some_and(|t| t.elapsed() >= SILENT) {
                thing.away = None;
                thing.turns = thing.turns.wrapping_add(1);
                unsafe { hook::loosen(thing.handle) };
            }
        }
        for copy in &mut self.copies {
            copy.left.get_or_insert_with(Instant::now);
        }
        let spots = SPOTS.map(|spot| unsafe { hook::held(me.handle, spot) });
        let guns = [0, 1].map(|hand| unsafe { hook::gun(me.handle, hand) });
        let worn = hook::HOLSTERS.map(|at| unsafe { hook::gun(me.handle, at) });
        let here = place_of(&unsafe { hook::matrix(me.person) });
        self.here = here;
        // Large things are carried without being in a hand; people are not things.
        let carried = Some(unsafe { hook::carried(me.handle) })
            .filter(|c| c[0] != 0 && unsafe { !hook::object(*c).is_null() });
        let hands: Vec<_> = spots
            .into_iter()
            .chain(guns)
            .chain(worn)
            .chain(carried)
            .collect();
        // What is screwed onto a gun is a thing of its own.
        let parts = unsafe { hook::fastened(&hands, here) };
        unsafe { self.note(guns[0], here) };
        // A real weapon in our hands is ours from now on.
        let (taken, copies) = std::mem::take(&mut self.copies)
            .into_iter()
            .partition(|c: &Copy| c.real.is_some() && hands.contains(&c.handle));
        self.copies = copies;
        taken.iter().for_each(|c| self.take(c.id));
        for held in &hands {
            // Something of the friend's that our player picked up.
            if let Some(copy) = self.copies.iter_mut().find(|c| c.handle == *held) {
                copy.left = None;
                if !copy.ours {
                    copy.ours = true;
                    copy.turns = copy.turns.wrapping_add(1);
                    unsafe { hook::loosen(copy.handle) };
                }
            }
            // And one of ours that the friend had.
            if let Some(mine) = self.mine.iter_mut().find(|m| m.handle == *held)
                && mine.away.take().is_some()
            {
                mine.turns = mine.turns.wrapping_add(1);
                unsafe { hook::loosen(mine.handle) };
            }
        }
        for held in hands.into_iter().chain(parts).chain(scene) {
            // Not what only shows something of the friend's.
            if held[0] == 0 || self.copies.iter().any(|c| c.handle == held) {
                continue;
            }
            if let Some(known) = self.mine.iter_mut().find(|m| m.handle == held) {
                known.left = None;
            } else {
                self.number = self.number.wrapping_add(1).max(1);
                self.mine.push(Mine {
                    id: self.number,
                    handle: held,
                    left: None,
                    turns: 0,
                    away: None,
                    stuck: None,
                    lying: Lying::default(),
                    noted: false,
                });
            }
        }
        let mut out = Vec::new();
        self.mine.retain_mut(|thing| {
            // SAFETY: looked up in this frame.
            let object = unsafe { hook::object(thing.handle) };
            if object.is_null() {
                return false;
            }
            let sticks = |body: Handle| unsafe { hook::hangs_on(thing.handle, body) };
            if !friend.is_some_and(sticks) {
                thing.stuck = None;
            } else if thing.stuck.get_or_insert_with(Instant::now).elapsed() >= STUCK {
                thing.stuck = None;
                unsafe {
                    hook::come_off(thing.handle);
                    hook::loosen(thing.handle);
                }
                crate::say(&format!("things: ours {} fell off the friend", thing.id));
            }
            let matrix = unsafe { hook::matrix(object) };
            let place = place_of(&matrix);
            let gone = |t: Instant| t.elapsed() >= LEFT || apart(place, here) >= FAR;
            if thing.away.is_none() && thing.left.is_some_and(gone) {
                return false;
            }
            // Something put away stays in the world, unseen.
            if unsafe { hook::visible(object) } {
                let model = unsafe { hook::model(thing.handle) };
                if model != 0 {
                    if !std::mem::replace(&mut thing.noted, true) {
                        crate::say(&format!("things: ours {}, {model:x}, told", thing.id));
                    }
                    out.push(Thing {
                        id: thing.id,
                        model,
                        place,
                        turn: turn_of(&matrix),
                        tint: unsafe { hook::tint(thing.handle) },
                        carry: thing.left.map_or(0, |_| unsafe { hook::carry_way(object) }),
                        turns: thing.turns,
                        yours: false,
                        away: thing.away.is_some(),
                        gun: thing
                            .left
                            .filter(|_| thing.away.is_none())
                            .and_then(|_| unsafe { hook::as_gun(thing.handle) }),
                    });
                }
            }
            true
        });
        for copy in self.copies.iter().filter(|c| c.ours) {
            let object = unsafe { hook::object(copy.handle) };
            if object.is_null() {
                continue;
            }
            let matrix = unsafe { hook::matrix(object) };
            out.push(Thing {
                id: copy.id,
                model: unsafe { hook::model(copy.handle) }.max(1),
                place: place_of(&matrix),
                turn: turn_of(&matrix),
                tint: unsafe { hook::tint(copy.handle) },
                carry: copy.left.map_or(0, |_| unsafe { hook::carry_way(object) }),
                turns: copy.turns,
                yours: true,
                away: false,
                gun: None,
            });
        }
        // The oldest go first, those in hand are the newest or still used.
        while out.len() > MOST_THINGS {
            let old = out
                .iter()
                .position(|t| {
                    !t.yours && self.mine.iter().any(|m| m.id == t.id && m.left.is_some())
                })
                .unwrap_or(0);
            let old = out.remove(old);
            self.mine.retain(|m| old.yours || m.id != old.id);
        }
        out
    }

    /// Somebody of our game let go of this: the friend sees it lie there.
    pub fn fell(&mut self, handle: Handle) {
        let known = self.mine.iter().any(|m| m.handle == handle)
            || self.copies.iter().any(|c| c.handle == handle);
        if known {
            return;
        }
        self.number = self.number.wrapping_add(1).max(1);
        self.mine.push(Mine {
            id: self.number,
            handle,
            left: None,
            turns: 0,
            away: None,
            stuck: None,
            lying: Lying::default(),
            noted: false,
        });
    }

    /// Our player has one of the friend's weapons.
    fn take(&mut self, id: u32) {
        crate::say(&format!("things: we took the friend's weapon {id}"));
        self.took.push(id);
        if let Some(link) = crate::LINK.get() {
            link.tell(&crate::fight::Event::Picked(id));
        }
    }

    /// The friend has one of ours, which so is not here any more.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn picked(&mut self, id: u32) {
        let at = self
            .mine
            .iter()
            .position(|m| m.id == id && m.left.is_some());
        if let Some(at) = at {
            crate::say(&format!("things: the friend took our weapon {id}"));
            unsafe { hook::delete_object(self.mine.swap_remove(at).handle) };
        }
    }

    /// Writes down once what our gun is made of: which of its parts are
    /// things of their own, and so shown to the friend, only the game can tell.
    unsafe fn note(&mut self, gun: Handle, here: [f32; 3]) {
        const LOADED: Duration = Duration::from_secs(2);
        if gun[0] == 0 {
            self.gun = None;
            return;
        }
        let (_, since, told) = match &mut self.gun {
            Some(known) if known.0 == gun => known,
            other => other.insert((gun, Instant::now(), false)),
        };
        if *told || since.elapsed() < LOADED {
            return;
        }
        *told = true;
        unsafe {
            let fastened = hook::fastened(&[gun], here).into_iter();
            let fastened: Vec<_> = fastened.map(|p| hook::model(p)).collect();
            crate::say(&format!(
                "gun: {:x}, paint {}, parts {:x?}, fastened to it {fastened:x?}",
                hook::model(gun),
                hook::tint(gun),
                hook::weapon_parts(gun),
            ));
        }
    }

    /// Shows the friend's things, all of them given.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn show(&mut self, things: &[Thing]) {
        let (had, theirs): (Vec<Thing>, Vec<Thing>) = things.iter().partition(|t| t.yours);
        let theirs = &theirs[..];
        for thing in &had {
            let Some(mine) = self.mine.iter_mut().find(|m| m.id == thing.id) else {
                continue;
            };
            let object = unsafe { hook::object(mine.handle) };
            if object.is_null() {
                continue;
            }
            if newer(thing.turns, mine.turns) {
                // They picked it up, maybe while we were about to.
                mine.turns = thing.turns;
                mine.away = Some(Instant::now());
                mine.lying = Lying::default();
                unsafe {
                    hook::let_go(mine.handle);
                    hook::hold_still(mine.handle);
                }
            }
            if mine.away.is_some() && mine.turns == thing.turns {
                mine.away = Some(Instant::now());
                unsafe { mine.lying.follow(mine.handle, object, thing) };
            }
        }
        for (id, handle) in hook::made_objects() {
            let awaited = self.ordered.iter().position(|o| o.0 == id);
            if awaited.is_some_and(|at| {
                self.ordered.remove(at);
                theirs.iter().any(|t| t.id == id)
            }) {
                unsafe { hook::hold_still(handle) };
                self.copies.push(Copy {
                    id,
                    handle,
                    painted: None,
                    turns: 0,
                    ours: false,
                    left: None,
                    lying: Lying::default(),
                    asked: false,
                    real: None,
                });
            } else {
                unsafe { hook::delete_object(handle) };
            }
        }
        // Real weapons, in place of what only looked like them.
        for (id, handle) in hook::made_guns(|n| n < crate::arms::OURS) {
            let thing = theirs.iter().find(|t| t.id == id && t.gun.is_some());
            let copy = self
                .copies
                .iter_mut()
                .find(|c| c.id == id && c.real.is_none());
            let object = unsafe { hook::object(handle) };
            let (Some(thing), Some(copy), false) = (thing, copy, object.is_null()) else {
                unsafe { hook::delete_object(handle) };
                continue;
            };
            unsafe {
                hook::delete_object(copy.handle);
                hook::move_object(object, thing.place, thing.turn);
            }
            (copy.handle, copy.real) = (handle, Some(thing.place));
            crate::say(&format!("things: the friend's weapon {id} can be taken"));
        }
        self.took.retain(|id| theirs.iter().any(|t| t.id == *id));
        let mut taken = Vec::new();
        let here = self.here;
        self.ordered
            .retain(|o| o.1.elapsed() < LATE && theirs.iter().any(|t| t.id == o.0));
        self.copies.retain_mut(|copy| {
            let wanted = theirs.iter().find(|t| t.id == copy.id);
            let object = unsafe { hook::object(copy.handle) };
            match wanted {
                Some(thing) if object.is_null() && copy.real.is_some() => {
                    if apart(here, thing.place) < REACH {
                        taken.push(copy.id);
                    }
                    false
                }
                Some(thing) if copy.real.is_some() => {
                    // The friend has it again, or it lies elsewhere.
                    let stays = thing.gun.is_some()
                        && copy.real.is_some_and(|at| apart(at, thing.place) < STRAY);
                    unsafe {
                        if !stays {
                            hook::delete_object(copy.handle);
                        } else if apart(place_of(&hook::matrix(object)), thing.place) > STRAY {
                            hook::move_object(object, thing.place, thing.turn);
                        }
                    }
                    stays
                }
                Some(thing) if !object.is_null() => {
                    if copy.ours {
                        // They have it again; of two at once the owner gets it.
                        if thing.away || newer(copy.turns, thing.turns) {
                            return true;
                        }
                        copy.ours = false;
                        copy.lying = Lying::default();
                        unsafe {
                            hook::let_go(copy.handle);
                            hook::hold_still(copy.handle);
                        }
                    }
                    copy.turns = thing.turns;
                    // Again now and then: what it looks like may load late.
                    if copy.painted.is_none_or(|t| t.elapsed() >= PAINTS) {
                        copy.painted = Some(Instant::now());
                        unsafe {
                            if hook::tint(copy.handle) != thing.tint {
                                hook::set_tint(copy.handle, thing.tint);
                            }
                        }
                    }
                    unsafe { copy.lying.follow(copy.handle, object, thing) };
                    let lies = copy.lying.at.is_some_and(|at| at.1.elapsed() >= STILL);
                    if let Some(gun) = thing.gun.filter(|_| lies && !copy.asked) {
                        copy.asked = true;
                        if !unsafe { hook::order_gun(copy.id, thing.place, &gun) } {
                            crate::say(&format!("things: no weapon {:x} here", gun.kind));
                        }
                    }
                    true
                }
                None if !object.is_null() => {
                    unsafe { hook::delete_object(copy.handle) };
                    false
                }
                // The game took it away: it is made again if still needed.
                _ => false,
            }
        });
        taken.into_iter().for_each(|id| self.take(id));
        for thing in theirs {
            if self.took.contains(&thing.id)
                || self.copies.iter().any(|c| c.id == thing.id)
                || self.ordered.iter().any(|o| o.0 == thing.id)
                || self.refused.contains(&thing.model)
            {
                continue;
            }
            // Before it is made: if the game stops there, the log tells.
            crate::say(&format!(
                "things: the friend's {}, {:x}, is made here",
                thing.id, thing.model
            ));
            if unsafe { hook::order_object(thing) } {
                self.ordered.push((thing.id, Instant::now()));
            } else {
                crate::say(&format!("things: the game can't make {:x}", thing.model));
                self.refused.push(thing.model);
            }
        }
    }
}
