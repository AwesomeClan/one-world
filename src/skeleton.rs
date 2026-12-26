//! The game's skeleton as `0x34470` reads it (build 1794606036).
//!
//! A bone is 48 bytes: rotation quaternion, position, scale. The buffer holds
//! `n` bones relative to their parent, the root, `n` bones in body space and
//! then a table of signed 16-bit slots, one per bone, -1 for a bone without
//! its own matrix. Only the body-space bones are copied for the picture.

pub const BONE: usize = 48;
const FLOATS: usize = BONE / 4;

pub type Bone = [f32; FLOATS];

#[derive(Clone, Copy)]
pub struct Skeleton {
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
}

pub struct Transferred {
    pub pose: Vec<Bone>,
    /// Bones taken from the source.
    pub taken: usize,
    /// Bones the source does not have, such as a hat's, moved along with the
    /// bone they hang on.
    pub along: usize,
    /// Bones that hang on nothing known and stayed.
    pub left: usize,
}

/// A number for the bones that clothes and hair add, by how many there are and
/// what each hangs on. The same clothes on the same body have the same one.
pub fn added(parents: &[i16], base_bones: usize) -> u32 {
    let more = parents.get(base_bones..).unwrap_or_default();
    more.iter().fold(0x811C_9DC5, |sum, parent| {
        (sum ^ u32::from(*parent as u16)).wrapping_mul(0x0100_0193)
    })
}

/// `own` in the pose of `from`, `None` when the bodies do not match.
pub fn transfer(own: &Body, from: &Source) -> Option<Transferred> {
    if own.base_bones != from.base_bones {
        return None;
    }
    let slot = |slots: &[i16], bone: usize, len: usize| {
        slots
            .get(bone)
            .and_then(|&s| usize::try_from(s).ok())
            .filter(|&s| s < len)
    };
    // Shirts and hair move by themselves: as they do over there, once both have
    // the same on. Until then they hang on the body as they do here.
    let dressed =
        own.slots.len() == from.slots.len() && added(own.parents, own.base_bones) == from.more;
    let source = |bone: usize| {
        (bone < own.base_bones || dressed)
            .then(|| slot(&from.slots, bone, from.pose.len()))
            .flatten()
    };
    let mut out = Transferred {
        pose: own.pose.to_vec(),
        taken: 0,
        along: 0,
        left: 0,
    };
    for bone in 0..own.slots.len() {
        let Some(to) = slot(own.slots, bone, own.pose.len()) else {
            continue;
        };
        if let Some(src) = source(bone) {
            // The size of a bone stays the person's own.
            out.pose[to][..7].copy_from_slice(&from.pose[src][..7]);
            out.taken += 1;
            continue;
        }
        // Up to the first bone both bodies have.
        let mut anchor = None;
        let mut up = bone;
        for _ in 0..own.parents.len() {
            let Some(p) = own.parents.get(up).and_then(|&p| usize::try_from(p).ok()) else {
                break;
            };
            if p == up {
                break;
            }
            up = p;
            if let (Some(old), Some(new)) = (slot(own.slots, up, own.pose.len()), source(up)) {
                anchor = Some((old, new));
                break;
            }
        }
        match anchor {
            Some((old, new)) => {
                out.pose[to] = carried(&own.pose[to], &own.pose[old], &from.pose[new]);
                out.along += 1;
            }
            None => out.left += 1,
        }
    }
    Some(out)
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
    /// Which bones clothes and hair add, see `added`.
    pub more: u32,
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
        more: 0,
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
