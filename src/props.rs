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
/// What was let go is followed this long and this far.
const LEFT: Duration = Duration::from_secs(300);
const FAR: f32 = 60.0;

const fn name(text: &str) -> u32 {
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
}

struct Copy {
    id: u32,
    handle: Handle,
}

#[derive(Default)]
pub struct Props {
    mine: Vec<Mine>,
    number: u32,
    copies: Vec<Copy>,
    ordered: Vec<(u32, Instant)>,
    /// Models this game would not make.
    refused: Vec<u64>,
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
    pub unsafe fn ours(&mut self, me: Option<Someone>, scene: Vec<Handle>) -> Vec<Thing> {
        let Some(me) = me else {
            return Vec::new();
        };
        for thing in &mut self.mine {
            thing.left.get_or_insert_with(Instant::now);
        }
        let spots = SPOTS.map(|spot| unsafe { hook::held(me.handle, spot) });
        let guns = [0, 1].map(|hand| unsafe { hook::gun(me.handle, hand) });
        let here = place_of(&unsafe { hook::matrix(me.person) });
        let hands: Vec<_> = spots.into_iter().chain(guns).collect();
        // What is screwed onto a gun is a thing of its own.
        let parts = unsafe { hook::fastened(&hands, here) };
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
                });
            }
        }
        let mut out = Vec::new();
        self.mine.retain(|thing| {
            // SAFETY: looked up in this frame.
            let object = unsafe { hook::object(thing.handle) };
            if object.is_null() {
                return false;
            }
            let matrix = unsafe { hook::matrix(object) };
            let place = place_of(&matrix);
            if thing
                .left
                .is_some_and(|t| t.elapsed() >= LEFT || apart(place, here) >= FAR)
            {
                return false;
            }
            // Something put away stays in the world, unseen.
            if unsafe { hook::visible(object) } {
                let model = unsafe { hook::model(thing.handle) };
                if model != 0 {
                    out.push(Thing {
                        id: thing.id,
                        model,
                        place,
                        turn: turn_of(&matrix),
                    });
                }
            }
            true
        });
        // The oldest go first, those in hand are the newest or still used.
        while out.len() > MOST_THINGS {
            let old = out
                .iter()
                .position(|t| self.mine.iter().any(|m| m.id == t.id && m.left.is_some()))
                .unwrap_or(0);
            let id = out.remove(old).id;
            self.mine.retain(|m| m.id != id);
        }
        out
    }

    /// Shows the friend's things, all of them given.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn show(&mut self, theirs: &[Thing]) {
        for (id, handle) in hook::made_objects() {
            let awaited = self.ordered.iter().position(|o| o.0 == id);
            if awaited.is_some_and(|at| {
                self.ordered.remove(at);
                theirs.iter().any(|t| t.id == id)
            }) {
                unsafe { hook::hold_still(handle) };
                self.copies.push(Copy { id, handle });
            } else {
                unsafe { hook::delete_object(handle) };
            }
        }
        self.ordered
            .retain(|o| o.1.elapsed() < LATE && theirs.iter().any(|t| t.id == o.0));
        self.copies.retain(|copy| {
            let wanted = theirs.iter().find(|t| t.id == copy.id);
            let object = unsafe { hook::object(copy.handle) };
            match wanted {
                Some(thing) if !object.is_null() => {
                    unsafe { hook::move_object(object, thing.place, thing.turn) };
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
        for thing in theirs {
            if self.copies.iter().any(|c| c.id == thing.id)
                || self.ordered.iter().any(|o| o.0 == thing.id)
                || self.refused.contains(&thing.model)
            {
                continue;
            }
            if unsafe { hook::order_object(thing) } {
                self.ordered.push((thing.id, Instant::now()));
            } else {
                crate::say(&format!("things: the game can't make {:x}", thing.model));
                self.refused.push(thing.model);
            }
        }
    }
}
