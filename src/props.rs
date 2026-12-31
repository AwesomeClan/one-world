//! Things people hold, carry or have dropped. Everybody says where theirs are,
//! from the moment they had them in hand until the things are gone; the other
//! game shows a copy of each.

use crate::car::{place_of, turn_of};
use crate::garage::Someone;
use crate::hook::{self, Handle, Take};
use crate::wire::{Gun, MOST_THINGS, On, Thing};
use std::collections::HashMap;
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
/// One that lies there to be taken is told until it was not seen for so long.
const OFFERED: Duration = Duration::from_secs(4);
/// One that is gone from closer than this was taken by whoever stands there.
const ARM: f32 = 2.2;
/// What the friend took is shown until it is in their hand here too, or for
/// this long, if it went straight into a pocket.
const PASSES: Duration = Duration::from_millis(1500);
/// A grab that was broken off puts a new one there this soon.
const BACK: Duration = Duration::from_secs(6);
/// After it is kept from a player who stands beside it, a grab that had begun
/// may still end with it in their hand. So long nobody else may have it.
const SETTLES: Duration = Duration::from_millis(2500);
/// From closer than this a grab may have begun.
const GRABS: f32 = 3.0;
/// Something new in a hand so soon after a grab is what was grabbed.
const HANDS: Duration = Duration::from_secs(3);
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

/// Which of the two may take a thing of ours that lies there. Never both: the
/// game of the one who may not keeps it from them.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Right {
    Ours,
    /// Kept from us since then, the friend is told once no grab can be left.
    Giving(Instant),
    Theirs,
    /// Wanted back, until the friend's game says that it was not taken.
    Asked,
}

/// The same for a thing of the friend's.
struct Lease {
    id: u32,
    may: bool,
    /// Since when they want it back.
    back: Option<Instant>,
    heard: Instant,
}

/// Ours that the friend has just taken.
struct Passing {
    /// Our number of it.
    id: u32,
    handle: Handle,
    model: u64,
    since: Instant,
    /// Their number of it, once they said that.
    hand: Option<u32>,
}

/// What a mission of our game waits for, and the friend has: our own player
/// gets it too, for only that counts here.
struct Collect {
    /// Our number of it.
    id: u32,
    handle: Handle,
    since: Instant,
    /// When the game was last asked, and whether it said yes.
    asked: Option<(Instant, bool)>,
    /// The log has why it does not work yet.
    said: bool,
    /// Not tried any more. It is not offered again: the friend has theirs.
    over: bool,
}

/// What our player has just taken.
struct Grab {
    /// The friend's number of it.
    id: u32,
    model: u64,
    place: [f32; 3],
    since: Instant,
    /// Others of the kind that lay there already: not this one put back.
    others: Vec<u32>,
    linked: bool,
}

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
    /// Where it was a frame ago.
    last: Option<[f32; 3]>,
    /// The log has it.
    noted: bool,
    /// It lies there for whoever takes it, and that was last seen then.
    offered: Option<Instant>,
    /// What our game says of taking it, when that was asked, and what it takes
    /// to make it again. An empty bottle that nobody could take here is none
    /// that the friend could.
    says: Option<(Instant, Take, Option<Gun>)>,
    right: Right,
    /// A mission of our game waits for it.
    goal: bool,
}

impl Mine {
    /// # Safety
    /// `me` and what the handle stands for are of this frame.
    unsafe fn item(&mut self, object: *const u8, me: *const u8, used: bool) -> Option<Gun> {
        const ASKS: Duration = Duration::from_millis(500);
        if let Some((_, _, item)) = self.says.filter(|s| s.0.elapsed() < ASKS) {
            return item;
        }
        let says = unsafe { hook::may_take(object, me) };
        let lent = self.right != Right::Ours && says == Take::Blocked(hook::NOT_US);
        let free = lent || matches!(says, Take::Yes | Take::NotNow(_));
        // Somebody drank from it: made again it would be full, unless the game
        // counts what is left.
        let left = used.then(|| unsafe { hook::left_in(self.handle) });
        let whole = left.is_none_or(|left| left.is_some_and(|n| n > 0));
        let item = (free && whole)
            .then(|| unsafe { hook::as_item(self.handle) })
            .flatten();
        let news = self
            .says
            .is_none_or(|s| s.1 != says || s.2.is_some() != item.is_some());
        if news && !lent {
            let [x, y, z] = place_of(&unsafe { hook::matrix(object) });
            crate::say(&format!(
                "items: ours {} lies at {x:.1} {y:.1} {z:.1}, can it be taken: {says:?}, \
                 used: {used}, left in it: {left:?}, {}",
                self.id,
                item.map_or("no item".into(), |i| format!(
                    "item {:x}, amount in it {}",
                    i.kind, i.loaded
                )),
            ));
        }
        self.says = Some((Instant::now(), says, item));
        item
    }

    /// Whose turn it is to take this. The nearer one may, and it only changes
    /// hands once the one before can not have it any more.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn turn(&mut self, at: [f32; 3], me: [f32; 3], friend: Option<[f32; 3]>, ends: bool) {
        /// The friend may from this close on, and until this far.
        const NEAR: f32 = 12.0;
        const FAR: f32 = 18.0;
        /// So much nearer the other has to be.
        const BY: f32 = 0.7;
        let Some(link) = crate::LINK.get().filter(|l| l.connected()) else {
            if self.right != Right::Ours {
                unsafe { hook::keep_from_us(self.handle, false) };
                self.right = Right::Ours;
            }
            return;
        };
        let lies = self.left.is_some() && self.away.is_none();
        let item = lies && !ends && self.says.is_some_and(|s| s.2.is_some());
        let us = apart(at, me);
        let them = friend.map(|f| apart(at, f));
        let was = self.right;
        self.right = match was {
            Right::Ours if item && them.is_some_and(|d| d < NEAR && d + BY < us) => {
                unsafe { hook::keep_from_us(self.handle, true) };
                Right::Giving(Instant::now())
            }
            Right::Giving(_) if !item || them.is_none_or(|d| us + BY < d) => {
                unsafe { hook::keep_from_us(self.handle, false) };
                Right::Ours
            }
            Right::Giving(since) if us > GRABS || since.elapsed() >= SETTLES => {
                link.tell(&crate::fight::Event::Turn(self.id, true));
                Right::Theirs
            }
            // Without a word of where they are it stays theirs.
            Right::Theirs if !item || them.is_some_and(|d| us + BY < d || d > FAR) => {
                link.tell(&crate::fight::Event::Turn(self.id, false));
                Right::Asked
            }
            same => same,
        };
        let done = matches!(self.right, Right::Theirs | Right::Asked);
        if self.right != was && done {
            crate::say(&format!(
                "items: ours {}: {}",
                self.id,
                match self.right {
                    Right::Theirs => "the friend may take it, we can't",
                    _ => "wanted back",
                }
            ));
        }
    }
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
    /// It is somebody's gun: shots come from it.
    gun: bool,
    /// What it was made as, when it is a real weapon with things fitted to it,
    /// and what was asked for in its place.
    arm: Option<Gun>,
    wants: Option<(Gun, Instant)>,
    /// A weapon that lies there was asked for.
    asked: bool,
    retry_item: Option<Instant>,
    /// This is that weapon, with where the friend's lay: a thing of this game
    /// that anybody picks up the usual way.
    real: Option<[f32; 3]>,
}

impl Copy {
    fn held(id: u32, handle: Handle) -> Copy {
        Copy {
            id,
            handle,
            painted: None,
            turns: 0,
            ours: false,
            left: None,
            lying: Lying::default(),
            gun: false,
            arm: None,
            wants: None,
            asked: false,
            retry_item: None,
            real: None,
        }
    }
}

/// Something that the other game moves. Once it lies still it is a thing like
/// any other here, so that our player can pick it up.
#[derive(Default)]
struct Lying {
    at: Option<([f32; 3], Instant)>,
    requested: Option<u32>,
    deferred: Option<Instant>,
    free: bool,
}

impl Lying {
    /// # Safety
    /// `object` is what `handle` stands for in this frame.
    unsafe fn follow(&mut self, handle: Handle, object: *const u8, to: &Thing, interact: bool) {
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
        if !ready || !interact {
            return;
        }
        unsafe {
            if hook::carry_way(object) == 0 {
                if self.requested != Some(to.carry) {
                    if self.deferred.is_some_and(|t| now - t < STILL) {
                        return;
                    }
                    if !hook::ask_carry(handle, to.carry) {
                        if self.deferred.is_none() {
                            crate::say("carry: no script resources, deferring request");
                        }
                        self.deferred = Some(now);
                        return;
                    }
                    self.deferred = None;
                    self.requested = Some(to.carry);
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

/// Models this game would not make, and when it was last asked. A model comes
/// with a part of the map, so it is asked again after a while.
#[derive(Default)]
pub struct Refused(HashMap<u64, Instant>);

impl Refused {
    const AGAIN: Duration = Duration::from_secs(4);

    /// Not to be asked for just now.
    pub fn has(&self, model: u64) -> bool {
        self.0
            .get(&model)
            .is_some_and(|at| at.elapsed() < Refused::AGAIN)
    }

    pub fn knows(&self, model: u64) -> bool {
        self.0.contains_key(&model)
    }

    /// The log has it only the first time.
    pub fn add(&mut self, whose: &str, model: u64, why: hook::NotMade) {
        if self.0.insert(model, Instant::now()).is_none() {
            crate::say(&format!(
                "{whose}: the game can't make {model:x} now ({why:?}), asked again every {} s",
                Refused::AGAIN.as_secs()
            ));
        }
    }

    pub fn made(&mut self, whose: &str, model: u64) {
        if self.0.remove(&model).is_some() {
            crate::say(&format!("{whose}: the game can make {model:x} now"));
        }
    }
}

#[derive(Default)]
pub struct Props {
    last_scene: Option<Instant>,
    mine: Vec<Mine>,
    number: u32,
    copies: Vec<Copy>,
    ordered: Vec<(u32, Instant)>,
    /// The gun in our hand, since when, and whether the log has its parts.
    gun: Option<(Handle, Instant, bool)>,
    refused: Refused,
    /// Those of things in the hands of the street that the log has.
    said: Vec<u64>,
    /// Items of the friend's that this game has too, at the same place.
    same: Vec<(u32, Handle)>,
    /// Weapons of the friend's that our player took, as long as they are told
    /// about, and where our player is.
    took: Vec<u32>,
    here: [f32; 3],
    /// Ours that the friend has just taken: on their way to that hand.
    passing: Vec<Passing>,
    collects: Vec<Collect>,
    me: Handle,
    /// What our player has just taken, and where: it may be put back.
    grabbed: Vec<Grab>,
    leases: Vec<Lease>,
    /// Somebody drank from these or bit into them.
    used: Vec<Handle>,
    /// Theirs that lie here, and whether the log has what this game says of
    /// taking them.
    asked: Vec<(u32, Take)>,
}

/// Set in the number a gun is asked for by when somebody carries it. Things are
/// counted from 1 and never come that far.
const ARMS: u32 = 1 << 30;

/// How many things are fitted to it.
fn fitted(gun: &Gun) -> usize {
    gun.parts.iter().filter(|p| **p != 0).count()
}

/// Whether the first count is the newer one.
fn newer(a: u16, b: u16) -> bool {
    (a.wrapping_sub(b) as i16) > 0
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

impl Props {
    /// As close as this it is the same place.
    const SPOT: f32 = 0.6;

    /// The item like this that this game has there by itself.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn is_here(&self, thing: &Thing) -> Option<Handle> {
        const SAME: f32 = 0.5;
        unsafe { hook::loose_items(thing.place, SAME) }
            .into_iter()
            .filter(|(_, at)| unsafe { hook::entity_model(*at) } == thing.model)
            .filter_map(|(_, at)| unsafe { hook::spare_handle(at) })
            .find(|h| {
                !self.same.iter().any(|s| s.1 == *h)
                    && !self.copies.iter().any(|c| c.handle == *h)
                    && !self.mine.iter().any(|m| m.handle == *h)
            })
    }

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
        friend_at: Option<[f32; 3]>,
        charges: &[(Handle, On)],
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
        self.me = me.handle;
        unsafe { self.collect(me.person) };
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
        // Not of one whose parts are told by name.
        let named = |h: &Handle| {
            let gun = guns.contains(h) || worn.contains(h);
            gun && unsafe { hook::as_gun(*h) }.is_some_and(|g| fitted(&g) != 0)
        };
        let bare: Vec<Handle> = hands.iter().copied().filter(|h| !named(h)).collect();
        let mut parts = unsafe { hook::fastened(&bare, here) };
        // And what is on us without being in one of the places above.
        let mut more = unsafe { hook::hook_hands::on_us(me.person) };
        more.retain(|h| !hands.contains(h) && !parts.contains(h));
        parts.append(&mut more);
        unsafe { self.note(guns[0], here) };
        // A real weapon in our hands is ours from now on.
        let (taken, copies) = std::mem::take(&mut self.copies)
            .into_iter()
            .partition(|c: &Copy| c.real.is_some() && hands.contains(&c.handle));
        self.copies = copies;
        let mut was: Vec<(Handle, u32)> = taken.iter().map(|c| (c.handle, c.id)).collect();
        taken.iter().for_each(|c| self.take(c.id));
        // The same for what lay in both games: the friend's goes.
        let (taken, same) = std::mem::take(&mut self.same)
            .into_iter()
            .partition(|s| hands.contains(&s.1));
        self.same = same;
        let taken: Vec<(u32, Handle)> = taken;
        taken.iter().for_each(|s| self.take(s.0));
        was.extend(taken.iter().map(|s| (s.1, s.0)));
        let in_use = unsafe { hook::uses(me.handle) };
        self.used.retain(|h| unsafe { !hook::object(*h).is_null() });
        if in_use[0] != 0 && hands.contains(&in_use) && !self.used.contains(&in_use) {
            self.used.push(in_use);
            crate::say(&format!(
                "items: we use {:x}, left in it: {:?}",
                unsafe { hook::model(in_use) },
                unsafe { hook::left_in(in_use) }
            ));
        }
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
        let armed = [&guns[..], &worn[..]].concat();
        let many = hands.len();
        for (i, held) in hands.into_iter().chain(parts).chain(scene).enumerate() {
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
                    last: None,
                    noted: false,
                    offered: None,
                    says: None,
                    right: Right::Ours,
                    goal: false,
                });
                if i < many {
                    unsafe { self.link(held, &was, in_use) };
                }
            }
        }
        let mut out = Vec::new();
        self.mine.retain_mut(|thing| {
            // SAFETY: looked up in this frame.
            let object = unsafe { hook::object(thing.handle) };
            if object.is_null() {
                // It lay beside us: into our pocket, or down our throat.
                let took = |at: [f32; 3]| apart(at, here) < REACH;
                let could = matches!(thing.right, Right::Ours | Right::Giving(_));
                if could
                    && thing.away.is_none()
                    && thing.left.is_some()
                    && thing.last.is_some_and(took)
                {
                    crate::say(&format!("items: we took ours {}, told", thing.id));
                    if let Some(link) = crate::LINK.get() {
                        link.tell(&crate::fight::Event::Gone(thing.id));
                    }
                }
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
            thing.last = Some(place);
            // What lies beside the friend is for them, however far we are.
            let near = |to: [f32; 3]| apart(place, to) < FAR;
            let gone =
                |t: Instant| t.elapsed() >= LEFT || !near(here) && !friend_at.is_some_and(near);
            let over = match thing.offered {
                Some(t) => t.elapsed() >= OFFERED,
                None => thing.left.is_some_and(gone),
            };
            let over = thing.away.is_none() && thing.left.is_some() && over;
            unsafe { thing.turn(place, here, friend_at, over) };
            // Not while the friend might be taking it.
            if over && thing.right == Right::Ours {
                return false;
            }
            // Something put away stays in the world, unseen.
            if unsafe { hook::visible(object) } {
                let model = unsafe { hook::model(thing.handle) };
                if model != 0 {
                    if !std::mem::replace(&mut thing.noted, true) {
                        crate::say(&format!("things: ours {}, {model:x}, told", thing.id));
                    }
                    let lies = thing.left.is_some() && thing.away.is_none();
                    let item = match lies {
                        true => unsafe {
                            thing.item(object, me.person, self.used.contains(&thing.handle))
                        },
                        false => {
                            thing.says = None;
                            None
                        }
                    };
                    // What is fitted to it is a part of it and no thing of
                    // its own, so it is told by name.
                    let arm = Some(thing.handle)
                        .filter(|h| !lies && armed.contains(h))
                        .and_then(|h| unsafe { hook::as_gun(h) })
                        .map(|g| Gun { loaded: 0, ..g });
                    let lit = arm.is_some() && unsafe { hook::hook_fire::is_lit(thing.handle) };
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
                        gun: item,
                        arm,
                        lit,
                        on: charges.iter().find(|s| s.0 == thing.handle).map(|s| s.1),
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
                arm: None,
                lit: false,
                on: None,
            });
        }
        // The oldest go first, those in hand are the newest or still used.
        while out.len() > MOST_THINGS {
            let old = out
                .iter()
                .position(|t| {
                    let free = |m: &Mine| m.left.is_some() && m.right == Right::Ours;
                    !t.yours && self.mine.iter().any(|m| m.id == t.id && free(m))
                })
                .unwrap_or(0);
            let old = out.remove(old);
            self.mine
                .retain(|m| old.yours || m.id != old.id || m.right != Right::Ours);
        }
        out
    }

    /// The gun we show that a shot from there comes from, null for none.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn gun_at(&self, from: [f32; 3]) -> *const u8 {
        /// From the hand to where a long one ends.
        const LONG: f32 = 1.8;
        let guns = self.copies.iter().filter(|c| c.gun && !c.ours);
        guns.map(|c| unsafe { hook::object(c.handle) })
            .filter(|o| !o.is_null() && unsafe { hook::visible(*o) })
            .map(|o| (apart(place_of(&unsafe { hook::matrix(o) }), from), o))
            .filter(|g| g.0 < LONG)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(std::ptr::null(), |g| g.1)
    }

    /// This lies around and can be taken: the friend gets it too, for as long
    /// as this is said again. False when there are too many, or it is theirs.
    /// `goal`: a mission of our game waits for it.
    pub fn offer(&mut self, handle: Handle, goal: bool) -> bool {
        if let Some(known) = self.mine.iter_mut().find(|m| m.handle == handle) {
            known.offered = Some(Instant::now());
            known.goal = goal;
            return true;
        }
        if self.mine.len() >= MOST_THINGS || !self.fell(handle) {
            return false;
        }
        if let Some(new) = self.mine.last_mut() {
            new.offered = Some(Instant::now());
            new.goal = goal;
        }
        true
    }

    /// Somebody of our game let go of this: the friend sees it lie there.
    pub fn fell(&mut self, handle: Handle) -> bool {
        let known = self.mine.iter().any(|m| m.handle == handle)
            || self.copies.iter().any(|c| c.handle == handle)
            || self.same.iter().any(|s| s.1 == handle)
            || self.passing.iter().any(|p| p.handle == handle)
            || self.collects.iter().any(|c| c.handle == handle);
        if known {
            return false;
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
            last: None,
            noted: false,
            offered: None,
            says: None,
            right: Right::Ours,
            goal: false,
        });
        true
    }

    /// It is the friend's turn to take this one of ours.
    pub fn lends(&self, handle: Handle) -> bool {
        let lent = |m: &Mine| m.handle == handle && m.right != Right::Ours;
        self.mine.iter().any(lent)
    }

    /// The friend says whether we may take this one of theirs.
    pub fn turn(&mut self, id: u32, yes: bool) {
        self.leases.retain(|l| l.id != id);
        let now = Instant::now();
        self.leases.push(Lease {
            id,
            may: yes,
            back: (!yes).then_some(now),
            heard: now,
        });
    }

    /// The friend can not take this one of ours any more, and did not.
    pub fn freed(&mut self, id: u32) {
        let asked = |m: &&mut Mine| m.id == id && m.right == Right::Asked;
        if let Some(mine) = self.mine.iter_mut().find(asked) {
            mine.right = Right::Ours;
            unsafe { hook::keep_from_us(mine.handle, false) };
            crate::say(&format!("items: ours {id}: we may take it again"));
        }
    }

    /// What the friend took from us is this in their hand.
    pub fn became(&mut self, old: u32, new: u32) {
        match self.passing.iter_mut().find(|p| p.id == old) {
            Some(passing) => (passing.hand, passing.since) = (Some(new), Instant::now()),
            None => crate::say(&format!(
                "items: ours {old} is their {new} now, but it is not here any more"
            )),
        }
    }

    /// Something new is in our hand: if it is what our player just took from
    /// the friend, the friend is told which it was.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn link(&mut self, held: Handle, was: &[(Handle, u32)], in_use: Handle) {
        let new = self.number;
        let old = match was.iter().find(|w| w.0 == held) {
            Some(same) => same.1,
            None => {
                let model = unsafe { hook::model(held) };
                let fits = |g: &Grab| {
                    !g.linked
                        && g.since.elapsed() < HANDS
                        && (g.model == model || (in_use == held && held[0] != 0))
                };
                let mut fit = self.grabbed.iter_mut().filter(|g| fits(g));
                let Some(grab) = fit.next() else {
                    return;
                };
                if fit.next().is_some() {
                    crate::say(&format!(
                        "items: {model:x} in our hand may be one of several we took, not told which"
                    ));
                    return;
                }
                grab.linked = true;
                grab.id
            }
        };
        crate::say(&format!(
            "items: the friend's {old} is ours {new} now, told"
        ));
        if let Some(link) = crate::LINK.get() {
            link.tell(&crate::fight::Event::Became(old, new));
        }
    }

    /// Keeps the friend's things from our player unless it is our turn.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn heed(&mut self, theirs: &[Thing]) {
        const FORGET: Duration = Duration::from_secs(10);
        let Some(link) = crate::LINK.get().filter(|l| l.connected()) else {
            self.leases.clear();
            return;
        };
        let real = self.copies.iter().filter(|c| c.real.is_some());
        let lie: Vec<_> = real
            .map(|c| (c.id, c.handle))
            .chain(self.same.iter().copied())
            .collect();
        for (id, handle) in &lie {
            let may = self.leases.iter().any(|l| l.id == *id && l.may);
            unsafe { hook::keep_from_us(*handle, !may) };
        }
        let (here, took) = (self.here, &self.took);
        self.leases.retain(|lease| {
            if took.contains(&lease.id) {
                return false;
            }
            let Some(since) = lease.back else {
                let told = theirs.iter().any(|t| t.id == lease.id);
                return told || lease.heard.elapsed() < FORGET;
            };
            let handle = lie.iter().find(|l| l.0 == lease.id).map(|l| l.1);
            let object = handle.map(|h| unsafe { hook::object(h) });
            let far = object.is_none_or(|o| {
                !o.is_null() && apart(place_of(&unsafe { hook::matrix(o) }), here) > GRABS
            });
            if !far && since.elapsed() < SETTLES {
                return true;
            }
            link.tell(&crate::fight::Event::Freed(lease.id));
            false
        });
    }

    /// Our player took this one of the friend's, and it is not in their hand
    /// yet, or never will be.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    unsafe fn grab(&mut self, id: u32, model: u64, place: [f32; 3]) {
        let there = unsafe { hook::loose_items(place, Props::SPOT) }.into_iter();
        self.grabbed.push(Grab {
            id,
            model,
            place,
            since: Instant::now(),
            others: there.map(|t| t.0).collect(),
            linked: false,
        });
        self.take(id);
    }

    /// The friend took one that lay in both games: it goes here too.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn gone(&mut self, id: u32) {
        // Until it is no longer told: not made once more.
        self.took.push(id);
        let same = self.same.iter().position(|s| s.0 == id);
        let same = same.map(|at| self.same.swap_remove(at).1);
        let copy = self.copies.iter().position(|c| c.id == id && !c.ours);
        let copy = copy.map(|at| self.copies.swap_remove(at).handle);
        crate::say(&format!(
            "items: the friend took their {id}: {}",
            match (same, copy) {
                (Some(_), _) => "ours goes too",
                (_, Some(_)) => "the copy goes",
                _ => "not here",
            }
        ));
        for handle in same.into_iter().chain(copy) {
            if unsafe { !hook::object(handle).is_null() } {
                unsafe { hook::delete_object(handle) };
            }
        }
    }

    /// What the friend took stays where it is until they are seen with it: the
    /// news of it is faster here than the picture of their hand.
    unsafe fn pass(&mut self, theirs: &[Thing]) {
        for one in std::mem::take(&mut self.passing) {
            let (id, model, handle) = (one.id, one.model, one.handle);
            if unsafe { hook::object(handle) }.is_null() {
                continue;
            }
            // Only the one they said it is, never one that looks like it.
            let hand = one.hand.filter(|h| theirs.iter().any(|t| t.id == *h));
            if let Some(hand) = hand {
                crate::say(&format!(
                    "items: ours {id}, {model:x}, is in their hand, as their {hand}"
                ));
                unsafe { hook::hold_still(handle) };
                self.ordered.retain(|o| o.0 != hand);
                // Made a moment too early.
                self.copies.retain(|c| {
                    if c.id == hand {
                        unsafe { hook::delete_object(c.handle) };
                    }
                    c.id != hand
                });
                self.copies.push(Copy::held(hand, handle));
            } else if one.since.elapsed() >= PASSES {
                crate::say(&format!(
                    "items: ours {id}, {model:x}, was put away, it is gone here"
                ));
                unsafe { hook::delete_object(handle) };
            } else {
                self.passing.push(one);
            }
        }
    }

    /// Says once for each of theirs that lies near us whether our player could
    /// take it. That it is here is one thing, that the game offers it another.
    ///
    /// # Safety
    /// In place of the game's scripts step, `me` of this frame.
    pub unsafe fn ask(&mut self, me: *const u8) {
        const NEAR: f32 = 4.0;
        let copies = self.copies.iter().filter(|c| c.real.is_some());
        let lie = copies.map(|c| (c.id, c.handle));
        let lie: Vec<_> = lie.chain(self.same.iter().copied()).collect();
        self.asked.retain(|a| lie.iter().any(|l| l.0 == a.0));
        for (id, handle) in lie {
            let object = unsafe { hook::object(handle) };
            if object.is_null()
                || apart(place_of(&unsafe { hook::matrix(object) }), self.here) > NEAR
            {
                continue;
            }
            let says = unsafe { hook::may_take(object, me) };
            let known = self.asked.iter_mut().find(|a| a.0 == id);
            if known.as_ref().is_some_and(|k| k.1 == says) {
                continue;
            }
            match known {
                Some(known) => known.1 = says,
                None => self.asked.push((id, says)),
            }
            crate::say(&format!(
                "items: the friend's {id} lies here, can we take it: {says:?}"
            ));
        }
    }

    /// A grab that was broken off: the thing lies there again, as a new one.
    /// The friend's went when we took it, so they get this one.
    ///
    /// # Safety
    /// See `ask`.
    pub unsafe fn put_back(&mut self) {
        self.grabbed.retain(|g| g.since.elapsed() < BACK);
        for grab in std::mem::take(&mut self.grabbed) {
            let model = grab.model;
            let there = unsafe { hook::loose_items(grab.place, Props::SPOT) };
            let mut same = there
                .into_iter()
                .filter(|t| !grab.others.contains(&t.0))
                .filter(|t| unsafe { hook::entity_model(t.1) } == model)
                .filter_map(|t| unsafe { hook::spare_handle(t.1) });
            if !grab.linked && same.any(|handle| self.fell(handle)) {
                let (old, new) = (grab.id, self.number);
                crate::say(&format!(
                    "items: {model:x}, the friend's {old}, was put back, told as ours {new}"
                ));
                if let Some(link) = crate::LINK.get() {
                    link.tell(&crate::fight::Event::Became(old, new));
                }
            } else {
                self.grabbed.push(grab);
            }
        }
    }

    /// Our player has one of the friend's weapons.
    fn take(&mut self, id: u32) {
        crate::say(&format!("items: we took the friend's {id}, told"));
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
        if at.is_none_or(|at| self.mine[at].right == Right::Ours) {
            crate::say(&format!(
                "items: DOUBLE? the friend took our {id} when it was not their turn, lies here: {}",
                at.is_some()
            ));
        }
        if let Some(at) = at {
            let Mine { handle, goal, .. } = self.mine.swap_remove(at);
            let model = unsafe { hook::model(handle) };
            if goal {
                crate::say(&format!(
                    "items: the friend took our {id}, {model:x}, which a mission waits for: \
                     our player gets it"
                ));
                self.collects.push(Collect {
                    id,
                    handle,
                    since: Instant::now(),
                    asked: None,
                    said: false,
                    over: false,
                });
                return;
            }
            crate::say(&format!(
                "items: the friend took our {id}, {model:x}: it goes to their hand"
            ));
            unsafe { hook::keep_from_us(handle, true) };
            self.passing.push(Passing {
                id,
                handle,
                model,
                since: Instant::now(),
                hand: None,
            });
        }
    }

    /// Has our player take what the friend took of what a mission waits for.
    /// The game says when it can not be, as in the middle of something else:
    /// tried again for a while, and then it lies there for our player.
    ///
    /// # Safety
    /// In place of the game's scripts step, `me` of this frame.
    unsafe fn collect(&mut self, me: *const u8) {
        const TRIES: Duration = Duration::from_millis(500);
        const LONG: Duration = Duration::from_secs(90);
        self.collects.retain_mut(|one| {
            let id = one.id;
            let object = unsafe { hook::object(one.handle) };
            if object.is_null() {
                crate::say(&format!("items: our player has {id} now, as the friend"));
                return false;
            }
            if one.over || one.asked.is_some_and(|a| a.0.elapsed() < TRIES) {
                return true;
            }
            // Taken by hand it may stay a thing, in our hand or unseen.
            if one.asked.is_some_and(|a| a.1)
                && (!unsafe { hook::visible(object) } || unsafe { hook::is_held_or_door(object) })
            {
                crate::say(&format!("items: our player has {id} now, on them"));
                return false;
            }
            if one.since.elapsed() >= LONG {
                crate::say(&format!(
                    "items: our player did not get {id}: it lies there for them to take"
                ));
                one.over = true;
                return true;
            }
            let took = unsafe {
                hook::keep_from_us(one.handle, false);
                hook::take_it(object, me)
            };
            one.asked = Some((Instant::now(), took));
            if !took && !std::mem::replace(&mut one.said, true) {
                crate::say(&format!(
                    "items: our player can't get {id} now: {:?}, tried again",
                    unsafe { hook::may_take(object, me) }
                ));
            }
            true
        });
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
        // Scene data can arrive even when camera creation fails. Keep
        // showing props, but wait for normal play to register interactions.
        if crate::FILMED.load(std::sync::atomic::Ordering::Relaxed) {
            self.last_scene = Some(Instant::now());
        }
        let interact = self.last_scene.is_none_or(|at| at.elapsed() >= STILL);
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
                unsafe { mine.lying.follow(mine.handle, object, thing, interact) };
            }
        }
        for (id, handle) in
            hook::made_objects(|id| id & (crate::stage::STAGE | crate::GUNS) != crate::stage::STAGE)
        {
            let awaited = self.ordered.iter().position(|o| o.0 == id);
            if awaited.is_some_and(|at| {
                self.ordered.remove(at);
                theirs.iter().any(|t| t.id == id)
            }) {
                unsafe { hook::hold_still(handle) };
                self.copies.push(Copy::held(id, handle));
            } else {
                unsafe { hook::delete_object(handle) };
            }
        }
        // Real weapons, in place of what only looked like them.
        for (id, handle) in hook::made_guns(|n| n < crate::arms::OURS) {
            if id & ARMS != 0 {
                let id = id & !ARMS;
                let object = unsafe { hook::object(handle) };
                let copy = self
                    .copies
                    .iter_mut()
                    .find(|c| c.id == id && c.real.is_none() && !c.ours && c.wants.is_some());
                let thing = theirs.iter().find(|t| t.id == id && t.arm.is_some());
                let (Some(thing), Some(copy), false) = (thing, copy, object.is_null()) else {
                    unsafe { hook::delete_object(handle) };
                    continue;
                };
                unsafe {
                    hook::delete_object(copy.handle);
                    hook::keep_from_us(handle, true);
                    hook::hold_still(handle);
                    hook::move_object(object, thing.place, thing.turn);
                }
                copy.arm = copy.wants.take().map(|w| w.0);
                (copy.handle, copy.painted) = (handle, None);
                copy.lying = Lying::default();
                crate::say(&format!(
                    "things: the friend's gun {id} is a real one here, with {} parts",
                    thing.arm.map_or(0, |a| fitted(&a))
                ));
                continue;
            }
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
            // Until we hear that it is our turn.
            unsafe { hook::keep_from_us(handle, true) };
            crate::say(&format!(
                "things: the friend's weapon {id} is a real one here, can be picked up: {}",
                unsafe { hook::may_take(object, hook::person(self.me)) } != Take::Never
            ));
        }
        let mut gone = Vec::new();
        let mut inhand = Vec::new();
        self.took.retain(|id| theirs.iter().any(|t| t.id == *id));
        // Gone without our turn, the game took it away: it is made again.
        let turns: Vec<u32> = self.leases.iter().map(|l| l.id).collect();
        let near = |p: [f32; 3]| apart(p, self.here) < ARM;
        self.same.retain(|(id, handle)| {
            let Some(thing) = theirs.iter().find(|t| t.id == *id) else {
                return false;
            };
            let here = unsafe { !hook::object(*handle).is_null() };
            if thing.gun.is_none() && here {
                // The friend has theirs in hand: this one goes along.
                inhand.push((*id, *handle));
            } else if thing.gun.is_some() && !here && near(thing.place) && turns.contains(id) {
                gone.push((*id, thing.model, thing.place));
            }
            thing.gun.is_some() && here
        });
        for (id, model, place) in gone {
            unsafe { self.grab(id, model, place) };
        }
        for (id, handle) in inhand {
            unsafe {
                hook::keep_from_us(handle, true);
                hook::hold_still(handle);
            }
            self.copies.push(Copy::held(id, handle));
        }
        let mut taken = Vec::new();
        let here = self.here;
        self.ordered
            .retain(|o| o.1.elapsed() < LATE && theirs.iter().any(|t| t.id == o.0));
        self.copies.retain_mut(|copy| {
            let wanted = theirs.iter().find(|t| t.id == copy.id);
            let object = unsafe { hook::object(copy.handle) };
            match wanted {
                Some(thing) if object.is_null() && copy.real.is_some() => {
                    if apart(here, thing.place) < ARM && turns.contains(&copy.id) {
                        taken.push((copy.id, thing.model, thing.place));
                    }
                    false
                }
                Some(thing) if copy.real.is_some() => {
                    if thing.gun.is_none() {
                        // The friend has it in hand: this one goes along.
                        unsafe {
                            hook::keep_from_us(copy.handle, true);
                            hook::hold_still(copy.handle);
                        }
                        (copy.real, copy.asked) = (None, false);
                        copy.lying = Lying::default();
                        return true;
                    }
                    // Or it lies elsewhere.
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
                    // It looks different now, a full one is an empty one.
                    let looks = unsafe { hook::model(copy.handle) };
                    let other = looks != thing.model && copy.arm.is_none();
                    if looks != 0 && other && !self.refused.has(thing.model) {
                        unsafe { hook::delete_object(copy.handle) };
                        return false;
                    }
                    let theirs = thing.id & (crate::GUNS | crate::HOLDS) == crate::GUNS;
                    copy.gun = thing.arm.is_some() || theirs;
                    if let Some(arm) = thing.arm {
                        let again = |w: &(Gun, Instant)| w.0 != arm || w.1.elapsed() >= LATE;
                        // Also when the last one came off.
                        if (fitted(&arm) != 0 || thing.lit || copy.arm.is_some())
                            && copy.arm != Some(arm)
                            && copy.wants.as_ref().is_none_or(again)
                            && copy.id & (ARMS | crate::GUNS) == 0
                        {
                            copy.wants = Some((arm, Instant::now()));
                            if !unsafe { hook::order_gun(copy.id | ARMS, thing.place, &arm, false) }
                            {
                                crate::say(&format!("things: no weapon {:x} to show", arm.kind));
                            }
                        }
                        if thing.lit && copy.arm.is_some() {
                            unsafe { hook::hook_fire::light(copy.handle) };
                        }
                    }
                    // Again now and then: what it looks like may load late.
                    if copy.painted.is_none_or(|t| t.elapsed() >= PAINTS) {
                        copy.painted = Some(Instant::now());
                        unsafe {
                            if hook::tint(copy.handle) != thing.tint {
                                hook::set_tint(copy.handle, thing.tint);
                            }
                        }
                    }
                    unsafe { copy.lying.follow(copy.handle, object, thing, interact) };
                    let lies = copy.lying.at.is_some_and(|at| at.1.elapsed() >= STILL);
                    if let Some(gun) = thing.gun.filter(|_| {
                        interact
                            && lies
                            && !copy.asked
                            && copy.retry_item.is_none_or(|at| at.elapsed() >= STILL)
                    }) {
                        match unsafe { hook::order_item(copy.id, thing.place, &gun) } {
                            None => copy.retry_item = Some(Instant::now()),
                            Some(made) => {
                                copy.asked = true;
                                if !made {
                                    crate::say(&format!("things: no weapon {:x} here", gun.kind));
                                }
                            }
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
        for (id, model, place) in taken {
            unsafe { self.grab(id, model, place) };
        }
        unsafe {
            self.heed(theirs);
            self.pass(theirs);
        }
        // Bound bursts when a new interior or scene first appears. Pending
        // objects remain in the snapshot for the next frame.
        let mut budget = if crate::LOW_MEMORY.load(std::sync::atomic::Ordering::Relaxed) {
            1
        } else {
            4
        };
        for thing in theirs {
            if self.took.contains(&thing.id)
                || self.same.iter().any(|s| s.0 == thing.id)
                || self.copies.iter().any(|c| c.id == thing.id)
                || self.ordered.iter().any(|o| o.0 == thing.id)
                || self.refused.has(thing.model)
            {
                continue;
            }
            if let Some(here) = thing.gun.and_then(|_| unsafe { self.is_here(thing) }) {
                crate::say(&format!("items: the friend's {} is here too", thing.id));
                // Until we hear that it is our turn.
                unsafe { hook::keep_from_us(here, true) };
                self.same.push((thing.id, here));
                continue;
            }
            if budget == 0 {
                continue;
            }
            budget -= 1;
            // Before it is made: if the game stops there, the log tells. Of what
            // people of the street have on them only once for each model.
            let street = thing.id & (crate::GUNS | crate::HOLDS) == crate::GUNS | crate::HOLDS;
            let again = self.refused.knows(thing.model);
            if !again && (!street || !self.said.contains(&thing.model)) {
                if street {
                    self.said.push(thing.model);
                }
                let whose = if street { "somebody's" } else { "the friend's" };
                crate::say(&format!(
                    "things: {whose} {}, {:x}, is made here",
                    thing.id, thing.model
                ));
            }
            match unsafe { hook::order_object(thing) } {
                Ok(()) => {
                    self.refused.made("things", thing.model);
                    self.ordered.push((thing.id, Instant::now()));
                }
                Err(why) => self.refused.add("things", thing.model, why),
            }
        }
    }
}
