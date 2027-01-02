//! The game's skeleton as `0x34470` reads it (build 1794606036).
//!
//! A bone is 48 bytes: rotation quaternion, position, scale. The buffer holds
//! `n` bones relative to their parent, the root, `n` bones in body space and
//! then a table of signed 16-bit slots, one per bone, -1 for a bone without
//! its own matrix. Only the body-space bones are copied for the picture.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

pub const BONE: usize = 48;
const FLOATS: usize = BONE / 4;

pub type Bone = [f32; FLOATS];
/// Where a bone has its size along each of its ways.
pub const SIZE: std::ops::Range<usize> = 8..11;

/// The game has room for this many, the body among them.
pub const MOST_PIECES: usize = 48;

/// A piece of clothing or hair with bones of its own: which one it is, the same
/// number in both games, and how many bones it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: u32,
    pub bones: u16,
}

/// What stays the same about a skeleton while they wear the same.
#[derive(Default)]
pub struct Layout {
    /// The parent of every bone, -1 where unknown.
    pub parents: Vec<i16>,
    /// What clothes and hair add, in the order of the bones.
    pub pieces: Vec<Piece>,
    /// For each bone they add: the body's bone it goes with, -1 where unknown.
    pub follows: Vec<i16>,
    /// Every bone while the body stands at rest, where known.
    pub rests: Vec<Option<Rest>>,
    /// The names of the body's own bones, empty where unknown.
    pub names: Vec<u32>,
}

/// Which bone of one body is which of another. The bodies of men and of women
/// do not have the same number of bones, but the same names for most.
pub struct Likeness {
    /// How many bones the other body has.
    from: usize,
    /// For each bone of the one: which it is there.
    to: Vec<Option<usize>>,
}

impl Likeness {
    /// How many of the bones both have, of how many.
    pub fn count(&self) -> (usize, usize) {
        (self.to.iter().flatten().count(), self.to.len())
    }
}

/// How `own` gets the pose of `from`. The face and the hair stay its own, or one
/// would have the face of the other: what hangs on the head is left out.
/// `None` when too little is known of them.
pub fn likeness(own: &Layout, from: &Layout) -> Option<Likeness> {
    /// Hands and feet, arms and legs, the spine and the neck are more than this.
    const ENOUGH: usize = 40;
    let head = own.names.iter().position(|n| *n == HEAD)?;
    let mut known = HashMap::with_capacity(from.names.len());
    for (bone, name) in from.names.iter().enumerate().filter(|b| *b.1 != 0) {
        known.entry(*name).or_insert(bone);
    }
    let to: Vec<_> = (own.names.iter().enumerate())
        .map(|(bone, name)| {
            let in_face = above(bone, &own.parents, |up| up == head).is_some();
            known.get(name).copied().filter(|_| !in_face)
        })
        .collect();
    let like = Likeness {
        from: from.names.len(),
        to,
    };
    (like.to[head].is_some() && like.count().0 >= ENOUGH).then_some(like)
}

/// The name of that bone, as the game's files have it: `skel_head`.
const HEAD: u32 = 0x34C5_3E77;

/// How a bone is turned and where it is while the body stands at rest.
pub type Rest = ([f32; 4], [f32; 3]);

#[derive(Clone, Copy)]
pub struct Skeleton {
    at: *const u8,
    body: *mut Bone,
    slots: *const i16,
    /// Bones with their own matrix.
    pub n: usize,
    /// Bones of the person without the ones clothes add.
    pub base_bones: usize,
    pub bones: usize,
    /// The entity's matrix.
    pub parent: *const u8,
    /// Parent of each of the body's bones, then of each one clothes add.
    base_parents: *const i16,
    more_parents: *const i16,
}

fn plausible(p: usize, align: usize) -> bool {
    p > 0x1_0000 && p < 0x7FFF_FFFF_0000 && p.is_multiple_of(align)
}

impl Skeleton {
    /// # Safety
    /// `at` is null or one of the game's skeletons, alive for the call.
    pub unsafe fn read(at: *const u8) -> Option<Self> {
        if !plausible(at as usize, 8) {
            return None;
        }
        unsafe {
            let base = at.cast::<*mut u8>().read();
            let parent = at.add(8).cast::<*const u8>().read();
            let base_bones = at.add(0x1D0).cast::<i32>().read();
            let bones = at.add(0x1D4).cast::<i32>().read();
            let n = at.add(0x1D8).cast::<i32>().read();
            let sane = plausible(base as usize, 16)
                && plausible(parent as usize, 16)
                && (1..=4096).contains(&bones)
                && (1..=bones).contains(&base_bones)
                && (1..=bones).contains(&n);
            if !sane {
                return None;
            }
            let n = n as usize;
            Some(Self {
                at,
                body: base.add((n + 1) * BONE).cast(),
                slots: base.add((2 * n + 1) * BONE).cast(),
                n,
                base_bones: base_bones as usize,
                bones: bones as usize,
                parent,
                base_parents: match at.add(0x18).cast::<*const u8>().read() {
                    data if plausible(data as usize, 8) => {
                        data.add(0x40).cast::<*const i16>().read()
                    }
                    _ => std::ptr::null(),
                },
                more_parents: at.add(0x198).cast::<*const i16>().read(),
            })
        }
    }

    /// # Safety
    /// The skeleton is still alive.
    pub unsafe fn pose(&self) -> Vec<Bone> {
        unsafe { std::slice::from_raw_parts(self.body, self.n) }.to_vec()
    }

    /// # Safety
    /// The skeleton is still alive and `pose` has `n` bones.
    pub unsafe fn write(&self, pose: &[Bone]) {
        assert_eq!(pose.len(), self.n);
        unsafe { std::ptr::copy_nonoverlapping(pose.as_ptr(), self.body, self.n) }
    }

    /// # Safety
    /// The skeleton is still alive.
    pub unsafe fn slots(&self) -> Vec<i16> {
        unsafe { std::slice::from_raw_parts(self.slots, self.bones) }.to_vec()
    }
}

impl Skeleton {
    /// The parent of every bone as `0x4DA5A50` finds it, -1 where unknown.
    ///
    /// # Safety
    /// The skeleton is still alive.
    pub unsafe fn parents(&self) -> Vec<i16> {
        let mut out = vec![-1; self.bones];
        let (base, more) = out.split_at_mut(self.base_bones);
        for (from, to) in [(self.base_parents, base), (self.more_parents, more)] {
            if !to.is_empty() && plausible(from as usize, 2) {
                to.copy_from_slice(unsafe { std::slice::from_raw_parts(from, to.len()) });
            }
        }
        out
    }
}

/// How a piece's file is laid out: its bones, 0x50 bytes each, with the name of
/// the bone, the name of the one it is sewn to and the one above in the piece.
const PIECES: usize = 0x18;
const PIECE_COUNT: usize = 0x14;
/// Made by the game from what each piece is and what it hangs on.
const SEWN_FROM: usize = 0x1C8;
const FILE_BONES: usize = 0x28;
const FILE_RESTS: usize = 0x30;
const FILE_COUNT: usize = 0x6C;
const FILE_BONE: usize = 0x50;
const NAME: usize = 0x1C;
const SEWN_TO: usize = 0x2C;
const ABOVE: usize = 0x46;
const MORE_RESTS: usize = 0x1A0;
/// Bytes of a matrix from the body to a bone at rest.
const REST: usize = 64;

/// A bone as the game's files have it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sewn {
    pub name: u32,
    /// The name of the bone it is sewn to, 0 for none.
    pub to: u32,
    /// Where it is while the body stands at rest.
    pub place: Option<[f32; 3]>,
}

/// Which skeleton it was, to be known again without reading it all.
#[derive(PartialEq)]
struct Key {
    pieces: [usize; MOST_PIECES],
    from: u64,
    more: usize,
    bones: [usize; 2],
}

type Known = Option<HashMap<usize, (Key, Arc<Layout>)>>;
static KNOWN: Mutex<Known> = Mutex::new(None);
/// Far more than there are people around.
const MOST_KNOWN: usize = 512;

impl Skeleton {
    /// The body's file and those of the clothes, `None` if they do not make up
    /// this skeleton.
    unsafe fn files(&self) -> Option<Vec<(*const u8, usize)>> {
        let count = unsafe { self.at.add(PIECE_COUNT).cast::<i32>().read() };
        let count = usize::try_from(count).ok()?;
        if !(1..=MOST_PIECES).contains(&count) {
            return None;
        }
        let files: Vec<_> = (0..count)
            .map(|i| {
                let file = unsafe { self.at.add(PIECES + i * 8).cast::<*const u8>().read() };
                plausible(file as usize, 8).then(|| {
                    let bones = unsafe { file.add(FILE_COUNT).cast::<u16>().read() };
                    (file, usize::from(bones))
                })
            })
            .collect::<Option<_>>()?;
        let all: usize = files.iter().map(|f| f.1).sum();
        (files[0].1 == self.base_bones && all == self.bones).then_some(files)
    }

    /// # Safety
    /// The skeleton is still alive.
    pub unsafe fn layout(&self) -> Arc<Layout> {
        let files = unsafe { self.files() };
        let Some(files) = files else {
            let parents = unsafe { self.parents() };
            let follows = follows(&[], &[], &parents, self.base_bones);
            return Arc::new(Layout {
                parents,
                pieces: Vec::new(),
                follows,
                rests: Vec::new(),
                names: Vec::new(),
            });
        };
        let mut key = Key {
            pieces: [0; MOST_PIECES],
            from: unsafe { self.at.add(SEWN_FROM).cast::<u64>().read() },
            more: self.more_parents as usize,
            bones: [self.base_bones, self.bones],
        };
        for (to, file) in key.pieces.iter_mut().zip(&files) {
            *to = file.0 as usize;
        }
        let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
        let known = known.get_or_insert_default();
        if let Some((_, layout)) = known.get(&(self.at as usize)).filter(|k| k.0 == key) {
            return layout.clone();
        }
        let layout = Arc::new(unsafe { self.read_layout(&files) });
        if known.len() >= MOST_KNOWN {
            known.clear();
        }
        known.insert(self.at as usize, (key, layout.clone()));
        layout
    }

    unsafe fn read_layout(&self, files: &[(*const u8, usize)]) -> Layout {
        let parents = unsafe { self.parents() };
        let mut bones = Vec::with_capacity(self.bones);
        let mut pieces = Vec::new();
        let mut turns = Vec::with_capacity(self.bones);
        let more_rests = unsafe { self.at.add(MORE_RESTS).cast::<*const u8>().read() };
        for (i, (file, count)) in files.iter().enumerate() {
            let (own, rests) = unsafe {
                (
                    file.add(FILE_BONES).cast::<*const u8>().read(),
                    file.add(FILE_RESTS).cast::<*const u8>().read(),
                )
            };
            let readable = plausible(own as usize, 8);
            let mut kind = 0x811C_9DC5u32;
            for bone in 0..*count {
                let (all, at) = match i {
                    0 => (rests, bone),
                    _ => (more_rests, bones.len() - self.base_bones),
                };
                let rest = plausible(all as usize, 16)
                    .then(|| unsafe { all.add(at * REST).cast::<[[f32; 4]; 4]>().read() });
                let place = rest.and_then(rest_place);
                turns.push(rest.and_then(rest_turn).zip(place));
                let mut sewn = Sewn {
                    place,
                    ..Sewn::default()
                };
                if readable {
                    let at = unsafe { own.add(bone * FILE_BONE) };
                    let above = unsafe {
                        sewn.name = at.add(NAME).cast::<u32>().read();
                        sewn.to = at.add(SEWN_TO).cast::<u32>().read();
                        at.add(ABOVE).cast::<u16>().read()
                    };
                    for word in [sewn.name, sewn.to, above.into()] {
                        kind = (kind ^ word).wrapping_mul(0x0100_0193);
                    }
                }
                bones.push(sewn);
            }
            if i > 0 && *count > 0 {
                pieces.push(Piece {
                    kind,
                    bones: *count as u16,
                });
            }
        }
        let (body, more) = bones.split_at(self.base_bones);
        let follows = follows(body, more, &parents, self.base_bones);
        let names = body.iter().map(|b| b.name).collect();
        Layout {
            parents,
            pieces,
            follows,
            rests: turns,
            names,
        }
    }
}

/// Where a bone is at rest, from the matrix that leads from the body to it.
fn rest_place(m: [[f32; 4]; 4]) -> Option<[f32; 3]> {
    let place = [0, 1, 2].map(|i| -(0..3).map(|k| m[i][k] * m[3][k]).sum::<f32>());
    place.iter().all(|v| v.abs() < 100.0).then_some(place)
}

/// How a bone is turned at rest, from the same matrix.
pub fn rest_turn(m: [[f32; 4]; 4]) -> Option<[f32; 4]> {
    let mut to = [[0.0f32; 3]; 3];
    for k in 0..3 {
        let long = (0..3).map(|i| m[i][k] * m[i][k]).sum::<f32>().sqrt();
        if !(0.01..100.0).contains(&long) {
            return None;
        }
        (0..3).for_each(|i| to[i][k] = m[i][k] / long);
    }
    // The largest part first, so that nothing is divided by almost nothing.
    let [x, y, z] = [to[0][0], to[1][1], to[2][2]];
    let four = [
        1.0 + x - y - z,
        1.0 - x + y - z,
        1.0 - x - y + z,
        1.0 + x + y + z,
    ];
    let most = (0..4).max_by(|a, b| four[*a].total_cmp(&four[*b]))?;
    let (sum, less) = (
        |a: usize, b: usize| to[a][b] + to[b][a],
        |a: usize, b: usize| to[a][b] - to[b][a],
    );
    let turn = match most {
        0 => [four[0], sum(0, 1), sum(0, 2), less(2, 1)],
        1 => [sum(0, 1), four[1], sum(1, 2), less(0, 2)],
        2 => [sum(0, 2), sum(1, 2), four[2], less(1, 0)],
        _ => [less(2, 1), less(0, 2), less(1, 0), four[3]],
    };
    let long = turn.iter().map(|v| v * v).sum::<f32>().sqrt();
    (long.is_finite() && long > 0.1).then(|| turn.map(|v| v / long))
}

/// As far as this from the nearest bone, a bone of the body is not the one a
/// shirt lies on, in metres.
const ELSEWHERE: f32 = 0.2;

/// For each of the bones that clothes add: the body's bone it goes with. That
/// is the one it is sewn to. The game leaves many of them at the hips or the
/// root and moves them with its cloth simulation. Those go with the body's bone
/// they lie on.
pub fn follows(body: &[Sewn], more: &[Sewn], parents: &[i16], base_bones: usize) -> Vec<i16> {
    let added = parents.len().saturating_sub(base_bones);
    let mut named = HashMap::new();
    for (i, bone) in body.iter().chain(more).enumerate() {
        named.entry(bone.name).or_insert(i);
    }
    let up = |bone: usize| {
        parents
            .get(bone)
            .and_then(|p| usize::try_from(*p).ok())
            .filter(|p| *p != bone && *p < parents.len())
    };
    // Bones on the root without any of their own say where a hand is to go and
    // the like: nothing lies on those.
    let mut carries = vec![false; base_bones];
    for bone in 1..base_bones.min(parents.len()) {
        if let Some(above) = up(bone).filter(|a| *a < base_bones) {
            carries[above] = true;
        }
    }
    let lies_on: Vec<(usize, [f32; 3])> = body
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(i, _)| carries.get(*i) == Some(&true) || up(*i).is_some_and(|a| a > 0))
        .filter_map(|(i, b)| Some((i, b.place?)))
        .collect();
    (0..added)
        .map(|i| {
            let mut at = base_bones + i;
            let mut sewn_to = None;
            for _ in 0..=added {
                let to = more.get(at - base_bones).map_or(0, |b| b.to);
                let to = Some(to)
                    .filter(|t| *t != 0)
                    .and_then(|t| named.get(&t).copied())
                    .filter(|t| *t != at)
                    .or_else(|| up(at));
                match to {
                    Some(next) if next >= base_bones => at = next,
                    // The root is what the game writes for none.
                    found => {
                        sewn_to = found;
                        break;
                    }
                }
            }
            let place = more.get(i).and_then(|b| b.place);
            let near = place.and_then(|place| {
                lies_on
                    .iter()
                    .map(|(bone, at)| (*bone, apart(*at, place)))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
            });
            let far = |bone: usize| {
                let there = body.get(bone).and_then(|b| b.place);
                there.zip(place).map(|(a, b)| apart(a, b))
            };
            let on = match (sewn_to, near) {
                (Some(sewn), Some((bone, away)))
                    if sewn == 0 || far(sewn).is_none_or(|far| far > away + ELSEWHERE) =>
                {
                    Some(bone)
                }
                (None, Some((bone, _))) => Some(bone),
                (sewn, _) => sewn,
            };
            on.map_or(-1, |bone| bone as i16)
        })
        .collect()
}

/// Same bits, so that NaN padding does not make a pose differ from itself.
pub fn same(a: &[Bone], b: &[Bone]) -> bool {
    a.len() == b.len()
        && a.iter()
            .flatten()
            .zip(b.iter().flatten())
            .all(|(a, b)| a.to_bits() == b.to_bits())
}

/// A person's own body, as `transfer` needs it.
pub struct Body<'a> {
    pub pose: &'a [Bone],
    pub slots: &'a [i16],
    pub parents: &'a [i16],
    pub base_bones: usize,
    /// See `Layout`.
    pub pieces: &'a [Piece],
    pub follows: &'a [i16],
    /// Every bone at rest, empty where nobody asks about clothes.
    pub rests: &'a [Option<Rest>],
    /// The game has moved these clothes with the pose they are to be in.
    pub moved: bool,
}

/// A body as the game's clothes ask about it: how each bone stands to the one
/// right above it.
pub struct Stance {
    /// Of the body only, without the bones of clothes.
    pub above: Vec<i16>,
    pub joints: Vec<Option<Joint>>,
}

/// `pose` for the clothes of `own`.
pub fn stance(own: &Body, pose: &[Bone]) -> Stance {
    let rest = |bone: usize| own.rests.get(bone).copied().flatten();
    let up = |bone: usize| {
        let up = usize::try_from(*own.parents.get(bone)?).ok()?;
        (up != bone).then_some(up)
    };
    let mut at: Vec<Option<Bone>> = Vec::with_capacity(own.base_bones);
    let mut joints = Vec::with_capacity(own.base_bones);
    for bone in 0..own.base_bones {
        let above = up(bone).and_then(|up| Some((up, (*at.get(up)?)?)));
        // Bones without a matrix of their own are where they are at rest.
        let now = slot_of(own.slots, bone, pose.len())
            .map(|slot| pose[slot])
            .or_else(|| {
                let (up, new) = above?;
                Some(hung(&new, rest(bone)?, rest(up)?, &new))
            })
            .filter(|now| now[..7].iter().all(|v| v.is_finite()));
        joints.push(now.and_then(|now| match (up(bone), above) {
            (None, _) => Some(Joint {
                turn: rotation(&now),
                place: [now[4], now[5], now[6]],
            }),
            (_, Some((_, up))) => Some(seen_by(&up, &now)),
            _ => None,
        }));
        at.push(now);
    }
    Stance {
        above: own.parents[..own.base_bones].to_vec(),
        joints,
    }
}

/// How `bone` stands to `up`.
fn seen_by(up: &Bone, bone: &Bone) -> Joint {
    let undo = back(rotation(up));
    let away = [bone[4] - up[4], bone[5] - up[5], bone[6] - up[6], 0.0];
    let [x, y, z, _] = times(times(undo, away), back(undo));
    Joint {
        turn: times(undo, rotation(bone)),
        place: [x, y, z],
    }
}

/// Cloth that is this near to where it is at rest, in metres and as the part of
/// a turn, was not moved by the game.
const AT_REST: f32 = 0.002;
const UNTURNED: f32 = 0.999_98;

pub struct Transferred {
    pub pose: Vec<Bone>,
    /// Bones taken from the source.
    pub taken: usize,
    /// Those of them that clothes and hair add.
    pub worn: usize,
    /// Bones the source does not have, such as a hat's, moved along with the
    /// bone they hang on.
    pub along: usize,
    /// Those of them that the game's own cloth has moved.
    pub flown: usize,
    /// Bones that hang on nothing known and stayed.
    pub left: usize,
}

/// For each bone that `own` clothes add, the one of the same clothes over there.
/// The two games may have put them on in another order, and one of them may have
/// more on.
fn same_clothes(own: &[Piece], from: &[Piece]) -> Vec<Option<usize>> {
    let mut first = 0;
    let mut theirs: Vec<(Piece, usize, bool)> = from
        .iter()
        .map(|p| {
            let at = first;
            first += usize::from(p.bones);
            (*p, at, false)
        })
        .collect();
    let mut out = Vec::new();
    for piece in own {
        let found = theirs.iter_mut().find(|t| t.0 == *piece && !t.2);
        let at = found.map(|t| {
            t.2 = true;
            t.1
        });
        out.extend((0..usize::from(piece.bones)).map(|i| Some(at? + i)));
    }
    out
}

/// Where each bone of the clothes is in both skeletons of a person, `to` first.
unsafe fn worn_in_both(from: &Skeleton, to: &Skeleton) -> Vec<(usize, usize)> {
    let (own, theirs) = unsafe { (from.layout(), to.layout()) };
    let (own_slots, their_slots) = unsafe { (from.slots(), to.slots()) };
    let same = same_clothes(&theirs.pieces, &own.pieces).into_iter();
    same.enumerate()
        .filter_map(|(more, same)| {
            let to = slot_of(&their_slots, to.base_bones + more, to.n)?;
            Some((to, slot_of(&own_slots, from.base_bones + same?, from.n)?))
        })
        .collect()
}

/// Puts the clothes of a person in `pose` into the skeleton that is drawn. The
/// game's copy leaves out their bones that hang on nothing and that its own
/// cloth does not move: a shirt stayed upright on somebody who lies. Says how
/// many it had left out.
///
/// # Safety
/// Both are alive, and `drawn` is written by nobody else meanwhile.
pub unsafe fn dress(from: &Skeleton, pose: &[Bone], drawn: &Skeleton) -> usize {
    if pose.len() != from.n {
        return 0;
    }
    let mut left_out = 0;
    for (to, own) in unsafe { worn_in_both(from, drawn) } {
        let bone = unsafe { &mut *drawn.body.add(to) };
        if !same(&[*bone], &[pose[own]]) {
            *bone = pose[own];
            left_out += 1;
        }
    }
    left_out
}

/// The other way round: `pose` gets the clothes as they were drawn last. The
/// game moves them after everything else, so those of the new pose are not there
/// yet. The body has moved on since, and each goes along with its bone of it.
///
/// # Safety
/// Both are alive.
pub unsafe fn as_drawn(from: &Skeleton, pose: &mut [Bone], drawn: &Skeleton) {
    if pose.len() != from.n || from.base_bones != drawn.base_bones {
        return;
    }
    let (layout, theirs) = unsafe { (from.layout(), drawn.layout()) };
    let (slots, their_slots) = unsafe { (from.slots(), drawn.slots()) };
    let read = |at: usize| {
        let bone = unsafe { drawn.body.add(at).read() };
        bone.iter().all(|v| v.is_finite()).then_some(bone)
    };
    for (more, same) in same_clothes(&layout.pieces, &theirs.pieces)
        .into_iter()
        .enumerate()
    {
        let one = || {
            let own = slot_of(&slots, from.base_bones + more, from.n)?;
            let there = slot_of(&their_slots, drawn.base_bones + same?, drawn.n)?;
            let on = usize::try_from(*layout.follows.get(more)?).ok()?;
            // From the bone it goes with up to one that both have.
            let both = |bone: usize| {
                let new = slot_of(&slots, bone, from.n)?;
                Some((new, slot_of(&their_slots, bone, drawn.n)?))
            };
            let on = Some(on)
                .filter(|b| both(*b).is_some())
                .or_else(|| above(on, &layout.parents, |b| both(b).is_some()))?;
            let (new, old) = both(on)?;
            Some((own, carried(&read(there)?, &read(old)?, &pose[new])))
        };
        if let Some((own, bone)) = one() {
            pose[own] = bone;
        }
    }
}

/// `own` in the pose of `from`, `None` when the bodies do not match.
pub fn transfer(own: &Body, from: &Source) -> Option<Transferred> {
    transfer_with_limit(own, from, false, None)
}

pub fn render_pose(own: &Body, from: &Source) -> Option<Transferred> {
    transfer_with_limit(own, from, true, None)
}

/// The same when it is the pose of somebody else's body.
pub fn render_guise(own: &Body, from: &Source, like: &Likeness) -> Option<Transferred> {
    transfer_with_limit(own, from, true, Some(like))
}

fn transfer_with_limit(
    own: &Body,
    from: &Source,
    guard_cloth: bool,
    like: Option<&Likeness>,
) -> Option<Transferred> {
    let fits = match like {
        Some(like) => (like.to.len(), like.from) == (own.base_bones, from.base_bones),
        None => own.base_bones == from.base_bones,
    };
    if !fits {
        return None;
    }
    let slot = |slots: &[i16], bone: usize, len: usize| {
        slots
            .get(bone)
            .and_then(|&s| usize::try_from(s).ok())
            .filter(|&s| s < len)
    };
    let rests = rests_fit(own);
    if own.base_bones < own.slots.len() {
        RESTS[usize::from(rests)].fetch_add(1, Ordering::Relaxed);
    }
    // Where clothes would hang if they were stiff. This game's own cloth is no
    // measure: it moves with a body that is put somewhere else in every frame.
    let stiff = |bone: usize, up: usize, new: &Bone, size: &Bone| {
        let rest = |b: usize| own.rests.get(b).copied().flatten().filter(|_| rests);
        Some(hung(size, rest(bone)?, rest(up)?, new))
    };
    // Shirts and hair move by themselves: as they do over there, piece by piece
    // where both have the same on. Others hang on the body as they do here.
    let clothes = same_clothes(own.pieces, &from.pieces);
    let source = |bone: usize| {
        let there = match bone.checked_sub(own.base_bones) {
            None => match like {
                Some(like) => like.to[bone]?,
                None => bone,
            },
            Some(more) => from.base_bones + (*clothes.get(more)?)?,
        };
        slot(&from.slots, there, from.pose.len())
    };
    let far = |bone: usize, most: f32| {
        let extra = bone.checked_sub(own.base_bones)?;
        let up = usize::try_from(*own.follows.get(extra)?).ok()?;
        let (src, new) = (source(bone)?, source(up)?);
        let at = stiff(bone, up, &from.pose[new], &from.pose[src])?;
        let away = (4..7).map(|i| (at[i] - from.pose[src][i]).powi(2));
        Some(away.sum::<f32>() > most * most)
    };
    // A garment comes over whole or not at all: half of one is torn.
    let mut torn = vec![false; own.slots.len()];
    if guard_cloth && rests {
        let mut first = own.base_bones;
        for piece in own.pieces {
            let bones = first..(first + usize::from(piece.bones)).min(torn.len());
            let wrong = bones.clone().filter(|b| far(*b, LOOSE) == Some(true));
            if wrong.count() * 4 > bones.len() {
                torn[bones.clone()].fill(true);
            }
            first = bones.end.max(first);
        }
    }
    let flowing = if own.moved && rests {
        flowing(own)
    } else {
        Vec::new()
    };
    let mut flown = vec![false; own.slots.len()];
    let mut out = Transferred {
        pose: own.pose.to_vec(),
        taken: 0,
        worn: 0,
        along: 0,
        flown: 0,
        left: 0,
    };
    for (bone, &torn) in torn.iter().enumerate() {
        let Some(to) = slot(own.slots, bone, own.pose.len()) else {
            continue;
        };
        // Cloth physics can lag behind a moving torso. Compare against
        // the same garment carried with its local anchor before accepting it.
        let plausible = |src: &usize| {
            if !guard_cloth {
                return true;
            }
            let Some(extra) = bone.checked_sub(own.base_bones) else {
                return true;
            };
            if rests {
                return !torn;
            }
            let Some(up) = own
                .follows
                .get(extra)
                .and_then(|&x| usize::try_from(x).ok())
            else {
                return true;
            };
            let (Some(old), Some(new)) = (slot(own.slots, up, own.pose.len()), source(up)) else {
                return true;
            };
            let expected = carried(&own.pose[to], &own.pose[old], &from.pose[new]);
            (4..7)
                .map(|i| (expected[i] - from.pose[*src][i]).powi(2))
                .sum::<f32>()
                <= 0.45 * 0.45
        };
        if let Some(src) = source(bone).filter(plausible) {
            // The size of a bone stays the person's own, but cloth stretches.
            out.pose[to][..7].copy_from_slice(&from.pose[src][..7]);
            if bone >= own.base_bones {
                out.pose[to][SIZE].copy_from_slice(&from.pose[src][SIZE]);
            }
            out.taken += 1;
            out.worn += usize::from(bone >= own.base_bones);
            continue;
        }
        // The game has moved it with this very body: it stays as it is to the
        // bone above it.
        let over = || {
            let up = usize::try_from(*own.parents.get(bone)?).ok()?;
            let old = slot(own.slots, up, own.pose.len())?;
            let with = up >= own.base_bones && flown[up];
            let moved = flowing.get(bone) == Some(&true);
            if !with && !(moved && up < bone) {
                return None;
            }
            let new = match up < own.base_bones {
                true => from.pose[source(up)?],
                false => out.pose[old],
            };
            Some(carried(&own.pose[to], &own.pose[old], &new))
        };
        if bone >= own.base_bones
            && let Some(at) = over()
        {
            out.pose[to] = at;
            flown[bone] = true;
            out.along += 1;
            out.flown += 1;
            continue;
        }
        // From the bone it goes with up to the first one both bodies have.
        let mut anchor = None;
        let mut next = match bone.checked_sub(own.base_bones) {
            None => own.parents.get(bone),
            Some(more) => own.follows.get(more),
        };
        let mut at = bone;
        for _ in 0..own.parents.len() {
            let Some(up) = next.and_then(|&p| usize::try_from(p).ok()) else {
                break;
            };
            if up == at {
                break;
            }
            at = up;
            if let (Some(old), Some(new)) = (slot(own.slots, up, own.pose.len()), source(up)) {
                anchor = Some((old, new, up));
                break;
            }
            next = own.parents.get(up);
        }
        match anchor {
            Some((old, new, up)) => {
                let new = &from.pose[new];
                let hangs = (bone >= own.base_bones)
                    .then(|| stiff(bone, up, new, &own.pose[to]))
                    .flatten();
                out.pose[to] = hangs.unwrap_or_else(|| carried(&own.pose[to], &own.pose[old], new));
                out.along += 1;
            }
            None => out.left += 1,
        }
    }
    Some(out)
}

/// How often clothes could not and could be hung as at rest, for the log.
pub static RESTS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
/// Cloth that moves may be this far from where it would hang stiffly, in metres.
const LOOSE: f32 = 1.0;
/// Two bones of a body are as far apart as at rest, but for this.
const RIGID: f32 = 0.03;

/// Which bones of clothes the game's cloth has moved, in garments that are
/// where they belong.
fn flowing(own: &Body) -> Vec<bool> {
    let mut out = vec![false; own.slots.len()];
    let at = |bone: usize| slot_of(own.slots, bone, own.pose.len()).map(|s| &own.pose[s]);
    let rest = |bone: usize| own.rests.get(bone).copied().flatten();
    let mut first = own.base_bones;
    for piece in own.pieces {
        let bones = first..(first + usize::from(piece.bones)).min(out.len());
        first = bones.end.max(first);
        let (mut all, mut far) = (0, 0);
        for bone in bones.clone() {
            let one = || {
                let up = usize::try_from(*own.parents.get(bone)?).ok()?;
                let (now, rest_now) = (at(bone)?, rest(bone)?);
                let still = hung(now, rest_now, rest(up)?, at(up)?);
                let turned: f32 = (0..4).map(|i| still[i] * now[i]).sum();
                let away = apart([still[4], still[5], still[6]], [now[4], now[5], now[6]]);
                let moved = away > AT_REST || turned.abs() < UNTURNED;
                let on = usize::try_from(*own.follows.get(bone - own.base_bones)?).ok()?;
                let stiff = hung(now, rest_now, rest(on)?, at(on)?);
                let off = apart([stiff[4], stiff[5], stiff[6]], [now[4], now[5], now[6]]);
                Some((moved, off > LOOSE))
            };
            if let Some((moved, off)) = one() {
                out[bone] = moved && !off;
                all += usize::from(moved);
                far += usize::from(moved && off);
            }
        }
        if far * 4 > all {
            out[bones].fill(false);
        }
    }
    out
}

/// Whether the bones at rest are told the way the pose is: then most bones of
/// the body are where they were at rest, seen from the one above, however the
/// body stands.
fn rests_fit(own: &Body) -> bool {
    let slot = |bone: usize| {
        let at = usize::try_from(*own.slots.get(bone)?).ok()?;
        own.pose.get(at)
    };
    let (mut all, mut fit) = (0, 0);
    for bone in 2..own.base_bones {
        let one = || {
            let up = usize::try_from(*own.parents.get(bone)?)
                .ok()
                .filter(|u| *u > 0)?;
            let (rest, above) = ((*own.rests.get(bone)?)?, (*own.rests.get(up)?)?);
            let now = slot(bone)?;
            let hangs = hung(now, rest, above, slot(up)?);
            let away = (4..7).map(|i| (hangs[i] - now[i]).powi(2));
            let away: f32 = away.sum();
            Some(away < RIGID * RIGID)
        };
        if let Some(fits) = one() {
            all += 1;
            fit += usize::from(fits);
        }
    }
    all >= 10 && fit * 4 >= all * 3
}

/// A bone that at rest is at `rest`, hanging stiffly on one that at rest is at
/// `above` and now at `new`. Only its size is taken from `size`.
fn hung(size: &Bone, rest: Rest, above: Rest, new: &Bone) -> Bone {
    let turned = |q: [f32; 4], [x, y, z]: [f32; 3]| times(times(q, [x, y, z, 0.0]), back(q));
    let off = [0, 1, 2].map(|i| rest.1[i] - above.1[i]);
    let [x, y, z, _] = turned(back(above.0), off);
    let off = turned(rotation(new), [x, y, z]);
    let mut out = *size;
    out[..4].copy_from_slice(&times(rotation(new), times(back(above.0), rest.0)));
    for i in 0..3 {
        out[4 + i] = new[4 + i] + off[i];
    }
    out
}

/// How far a bone is turned against the one above it.
fn turned(pose: &[Bone], slots: &[i16], parents: &[i16], bone: usize) -> Option<[f32; 4]> {
    let at = |b: usize| pose.get(usize::try_from(*slots.get(b)?).ok()?);
    let up = usize::try_from(*parents.get(bone)?).ok()?;
    Some(times(back(rotation(at(up)?)), rotation(at(bone)?)))
}

/// Doors of a car that this game moves by itself right now.
#[derive(Default)]
pub struct Doors(Vec<(usize, [f32; 4], Option<Instant>)>);

impl Doors {
    /// A door that stood still so long is as the friend has it again.
    const STAYS: Duration = Duration::from_millis(2500);

    /// Puts the doors `bones`, and all that hangs on them, as `own` has them
    /// into `shown` for as long as they move here. Says how many.
    pub fn keep(
        &mut self,
        bones: &[usize],
        own: &[Bone],
        shown: &mut [Bone],
        slots: &[i16],
        parents: &[i16],
        now: Instant,
    ) -> usize {
        self.0.retain(|d| bones.contains(&d.0));
        let mut kept = vec![false; slots.len()];
        let mut many = 0;
        for &bone in bones {
            let Some(turn) = turned(own, slots, parents, bone) else {
                continue;
            };
            let Some(known) = self.0.iter_mut().find(|d| d.0 == bone) else {
                self.0.push((bone, turn, None));
                continue;
            };
            let alike: f32 = (0..4).map(|i| turn[i] * known.1[i]).sum();
            // About one degree.
            if alike.abs() < 0.99996 {
                (known.1, known.2) = (turn, Some(now));
            }
            if known.2.is_some_and(|t| now - t < Self::STAYS) && bone < kept.len() {
                kept[bone] = true;
                many += 1;
            }
        }
        if many == 0 {
            return 0;
        }
        for bone in 1..slots.len() {
            let Some(up) = parents.get(bone).and_then(|p| usize::try_from(*p).ok()) else {
                continue;
            };
            if up >= bone || !(kept[bone] || kept[up]) {
                continue;
            }
            kept[bone] = true;
            let slot = |b: usize| usize::try_from(slots[b]).ok().filter(|s| *s < own.len());
            if let (Some(at), Some(above)) = (slot(bone), slot(up))
                && at.max(above) < shown.len()
            {
                shown[at] = carried(&own[at], &own[above], &shown[above]);
            }
        }
        many
    }
}

/// All of a body, as it is seen from somewhere else: `place` and `turn` are
/// where it stands from there.
pub fn move_all(pose: &mut [Bone], place: [f32; 3], turn: [f32; 4]) {
    for bone in pose.iter_mut().filter(|b| b.iter().all(|v| v.is_finite())) {
        let (at, turned) = put_to((place, turn), [bone[4], bone[5], bone[6]], rotation(bone));
        bone[..4].copy_from_slice(&turned);
        bone[4..7].copy_from_slice(&at);
    }
}

/// `bone`, which hangs on `old`, after that one went to `new`.
fn carried(bone: &Bone, old: &Bone, new: &Bone) -> Bone {
    let turn = times(rotation(new), back(rotation(old)));
    let away = [bone[4] - old[4], bone[5] - old[5], bone[6] - old[6], 0.0];
    let moved = times(times(turn, away), back(turn));
    let mut out = *bone;
    out[..4].copy_from_slice(&times(turn, rotation(bone)));
    for i in 0..3 {
        out[4 + i] = new[4 + i] + moved[i];
    }
    out
}

fn rotation(b: &Bone) -> [f32; 4] {
    [b[0], b[1], b[2], b[3]]
}

pub(crate) fn back([x, y, z, w]: [f32; 4]) -> [f32; 4] {
    [-x, -y, -z, w]
}

/// The turn `b`, then `a`.
pub(crate) fn times([ax, ay, az, aw]: [f32; 4], [bx, by, bz, bw]: [f32; 4]) -> [f32; 4] {
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

/// The player's body, sent to the others.
#[derive(Clone)]
pub struct Source {
    pub pose: Vec<Bone>,
    pub slots: Vec<i16>,
    pub base_bones: usize,
    /// Whose bones come after those of the body.
    pub pieces: Vec<Piece>,
}

impl Source {
    /// Whether all bones after the body's belong to a known piece.
    pub fn complete(&self) -> bool {
        let worn: usize = self.pieces.iter().map(|p| usize::from(p.bones)).sum();
        self.pieces.len() < MOST_PIECES && self.base_bones + worn == self.slots.len()
    }
}

/// Metres between two places.
pub fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

/// A position in metres. The last lane of the game's vector holds two signed
/// 16-bit numbers of 32-metre squares for x and y.
pub fn metres(v: [f32; 4]) -> [f32; 3] {
    let cell = v[3].to_bits();
    [
        v[0] + f32::from(cell as i16) * 32.0,
        v[1] + f32::from((cell >> 16) as i16) * 32.0,
        v[2],
    ]
}

/// How a bone stands to the next one up that has a matrix of its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub turn: [f32; 4],
    pub place: [f32; 3],
}

fn slot_of(slots: &[i16], bone: usize, len: usize) -> Option<usize> {
    let slot = usize::try_from(*slots.get(bone)?).ok()?;
    (slot < len).then_some(slot)
}

/// The first bone upwards from `bone` that `known` says yes to.
fn above(bone: usize, parents: &[i16], known: impl Fn(usize) -> bool) -> Option<usize> {
    let mut up = bone;
    for _ in 0..parents.len() {
        let next = usize::try_from(*parents.get(up)?).ok()?;
        if next == up {
            return None;
        }
        up = next;
        if known(up) {
            return Some(up);
        }
    }
    None
}

/// The body's bones without those of clothes, each as it stands to the one
/// above. Little of that changes from moment to moment.
pub fn joints(body: &Body) -> Vec<Option<Joint>> {
    let at = |bone: usize| slot_of(body.slots, bone, body.pose.len()).map(|s| &body.pose[s]);
    (0..body.base_bones)
        .map(|bone| {
            let own = at(bone)?;
            let place = [own[4], own[5], own[6]];
            let up = above(bone, body.parents, |b| {
                b < body.base_bones && at(b).is_some()
            });
            let Some(up) = up.and_then(at) else {
                return Some(Joint {
                    turn: rotation(own),
                    place,
                });
            };
            let undo = back(rotation(up));
            let away = [place[0] - up[4], place[1] - up[5], place[2] - up[6], 0.0];
            let moved = times(times(undo, away), back(undo));
            Some(Joint {
                turn: times(undo, rotation(own)),
                place: [moved[0], moved[1], moved[2]],
            })
        })
        .collect()
}

/// How far the body goes on after each bone, in m: a turn of the hip moves far
/// more of it than one of a finger.
pub fn reach(joints: &[Option<Joint>], parents: &[i16]) -> Vec<f32> {
    let mut out = vec![0.0f32; joints.len()];
    for bone in 0..joints.len() {
        let (mut at, mut far) = (bone, 0.0f32);
        for _ in 0..joints.len() {
            let Some(joint) = joints[at] else { break };
            far += joint.place.iter().map(|v| v * v).sum::<f32>().sqrt();
            let up = above(at, parents, |b| b < joints.len() && joints[b].is_some());
            let Some(up) = up else { break };
            out[up] = out[up].max(far);
            at = up;
        }
    }
    out
}

/// The reverse of `joints`.
pub fn assembled(joints: &[Option<Joint>], parents: &[i16]) -> Source {
    let mut done: Vec<Option<Bone>> = vec![None; joints.len()];
    let mut way = Vec::new();
    for bone in 0..joints.len() {
        let mut next = Some(bone).filter(|b| joints[*b].is_some());
        while let Some(b) = next.filter(|b| done[*b].is_none() && way.len() <= joints.len()) {
            way.push(b);
            next = above(b, parents, |up| up < joints.len() && joints[up].is_some());
        }
        while let Some(b) = way.pop() {
            let Some(joint) = joints[b] else { continue };
            let up = above(b, parents, |up| up < joints.len() && joints[up].is_some())
                .and_then(|up| done[up]);
            let mut out: Bone = [0.0; FLOATS];
            out[8..].fill(1.0);
            let (turn, place) = match up {
                Some(up) => {
                    let turn = rotation(&up);
                    let [x, y, z] = joint.place;
                    let moved = times(times(turn, [x, y, z, 0.0]), back(turn));
                    let place = [up[4] + moved[0], up[5] + moved[1], up[6] + moved[2]];
                    (times(turn, joint.turn), place)
                }
                None => (joint.turn, joint.place),
            };
            out[..4].copy_from_slice(&turn);
            out[4..7].copy_from_slice(&place);
            done[b] = Some(out);
        }
    }
    let mut pose = Vec::new();
    let slots = done
        .iter()
        .map(|bone| match bone {
            Some(bone) => {
                pose.push(*bone);
                (pose.len() - 1) as i16
            }
            None => -1,
        })
        .collect();
    Source {
        pose,
        slots,
        base_bones: joints.len(),
        pieces: Vec::new(),
    }
}

/// Where something that stands so to `whose` is.
pub fn put_to(
    whose: ([f32; 3], [f32; 4]),
    place: [f32; 3],
    turn: [f32; 4],
) -> ([f32; 3], [f32; 4]) {
    let [x, y, z] = place;
    let away = times(times(whose.1, [x, y, z, 0.0]), back(whose.1));
    let place = [0, 1, 2].map(|i| whose.0[i] + away[i]);
    (place, times(whose.1, turn))
}

/// The reverse of `put_to`.
pub fn seen_from(
    whose: ([f32; 3], [f32; 4]),
    place: [f32; 3],
    turn: [f32; 4],
) -> ([f32; 3], [f32; 4]) {
    let undo = back(whose.1);
    let [x, y, z] = [0, 1, 2].map(|i| place[i] - whose.0[i]);
    let away = times(times(undo, [x, y, z, 0.0]), whose.1);
    ([away[0], away[1], away[2]], times(undo, turn))
}
