//! Bags in the boots of cars. Each game keeps what is in a boot by itself; here
//! both have the same bags in the same car. The host's word counts.

use crate::fight::Event;
use crate::hook::{self, Handle, Item};
use crate::link::Link;
use crate::wire::Reader;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(250);
/// Metres around either player in which boots are looked into.
const NEAR: f32 = 20.0;
/// Things in one bag, and bags in one boot, that are told of.
pub const MOST_INSIDE: usize = 24;
pub const MOST_BAGS: usize = 16;
/// Before the game is asked for the same thing once more, and how often.
const AGAIN: Duration = Duration::from_secs(2);
const TRIES: u8 = 3;
/// Gone for so many looks before it counts as taken.
const GONE: u8 = 3;
/// Whoever takes a bag stands this close to the car.
const REACH: f32 = 8.0;
/// More of one thing in a bag is no honest number.
const MOST_AMOUNT: u32 = 10_000_000;

/// A bag, or something in one: the game's name for it, the kind of place it is
/// in, and how many.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub what: u32,
    pub slot: u32,
    pub amount: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Boot {
    /// The host: these bags and no others are in there.
    All(u32, Vec<u32>),
    In(u32, u32, Piece, Vec<Piece>),
    Out(u32, u32),
    /// Somebody else had it first.
    Late(u32),
}

impl Boot {
    pub fn pack(&self, out: &mut Vec<u8>) {
        let piece = |out: &mut Vec<u8>, p: &Piece| {
            for v in [p.what, p.slot, p.amount] {
                out.extend(v.to_le_bytes());
            }
        };
        match self {
            Boot::All(car, bags) => {
                out.push(0);
                out.extend(car.to_le_bytes());
                out.push(bags.len().min(MOST_BAGS) as u8);
                for bag in bags.iter().take(MOST_BAGS) {
                    out.extend(bag.to_le_bytes());
                }
            }
            Boot::In(car, bag, itself, inside) => {
                out.push(1);
                out.extend(car.to_le_bytes());
                out.extend(bag.to_le_bytes());
                piece(out, itself);
                out.push(inside.len().min(MOST_INSIDE) as u8);
                inside.iter().take(MOST_INSIDE).for_each(|p| piece(out, p));
            }
            Boot::Out(car, bag) => {
                out.push(2);
                out.extend(car.to_le_bytes());
                out.extend(bag.to_le_bytes());
            }
            Boot::Late(bag) => {
                out.push(3);
                out.extend(bag.to_le_bytes());
            }
        }
    }

    pub(crate) fn read(r: &mut Reader) -> Option<Boot> {
        let number = |r: &mut Reader| Some(u32::from_le_bytes(r.take()?));
        let piece = |r: &mut Reader| {
            let [what, slot, amount] = r.words()?;
            let sane = what != 0 && (1..=MOST_AMOUNT).contains(&amount);
            sane.then_some(Piece { what, slot, amount })
        };
        Some(match r.byte()? {
            0 => {
                let car = number(r)?;
                let many = r.byte().filter(|n| usize::from(*n) <= MOST_BAGS)?;
                Boot::All(car, (0..many).map(|_| number(r)).collect::<Option<_>>()?)
            }
            1 => {
                let (car, bag, itself) = (number(r)?, number(r)?, piece(r)?);
                let many = r.byte().filter(|n| usize::from(*n) <= MOST_INSIDE)?;
                let inside = (0..many).map(|_| piece(r)).collect::<Option<_>>()?;
                Boot::In(car, bag, itself, inside)
            }
            2 => Boot::Out(number(r)?, number(r)?),
            3 => Boot::Late(number(r)?),
            _ => return None,
        })
    }
}

/// A car near the players that both games have.
pub struct Near {
    pub id: u32,
    pub handle: Handle,
    pub vehicle: *const u8,
    pub place: [f32; 3],
    /// It came from the other game: what this one put in there by itself goes.
    pub copy: bool,
}

/// One bag both know.
struct Bag {
    number: u32,
    itself: Piece,
    inside: Vec<Piece>,
    /// The one in this game.
    here: Option<[u32; 4]>,
    asked: Option<Instant>,
    tries: u8,
    /// Looks since it was there last.
    missing: u8,
    /// The friend knows it.
    told: bool,
}

#[derive(Default)]
struct Trunk {
    /// Which car this was read from: another one starts empty.
    handle: Handle,
    bags: Vec<Bag>,
    /// The friend took these: they go here too.
    out: Vec<[u32; 4]>,
    /// On their way out, or too many.
    ignored: Vec<[u32; 4]>,
    /// Seen once: what is in it may still be on the way.
    fresh: Vec<([u32; 4], usize)>,
    looked: bool,
    /// Both have started with the same.
    open: bool,
    said_none: bool,
}

#[derive(Default)]
pub struct Boots {
    trunks: HashMap<u32, Trunk>,
    looked: Option<Instant>,
    number: u32,
    /// Bags the friend had before us, for a while.
    lost: Vec<([u32; 4], Piece)>,
    /// What we took out last, by its number, in case it was not ours to take.
    taken: Vec<(u32, [u32; 4], Piece)>,
}

fn piece(item: &Item) -> Piece {
    Piece {
        what: item.what,
        slot: item.slot,
        amount: u32::try_from(item.amount).map_or(1, |n| n.clamp(1, MOST_AMOUNT)),
    }
}

impl Boots {
    /// The friend is gone: next time both start anew.
    pub fn forget(&mut self) {
        self.trunks.clear();
        self.taken.clear();
        self.lost.clear();
    }

    fn new_number(&mut self, host: bool) -> u32 {
        if self.number == 0 {
            let time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_secs() as u32);
            self.number = time << 8 & !1 | u32::from(host);
        }
        self.number = self.number.wrapping_add(2);
        self.number
    }

    pub fn heard(&mut self, news: Boot, host: bool, link: &Link) {
        match news {
            Boot::All(car, numbers) if !host => {
                let trunk = self.trunks.entry(car).or_default();
                let Trunk { bags, out, .. } = trunk;
                bags.retain(|b| {
                    let stays = !b.told || numbers.contains(&b.number);
                    if !stays {
                        out.extend(b.here);
                    }
                    stays
                });
                trunk.open = true;
            }
            Boot::All(..) => {}
            Boot::In(car, number, itself, inside) => {
                crate::say(&format!(
                    "boot: the friend's bag {number:x} ({:x}, {} things) goes into car {car:x}",
                    itself.what,
                    inside.len()
                ));
                let trunk = self.trunks.entry(car).or_default();
                let known = trunk.bags.iter().any(|b| b.number == number);
                if !known && trunk.bags.len() < MOST_BAGS {
                    trunk.bags.push(Bag {
                        number,
                        itself,
                        inside,
                        here: None,
                        asked: None,
                        tries: 0,
                        missing: 0,
                        told: true,
                    });
                }
            }
            Boot::Out(car, number) => {
                let trunk = self.trunks.entry(car).or_default();
                // One that just left the boot here is ours.
                let there = |b: &Bag| b.number == number && !(host && b.missing > 0);
                let at = trunk.bags.iter().position(there);
                match at {
                    Some(at) => {
                        let bag = trunk.bags.remove(at);
                        trunk.out.extend(bag.here);
                        crate::say(&format!("boot: the friend took {number:x} from {car:x}"));
                    }
                    None if host => {
                        crate::say(&format!("boot: the friend was late for {number:x}"));
                        link.tell(&Event::Boot(Boot::Late(number)));
                    }
                    None => {}
                }
            }
            Boot::Late(number) => {
                let ours = self.taken.iter().find(|t| t.0 == number);
                self.lost.extend(ours.map(|t| (t.1, t.2)));
            }
        }
    }

    /// One frame.
    ///
    /// # Safety
    /// In place of the game's scripts step, with cars of this frame.
    pub unsafe fn step(
        &mut self,
        host: bool,
        played: u32,
        cars: Vec<Near>,
        [me, friend]: [[f32; 3]; 2],
        link: &Link,
    ) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        self.looked = Some(Instant::now());
        for (id, bag) in std::mem::take(&mut self.lost) {
            let went = unsafe { hook::drop_item(hook::owner_number(played), bag.what, id, 1) };
            crate::say(&format!(
                "boot: the friend had that bag first, given up: {went}"
            ));
        }
        let away = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).hypot(a[1] - b[1]);
        for car in cars {
            let theirs = away(car.place, friend) <= NEAR;
            if !theirs && away(car.place, me) > NEAR {
                continue;
            }
            let Some((number, trunk)) = (unsafe { hook::boot_of(car.vehicle) }) else {
                let known = self.trunks.entry(car.id).or_default();
                if !known.bags.is_empty() && !std::mem::replace(&mut known.said_none, true) {
                    crate::say(&format!("boot: car {:x} has none in this game", car.id));
                }
                continue;
            };
            let close = away(car.place, me) <= REACH;
            unsafe { self.look(host, &car, [theirs, close], number, &trunk, link) };
        }
    }

    unsafe fn look(
        &mut self,
        host: bool,
        car: &Near,
        [theirs, close]: [bool; 2],
        owner: i32,
        trunk: &Item,
        link: &Link,
    ) {
        let id = car.id;
        let mut known = self.trunks.remove(&id).unwrap_or_default();
        if known.handle != car.handle {
            // Made anew here: the bags go in once more.
            known.handle = car.handle;
            known.looked = false;
            known.ignored.clear();
            known.out.clear();
            known.fresh.clear();
            for bag in &mut known.bags {
                (bag.here, bag.asked, bag.tries) = (None, None, 0);
            }
        }
        let now: Vec<&Item> = trunk.inside.iter().filter(|i| i.is_bag()).collect();
        known.ignored.retain(|i| now.iter().any(|n| n.id == *i));

        // Bags that are not there any more.
        let mut gone = Vec::new();
        known.bags.retain_mut(|b| {
            if b.here.is_none_or(|h| now.iter().any(|n| n.id == h)) {
                b.missing = 0;
                return true;
            }
            b.missing += 1;
            if b.missing < GONE {
                return true;
            }
            // The guest's game lost it by itself: the host still has it.
            let out = host || close || !b.told;
            if !out {
                (b.here, b.asked, b.tries, b.missing) = (None, None, 0, 0);
                crate::say(&format!("boot: bag {:x} got lost here", b.number));
            }
            if out {
                gone.push((b.number, b.here.unwrap_or_default(), b.itself, b.told));
            }
            !out
        });
        for (number, item, itself, told) in gone {
            crate::say(&format!("boot: bag {number:x} left car {id:x} here"));
            self.taken.push((number, item, itself));
            if self.taken.len() > MOST_BAGS {
                self.taken.remove(0);
            }
            if told {
                link.tell(&Event::Boot(Boot::Out(id, number)));
            }
        }

        for id_out in std::mem::take(&mut known.out) {
            if let Some(item) = now.iter().find(|n| n.id == id_out) {
                let went = unsafe { empty(owner, item) };
                crate::say(&format!("boot: a bag is taken out of {id:x}: {went}"));
                known.ignored.push(id_out);
            }
        }

        // Bags nobody knows yet.
        for item in &now {
            let mine = |b: &Bag| b.here == Some(item.id);
            if known.bags.iter().any(mine) || known.ignored.contains(&item.id) {
                continue;
            }
            // One that was asked for.
            let waits = known
                .bags
                .iter_mut()
                .find(|b| b.here.is_none() && b.asked.is_some() && b.itself.what == item.what);
            if let Some(bag) = waits {
                bag.here = Some(item.id);
                let into = bag.inside.iter().filter(|p| {
                    let there = |i: &&Item| i.what == p.what && i.slot == p.slot;
                    !item.inside.iter().any(|i| there(&i))
                });
                let sent = into
                    .map(|p| unsafe { hook::give_item(owner, p.what, p.amount, item.id, p.slot) });
                let (took, all) = sent.fold((0, 0), |(t, a), ok| (t + u32::from(ok), a + 1));
                crate::say(&format!(
                    "boot: bag {:x} is in car {id:x} here, {took} of {all} things asked for",
                    bag.number
                ));
                continue;
            }
            // What this game had in a copy by itself, or from the last time.
            if car.copy && !known.looked {
                let went = unsafe { empty(owner, item) };
                crate::say(&format!(
                    "boot: car {id:x} had a bag {:x} of its own, taken out: {went}",
                    item.what
                ));
                known.ignored.push(item.id);
                continue;
            }
            // Told once what is in it stays the same.
            let weight = item.inside.len();
            let seen = known.fresh.iter().position(|f| f.0 == item.id);
            if known.fresh.get(seen.unwrap_or(usize::MAX)) != Some(&(item.id, weight)) {
                if let Some(at) = seen {
                    known.fresh.remove(at);
                }
                known.fresh.push((item.id, weight));
                continue;
            }
            if known.bags.len() >= MOST_BAGS {
                known.ignored.push(item.id);
                continue;
            }
            let bag = Bag {
                number: self.new_number(host),
                itself: piece(item),
                inside: item.inside.iter().take(MOST_INSIDE).map(piece).collect(),
                here: Some(item.id),
                asked: None,
                tries: 0,
                missing: 0,
                told: false,
            };
            crate::say(&format!(
                "boot: bag {:x} ({:x}) came into car {id:x} here: {:x?}",
                bag.number, item.what, bag.inside
            ));
            known.bags.push(bag);
        }
        known.looked = true;
        known.fresh.retain(|f| now.iter().any(|n| n.id == f.0));

        // Bags of the friend's that are missing here.
        for bag in known.bags.iter_mut().filter(|b| b.here.is_none()) {
            if bag.tries >= TRIES || bag.asked.is_some_and(|t| t.elapsed() < AGAIN) {
                continue;
            }
            bag.asked = Some(Instant::now());
            bag.tries += 1;
            let Piece { what, slot, amount } = bag.itself;
            let took = unsafe { hook::give_item(owner, what, amount, trunk.id, slot) };
            if took {
                // Never twice, or there would be two.
                bag.tries = TRIES;
            }
            crate::say(&format!(
                "boot: asked for bag {:x} in car {id:x}: {took}",
                bag.number
            ));
        }

        if host && theirs && !std::mem::replace(&mut known.open, true) {
            let numbers = known.bags.iter().map(|b| b.number).collect();
            link.tell(&Event::Boot(Boot::All(id, numbers)));
        }
        if known.open {
            for bag in known.bags.iter_mut().filter(|b| !b.told) {
                bag.told = true;
                link.tell(&Event::Boot(Boot::In(
                    id,
                    bag.number,
                    bag.itself,
                    bag.inside.clone(),
                )));
            }
        }
        self.trunks.insert(id, known);
    }
}

/// Takes a bag and what is in it out of the game.
unsafe fn empty(owner: i32, bag: &Item) -> bool {
    for one in &bag.inside {
        let Piece { what, amount, .. } = piece(one);
        unsafe { hook::drop_item(owner, what, one.id, amount) };
    }
    let Piece { what, amount, .. } = piece(bag);
    unsafe { hook::drop_item(owner, what, bag.id, amount) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boots_survive_the_way() {
        let piece = Piece {
            what: 7,
            slot: 8,
            amount: 900,
        };
        for boot in [
            Boot::All(3, vec![1, 2]),
            Boot::In(3, 1, piece, vec![piece; 3]),
            Boot::Out(3, 1),
            Boot::Late(1),
        ] {
            let mut out = Vec::new();
            boot.pack(&mut out);
            assert_eq!(Boot::read(&mut Reader(&out)), Some(boot));
        }
    }
}
