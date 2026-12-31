//! What a shot hits is where one sees it. The mod puts the host's people and
//! the friend into their pose only when they are drawn. The game places the
//! shapes that shots and bumps meet earlier in the frame, from the same bones,
//! and there they still stood as this game would have them: upright with
//! whoever crouched, their arms down with whoever aimed.
//!
//! While the game places the shapes of one of them, the bones are as they were
//! last seen. Then they are the game's own again.

use super::*;
use crate::skeleton::{Bone, Skeleton, same};
use std::collections::HashMap;

/// `fn(shapes of one body, skeleton)`: puts each shape where its bone is.
pub(super) const SHAPES: usize = 0x10_3C40;
pub(super) const SHAPES_BEGIN: usize = 6;
pub(super) static OWN_SHAPES: AtomicUsize = AtomicUsize::new(0);

/// How each skeleton was drawn last, and when.
type Drawn = HashMap<usize, (Arc<Vec<Bone>>, u64)>;
static DRAWN_AS: Mutex<Option<Drawn>> = Mutex::new(None);
/// Whoever is not drawn for so many thousandths of a second is not seen.
const FRESH: u64 = 200;
/// More skeletons than this are not in sight at once.
const MOST: usize = 256;

/// Bodies whose shapes went where they are seen, those that stood so already,
/// and those with other bones.
static COUNTS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// A person's skeleton was drawn like this, or as the game has it. Any thread.
pub fn drawn_as(skeleton: usize, pose: Option<&[Bone]>) {
    let pose = pose.map(|p| (Arc::new(p.to_vec()), clock()));
    let mut all = DRAWN_AS.lock().unwrap_or_else(PoisonError::into_inner);
    let all = all.get_or_insert_default();
    match pose {
        Some(pose) => {
            if all.len() >= MOST {
                all.retain(|_, one| pose.1.saturating_sub(one.1) < FRESH);
            }
            all.insert(skeleton, pose);
        }
        None => {
            all.remove(&skeleton);
        }
    }
}

/// In place of `SHAPES`, on whichever thread moves the body.
pub(super) unsafe extern "system" fn shapes(of: *mut u8, skeleton: *mut u8) {
    type Own = unsafe extern "system" fn(*mut u8, *mut u8);
    let own = || {
        let own = OWN_SHAPES.load(Ordering::Acquire);
        // SAFETY: what stood there before, with what it was given.
        unsafe { std::mem::transmute::<usize, Own>(own)(of, skeleton) }
    };
    // Nothing of the game's runs while it is locked.
    let seen = DRAWN_AS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|all| all.get(&(skeleton as usize)))
        .filter(|one| clock().saturating_sub(one.1) < FRESH)
        .map(|one| one.0.clone());
    let Some(seen) = seen else {
        return own();
    };
    let count = |at: usize| COUNTS[at].fetch_add(1, Ordering::Relaxed);
    // SAFETY: the game reads this skeleton right now.
    let bones = unsafe { Skeleton::read(skeleton) }.filter(|s| s.n == seen.len());
    let Some(bones) = bones else {
        count(2);
        return own();
    };
    let before = unsafe { bones.pose() };
    if same(&before, &seen) {
        count(1);
        return own();
    }
    unsafe { bones.write(&seen) };
    own();
    unsafe { bones.write(&before) };
    count(0);
}

/// For the log, once in a while.
pub fn shapes_line() -> Option<String> {
    let [placed, stood, other] = [0, 1, 2].map(|i| COUNTS[i].swap(0, Ordering::Relaxed));
    (placed + stood + other > 0).then(|| {
        format!(
            "hit shapes: placed {placed} times as somebody is seen, {stood} times they stood so already, {other} times the bones were others"
        )
    })
}
