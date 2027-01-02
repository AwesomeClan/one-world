//! The weapons somebody owns, with what is on them, and the bullets they have.

use super::*;

/// What a person owns, by the number of the person.
pub(super) const OWNED: usize = 0x50A_B0D0;
/// `(out, who, out, wish)`: they own one more.
pub(super) const OWN_ONE: usize = 0x192_D2A0;
/// `(who, which, why)`, as scripts take a weapon away.
pub(super) const TAKE_GUN: usize = 0x4A8_D3D0;
pub(super) const AMMO: usize = 0x4A8_4F50;
/// `(who, kind, how many, why)`
pub(super) const SET_AMMO: usize = 0x4A9_0910;
/// `fn(gun, which, what, list)`: adds what is fitted to a gun in one place.
pub(super) const PARTS_ON: usize = 0x109_1720;
pub(super) const PARTS_ON_BEGIN: usize = 6;
pub(super) static OWN_PARTS_ON: AtomicUsize = AtomicUsize::new(0);
/// In that list: how many, and how many fit in.
const PARTS_COUNT: usize = 0x38;
const PARTS_MOST: usize = 7;
/// From where to where the game keeps what its things can do.
const KNOWS_HOW: std::ops::Range<usize> = 0x5F4_1000..0x67E_2000;

static GONE: AtomicU32 = AtomicU32::new(0);

/// Fitted parts that were gone already when the game wanted to use them, since
/// the last time.
pub fn gone_parts() -> u32 {
    GONE.swap(0, Ordering::Relaxed)
}

/// In place of `PARTS_ON`. The game's other threads ask for these while a gun is
/// taken out of the world, and then use one that is gone: that ended the guest's
/// game on 1 January 2027 (0x46D06E2).
pub(super) unsafe extern "system" fn parts_on(
    gun: *const u8,
    which: u32,
    what: u32,
    list: *mut u8,
) {
    type Own = unsafe extern "system" fn(*const u8, u32, u32, *mut u8);
    unsafe {
        let own = OWN_PARTS_ON.load(Ordering::Acquire);
        std::mem::transmute::<usize, Own>(own)(gun, which, what, list);
        let count = list.add(PARTS_COUNT).cast::<i32>();
        let many = usize::try_from(count.read()).unwrap_or(0);
        if !(1..=PARTS_MOST).contains(&many) {
            return;
        }
        let parts = list.cast::<*const usize>();
        let base = BASE.load(Ordering::Acquire);
        let mut left = 0;
        for i in 0..many {
            let part = parts.add(i).read();
            if !part.is_null() && !KNOWS_HOW.contains(&part.read().wrapping_sub(base)) {
                continue;
            }
            parts.add(left).write(part);
            left += 1;
        }
        if left < many {
            GONE.fetch_add((many - left) as u32, Ordering::Relaxed);
            count.write(left as i32);
        }
    }
}

/// Says no when somebody can't own something.
const NOT_DONE: usize = 0xAB3_CD80;

const GIVEN: u32 = crate::props::name("given");
/// The names of the classes for a weapon and for a part of one.
const A_WEAPON: u32 = 0x4DD3_07D3;
const A_PART: u32 = 0x01AC_A70E;
/// Of a kind of weapon: it goes by number, like what is thrown.
const BY_NUMBER: u32 = 0xE1;
/// Of the same: bare hands and the like.
const NOTHING: u8 = 0x80;
const MOST_GROUPS: usize = 4096;
/// The most parts the game has on one.
pub const MOST_ON_IT: usize = 40;

/// One weapon as somebody owns it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arm {
    pub kind: u32,
    /// In order, so that two of them can be compared.
    pub parts: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Owned {
    /// As scripts have it.
    pub id: [u32; 4],
    pub arm: Arm,
    /// Has no parts and goes by number.
    pub thrown: bool,
}

unsafe fn is_a(thing: *const u8, class: u32) -> bool {
    type Is = unsafe extern "system" fn(*const u8, u32) -> u8;
    unsafe {
        let table = thing.cast::<*const Is>().read();
        !table.is_null() && table.read()(thing, class) != 0
    }
}

/// Weapons, and how many bullets there are of each kind. `None` for someone who
/// owns nothing yet.
///
/// # Safety
/// `person` is a person of this frame. See `set_clock`.
pub unsafe fn arms(person: *const u8) -> Option<(Vec<Owned>, Vec<u32>)> {
    type Of = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let _lock = ScriptLock::take();
        let owned = game::<Of>(OWNED)(person.add(0x9C).cast::<u32>().read());
        if owned.is_null() {
            return None;
        }
        let pointer = |of: *const u8, at: usize| of.add(at).cast::<*const u8>().read();
        let things = pointer(owned, 0x10);
        if things.is_null() {
            return None;
        }
        let groups = things.add(0x60).cast::<u32>().read() as usize;
        let first = pointer(things, 0x68);
        if first.is_null() || groups > MOST_GROUPS {
            return None;
        }
        let mut weapons: Vec<(*const u8, Owned)> = Vec::new();
        let mut parts = Vec::new();
        for at in 0..groups * 16 {
            let group = first.add(at / 16 * OWNED_GROUP);
            if group.add(at % 16).read() & NOTHING_HERE != 0 {
                continue;
            }
            let one = pointer(group, 16 + at % 16 * OWNED_SIZE + 0x10);
            if one.is_null() {
                continue;
            }
            if is_a(one, A_PART) {
                let what = pointer(one, 0x48);
                if !what.is_null() {
                    parts.push((one, what.add(0x20).cast::<u32>().read()));
                }
            } else if is_a(one, A_WEAPON) {
                let kind = pointer(one, 0x78);
                let sort = if kind.is_null() {
                    kind
                } else {
                    pointer(kind, 0x28)
                };
                let about = if sort.is_null() {
                    sort
                } else {
                    pointer(sort, 0x10)
                };
                if about.is_null() || about.add(0x351).read() & NOTHING != 0 {
                    continue;
                }
                let marks = kind.add(0x74).cast::<u32>();
                let mark = marks.add(BY_NUMBER as usize / 32).read();
                // Scripts have the halves the other way round.
                let [a, b] = one.add(0x20).cast::<[u64; 2]>().read();
                let id = [(a >> 32) as u32, a as u32, (b >> 32) as u32, b as u32];
                let arm = Arm {
                    kind: kind.add(0x20).cast::<u32>().read(),
                    parts: Vec::new(),
                };
                let thrown = mark >> (BY_NUMBER % 32) & 1 != 0;
                weapons.push((one, Owned { id, arm, thrown }));
            }
        }
        for (part, name) in parts {
            // On the weapon itself, or on a set of parts that is on it now.
            let mut on = pointer(part, 0x30);
            for _ in 0..2 {
                if on.is_null() {
                    break;
                }
                if let Some((_, w)) = weapons.iter_mut().find(|w| w.0 == on) {
                    w.arm.parts.push(name);
                    break;
                }
                if on.add(0x44).read() & 1 == 0 {
                    break;
                }
                on = pointer(on, 0x30);
            }
        }
        let mut weapons: Vec<Owned> = weapons.into_iter().map(|w| w.1).collect();
        for w in &mut weapons {
            w.arm.parts.sort_unstable();
            w.arm.parts.dedup();
            w.arm.parts.truncate(MOST_ON_IT);
        }
        let groups = owned.add(0x1C0).cast::<u32>().read() as usize;
        let first = pointer(owned, 0x1D0);
        let mut bullets = Vec::new();
        if !first.is_null() && groups <= MOST_GROUPS {
            for at in 0..groups * 16 {
                let group = first.add(at / 16 * 0x110);
                if group.add(at % 16).read() & NOTHING_HERE == 0 {
                    bullets.push(group.add(16 + at % 16 * 16).cast::<u32>().read());
                }
            }
        }
        bullets.sort_unstable();
        Some((weapons, bullets))
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn bullets([a, b]: Handle, kind: u32) -> u32 {
    let many = unsafe { call(AMMO, &mut [a, b, kind.into()]) } as i32;
    many.max(0) as u32
}

/// # Safety
/// See `set_clock`.
pub unsafe fn set_bullets([a, b]: Handle, kind: u32, many: u32) {
    let args = &mut [a, b, kind.into(), many.into(), GIVEN.into()];
    unsafe { call(SET_AMMO, args) };
}

/// # Safety
/// See `set_clock`.
pub unsafe fn take_gun([a, b]: Handle, which: [u32; 4]) {
    let why = crate::props::name("default");
    let at = &raw const which as u64;
    unsafe { call(TAKE_GUN, &mut [a, b, at, why.into()]) };
    std::hint::black_box(&which);
}

/// They own one more: just like the weapon that lies there, or one of this kind
/// as it is made. False if the game says no.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn own_gun(who: Handle, kind: u32, like: Option<Handle>, many: u32) -> bool {
    #[repr(C, align(16))]
    struct Wish([u32; 40]);
    #[repr(C, align(16))]
    struct Who(Handle);
    type Own = unsafe extern "system" fn(*mut u32, *const Who, *mut u32, *mut Wish);
    const NO_PLACE: u32 = 0xA121_2100;
    let mut wish = Wish([0; 40]);
    unsafe {
        if let Some(like) = like {
            let there = object(like);
            if there.is_null() {
                return false;
            }
            let there = there as u64;
            wish.0[0x50 / 4] = there as u32;
            wish.0[0x54 / 4] = (there >> 32) as u32;
        } else {
            wish.0[0x64 / 4] = kind;
        }
        // Not into the hand, just with them.
        (wish.0[0x28 / 4], wish.0[0x2C / 4]) = (1, 1);
        wish.0[0x70 / 4] = GIVEN;
        wish.0[0x74 / 4] = many;
        wish.0[0x78 / 4] = NO_PLACE;
        let _lock = ScriptLock::take();
        let not = (BASE.load(Ordering::Acquire) + NOT_DONE) as *const u32;
        let (mut done, mut whose) = (not.read(), 0);
        let who = Who(who);
        let whole = hook_catch::guarded(OWN_ONE, || {
            game::<Own>(OWN_ONE)(&mut done, &who, &mut whose, &mut wish);
        });
        whole && done != not.read()
    }
}
