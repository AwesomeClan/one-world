//! The built DLL against the game's real code, without running the game: the
//! image is mapped but never started. Needs `POSE_TEST_IMAGE`, larp's image
//! of the game.

use one_world::battle::{Battle, Scene};
use one_world::broken::{Broke, Knocked, Moved, Worn};
use one_world::car::{Car, Lamps, Matrix, moved, place_of};
use one_world::crowd::{Held, Raw, RawCar, Seen};
use one_world::dented::Dent;
use one_world::doors::Order;
use one_world::fight::{self, Event, Hurt, MINE, Shot, YOURS};
use one_world::fight::{Blood, Front, Glass};
use one_world::garage::{Garage, Someone};
use one_world::hook::{JASON, LUCIA};
use one_world::lights::{Held as Stop, Light};
use one_world::link::Link;
use one_world::map::{self, Change};
use one_world::marks::Mark;
use one_world::props::SPOTS;
use one_world::skeleton::Source;
use one_world::street::Street;
use one_world::talk::{self, Talk};
use one_world::trains::Train;
use one_world::wire::{Actor, Clothes, Film, Player, Ride, Thing};
use one_world::world::{Weather, World};
use std::ffi::c_void;
use std::net::UdpSocket;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void;
    fn VirtualProtect(at: *const c_void, size: usize, protect: u32, old: *mut u32) -> i32;
}

fn load(path: &Path, flags: u32) -> *mut c_void {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), flags) };
    assert!(
        !module.is_null(),
        "{}: {}",
        path.display(),
        std::io::Error::last_os_error()
    );
    module
}

unsafe fn put<T>(at: *mut u8, offset: usize, value: T) {
    unsafe { at.add(offset).cast::<T>().write_unaligned(value) }
}

const N: usize = 4;
const BONES: usize = 5;
/// Bones of the body; the last two are clothes on bone 2 and 3.
const BASE: usize = 3;
/// Slots per bone; -1 = no matrix of its own.
const SLOTS: [i16; BONES] = [0, -1, 1, 2, 3];

/// One person as far as the test needs it, zeroed and 16-aligned.
struct Fake {
    entity: *mut u8,
    skeleton: *mut u8,
    person: *mut u8,
    bones: *mut u8,
}

fn zeroed(size: usize) -> *mut u8 {
    unsafe { std::alloc::alloc_zeroed(std::alloc::Layout::from_size_align(size, 16).unwrap()) }
}

impl Fake {
    fn new(index: u32, x: f32) -> Self {
        Self::at(zeroed(0x200), index, x)
    }
    fn at(entity: *mut u8, index: u32, x: f32) -> Self {
        let f = Fake {
            entity,
            skeleton: zeroed(0x200),
            person: zeroed(0x200),
            bones: zeroed(0x1000),
        };
        let (drawable, info) = (zeroed(0x600), zeroed(0x200));
        unsafe {
            put(f.entity, 0x30, 3u8);
            put(f.entity, 0x9C, 0x6_0000u32 | index);
            put(f.entity, 0x70, [x, 0.0, 0.0, 0.0f32]);
            put(f.skeleton, 0, f.bones);
            put(f.skeleton, 8, f.entity.add(0x40));
            put(f.skeleton, 0x1D0, BASE as i32);
            put(f.skeleton, 0x1D4, BONES as i32);
            put(f.skeleton, 0x1D8, N as i32);
            put(f.bones, (2 * N + 1) * 48, SLOTS);
            let (data, parents) = (zeroed(0x80), zeroed(0x40));
            put(parents, 0, [-1i16, 0, 1]);
            put(parents, 0x20, [2i16, 3]);
            put(data, 0x40, parents);
            put(f.skeleton, 0x18, data);
            put(f.skeleton, 0x198, parents.add(0x20));
            put(info, 0x1A0, f.skeleton);
            put(drawable, 0x100, info);
            put(f.person, 0x170, drawable);
            put(f.person, 0x1B8, 2u8);
        }
        f.set(index as f32);
        f
    }
    fn set(&self, seed: f32) {
        for i in 0..N {
            let k = seed * 10.0 + i as f32;
            let bone = [
                0.5f32,
                0.5,
                0.5,
                0.5,
                k,
                k + 0.25,
                k + 0.5,
                0.0,
                1.0,
                1.0,
                1.0,
                1.0,
            ];
            unsafe { put(self.bones, (N + 1 + i) * 48, bone) };
        }
    }
    fn get(&self) -> [[f32; 12]; N] {
        unsafe { self.bones.add((N + 1) * 48).cast::<[[f32; 12]; N]>().read() }
    }
}

/// Every call of the game's place function: x, y, z, heading, and the rest.
static PLACED: Mutex<Vec<([f32; 4], [u32; 3])>> = Mutex::new(Vec::new());

/// In place of the game's own, which needs a running game.
extern "system" fn place(e: *mut u8, x: f32, y: f32, z: f32, flags: u32, a: u8, b: u8, h: f32) {
    PLACED
        .lock()
        .unwrap()
        .push(([x, y, z, h], [flags, a.into(), b.into()]));
    stand(e, [x, y, z], h);
}

fn stand(entity: *mut u8, [x, y, z]: [f32; 3], h: f32) {
    unsafe {
        put(entity, 0x40, [h.cos(), h.sin(), 0.0, 0.0f32]);
        put(entity, 0x50, [-h.sin(), h.cos(), 0.0, 0.0f32]);
        put(entity, 0x70, [x, y, z, 0.0f32]);
    }
}

fn near(a: f32, b: f32, by: f32) -> bool {
    (a - b).abs() < by
}

/// Who is played, the other one's body (0 = not in the world) and the clock.
static PLAYED: AtomicU32 = AtomicU32::new(JASON);
static BODY: AtomicUsize = AtomicUsize::new(0);
static HIDDEN_BODY: AtomicUsize = AtomicUsize::new(0);
static DEFINITION: AtomicUsize = AtomicUsize::new(0);
static ASKED: AtomicU32 = AtomicU32::new(0);
static CLOCK: AtomicU32 = AtomicU32::new(0);
static TELEPORT: AtomicU32 = AtomicU32::new(0);
static SWITCHES: Mutex<Vec<(u32, [u8; 3], usize)>> = Mutex::new(Vec::new());
static NEWS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
/// Script function, handle and on or off.
static PROTECTED: Mutex<Vec<(u8, u64, u64)>> = Mutex::new(Vec::new());

extern "system" fn played(player: u8) -> u32 {
    assert_eq!(player, 0);
    PLAYED.load(SeqCst)
}
extern "system" fn definition(name: u32) -> usize {
    ASKED.store(name, SeqCst);
    DEFINITION.load(SeqCst)
}
extern "system" fn person_of(body: usize) -> usize {
    assert_eq!(body, 0x77);
    BODY.load(SeqCst)
}
extern "system" fn bring(character: usize, how: u8) {
    assert_eq!(
        (unsafe { ((character + 0x38) as *const usize).read() }, how),
        (0x77, 1)
    );
    BODY.store(HIDDEN_BODY.load(SeqCst), SeqCst);
}
extern "system" fn switcher() -> usize {
    0x12_3456
}
extern "system" fn news(event: *mut u32, name: u32) {
    unsafe { event.write(name) }
}
extern "system" fn post(_: usize, event: *const u32, _: u32) {
    NEWS.lock().unwrap().push(unsafe { event.read() });
}
extern "system" fn switch(at: usize, name: u32, a: u8, b: u8, c: u8, task: usize) {
    assert_eq!(at, 0x12_3456);
    SWITCHES.lock().unwrap().push((name, [a, b, c], task));
    PLAYED.store(name, SeqCst);
}
/// Those that have no handle yet, and how many were made anew.
static NAMELESS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
const NAME_KIND: u32 = 0x4E41;
extern "system" fn extra(list: u64, kind: u32) -> *const u64 {
    static HAS: [u64; 2] = [0, 1];
    if kind != NAME_KIND {
        return script_part(list as usize, kind) as *const u64;
    }
    match NAMELESS.lock().unwrap().contains(&(list - 0x10)) {
        true => std::ptr::null(),
        false => HAS.as_ptr(),
    }
}
extern "system" fn handle(person: u64, out: *mut [u64; 2], how: u32) {
    assert_eq!(how, 2);
    unsafe { out.write([person, 1]) }
}
extern "system" fn invincible(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    PROTECTED.lock().unwrap().push((0, args[0], args[2]));
}
extern "system" fn calm(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    PROTECTED.lock().unwrap().push((1, args[0], args[2]));
}
/// What they were told to do: 0 nothing, 1 stand still, 2 their own life.
static TOLD: Mutex<Vec<(u8, u64)>> = Mutex::new(Vec::new());
extern "system" fn clear(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    TOLD.lock().unwrap().push((0, args[0]));
}
extern "system" fn stand_still(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    assert_eq!(args[2] as i32, -1);
    TOLD.lock().unwrap().push((1, args[0]));
}
extern "system" fn own_life(call: *const *const u64) {
    TOLD.lock().unwrap().push((2, unsafe { (*call).read() }));
}
extern "system" fn set_clock(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    CLOCK.store((args[0] * 3600 + args[1] * 60 + args[2]) as u32, SeqCst);
}
/// The car the player is on the way into.
static ENTERS: Mutex<u64> = Mutex::new(0);
/// Who is on the way into which car and seat, while the game lets them.
static WALKING: Mutex<Vec<(u64, u64, i32)>> = Mutex::new(Vec::new());
static WALKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Everybody told to: who, which car, which seat and how.
static GET_IN: Mutex<Vec<(u64, u64, i32, u64)>> = Mutex::new(Vec::new());
extern "system" fn get_in(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 8) };
    let (who, car, seat) = (args[0], args[2], args[5] as i32);
    GET_IN.lock().unwrap().push((who, car, seat, args[7]));
    if WALKS.load(SeqCst) {
        WALKING.lock().unwrap().push((who, car, seat));
    }
}
/// They are in, and whoever had the seat is not.
fn all_arrive() {
    let mut seats = SEATS.lock().unwrap();
    for (who, car, seat) in WALKING.lock().unwrap().drain(..) {
        seats.retain(|s| s.0 != who as usize && (s.1, s.2) != (car as usize, seat));
        seats.push((who as usize, car as usize, seat));
    }
}
extern "system" fn entering(call: *const *mut u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    assert_eq!(args[2], 0);
    if let Some(w) = WALKING.lock().unwrap().iter().find(|w| w.0 == args[0]) {
        return unsafe { (*call.add(1)).cast::<[u64; 2]>().write([w.1, 0]) };
    }
    unsafe {
        (*call.add(1))
            .cast::<[u64; 2]>()
            .write([*ENTERS.lock().unwrap(), 0])
    };
}
/// Whether the player is where the last trip went.
static ARRIVED: AtomicU32 = AtomicU32::new(0);
extern "system" fn arrived(call: *const *mut u64) {
    answer(call, ARRIVED.load(SeqCst));
}
extern "system" fn teleport(call: *const *const u64) {
    let x = unsafe { (*call).add(1).cast::<f32>().read() };
    TELEPORT.store(x.to_bits(), SeqCst);
}
extern "system" fn hours() -> u32 {
    CLOCK.load(SeqCst) / 3600
}
extern "system" fn minutes() -> u32 {
    CLOCK.load(SeqCst) / 60 % 60
}
extern "system" fn seconds() -> u32 {
    CLOCK.load(SeqCst) % 60
}

/// Person, their car and seat.
static SEATS: Mutex<Vec<(usize, usize, i32)>> = Mutex::new(Vec::new());
static FROZEN: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static DELETED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
/// Place and heading of every car ordered.
static ORDERED: Mutex<Vec<(u64, [f32; 4])>> = Mutex::new(Vec::new());
/// The game's own copy of what to call, and its data.
static LATER: Mutex<Option<(usize, u32)>> = Mutex::new(None);
static LAST_SETTINGS: Mutex<Option<(u64, [f32; 4])>> = Mutex::new(None);

extern "system" fn vehicle_of(id: u32) -> usize {
    let seats = SEATS.lock().unwrap();
    let find = |s: &&(usize, usize, i32)| unsafe { ((s.0 + 0x9C) as *const u32).read() } == id;
    seats.iter().find(find).map_or(0, |s| s.1)
}
extern "system" fn seat_of(person: usize) -> i32 {
    let seats = SEATS.lock().unwrap();
    seats.iter().find(|s| s.0 == person).map_or(-3, |s| s.2)
}
extern "system" fn vehicle_by(handle: *const u64) -> u64 {
    let at = unsafe { handle.read() };
    if DELETED.lock().unwrap().contains(&at) {
        0
    } else {
        at
    }
}
extern "system" fn model(_: *const u64) -> u64 {
    0xCAFE
}
extern "system" fn sit(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 5) };
    let (car, seat) = (args[2] as usize, args[4] as i32);
    let mut seats = SEATS.lock().unwrap();
    // Taken: nothing happens.
    if !seats.iter().any(|s| (s.1, s.2) == (car, seat)) {
        seats.retain(|s| s.0 != args[0] as usize);
        seats.push((args[0] as usize, car, seat));
    }
}
extern "system" fn freeze(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    FROZEN.lock().unwrap().push((args[0], args[2]));
}
extern "system" fn rider(person: usize) -> usize {
    person
}
extern "system" fn get_out(person: usize, how: u64) {
    assert_eq!(how, 0x4_0000_0000);
    SEATS.lock().unwrap().retain(|s| s.0 != person);
}
extern "system" fn check(_: usize, error: usize) -> u8 {
    assert_eq!(error, 0);
    1
}
extern "system" fn fill(settings: *const u8, order: *const u8, script: u32) {
    assert_eq!((script, order as usize % 32), (0, 0));
    let read = |at| unsafe { settings.add(at).cast::<f32>().read() };
    let model = unsafe { settings.cast::<u64>().read() };
    *LAST_SETTINGS.lock().unwrap() =
        Some((model, [read(0x20), read(0x24), read(0x28), read(0x30)]));
}
/// Copies what to call the way the game does (`0x12BA500`).
extern "system" fn send(done: *const [usize; 4], _: usize, order: *const u8, _: usize) -> i32 {
    let look = unsafe { order.add(0xD8).cast::<[u32; 19]>().read() };
    LOOKS.lock().unwrap().push(look);
    let [data, call, copy, end] = unsafe { done.read() };
    assert!(end != 0);
    let copy: extern "system" fn(*mut u32, usize) = unsafe { std::mem::transmute(copy) };
    let mut own = 0u32;
    copy(&mut own, data);
    *LATER.lock().unwrap() = Some((call, own));
    let settings = LAST_SETTINGS.lock().unwrap().take().unwrap();
    ORDERED.lock().unwrap().push(settings);
    5
}
/// The ordered car is ready.
fn deliver(car: *mut u8) {
    let (call, own) = LATER.lock().unwrap().take().expect("nothing was ordered");
    let call: extern "system" fn(*const u32, u32, *mut u8) = unsafe { std::mem::transmute(call) };
    call(&own, 5, car);
}
extern "system" fn set_matrix(thing: *mut u8, to: *const Matrix, a: u8, b: u8, c: u8) {
    assert_eq!((to as usize % 32, a, b, c), (0, 1, 1, 0));
    unsafe { put(thing, 0x40, to.read()) };
}

/// The effect of changing characters: how it was started, and how far it is.
static EFFECTS: Mutex<Vec<(&str, u64, u64)>> = Mutex::new(Vec::new());
static NEAR: AtomicU32 = AtomicU32::new(3);
static GOING: AtomicU32 = AtomicU32::new(0);
static SWEPT: AtomicU32 = AtomicU32::new(0);
static UP: AtomicU32 = AtomicU32::new(0);
fn answer(call: *const *mut u64, with: u32) {
    unsafe { (*call.add(1)).write(with.into()) }
}
extern "system" fn kind(call: *const *mut u64) {
    answer(call, NEAR.load(SeqCst));
}
extern "system" fn going(call: *const *mut u64) {
    answer(call, GOING.load(SeqCst));
}
extern "system" fn swept(call: *const *mut u64) {
    answer(call, SWEPT.load(SeqCst));
}
extern "system" fn up(call: *const *mut u64) {
    answer(call, UP.load(SeqCst));
}
extern "system" fn sweep(call: *const *const *const u64) {
    let way = unsafe { std::slice::from_raw_parts(**call, 5) };
    EFFECTS.lock().unwrap().push(("sweep", way[0], way[2]));
    GOING.store(1, SeqCst);
}
extern "system" fn sky(call: *const *const *const u32) {
    let way = unsafe { std::slice::from_raw_parts(**call, 16) };
    assert_eq!(way[14], 0x1_0200);
    let x = |i: usize| u64::from(way[i]);
    EFFECTS.lock().unwrap().push(("sky", x(0), x(4)));
    GOING.store(1, SeqCst);
}
extern "system" fn down(_: usize) {
    EFFECTS.lock().unwrap().push(("down", 0, 0));
}
extern "system" fn stop(_: usize) {
    EFFECTS.lock().unwrap().push(("stop", 0, 0));
    GOING.store(0, SeqCst);
}

/// Bodies of the friend's own.
static LOADED: AtomicU32 = AtomicU32::new(0);
static PEOPLE: Mutex<Vec<(usize, u32)>> = Mutex::new(Vec::new());
static GONE_PEOPLE: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static MADE_AT: AtomicU32 = AtomicU32::new(0);
static KEPT: AtomicUsize = AtomicUsize::new(0);
extern "system" fn model_of(call: *const *mut u64) {
    let name = unsafe { (*call).read() } as u32;
    answer(call, name ^ 0xFF);
}
extern "system" fn load_model(call: *const *const u64) {
    LOADED.store(unsafe { (*call).read() } as u32, SeqCst);
}
extern "system" fn model_loaded(call: *const *mut u64) {
    let model = unsafe { (*call).read() } as u32;
    answer(call, (LOADED.load(SeqCst) == model).into());
}
extern "system" fn model_info(model: u64, number: *mut u32, _: u32) -> *const u8 {
    let info = zeroed(0x100);
    unsafe {
        number.write(0x4_0123);
        put(info, 0x99, if model == BOTTLE { 1u8 } else { 6 });
    }
    info
}
extern "system" fn person_send(
    done: *const [usize; 4],
    _: usize,
    _: usize,
    order: *const u8,
    _: u16,
    _: usize,
) -> i32 {
    let read = |at| unsafe { order.add(at).cast::<u32>().read() };
    assert_eq!((read(0) as u16, read(4), read(8) as u8), (1, 7, 6));
    assert_eq!((read(0xC), read(0x154)), (0x4_0123, 0));
    MADE_AT.store(read(0x40), SeqCst);
    let [data, call, ..] = unsafe { done.read() };
    let number = unsafe { (data as *const u32).read() };
    PEOPLE.lock().unwrap().push((call, number));
    6
}
extern "system" fn keep(person: usize, how: u32, a: u8, b: u8) {
    assert_eq!((how, a, b), (2, 1, 1));
    KEPT.store(person, SeqCst);
}
extern "system" fn person_by(handle: *const u64) -> u64 {
    let at = unsafe { handle.read() };
    if GONE_PEOPLE.lock().unwrap().contains(&at) {
        0
    } else {
        at
    }
}

/// The game's lists of people and cars, and who of them was taken away.
const PLACES: usize = 16;
const SIZE: usize = 0x200;
static TAKEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static HELD_BY_SCRIPT: AtomicUsize = AtomicUsize::new(0);
/// A car that can be dented: what the physics knows of it, and its dents once
/// it has some.
struct Dentable {
    vehicle: usize,
    body: *mut u8,
    moving: *mut u8,
    harm: *mut u8,
}
unsafe impl Send for Dentable {}
static DENTABLE: Mutex<Vec<Dentable>> = Mutex::new(Vec::new());
const POINTS: usize = 40;
static DENTED: Mutex<Vec<&str>> = Mutex::new(Vec::new());
extern "system" fn car_body(car: usize) -> *const u8 {
    let all = DENTABLE.lock().unwrap();
    let one = all.iter().find(|d| d.vehicle == car);
    one.map_or(std::ptr::null(), |d| d.body)
}
extern "system" fn car_harm(id: u32) -> *const u8 {
    let all = DENTABLE.lock().unwrap();
    let one = all.iter().find(|d| id_of(d.vehicle) == id);
    one.map_or(std::ptr::null(), |d| d.harm)
}
/// The locks of the physics that are held, in the order they were taken.
static LOCKS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
const PARTS: usize = 0xAAD_4568;
const SHAPES: usize = 0xA95_DE00;
fn locks() -> Vec<usize> {
    LOCKS.lock().unwrap().clone()
}
extern "system" fn shapes_take(lock: usize) {
    let lock = lock - GAME.load(SeqCst);
    let mut held = LOCKS.lock().unwrap();
    // The other way round two threads could wait for each other.
    let good = match lock {
        PARTS => held.is_empty(),
        SHAPES => !held.contains(&SHAPES),
        _ => false,
    };
    assert!(good, "{lock:x} after {held:x?}");
    held.push(lock);
}
extern "system" fn shapes_free(lock: *const usize) {
    let lock = unsafe { *lock } - GAME.load(SeqCst);
    assert_eq!(LOCKS.lock().unwrap().pop(), Some(lock));
}
extern "system" fn make_dents(body: usize, how: u8) {
    assert_eq!(locks(), [PARTS, SHAPES]);
    assert_eq!(how, 1);
    DENTED.lock().unwrap().push("made");
    let all = DENTABLE.lock().unwrap();
    let one = all.iter().find(|d| d.body as usize == body).unwrap();
    let (dents, model) = (zeroed(0x2B0), zeroed(0x80));
    let new: Vec<[f32; 3]> = (0..POINTS).map(|i| [i as f32, 1.0, -2.0]).collect();
    let now: Vec<[f32; 4]> = new.iter().map(|p| [p[0], p[1], p[2], 9.0]).collect();
    let kinds = DENTS_KIND.load(SeqCst) as *mut u8;
    unsafe {
        put(dents, 0, kinds);
        put(model, 0x40, new.leak().as_ptr());
        put(dents, 0x78, model);
        put(dents, 0x12C, 3u32);
        put(dents, 0x13C, POINTS as u32);
        put(dents, 0x140, now.clone().leak().as_ptr());
        put(dents, 0x14C, POINTS as u32);
        put(dents, 0x150, now.leak().as_ptr());
        put(one.moving, 0x118, dents);
    }
}
static DENTS_KIND: AtomicUsize = AtomicUsize::new(0);
extern "system" fn dents_follow(
    dents: *const u8,
    body: usize,
    parts: *const [u32; 8],
    all: *const [u32; 8],
    a: u8,
    b: u8,
    c: u8,
    d: u8,
) {
    assert_eq!(locks(), [PARTS, SHAPES]);
    let known = DENTABLE.lock().unwrap();
    assert!(known.iter().any(|k| k.body as usize == body));
    assert_eq!([a, b, c, d], [1, 0, 0, 1]);
    assert_eq!(unsafe { *parts }, [7, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(unsafe { *all }, [u32::MAX; 8]);
    assert_eq!(unsafe { dents.add(0xF4).cast::<u32>().read() }, 1);
    DENTED.lock().unwrap().push("followed");
}
extern "system" fn harm_news(_: usize) {
    DENTED.lock().unwrap().push("told");
}
/// Parts that were taken off: how, of what, and which.
static SHED: Mutex<Vec<(&str, u64, u64)>> = Mutex::new(Vec::new());
static MENDED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static GROUPS: AtomicUsize = AtomicUsize::new(0);
static CAR_DOORS: AtomicUsize = AtomicUsize::new(0);
static WHEELS: AtomicUsize = AtomicUsize::new(0);
const SHED_GROUPS: usize = 6;
fn sheds(how: &'static str, of: u64, which: u64, group: Option<usize>) {
    // The physics must not be at the parts while one falls off. The others
    // take the lock themselves or leave it to the physics.
    let held = if how == "falls" { vec![PARTS] } else { vec![] };
    assert_eq!(locks(), held, "{how}");
    SHED.lock().unwrap().push((how, of, which));
    if let Some(group) = group {
        let off = GROUPS.load(SeqCst) as *mut i16;
        unsafe { off.add(group).write(-1) };
    }
}
extern "system" fn door_off(call: *const *const u64) {
    let [who, _, door, gone] = args::<4>(call);
    assert_eq!((door, gone), (7, 0));
    sheds("door", who, door, Some(2));
}
extern "system" fn group_of(_: *const u8, bone: i32) -> i16 {
    (bone - 100) as i16
}
extern "system" fn car_doors(id: u32) -> usize {
    let known = car_harm(id);
    if known.is_null() {
        0
    } else {
        CAR_DOORS.load(SeqCst)
    }
}
extern "system" fn car_wheels(id: u32) -> usize {
    let known = car_harm(id);
    if known.is_null() {
        0
    } else {
        WHEELS.load(SeqCst)
    }
}
extern "system" fn wheel_off(
    harm: u64,
    wheel: u32,
    chance: f32,
    a: u8,
    later: u32,
    then: *const [u64; 4],
) {
    assert_eq!((chance, a, later), (1.0, 0, 1));
    assert_eq!(unsafe { *then }, [0; 4]);
    sheds("wheel", harm, wheel.into(), Some(3));
}
extern "system" fn group_falls(
    body: u64,
    group: u32,
    all: u64,
    a: u8,
    push: *const [u64; 2],
    b: f32,
    c: u32,
    speed: *const [u64; 2],
    d: f32,
) -> usize {
    assert_eq!((all, a, b, c, d), (0xFFFF_FFFF_0000_0000, 0, 0.0, 0, 0.0));
    assert!(push.addr().is_multiple_of(16) && speed.addr().is_multiple_of(16));
    assert_eq!(unsafe { [*push, *speed] }, [[0; 2]; 2]);
    // No room for one more piece.
    sheds("falls", body, group.into(), (group == 1).then_some(1));
    0
}
extern "system" fn group_gone(body: u64, group: u32, told: u8) {
    assert_eq!(told, 1);
    sheds("gone", body, group.into(), Some(group as usize));
}
/// Such a car can lose parts too: which are gone, and its body. The group 0 is
/// the car, 2 a door, 3 a wheel.
fn shedding(vehicle: usize) -> (*mut i16, u64) {
    let all = DENTABLE.lock().unwrap();
    let one = all.iter().find(|d| d.vehicle == vehicle).unwrap();
    let (kind, groups, off) = (zeroed(0x100), zeroed(0x70 * SHED_GROUPS), zeroed(0x40));
    let (doors, door, about) = (zeroed(0x100), zeroed(0x100), zeroed(0x100));
    let (holder, wheels) = (zeroed(0x100), zeroed(0x20));
    unsafe {
        put(kind, 0x20, groups);
        put(kind, 0x34, SHED_GROUPS as i16);
        put(groups, 0x16, -1i16);
        put(one.body, 0x1A8, kind);
        put(one.moving, 0x180, off);
        put(doors, 0x24, 1i32);
        put(doors, 0x30, door);
        put(door, 8, about);
        put(door, 0x60, 7i32);
        put(about, 0x30, 102i32);
        put(holder, 0x94, 2i32);
        put(holder, 0x98, wheels);
        for (i, group) in [-1i16, 3].into_iter().enumerate() {
            let wheel = zeroed(0x1200);
            put(wheel, 0x11AE, group);
            put(wheels, i * 8, wheel);
        }
    }
    GROUPS.store(off as usize, SeqCst);
    CAR_DOORS.store(doors as usize, SeqCst);
    WHEELS.store(holder as usize, SeqCst);
    (off.cast(), one.body as u64)
}
fn dentable(vehicle: usize) -> *mut u8 {
    let (body, moving, harm) = (zeroed(0x200), zeroed(0x200), zeroed(0x300));
    let kinds = zeroed(0x200);
    unsafe {
        put(kinds, 0x180, make_dents as *const () as usize);
        put(body, 0, kinds);
        put(body, 0x170, moving);
        put(harm, 0x278, 1u8);
    }
    DENTABLE.lock().unwrap().push(Dentable {
        vehicle,
        body,
        moving,
        harm,
    });
    harm
}
/// What the game does to dents of its own: a point goes on a little, and it
/// counts as one more change.
fn works_on(vehicle: usize, point: usize) {
    let all = DENTABLE.lock().unwrap();
    let one = all.iter().find(|d| d.vehicle == vehicle).unwrap();
    unsafe {
        let dents = one.moving.add(0x118).cast::<*mut u8>().read();
        let points = dents.add(0x140).cast::<*mut [f32; 4]>().read();
        (*points.add(point))[1] += 0.01;
        *dents.add(0xFC).cast::<u32>() += 1;
    }
}
/// The point of a car as it is now, and as it was after the last crash.
fn dent_at(vehicle: usize, point: usize) -> Option<[[f32; 4]; 2]> {
    let all = DENTABLE.lock().unwrap();
    let one = all.iter().find(|d| d.vehicle == vehicle)?;
    unsafe {
        let dents = one.moving.add(0x118).cast::<*const u8>().read();
        (!dents.is_null()).then(|| {
            [0x140, 0x150].map(|at| {
                dents
                    .add(at)
                    .cast::<*const [f32; 4]>()
                    .read()
                    .add(point)
                    .read()
            })
        })
    }
}

/// How the game notes the model of a thing.
fn listed() -> *mut u8 {
    let kind = zeroed(0x80);
    unsafe { put(kind, 0x5C, 0xCAFEu32) };
    kind
}

struct Row8 {
    first: *mut u8,
    marks: *mut u32,
}
impl Row8 {
    fn new(game: usize, kind: usize) -> Row8 {
        let (list, first) = (zeroed(0x40), zeroed(SIZE * PLACES));
        let marks = zeroed(4 * PLACES).cast::<u32>();
        unsafe {
            put(list, 0, first);
            put(list, 8, [SIZE as u32, PLACES as u32]);
            put(list, 0x28, marks);
            put(list, 0x30, 0x8000_0000u32);
            put(game as *mut u8, 0xABB_E7C0 + kind * 8, list);
        }
        Row8 { first, marks }
    }
    /// Somebody in one place, used three times, there for this reason.
    fn fill(&self, at: usize, id: u32, why: u32) -> Fake {
        let one = Fake::at(unsafe { self.first.add(at * SIZE) }, id, 0.0);
        unsafe {
            self.marks.add(at).write(0x8000_0000 | 3 << 17);
            put(one.entity, 0xE8, why << 18);
        }
        stand(one.entity, [100.0 + at as f32, 60.0, 7.0], 0.0);
        one
    }
    fn take(&self, entity: usize) {
        let at = (entity - self.first as usize) / SIZE;
        unsafe { self.marks.add(at).write(0) };
    }
}
static ROWS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// False for those who were made for the mod.
fn taken_away(entity: usize) -> bool {
    for row in ROWS.lock().unwrap().iter() {
        let row = unsafe { &*(*row as *const Row8) };
        let first = row.first as usize;
        if (first..first + SIZE * PLACES).contains(&entity) {
            row.take(entity);
            TAKEN.lock().unwrap().push(entity);
            return true;
        }
    }
    false
}
extern "system" fn remove_person(person: usize) -> u8 {
    SEATS.lock().unwrap().retain(|s| s.0 != person);
    if !taken_away(person) {
        GONE_PEOPLE.lock().unwrap().push(person as u64);
    }
    1
}
extern "system" fn remove_car(car: usize) -> u8 {
    let taken = SEATS.lock().unwrap().iter().any(|s| s.1 == car);
    assert!(!taken, "someone sits in it");
    if !taken_away(car) {
        DELETED.lock().unwrap().push(car as u64);
    }
    1
}
extern "system" fn script_part(part: usize, _: u32) -> usize {
    if part == HELD_BY_SCRIPT.load(SeqCst) + 0x10 {
        part
    } else {
        0
    }
}
extern "system" fn model_known(number: u32) -> *const u8 {
    let info = zeroed(0x80);
    let model = u64::from(number);
    // The one a script hears of everything.
    let model = if model == 0xCAFE {
        model
    } else {
        model | 0x5_0000
    };
    unsafe { put(info, 0x60, model) };
    info
}
extern "system" fn skeleton_way(entity: *const u8) -> *const u8 {
    unsafe { entity.add(0x1F0).cast::<*const u8>().read() }
}

/// What cars were ordered to look like, and were painted later.
static LOOKS: Mutex<Vec<[u32; 19]>> = Mutex::new(Vec::new());
static PAINTED: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
/// The look every car here was made with.
static LOOK: [u32; 19] = [
    5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
];
extern "system" fn look_of(id: u32) -> *const u32 {
    assert_eq!(id & 0x3E_0000, 0x4_0000);
    LOOK.as_ptr()
}
extern "system" fn paint_of(_: u32) -> *const u8 {
    let part = zeroed(0x400);
    unsafe { put(part, 0x2E4, 0x99u32) };
    part
}
extern "system" fn paint(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    PAINTED.lock().unwrap().push((args[0], args[2]));
}

/// What everybody wears, and the game's lists of clothes.
static WEARS: Mutex<Vec<(u64, Clothes)>> = Mutex::new(Vec::new());
static LISTS: Mutex<Vec<(u32, Clothes)>> = Mutex::new(Vec::new());
static LIST_NUMBER: AtomicU32 = AtomicU32::new(0x1_0001);
fn wears(who: u64) -> Option<Clothes> {
    let all = WEARS.lock().unwrap();
    all.iter().find(|w| w.0 == who).map(|w| w.1.clone())
}
fn dress(who: u64, clothes: Clothes) {
    let mut all = WEARS.lock().unwrap();
    all.retain(|w| w.0 != who);
    all.push((who, clothes));
}
extern "system" fn new_list(call: *const *mut u64) {
    let number = LIST_NUMBER.fetch_add(1, SeqCst);
    LISTS.lock().unwrap().push((number, Clothes::default()));
    answer(call, number);
}
extern "system" fn copy_worn(call: *const *mut u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    let clothes = wears(args[0]);
    answer(call, clothes.is_some().into());
    let mut lists = LISTS.lock().unwrap();
    let list = lists.iter_mut().find(|l| l.0 == args[2] as u32).unwrap();
    list.1 = clothes.unwrap_or_default();
}
extern "system" fn end_list(call: *const *const u64) {
    let number = unsafe { (*call).read() } as u32;
    LISTS.lock().unwrap().retain(|l| l.0 != number);
}
extern "system" fn list(number: u32) -> *const u8 {
    let lists = LISTS.lock().unwrap();
    let Some((_, clothes)) = lists.iter().find(|l| l.0 == number) else {
        return std::ptr::null();
    };
    let at = zeroed(0x80);
    let (items, marks) = (clothes.items.clone().leak(), clothes.marks.clone().leak());
    unsafe {
        put(at, 0x4C, items.len() as u32);
        put(at, 0x50, items.as_ptr());
        put(at, 0x6C, marks.len() as u32);
        put(at, 0x70, marks.as_ptr());
    }
    at
}
fn change(number: u32, by: impl FnOnce(&mut Clothes)) {
    let mut lists = LISTS.lock().unwrap();
    by(&mut lists.iter_mut().find(|l| l.0 == number).unwrap().1);
}
extern "system" fn add_worn(item: *const [u32; 2], to: u32, a: u8, b: u8) -> u8 {
    assert_eq!((a, b), (0, 0));
    change(to, |c| c.items.push(unsafe { item.read() }));
    1
}
#[repr(C)]
struct Row<T>(u32, u32, *const T);
extern "system" fn add_marks(to: u32, marks: *const Row<[u32; 3]>) {
    let marks = unsafe { std::slice::from_raw_parts((*marks).2, (*marks).1 as usize) };
    change(to, |c| c.marks.extend(marks));
}
fn tell(what: *const [usize; 4]) {
    let [data, call, ..] = unsafe { what.read() };
    let call: extern "system" fn(*const u32) = unsafe { std::mem::transmute(call) };
    call(data as *const u32);
}
extern "system" fn build(
    to: u32,
    from: *const Row<u32>,
    none: *const Row<[u32; 3]>,
    how: u8,
    one: u8,
    ready: *const [usize; 4],
    _: usize,
) -> u8 {
    assert_eq!((how, one, unsafe { (*none).1 }), (6, 0, 0));
    let from = unsafe { (*(*from).2, (*from).1) };
    assert_eq!(from.1, 1);
    let lists = LISTS.lock().unwrap();
    let clothes = lists.iter().find(|l| l.0 == from.0).unwrap().1.clone();
    drop(lists);
    if clothes.items.iter().any(|i| i[0] == 0xBAD) {
        return 0;
    }
    change(to, |c| *c = clothes);
    tell(ready);
    1
}
extern "system" fn wear(who: u64, list: u32, worn: *const [usize; 4], _: usize) -> u8 {
    let lists = LISTS.lock().unwrap();
    let clothes = lists.iter().find(|l| l.0 == list).unwrap().1.clone();
    drop(lists);
    dress(who, clothes);
    tell(worn);
    1
}

/// Things: who holds which one where, what was ordered, and what went away.
const BOTTLE: u64 = 0x7A99;
static HOLDS: Mutex<Vec<(u64, u32, u64)>> = Mutex::new(Vec::new());
static ORDERED_THINGS: Mutex<Vec<(usize, u32, Matrix)>> = Mutex::new(Vec::new());
static GONE_THINGS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static NO_BUMPS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
extern "system" fn held(call: *const *mut u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    let holds = HOLDS.lock().unwrap();
    let thing = holds
        .iter()
        .find(|h| (h.0, h.1) == (args[0], args[2] as u32));
    let back = thing.map_or([0, 0], |h| [h.2, 1]);
    unsafe { (*call.add(1)).cast::<[u64; 2]>().write(back) };
}
/// What can be picked up, and how; what somebody carries without a hand.
static CARRY: Mutex<Vec<(u64, usize)>> = Mutex::new(Vec::new());
static CARRY_LOG: Mutex<Vec<(&str, u64)>> = Mutex::new(Vec::new());
static CARRIES: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
extern "system" fn carry_task(thing: u64) -> usize {
    let all = CARRY.lock().unwrap();
    all.iter().find(|c| c.0 == thing).map_or(0, |c| c.1)
}
extern "system" fn carry_ask(call: *const *mut u64) {
    let [_, thing, _] = args::<3>(call.cast());
    CARRY_LOG.lock().unwrap().push(("ask", thing));
}
extern "system" fn carry_ready(call: *const *mut u64) {
    let [_, thing, _] = args::<3>(call.cast());
    let asked = CARRY_LOG.lock().unwrap().contains(&("ask", thing));
    answer(call, asked.into());
}
extern "system" fn carriable(call: *const *const u64) {
    let [thing, _, way, rest @ ..] = args::<7>(call);
    assert_eq!(rest, [0; 4]);
    CARRY_LOG.lock().unwrap().push(("make", thing));
    can_carry(thing, way as u32);
}
fn can_carry(thing: u64, way: u32) {
    let (task, kind) = (zeroed(0x200), zeroed(0x10));
    unsafe {
        put(kind, 8, way);
        put(task, 0x150, kind);
    }
    CARRY.lock().unwrap().push((thing, task as usize));
}
extern "system" fn lets_go(call: *const *const u64) {
    let [thing, _, a, b] = args::<4>(call);
    assert_eq!((a, b), (0, 0));
    CARRY_LOG.lock().unwrap().push(("drop", thing));
}
extern "system" fn carries(call: *const *mut u64) {
    let who = unsafe { **call };
    let all = CARRIES.lock().unwrap();
    let back = all.iter().find(|c| c.0 == who).map_or([0, 0], |c| [c.1, 1]);
    unsafe { (*call.add(1)).cast::<[u64; 2]>().write(back) };
}
/// Scenes, and the cameras of the scripts: made, used, shown, and where.
static ACTORS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static PLAYED_ON: AtomicU32 = AtomicU32::new(0);
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TestCamera {
    made: u32,
    used: bool,
    shown: bool,
    place: [f32; 3],
    turn: [f32; 3],
    wide: f32,
    cuts: u32,
}
static CAMERA: Mutex<Option<TestCamera>> = Mutex::new(None);
static CAMERAS_MADE: AtomicU32 = AtomicU32::new(0);
extern "system" fn in_scene(call: *const *mut u64) {
    let [who, _, part, 0, 0] = args::<5>(call.cast()) else {
        panic!("any scene");
    };
    assert_eq!(part, 31);
    answer(call, ACTORS.lock().unwrap().contains(&who).into());
}
extern "system" fn game_camera(call: *const *mut u64) {
    answer(call, PLAYED_ON.load(SeqCst));
}
extern "system" fn sees<const WHAT: usize>(call: *const *mut u64) {
    let out = unsafe { (*call.add(1)).cast::<[f32; 3]>() };
    if WHAT == 1 {
        assert_eq!(args::<1>(call.cast()), [2]);
    }
    unsafe { out.write([[1.0, 2.0, 3.0], [0.1, 0.2, 0.3], [45.0, 0.0, 0.0]][WHAT]) };
}
fn with_camera(id: u64, then: impl FnOnce(&mut TestCamera)) {
    let mut camera = CAMERA.lock().unwrap();
    let camera = camera.as_mut().expect("a camera");
    assert_eq!(u64::from(camera.made), id);
    then(camera);
}
extern "system" fn camera_place(call: *const *const u64) {
    let [id, xy, z, cut] = args::<4>(call);
    with_camera(id, |c| {
        c.place = [float(xy), float(xy >> 32), float(z)];
        c.cuts += cut as u32;
    });
}
extern "system" fn camera_turn(call: *const *const u64) {
    let [id, xy, z, order, _] = args::<5>(call);
    assert_eq!(order, 2);
    with_camera(id, |c| c.turn = [float(xy), float(xy >> 32), float(z)]);
}
extern "system" fn camera_wide(call: *const *const u64) {
    let [id, wide] = args::<2>(call);
    with_camera(id, |c| c.wide = float(wide));
}
extern "system" fn show_cameras(call: *const *const u64) {
    let [on, _, _, _, slowly, _] = args::<6>(call);
    assert_eq!(slowly, 0);
    CAMERA.lock().unwrap().as_mut().unwrap().shown = on != 0;
}
extern "system" fn make_camera(_: *mut u8, kind: u32) -> u32 {
    assert_eq!(kind, 0x0192_86A9);
    let made = 0x700 + CAMERAS_MADE.fetch_add(1, SeqCst);
    *CAMERA.lock().unwrap() = Some(TestCamera {
        made,
        ..TestCamera::default()
    });
    made
}
extern "system" fn use_camera(_: *mut u8, id: u32) {
    with_camera(id.into(), |c| c.used = true);
}
extern "system" fn drop_camera(_: *mut u8, id: u32) {
    with_camera(id.into(), |c| assert!(!c.shown, "still looked through"));
    *CAMERA.lock().unwrap() = None;
}

/// The model that is a train.
static TRAIN: AtomicU32 = AtomicU32::new(0);
extern "system" fn is_train(model: u64) -> u8 {
    (model == TRAIN.load(SeqCst).into()).into()
}

/// The lamps of cars by their number: groups 3, 9 and 40, called 1003 and so on.
static LAMPS: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());
static LAMPS_ASKED: AtomicU32 = AtomicU32::new(0);
fn lamps_for(number: u32) -> *mut u8 {
    let mut all = LAMPS.lock().unwrap();
    if let Some(known) = all.iter().find(|l| l.0 == number) {
        return known.1 as *mut u8;
    }
    let (own, list) = (zeroed(0x100), zeroed(3 * 0x28));
    unsafe {
        put(own, 0x6C, 3u32);
        put(own, 0x70, list);
        for (i, group) in [3u8, 9, 40].into_iter().enumerate() {
            let what = zeroed(0x20);
            put(what, 0x10, 1000 + u32::from(group));
            put(list, i * 0x28 + 8, what);
            put(list, i * 0x28 + 0x24, group);
        }
    }
    all.push((number, own as usize));
    own
}
/// In place of the engine's own: a part of the same.
extern "system" fn engine_of(number: u32) -> *mut u8 {
    unsafe { lamps_for(number).add(0x80) }
}
extern "system" fn set_engine(call: *const *const u64) {
    let [car, _, on, at_once, kept] = args::<5>(call);
    assert_eq!((at_once, kept), (1, 0));
    let number = unsafe { (car as *const u8).add(0x9C).cast::<u32>().read() };
    unsafe { put(engine_of(number), 0x10, (on as u32) << 2 | 1) };
}
extern "system" fn lamps_of(number: u32) -> *mut u8 {
    lamps_for(number)
}
extern "system" fn set_lamp(
    all: *mut u8,
    name: *const u32,
    by: u8,
    on: u8,
    _: u32,
    _: u32,
    then: *const [u64; 13],
) {
    assert_eq!((by, unsafe { then.read() }), (4, [0; 13]));
    LAMPS_ASKED.fetch_add(1, SeqCst);
    let bit = 1u64 << (unsafe { name.read() } - 1000);
    let lit = unsafe { &mut *all.add(0x20).cast::<u64>() };
    *lit = *lit & !bit | (bit * u64::from(on));
}
extern "system" fn set_siren(call: *const *const u64) {
    let [car, _, state, how, ms] = args::<5>(call);
    assert_eq!((how, ms), (0, 0));
    let number = unsafe { (car as *const u8).add(0x9C).cast::<u32>().read() };
    unsafe { put(lamps_for(number), 0x60, (state as u8) << 3 | 1) };
}

/// Where the world is asked for, and who made the screen black.
static FOCUS: Mutex<Vec<Option<[f32; 3]>>> = Mutex::new(Vec::new());
static BLACK: Mutex<Vec<(bool, u64)>> = Mutex::new(Vec::new());
static SCRIPT_BLACK: AtomicU32 = AtomicU32::new(0);
extern "system" fn focus(call: *const *const u64) {
    let [xy, z, speed, more] = args::<4>(call);
    assert_eq!((speed, more), (0, 0));
    let place = [float(xy), float(xy >> 32), float(z)];
    FOCUS.lock().unwrap().push(Some(place));
}
extern "system" fn no_focus(_: *const *const u64) {
    FOCUS.lock().unwrap().push(None);
}
extern "system" fn dark<const BIT: u32>(call: *const *mut u64) {
    answer(call, (SCRIPT_BLACK.load(SeqCst) == BIT).into());
}
extern "system" fn go_dark(call: *const *const u64) {
    let [who, ms, .., layer] = args::<8>(call);
    assert_eq!((ms, layer), (500, 21));
    BLACK.lock().unwrap().push((true, who));
}
extern "system" fn go_light(call: *const *const u64) {
    let [who, ms, layer] = args::<3>(call);
    assert_eq!((ms, layer), (500, 21));
    BLACK.lock().unwrap().push((false, who));
}

/// The doors that are there, and what was done with them.
static DOORS: Mutex<Vec<u64>> = Mutex::new(Vec::new());
static DOOR_ORDERS: Mutex<Vec<(usize, u64, [u64; 4])>> = Mutex::new(Vec::new());
/// The money of Jason (number 11) and Lucia (12), as the game has it.
struct Purse {
    owned: usize,
    group: usize,
}
static PURSES: Mutex<Vec<Purse>> = Mutex::new(Vec::new());
static CASH_ASKED: Mutex<Vec<(i32, i64)>> = Mutex::new(Vec::new());
/// The game says no.
static CASH_STUCK: AtomicU32 = AtomicU32::new(0);
fn make_purses(game: usize) {
    unsafe { put(game as *mut u8, 0xA92_2BD8, zeroed(0x10)) };
    for amount in [900i64, 40] {
        let (owned, list, group) = (zeroed(0x200), zeroed(0x100), zeroed(400));
        unsafe {
            group.write_bytes(0x80, 16);
            // A bank, what lies in it, and what they carry.
            let all = [
                (0x3CC1_25DEu32, 7, 0),
                (0x7C40_7083, amount, 1),
                (0x33D9_3B8C, 7, 0),
                (0x7C40_7083, 77_777, 1),
            ];
            let mut before = std::ptr::null_mut();
            for (at, (what, much, inside)) in all.into_iter().enumerate() {
                let (one, kind) = (zeroed(0x50), zeroed(0x10));
                put(one, 0x40, 0x51u32);
                if inside == 1 {
                    put(one, 0x30, before);
                }
                before = one;
                put(kind, 8, what);
                put(one, 0x38, kind);
                put(one, 0x18, much);
                let last = if at < 2 { 4 } else { 5 };
                put(one, 0x20, [0x1_0000_0002u64, 0x3_0000_0000 | last]);
                put(group, 16 + at * 0x18 + 0x10, one);
                group.add(at).write(3);
            }
            put(list, 0, 1u32);
            put(list, 8, group);
            put(owned, 0x10, list);
        }
        PURSES.lock().unwrap().push(Purse {
            owned: owned as usize,
            group: group as usize,
        });
    }
}
fn money(of: usize) -> *mut i64 {
    money_in(of, 4)
}
/// By the last of the four numbers of a thing: 4 is in the bank, 5 on them.
fn money_in(of: usize, last: u32) -> *mut i64 {
    let at = (last as usize - 4) * 2 + 1;
    let group = PURSES.lock().unwrap()[of].group as *const u8;
    unsafe {
        let one = group.add(16 + at * 0x18 + 0x10).cast::<*mut u8>().read();
        one.add(0x18).cast()
    }
}
extern "system" fn owns_number(who: u32) -> i32 {
    let at = [JASON, LUCIA].iter().position(|w| *w == who);
    at.map_or(-1, |at| at as i32 + 11)
}
extern "system" fn owns_by(all: *const u8, number: i32) -> *const u8 {
    assert!(!all.is_null());
    let purses = PURSES.lock().unwrap();
    let one = purses.get(number as usize - 11);
    one.map_or(std::ptr::null(), |p| p.owned as *const u8)
}
extern "system" fn owns_list(things: *const u8, _: u32) -> *const u8 {
    things
}
extern "system" fn change_cash<const GIVES: bool>(call: *const *const u64) {
    let [number, request] = args::<2>(call);
    let at = |off: usize| unsafe { (request as *const u8).add(off).cast::<u32>().read() };
    let way = u64::from(at(0)) | u64::from(at(4)) << 32;
    let kind = unsafe { (way as *const u64).add(2).read() };
    assert_eq!(at(8), 0x43B7_248B);
    let amount = i64::from(at(0x28));
    let last;
    let change = if GIVES {
        assert_eq!((kind, at(0x24)), (0xD21B_3990_DF02_7728, 0x7C40_7083));
        last = at(0x38);
        assert_eq!([0x2C, 0x30, 0x34].map(at), [1, 2, 3]);
        assert_eq!([0x3C, 0x40].map(at), [0x51, u32::MAX]);
        amount
    } else {
        assert_eq!((kind, at(0x14)), (0x5C1D_1191_FBC3_6CF7, 0x7C40_7083));
        last = at(0x24);
        assert_eq!([0x18, 0x1C, 0x20].map(at), [1, 2, 3]);
        -amount
    };
    CASH_ASKED.lock().unwrap().push((number as i32, change));
    if CASH_STUCK.load(SeqCst) == 0 {
        unsafe { *money_in(number as usize - 11, last) += change };
    }
}

static MUSIC: Mutex<Vec<u32>> = Mutex::new(Vec::new());
extern "system" fn music(call: *const *mut u64) {
    let [which] = args::<1>(call.cast());
    MUSIC.lock().unwrap().push(which as u32);
    answer(call, 1);
}

/// Things by their numbers, and what they are fastened to.
static FASTENED: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());
extern "system" fn fastened(number: u32) -> usize {
    let all = FASTENED.lock().unwrap();
    all.iter().find(|f| f.0 == number).map_or(0, |f| f.1)
}

/// What was asked of the map, by which of its functions. The game has one
/// building, number 0x77 and called 0xB1D6, while `BUILT` says so.
static MAP_ASKED: Mutex<Vec<(usize, Vec<u64>)>> = Mutex::new(Vec::new());
static BUILT: AtomicUsize = AtomicUsize::new(0);
extern "system" fn map_asked<const WHICH: usize, const N: usize>(call: *const *mut u64) {
    let asked = args::<N>(call.cast()).to_vec();
    MAP_ASKED.lock().unwrap().push((WHICH, asked));
}
extern "system" fn building(number: u32, place: *mut [f32; 4], name: *mut u64) {
    if number == 0x77 && BUILT.load(SeqCst) == 1 {
        unsafe {
            place.write([10.0, 20.0, 30.0, 0.0]);
            name.write(0xB1D6);
        }
    }
}
extern "system" fn building_at(call: *const *mut u64) {
    let [_, _, name] = args::<3>(call.cast());
    let there = name == 0xB1D6 && BUILT.load(SeqCst) == 1;
    answer(call, if there { 0x77 } else { 0 });
}

/// The conversations of the game, and what was asked: which call, which
/// conversation, with what.
static TALKING: AtomicUsize = AtomicUsize::new(0);
static TALK_ASKED: Mutex<Vec<(u8, u64, u64, u64)>> = Mutex::new(Vec::new());
fn talk_with(id: u32) -> Option<*mut u8> {
    let all = TALKING.load(SeqCst) as *mut u8;
    let count = unsafe { all.add(0xB78).cast::<i32>().read() } as usize;
    (0..count)
        .map(|i| unsafe { all.add(0xA58 + i * 8).cast::<*mut u8>().read() })
        .find(|t| unsafe { t.add(0x188).cast::<u32>().read() } == id)
}
fn new_talk(id: u32) -> *mut u8 {
    let all = TALKING.load(SeqCst) as *mut u8;
    let talk = zeroed(0x220);
    unsafe {
        put(talk, 0x188, id);
        put(talk, 0x19C, 1i32);
        let count = all.add(0xB78).cast::<i32>().read();
        put(all, 0xA58 + count as usize * 8, talk);
        put(all, 0xB78, count + 1);
    }
    talk
}
extern "system" fn talk_make(call: *const *mut u64) {
    let [id] = args::<1>(call.cast());
    TALK_ASKED.lock().unwrap().push((0, id, 0, 0));
    new_talk(id as u32);
    answer(call, 1);
}
extern "system" fn talk_role(call: *const *mut u64) {
    let [id, who, _, role] = args::<4>(call.cast());
    TALK_ASKED.lock().unwrap().push((1, id, who, role));
}
extern "system" fn talk_run(call: *const *mut u64) {
    let [id] = args::<1>(call.cast());
    let talk = talk_with(id as u32).unwrap();
    unsafe { put(talk, 0x19C, 6i32) };
    answer(call, 1);
}
extern "system" fn talk_end(call: *const *mut u64) {
    let [id, 0, 0] = args::<3>(call.cast()) else {
        panic!("at once");
    };
    TALK_ASKED.lock().unwrap().push((2, id, 0, 0));
    unsafe { put(TALKING.load(SeqCst) as *mut u8, 0xB78, 0i32) };
}
extern "system" fn talk_go(talk: *mut u8, line: u32) {
    let id = unsafe { talk.add(0x188).cast::<u32>().read() };
    TALK_ASKED
        .lock()
        .unwrap()
        .push((3, id.into(), line.into(), 0));
    unsafe { put(talk, 0x1E4, line) };
}

/// What the game knows about doors that are things: key and that.
static DOOR_RECORDS: Mutex<Vec<(u32, u64, usize)>> = Mutex::new(Vec::new());
extern "system" fn door_part(number: u32) -> *const u8 {
    let all = DOOR_RECORDS.lock().unwrap();
    let Some(one) = all.iter().find(|r| r.0 == number) else {
        return std::ptr::null();
    };
    let part = zeroed(0x80);
    unsafe { put(part, 0x40, one.2) };
    part
}
extern "system" fn door_by(door: u64) -> *const u8 {
    let records = DOOR_RECORDS.lock().unwrap();
    if let Some(one) = records.iter().find(|r| r.1 == door) {
        return one.2 as *const u8;
    }
    let there = DOORS.lock().unwrap().contains(&door);
    if there {
        0x10 as *const u8
    } else {
        std::ptr::null()
    }
}
extern "system" fn door_order<const WHICH: usize>(call: *const *const u64) {
    // As many as each of them has.
    let args = unsafe { std::slice::from_raw_parts(*call, [4, 5, 2, 2][WHICH]) };
    let mut with = [0; 4];
    with[..args.len() - 1].copy_from_slice(&args[1..]);
    DOOR_ORDERS.lock().unwrap().push((WHICH, args[0], with));
}

/// Somebody the police keep nothing about.
const NO_RECORD: u64 = 0xF00;
/// Who has how many stars.
static STARS: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
extern "system" fn stars(call: *const *mut u64) {
    let [who, _] = args::<2>(call.cast());
    let stars = STARS.lock().unwrap();
    answer(call, stars.iter().find(|s| s.0 == who).map_or(0, |s| s.1));
}
extern "system" fn set_stars(call: *const *const u64) {
    let [who, _, to] = args::<3>(call);
    let mut stars = STARS.lock().unwrap();
    stars.retain(|s| s.0 != who);
    stars.push((who, to as u32));
}
extern "system" fn score(call: *const *mut u64) {
    let [who] = args::<1>(call.cast());
    let stars = STARS.lock().unwrap();
    let score = stars.iter().find(|s| s.0 == who).map_or(0, |s| s.1 * 100);
    answer(call, if who == NO_RECORD { u32::MAX } else { score });
}
extern "system" fn no_stars(call: *const *const u64) {
    let [who, _] = args::<2>(call);
    STARS.lock().unwrap().retain(|s| s.0 != who);
}

/// The markers there are, and what was said about each.
#[derive(Clone, Debug, PartialEq)]
struct TestMark {
    id: u32,
    style: u32,
    place: [f32; 3],
    round: f32,
    said: Vec<(usize, u32)>,
}
static MARKS: Mutex<Vec<TestMark>> = Mutex::new(Vec::new());
static LAST_MARK: AtomicU32 = AtomicU32::new(100);
fn add_mark(style: u32, place: [f32; 3], round: f32) -> u32 {
    let id = LAST_MARK.fetch_add(1, SeqCst);
    MARKS.lock().unwrap().push(TestMark {
        id,
        style,
        place,
        round,
        said: Vec::new(),
    });
    id
}
fn with_mark(id: u32, then: impl FnOnce(&mut TestMark)) -> u32 {
    let mut marks = MARKS.lock().unwrap();
    let mark = marks.iter_mut().find(|m| m.id == id);
    mark.map(then).is_some().into()
}
extern "system" fn mark_at(style: u32, place: *const [f32; 3]) -> u32 {
    add_mark(style, unsafe { place.read() }, 0.0)
}
extern "system" fn mark_on(style: u32, who: *const u64) -> u32 {
    let at = unsafe { (who.read() as *const u8).add(0x70).cast::<[f32; 3]>() };
    add_mark(style, unsafe { at.read() }, 0.0)
}
extern "system" fn mark_area(style: u32, area: u32, _: u8) -> u32 {
    assert_eq!(area, 0xA2EA);
    add_mark(style, [1.0, 2.0, 3.0], 0.0)
}
extern "system" fn area_ends(call: *const *const u64) {
    let [area, low, high] = args::<3>(call);
    assert_eq!((area, low % 16, high % 16), (0xA2EA, 0, 0));
    unsafe {
        (low as *mut [f32; 4]).write([-10.0, 0.0, 0.0, 0.0]);
        (high as *mut [f32; 4]).write([50.0, 20.0, 5.0, 0.0]);
    }
}
extern "system" fn mark_round(style: u32, place: *const [f32; 3], round: f32) -> u32 {
    add_mark(style, unsafe { place.read() }, round)
}
extern "system" fn mark_say<const WHAT: usize>(id: u32, what: u32) -> u32 {
    with_mark(id, |m| m.said.push((WHAT, what)))
}
extern "system" fn mark_scale(id: u32, scale: f32) -> u32 {
    with_mark(id, |m| m.said.push((10, scale.to_bits())))
}
extern "system" fn mark_place(out: *mut [f32; 4], id: u32) {
    with_mark(id, |m| {
        let [x, y, z] = m.place;
        unsafe { out.write([x, y, z, 0.0]) }
    });
}
extern "system" fn move_mark(id: u32, place: *const [f32; 3]) -> u32 {
    with_mark(id, |m| m.place = unsafe { place.read() })
}
/// The number where the game has it: such a one is never freed here.
extern "system" fn find_mark(id: u32) -> *mut u8 {
    if with_mark(id, |_| {}) == 0 {
        return std::ptr::null_mut();
    }
    let mark = zeroed(0x200);
    unsafe { put(mark, 0x140, id) };
    mark
}
extern "system" fn zeroed_for(size: usize) -> *mut u8 {
    zeroed(size)
}
/// The game's notices: title and words of each.
static NOTICES: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
extern "system" fn feeds() -> usize {
    0xFEED
}
extern "system" fn feed_base(new: *mut u8, kind: u32, _: *const usize, class: usize) {
    assert_eq!((kind, class), (0xC, 0));
    // What the real one leaves unset must not reach the game.
    unsafe { new.write_bytes(0xCC, 0xC4) };
    unsafe { new.add(0x30).write_bytes(0, 0x28) };
}
extern "system" fn feed_picture(at: *mut u8) {
    unsafe { at.write_bytes(0, 0x38) };
}
extern "system" fn copy_words(text: *const i8, len: i32) -> *const i8 {
    assert_eq!(len, -1);
    unsafe { std::ffi::CStr::from_ptr(text) }
        .to_owned()
        .into_raw()
}
/// The game's list of controls, as many as fit in what is asked of it.
static PAD: AtomicUsize = AtomicUsize::new(0);
const CONTROLS: usize = 40;
extern "system" fn the_pad(_: u32) -> usize {
    PAD.load(SeqCst)
}

extern "system" fn post_feed(all: usize, kind: u32, new: *const u8) -> i32 {
    assert_eq!((all, kind), (0xFEED, 0xC));
    let game = GAME.load(SeqCst);
    let number = |at: usize| unsafe { new.add(at).cast::<u32>().read_unaligned() };
    let long = |at: usize| unsafe { new.add(at).cast::<u64>().read_unaligned() };
    let words = |at: usize| {
        let text = unsafe { std::ffi::CStr::from_ptr(long(at) as *const i8) };
        text.to_str().unwrap().to_string()
    };
    assert_eq!(long(0), (game + 0x63A_7C80) as u64);
    assert_eq!(long(0x10), (game + 0x61C_9A18) as u64);
    assert_eq!((number(0x48), number(0x4C)), (0xC, 6.0f32.to_bits()));
    assert_eq!(long(0x58), 0x2B1E_7A73_8B07_F219);
    assert_eq!([0x90, 0xA0].map(number), [0; 2]);
    assert!((0xB0..0xC4).step_by(4).all(|at| number(at) == 0));
    NOTICES.lock().unwrap().push((words(0x98), words(0xA8)));
    1
}
extern "system" fn new_mark(_all: *mut u8, style: u32, at: *mut *mut u8) -> *mut u8 {
    let game = GAME.load(SeqCst);
    unsafe {
        let own = std::mem::replace(&mut *at, std::ptr::null_mut());
        let kind = own.cast::<usize>().read() - game;
        let id = if kind == 0x66E_0090 {
            assert_eq!(own.add(8).cast::<u16>().read(), 0x168);
            add_mark(style, own.add(0x10).cast::<[f32; 3]>().read(), 0.0)
        } else {
            assert_eq!(kind, 0x662_47C0);
            assert_eq!(own.add(0x10).cast::<u64>().read(), 1 << 32);
            assert_eq!(own.add(0x40).cast::<[u8; 3]>().read(), [0x68, 1, 2]);
            let round = own.add(0x30).cast::<[f32; 4]>().read();
            assert_eq!(round, [round[0]; 4]);
            add_mark(style, own.add(0x20).cast::<[f32; 3]>().read(), round[0])
        };
        find_mark(id)
    }
}
extern "system" fn drop_mark(_all: *mut u8, mark: *mut u8) {
    let id = unsafe { mark.add(0x140).cast::<u32>().read() };
    MARKS.lock().unwrap().retain(|m| m.id != id);
}

/// Weapons in right hands, whether they are shown, and who burns.
static GUNS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
/// What people have on their back, who and which.
static WORN: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static SHOWN_GUNS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static FIRES: Mutex<Vec<u64>> = Mutex::new(Vec::new());
extern "system" fn gun(call: *const *mut u64) {
    let [who, _, hand] = args::<3>(call.cast());
    let guns = GUNS.lock().unwrap();
    let worn = WORN.lock().unwrap();
    let list = if hand == 0 { &guns } else { &worn };
    let gun = list.iter().find(|g| g.0 == who && matches!(hand, 0 | 9));
    let back = gun.map_or([0, 0], |g| [g.1, 1]);
    unsafe { (*call.add(1)).cast::<[u64; 2]>().write(back) };
}
/// One store with one till, near everything.
extern "system" fn store_near(call: *const *mut u64) {
    let [_, _, reach, a, b] = args::<5>(call.cast());
    assert_eq!((float(reach), a, b), (40.0, 0, 0));
    answer(call, 0xD189_66BE);
}
extern "system" fn store_state(call: *const *mut u64) {
    let [store, about] = args::<2>(call.cast());
    assert_eq!(store, 0xD189_66BE);
    unsafe { put(about as *mut u8, 0x1C, 2u32) };
    answer(call, 1);
}
extern "system" fn store_has(call: *const *mut u64) {
    let [_, kind] = args::<2>(call.cast());
    answer(call, u32::from(kind == 2));
}
extern "system" fn store_read(call: *const *mut u64) {
    let [_, till, about] = args::<3>(call.cast());
    let kind = unsafe { (about as *const *const u32).read().add(6).read() };
    assert_eq!((till, kind), (0, 0x4DA0_B18B));
    unsafe { put(about as *mut u8, 8, [382u32, 200, 0, 0, 5]) };
    answer(call, 1);
}
/// Which holsters are shown or not: who, where, whether.
static HOLSTERS: Mutex<Vec<(u64, u64, u64)>> = Mutex::new(Vec::new());
extern "system" fn show_holster(call: *const *const u64) {
    let [who, _, place, on] = args::<4>(call);
    HOLSTERS.lock().unwrap().push((who, place, on));
}
static TINTS: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
fn tints() -> Vec<(u64, u64)> {
    TINTS.lock().unwrap().clone()
}
extern "system" fn tint(call: *const *mut u64) {
    let [thing, _] = args::<2>(call.cast());
    let tint = tints().iter().rfind(|t| t.0 == thing).map_or(0, |t| t.1);
    answer(call, tint as u32);
}
extern "system" fn set_tint(call: *const *const u64) {
    let [thing, _, which] = args::<3>(call);
    TINTS.lock().unwrap().push((thing, which));
}
extern "system" fn no_weapon(_: u32) -> *const u8 {
    std::ptr::null()
}
extern "system" fn show_gun(call: *const *const u64) {
    let [who, _, on, a, b] = args::<5>(call);
    assert_eq!((a, b), (0, 0));
    SHOWN_GUNS.lock().unwrap().push((who, on));
}
extern "system" fn on_fire(call: *const *mut u64) {
    let [who, _] = args::<2>(call.cast());
    answer(call, FIRES.lock().unwrap().contains(&who).into());
}
extern "system" fn start_fire(call: *const *const u64) {
    let [who, _, size, a, b] = args::<5>(call);
    assert_eq!((float(size), a, b), (1.0, 0, 0));
    FIRES.lock().unwrap().push(who);
}
extern "system" fn stop_fire(call: *const *const u64) {
    let [who, ..] = args::<4>(call);
    FIRES.lock().unwrap().retain(|f| *f != who);
}
extern "system" fn object_by(handle: *const u64) -> u64 {
    let at = unsafe { handle.read() };
    if GONE_THINGS.lock().unwrap().contains(&at) {
        0
    } else {
        at
    }
}
extern "system" fn object_send(
    order: *const u8,
    done: *const [usize; 4],
    _: usize,
    _: usize,
    _: usize,
) -> i32 {
    let [data, call, ..] = unsafe { done.read() };
    let number = unsafe { (data as *const u32).read() };
    let place = unsafe { order.cast::<Matrix>().read() };
    // Written by the game's own code.
    assert_eq!(unsafe { order.add(0x50).cast::<u64>().read() }, BOTTLE);
    ORDERED_THINGS.lock().unwrap().push((call, number, place));
    7
}
extern "system" fn object_room(_: usize, a: u8, b: u8, c: u8) -> u8 {
    assert_eq!((a, b, c), (0, 0, 0));
    1
}
extern "system" fn remove_object(thing: u64, how: u8) {
    assert_eq!(how, 0);
    GONE_THINGS.lock().unwrap().push(thing);
}
extern "system" fn collision(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 5) };
    NO_BUMPS.lock().unwrap().push((args[0], args[2]));
}

/// Hits, shots, explosions and damage, as they reach the game.
static DEAD: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static HEALTHS: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());
static HURTS: Mutex<Vec<Harm>> = Mutex::new(Vec::new());
static OWN_HITS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static OWN_SHOTS: AtomicU32 = AtomicU32::new(0);
static OWN_BLASTS: AtomicU32 = AtomicU32::new(0);
static EXPLODED: Mutex<Vec<(u64, f32, f32)>> = Mutex::new(Vec::new());
static FIRED: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
static CARS: Mutex<Vec<(u64, Hurt)>> = Mutex::new(Vec::new());
static CAN_FALL: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
static GAME: AtomicUsize = AtomicUsize::new(0);

/// Victim, attacker, how much, weapon, bone and flags.
type Harm = (usize, usize, f32, u32, u32, u64);

fn id_of(person: usize) -> u32 {
    unsafe { ((person + 0x9C) as *const u32).read() }
}
fn args<const M: usize>(call: *const *const u64) -> [u64; M] {
    unsafe { (*call).cast::<[u64; M]>().read() }
}
fn float(v: u64) -> f32 {
    f32::from_bits(v as u32)
}
extern "system" fn life(id: u32) -> u32 {
    if DEAD.lock().unwrap().contains(&id) {
        5
    } else {
        1
    }
}
extern "system" fn health(person: usize) -> f32 {
    let all = HEALTHS.lock().unwrap();
    all.iter().find(|h| h.0 == person).map_or(200.0, |h| h.1)
}
extern "system" fn most_health(_: usize) -> f32 {
    200.0
}
extern "system" fn set_health(call: *const *const u64) {
    let [who, _, to, _, _, as_harm, _] = args::<7>(call);
    assert_eq!(as_harm == 1, to == 0);
    if to == 0 {
        DEAD.lock().unwrap().push(id_of(who as usize));
    }
    let mut all = HEALTHS.lock().unwrap();
    all.retain(|h| h.0 != who as usize);
    all.push((who as usize, to as f32));
}
extern "system" fn revive(call: *const *const u64) {
    let id = id_of(args::<1>(call)[0] as usize);
    DEAD.lock().unwrap().retain(|d| *d != id);
}
extern "system" fn can_fall(call: *const *const u64) {
    let [who, _, can] = args::<3>(call);
    CAN_FALL.lock().unwrap().push((who, can));
}
extern "system" fn hurt(
    victim: usize,
    attacker: usize,
    amount: f32,
    weapon: *const [u32; 6],
    bone: u32,
    flags: u64,
) {
    let weapon = unsafe { (*weapon)[1] };
    let harm = (victim, attacker, amount, weapon, bone, flags);
    HURTS.lock().unwrap().push(harm);
}
extern "system" fn hit_bone(out: *mut u32, place: u64) {
    unsafe { out.write(place as u32) }
}
/// The rest of the hit function: only what is not refused gets there.
extern "system" fn own_hit(sum: *const u8, result: *const u8) -> u8 {
    assert!(!result.is_null());
    let victim = unsafe { sum.add(0x20).cast::<usize>().read() };
    OWN_HITS.lock().unwrap().push(victim);
    1
}
extern "system" fn own_shot(_: usize, _: usize) {
    OWN_SHOTS.fetch_add(1, SeqCst);
}
extern "system" fn own_blast(_: usize, how: u8, kind: u32) -> u64 {
    assert_eq!((how, kind), (1, 2));
    OWN_BLASTS.fetch_add(1, SeqCst);
    77
}
/// As the game does it: through the function for all explosions.
fn blow_up(owner: u64, x: f32) -> u64 {
    blow_up_at(owner, [x, 60.0])
}
fn blow_up_at(owner: u64, [x, y]: [f32; 2]) -> u64 {
    let what = zeroed(0x80);
    unsafe {
        put(what, 0, 4i32);
        put(what, 0x10, [x, y, 7.0, 0.0f32]);
        put(what, 0x28, owner);
        put(what, 0x3C, 1.0f32);
        put(what, 0x48, 0.5f32);
        put(what, 0x54, 1u8);
        let blast: extern "system" fn(*const u8, u8, u32) -> u64 =
            std::mem::transmute(GAME.load(SeqCst) + 0x1C5_81A0);
        blast(what, 1, 2)
    }
}
extern "system" fn explode(call: *const *const u64) {
    let [xy, _, kind, scale, heard, unseen, _] = args::<7>(call);
    assert_eq!((kind, heard, unseen), (4, 1, 0));
    EXPLODED.lock().unwrap().push((0, float(xy), float(scale)));
    blow_up(0, float(xy));
}
extern "system" fn explode_as(call: *const *const u64) {
    let [owner, _, xy, _, kind, scale, ..] = args::<9>(call);
    assert_eq!(kind, 4);
    let now = (owner, float(xy), float(scale));
    EXPLODED.lock().unwrap().push(now);
}
extern "system" fn fire(call: *const *const u64) {
    let all = args::<12>(call);
    assert_eq!((all[4], float(all[10])), (0, -1.0), "no harm");
    FIRED.lock().unwrap().push((all[7], all[6] as u32));
}
fn car_of(who: u64) -> Hurt {
    let cars = CARS.lock().unwrap();
    cars.iter()
        .find(|c| c.0 == who)
        .map_or_else(Hurt::default, |c| c.1)
}
fn change_car(who: u64, by: impl FnOnce(&mut Hurt)) {
    let mut now = car_of(who);
    by(&mut now);
    let mut cars = CARS.lock().unwrap();
    cars.retain(|c| c.0 != who);
    cars.push((who, now));
}
extern "system" fn part<const I: usize>(call: *const *mut u64) {
    let who = unsafe { (*call).read() };
    let part = f32::from(car_of(who).parts[I]) / 255.0;
    answer(call, part.to_bits());
}
extern "system" fn set_part<const I: usize>(call: *const *const u64) {
    let [who, _, to] = args::<3>(call);
    change_car(who, |c| c.parts[I] = (float(to) * 255.0).round() as u8);
}
extern "system" fn wrecked(call: *const *mut u64) {
    answer(call, car_of(unsafe { (*call).read() }).wrecked.into());
}
extern "system" fn wreck(call: *const *const u64) {
    change_car(args::<1>(call)[0], |c| c.wrecked = true);
}
extern "system" fn tyre_flat(call: *const *mut u64) {
    let [who, _, tyre] = args::<3>(call.cast());
    answer(call, (car_of(who).tyres >> tyre & 1).into());
}
extern "system" fn flatten(call: *const *const u64) {
    let [who, _, tyre] = args::<3>(call);
    change_car(who, |c| c.tyres |= 1 << tyre);
}
extern "system" fn mend_tyre(call: *const *const u64) {
    let [who, _, tyre] = args::<3>(call);
    change_car(who, |c| c.tyres &= !(1 << tyre));
}

/// What plays in every car, and what was asked of it.
static RADIO_OF: AtomicUsize = AtomicUsize::new(0);
static TUNED: Mutex<Vec<(u64, u32, u32)>> = Mutex::new(Vec::new());
extern "system" fn radio_of(_: usize) -> usize {
    RADIO_OF.load(SeqCst)
}
extern "system" fn tune(call: *const *const u64) {
    let [who, _, wish] = args::<3>(call);
    let wish = |at: usize| unsafe { (wish as *const u8).add(at).cast::<u32>().read() };
    assert_eq!((wish(8), wish(0x24), wish(0x30) >> 8 & 1), (8, u32::MAX, 1));
    TUNED.lock().unwrap().push((who, wish(0xC), wish(0x1C)));
}
/// Trains: what was asked, those that are on their way, and carriages by number.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rail {
    Order(u32, [f32; 3], [f32; 2]),
    Run(u64, f32),
    Put(u64, [f32; 3], f32),
    Away(usize),
}
static RAILS: Mutex<Vec<Rail>> = Mutex::new(Vec::new());
static TRAIN_WAITS: Mutex<Vec<(usize, i32)>> = Mutex::new(Vec::new());
static CARRIAGES: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());
extern "system" fn carriage_of(number: u32) -> usize {
    let all = CARRIAGES.lock().unwrap();
    all.iter().find(|c| c.0 == number).map_or(0, |c| c.1)
}
/// The carriages of a train in their order, and who stands on what.
static COACHES: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static STANDS_ON: Mutex<Vec<(u32, usize, u64)>> = Mutex::new(Vec::new());
extern "system" fn first_carriage(one: usize) -> usize {
    let train = COACHES.lock().unwrap();
    if train.contains(&one) { train[0] } else { one }
}
extern "system" fn next_carriage(first: usize, n: u8) -> usize {
    let train = COACHES.lock().unwrap();
    assert_eq!(train.first(), Some(&first));
    train.get(usize::from(n)).copied().unwrap_or(0)
}
extern "system" fn ground_part(number: u32) -> usize {
    let all = STANDS_ON.lock().unwrap();
    all.iter().find(|s| s.0 == number).map_or(0, |s| s.1)
}
extern "system" fn by_short(short: u64) -> u64 {
    short
}
extern "system" fn fastened_to(entity: usize) -> usize {
    entity
}
extern "system" fn train_ok(call: *const *mut u64) {
    let [kind] = args::<1>(call.cast());
    answer(call, u32::from(kind == 0x7EA));
}
extern "system" fn train_order_new(order: *mut u8) -> usize {
    assert_eq!(order as usize % 32, 0);
    order as usize
}
extern "system" fn train_order_fill(settings: *const u8, _: usize) {
    let f = |at: usize| unsafe { settings.add(at).cast::<f32>().read() };
    let kind = unsafe { settings.cast::<u32>().read() };
    let place = [f(0x10), f(0x14), f(0x18)];
    RAILS
        .lock()
        .unwrap()
        .push(Rail::Order(kind, place, [f(0x20), f(0x24)]));
}
static TRAIN_TICKET: u16 = 7;
#[allow(clippy::too_many_arguments)]
extern "system" fn train_order_send(
    back: *mut u64,
    _: usize,
    done: *const usize,
    failed: *const usize,
    task: usize,
    number: *mut i32,
    _: usize,
    _: usize,
) {
    assert_eq!((done as usize % 16, task), (0, 0));
    unsafe {
        type End = extern "system" fn(*const usize, usize);
        let end: End = std::mem::transmute(failed.add(12).read());
        end(failed, 0);
        back.write(7);
        back.add(1).write(&raw const TRAIN_TICKET as u64);
        let mut waits = TRAIN_WAITS.lock().unwrap();
        number.write(40 + waits.len() as i32);
        waits.push((done.add(10).read(), number.read()));
    }
}
/// The train that was ordered is there.
fn arrives(first: *mut u8) {
    let (call, number) = TRAIN_WAITS.lock().unwrap().pop().expect("no train ordered");
    let call: extern "system" fn(usize, usize, i32, *mut u8) = unsafe { std::mem::transmute(call) };
    call(0, 0, number, first);
}
extern "system" fn run_train(call: *const *const u64) {
    let [who, _, speed] = args::<3>(call);
    let mut rails = RAILS.lock().unwrap();
    let run = Rail::Run(who, f32::from_bits(speed as u32));
    if rails.last() != Some(&run) {
        rails.push(run);
    }
}
extern "system" fn put_train(call: *const *const u64) {
    let [who, _, xy, z, heading] = args::<5>(call);
    let place = [xy as u32, (xy >> 32) as u32, z as u32].map(f32::from_bits);
    let heading = f32::from_bits(heading as u32);
    RAILS.lock().unwrap().push(Rail::Put(who, place, heading));
}
extern "system" fn remove_train(first: usize) {
    RAILS.lock().unwrap().push(Rail::Away(first));
    DELETED.lock().unwrap().push(first as u64);
}
type OnGlass = (u32, u8, [f32; 4], [f32; 4]);
static GLASS_HITS: Mutex<Vec<OnGlass>> = Mutex::new(Vec::new());
extern "system" fn hit_glass(pane: u32, how: u8, at: &[f32; 4], push: &[f32; 4], _: u64) {
    GLASS_HITS.lock().unwrap().push((pane, how, *at, *push));
}
/// Three panes: one broken, one without a shape, one whole.
fn panes(game: *mut u8, place: [f32; 3]) {
    let all = zeroed(3 * 0x410);
    unsafe {
        for (pane, shape, gone) in [(0, 1usize, 1u8), (1, 0, 0), (2, 1, 0)] {
            put(all, pane * 0x410 + 0x60, place);
            put(all, pane * 0x410 + 0x360, shape);
            put(all, pane * 0x410 + 0x390, gone);
        }
        put(game, 0xA95_86A0, all as usize);
        put(game, 0xA95_86A8, 3u16);
    }
}
/// The part with how marked people look, and what was set of it.
static LOOKS_PART: AtomicUsize = AtomicUsize::new(0);
extern "system" fn looks_of(_: u32) -> usize {
    LOOKS_PART.load(SeqCst)
}
static SKIN_PART: AtomicUsize = AtomicUsize::new(0);
extern "system" fn wet_of(_: u32) -> usize {
    SKIN_PART.load(SeqCst)
}
static LEVELS: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());
extern "system" fn set_level(who: usize, level: f32) {
    LEVELS.lock().unwrap().push((who, level));
}
static BLED: Mutex<Vec<(usize, Blood)>> = Mutex::new(Vec::new());
extern "system" fn bleed(who: usize, pack: u32, a: f32, b: f32, x: u8, y: u8, z: u8) {
    let flags = [x, y, z].map(|f| f != 0);
    let how = [a, b];
    BLED.lock().unwrap().push((who, Blood { pack, how, flags }));
}
extern "system" fn wash(who: usize) {
    BLED.lock().unwrap().push((who, Blood::default()));
}
/// Who was hurt by whom: always yes here.
extern "system" fn hurt_by(asked: &[*mut u64; 2]) {
    unsafe { asked[1].write(1) };
}
static DONE: AtomicUsize = AtomicUsize::new(0);
extern "system" fn done_by(_: u32) -> usize {
    DONE.load(SeqCst)
}
static HONKS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
extern "system" fn horn_sounds(car: usize) -> u8 {
    HONKS.lock().unwrap().contains(&car).into()
}
extern "system" fn horn(car: usize, how: u32, long: i32) {
    assert_eq!((how, long), (0, 10_000));
    HONKS.lock().unwrap().push(car);
}
extern "system" fn no_horn(car: usize, _: u32) {
    HONKS.lock().unwrap().retain(|c| *c != car);
}
/// Weapons handed out: which ones, and why.
static HANDED: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
extern "system" fn hand(call: *const *const u64) {
    let [_, _, which, why] = args::<4>(call);
    HANDED.lock().unwrap().push((which, why));
}
/// What is set for whom: person, which one, on.
static FLAGS_SET: Mutex<Vec<(u64, u64, u64)>> = Mutex::new(Vec::new());
extern "system" fn put_flag(call: *const *const u64) {
    let [who, _, which, on] = args::<4>(call);
    let mut all = FLAGS_SET.lock().unwrap();
    all.retain(|f| (f.0, f.1) != (who, which));
    all.push((who, which, on));
}
extern "system" fn get_flag(call: *const *mut u64) {
    let [who, _, which] = args::<3>(call.cast());
    let all = FLAGS_SET.lock().unwrap();
    let on = all.iter().find(|f| (f.0, f.1) == (who, which));
    answer(call, on.map_or(0, |f| f.2 as u32));
}
/// The song of the only station, in seconds, and where it was moved.
static SONG: Mutex<[f64; 2]> = Mutex::new([0.0; 2]);
static SONG_MOVED: Mutex<Vec<(u64, f32)>> = Mutex::new(Vec::new());
extern "system" fn station_by(_: usize, name: u32) -> usize {
    if name == 0x4AEC_77DA {
        the_station()
    } else {
        0
    }
}
extern "system" fn plays(station: usize) -> usize {
    assert_eq!(station, the_station());
    0x52
}
/// The only station; what it has lined up is written by `line_up`.
fn the_station() -> usize {
    static ONE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *ONE.get_or_init(|| zeroed(0x700) as usize)
}
/// Something with a name, as the game has its data.
fn data(name: u32) -> *mut u8 {
    let one = zeroed(0x20);
    unsafe { put(one, 8, name) };
    one
}
/// The kind of everything here, and which songs.
const SORT: u32 = 0x5011;
fn line_up(songs: &[u32]) {
    let station = the_station() as *mut u8;
    let line = zeroed(0x100);
    // One that is over, and something said.
    let all = [(9, 6u32, 1u32), (9, 5, 2)].into_iter();
    let all: Vec<_> = all.chain(songs.iter().map(|s| (*s, 5, 1))).collect();
    for (at, (song, state, what_for)) in all.iter().enumerate() {
        let one = zeroed(0x300);
        unsafe {
            put(one, 0x54, *state);
            put(one, 0x90, *what_for);
            put(one, 0x2F0, [data(SORT), data(*song)]);
            put(line, at * 8, one);
        }
    }
    unsafe {
        put(station, 0x18, line);
        put(station, 0x14, all.len() as u32);
    }
}
extern "system" fn pick_own(_: usize, request: *mut u8) {
    unsafe {
        put(request, 0x10, [data(0xAD), data(0xADD)]);
        put(request, 0x44, 0x101u16);
    }
}
extern "system" fn data_by(_: usize, name: u32, of: u32) -> *mut u8 {
    assert_eq!(of, if name == SORT { 0x1C } else { 0xF });
    if name == 0xBAD {
        std::ptr::null_mut()
    } else {
        data(name)
    }
}
extern "system" fn song_at(_: usize) -> f64 {
    SONG.lock().unwrap()[0]
}
extern "system" fn song_long(_: usize) -> f64 {
    SONG.lock().unwrap()[1]
}
extern "system" fn move_song(call: *const *const u64) {
    let [station, at] = args::<2>(call);
    SONG_MOVED
        .lock()
        .unwrap()
        .push((station, f32::from_bits(at as u32)));
}
static SAID: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
static LAST_SAID: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
static NATIVE_FOCUS: AtomicUsize = AtomicUsize::new(0);
extern "system" fn interaction_target(call: *const *mut u64) {
    let target = NATIVE_FOCUS.load(SeqCst);
    if target != 0 {
        let [_, out, _, _] = args::<4>(call.cast());
        unsafe {
            (out as *mut [u64; 2]).write([target as u64, 1]);
        }
    }
    answer(call, u32::from(target != 0));
}
extern "system" fn last_words(call: *const *mut u64) {
    let [who] = args::<1>(call.cast());
    let all = LAST_SAID.lock().unwrap();
    answer(call, all.iter().find(|s| s.0 == who).map_or(0, |s| s.1));
}
extern "system" fn say_words(call: *const *const u64) {
    let [who, _, wish] = args::<3>(call);
    let wish = |at: usize| unsafe { (wish as *const u8).add(at).cast::<u32>().read() };
    assert_eq!(
        (wish(0x18), wish(0x1C), wish(0x44)),
        (u32::MAX, 0xA7D9_38A5, 0x1_0101)
    );
    SAID.lock().unwrap().push((who, wish(0x10)));
}
/// Every car has the same dirt on it.
static CAR_SKIN: AtomicUsize = AtomicUsize::new(0);
extern "system" fn skin_of(_: u32) -> usize {
    CAR_SKIN.load(SeqCst)
}
extern "system" fn set_dirt<const AT: usize>(call: *const *const u64) {
    let [_, _, to] = args::<3>(call);
    unsafe { put(CAR_SKIN.load(SeqCst) as *mut u8, AT, float(to)) };
}
extern "system" fn repair(call: *const *const u64) {
    let [who] = args::<1>(call);
    change_car(who, |c| *c = Hurt::default());
    let known = DENTABLE.lock().unwrap();
    if known.iter().any(|d| d.vehicle as u64 == who) {
        MENDED.lock().unwrap().push(who);
        let off = GROUPS.load(SeqCst) as *mut i16;
        unsafe { off.write_bytes(0, SHED_GROUPS) };
    }
}
extern "system" fn window_whole(call: *const *mut u64) {
    let [who, _, window] = args::<3>(call.cast());
    answer(call, (!car_of(who).windows >> window & 1).into());
}
extern "system" fn no_window(call: *const *const u64) {
    let [who, _, window] = args::<3>(call);
    change_car(who, |c| c.windows |= 1 << window);
}
static PARTS_BROKEN: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
extern "system" fn break_part(call: *const *const u64) {
    let [who, _, part] = args::<3>(call);
    PARTS_BROKEN.lock().unwrap().push((who, part));
}

/// The game's own steps: it moves now, and is off its base when that was asked.
extern "system" fn set_loose(body: *mut u8, how: *const [u8; 24]) {
    let how = unsafe { how.read() };
    let part = u64::from_le_bytes(how[8..16].try_into().unwrap());
    assert_eq!((part, how[16]), (0xFFFF_FFFF_0000_0000, 0xB));
    unsafe {
        put(body, 0x156, 1u8);
        put(body, 0x1B8, how[17]);
    }
}
static PARTS_WORN: Mutex<Vec<(usize, i64, f32)>> = Mutex::new(Vec::new());
extern "system" fn wear_part(body: usize, group: i64, health: f32, _: u64, _: u32, _: u8) {
    PARTS_WORN.lock().unwrap().push((body, group, health));
}
// Only the synthetic fence has a velocity. The push_of stub ignores the body.
extern "system" fn test_physics(id: u32) -> *const u8 {
    if id == (0x6_0000 | 0x8_0023) {
        std::ptr::dangling()
    } else {
        std::ptr::null()
    }
}
extern "system" fn push_of(_physics: *const u8, out: *mut [f32; 4]) {
    unsafe { out.write([3.0, 4.0, 0.0, 0.0]) };
}
static PUSHES: Mutex<Vec<(u64, usize, f32)>> = Mutex::new(Vec::new());
extern "system" fn set_push<const SPIN: usize>(call: *const *const u64) {
    let [who, _, xy, _] = args::<4>(call);
    let x = f32::from_bits(xy as u32);
    PUSHES.lock().unwrap().push((who, SPIN, x));
}

/// The story's scripts: which one runs, and which of them still do.
static THREAD: AtomicU32 = AtomicU32::new(0);
static LIVE_THREADS: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static PUT_THINGS: Mutex<Vec<(u64, [f32; 4])>> = Mutex::new(Vec::new());
extern "system" fn this_thread() -> u32 {
    THREAD.load(SeqCst)
}
extern "system" fn thread_lives(call: *const *mut u64) {
    let thread = unsafe { (*call).read() } as u32;
    answer(call, LIVE_THREADS.lock().unwrap().contains(&thread).into());
}
extern "system" fn nothing(_: usize) {}
extern "system" fn put_thing<const TURNED: bool>(call: *const *const u64) {
    let [who, _, xy, z, h, ..] = args::<8>(call);
    let h = if TURNED { float(h) } else { 0.0 };
    let to = [float(xy), float(xy >> 32), float(z), h];
    PUT_THINGS.lock().unwrap().push((who, to));
}
/// The wheels of the one car that has any: its number, and the part.
static SMOKING: Mutex<(u32, usize)> = Mutex::new((0, 0));
extern "system" fn wheels_of(id: u32) -> usize {
    let (whose, part) = *SMOKING.lock().unwrap();
    if whose == id { part } else { car_wheels(id) }
}
/// What the game's own functions for smoke and noise saw of a wheel.
static SMOKED: Mutex<Vec<Vec<f32>>> = Mutex::new(Vec::new());
extern "system" fn wheels_smoke(_: usize, _: usize) {
    let how = unsafe { *((SMOKING.lock().unwrap().1 + 0x58) as *const u8) };
    SMOKED.lock().unwrap().push(vec![how.into()]);
}
extern "system" fn wheel_smokes(known: *const u8) {
    let at = |at: usize| unsafe { known.add(at).cast::<f32>().read() };
    let flags = [0x1DC, 0x132, 0xAD].map(|at| unsafe { known.add(at).read() }.into());
    let numbers = [0x8C, 0x90, 0x1E0, 0x1E4, 0x194, 0x160, 0x168].map(at);
    SMOKED.lock().unwrap().push([&flags[..], &numbers].concat());
}
extern "system" fn wheel_sounds(_: usize, _: usize, _: usize, wheel: *const u8, scale: f32) {
    let at = |at: usize| unsafe { wheel.add(at).cast::<f32>().read() };
    let seen = vec![at(0xB64), at(0xB74), at(0xB84), at(0xB90), at(0x14), scale];
    SMOKED.lock().unwrap().push(seen);
}

/// What reached the game's own function that fits shapes.
static FITTED: Mutex<Vec<(usize, u32, usize)>> = Mutex::new(Vec::new());
extern "system" fn fits_shape(body: usize, how: u32, which: usize) {
    FITTED.lock().unwrap().push((body, how, which));
}

/// A car that is being taken apart: the game would take 512 MB of stack for one
/// without parts, and read past the end for a part that is not there.
fn car_in_pieces(mut patch: impl FnMut(usize, &[u8])) {
    use one_world::hook::{in_place_of, unfit};
    let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
    jump.extend((fits_shape as *const () as usize).to_le_bytes());
    patch(0x2_EB40, &jump);
    let fit: extern "system" fn(*const u8, u32, usize) =
        unsafe { std::mem::transmute(in_place_of(0x2_EB40).unwrap()) };
    let [body, moving, other, list] = [0x200, 0x600, 0x600, 0x100].map(zeroed);
    let reached = |which: usize| {
        fit(body, 1, which);
        let seen = std::mem::take(&mut *FITTED.lock().unwrap());
        let through = seen == [(body as usize, 1, which)];
        assert!(through || seen.is_empty());
        assert_eq!(unfit(), u32::from(!through));
        through
    };
    unfit();
    assert!(reached(0), "nothing that moves: the game's own matter");
    unsafe { put(body, 0x170, moving) };
    assert!(!reached(0), "no parts");
    assert!(!reached(0x1000), "nor when asked for some");
    // Two parts in the list, of three there are.
    let entry = |i: usize, from: u16, to: u16, part: u16| unsafe {
        put(list, i * 0x18 + 0xA, [from, to]);
        put(list, i * 0x18 + 0x12, part);
    };
    unsafe {
        put(moving, 0x1D4, 3u16);
        put(moving, 0x154, 2u32);
    }
    assert!(!reached(0), "no list");
    unsafe { put(moving, 0x158, list) };
    entry(0, 0, 4, 0);
    entry(1, 4, 9, 2);
    assert!(reached(0), "whole");
    entry(1, 4, 9, 3);
    assert!(!reached(0), "a part that is not there");
    assert!(reached(0x1000), "which it may not be asked for");
    entry(1, 4, 4, 0xFFFF);
    assert!(reached(0), "an empty one is passed over");
    // The parts may be those of another body.
    unsafe { put(moving, 0x4A0, other) };
    assert!(!reached(0), "that one has none");
    unsafe { put(other, 0x1D4, 1u16) };
    assert!(reached(0));
    unsafe { put(moving, 0x154, u32::MAX) };
    assert!(!reached(0), "no list is this long");
}

/// A burnout: the wheel of our car is read, and the friend's game shows it.
fn tyres_smoke(mut patch: impl FnMut(usize, &[u8])) {
    use one_world::hook::{in_place_of, show_slips, slips};
    let own = [
        (0x4F8_4B90, wheels_smoke as *const () as usize),
        (0x339_F3A0, wheel_smokes as *const () as usize),
        (0x4E_DDE0, wheel_sounds as *const () as usize),
    ];
    let place = own.map(|(at, to)| {
        let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
        jump.extend(to.to_le_bytes());
        patch(at, &jump);
        in_place_of(at).unwrap()
    });
    type Sounds = extern "system" fn(*const u8, usize, *const u8, *const u8, f32);
    let car_smokes: extern "system" fn(usize, *const u8) = unsafe { std::mem::transmute(place[0]) };
    let smokes: extern "system" fn(*const u8) = unsafe { std::mem::transmute(place[1]) };
    let sounds: Sounds = unsafe { std::mem::transmute(place[2]) };
    let seen = || std::mem::take(&mut *SMOKED.lock().unwrap());

    let [car, part, list, wheel] = [0x100, 0x100, 0x10, 0x1400].map(zeroed);
    unsafe {
        put(car, 0x9C, 0x4_0099u32);
        put(part, 0x94, 2i32);
        put(part, 0x98, list);
        // The second place is empty.
        put(list, 0, wheel);
        put(wheel, 0x120, [7u64, 9]);
        put(wheel, 0xB60, [0.0f32, 4.0]);
        put(wheel, 0xB70, [0.0f32, 2.0]);
        put(wheel, 0xB80, [0.0f32, 4.0]);
        put(wheel, 0x1160, car);
        put(wheel, 0x1188, wheel);
        put(wheel, 0x14, 50.0f32);
        put(wheel, 0x11A0, 3i16);
        put(wheel, 0x13B0, [3.0f32, 0.0, 4.0]);
        put(wheel, 0x13C0, [0.0f32, 20.0, 0.0]);
    }
    assert!(unsafe { slips(car) }.is_empty(), "a car without wheels");
    *SMOKING.lock().unwrap() = (0x4_0099, part as usize);
    assert!(unsafe { slips(car) }.is_empty(), "it is in the air");
    unsafe { put(wheel, 0x220, 1u32) };
    let told = unsafe { slips(car) };
    assert_eq!((told.len(), told[0].wheel, told[0].spin), (1, 3, 50.0));
    assert_eq!((told[0].loose(), told[0].ground), (2.5, [7, 9]));
    unsafe { put(wheel, 0x14, f32::NAN) };
    assert!(unsafe { slips(car) }.is_empty(), "no number");
    unsafe {
        put(wheel, 0x14, 50.0f32);
        put(wheel, 0xB60, [0.0f32, 0.5]);
    }
    assert!(unsafe { slips(car) }.is_empty(), "it holds");

    // The copy of it stands still.
    unsafe {
        put(wheel, 0xB60, [0.0f32; 2]);
        put(wheel, 0x14, 0.0f32);
    }
    let known = || {
        let known = zeroed(0x200);
        unsafe {
            put(known, 0x60, [100.0f32, 50.0, 7.0]);
            put(known, 0x80, 3i32);
            put(known, 0x84, 0.5f32);
            put(known, 0xAD, 1u8);
            put(known, 0xB8, car);
            put(known, 0xE0, [0.0f32, 0.0, 1.0]);
        }
        known
    };
    let noise = zeroed(0xB00);
    let all = || {
        car_smokes(0, car);
        smokes(known());
        sounds(noise, 0, part, wheel, 0.5);
        seen()
    };
    let still = [
        vec![0.0],
        vec![0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        vec![0.0, 2.0, 4.0, 0.0, 0.0, 0.5],
    ];
    let smoking = [
        vec![2.0],
        vec![1.0, 1.0, 0.0, 50.0, 25.0, 2.5, 5.0, 20.0, 100.0, 6.5],
        vec![4.0, 2.0, 4.0, 3.0, 50.0, 0.5],
    ];
    assert_eq!(all(), still, "nobody said anything");
    show_slips(car as usize, told.clone());
    assert_eq!(all(), smoking);
    assert_eq!(unsafe { part.add(0x58).read() }, 0, "as it was");
    assert_eq!(unsafe { wheel.add(0xB64).cast::<f32>().read() }, 0.0);
    assert_eq!(unsafe { wheel.add(0x14).cast::<f32>().read() }, 0.0);
    // Where it stands on something here, that counts.
    let touches = known();
    unsafe {
        put(touches, 0x1DC, 1u8);
        put(touches, 0x160, [100.0f32, 50.0, 6.75]);
    }
    smokes(touches);
    assert_eq!(seen()[0][9], 6.75);
    // Another car, and one nobody tells about any more.
    show_slips(part as usize, told.clone());
    assert_eq!(all(), still);
    show_slips(car as usize, told);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(all()[1..], still[1..]);
    show_slips(car as usize, Vec::new());
    assert_eq!(all(), still);
    *SMOKING.lock().unwrap() = (0, 0);
}

/// A script of the game calls one of its functions.
fn script(at: usize, args: &mut [u64]) {
    #[repr(C)]
    struct Asked(*mut u64, *mut u64, i32);
    let mut back = [0u64; 2];
    let mut asked = Asked(args.as_mut_ptr(), back.as_mut_ptr(), 0);
    // SAFETY: a function of the image, or what stands in its place.
    let call: extern "system" fn(*mut Asked) = unsafe { std::mem::transmute(at) };
    call(&mut asked);
}

/// The mod plays the guest's PC, this test is the host.
#[test]
fn the_friend_goes_along() {
    // `things`, `story`, `scene` or `street`: only that part, so that all can run at once.
    let half = std::env::var_os("REAL_CODE_HALF");
    let Some(image) = std::env::var_os("POSE_TEST_IMAGE") else {
        panic!("set POSE_TEST_IMAGE")
    };
    // DONT_RESOLVE_DLL_REFERENCES: mapped and relocated, nothing in it runs.
    let game = load(Path::new(&image), 1) as usize;
    let mut old = 0;
    let mut patch = |rva: usize, code: &[u8]| unsafe {
        let at = (game + rva) as *mut u8;
        assert_ne!(VirtualProtect(at as _, code.len(), 0x40, &mut old), 0);
        std::ptr::copy_nonoverlapping(code.as_ptr(), at, code.len());
    };
    // The copy itself needs a running game: return at once.
    patch(0x3_4470, &[0xC3]);
    unsafe {
        // The person table: slot 0x33 filled for person 0, the player.
        let table = zeroed(0x4000).cast::<u16>();
        for i in 0..0x2000 {
            table.add(i).write(0xFFFF);
        }
        table.add(0x33).write(0);
        let pools = zeroed(0x400);
        put(pools, 0x330, 1u64);
        put(game as *mut u8, 0x744_5E14, NAME_KIND);
        put(game as *mut u8, 0xABB_EECC, 0x40u32);
        put(game as *mut u8, 0xABB_EED8, table);
        put(game as *mut u8, 0xABB_EEE8, pools);
    }

    // A larp folder with a story of its own, and the host's newer one.
    let exe = std::env::current_exe().unwrap();
    let larp = Path::new(env!("CARGO_TARGET_TMPDIR")).join(match &half {
        Some(half) => format!("larp-real-{}", half.display()),
        None => "larp-real".into(),
    });
    let _ = std::fs::remove_dir_all(&larp);
    let slot = "0009000000000001/00000000-0000-0000-0000-00007952987a/SARC0015~f3ad/v7";
    let live = larp.join("data/7952987A/saves").join(slot);
    std::fs::create_dir_all(&live).unwrap();
    std::fs::create_dir_all(larp.join("mods")).unwrap();
    std::fs::write(live.join("0"), b"own").unwrap();
    std::fs::write(live.join("manifest"), b"m").unwrap();
    let mut set = Vec::new();
    for (file, data) in [("0", b"host"), ("manifest", b"mmmm")] {
        let name = format!("{slot}/{file}");
        set.extend((name.len() as u16).to_le_bytes());
        set.extend(name.as_bytes());
        set.extend(4u32.to_le_bytes());
        set.extend(data);
    }
    let built = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("one_world.dll");
    let dll = larp.join("mods/one-world.dll");
    std::fs::copy(built, &dll).unwrap();
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    let own = UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let key = "07".repeat(32);
    let file = format!("role guest\nkey {key}\nport {own}\nfriend 127.0.0.1:{port}\n");
    std::fs::write(dll.with_file_name("one-world-link.txt"), file).unwrap();
    let _ = std::fs::remove_file(dll.with_file_name("one-world.log"));
    let friend = Link::start(socket, None, [7; 32], one_world::hook::TIMESTAMP, true).unwrap();
    friend.offer_saves(set);

    let before = unsafe { ((game + 0xB1_AE00) as *const [u8; 5]).read() };
    let module = load(&dll, 0);
    let start = Instant::now();
    let hooked = (game + 0xB1_AE00) as *const [u8; 5];
    // The last of the hooks: the jump there now goes to the mod.
    while unsafe { hooked.read_volatile() } == before {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no hook, see one-world.log"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // What needs a running game.
    for rva in [
        0x528_5AB0, 0x528_58A0, 0xB1_AE10, 0x4B40, 0x4D9_DAB0, 0x529_F910,
    ] {
        patch(rva, &[0xC3]);
    }
    // Available: yes.
    patch(0x43E_FC20, &[0xB0, 0x01, 0xC3]);
    // No physics here.
    patch(0xA6_DDA0, &[0x31, 0xC0, 0xC3]);
    for (rva, to) in [
        (0x50B_B780, test_physics as *const () as usize),
        (0x4DD_7510, vehicle_of as *const () as usize),
        (0xD3_5050, vehicle_by as *const () as usize),
        (0xC5_1630, model as *const () as usize),
        (0x214_6820, seat_of as *const () as usize),
        (0x117_12A0, this_thread as *const () as usize),
        (0x446_9A40, thread_lives as *const () as usize),
        (0x3C0_8A00, freeze as *const () as usize),
        (0x1B6_1240, rider as *const () as usize),
        (0x78_D0C0, get_out as *const () as usize),
        (0x4AB_8720, check as *const () as usize),
        (0x4AB_8800, check as *const () as usize),
        (0x4AB_8920, fill as *const () as usize),
        (0x79_20B0, send as *const () as usize),
        (0x446_3300, sweep as *const () as usize),
        (0x446_2F30, sky as *const () as usize),
        (0x446_4E70, stop as *const () as usize),
        (0x445_CC70, down as *const () as usize),
        (0x445_CB70, down as *const () as usize),
        (0x445_E100, kind as *const () as usize),
        (0x445_FE00, going as *const () as usize),
        (0x445_E7D0, swept as *const () as usize),
        (0x445_E820, up as *const () as usize),
        (0x4BC_DF30, model_of as *const () as usize),
        (0x446_1060, load_model as *const () as usize),
        (0x446_95E0, model_loaded as *const () as usize),
        (0x4E9_29D0, model_known as *const () as usize),
        (0x1A2_3380, remove_person as *const () as usize),
        (0x9E_A7E0, remove_car as *const () as usize),
        (0x526_E340, person_by as *const () as usize),
        (0xB_F810, model_info as *const () as usize),
        (0xC4_FF40, person_send as *const () as usize),
        (0xB1_9CC0, keep as *const () as usize),
        (0x44B_D630, clear as *const () as usize),
        (0x44C_84E0, stand_still as *const () as usize),
        (0x44C_7850, own_life as *const () as usize),
        (0x59B_F440, place as *const () as usize),
        (0x20F_4D80, played as *const () as usize),
        (0x4FC_D1C0, definition as *const () as usize),
        (0x4FD_EC90, person_of as *const () as usize),
        (0x16C_3F40, bring as *const () as usize),
        (0x550_6990, switcher as *const () as usize),
        (0x5CC_9AC0, news as *const () as usize),
        (0x284_AA10, switch as *const () as usize),
        (0x2A_6520, handle as *const () as usize),
        (0x4E8_F430, extra as *const () as usize),
        (0x4501370, interaction_target as *const () as usize),
        (0x4BDB1A0, nothing as *const () as usize),
        (0x44FF1E0, nothing as *const () as usize),
        (0x4A87240, nothing as *const () as usize),
        (0x3C1_4370, invincible as *const () as usize),
        (0x4BD_5CB0, calm as *const () as usize),
        (0x450_9330, teleport as *const () as usize),
        (0x450_AC70, arrived as *const () as usize),
        (0x4BF_4FC0, entering as *const () as usize),
        (0x3CD_69A0, set_clock as *const () as usize),
        (0x4A_90C0, look_of as *const () as usize),
        (0x4E6_8150, paint_of as *const () as usize),
        (0x4A7_E950, paint as *const () as usize),
        (0x3E8_F4A0, new_list as *const () as usize),
        (0x3E8_3710, copy_worn as *const () as usize),
        (0x3E8_EE50, end_list as *const () as usize),
        (0x277_2490, list as *const () as usize),
        (0x1D8_E120, add_worn as *const () as usize),
        (0x277_5100, add_marks as *const () as usize),
        (0x277_3C10, build as *const () as usize),
        (0x277_82F0, wear as *const () as usize),
        (0x3C0_98B0, held as *const () as usize),
        (0xB0_7760, carry_task as *const () as usize),
        (0x44C_22E0, carry_ask as *const () as usize),
        (0x44B_F900, carry_ready as *const () as usize),
        (0x44C_45B0, carriable as *const () as usize),
        (0x4BC_9330, lets_go as *const () as usize),
        (0x4BC_AD20, carries as *const () as usize),
        (0x4A8_2850, gun as *const () as usize),
        (0x4A9_0A10, show_gun as *const () as usize),
        (0x446_91C0, store_near as *const () as usize),
        (0x446_90F0, store_state as *const () as usize),
        (0x446_8EC0, store_has as *const () as usize),
        (0x446_8F90, store_read as *const () as usize),
        (0x4A9_0C90, show_holster as *const () as usize),
        (0x4C1_3950, tint as *const () as usize),
        (0x4C1_76F0, set_tint as *const () as usize),
        (0x523_F870, no_weapon as *const () as usize),
        (0x3E8_85A0, stars as *const () as usize),
        (0x3E8_8620, score as *const () as usize),
        (0x3C0_E450, in_scene as *const () as usize),
        (0x446_A220, focus as *const () as usize),
        (0x445_C750, no_focus as *const () as usize),
        (0x3CD_4910, dark::<1> as *const () as usize),
        (0x3CD_49B0, dark::<2> as *const () as usize),
        (0x3CD_38F0, go_dark as *const () as usize),
        (0x3CD_6350, go_light as *const () as usize),
        (0x5B1_D700, mark_area as *const () as usize),
        (0x4A8_75C0, area_ends as *const () as usize),
        (0x213_BC50, is_train as *const () as usize),
        (0x4E9_DBE0, lamps_of as *const () as usize),
        (0x515_D910, wheels_of as *const () as usize),
        (0x505_72A0, engine_of as *const () as usize),
        (0x4A9_3160, set_engine as *const () as usize),
        (0x006_BE10, set_lamp as *const () as usize),
        (0x4A8_F360, set_siren as *const () as usize),
        (0x3EA_84F0, owns_number as *const () as usize),
        (0x0B4_4D50, owns_by as *const () as usize),
        (0x2EB_75F0, owns_list as *const () as usize),
        (0x3E8_9270, change_cash::<true> as *const () as usize),
        (0x3E8_B8B0, change_cash::<false> as *const () as usize),
        (0x4BF_A2B0, music as *const () as usize),
        (0x3EB_14B0, building as *const () as usize),
        (0x3E8_5CE0, building_at as *const () as usize),
        (0x446_9F30, map_asked::<0, 1> as *const () as usize),
        (0x446_9D40, map_asked::<1, 1> as *const () as usize),
        (0x3E8_2440, map_asked::<2, 4> as *const () as usize),
        (0x3E9_3140, map_asked::<3, 3> as *const () as usize),
        (0x3C0_6BC0, map_asked::<4, 6> as *const () as usize),
        (0x3C0_6B50, map_asked::<5, 5> as *const () as usize),
        (0x3C1_1140, map_asked::<6, 5> as *const () as usize),
        (0x3C0_6C30, map_asked::<7, 6> as *const () as usize),
        (0x3C1_11B0, map_asked::<8, 6> as *const () as usize),
        (0x183_B4C0, radio_of as *const () as usize),
        (0x4BF_73E0, tune as *const () as usize),
        (0x4BF_44A0, last_words as *const () as usize),
        (0xFE_6E70, horn_sounds as *const () as usize),
        (0x4AA_58D0, horn as *const () as usize),
        (0x158_B360, no_horn as *const () as usize),
        (0x4F3_AEF0, done_by as *const () as usize),
        (0x156_4C90, bleed as *const () as usize),
        (0x5E8_F500, wash as *const () as usize),
        (0x4BA_C770, hit_glass as *const () as usize),
        (0x3C0_81B0, hurt_by as *const () as usize),
        (0x4F1_2500, looks_of as *const () as usize),
        (0x4E7_26B0, wet_of as *const () as usize),
        (0x5E8_ED30, set_level as *const () as usize),
        (0x5E_F460, carriage_of as *const () as usize),
        (0x58D_AB70, first_carriage as *const () as usize),
        (0x383_2900, next_carriage as *const () as usize),
        (0x4E6_3D10, ground_part as *const () as usize),
        (0x500_21B0, by_short as *const () as usize),
        (0x4F5_15E0, fastened_to as *const () as usize),
        (0x4A8_8310, train_ok as *const () as usize),
        (0x4A9_16D0, run_train as *const () as usize),
        (0x4A9_0660, put_train as *const () as usize),
        (0x5DA_F980, train_order_new as *const () as usize),
        (0x4AB_97E0, train_order_fill as *const () as usize),
        (0x311_8320, train_order_send as *const () as usize),
        (0x311_A040, remove_train as *const () as usize),
        (0x9C_9040, station_by as *const () as usize),
        (0x7_4630, plays as *const () as usize),
        (0x51D_3B90, song_at as *const () as usize),
        (0x4FC_4550, song_long as *const () as usize),
        (0x4BF_97B0, move_song as *const () as usize),
        (0x4BC_C150, get_flag as *const () as usize),
        (0x245_DDB0, pick_own as *const () as usize),
        (0x4E7_E0F0, data_by as *const () as usize),
        (0x4BF_3050, say_words as *const () as usize),
        (0x4EC_8C40, skin_of as *const () as usize),
        (0x4A9_2AA0, set_dirt::<0xA4> as *const () as usize),
        (0x4A9_06D0, set_dirt::<0xBC> as *const () as usize),
        (0x4A9_3300, repair as *const () as usize),
        (0x4A8_ABD0, window_whole as *const () as usize),
        (0x4A8_D2D0, no_window as *const () as usize),
        (0x4C1_2D80, break_part as *const () as usize),
        (0x53F_8770, set_loose as *const () as usize),
        (0x269_0870, wear_part as *const () as usize),
        (0x4E4_0A00, push_of as *const () as usize),
        (0x3C1_4F10, set_push::<0> as *const () as usize),
        (0x3C1_2E90, set_push::<1> as *const () as usize),
        (0x4DE_6230, fastened as *const () as usize),
        (0x4BF_3360, talk_make as *const () as usize),
        (0x4BF_0B50, talk_role as *const () as usize),
        (0x4BF_7140, talk_run as *const () as usize),
        (0x4BF_06D0, talk_end as *const () as usize),
        (0x2AA_4160, talk_go as *const () as usize),
        (0x135_EE10, door_by as *const () as usize),
        (0x4FB_BE70, door_part as *const () as usize),
        (0x3CD_6E50, door_order::<0> as *const () as usize),
        (0x3CD_5FF0, door_order::<1> as *const () as usize),
        (0x3CC_E120, door_order::<2> as *const () as usize),
        (0x3CD_6E00, door_order::<3> as *const () as usize),
        (0x3CD_4260, game_camera as *const () as usize),
        (0x3CD_2F10, sees::<0> as *const () as usize),
        (0x3CD_3090, sees::<1> as *const () as usize),
        (0x3CD_2FD0, sees::<2> as *const () as usize),
        (0x3CD_6540, camera_place as *const () as usize),
        (0x3CD_67E0, camera_turn as *const () as usize),
        (0x3CD_6640, camera_wide as *const () as usize),
        (0x3CD_5EE0, show_cameras as *const () as usize),
        (0x5A7_34C0, make_camera as *const () as usize),
        (0x5A7_3410, use_camera as *const () as usize),
        (0x57F_3240, drop_camera as *const () as usize),
        (0x3E9_1DB0, set_stars as *const () as usize),
        (0x3E8_3400, no_stars as *const () as usize),
        (0x44F_8F20, mark_at as *const () as usize),
        (0x44F_8DE0, mark_on as *const () as usize),
        (0x44F_8C50, mark_round as *const () as usize),
        (0x44F_8BA0, mark_say::<5> as *const () as usize),
        (0x44F_88B0, mark_say::<6> as *const () as usize),
        (0x5AA_C6F0, mark_say::<7> as *const () as usize),
        (0x20F_47F0, mark_say::<8> as *const () as usize),
        (0x154_4690, mark_say::<9> as *const () as usize),
        (0x44F_7DB0, mark_scale as *const () as usize),
        (0x5E5_3670, mark_place as *const () as usize),
        (0x44E_F2D0, move_mark as *const () as usize),
        (0x154_46D0, find_mark as *const () as usize),
        (0xC1_C150, new_mark as *const () as usize),
        (0x4F9_7130, zeroed_for as *const () as usize),
        (0x139_0610, feeds as *const () as usize),
        (0x58B_8960, feed_base as *const () as usize),
        (0x587_B200, feed_picture as *const () as usize),
        (0x4FB_5BF0, copy_words as *const () as usize),
        (0x1CA_1CD0, post_feed as *const () as usize),
        (0xA3_35D0, the_pad as *const () as usize),
        // Windows' clock: the image has no way to it.
        (0x4DA_A2B0, nothing as *const () as usize),
        // Notes down which control changed, in a list of the game's own.
        (0x509_1E40, nothing as *const () as usize),
        (0x1F_1400, drop_mark as *const () as usize),
        (0x3C0_E2C0, on_fire as *const () as usize),
        (0x3C1_6D70, start_fire as *const () as usize),
        (0x3C1_7470, stop_fire as *const () as usize),
        (0x133_BBD0, object_by as *const () as usize),
        (0x127_6FA0, object_send as *const () as usize),
        (0x509_CE30, object_room as *const () as usize),
        (0x136_3EA0, remove_object as *const () as usize),
        (0x3C1_34D0, collision as *const () as usize),
        (0x4E2_3940, life as *const () as usize),
        (0x62_DE50, health as *const () as usize),
        (0x88_B860, most_health as *const () as usize),
        (0x4BD_5680, revive as *const () as usize),
        (0x4BD_83B0, can_fall as *const () as usize),
        (0x14F_DAF0, hurt as *const () as usize),
        (0x4E9_8AF0, car_body as *const () as usize),
        (0x4DB_7A10, car_harm as *const () as usize),
        (0x4A9_2BC0, door_off as *const () as usize),
        (0x4E2_5CF0, group_of as *const () as usize),
        (0x4F1_BF10, car_doors as *const () as usize),
        (0x5A3_EBB0, wheel_off as *const () as usize),
        (0xF4_58B0, group_falls as *const () as usize),
        (0x149_A140, group_gone as *const () as usize),
        (0x1A4_4210, harm_news as *const () as usize),
        (0xF_D6E0, shapes_take as *const () as usize),
        (0x98_CF70, shapes_free as *const () as usize),
        (0x30_2820, hit_bone as *const () as usize),
        (0x3C0_4930, explode as *const () as usize),
        (0x3C0_4BB0, explode_as as *const () as usize),
        (0x3E8_44A0, fire as *const () as usize),
        (0x4A8_6150, part::<0> as *const () as usize),
        (0x4A8_65D0, part::<1> as *const () as usize),
        (0x4A8_7020, part::<2> as *const () as usize),
        (0x4A9_1FD0, set_part::<0> as *const () as usize),
        (0x4A9_3100, set_part::<1> as *const () as usize),
        (0x4A9_4170, set_part::<2> as *const () as usize),
        (0x4A8_AC90, wrecked as *const () as usize),
        (0x4A8_1600, wreck as *const () as usize),
        (0x4A8_AAF0, tyre_flat as *const () as usize),
        (0x4A9_4C70, flatten as *const () as usize),
        (0x4A9_4CE0, mend_tyre as *const () as usize),
        // Only eight bytes fit here: jumps to free places in the image's code.
        (0x20F_0000, hours as *const () as usize),
        (0x20F_0020, minutes as *const () as usize),
        (0x20F_0040, seconds as *const () as usize),
    ] {
        let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
        jump.extend(to.to_le_bytes());
        patch(rva, &jump);
    }
    for (rva, to) in [
        (0x3CE_3130, 0x20F_0000),
        (0x3CE_3120, 0x20F_0020),
        (0x3CE_3100, 0x20F_0040),
    ] {
        let mut jump = vec![0xE9];
        let far: i32 = to - (rva + 5);
        jump.extend(far.to_le_bytes());
        patch(rva as usize, &jump);
    }
    // Behind what the hooks moved: undoes the beginning, then these.
    GAME.store(game, SeqCst);
    let undone: [(usize, &[u8], usize); 19] = [
        (
            0x44B_D930 + 6,
            &[0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E],
            nothing as *const () as usize,
        ),
        (
            0x44C_77F0 + 6,
            &[0x48, 0x83, 0xC4, 0x38, 0x5F, 0x5E],
            nothing as *const () as usize,
        ),
        (
            0x4A8_7EA0 + 6,
            &[0x48, 0x83, 0xC4, 0x38, 0x5F, 0x5E],
            hand as *const () as usize,
        ),
        (
            0x4BF_A020 + 6,
            &[0x48, 0x83, 0xC4, 0x58, 0x5F, 0x5E],
            get_in as *const () as usize,
        ),
        (
            0x4BD_8670 + 6,
            &[0x48, 0x83, 0xC4, 0x38, 0x5F, 0x5E],
            put_flag as *const () as usize,
        ),
        (
            0x245_DDB0 + 5,
            &[0x5B, 0x5F, 0x5E, 0x41, 0x5E],
            pick_own as *const () as usize,
        ),
        (
            0x4BF_8EA0 + 5,
            &[0x48, 0x83, 0xC4, 0x40, 0x5E],
            sit as *const () as usize,
        ),
        (
            0x3C1_3BE0 + 6,
            &[0x48, 0x83, 0xC4, 0x58, 0x5F, 0x5E],
            set_health as *const () as usize,
        ),
        (
            0x3C1_3640 + 6,
            &[0x48, 0x83, 0xC4, 0x58, 0x5F, 0x5E],
            put_thing::<true> as *const () as usize,
        ),
        (
            0x3C1_35B0 + 6,
            &[0x48, 0x83, 0xC4, 0x58, 0x5F, 0x5E],
            put_thing::<true> as *const () as usize,
        ),
        (
            0x3C1_3760 + 6,
            &[0x48, 0x83, 0xC4, 0x68, 0x5F, 0x5E],
            put_thing::<false> as *const () as usize,
        ),
        (
            0x3C1_36D0 + 6,
            &[0x48, 0x83, 0xC4, 0x58, 0x5F, 0x5E],
            put_thing::<false> as *const () as usize,
        ),
        (
            0x446_4300 + 5,
            &[0x48, 0x83, 0xC4, 0x20, 0x5E],
            nothing as *const () as usize,
        ),
        (
            0x446_4340 + 5,
            &[0x48, 0x83, 0xC4, 0x20, 0x5E],
            nothing as *const () as usize,
        ),
        (
            0x446_5BB0 + 6,
            &[0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E],
            nothing as *const () as usize,
        ),
        (
            0x446_8310 + 6,
            &[0x48, 0x83, 0xC4, 0x28, 0x5F, 0x5E],
            nothing as *const () as usize,
        ),
        (
            0x172_B5C0 + 6,
            &[0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F],
            own_hit as *const () as usize,
        ),
        (
            0x141_7D80 + 8,
            &[0x41, 0x5C, 0x41, 0x5D, 0x41, 0x5E, 0x41, 0x5F],
            own_shot as *const () as usize,
        ),
        (
            0x1C5_81A0 + 6,
            &[0x5F, 0x5E, 0x41, 0x5E, 0x41, 0x5F],
            own_blast as *const () as usize,
        ),
    ];
    for (rva, undo, to) in undone {
        let mut code = undo.to_vec();
        code.extend([0xFF, 0x25, 0, 0, 0, 0]);
        code.extend(to.to_le_bytes());
        patch(rva, &code);
    }
    let character = zeroed(0x200);
    let def = zeroed(0x200);
    let table = zeroed(0x40).cast::<usize>();
    let desk = zeroed(0x40).cast::<usize>();
    unsafe {
        put(character, 0x38, 0x77usize);
        put(def, 0x180, character);
        table.add(1).write(post as *const () as usize);
        desk.write(table as usize);
        put(game as *mut u8, 0xAB7_F658, desk);
    }
    DEFINITION.store(def as usize, SeqCst);

    let draw: extern "system" fn(*const u8) = unsafe { std::mem::transmute(game + 0x4ED_8A30) };
    let step: extern "system" fn() = unsafe { std::mem::transmute(game + 0xB1_AE00) };
    let on: extern "system" fn(u32) =
        unsafe { std::mem::transmute(GetProcAddress(module, c"one_world_on".as_ptr().cast())) };
    let chat: extern "system" fn(u32) -> u32 =
        unsafe { std::mem::transmute(GetProcAddress(module, c"one_world_chat".as_ptr().cast())) };
    // The first step waits for the host's save, then never again.
    let start = Instant::now();
    step();
    println!("the game's start was held for {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(std::fs::read(live.join("0")).unwrap(), b"host");
    let own_saves = larp.join("data/7952987A/saves-own").join(slot);
    assert_eq!(std::fs::read(own_saves.join("0")).unwrap(), b"own");
    let told = || std::mem::take(&mut *TOLD.lock().unwrap());
    let placed = || std::mem::take(&mut *PLACED.lock().unwrap());
    let protected = || std::mem::take(&mut *PROTECTED.lock().unwrap());

    let rows: &'static [Row8; 2] = Box::leak(Box::new([Row8::new(game, 2), Row8::new(game, 3)]));
    let (me, body) = (rows[1].fill(10, 0, 7), rows[1].fill(11, 1, 7));
    me.set(0.0);
    body.set(1.0);
    let person_number = |at: u32| at | 3 << 17 | 3 << 22;
    stand(me.entity, [100.0, 50.0, 7.0], 0.0);
    stand(body.entity, [105.0, 50.0, 7.0], 0.0);
    HIDDEN_BODY.store(body.entity as usize, SeqCst);
    let ways = zeroed(0x200);
    unsafe {
        put(ways, 0x170, set_matrix as *const () as usize);
        put(me.entity, 0, ways);
        put(body.entity, 0, ways);
        // The player, where the game keeps them.
        put(game as *mut u8, 0xAB5_6E38, me.entity);
    }
    let people = [&me, &body];
    let own = body.get();

    let pose = |k: f32| Source {
        pose: (0..2)
            .map(|i| {
                let v = k + i as f32 * 0.25;
                [
                    0.5,
                    0.5,
                    0.5,
                    0.5,
                    v,
                    v + 0.1,
                    v + 0.2,
                    0.0,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                ]
            })
            .collect(),
        slots: vec![0, -1, 1],
        base_bones: BASE,
        pieces: Vec::new(),
    };
    let host = |place: [f32; 3], character: u32, k: f32| Player {
        trailer: None,
        aim: None,
        marker: None,
        fitted: None,
        place,
        heading: 1.0,
        lean: None,
        health: 255,
        burning: false,
        car: None,
        seat: None,
        character,
        guise: 0,
        clock: 13 * 3600,
        body: pose(k),
        parts: None,
        clothes: Clothes::default(),
        things: Vec::new(),
        world: None,
        shot: None,
        dark: false,
        ride: None,
        slips: Vec::new(),
        motor: None,
    };
    let frame = |from: Player| {
        friend.send(from);
        step();
        people.iter().for_each(|f| draw(f.person));
        std::thread::sleep(Duration::from_millis(12));
    };
    let start = Instant::now();
    while !friend.connected() {
        assert!(start.elapsed() < Duration::from_secs(8), "no connection");
        std::thread::sleep(Duration::from_millis(20));
    }

    let where_is = |thing: *const u8| unsafe { place_of(&thing.add(0x40).cast::<Matrix>().read()) };
    let close_to = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| near(a[i], b[i], 0.01));
    let near_me = [102.0, 53.0, 7.0];
    (0..20).for_each(|_| frame(host(near_me, LUCIA, 0.1)));
    assert!(placed().is_empty(), "off moves nobody");
    assert!(friend.friend().is_none(), "off sends nothing");

    // It turns itself on and goes to the host, once.
    let start = Instant::now();
    while TELEPORT.load(SeqCst) == 0 {
        assert!(start.elapsed() < Duration::from_secs(20), "did not join");
        frame(host([900.0, 50.0, 7.0], LUCIA, 0.1));
    }
    let x = f32::from_bits(TELEPORT.swap(0, SeqCst));
    assert!(near(x, 900.0, 2.0), "{x}");
    println!("joined after {:?}", start.elapsed());

    // The host is Lucia, we are Jason: she is brought into the world and moved.
    (0..60).for_each(|_| frame(host(near_me, LUCIA, 0.1)));
    assert_eq!(ASKED.load(SeqCst), LUCIA);
    let ([x, y, z, h], rest) = *placed().last().unwrap();
    assert!(near(x, 102.0, 1e-3) && near(y, 53.0, 1e-3) && near(z, 7.0, 1e-3));
    assert!(near(h, 1.0, 1e-5));
    assert_eq!(rest, [0x40, 0, 1]);
    let shows = |k: f32| {
        let (got, right) = (body.get(), pose(k).pose);
        (0..2).all(|i| (0..7).all(|n| near(got[i][n], right[i][n], 2e-4)))
    };
    assert!(shows(0.1), "{:?}", body.get());
    let who = body.entity as u64;
    assert_eq!(protected(), [(0, who, 0), (1, who, 1)]);
    assert_eq!(told(), [(0, who), (1, who)], "once, not every frame");
    assert_eq!(CLOCK.load(SeqCst), 13 * 3600, "the host's time of day");
    let sent = friend.friend().expect("the guest sends itself");
    assert_eq!((sent.character, sent.place), (JASON, [100.0, 50.0, 7.0]));
    assert!(SWITCHES.lock().unwrap().is_empty());

    // The host becomes Jason: we have to be Lucia now, asked for once. The
    // game sweeps over to her, and the change comes in the middle of it.
    placed();
    (0..40).for_each(|_| frame(host(near_me, JASON, 0.2)));
    let effects = || std::mem::take(&mut *EFFECTS.lock().unwrap());
    assert_eq!(effects(), [("sweep", me.entity as u64, who)]);
    assert!(SWITCHES.lock().unwrap().is_empty(), "not before the middle");
    placed();
    (0..10).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert!(placed().is_empty(), "she waits where she is");
    SWEPT.store(1, SeqCst);
    (0..10).for_each(|_| frame(host(near_me, JASON, 0.2)));
    GOING.store(0, SeqCst);
    SWEPT.store(0, SeqCst);
    (0..20).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert!(effects().is_empty());
    assert_eq!(*SWITCHES.lock().unwrap(), [(LUCIA, [1, 1, 0], 0)]);
    assert_eq!(*NEWS.lock().unwrap(), [LUCIA]);
    assert_eq!(ASKED.load(SeqCst), JASON);
    placed();
    (0..20).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert!(!placed().is_empty() && shows(0.2));
    protected();

    // The story does not let us change: the friend gets a body of their own,
    // with the looks of who they play, and hers is free again.
    PLAYED.store(JASON, SeqCst);
    patch(0x43E_FC20, &[0x30, 0xC0, 0xC3]);
    told();
    (0..130).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert_eq!(told(), [(2, who)], "hers again");
    assert_eq!(protected().last(), Some(&(1, who, 0)));
    assert_eq!(LOADED.load(SeqCst), JASON ^ 0xFF);
    assert_eq!(PEOPLE.lock().unwrap().len(), 1, "one, not one a frame");
    assert_eq!(f32::from_bits(MADE_AT.load(SeqCst)), 102.0);
    let come = |x: f32, index: u32| {
        let new = Fake::new(index, x);
        unsafe { put(new.entity, 0, ways) };
        stand(new.entity, [x, 53.0, 7.0], 0.0);
        let (call, number) = PEOPLE.lock().unwrap().pop().unwrap();
        let call: extern "system" fn(*const u32, u32, *mut u8) =
            unsafe { std::mem::transmute(call) };
        call(&number, 6, new.entity);
        assert_eq!(KEPT.load(SeqCst), new.entity as usize);
        new
    };
    let own_body = come(101.0, 2);
    placed();
    (0..40).for_each(|_| {
        frame(host(near_me, JASON, 0.3));
        draw(own_body.person);
    });
    let is = own_body.entity as u64;
    assert!(!placed().is_empty());
    assert!(close_to(where_is(own_body.entity), near_me));
    assert!(near(own_body.get()[0][4], 0.3, 2e-4), "their pose");
    assert_eq!(body.get(), own, "she has her own pose");
    assert_eq!(protected(), [(0, is, 0), (1, is, 1)]);
    assert_eq!(told(), [(0, is), (1, is)]);
    assert_eq!(SWITCHES.lock().unwrap().len(), 1);

    // The story lets us have her: we go there through the sky, and the body
    // that was made is taken away again.
    NEAR.store(1, SeqCst);
    patch(0x43E_FC20, &[0xB0, 0x01, 0xC3]);
    stand(body.entity, [3000.0, 50.0, 7.0], 0.0);
    std::thread::sleep(Duration::from_secs(8));
    (0..30).for_each(|_| frame(host(near_me, JASON, 0.2)));
    let (from, to) = (100.0f32.to_bits(), 3000.0f32.to_bits());
    assert_eq!(effects(), [("sky", from.into(), to.into())]);
    UP.store(9, SeqCst);
    (0..10).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert_eq!(SWITCHES.lock().unwrap().len(), 1);
    UP.store(10, SeqCst);
    (0..10).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert_eq!(SWITCHES.lock().unwrap().len(), 2);
    assert_eq!(effects(), [("down", 0, 0), ("down", 0, 0)]);
    GOING.store(0, SeqCst);
    (0..130).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert_eq!(*GONE_PEOPLE.lock().unwrap(), [is]);
    assert!(shows(0.2), "the real one again");
    protected();

    // Drawing on other threads while the step runs.
    let bodies = people.map(|f| f.person as usize);
    std::thread::scope(|s| {
        for t in 0..6 {
            s.spawn(move || (0..20_000).for_each(|i| draw(bodies[(i + t) % 2] as *const u8)));
        }
        for i in 0..5_000 {
            step();
            if i % 100 == 0 {
                on(i / 100 % 2);
            }
        }
    });
    on(1);

    // Too far to be seen: they get their own pose and wounds back.
    (0..60).for_each(|_| frame(host([900.0, 50.0, 7.0], JASON, 0.2)));
    placed();
    (0..20).for_each(|_| frame(host([900.0, 50.0, 7.0], JASON, 0.2)));
    assert!(placed().is_empty());
    assert_eq!(body.get(), own, "the pose goes back");
    assert_eq!(protected().last(), Some(&(1, who, 0)));
    assert_eq!(told().last(), Some(&(2, who)), "back to her own life");

    // They get into a car: it is ordered once, where it is and as it is turned.
    let cars = std::cell::RefCell::new(Vec::<Fake>::new());
    let new_car = || {
        let index = cars.borrow().len() as u32 % 2;
        let car = Fake::new(index, 0.0);
        let entity = car.entity;
        unsafe {
            put(entity, 0, ways);
            put(entity, 0x30, 2u8);
            put(entity, 0x9C, 0x4_0000u32 | index);
        }
        stand(entity, [0.0; 3], 0.0);
        cars.borrow_mut().push(car);
        entity
    };
    let draw_cars = || cars.borrow().iter().for_each(|c| draw(c.person));
    let mut look = [3; 19];
    look[18] = 0xAA;
    let at = |x: f32, half: f32| Car {
        id: 77,
        model: 0xBEEF,
        place: [x, 50.0, 7.0],
        turn: [0.0, 0.0, half.sin(), half.cos()],
        look,
        hurt: Hurt::default(),
        lamps: Lamps::default(),
    };
    let drives = |car: Car, seat| Player {
        car: Some(car),
        seat,
        parts: Some(pose(0.7)),
        ..host(car.place, JASON, 0.2)
    };
    let close = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| near(a[i], b[i], 0.01));
    let wheel = Some((77, -1));
    (0..40).for_each(|_| frame(drives(at(110.0, 0.5), wheel)));
    let list = std::mem::take(&mut *ORDERED.lock().unwrap());
    assert_eq!(list.len(), 1, "one car, not one a frame");
    let (model, [x, y, z, turned]) = list[0];
    assert_eq!((model, x, y, z), (0xBEEF, 110.0, 50.0, 7.0));
    assert!(near(turned, 1.0, 1e-4), "{turned}");
    assert_eq!(*LOOKS.lock().unwrap(), [look], "it looks like theirs");
    let copy = new_car();
    deliver(copy);
    placed();
    (0..40).for_each(|_| frame(drives(at(110.0, 0.5), wheel)));
    assert_eq!(*FROZEN.lock().unwrap(), [(copy as u64, 1)]);
    let sits = |who: *mut u8| {
        let seats = SEATS.lock().unwrap();
        seats
            .iter()
            .find(|s| s.0 == who as usize)
            .map(|s| (s.1, s.2))
    };
    assert_eq!(sits(body.entity), Some((copy as usize, -1)), "at the wheel");
    placed();
    (0..40).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert!(placed().is_empty(), "nobody is put on their feet in a car");
    let right = moved(&[[0.0; 4]; 4], [118.0, 50.0, 7.0], at(0.0, 1.0).turn);
    let got = unsafe { copy.add(0x40).cast::<Matrix>().read() };
    assert!((0..3).all(|i| (0..3).all(|k| near(got[i][k], right[i][k], 1e-4))));
    assert!(close(where_is(copy), [118.0, 50.0, 7.0]));
    assert!(shows(0.2), "their pose in the car too");
    // Its wheels and doors are where theirs are.
    let own_parts = cars.borrow()[0].get();
    (0..5).for_each(|_| {
        frame(drives(at(118.0, 1.0), wheel));
        draw_cars();
    });
    let parts = cars.borrow()[0].get();
    assert!(near(parts[0][4], 0.7, 1e-3), "{parts:?}");
    assert_ne!(parts, own_parts);
    // Theirs is painted anew.
    assert_eq!(
        std::mem::take(&mut *PAINTED.lock().unwrap()),
        [(copy as u64, 0xAA)]
    );
    let mut red = at(118.0, 1.0);
    red.look[18] = 0xBB;
    (0..20).for_each(|_| frame(drives(red, wheel)));
    assert_eq!(
        std::mem::take(&mut *PAINTED.lock().unwrap()),
        [(copy as u64, 0xBB)]
    );

    // We ride along, next to them, and the car takes us with it.
    let ride = dll.with_file_name("one-world.txt");
    // By hand, with the game's own key.
    *ENTERS.lock().unwrap() = copy as u64;
    (0..10).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(sits(me.entity), Some((copy as usize, 0)), "by hand");
    *ENTERS.lock().unwrap() = 0;
    SEATS.lock().unwrap().retain(|s| s.0 != me.entity as usize);
    (0..10).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(sits(me.entity), None);
    // Taken from them: told once, and the wheel is ours when they are out.
    let their_id = at(118.0, 1.0).id;
    friend.events();
    std::fs::write(&ride, "take").unwrap();
    (0..45).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(friend.events(), [Event::Take(their_id)]);
    assert_eq!(sits(me.entity), None, "they still sit there");
    let mut out = drives(at(118.0, 1.0), wheel);
    out.seat = None;
    (0..10).for_each(|_| frame(out.clone()));
    assert_eq!(sits(me.entity), Some((copy as usize, -1)), "ours");
    assert_ne!(sits(body.entity), Some((copy as usize, -1)));
    // And they take it back.
    friend.tell(&Event::Take(their_id));
    (0..10).for_each(|_| frame(out.clone()));
    assert_eq!(sits(me.entity), None, "out of it");
    (0..60).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(sits(body.entity), Some((copy as usize, -1)), "theirs again");
    assert_eq!(sits(me.entity), None);
    // Ours to move while it was ours, then theirs.
    let moves = FROZEN.lock().unwrap().split_off(1);
    assert_eq!(moves, [(copy as u64, 0), (copy as u64, 1)]);
    // Close to it we walk to the door ourselves, and they hear of it.
    let us = me.entity as u64;
    let them = body.entity as u64;
    let car = copy as u64;
    let driven = || (0..5).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    let gone = |n| (0..n).for_each(|_| frame(out.clone()));
    let asked = || std::mem::take(&mut *GET_IN.lock().unwrap());
    let order = |what: &str| {
        std::fs::write(&ride, what).unwrap();
        (0..45).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    };
    stand(me.entity, [118.0, 53.0, 7.0], 0.0);
    driven();
    friend.events();
    asked();
    WALKS.store(true, SeqCst);
    order("ride");
    assert_eq!(asked(), [(us, car, 0, 1)]);
    assert_eq!(friend.events(), [Event::Enter(their_id, 0)]);
    assert_eq!(sits(me.entity), None, "still on the way");
    all_arrive();
    driven();
    assert_eq!(sits(me.entity), Some((copy as usize, 0)));
    // We change our mind.
    SEATS.lock().unwrap().retain(|s| s.0 != us as usize);
    driven();
    order("ride");
    WALKING.lock().unwrap().clear();
    (0..60).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(
        friend.events(),
        [Event::Enter(their_id, 0), Event::Enter(their_id, -2)]
    );
    assert_eq!(sits(me.entity), None);
    // The game does not want to: put on the seat as before.
    WALKS.store(false, SeqCst);
    order("ride");
    (0..130).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(sits(me.entity), Some((copy as usize, 0)));
    SEATS.lock().unwrap().retain(|s| s.0 != us as usize);
    driven();
    friend.events();
    asked();
    // Dragged out at the wheel. Their body is the game's until that is over.
    WALKS.store(true, SeqCst);
    assert!(shows(0.2));
    order("take");
    assert_eq!(asked(), [(us, car, -1, 9)]);
    assert_eq!(friend.events(), [Event::Enter(their_id, -1)]);
    assert!(!shows(0.2), "not their pose");
    all_arrive();
    driven();
    assert_eq!(sits(me.entity), Some((copy as usize, -1)), "ours");
    assert_eq!(sits(body.entity), None, "not put back");
    gone(10);
    assert_eq!(friend.events(), []);
    assert!(shows(0.2), "their pose again");
    // The same from them: their body drags us out here.
    friend.tell(&Event::Enter(their_id, -1));
    gone(10);
    placed();
    gone(20);
    assert_eq!(asked(), [(them, car, -1, 9)]);
    assert!(placed().is_empty(), "the game moves them");
    assert!(!shows(0.2));
    all_arrive();
    gone(10);
    assert_eq!(sits(me.entity), None);
    assert_eq!(sits(body.entity), Some((copy as usize, -1)), "left there");
    driven();
    assert!(shows(0.2));
    // They ride with us, and let it be.
    SEATS.lock().unwrap().clear();
    SEATS.lock().unwrap().push((us as usize, copy as usize, -1));
    gone(10);
    asked();
    friend.tell(&Event::Enter(their_id, 0));
    gone(10);
    assert_eq!(asked(), [(them, car, 0, 1)]);
    assert!(!shows(0.2));
    WALKING.lock().unwrap().clear();
    friend.tell(&Event::Enter(their_id, -2));
    placed();
    gone(10);
    assert!(!placed().is_empty(), "where they are");
    assert!(shows(0.2));
    // Back to where it was.
    WALKS.store(false, SeqCst);
    SEATS.lock().unwrap().clear();
    (0..150).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(sits(body.entity), Some((copy as usize, -1)));
    stand(me.entity, [100.0, 50.0, 7.0], 0.0);
    FROZEN.lock().unwrap().truncate(1);
    asked();
    // And from the menu.
    std::fs::write(&ride, "ride").unwrap();
    (0..60).for_each(|_| frame(drives(at(118.0, 1.0), wheel)));
    assert_eq!(sits(me.entity), Some((copy as usize, 0)));
    stand(me.entity, [118.0, 51.0, 7.0], 0.0);
    (0..40).for_each(|_| frame(drives(at(125.0, 1.0), wheel)));
    assert!(
        close(where_is(me.entity), [125.0, 51.0, 7.0]),
        "{:?}",
        where_is(me.entity)
    );
    let sent = friend.friend().unwrap();
    assert_eq!((sent.seat, sent.car), (Some((77, 0)), None));

    let calm = || (0..20).for_each(|_| frame(host(near_me, JASON, 0.2)));
    let outfit = |n: u32| Clothes {
        items: vec![[n, 1], [n + 1, 2]],
        marks: vec![[n, 5, 6]],
    };
    let new_thing = |x: f32| {
        let thing = zeroed(0x200);
        unsafe {
            put(thing, 0, ways);
            put(thing, 0x30, 4u8);
            put(thing, 0x34, 1u8);
        }
        stand(thing, [x, 50.0, 8.0], 0.0);
        thing
    };
    if half.is_none() || half == Some("things".into()) {
        // They get out and we take the wheel: now we say where it is.
        let mut on_foot = drives(at(125.0, 1.0), None);
        (0..40).for_each(|_| frame(on_foot.clone()));
        assert_eq!(sits(body.entity), None, "out of the car");
        assert!(!placed().is_empty(), "and on their feet");
        assert_eq!(told().last(), Some(&(1, who)), "still again after the car");
        *SEATS.lock().unwrap() = vec![(me.entity as usize, copy as usize, -1)];
        (0..5).for_each(|_| frame(on_foot.clone()));
        stand(copy, [140.0, 50.0, 7.0], 0.0);
        stand(me.entity, [140.0, 50.0, 7.0], 0.0);
        on_foot.car = None;
        (0..40).for_each(|_| {
            frame(on_foot.clone());
            draw_cars();
        });
        assert_eq!(cars.borrow()[0].get(), own_parts, "its own wheels again");
        assert_eq!(FROZEN.lock().unwrap().last(), Some(&(copy as u64, 0)));
        assert!(close(where_is(copy), [140.0, 50.0, 7.0]), "ours to move");
        let sent = friend.friend().unwrap();
        assert_eq!(sent.seat, Some((77, -1)));
        let wheels = sent.parts.expect("our wheels go to them").pose;
        assert!(near(wheels[1][4], own_parts[1][4], 1e-3), "{wheels:?}");
        let sent = sent.car.unwrap();
        assert_eq!((sent.look[0], sent.look[1], sent.look[18]), (0, 6, 0x99));
        assert_eq!((sent.id, sent.model), (77, 0xCAFE));
        assert!(close(sent.place, [140.0, 50.0, 7.0]));

        // They ride with us in a car of our own, under a number of ours.
        let own_car = new_car();
        stand(own_car, [100.0, 50.0, 7.0], 0.0);
        stand(me.entity, [100.0, 50.0, 7.0], 0.0);
        *SEATS.lock().unwrap() = vec![(me.entity as usize, own_car as usize, -1)];
        (0..40).for_each(|_| frame(on_foot.clone()));
        let (number, seat) = friend.friend().unwrap().seat.unwrap();
        assert!(number != 77 && seat == -1);
        assert_eq!(
            *DELETED.lock().unwrap(),
            [copy as u64],
            "the copy is not needed"
        );
        let mut rides = on_foot.clone();
        rides.seat = Some((number, 0));
        (0..40).for_each(|_| frame(rides.clone()));
        assert_eq!(sits(body.entity), Some((own_car as usize, 0)));
        assert!(ORDERED.lock().unwrap().is_empty() && FROZEN.lock().unwrap().len() == 2);

        // A car that comes after they changed their mind goes away again.
        SEATS.lock().unwrap().clear();
        (0..40).for_each(|_| frame(drives(at(110.0, 0.5), wheel)));
        (0..40).for_each(|_| frame(on_foot.clone()));
        let late = new_car();
        deliver(late);
        (0..5).for_each(|_| frame(on_foot.clone()));
        assert_eq!(DELETED.lock().unwrap().last(), Some(&(late as u64)));
        let count = DELETED.lock().unwrap().len();

        // Switched off with them at the wheel of a copy: nothing is left behind.
        (0..40).for_each(|_| frame(drives(at(110.0, 0.5), wheel)));
        let copy = new_car();
        deliver(copy);
        (0..40).for_each(|_| frame(drives(at(110.0, 0.5), wheel)));
        assert_eq!(sits(body.entity), Some((copy as usize, -1)));
        on(0);
        let start = Instant::now();
        while DELETED.lock().unwrap().len() == count {
            assert!(start.elapsed() < Duration::from_secs(4), "a copy is left");
            frame(host(near_me, JASON, 0.2));
        }
        assert_eq!(sits(body.entity), None);
        assert!(
            !DELETED.lock().unwrap().contains(&(own_car as u64)),
            "never a real one"
        );
        on(1);
        stand(me.entity, [100.0, 50.0, 7.0], 0.0);

        // Clothes, both ways: theirs on their body here, and ours go to them.
        let (hers, mine) = (outfit(100), outfit(200));
        dress(who, hers.clone());
        dress(me.entity as u64, mine.clone());
        let in_clothes = |n: u32| Player {
            clothes: outfit(n),
            ..host(near_me, JASON, 0.2)
        };
        // Away and back, so that her own clothes are looked at first.
        let away = || (0..70).for_each(|_| frame(host([900.0, 50.0, 7.0], JASON, 0.2)));
        away();
        (0..110).for_each(|_| frame(in_clothes(300)));
        assert_eq!(wears(who), Some(outfit(300)));
        assert_eq!(friend.friend().unwrap().clothes, mine);
        (0..40).for_each(|_| frame(in_clothes(400)));
        assert_eq!(wears(who), Some(outfit(400)), "they changed");
        dress(me.entity as u64, outfit(210));
        (0..110).for_each(|_| frame(in_clothes(400)));
        assert_eq!(friend.friend().unwrap().clothes, outfit(210), "we changed");
        (0..40).for_each(|_| frame(in_clothes(0xBAD)));
        assert_eq!(wears(who), Some(outfit(400)), "unknown ones are left out");
        away();
        assert_eq!(wears(who), Some(hers), "her own again");
        assert!(LISTS.lock().unwrap().is_empty(), "no list is left");

        // Things: ours are told from hand to ground until they are gone.
        let told_things = || friend.friend().unwrap().things;
        calm();
        assert!(told_things().is_empty());
        let apple = new_thing(100.5);
        HOLDS
            .lock()
            .unwrap()
            .push((me.entity as u64, SPOTS[0], apple as u64));
        calm();
        let first = told_things();
        assert_eq!((first.len(), first[0].model), (1, 0xCAFE));
        assert!(close(first[0].place, [100.5, 50.0, 8.0]));
        HOLDS.lock().unwrap().clear();
        // A light on a gun goes along, and nothing that only lies there.
        let around = Row8::new(game, 4);
        let here = place_of(&unsafe { me.entity.add(0x40).cast::<Matrix>().read() });
        let near_things = [0u32, 1].map(|at| {
            let one = around.fill(at as usize, 0x8_0010 + at, 0);
            unsafe {
                put(one.entity, 0x30, 4u8);
                put(one.entity, 0x34, 1u8);
                put(one.entity, 0x9C, 0x8_0010 + at);
            }
            stand(one.entity, here, 0.0);
            one
        });
        let holds = (me.entity as u64, SPOTS[0], apple as u64);
        HOLDS.lock().unwrap().push(holds);
        FASTENED.lock().unwrap().push((0x8_0010, apple as usize));
        calm();
        assert_eq!(told_things().len(), 2);
        GONE_THINGS
            .lock()
            .unwrap()
            .push(near_things[0].entity as u64);
        FASTENED.lock().unwrap().clear();
        HOLDS.lock().unwrap().clear();
        unsafe { put(game as *mut u8, 0xABB_E7E0, 0usize) };
        stand(apple, [101.0, 50.0, 7.0], 0.0);
        calm();
        let dropped = told_things();
        assert_eq!((dropped.len(), dropped[0].id), (1, first[0].id));
        assert!(close(dropped[0].place, [101.0, 50.0, 7.0]), "on the ground");
        GONE_THINGS.lock().unwrap().push(apple as u64);
        calm();
        assert!(told_things().is_empty());

        // Theirs: made once, where they have it, and moved along.
        let drinks = |x: f32| Player {
            things: vec![Thing {
                id: 5,
                model: BOTTLE,
                place: [x, 53.0, 8.0],
                turn: [0.0, 0.0, 0.0, 1.0],
                tint: 7,
                carry: 0,
                turns: 0,
                yours: false,
                away: false,
                gun: None,
                arm: None,
                lit: false,
                on: None,
            }],
            ..host(near_me, JASON, 0.2)
        };
        (0..30).for_each(|_| frame(drinks(102.4)));
        let list = std::mem::take(&mut *ORDERED_THINGS.lock().unwrap());
        assert_eq!(list.len(), 1, "one, not one a frame");
        let (call, number, place) = list[0];
        assert!(close(place_of(&place), [102.4, 53.0, 8.0]));
        let bottle = new_thing(0.0);
        let call: extern "system" fn(*const u32, u32, *mut u8) =
            unsafe { std::mem::transmute(call) };
        call(&number, 7, bottle);
        (0..30).for_each(|_| frame(drinks(103.0)));
        assert!(close(where_is(bottle), [103.0, 53.0, 8.0]));
        assert_eq!(*NO_BUMPS.lock().unwrap(), [(bottle as u64, 0)]);
        assert_eq!(tints(), [(bottle as u64, 7)], "painted once");
        calm();
        assert_eq!(GONE_THINGS.lock().unwrap().last(), Some(&(bottle as u64)));
        assert!(ORDERED_THINGS.lock().unwrap().is_empty());

        // A bag of theirs: once it lies there we can pick it up.
        const WAY: u32 = 0x55AC_3519;
        let bag_at = |x: f32, carry, turns, away| Player {
            things: vec![Thing {
                id: 6,
                model: BOTTLE,
                place: [x, 53.0, 8.0],
                turn: [0.0, 0.0, 0.0, 1.0],
                tint: 0,
                carry,
                turns,
                yours: false,
                away,
                gun: None,
                arm: None,
                lit: false,
                on: None,
            }],
            ..host(near_me, JASON, 0.2)
        };
        let log = || std::mem::take(&mut *CARRY_LOG.lock().unwrap());
        let long = |p: &dyn Fn() -> Player| {
            let from = Instant::now();
            while from.elapsed() < Duration::from_millis(1100) {
                frame(p());
            }
        };
        (0..30).for_each(|_| frame(bag_at(102.4, 0, 0, false)));
        let list = std::mem::take(&mut *ORDERED_THINGS.lock().unwrap());
        let bag = new_thing(0.0);
        let call: extern "system" fn(*const u32, u32, *mut u8) =
            unsafe { std::mem::transmute(list[0].0) };
        call(&list[0].1, 7, bag);
        let bag_id = bag as u64;
        long(&|| bag_at(102.4, 0, 0, false));
        assert_eq!(log(), [], "they still have it");
        NO_BUMPS.lock().unwrap().clear();
        long(&|| bag_at(102.8, WAY, 0, false));
        assert_eq!(log(), [("ask", bag_id), ("make", bag_id)]);
        assert_eq!(*NO_BUMPS.lock().unwrap(), [(bag_id, 1)]);
        CARRIES.lock().unwrap().push((me.entity as u64, bag_id));
        stand(bag, [101.0, 50.0, 9.0], 0.0);
        (0..30).for_each(|_| frame(bag_at(102.8, WAY, 0, false)));
        let told = told_things();
        assert_eq!(told.len(), 1);
        assert_eq!((told[0].id, told[0].turns), (6, 1));
        assert!(told[0].yours && told[0].carry == 0 && close(told[0].place, [101.0, 50.0, 9.0]));
        assert!(close(where_is(bag), [101.0, 50.0, 9.0]), "it stays with us");
        // Put down: they may have it, and they take it.
        CARRIES.lock().unwrap().clear();
        (0..30).for_each(|_| frame(bag_at(101.0, WAY, 1, true)));
        assert_eq!(told_things()[0].carry, WAY);
        (0..30).for_each(|_| frame(bag_at(103.0, 0, 2, false)));
        assert!(close(where_is(bag), [103.0, 53.0, 8.0]));
        assert!(told_things().is_empty());
        assert_eq!(log(), [("drop", bag_id)]);
        calm();
        assert_eq!(GONE_THINGS.lock().unwrap().last(), Some(&bag_id));

        // One of ours, which they pick up, carry around and leave alone.
        let box_ = new_thing(100.5);
        let box_id = box_ as u64;
        can_carry(box_id, WAY);
        CARRIES.lock().unwrap().push((me.entity as u64, box_id));
        calm();
        CARRIES.lock().unwrap().clear();
        calm();
        let ours = told_things()[0];
        assert_eq!((ours.carry, ours.turns, ours.yours), (WAY, 0, false));
        let theirs = |x: f32, carry, turns| Player {
            things: vec![Thing {
                place: [x, 53.0, 8.0],
                carry,
                turns,
                yours: true,
                ..ours
            }],
            ..host(near_me, JASON, 0.2)
        };
        (0..30).for_each(|_| frame(theirs(105.0, 0, 1)));
        assert_eq!(log(), [("drop", box_id)]);
        assert!(close(where_is(box_), [105.0, 53.0, 8.0]));
        assert!(told_things()[0].away);
        long(&|| theirs(106.0, WAY, 1));
        CARRIES.lock().unwrap().push((me.entity as u64, box_id));
        stand(box_, [100.0, 50.0, 9.0], 0.0);
        (0..30).for_each(|_| frame(theirs(106.0, WAY, 1)));
        let back = told_things()[0];
        assert_eq!((back.turns, back.away), (2, false));
        assert!(close(where_is(box_), [100.0, 50.0, 9.0]), "ours again");
        CARRIES.lock().unwrap().clear();
        GONE_THINGS.lock().unwrap().push(box_id);
        calm();
        log();

        // The test menu: noclip holds us where we are, with nothing to bump
        // into, until it is turned off.
        SEATS.lock().unwrap().retain(|s| s.0 != me.entity as usize);
        stand(me.entity, [100.0, 50.0, 7.0], 0.0);
        let mine = me.entity as u64;
        let told = |list: &Mutex<Vec<(u64, u64)>>| -> Vec<u64> {
            let list = std::mem::take(&mut *list.lock().unwrap());
            list.iter().filter(|b| b.0 == mine).map(|b| b.1).collect()
        };
        let menu = |order: &str| {
            std::fs::write(&ride, order).unwrap();
            std::thread::sleep(Duration::from_millis(600));
            calm();
        };
        drop((told(&NO_BUMPS), told(&FROZEN)));
        PROTECTED.lock().unwrap().clear();
        // Not while a trip is under way.
        menu("fly  ");
        assert!(told(&NO_BUMPS).is_empty());
        ARRIVED.store(1, SeqCst);
        calm();
        PROTECTED.lock().unwrap().clear();
        menu("fly");
        stand(me.entity, [100.0, 50.0, 3.0], 0.0);
        calm();
        assert!(close(where_is(me.entity), [100.0, 50.0, 7.0]), "held");
        assert_eq!(told(&NO_BUMPS).first(), Some(&0));
        assert_eq!(told(&FROZEN).first(), Some(&1));
        menu("fly ");
        assert_eq!(told(&NO_BUMPS).last(), Some(&1));
        assert_eq!(told(&FROZEN).last(), Some(&0));
        let safe = |now: u64| {
            let list = PROTECTED.lock().unwrap();
            let last = list.iter().rfind(|p| (p.0, p.1) == (0, mine)).map(|p| p.2);
            assert_eq!(last, Some(now), "{list:?}");
        };
        safe(1);
        // Falls, then stands.
        stand(me.entity, [100.0, 50.0, 3.0], 0.0);
        calm();
        safe(1);
        (0..6).for_each(|_| calm());
        safe(0);

        // The game's own notice.
        NOTICES.lock().unwrap().clear();
        menu("toast");
        assert_eq!(
            *NOTICES.lock().unwrap(),
            [(
                "One World".to_string(),
                "You joined your friend's session".to_string()
            )]
        );

        // The game stands still to load: its count to giving up starts over,
        // and nothing more is asked for. The game's own function, with nothing
        // to ask for and its six ways to do with less used up.
        let loads: extern "system" fn(usize) = unsafe { std::mem::transmute(game + 0x227_9E50) };
        let all = zeroed(0x1000);
        let count = || unsafe { all.add(0xDF0).cast::<u32>().read() };
        unsafe {
            put(all, 0x4A4, 1u8);
            put(all, 0xDFC, 6u32);
        }
        let counts: Vec<u32> = (0..6)
            .map(|_| {
                loads(all as usize);
                count()
            })
            .collect();
        assert_eq!(counts, [1, 2, 1, 2, 1, 2], "the game gives up at 3");
        unsafe { put(all, 0x4A4, 0u8) };
        loads(all as usize);
        assert_eq!(count(), 2, "not our business any more");

        // The chat: no control of the game counts while it is open.
        let pad = zeroed(0x2C0 + 0x2800);
        let list = zeroed(CONTROLS * 0x160);
        let state = |i: usize| unsafe {
            let at = (list as *const u8).add(i * 0x160 + 0xD0 + 0x45);
            [at.read(), at.add(1).read()]
        };
        unsafe {
            put(pad, 0x2C0 + 0x44, CONTROLS as u32);
            put(pad, 0x2C0 + 0x48, list);
            put(pad, 0x2C0 + 0x2785, 7u8);
            (0..CONTROLS).for_each(|i| put(list, i * 0x160 + 0x115, 1u8));
        }
        PAD.store(pad as usize, SeqCst);
        calm();
        assert!((0..CONTROLS).all(|i| state(i) == [1, 0]), "shut");
        assert_eq!((chat(0), chat(1)), (0, 1));
        calm();
        assert!((1..CONTROLS).all(|i| state(i) == [0, 1]), "open");
        assert_eq!(state(0), [1, 0], "there is no such one");
        // What the game does in every frame: off for one more, then on.
        let next: extern "system" fn(usize) = unsafe { std::mem::transmute(game + 0xA0_4CF0) };
        friend.events();
        for c in "héy 😀".chars() {
            chat(c.into());
        }
        assert_eq!(chat(13), 0);
        for want in [[0, 0], [1, 0]] {
            (1..CONTROLS).for_each(|i| next(list as usize + i * 0x160 + 0xD0));
            calm();
            assert!((1..CONTROLS).all(|i| state(i) == want), "{want:?}");
        }
        PAD.store(0, SeqCst);
        assert_eq!(friend.events(), [Event::Say("héy 😀".into())]);
        NOTICES.lock().unwrap().clear();
        friend.tell(&Event::Say("on my <way>".into()));
        calm();
        assert_eq!(
            *NOTICES.lock().unwrap(),
            [("Friend".to_string(), "on my  way ".to_string())]
        );
    }
    if half == Some("things".into()) {
        return;
    }
    if half != Some("street".into()) && half != Some("contact".into()) {
        // The host's weather, slow motion and goal, through the game's own code.
        let kinds = zeroed(3 * 0x38);
        let goal = zeroed(0x600);
        unsafe {
            for (i, name) in [0xA1u32, 0xA2, 0xA3].into_iter().enumerate() {
                put(kinds, i * 0x38, name);
            }
            let image = game as *mut u8;
            put(image, 0xAB4_5EB8, kinds);
            put(image, 0xAB4_6190, [0u32, 0]);
            put(image, 0xAB4_5E80, 3u32);
            put(image, 0x9E2_4DE8, goal);
            put(image, 0x999_ABD0, zeroed(0x40));
            put(image, 0x99F_ECF0, zeroed(0x40));
            // Nothing else slows the game down.
            put(image, 0x6DD_88F0, [1.0f32; 7]);
            put(image, 0x9E2_4DC8, zeroed(0x200));
        }
        let weather = || unsafe {
            let at = (game + 0xAB4_6190) as *const u32;
            let held = ((game + 0xAB4_61D0) as *const u8).read();
            (
                at.read(),
                at.add(1).read(),
                at.add(2).cast::<f32>().read(),
                held,
            )
        };
        let paces =
            || [0x6DD_88F4, 0x6DF_5B80].map(|at| unsafe { ((game + at) as *const f32).read() });
        let words = || unsafe {
            let text = std::ffi::CStr::from_ptr(goal.add(0x130).cast());
            let left = goal.add(0x530).cast::<i32>().read();
            (text.to_str().unwrap(), left, goal.add(0x535).read())
        };
        // Without the list of missions the game answers 1, by its own code.
        let ask = || {
            let ask: extern "system" fn(*const [u64; 4], *mut u64) -> u32 =
                unsafe { std::mem::transmute(game + 0x1B9_BA00) };
            let mut out = 7;
            (ask(&[1, 2, 0, 0], &mut out), out)
        };
        let story = |goal: &[u8], pace: f32| Player {
            world: Some(World {
                weather: Some(Weather {
                    from: 0xA2,
                    to: 0xA3,
                    part: 0.5,
                }),
                pace,
                goal: goal.to_vec(),
                sky: Default::default(),
                stars: if goal.is_empty() { 0 } else { 3 },
            }),
            ..host(near_me, JASON, 0.2)
        };
        (0..20).for_each(|_| frame(story(b"Get to the boat", 0.25)));
        assert_eq!(weather(), (1, 2, 0.5, 1));
        assert_eq!(ask(), (3, 0), "no missions of its own");
        assert_eq!(paces(), [0.25, 0.25]);
        assert_eq!(words(), ("Get to the boat", -1, 1));
        assert_eq!(*STARS.lock().unwrap(), [(me.entity as u64, 3)]);
        (0..20).for_each(|_| frame(story(b"", 1.0)));
        assert_eq!(paces(), [1.0, 1.0]);
        assert_eq!(&words().0, &"", "taken away");
        assert!(STARS.lock().unwrap().is_empty());
        // A marker of the host's: made, moved, made anew, and taken away.
        let mark = |x: f32, round: f32| Mark {
            style: 0x51,
            label: 0x52,
            sprite: 0x53,
            changes: vec![0x54, 0x55],
            scale: 0.5,
            round,
            place: [x, 2.0, 3.0],
        };
        let one = |x: f32, round: f32| TestMark {
            id: 0,
            said: vec![
                (5, 0x54),
                (5, 0x55),
                (8, 0x52),
                (9, 0x53),
                (10, 0x3F00_0000),
            ],
            style: 0x51,
            round,
            place: [x, 2.0, 3.0],
        };
        let marks = || {
            let mut all = MARKS.lock().unwrap().clone();
            all.iter_mut().for_each(|m| {
                m.id = 0;
                m.said.sort();
            });
            all
        };
        let asks = |event: Event| {
            friend.tell(&event);
            (0..15).for_each(|_| frame(host(near_me, JASON, 0.2)));
        };
        asks(Event::Mark(77, mark(10.0, 0.0)));
        assert_eq!(marks(), [one(10.0, 0.0)]);
        let first = MARKS.lock().unwrap()[0].id;
        asks(Event::Mark(77, mark(20.0, 0.0)));
        assert_eq!(marks(), [one(20.0, 0.0)]);
        assert_eq!(MARKS.lock().unwrap()[0].id, first, "the same one");
        asks(Event::Mark(77, mark(20.0, 30.0)));
        assert_eq!(marks(), [one(20.0, 30.0)], "a circle now");
        asks(Event::NoMark(77));
        assert_eq!(marks(), []);
        asks(Event::Mark(78, mark(20.0, 0.0)));
        // Doors of the host's story: carried out once, and again when one that was
        // too far away is there.
        let order = |door: u64, what: u8, with: [u32; 4]| Order { door, what, with };
        let wait = || {
            std::thread::sleep(Duration::from_millis(550));
            (0..5).for_each(|_| frame(host(near_me, JASON, 0.2)));
        };
        DOORS.lock().unwrap().push(0xD1);
        let ajar = 0.8f32.to_bits();
        asks(Event::Door(1, order(0xD1, 0, [ajar, 1, 2, 0])));
        asks(Event::Door(2, order(0xD2, 1, [1, 0x10, 0x10, 7])));
        asks(Event::Door(1, order(0xD1, 0, [ajar, 1, 2, 0])));
        wait();
        let orders = || std::mem::take(&mut *DOOR_ORDERS.lock().unwrap());
        assert_eq!(orders(), [(0, 0xD1, [ajar.into(), 1, 2, 0])]);
        let locked = (1, 0xD2, [1, 0x10, 0x10, 7]);
        for _ in 0..2 {
            DOORS.lock().unwrap().push(0xD2);
            wait();
            assert_eq!(orders(), [locked]);
            DOORS.lock().unwrap().retain(|d| *d != 0xD2);
            wait();
            assert_eq!(orders(), []);
        }
        // A door that they push open there and we here, and one of a mission's.
        let things = Row8::new(game, 4);
        let mut records = Vec::new();
        for (at, (key, away)) in [(0xE1u64, 0.0f32), (0xE2, 60.0)].into_iter().enumerate() {
            let door = things.fill(at, 0x8_0000 + at as u32, 0);
            unsafe { put(door.entity, 0x9C, 0x8_0000 + at as u32) };
            let here = place_of(&unsafe { me.entity.add(0x40).cast::<Matrix>().read() });
            stand(door.entity, [here[0] + 1.0 + away, here[1], here[2]], 0.0);
            let record = zeroed(0x110);
            unsafe { put(record, 0x10, key) };
            records.push(record);
            let row = (0x8_0000 + at as u32, key, record as usize);
            DOOR_RECORDS.lock().unwrap().push(row);
        }
        let open = |at: usize, half: u16| unsafe { put(records[at], 0xE4, half) };
        wait();
        friend.events();
        [0, 1].into_iter().for_each(|at| open(at, 0x3800));
        wait();
        assert_eq!(friend.events(), [Event::Swing(0xE1, 50)], "not the far one");
        open(0, 0xB800);
        wait();
        assert_eq!(friend.events(), [Event::Swing(0xE1, -50)]);
        orders();
        asks(Event::Swing(0xE1, 75));
        asks(Event::Swing(0xD1, 75));
        wait();
        // Unlocked, and then a little further in every frame.
        let all = orders();
        assert_eq!(all[0], (1, 0xE1, [1, 1, 0, 0]));
        assert!(all.len() >= 2 && all[1..].iter().all(|o| (o.0, o.1) == (0, 0xE1)));
        open(0, 0x3A00);
        assert_eq!(friend.events(), [], "that is theirs");
        unsafe { put(game as *mut u8, 0xABB_E7E0, 0usize) };
        asks(Event::Music(0x4086_2D5C));
        calm();
        let heard = std::mem::take(&mut *MUSIC.lock().unwrap());
        assert_eq!(heard, [0x4086_2D5C]);
        if half != Some("scene".into()) {
            // A fence that breaks here is told, and one that broke there breaks.
            let around = Row8::new(game, 4);
            let fence = |at: usize, x: f32| {
                let one = around.fill(at, 0x8_0020 + at as u32, 0);
                unsafe { put(one.entity, 0x20, listed()) };
                let (whole, kind, parts) = (zeroed(0x200), zeroed(0x200), zeroed(0x200));
                let (cache, left) = (zeroed(0x200), zeroed(0x20));
                unsafe {
                    put(one.entity, 0x30, 4u8);
                    put(one.entity, 0x34, 1u8);
                    put(one.entity, 0xB0, 0x10u32);
                    put(one.entity, 0x38, whole);
                    put(whole, 0x1A8, kind);
                    put(kind, 0x36, 3u16);
                    put(kind, 0x28, parts);
                    (0..3).for_each(|i| put(parts, 0x48 + i * 0x50, i as i16));
                    put(whole, 0x170, cache);
                    put(cache, 0x180, left);
                }
                stand(one.entity, [x, 50.0, 7.0], 0.0);
                (one.entity, left)
            };
            let (fences, wait) = ([fence(0, 101.0), fence(1, 110.0)], |ms| {
                let from = Instant::now();
                while from.elapsed() < Duration::from_millis(ms) {
                    frame(host(near_me, JASON, 0.2));
                }
            });
            wait(250);
            friend.events();
            unsafe { put(fences[0].1, 2, -1i16) };
            stand(fences[0].0, [102.5, 50.0, 7.0], 0.0);
            wait(300);
            let broke = |x: f32, off: u64| {
                Event::Broke(Broke {
                    model: 0xCAFE,
                    place: [x, 50.0, 7.0],
                    off,
                })
            };
            // The fence itself was pushed too, not only what came off.
            wait(200);
            let told = friend.events();
            let [first, Event::Moved(moved)] = &told[..] else {
                panic!("{told:?}")
            };
            assert_eq!(*first, broke(101.0, 0b010), "where it stood");
            assert_eq!(moved.place, [102.5, 50.0, 7.0]);
            asks(broke(110.2, 0b101));
            wait(250);
            let second = fences[1].0 as u64;
            let broken = std::mem::take(&mut *PARTS_BROKEN.lock().unwrap());
            assert_eq!(broken, [(second, 0), (second, 2)]);
            unsafe { (0..3).for_each(|i| put(fences[1].1, i * 2, if i == 1 { 0 } else { -1i16 })) };
            wait(250);
            assert_eq!(friend.events(), [], "that is theirs");
            // They drove into a sign: off its base here, damaged, and it flies.
            let sign = fence(2, 120.0);
            unsafe {
                let whole = (sign.0 as *const usize).byte_add(0x38).read() as *mut u8;
                let kind = whole.cast::<*mut u8>().byte_add(0x1A8).read();
                let kinds = zeroed(0x200);
                put(sign.0, 0, ways);
                put(kind, 0x20, kinds);
                (0..3).for_each(|i| put(kinds, i * 0x70 + 0x32, 0x4400u16));
                put(kind, 0xBC, 5.0f32);
                put(whole, 0x10, 77u32);
                put(whole, 0x156, 2u8);
            }
            wait(400);
            assert_eq!(friend.events(), []);
            let knocked = |from: f32, to: f32| Knocked {
                model: 0xCAFE,
                from: [from, 50.0, 7.0],
                place: [to, 50.0, 7.0],
                turn: [0.0, 0.0, 0.0, 1.0],
                push: [8.0, 0.0, 1.0],
                spin: [2.0, 0.0, 0.0],
                piece: None,
            };
            asks(Event::Worn(Worn {
                model: 0xCAFE,
                place: [120.0, 50.0, 7.0],
                parts: 0b100,
            }));
            asks(Event::Knocked(knocked(120.1, 120.5)));
            wait(300);
            let whole = unsafe { (sign.0 as *const usize).byte_add(0x38).read() };
            assert_eq!(*PARTS_WORN.lock().unwrap(), [(whole, 2, -2.0)]);
            let loose = unsafe { ((whole + 0x1B8) as *const u8).read() };
            assert_eq!(loose, 1, "off its base");
            assert!(close(where_is(sign.0), [120.5, 50.0, 7.0]));
            let who = sign.0 as u64;
            let pushes = std::mem::take(&mut *PUSHES.lock().unwrap());
            assert_eq!(pushes, [(who, 0, 8.0), (who, 1, 2.0)]);
            stand(sign.0, [123.0, 50.0, 7.0], 0.0);
            wait(600);
            assert_eq!(friend.events(), [], "that is theirs");
            // And one that we drove into.
            let sign = fence(3, 130.0);
            let whole = unsafe { (sign.0 as *const usize).byte_add(0x38).read() as *mut u8 };
            unsafe {
                let kind = whole.cast::<*mut u8>().byte_add(0x1A8).read();
                put(kind, 0xBC, 5.0f32);
                put(whole, 0x156, 2u8);
            }
            wait(400);
            unsafe {
                put(whole, 0x156, 1u8);
                put(whole, 0x1B8, 1u8);
            }
            stand(sign.0, [131.0, 50.0, 7.0], 0.0);
            wait(150);
            let told = friend.events();
            let [Event::Knocked(told)] = told[..] else {
                panic!("{told:?}")
            };
            assert_eq!(
                (told.from, told.push),
                ([130.0, 50.0, 7.0], [3.0, 4.0, 0.0])
            );
            // It lands far from us: we drove on.
            stand(sign.0, [190.0, 50.0, 7.0], 0.0);
            wait(500);
            let told = friend.events();
            let [Event::Moved(told)] = told[..] else {
                panic!("{told:?}")
            };
            assert_eq!((told.from[0], told.place[0]), (130.0, 190.0));
            unsafe { put(game as *mut u8, 0xABB_E7E0, 0usize) };
            // The same for one that is pushed, once it lies still.
            let around = Row8::new(game, 4);
            let bins = [0usize, 1].map(|at| {
                let one = around.fill(at, 0x8_0030 + at as u32, 0).entity;
                unsafe {
                    put(one, 0, ways);
                    put(one, 0x20, listed());
                    put(one, 0x30, 4u8);
                    put(one, 0x34, 1u8);
                }
                stand(one, [101.0 + at as f32 * 9.0, 50.0, 7.0], 0.0);
                one
            });
            wait(500);
            friend.events();
            stand(bins[0], [103.0, 50.0, 7.0], 0.0);
            wait(500);
            let moved = |from: f32, to: f32| {
                Event::Moved(Moved {
                    model: 0xCAFE,
                    from: [from, 50.0, 7.0],
                    place: [to, 50.0, 7.0],
                    turn: [0.0, 0.0, 0.0, 1.0],
                })
            };
            let told = friend.events();
            let [Event::Moved(told)] = told[..] else {
                panic!("{told:?}")
            };
            assert_eq!((told.model, told.from, told.place), {
                (0xCAFE, [101.0, 50.0, 7.0], [103.0, 50.0, 7.0])
            });
            assert!(near(told.turn[3], 1.0, 0.001));
            asks(moved(110.0, 107.0));
            wait(500);
            assert!(close(where_is(bins[1]), [107.0, 50.0, 7.0]));
            assert_eq!(friend.events(), [], "that is theirs");
            unsafe { put(game as *mut u8, 0xABB_E7E0, 0usize) };
            // The map as the host's scripts have it; rooms wait for their building.
            let change = |what, a, b, place| Change {
                what,
                a,
                b,
                place,
                round: 5.0,
                flags: [false, true],
            };
            let chair = change(map::SET, 0xC4A1, 0xB1D6, [10.0, 20.0, 30.0]);
            let map_asked = || std::mem::take(&mut *MAP_ASKED.lock().unwrap());
            asks(Event::Map(change(map::NO_PIECE, 0x1111, 0, [0.0; 3])));
            asks(Event::Map(chair));
            asks(Event::Map(change(map::HIDE, 0x2222, 0, [1.0, 2.0, 3.0])));
            let float = |v: f32| u64::from(v.to_bits());
            assert_eq!(
                map_asked(),
                [
                    (1, vec![0x1111]),
                    (
                        4,
                        vec![
                            float(1.0) | float(2.0) << 32,
                            float(3.0),
                            float(5.0),
                            0x2222,
                            0,
                            1
                        ]
                    )
                ]
            );
            BUILT.store(1, SeqCst);
            let from = Instant::now();
            while from.elapsed() < Duration::from_millis(1_100) {
                frame(host(near_me, JASON, 0.2));
            }
            assert_eq!(map_asked(), [(2, vec![0x77, 0xC4A1, 0, 1])]);
            // What the host's people say: with our bodies, and at the host's line.
            let talking = zeroed(0xC00);
            TALKING.store(talking as usize, SeqCst);
            unsafe { put(game as *mut u8, 0xAB7_39C0, talking) };
            let says = |line: u16| {
                asks(Event::Talk(Talk {
                    id: 0x5CE,
                    line,
                    cast: vec![(7, talk::HOST), (8, talk::FRIEND), (9, 0x7_7777)],
                }))
            };
            let asked = || std::mem::take(&mut *TALK_ASKED.lock().unwrap());
            says(0);
            let (theirs, ours) = (body.entity as u64, me.entity as u64);
            assert_eq!(
                asked(),
                [(0, 0x5CE, 0, 0), (1, 0x5CE, theirs, 7), (1, 0x5CE, ours, 8)]
            );
            says(3);
            assert_eq!(asked(), [(3, 0x5CE, 3, 0)]);
            asks(Event::NoTalk(0x5CE));
            let from = Instant::now();
            while from.elapsed() < Duration::from_millis(2_200) {
                frame(host(near_me, JASON, 0.2));
            }
            assert_eq!(asked(), [(2, 0x5CE, 0, 0)]);
            unsafe { put(game as *mut u8, 0xAB7_39C0, 0usize) };
            // What we call out goes there, and theirs comes from their body.
            calm();
            friend.events();
            LAST_SAID.lock().unwrap().push((ours, 0x369A_D86F));
            calm();
            assert_eq!(friend.events(), [Event::Words(talk::FRIEND, 0x369A_D86F)]);
            asks(Event::Words(talk::HOST, 0x9D6E_2D2F));
            asks(Event::Words(talk::FRIEND, 1));
            asks(Event::Words(0x7_7777, 1));
            calm();
            assert_eq!(*SAID.lock().unwrap(), [(theirs, 0x9D6E_2D2F)]);
            // Their blood is on their body here, and goes off again.
            let wounds = Blood {
                pack: 0x44FE_F28F,
                how: [0.0, 1.0],
                flags: [false, true, false],
            };
            asks(Event::Blood(talk::HOST, wounds));
            asks(Event::Blood(talk::FRIEND, wounds));
            asks(Event::Blood(0x7_7777, wounds));
            asks(Event::Blood(talk::HOST, Blood::default()));
            let theirs = theirs as usize;
            assert_eq!(
                std::mem::take(&mut *BLED.lock().unwrap()),
                [(theirs, wounds), (theirs, Blood::default())]
            );
            // Glass they hit breaks here, once.
            panes(game as *mut u8, [5.0, 6.0, 7.0]);
            let hit = Glass {
                pane: [5.0, 6.0, 7.0],
                how: 2,
                at: [5.0, 6.5, 7.0],
                push: [9.0, 0.0, 0.0],
            };
            asks(Event::Glass(hit));
            asks(Event::Glass(hit));
            asks(Event::Glass(Glass {
                pane: [50.0, 6.0, 7.0],
                ..hit
            }));
            let same = (2, 2, [5.0, 6.5, 7.0, 0.0], [9.0, 0.0, 0.0, 0.0]);
            assert_eq!(std::mem::take(&mut *GLASS_HITS.lock().unwrap()), [same]);
            // How marked they look, when ours looks different.
            let looks = zeroed(0x980);
            unsafe { put(looks, 0x970, 0.5f32) };
            LOOKS_PART.store(looks as usize, SeqCst);
            let skin = zeroed(0x3C0);
            unsafe { put(skin, 0x374, 0.2f32) };
            SKIN_PART.store(skin as usize, SeqCst);
            asks(Event::Marked(talk::HOST, [52, 22, 1, 2, 3]));
            asks(Event::Marked(0x7_7777, [90; 5]));
            let skins = || {
                [0x374, 0x3A0, 0x3AC, 0x3A4].map(|at| unsafe { skin.add(at).cast::<f32>().read() })
            };
            assert_eq!(skins(), [0.2, 0.0, 0.0, 0.0], "near enough");
            asks(Event::Marked(talk::HOST, [75, 25, 100, 50, 0]));
            assert_eq!(skins(), [0.25, 1.0, 0.5, 0.0]);
            LOOKS_PART.store(0, SeqCst);
            assert_eq!(
                std::mem::take(&mut *LEVELS.lock().unwrap()),
                [(theirs, 0.75)]
            );
            HANDED.lock().unwrap().clear();
            asks(Event::Arm(0xBEEF, 0x10AD));
            calm();
            assert_eq!(*HANDED.lock().unwrap(), [(0xBEEF, 0x10AD)]);
            // What the host's mission sets for both, until it is over.
            FLAGS_SET.lock().unwrap().clear();
            let set = || {
                let all = FLAGS_SET.lock().unwrap();
                all.iter().map(|f| (f.1, f.2)).collect::<Vec<_>>()
            };
            for (on, now) in [
                (Some(true), 1),
                (Some(false), 0),
                (Some(true), 1),
                (None, 0),
            ] {
                asks(Event::Flag(528, on));
                calm();
                assert_eq!(set(), [(528, now)], "{on:?}");
            }
            // A junction goes on from where the host's is, by the game's own sums.
            {
                let junction = zeroed(0xD00);
                let table = zeroed(0x220);
                unsafe {
                    for at in 0..32 {
                        put(table, at / 16 * 0x110 + at % 16, 0x80u8);
                    }
                    // Where the game itself looks for this node.
                    let hash = |n: u32| {
                        let n = (n >> 16 ^ n).wrapping_mul(0x85EB_CA6B);
                        let n = (n >> 13 ^ n).wrapping_mul(0xC2B2_AE35);
                        n >> 16 ^ n
                    };
                    let node = 0x0005_0123u32;
                    let group = (hash(node) >> 7 & 1) as usize * 0x110;
                    put(table, group + 3, hash(node) as u8 & 0x7F);
                    put(table, group + 0x10 + 3 * 16, node);
                    put(table, group + 0x18 + 3 * 16, junction);
                    put(junction, 0xBE0, node);
                    put(junction, 0xBE4, 60_000u32);
                    put(junction, 0xBE8, 500u32);
                    put(junction, 0xC64, 1u8);
                    put(game as *mut u8, 0xA95_5174, 1_000_000u32);
                    put(game as *mut u8, 0xABB_EF40, 777u32);
                    put(game as *mut u8, 0xA1E_78C8, table);
                    put(game as *mut u8, 0xA1E_78C0, 2u32);
                }
                type Where = unsafe extern "system" fn(u32, u32) -> u32;
                let goes: Where = unsafe { std::mem::transmute(game + 0x51E_BB90) };
                let read = |at: usize| unsafe { junction.add(at).cast::<u32>().read() };
                let at = || unsafe { goes(60_000, read(0xBE8)) };
                let mut to = Light {
                    node: 0x0005_0123,
                    round: 60_000,
                    at: 40_500,
                    held: None,
                };
                assert_eq!(at(), 40_500);
                to.at = 20_000;
                to.held = Some(Stop {
                    how: [1, 0, 1, 0],
                    ways: 6,
                    left: 9_000,
                });
                asks(Event::Light(to));
                calm();
                assert!((20_000..21_000).contains(&at()), "{}", at());
                assert_eq!((read(0xC30), read(0xC34)), (0x1_0001, 6));
                assert!((8_000..=9_000).contains(&read(0xC38)) && read(0xC3C) == 777);
                to.held = None;
                to.round = 50_000;
                asks(Event::Light(to));
                calm();
                assert_eq!(read(0xC30), 0x1_0001, "not the same junction");
                to.round = 60_000;
                asks(Event::Light(to));
                calm();
                assert_eq!((read(0xC30), read(0xC38)), (0, 0));
                unsafe { put(game as *mut u8, 0xA1E_78C0, 0u32) };
            }
            // The song of the host's radio, if ours plays the same one.
            unsafe { put(game as *mut u8, 0xAB5_CDF8, 0x50usize) };
            let moved = || std::mem::take(&mut *SONG_MOVED.lock().unwrap());
            *SONG.lock().unwrap() = [20.0, 180.5];
            line_up(&[0x51]);
            let told = |now: u32, at: f32, next: Option<u32>| fight::Song {
                at,
                long: 180.5,
                now: [SORT, now],
                next: next.map(|n| [SORT, n]),
            };
            let sings = |station: u32, at: f32, long: f32| {
                assert_eq!(long, 180.5);
                asks(Event::Song(station, told(0x51, at, None)));
                calm();
                moved()
            };
            assert_eq!(sings(0x4AEC_77DA, 20.4, 180.5), [], "close enough");
            assert_eq!(sings(0x1234, 90.0, 180.5), [], "no such station");
            // It plays something else: away with that, then with what was next.
            let station = the_station();
            let skipped = || unsafe {
                let at = (station as *mut u8).add(0x3A8).cast::<f64>();
                at.replace(0.0) as f32
            };
            assert_eq!(skipped(), 0.0);
            asks(Event::Song(0x4AEC_77DA, told(0x53, 40.0, None)));
            calm();
            assert_eq!(skipped(), 0.0, "nothing is lined up");
            line_up(&[0x51, 0x99]);
            asks(Event::Song(0x4AEC_77DA, told(0x53, 40.0, None)));
            calm();
            assert_eq!(skipped(), 161.0);
            line_up(&[0x99, 0x53]);
            asks(Event::Song(0x4AEC_77DA, told(0x53, 40.0, None)));
            calm();
            assert_eq!(skipped(), 200.5);
            line_up(&[0x51]);
            moved();
            for _ in 0..5 {
                assert_eq!(sings(0x4AEC_77DA, 90.0, 180.5), [(0x4AEC_77DA, 90.0)]);
            }
            assert_eq!(sings(0x4AEC_77DA, 90.0, 180.5), [], "it does not move");
        }
        if half == Some("story".into()) {
            return;
        }
        // The host's money, and a game that will not do it.
        make_purses(game);
        let second = || {
            let from = Instant::now();
            while from.elapsed() < Duration::from_millis(1060) {
                frame(host(near_me, JASON, 0.2));
            }
        };
        let asked = || std::mem::take(&mut *CASH_ASKED.lock().unwrap());
        friend.events();
        second();
        assert_eq!(asked(), [], "nothing was told yet");
        let start = friend.events().into_iter().find_map(|e| match e {
            Event::Cash(false, told) => Some(told.start),
            _ => None,
        });
        let start = start.expect("the guest tells of its bank");
        let bank = |a, b, sums| {
            let now = [Some(a), Some(b)];
            Event::Cash(false, one_world::cash::Told { now, start, sums })
        };
        asks(bank(1000, 15, [0; 2]));
        second();
        assert_eq!(asked(), [(11, 100), (12, -25)]);
        assert_eq!([0, 1].map(|of| unsafe { *money(of) }), [1000, 15]);
        second();
        assert_eq!(asked(), []);
        // What we pay in is told, and stays.
        unsafe { *money(0) += 500 };
        second();
        assert_eq!(asked(), []);
        let sums = friend.events().into_iter().rev().find_map(|e| match e {
            Event::Cash(false, told) => Some(told.sums),
            _ => None,
        });
        assert_eq!(sums, Some([500, 0]));
        CASH_STUCK.store(1, SeqCst);
        asks(bank(1501, 15, [500, 0]));
        (0..7).for_each(|_| second());
        assert_eq!(asked(), [(11, 1); 3], "then it is left alone");
        CASH_STUCK.store(0, SeqCst);
        // What each carries is their own: not told, and the host's word on it
        // changes nothing.
        let wallets = |e: &Event| matches!(e, Event::Cash(true, _));
        assert!(!friend.events().iter().any(wallets));
        let told = one_world::cash::Told {
            now: [Some(77_800), None],
            start,
            sums: [0; 2],
        };
        asks(Event::Cash(true, told));
        second();
        assert_eq!(asked(), []);
        // A scene of the host's: its camera, and we stand and move as it has us.
        let scene = |x: f32, you: bool| Player {
            shot: Some(Film {
                place: [x, 50.0, 9.0],
                turn: [0.1, 0.0, 1.5],
                wide: 40.0,
                you: you.then(|| Actor {
                    place: [104.0, 55.0, 7.0],
                    heading: 1.0,
                    lean: None,
                    body: pose(0.9),
                }),
                plays: None,
            }),
            ..host(near_me, JASON, 0.2)
        };
        (0..20).for_each(|_| frame(scene(100.0, false)));
        let camera = || *CAMERA.lock().unwrap();
        let seen = camera().expect("a camera");
        assert!(seen.used && seen.shown);
        assert_eq!(
            (seen.place, seen.turn, seen.wide, seen.cuts),
            ([100.0, 50.0, 9.0], [0.1, 0.0, 1.5], 40.0, 1)
        );
        placed();
        (0..20).for_each(|_| frame(scene(120.0, true)));
        let then = camera().unwrap();
        assert_eq!((then.made, then.place[0], then.cuts), (seen.made, 120.0, 2));
        assert!(placed().iter().any(|p| p.0[..3] == [104.0, 55.0, 7.0]));
        draw(me.person);
        let got = me.get();
        assert!(near(got[0][4], 0.9, 1e-3), "{got:?}");
        (0..20).for_each(|_| frame(host(near_me, JASON, 0.2)));
        assert_eq!(camera(), None, "given back");
        draw(me.person);
        assert!(!near(me.get()[0][4], 0.9, 1e-3), "our own pose again");
        let focused = || std::mem::take(&mut *FOCUS.lock().unwrap());
        let there = |x: f32| Some([x, 50.0, 9.0]);
        assert_eq!(focused(), [there(100.0), there(120.0), None]);
        // Far away the world is asked for there, and turned off in the middle.
        (0..20).for_each(|_| frame(scene(3000.0, false)));
        assert_eq!(
            (camera().unwrap().place[0], focused()),
            (3000.0, vec![there(3000.0)])
        );
        // The host's black screen.
        let black = || {
            let all = std::mem::take(&mut *BLACK.lock().unwrap());
            assert!(all.windows(2).all(|w| w[0].1 == w[1].1), "one name");
            all.into_iter().map(|b| b.0).collect::<Vec<_>>()
        };
        let in_dark = |x: f32| Player {
            dark: true,
            ..scene(x, false)
        };
        assert_eq!(black(), []);
        (0..20).for_each(|_| frame(in_dark(100.0)));
        assert_eq!(black(), [true]);
        (0..20).for_each(|_| frame(scene(100.0, false)));
        assert_eq!(black(), [false]);
        (0..20).for_each(|_| frame(in_dark(100.0)));
        (0..20).for_each(|_| frame(scene(100.0, false)));
        assert!(camera().is_some());
        assert_eq!(friend.friend().unwrap().world, None, "a guest says nothing");
        (0..20).for_each(|_| frame(story(b"Get to the boat", 0.25)));
        on(0);
        step();
        assert_eq!((weather().3, paces()), (0, [1.0, 1.0]), "given back");
        assert_eq!(ask().0, 1, "the game answers itself again");
        assert!(STARS.lock().unwrap().is_empty() && marks().is_empty());
        assert_eq!(camera(), None);
        assert_eq!(orders(), [(2, 0xD1, [1, 0, 0, 0])], "the game's again");
        assert_eq!(
            (black(), focused().last()),
            (vec![true, false], Some(&None))
        );
        assert_eq!(&words().0, &"", "taken away");
        on(1);
    }
    if half == Some("scene".into()) {
        return;
    }
    // Left from before.
    PEOPLE.lock().unwrap().clear();
    ORDERED.lock().unwrap().clear();
    // Ignore only empty account heartbeats during street checks. The
    // wallet and bank assertions above still see every report.
    let street_events = || {
        friend
            .events()
            .into_iter()
            .filter(|e| !matches!(e,Event::Cash(_,t) if t.now==[None,None] && t.sums==[0,0]))
            .collect::<Vec<_>>()
    };
    // The host's street: this game loses its own, and gets copies of theirs.
    *ROWS.lock().unwrap() = rows.iter().map(|r| r as *const Row8 as usize).collect();
    let [lorries, walkers] = rows;
    let (alone, full) = (lorries.fill(0, 30, 2), lorries.fill(1, 31, 1));
    for (i, car) in [&alone, &full].into_iter().enumerate() {
        unsafe {
            put(car.entity, 0x30, 2u8);
            put(car.entity, 0x9C, 0x4_0000u32 | (30 + i as u32));
            put(car.entity, 0, ways);
        }
    }
    let walks = walkers.fill(0, 20, 5);
    let story = walkers.fill(1, 21, 7);
    let held = walkers.fill(2, 22, 5);
    let driver = walkers.fill(3, 23, 5);
    HELD_BY_SCRIPT.store(held.entity as usize, SeqCst);
    SEATS
        .lock()
        .unwrap()
        .push((driver.entity as usize, full.entity as usize, -1));
    (0..60).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert!(
        TAKEN.lock().unwrap().is_empty(),
        "without a word it is ours"
    );

    let (theirs_id, their_car) = (0x0086_0003u32, 0x0084_0002u32);
    let someone = |x: f32, k: f32, seat: Option<i8>| Raw {
        seen: Seen {
            id: theirs_id,
            place: [x, 70.0, 7.0],
            heading: 0.5,
            lean: None,
            dead: false,
            seat: seat.map(|s| (their_car, s)),
            model: 0x1234,
            clothes: outfit(500),
            held: None,
            holds: Vec::new(),
            burning: false,
            carried: false,
            with: Default::default(),
            joints: Vec::new(),
            reach: Vec::new(),
            away: 5.0,
        },
        body: pose(k),
        parents: vec![-1, 0, 1],
    };
    let lorry = |x: f32| Car {
        id: their_car,
        // What the game here says all cars are.
        model: 0xCAFE,
        ..at(x, 0.5)
    };
    let full_limits = [
        0x6DD_5880usize,
        0x6DD_588C,
        0x6DD_5888,
        0xA4A_7D20,
        0xA4A_7D14,
    ];
    let limits = || full_limits.map(|at| unsafe { ((game + at) as *const f32).read() });
    for at in full_limits {
        unsafe { put(game as *mut u8, at, 1.0f32) };
    }
    // Police, boats, and whether there are no trains.
    let chances = [0x6DD_58AAusize, 0xA21_B754, 0x8FE_C900];
    let by_chance = || chances.map(|at| unsafe { ((game + at) as *const u8).read() });
    for (at, to) in chances.into_iter().zip([1u8, 1, 0]) {
        unsafe { put(game as *mut u8, at, to) };
    }
    let street = |x: f32, k: f32, seat: Option<i8>| {
        friend.send_street(vec![lorry(x + 5.0).into()], vec![someone(x, k, seat)]);
        frame(host(near_me, JASON, 0.2));
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        street(110.0, 0.4, None);
    }
    assert_eq!(limits(), [0.0; 5], "it makes nobody by itself");
    let gone = std::mem::take(&mut *TAKEN.lock().unwrap());
    let right = [&walks, &driver, &alone, &full].map(|f| f.entity as usize);
    assert_eq!(gone.len(), 4, "not those of the story");
    assert!(right.iter().all(|r| gone.contains(r)));
    assert_eq!(std::mem::take(&mut *ORDERED.lock().unwrap()).len(), 1);
    assert_eq!(PEOPLE.lock().unwrap().len(), 1, "one, not one a frame");
    assert_eq!(f32::from_bits(MADE_AT.load(SeqCst)), 110.0);
    let walker = come(110.0, 9);
    let their_lorry = new_car();
    deliver(their_lorry);
    placed();
    for _ in 0..80 {
        street(112.0, 0.4, None);
        draw(walker.person);
    }
    assert!(close(where_is(walker.entity), [112.0, 70.0, 7.0]));
    assert!(close(where_is(their_lorry), [117.0, 50.0, 7.0]));
    let got = walker.get();
    assert!(
        near(got[0][4], 0.4, 1e-3) && near(got[1][4], 0.65, 1e-3),
        "{got:?}"
    );
    assert_eq!(wears(walker.entity as u64), Some(outfit(500)));
    if half == Some("contact".into()) {
        stand(me.entity, [111., 70., 7.], 0.);
        for _ in 0..20 {
            street(112., 0.4, None);
        }
        street_events();
        NATIVE_FOCUS.store(walker.entity as usize, SeqCst);
        for _ in 0..22 {
            street(112., 0.4, None);
        }
        let notices = street_events();
        assert_eq!(
            notices
                .iter()
                .filter(|e| **e == Event::Contact(theirs_id, 0))
                .count(),
            1,
            "{notices:?}"
        );
        stand(walker.entity, [113., 70., 7.], 0.);
        LAST_SAID.lock().unwrap().push((walker.entity as u64, 42));
        for _ in 0..30 {
            street(116., 0.5, None);
        }
        assert!(
            close(where_is(walker.entity), [113., 70., 7.]),
            "keep local task"
        );
        let spoken = street_events();
        assert_eq!(
            spoken
                .iter()
                .filter(|e| **e == Event::Contact(theirs_id, 42))
                .count(),
            1,
            "{spoken:?}"
        );
        NATIVE_FOCUS.store(0, SeqCst);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(3400) {
            street(116., 0.5, None);
        }
        assert!(
            close(where_is(walker.entity), [116., 70., 7.]),
            "host resumes"
        );
        return;
    }
    // A gun in the hand, a fire on both, and an open door.
    let busy = |gun: bool, fire: bool| {
        let mut one = someone(112.0, 0.4, None);
        one.seen.burning = fire;
        one.seen.held = gun.then_some(Held {
            model: BOTTLE,
            place: [0.0, 1.0, 0.5],
            turn: [0.0, 0.0, 0.0, 1.0],
        });
        let mut car = lorry(117.0);
        car.hurt.burning = fire;
        friend.send_street(
            vec![RawCar {
                car,
                away: 5.0,
                motor: None,
                parts: Some((pose(0.8), vec![-1, 0, 1])),
            }],
            vec![one],
        );
        frame(host(near_me, JASON, 0.2));
        draw_cars();
    };
    ORDERED_THINGS.lock().unwrap().clear();
    (0..80).for_each(|_| busy(true, true));
    let list = std::mem::take(&mut *ORDERED_THINGS.lock().unwrap());
    assert_eq!(list.len(), 1, "one gun, not one a frame");
    let (call, number, place) = list[0];
    // In front of somebody who is turned by 0.5.
    let (sin, cos) = 0.5f32.sin_cos();
    let hand = [112.0 - sin, 70.0 + cos, 7.5];
    assert!(close(place_of(&place), hand), "{:?}", place_of(&place));
    let copy_of_gun = new_thing(0.0);
    let call: extern "system" fn(*const u32, u32, *mut u8) = unsafe { std::mem::transmute(call) };
    call(&number, 7, copy_of_gun);
    (0..10).for_each(|_| busy(true, true));
    assert!(close(where_is(copy_of_gun), hand));
    let burns = |who: *mut u8| FIRES.lock().unwrap().contains(&(who as u64));
    assert!(burns(walker.entity) && burns(their_lorry));
    let lorry_now = cars
        .borrow()
        .iter()
        .find(|c| c.entity == their_lorry)
        .unwrap()
        .get();
    assert!(near(lorry_now[0][4], 0.8, 1e-3), "{lorry_now:?}");
    // The copy goes up here because it burns: the host's own car does that.
    street_events();
    assert_eq!(blow_up_at(0, [117.0, 52.0]), 0);
    (0..80).for_each(|_| busy(false, false));
    let news = street_events();
    assert!(
        !news.iter().any(|e| matches!(e, Event::Blast(_))),
        "{news:?}"
    );
    assert!(!burns(walker.entity) && !burns(their_lorry));
    assert_eq!(
        GONE_THINGS.lock().unwrap().last(),
        Some(&(copy_of_gun as u64))
    );
    // The friend's own body: their gun is a thing, the one of the story hides.
    let of_the_story = new_thing(1.0);
    GUNS.lock().unwrap().push((who, of_the_story as u64));
    WORN.lock().unwrap().push((who, of_the_story as u64));
    let sees = |fire: bool| Player {
        burning: fire,
        ..host(near_me, JASON, 0.2)
    };
    (0..60).for_each(|_| frame(sees(true)));
    assert!(burns(body.entity));
    assert!(SHOWN_GUNS.lock().unwrap().contains(&(who, 0)));
    assert!(HOLSTERS.lock().unwrap().contains(&(who, 9, 0)));
    (0..60).for_each(|_| frame(sees(false)));
    assert!(!burns(body.entity));
    GUNS.lock().unwrap().clear();
    WORN.lock().unwrap().clear();
    // Ours goes to them, and something of the host's world sets us on fire.
    friend.tell(&Event::Burn);
    (0..20).for_each(|_| frame(sees(false)));
    assert!(burns(me.entity) && friend.friend().unwrap().burning);
    FIRES.lock().unwrap().clear();
    for _ in 0..80 {
        street(112.0, 0.4, None);
    }
    // Hits: what we do to a copy is for the host to decide.
    assert!(
        CAN_FALL
            .lock()
            .unwrap()
            .contains(&(walker.entity as u64, 0))
    );
    street_events();
    friend.shots(usize::MAX);
    let still = |frames: usize| (0..frames).for_each(|_| street(112.0, 0.4, None));
    let hits = |victim: *mut u8, attacker: u32| {
        let (sum, result) = (zeroed(0x100), zeroed(0x80));
        unsafe {
            put(sum, 0x10, 9u64);
            put(sum, 0x20, victim);
            put(sum, 0x60, attacker);
            put(sum, 0x68, 0x55u64);
            put(sum, 0x70, 40.0f32);
            put(sum, 0x7C, 0xABCu32);
        }
        type HitFn = extern "system" fn(*mut u8, *mut u8) -> u8;
        let hit: HitFn = unsafe { std::mem::transmute(game + 0x172_B5C0) };
        let counts = hit(sum, result) == 1;
        let marks = unsafe { (result.add(8).read() & 1, sum.add(0x58).read() & 1) };
        assert_eq!(marks, if counts { (0, 0) } else { (1, 1) });
        let went_on = OWN_HITS.lock().unwrap().pop();
        assert_eq!(went_on, counts.then_some(victim as usize));
        // One that was worked out before is not told again.
        if !counts {
            hit(sum, result);
            assert_eq!(OWN_HITS.lock().unwrap().pop(), Some(victim as usize));
        }
        !counts
    };
    let nobody = 0x1_FFFF;
    assert!(hits(walker.entity, person_number(10)));
    assert!(
        hits(walker.entity, nobody),
        "what happens to a copy is not real"
    );
    assert!(hits(body.entity, person_number(10)), "not each other");
    assert!(!hits(story.entity, person_number(10)), "not the host's");
    assert!(!hits(me.entity, nobody), "falling hurts");
    still(20);
    let told_hit = fight::Hit {
        victim: theirs_id,
        attacker: MINE,
        amount: 40.0,
        weapon: 0xABC,
        bone: 0x55,
        flags: 9,
    };
    assert_eq!(street_events(), [Event::Hit(told_hit)]);
    // Theirs, on us.
    friend.tell(&Event::Hit(fight::Hit {
        victim: YOURS,
        attacker: theirs_id,
        ..told_hit
    }));
    still(20);
    let harm = (
        me.entity as usize,
        walker.entity as usize,
        40.0,
        0xABC,
        0x55,
        9,
    );
    assert_eq!(std::mem::take(&mut *HURTS.lock().unwrap()), [harm]);
    // An explosion has nobody to measure from.
    friend.tell(&Event::Hit(fight::Hit {
        victim: YOURS,
        attacker: fight::NOBODY,
        ..told_hit
    }));
    still(20);
    let harms = std::mem::take(&mut *HURTS.lock().unwrap());
    assert_eq!(harms.len(), 1);
    assert_eq!(
        (harms[0].0, harms[0].1),
        (me.entity as usize, me.entity as usize)
    );
    // Shots.
    let shoots = |who: *mut u8, y: f32| {
        let (part, weapon, shot) = (zeroed(0x1200), zeroed(0x40), zeroed(0x80));
        unsafe {
            put(part, 0x28, weapon);
            put(weapon, 0x20, 0xABCu32);
            put(shot, 8, who);
            put(shot, 0x50, [100.0, y, 8.0, 0.0f32]);
            put(shot, 0x60, [130.0, y, 8.0, 0.0f32]);
            let shoot: extern "system" fn(*const u8, *const u8) =
                std::mem::transmute(game + 0x141_7D80);
            shoot(part, shot);
        }
    };
    shoots(me.entity, 20.0);
    shoots(walker.entity, 20.0);
    assert_eq!(OWN_SHOTS.load(SeqCst), 2);
    still(20);
    let shot = Shot {
        shooter: MINE,
        from: [100.0, 20.0, 8.0],
        to: [130.0, 20.0, 8.0],
        weapon: 0xABC,
        quiet: 0,
    };
    let heard: Vec<_> = friend.shots(usize::MAX).iter().map(|n| n.shot).collect();
    assert_eq!(heard, [shot]);
    let by_them = Shot {
        shooter: theirs_id,
        ..shot
    };
    friend.tell_shots([shot, by_them]);
    still(20);
    assert_eq!(
        std::mem::take(&mut *FIRED.lock().unwrap()),
        [(who, 0xABC), (walker.entity as u64, 0xABC)]
    );
    // Explosions: ours happen in the host's game, and come back to be seen.
    assert_eq!(blow_up(me.entity as u64, 50.0), 0);
    assert_eq!(OWN_BLASTS.load(SeqCst), 0);
    still(20);
    let events = street_events();
    let [Event::Blast(blast)] = events[..] else {
        panic!("{events:?}")
    };
    assert_eq!(
        (blast.kind, blast.place, blast.scale),
        (4, [50.0, 60.0, 7.0], 1.0)
    );
    assert_eq!(
        (blast.owner, blast.heard, blast.unseen),
        (MINE, true, false)
    );
    friend.tell(&events[0]);
    still(20);
    assert_eq!(
        std::mem::take(&mut *EXPLODED.lock().unwrap()),
        [(0, 50.0, 1.0)]
    );
    assert_eq!(OWN_BLASTS.load(SeqCst), 1, "this one is shown");
    assert_eq!(street_events(), []);
    // The host's story: into a seat, out of it to a place close by, to one far
    // away, and dead.
    PLACED.lock().unwrap().clear();
    PUT_THINGS.lock().unwrap().clear();
    let now = place_of(&unsafe { me.entity.add(0x40).cast::<Matrix>().read() });
    friend.tell(&Event::Go {
        car: false,
        place: [now[0] + 9.0, now[1], now[2]],
        heading: Some(1.5),
    });
    still(20);
    let all = placed();
    let ours = all.iter().find(|p| near(p.0[3], 1.5, 1e-4));
    assert!(
        ours.is_some_and(|p| near(p.0[0], now[0] + 9.0, 1e-3)),
        "{all:?}"
    );
    assert!(close(where_is(me.entity), [now[0] + 9.0, now[1], now[2]]));
    TELEPORT.store(0, SeqCst);
    friend.tell(&Event::Go {
        car: false,
        place: [now[0] + 400.0, now[1], now[2]],
        heading: None,
    });
    still(20);
    let x = f32::from_bits(TELEPORT.swap(0, SeqCst));
    assert!(near(x, now[0] + 400.0, 1e-2), "through the loading: {x}");
    stand(me.entity, now, 0.0);
    friend.tell(&Event::Sit(their_car, 1));
    still(20);
    assert_eq!(
        sits(me.entity),
        Some((their_lorry as usize, 1)),
        "their car"
    );
    // Out again, then there.
    friend.tell(&Event::Go {
        car: false,
        place: now,
        heading: None,
    });
    still(20);
    assert_eq!(sits(me.entity), None);
    friend.tell(&Event::Health(0));
    still(20);
    assert!(DEAD.lock().unwrap().contains(&id_of(me.entity as usize)));
    assert_eq!(friend.friend().unwrap().health, 0);
    DEAD.lock().unwrap().clear();
    HEALTHS.lock().unwrap().clear();
    protected();
    placed();
    still(20);
    // Damage to their car: put right unless we did it.
    let lorry_is = || car_of(their_lorry as u64);
    // Until the shots are forgotten.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        still(1);
    }
    change_car(their_lorry as u64, |c| c.parts[1] = 100);
    still(60);
    assert_eq!(lorry_is(), Hurt::default());
    assert_eq!(street_events(), []);
    shoots(me.entity, 50.0);
    change_car(their_lorry as u64, |c| c.parts[1] = 100);
    still(60);
    let loss = Hurt {
        parts: [0, 155, 0],
        ..Hurt::default()
    };
    assert_eq!(street_events(), [Event::Loss(their_car, loss)]);
    // Their car is dented: ours is too, as soon as the game lets it.
    DENTS_KIND.store(game + 0x620_9280, SeqCst);
    patch(
        0x620_9298,
        &(dents_follow as *const () as usize).to_le_bytes(),
    );
    let harm = dentable(their_lorry as usize);
    // It lost two parts, a door and a wheel over there: ours does as well. For
    // the last part there is no room to fall.
    let groups = shedding(their_lorry as usize);
    friend.tell(&Event::Shed(their_car, false, [1, 2, 3, 4].into()));
    still(100);
    let done = std::mem::take(&mut *SHED.lock().unwrap());
    let vehicle = their_lorry as u64;
    let once = [
        ("door", vehicle, 7),
        ("wheel", harm as u64, 1),
        ("falls", groups.1, 1),
        ("falls", groups.1, 4),
        ("gone", groups.1, 4),
    ];
    assert_eq!(done, once);
    still(60);
    assert_eq!(std::mem::take(&mut *SHED.lock().unwrap()), [], "once");
    assert_eq!(street_events(), [], "and it is not told back");
    // We break something off it: told.
    shoots(me.entity, 50.0);
    unsafe { groups.0.add(5).write(-1) };
    still(60);
    assert_eq!(street_events(), [Event::Shed(their_car, false, [5].into())]);
    // Over there it is mended.
    friend.tell(&Event::Shed(their_car, true, [].into()));
    still(100);
    assert_eq!(*MENDED.lock().unwrap(), [vehicle]);
    assert_eq!(std::mem::take(&mut *SHED.lock().unwrap()), []);
    assert_eq!(street_events(), []);
    friend.tell(&Event::Dent(
        their_car,
        Dent {
            points: POINTS as u16,
            first: 4,
            step: 0.01,
            moves: vec![(0, [10, 0, -20]), (30, [0, 5, 0])],
        },
    ));
    still(60);
    assert_eq!(dent_at(their_lorry as usize, 4), None);
    unsafe { put(harm, 0x29C, 1u8) };
    // It is tried again, but not in every look.
    std::thread::sleep(Duration::from_millis(500));
    still(60);
    let dented = |at| dent_at(their_lorry as usize, at).unwrap();
    for (at, to) in [
        (4, [4.1, 1.0, -2.2]),
        (5, [5.0, 1.0, -2.0]),
        (34, [34.0, 1.05, -2.0]),
    ] {
        for point in dented(at) {
            assert!(
                (0..3).all(|k| near(point[k], to[k], 1e-4)),
                "{at} {point:?}"
            );
            assert_eq!(point[3], 9.0);
        }
    }
    let done = std::mem::take(&mut *DENTED.lock().unwrap());
    assert_eq!(done, ["made", "told", "followed"], "once");
    assert_eq!(locks(), [], "all given back");
    assert_eq!(street_events(), []);
    // The game goes on working on it: that is no reason to do it all again.
    for _ in 0..4 {
        works_on(their_lorry as usize, 12);
        still(60);
    }
    assert_eq!(*DENTED.lock().unwrap(), [""; 0], "not again");
    assert_eq!(street_events(), []);
    let mut flat = lorry(117.0);
    flat.hurt = Hurt {
        parts: [255, 100, 255],
        tyres: 2,
        windows: 4,
        down: 0,
        wrecked: false,
        burning: false,
    };
    // With its lamps on and the siren; group 50 is not on this car.
    flat.lamps = Lamps {
        on: 1 << 3 | 1 << 40 | 1 << 50,
        siren: 4,
        engine: true,
        radio: 0x4AEC_77DA,
        dirt: [3, 15],
        horn: true,
        locks: 0,
        alarm: false,
    };
    let falls = |hurt: Hurt, dead: bool| {
        let mut one = someone(112.0, 0.4, None);
        one.seen.dead = dead;
        one.seen.lean = dead.then_some([0.6, 0.0, 0.0, 0.8]);
        let lamps = Lamps {
            horn: dead,
            ..flat.lamps
        };
        let now = Car {
            hurt,
            lamps,
            ..flat
        };
        friend.send_street(vec![now.into()], vec![one]);
        frame(host(near_me, JASON, 0.2));
    };
    let skin = zeroed(0x100);
    CAR_SKIN.store(skin as usize, SeqCst);
    let lit = || {
        let own = lamps_for(unsafe { their_lorry.add(0x9C).cast::<u32>().read() });
        unsafe {
            (
                own.add(0x20).cast::<u64>().read(),
                own.add(0x60).read() >> 3,
                own.add(0x90).read() & 4 != 0,
            )
        }
    };
    unsafe {
        put(
            lamps_for(their_lorry.add(0x9C).cast::<u32>().read()),
            0x20,
            1u64 << 9,
        )
    };
    // And somebody falls over dead.
    (0..60).for_each(|_| falls(flat.hurt, true));
    assert_eq!(lorry_is(), flat.hurt);
    assert_eq!(*HONKS.lock().unwrap(), [their_lorry as usize]);
    let dirt = [0xA4, 0xBC].map(|at| unsafe { skin.add(at).cast::<f32>().read() });
    assert_eq!(dirt, [0.2, 1.0]);
    let tuned = std::mem::take(&mut *TUNED.lock().unwrap());
    assert_eq!(tuned[0], (their_lorry as u64, 0x4AEC_77DA, 1));
    // It plays what they hear, so nothing is asked any more.
    let (radio, station, about) = (zeroed(0x400), zeroed(0x400), zeroed(0x10));
    unsafe {
        put(radio, 0x3D7, 1u8);
        put(radio, 0x1C0, station);
        put(station, 0x360, about);
        put(about, 8, 0x4AEC_77DAu32);
    }
    RADIO_OF.store(radio as usize, SeqCst);
    std::thread::sleep(Duration::from_millis(550));
    let asked = LAMPS_ASKED.load(SeqCst);
    (0..10).for_each(|_| falls(flat.hurt, true));
    assert_eq!(lit(), (1 << 3 | 1 << 40, 4, true));
    assert!(LAMPS_ASKED.load(SeqCst) - asked <= 3, "not in every frame");
    assert_eq!(
        NO_BUMPS.lock().unwrap().last(),
        Some(&(walker.entity as u64, 0))
    );
    let up = unsafe { walker.entity.add(0x40).cast::<Matrix>().read() }[2][2];
    assert!(near(up, 0.28, 0.01), "{up}");
    assert!(close(where_is(walker.entity), [112.0, 70.0, 7.0]));
    (0..60).for_each(|_| falls(Hurt::default(), false));
    assert_eq!(*HONKS.lock().unwrap(), [], "they let go of it");
    assert_eq!(lorry_is(), Hurt::default());
    let bumps = NO_BUMPS.lock().unwrap().last().copied();
    assert_ne!(bumps, Some((walker.entity as u64, 0)));
    // How we are goes to the host.
    HEALTHS.lock().unwrap().push((me.entity as usize, 100.0));
    still(20);
    assert_eq!(friend.friend().unwrap().health, 128);
    DEAD.lock().unwrap().push(id_of(me.entity as usize));
    still(20);
    assert_eq!(friend.friend().unwrap().health, 0);
    DEAD.lock().unwrap().clear();
    HEALTHS.lock().unwrap().clear();
    // They get into the car and go along with it.
    (0..60).for_each(|_| street(112.0, 0.5, Some(-1)));
    assert_eq!(sits(walker.entity), Some((their_lorry as usize, -1)));
    stand(walker.entity, [117.0, 51.0, 7.0], 0.0);
    (0..60).for_each(|_| street(120.0, 0.5, Some(-1)));
    assert!(close(where_is(their_lorry), [125.0, 50.0, 7.0]));
    assert!(close(where_is(walker.entity), [125.0, 51.0, 7.0]));
    // The host drives that car now: the same copy, no new one.
    let drives_it = |x: f32| Player {
        car: Some(lorry(x)),
        seat: Some((their_car, -1)),
        ..host(near_me, JASON, 0.2)
    };
    SEATS
        .lock()
        .unwrap()
        .retain(|s| s.0 != walker.entity as usize);
    let count = DELETED.lock().unwrap().len();
    for _ in 0..60 {
        friend.send_street(Vec::new(), vec![someone(112.0, 0.5, None)]);
        frame(drives_it(128.0));
    }
    assert_eq!(sits(body.entity), Some((their_lorry as usize, -1)));
    assert!(close(where_is(their_lorry), [128.0, 50.0, 7.0]));
    assert!(ORDERED.lock().unwrap().is_empty(), "no second one");
    // They leave it, and the street has it again.
    let calls = |x: f32| {
        friend.send_street(vec![lorry(x).into()], vec![someone(112.0, 0.5, None)]);
        frame(host(near_me, JASON, 0.2));
    };
    for _ in 0..20 {
        friend.send_street(vec![lorry(128.0).into()], vec![someone(112.0, 0.5, None)]);
        frame(drives_it(128.0));
    }
    (0..170).for_each(|_| calls(130.0));
    assert!(close(where_is(their_lorry), [130.0, 50.0, 7.0]));
    assert_eq!(DELETED.lock().unwrap().len(), count);
    // We take it: under the number the host knows it by.
    SEATS
        .lock()
        .unwrap()
        .push((me.entity as usize, their_lorry as usize, -1));
    (0..40).for_each(|_| calls(130.0));
    let sent = friend.friend().unwrap();
    assert_eq!(sent.seat, Some((their_car, -1)));
    assert_eq!(sent.car.unwrap().id, their_car);
    assert_eq!(
        FROZEN.lock().unwrap().last(),
        Some(&(their_lorry as u64, 0))
    );
    SEATS.lock().unwrap().clear();
    stand(me.entity, [100.0, 50.0, 7.0], 0.0);
    // Off: every copy goes, and the game fills its own street again.
    assert_eq!(by_chance(), [0, 0, 1]);
    on(0);
    (0..20).for_each(|_| calls(130.0));
    assert_eq!(DELETED.lock().unwrap().last(), Some(&(their_lorry as u64)));
    let last = GONE_PEOPLE.lock().unwrap().last().copied();
    assert_eq!(last, Some(walker.entity as u64));
    assert!(LISTS.lock().unwrap().is_empty(), "no list is left");
    assert_eq!(by_chance(), [1, 1, 0], "the game's own again");
    on(1);

    // The host's side: who is around, read from the lists.
    one_world::hook::stand_at(game);
    let skeletons = zeroed(0x200);
    unsafe { put(skeletons, 0xA8, skeleton_way as *const () as usize) };
    let kind = zeroed(0x80);
    unsafe { put(kind, 0x5C, 0x77u32) };
    let (van, near_van) = (lorries.fill(4, 32, 2), walkers.fill(5, 24, 5));
    let distant = walkers.fill(6, 25, 5);
    unsafe {
        put(van.entity, 0x30, 2u8);
        put(van.entity, 0x9C, 0x4_0000u32 | 32);
        for one in [&van, &near_van, &distant] {
            put(one.entity, 0x34, 1u8);
            put(one.entity, 0x20, kind);
            put(one.entity, 0, skeletons);
            put(one.entity, 0x1F0, one.skeleton);
        }
    }
    stand(distant.entity, [800.0, 60.0, 7.0], 0.0);
    dress(near_van.entity as u64, outfit(700));
    SEATS
        .lock()
        .unwrap()
        .push((near_van.entity as usize, van.entity as usize, 1));
    let mut teller = Street::default();
    let spots = [[100.0, 50.0, 7.0]];
    let their_gun = new_thing(0.0);
    let near_place = where_is(near_van.entity);
    stand(
        their_gun,
        [near_place[0], near_place[1], near_place[2] + 1.0],
        0.0,
    );
    GUNS.lock()
        .unwrap()
        .push((near_van.entity as u64, their_gun as u64));
    FIRES.lock().unwrap().push(van.entity as u64);
    let none = [std::ptr::null(); 2];
    let garage = Garage::default();
    let (cars_told, people_told) =
        unsafe { teller.tell(&garage, none, [0; 2], &spots) }.expect("the first time");
    assert!(unsafe { teller.tell(&garage, none, [0; 2], &spots) }.is_none());
    TRAIN.store(0x5_0077, SeqCst);
    let mut other = Street::default();
    let train = unsafe { other.tell(&garage, none, [0; 2], &spots) }.unwrap();
    assert!(train.0.is_empty() && train.1.is_empty(), "nor who is in it");
    TRAIN.store(0, SeqCst);
    let (van_id, rider_id) = (4 | 2 << 17 | 3 << 22, 5 | 3 << 17 | 3 << 22);
    assert_eq!((cars_told.len(), cars_told[0].car.id), (1, van_id));
    assert_eq!(cars_told[0].car.model, 0x5_0077);
    assert!(cars_told[0].parts.is_some() && cars_told[0].car.hurt.burning);
    assert_eq!(people_told.len(), 1);
    let rider = &people_told[0].seen;
    let held = rider.held.expect("the gun");
    assert!(close(held.place, [0.0, 0.0, 1.0]), "{held:?}");
    assert!(!rider.burning);
    GUNS.lock().unwrap().clear();
    FIRES.lock().unwrap().clear();
    assert_eq!((rider.id, rider.seat), (rider_id, Some((van_id, 1))));
    assert_eq!(rider.clothes, outfit(700));
    let by = |id| unsafe { one_world::hook::by_number(id) };
    assert_eq!(by(van_id), van.entity.cast_const());
    assert!(by(van_id + (1 << 22)).is_null(), "another one by now");
    assert!(by(van_id & !0x3E_0000 | 0x3E_0000).is_null());
    SEATS.lock().unwrap().clear();

    // What the host's scripts do with the friend's body. Through the hooks of
    // the loaded mod, which is a guest and lets everything by, into the game's
    // own code, and through the ones here, which listen.
    {
        use one_world::hook::{self, Told, in_place_of, set_partner, take_story};
        let ask = |at: usize, args: &mut [u64]| script(in_place_of(at).unwrap(), args);
        let bits = |v: f32| u64::from(v.to_bits());
        let one = [who, 1];
        let van_handle = van.entity as u64;
        let go = |at: usize, who: u64| {
            ask(
                at,
                &mut [
                    who,
                    1,
                    bits(1.0) | bits(2.0) << 32,
                    bits(3.0),
                    bits(0.5),
                    0,
                    1,
                    0,
                    0,
                ],
            );
        };
        LIVE_THREADS.lock().unwrap().extend([5, 6]);
        THREAD.store(5, SeqCst);
        PUT_THINGS.lock().unwrap().clear();
        SEATS.lock().unwrap().clear();
        // Nobody to listen for.
        go(0x3C1_3640, who);
        assert_eq!(take_story(), []);
        set_partner(body.entity as usize, van.entity as usize);
        // No mission learns that we hurt the friend, only that others did.
        let hurt = |victim: u64, by: u64| {
            let mut args = [victim, 1, by, 1, 0x0200_0000, 0];
            let mut back = [0u64; 2];
            let mut asked = (args.as_mut_ptr(), back.as_mut_ptr(), 0i32);
            type Asks = extern "system" fn(*mut (*mut u64, *mut u64, i32));
            let call: Asks = unsafe { std::mem::transmute(in_place_of(0x3C0_81B0).unwrap()) };
            call(&mut asked);
            back[0]
        };
        let [us, other] = [0x6_0000u32, 0x6_0005].map(|number| {
            let one = zeroed(0x200);
            unsafe { put(one, 0x9C, number) };
            one as u64
        });
        assert_eq!(
            [hurt(who, us), hurt(who, other), hurt(other, us)],
            [0, 1, 1]
        );
        go(0x3C1_3640, who);
        assert_eq!(take_story(), [], "no mission");
        assert!(!unsafe { hook::mission_runs() });
        ask(0x446_8310, &mut [1, 2, 0]);
        assert!(!unsafe { hook::mission_runs() }, "it has no parts");
        go(0x3C1_3640, who);
        let told_go = |car: bool, heading| Told::Go {
            car,
            place: [1.0, 2.0, 3.0],
            heading,
        };
        assert_eq!(take_story(), [told_go(false, Some(0.5))]);
        ask(0x446_5BB0, &mut [1, 0]);
        ask(0x446_8310, &mut [1, 2, 0]);
        // Parts alone make no mission: nothing here says what it was started for.
        assert!(!unsafe { hook::mission_runs() });
        go(0x3C1_35B0, who);
        go(0x3C1_3760, who);
        go(0x3C1_36D0, van_handle);
        go(0x3C1_3640, near_van.entity as u64);
        assert_eq!(
            take_story(),
            [
                told_go(false, Some(0.5)),
                told_go(false, None),
                told_go(true, None)
            ]
        );
        assert_eq!(
            PUT_THINGS.lock().unwrap().len(),
            7,
            "the game does them all"
        );
        // The mod's own do not come back as the story's.
        unsafe { hook::put([who, 1], [1.0, 2.0, 3.0], 0.5) };
        assert_eq!(take_story(), []);
        let last = PUT_THINGS.lock().unwrap().last().copied();
        assert_eq!(last, Some((who, [1.0, 2.0, 3.0, 0.5])));
        // Its markers, and not those of another script.
        let ours = [7.0, 8.0, 9.0];
        MARKS.lock().unwrap().clear();
        let place = [bits(4.0) | bits(5.0) << 32, bits(6.0)];
        ask(0x44B_BFE0, &mut [0x61, place[0], place[1]]);
        ask(0x44B_C040, &mut [0x62, who, 1, 0, 0, 0, 0, 0]);
        ask(0x44B_C1C0, &mut [0x63, place[0], place[1], bits(25.0), 0]);
        ask(0x44B_C290, &mut [0x68, 0xA2EA, 0]);
        THREAD.store(6, SeqCst);
        ask(0x44B_BFE0, &mut [0x64, place[0], place[1]]);
        THREAD.store(5, SeqCst);
        let ids: Vec<u64> = MARKS.lock().unwrap().iter().map(|m| m.id.into()).collect();
        assert_eq!(ids.len(), 5);
        for change in [0x70, 0x71, 0x72] {
            ask(0x44B_C2F0, &mut [ids[0], change]);
        }
        ask(0x44B_C550, &mut [ids[0], 0x71]);
        ask(0x44B_C630, &mut [ids[0], 0x65]);
        ask(0x44B_C690, &mut [ids[0], 0x66]);
        ask(0x44C_29C0, &mut [ids[0], 0x67, 1]);
        ask(0x44B_CE30, &mut [ids[0], bits(0.75)]);
        let told = unsafe { hook::marks(ours) };
        let mark = |style, round, place| Mark {
            style,
            round,
            place,
            ..Mark::default()
        };
        let first = Mark {
            label: 0x66,
            sprite: 0x67,
            changes: vec![0x70, 0x72],
            scale: 0.75,
            ..mark(0x65, 0.0, [4.0, 5.0, 6.0])
        };
        let all = [
            first,
            mark(0x62, 0.0, ours),
            mark(0x63, 25.0, [4.0, 5.0, 6.0]),
            mark(0x68, 30.0, [1.0, 2.0, 3.0]),
        ];
        let all: Vec<_> = ids.iter().map(|id| *id as u32).zip(all).collect();
        assert_eq!(told, all, "the one on the friend is on us");
        MARKS.lock().unwrap().remove(1);
        assert_eq!(unsafe { hook::marks(ours) }.len(), 3, "one is gone");
        // What it does with doors, and not the mod or another script.
        let door = |with: [u64; 5], at: usize| ask(at, &mut { with });
        let half = bits(0.5);
        door([0xD1, half, 1, 2, 0], 0x3CD_6E50);
        door([0xD1, half, 1, 2, 0], 0x3CD_6E50);
        door([0xD1, 1, 0x10, 0x10, 0], 0x3CD_5FF0);
        door([0xD1, 1, 0x10, 0, 0], 0x3CD_5FF0);
        door([0xD2, half, 1, 2, 0], 0x3CD_6E50);
        door([0xD2, 1, 0, 0, 0], 0x3CC_E120);
        door([0xD2, 3, 0, 0, 0], 0x3CD_6E00);
        THREAD.store(6, SeqCst);
        door([0xD3, half, 1, 2, 0], 0x3CD_6E50);
        THREAD.store(5, SeqCst);
        // Blood on our own people is told, on those of the host it is refused.
        type Bleed = extern "system" fn(usize, u32, f32, f32, u8, u8, u8);
        let bleeds: Bleed = unsafe { std::mem::transmute(in_place_of(0x156_4C90).unwrap()) };
        let washes: extern "system" fn(usize) =
            unsafe { std::mem::transmute(in_place_of(0x5E8_F500).unwrap()) };
        hook::set_front(Some(Front {
            copies: [(0x5000, 9)].into(),
            live: true,
            ..Front::default()
        }));
        BLED.lock().unwrap().clear();
        hook::take_blood();
        let wounds = Blood {
            pack: 7,
            how: [0.5, 1.0],
            flags: [true, false, false],
        };
        for who in [0x5000, 0x6000] {
            bleeds(who, 7, 0.5, 1.0, 1, 0, 0);
            washes(who);
        }
        let both = [(0x6000, wounds), (0x6000, Blood::default())];
        assert_eq!(hook::take_blood(), both);
        assert_eq!(std::mem::take(&mut *BLED.lock().unwrap()), both);
        unsafe { hook::bleed(0x5000 as *const u8, &wounds) };
        assert_eq!(hook::take_blood(), []);
        assert_eq!(
            std::mem::take(&mut *BLED.lock().unwrap()),
            [(0x5000, wounds)]
        );
        hook::set_front(None);
        tyres_smoke(&mut patch);
        car_in_pieces(&mut patch);
        // Glass we hit is told, but not what is broken or falls apart already.
        type HitGlass = extern "system" fn(u32, u8, &[f32; 4], &[f32; 4], u64);
        let hits: HitGlass = unsafe { std::mem::transmute(in_place_of(0x4BA_C770).unwrap()) };
        panes(game as *mut u8, [1.0, 2.0, 3.0]);
        hook::take_glass();
        for pane in [0, 1, 2, 3, 0x8000, 0xFFFF] {
            hits(pane, 4, &[1.0, 2.5, 3.0, 7.0], &[0.0, 8.0, 0.0, 0.0], 0);
        }
        let hit = Glass {
            pane: [1.0, 2.0, 3.0],
            how: 4,
            at: [1.0, 2.5, 3.0],
            push: [0.0, 8.0, 0.0],
        };
        assert_eq!(hook::take_glass(), [hit]);
        assert_eq!(std::mem::take(&mut *GLASS_HITS.lock().unwrap()).len(), 6);
        // What comes next here is what the host's has, once that is known.
        let mut jump = vec![0xFF, 0x25, 0, 0, 0, 0];
        jump.extend((pick_own as *const () as usize).to_le_bytes());
        patch(0x245_DDB0, &jump);
        let station = the_station();
        unsafe { put(game as *mut u8, 0xAB5_CDF8, 0x50usize) };
        line_up(&[0x51]);
        *SONG.lock().unwrap() = [20.0, 180.5];
        let plan = |next: Option<u32>| {
            let song = fight::Song {
                at: 20.0,
                long: 180.5,
                now: [SORT, 0x51],
                next: next.map(|n| [SORT, n]),
            };
            unsafe { hook::plan_song(0x4AEC_77DA, song) };
        };

        type Need = unsafe extern "system" fn(usize) -> u8;
        type Pick = unsafe extern "system" fn(usize, *mut u8);
        let need: Need = unsafe { std::mem::transmute(in_place_of(0x51C_C9A0).unwrap()) };
        let pick: Pick = unsafe { std::mem::transmute(in_place_of(0x245_DDB0).unwrap()) };
        let picks = || unsafe {
            let request = zeroed(0x130);
            pick(station, request);
            let kind = request.add(0x10).cast::<*const u8>().read();
            let track = request.add(0x18).cast::<*const u8>().read();
            let name = |d: *const u8| d.add(8).cast::<u32>().read();
            let how = request.add(0x44).cast::<u16>().read();
            (name(kind), name(track), how)
        };
        assert_ne!(unsafe { need(station) }, 0);
        assert_eq!(picks(), (0xAD, 0xADD, 0x101), "nobody said anything");
        plan(None);
        assert_eq!(unsafe { need(station) }, 0, "the host has not chosen yet");
        assert_eq!(picks(), (0xAD, 0xADD, 0x101), "our own");
        SONG.lock().unwrap()[0] = 175.0;
        assert_ne!(unsafe { need(station) }, 0, "it is about to end");
        SONG.lock().unwrap()[0] = 20.0;
        plan(Some(0x52));
        assert_ne!(unsafe { need(station) }, 0);
        assert_eq!(picks(), (SORT, 0x52, 0));
        plan(Some(0xBAD));
        assert_eq!(picks().1, 0xADD, "a song that is not here");
        line_up(&[0x99]);
        assert_eq!(picks().1, 0x51, "the host's, as ours plays something else");
        unsafe { put(game as *mut u8, 0xAB5_CDF8, 0usize) };
        // Its music, and not that of another script or the mod.
        hook::take_music();
        for (thread, which) in [(5, 71), (5, 71), (6, 72), (5, 73)] {
            THREAD.store(thread, SeqCst);
            ask(0x4BF_A2B0, &mut [which]);
        }
        THREAD.store(5, SeqCst);
        unsafe { hook::play_music(74) };
        assert_eq!(hook::take_music(), [71, 73]);
        assert_eq!(*MUSIC.lock().unwrap(), [71, 71, 72, 73, 74]);
        assert_eq!(unsafe { hook::music_now() }, Some(73));
        // What the host's scripts did to the map goes before our own.
        let off = Change {
            what: map::NO_PIECE,
            a: 0x1111,
            b: 0,
            place: [0.0; 3],
            round: 0.0,
            flags: [false; 2],
        };
        assert!(unsafe { hook::change_map(&off) });
        MAP_ASKED.lock().unwrap().clear();
        BUILT.store(1, SeqCst);
        ask(0x446_9F30, &mut [0x1111]);
        ask(0x446_9D40, &mut [0x1111]);
        ask(0x446_9F30, &mut [0x3333]);
        ask(0x3E9_3140, &mut [0x77, 0xC4A1, 1]);
        let asked = std::mem::take(&mut *MAP_ASKED.lock().unwrap());
        assert_eq!(
            asked,
            [
                (1, vec![0x1111]),
                (0, vec![0x3333]),
                (3, vec![0x77, 0xC4A1, 1])
            ]
        );
        let known: Vec<_> = hook::map_changes().iter().map(|c| c.1).collect();
        assert_eq!(known[0], off);
        let room = Change {
            what: map::NO_SET,
            a: 0xC4A1,
            b: 0xB1D6,
            place: [10.0, 20.0, 30.0],
            flags: [true, false],
            ..off
        };
        assert_eq!((known.len(), known[2]), (3, room));
        hook::free_map();
        ask(0x446_9F30, &mut [0x1111]);
        assert_eq!(MAP_ASKED.lock().unwrap().last(), Some(&(0, vec![0x1111])));
        let order = |door: u64, what: u8, with: [u32; 4]| Order { door, what, with };
        unsafe { hook::order_door(&order(0xD4, 0, [0; 4])) };
        assert_eq!(
            DOOR_ORDERS.lock().unwrap().len(),
            9,
            "the game does them all"
        );
        let told: Vec<Order> = hook::door_orders().into_iter().map(|o| o.1).collect();
        let half = 0.5f32.to_bits();
        assert_eq!(
            told,
            [
                order(0xD1, 0, [half, 1, 2, 0]),
                order(0xD1, 1, [1, 0x10, 0, 0]),
                order(0xD2, 2, [1, 0, 0, 0]),
                order(0xD2, 3, [3, 0, 0, 0]),
            ]
        );
        // What a scene shows, and the things that are in it.
        let filmed =
            || unsafe { hook::filmed([Some([who, 1]), None], false, (false, false, None)) };
        assert_eq!(filmed(), None, "in no scene");
        ACTORS.lock().unwrap().push(who);
        assert_eq!(filmed(), Some(([1.0, 2.0, 3.0], [0.1, 0.2, 0.3], 45.0)));
        PLAYED_ON.store(1, SeqCst);
        assert_eq!(filmed(), None, "a small scene while the game is played");
        PLAYED_ON.store(0, SeqCst);
        let darkness = [0, 1, 2].map(|how| {
            SCRIPT_BLACK.store(how, SeqCst);
            unsafe { hook::dark() }
        });
        SCRIPT_BLACK.store(0, SeqCst);
        assert_eq!(darkness, [false, true, true]);
        let things = Row8::new(game, 4);
        let cup = things.fill(3, 0x8_0003, 0);
        let hidden = things.fill(4, 0x8_0004, 0);
        let other = things.fill(5, 0x8_0005, 0);
        let far = things.fill(6, 0x8_0006, 0);
        for (thing, x) in [(&cup, 0.0), (&hidden, 0.0), (&other, 0.0), (&far, 90.0)] {
            unsafe {
                put(thing.entity, 0x30, 4u8);
                put(thing.entity, 0x34, 1u8);
            }
            stand(thing.entity, [x, 0.0, 0.0], 0.0);
        }
        unsafe { put(hidden.entity, 0x34, 0u8) };
        let playing = [&cup, &hidden, &far].map(|t| t.entity as u64);
        ACTORS.lock().unwrap().extend(playing);
        let found = unsafe { hook::scene_things([1.0, 2.0, 3.0]) };
        assert_eq!(found, [[cup.entity as u64, 1]]);
        // Handles are few: none for those in no scene, and none of the last.
        NAMELESS.lock().unwrap().push(cup.entity as u64);
        assert_eq!(unsafe { hook::scene_things([1.0, 2.0, 3.0]) }, [[0; 2]; 0]);
        let names = zeroed(0x40);
        for (used, gets) in [(1000u32, true), (1700, false)] {
            unsafe {
                put(names, 0xC, [1850, used]);
                put(game as *mut u8, 0x98F_84A0, names);
                assert_eq!(hook::handle(cup.entity)[0] != 0, gets, "{used}");
                assert_ne!(hook::handle(far.entity)[0], 0, "has one");
            }
        }
        unsafe { put(game as *mut u8, 0x98F_84A0, 0usize) };
        NAMELESS.lock().unwrap().clear();
        unsafe { put(game as *mut u8, 0xABB_E7E0, 0usize) };
        // Who says what here.
        let (all, line) = (zeroed(0xC00), 5u32);
        TALKING.store(all as usize, SeqCst);
        let (said, cast) = (new_talk(0x77), zeroed(3 * 0x90));
        let persons = zeroed(0x40);
        let marks = zeroed(12);
        unsafe {
            put(game as *mut u8, 0xAB7_39C0, all);
            put(game as *mut u8, 0xABB_6918, persons);
            put(persons, 0, me.entity);
            put(persons, 8, [0x200u32, 3]);
            put(persons, 0x28, marks);
            put(persons, 0x30, 0x8000_0000u32);
            put(marks, 0, 0x8000_0000u32 | 5 << 17);
            put(said, 0x19C, 6i32);
            put(said, 0x1E4, line);
            put(said, 0x38, cast);
            put(said, 0x40, 3u16);
            // One is there, one is gone, one never was.
            for (i, who) in [5u32 << 17, 4 << 17, 0x1_FFFF].into_iter().enumerate() {
                put(cast, i * 0x90 + 0x58, who);
                put(cast, i * 0x90 + 0x6C, 40 + i as u32);
            }
        }
        let found = unsafe { hook::talks() };
        assert_eq!(found.len(), 1);
        let now = talk::Running {
            id: 0x77,
            state: 6,
            line: 5,
        };
        assert_eq!(found[0].now, now);
        assert_eq!(found[0].cast, [(40, me.entity as *const u8)]);
        unsafe { put(game as *mut u8, 0xAB7_39C0, 0usize) };
        // Two grenades, one of them the van's, and a place that is free.
        let grenades = [new_thing(2.0), new_thing(3.0)];
        let (list, first, marks) = (zeroed(0x40), zeroed(3 * 0x300), zeroed(12));
        unsafe {
            put(list, 0, first);
            put(list, 8, [0x300u32, 3]);
            put(list, 0x28, marks);
            put(list, 0x30, 0x8000_0000u32);
            for (i, grenade) in grenades.into_iter().enumerate() {
                put(first, i * 0x300 + 8, grenade as usize | 1);
                put(first, i * 0x300 + 0x2C, [rider_id, van_id][i]);
                put(marks, i * 4, 0x8000_0000u32);
            }
            put(game as *mut u8, 0x99A_AF70, list);
        }
        let all = grenades.map(|g| [g as u64, 1]);
        let of = |who: Option<*mut u8>| -> Vec<_> {
            let all = unsafe { hook::flying() }.into_iter();
            all.filter(|f| who.is_none_or(|w| f.owner == w.cast_const()))
                .map(|f| f.thing)
                .collect()
        };
        assert_eq!(of(None), all);
        assert_eq!(of(Some(van.entity)), all[1..]);
        assert!(of(Some(me.entity)).is_empty());
        ACTORS.lock().unwrap().clear();
        STARS.lock().unwrap().push((who, 4));
        assert_eq!(unsafe { hook::stars([who, 1]) }, 4);
        assert_eq!(unsafe { hook::stars([van_handle, 1]) }, 0);
        let record = |who| unsafe { hook::record([who, 1]) }.map(|r| (r.stars, r.score));
        assert_eq!(record(who), Some((4, 400)));
        unsafe { hook::put_stars([who, 1], 2) };
        assert_eq!(record(who), Some((2, 200)));
        unsafe { hook::put_stars([who, 1], 0) };
        assert_eq!(record(who), Some((0, 0)));
        assert_eq!(record(NO_RECORD), None, "not everybody has one");
        STARS.lock().unwrap().clear();
        THREAD.store(6, SeqCst);
        go(0x3C1_3640, who);
        assert_eq!(take_story(), [], "another script");
        THREAD.store(5, SeqCst);
        ask(0x4BF_8EA0, &mut [one[0], one[1], van_handle, 1, 2]);
        assert_eq!(take_story(), [Told::Sit(van.entity as usize, 2)]);
        assert_eq!(sits(body.entity), Some((van.entity as usize, 2)));
        protected();
        ask(0x3C1_3BE0, &mut [who, 1, 0, 0, 0, 1, 1]);
        assert_eq!(take_story(), [Told::Health(0)]);
        assert_eq!(protected(), [(0, who, 0)], "or it would not work");
        assert!(DEAD.lock().unwrap().contains(&id_of(body.entity as usize)));
        ask(0x446_4300, &mut [0]);
        ask(0x446_4340, &mut [0]);
        assert_eq!(take_story(), [Told::Failed, Told::Over]);
        // It wants them in a car, and that is for them to do.
        let gets_in = |who: u64, car: u64, seat: i32| {
            ask(
                0x4BF_A020,
                &mut [who, 1, car, 1, 20_000, seat as u32 as u64, bits(2.0), 1],
            );
            take_story()
        };
        assert_eq!(
            gets_in(who, van_handle, -1),
            [Told::Enter([van_handle, 1], -1)]
        );
        assert_eq!(
            gets_in(who, van_handle, -2),
            [Told::Enter([van_handle, 1], -2)]
        );
        assert_eq!(gets_in(other.entity as u64, van_handle, -1), []);
        assert_eq!(gets_in(who, 0, -1), []);
        // The same in a list of orders, which says for whom only at its end.
        let list = |number: u64, car: u64| {
            if car != 0 {
                assert_eq!(gets_in(0, car, 0), []);
            }
            ask(0x44B_D930, &mut [number]);
        };
        let does = |who: u64, number: u64| {
            ask(0x44C_77F0, &mut [who, 1, number]);
            take_story()
        };
        list(3, van_handle);
        list(4, 0);
        assert_eq!(does(who, 4), [], "nothing about a car");
        assert_eq!(does(other.entity as u64, 3), []);
        assert_eq!(does(who, 3), [Told::Enter([van_handle, 1], 0)]);
        list(3, 0);
        assert_eq!(does(who, 3), [], "the number is used again");
        // Weapons, but never taken away.
        ask(0x4A8_7EA0, &mut [who, 1, 0xBEEF, 0x10AD]);
        ask(0x4A8_7EA0, &mut [who, 1, 0, 0xD15C]);
        ask(0x4A8_7EA0, &mut [other.entity as u64, 1, 0xBEEF, 0x10AD]);
        assert_eq!(take_story(), [Told::Arm(0xBEEF, 0x10AD)]);
        // What it sets for both of us, and not what is only for the partner.
        let flags = |who: u64, which: u64, on: u64| {
            ask(0x4BD_8670, &mut [who, 1, which, on]);
            take_story()
        };
        assert_eq!(flags(who, 51, 1), [], "only them");
        assert_eq!(flags(us, 528, 1), []);
        assert_eq!(flags(other.entity as u64, 528, 1), []);
        assert_eq!(flags(who, 528, 1), [Told::Flag(528, Some(true))]);
        assert_eq!(flags(who, 528, 1), [], "again");
        assert_eq!(flags(who, 51, 0), []);
        assert_eq!(flags(us, 51, 0), [Told::Flag(51, Some(false))]);
        assert_eq!(flags(who, 528, 0), [Told::Flag(528, Some(false))]);
        assert_eq!(flags(who, 5000, 1), []);
        // The friend comes back in the middle of it.
        hook::forget_flags();
        assert!(!unsafe { hook::mission_runs() });
        assert_eq!(take_story(), [Told::Flag(51, Some(false))]);
        assert!(!unsafe { hook::mission_runs() });
        assert_eq!(take_story(), []);
        flags(us, 528, 0);
        LIVE_THREADS.lock().unwrap().clear();
        assert!(!unsafe { hook::mission_runs() });
        assert_eq!(
            take_story(),
            [Told::Flag(51, None), Told::Flag(528, None)],
            "all is as before"
        );
        set_partner(0, 0);
        DEAD.lock().unwrap().clear();
        HEALTHS.lock().unwrap().clear();
        SEATS.lock().unwrap().clear();
    }

    // What the guest told happens in the host's game.
    let [a, b] = [0; 2].map(|_| UdpSocket::bind("127.0.0.1:0").unwrap());
    let at_a = a.local_addr().unwrap();
    let here = Link::start(a, None, [9; 32], 1, true).unwrap();
    let there = Link::start(b, Some(at_a), [9; 32], 1, false).unwrap();
    let start = Instant::now();
    while !(here.connected() && there.connected()) {
        assert!(start.elapsed() < Duration::from_secs(8), "no connection");
        std::thread::sleep(Duration::from_millis(20));
    }
    on(0);
    frame(host(near_me, JASON, 0.2));
    let their_body = Someone {
        person: body.entity,
        id: id_of(body.entity as usize),
        handle: [who, 1],
    };
    let mut battle = Battle::default();
    let mut fights = |health: u8| {
        let scene = Scene {
            aim: None,
            mission: false,
            things: Vec::new(),
            host: true,
            live: false,
            me: None,
            body: Some((their_body, false)),
            friend: Some((near_me, health)),
            burning: false,
            ours: None,
            theirs: None,
            cars: Vec::new(),
            copies: Vec::new(),
            ours_now: Vec::new(),
            car_copies: Vec::new(),
            told: Vec::new(),
        };
        for _ in 0..15 {
            unsafe { battle.step(&here, &scene) };
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let told_hit = fight::Hit {
        victim: rider_id,
        ..told_hit
    };
    there.tell(&Event::Hit(told_hit));
    // Not somebody who is gone, and not the friend themselves.
    for victim in [rider_id + (1 << 22), person_number(11), YOURS] {
        there.tell(&Event::Hit(fight::Hit { victim, ..told_hit }));
    }
    there.tell(&Event::Blast(blast));
    there.tell(&Event::Loss(van_id, loss));
    there.tell_shots([shot]);
    HURTS.lock().unwrap().clear();
    EXPLODED.lock().unwrap().clear();
    FIRED.lock().unwrap().clear();
    fights(255);
    let victim = near_van.entity as usize;
    let harm = (victim, body.entity as usize, 40.0, 0xABC, 0x55, 9);
    assert_eq!(*HURTS.lock().unwrap(), [harm]);
    assert_eq!(*EXPLODED.lock().unwrap(), [(who, 50.0, 1.0)]);
    assert_eq!(*FIRED.lock().unwrap(), [(who, 0xABC)]);
    assert_eq!(car_of(van.entity as u64).parts, [255, 100, 255]);
    // The friend is hurt, dies and lives again.
    let id = id_of(body.entity as usize);
    fights(51);
    assert_eq!(health(body.entity as usize), 40.0);
    protected();
    fights(0);
    assert!(DEAD.lock().unwrap().contains(&id));
    assert_eq!(protected(), [(0, who, 0)], "or it would not work");
    told();
    fights(255);
    assert!(!DEAD.lock().unwrap().contains(&id));
    assert_eq!(protected(), [(0, who, 0), (1, who, 1)]);
    assert_eq!(told(), [(0, who), (1, who)]);
    // The host's car had dents before the friend came: they are told of them.
    DENTS_KIND.store(game + 0x620_9280, SeqCst);
    patch(
        0x620_9298,
        &(dents_follow as *const () as usize).to_le_bytes(),
    );
    unsafe { put(dentable(van.entity as usize), 0x29C, 1u8) };
    let bent = vec![[0.0, 0.1, 0.0]; POINTS];
    assert!(unsafe { one_world::hook::set_dents(van.entity, &bent) }.is_ok());
    there.events();
    let mut fresh = Battle::default();
    let scene = Scene {
        aim: None,
        mission: false,
        things: Vec::new(),
        host: true,
        live: false,
        me: None,
        body: None,
        friend: Some((near_me, 255)),
        burning: false,
        ours: None,
        theirs: None,
        cars: vec![(van_id, [van.entity as u64, 1], van.entity)],
        copies: Vec::new(),
        ours_now: Vec::new(),
        car_copies: Vec::new(),
        told: Vec::new(),
    };
    for _ in 0..40 {
        unsafe { fresh.step(&here, &scene) };
        std::thread::sleep(Duration::from_millis(10));
    }
    let told_dents: Vec<Event> = there.events();
    let told_dents: Vec<_> = told_dents
        .iter()
        .filter_map(|e| match e {
            Event::Dent(car, dent) => Some((*car, dent.moves.len())),
            _ => None,
        })
        .collect();
    assert_eq!(told_dents, [(van_id, POINTS)], "all of it, once");
    // The song of the car we drive is told.
    let (radio, station, about) = (zeroed(0x400), zeroed(0x400), zeroed(0x10));
    unsafe {
        put(radio, 0x3D7, 1u8);
        put(radio, 0x1C0, station);
        put(station, 0x360, about);
        put(about, 8, 0x4AEC_77DAu32);
        put(game as *mut u8, 0xAB5_CDF8, 0x50usize);
    }
    RADIO_OF.store(radio as usize, SeqCst);
    line_up(&[0x77, 0x78]);
    *SONG.lock().unwrap() = [31.0, 180.5];
    there.events();
    let mut driving = Battle::default();
    let scene = Scene {
        aim: None,
        mission: false,
        things: Vec::new(),
        host: true,
        live: false,
        me: None,
        body: None,
        friend: Some((near_me, 255)),
        burning: false,
        ours: Some(van_id),
        theirs: None,
        cars: vec![(van_id, [van.entity as u64, 1], van.entity)],
        copies: Vec::new(),
        ours_now: Vec::new(),
        car_copies: Vec::new(),
        told: Vec::new(),
    };
    for _ in 0..15 {
        unsafe { driving.step(&here, &scene) };
        std::thread::sleep(Duration::from_millis(10));
    }
    let songs = there.events().into_iter();
    let songs: Vec<_> = songs.filter(|e| matches!(e, Event::Song(..))).collect();
    let [Event::Song(0x4AEC_77DA, song)] = songs[..] else {
        panic!("{songs:?}");
    };
    assert_eq!((song.at, song.long, song.now[1]), (31.0, 180.5, 0x77));
    assert_eq!(song.next, Some([SORT, 0x78]));
    // The friend honks next to us: missions take it as ours.
    let done = zeroed(0x400);
    DONE.store(done as usize, SeqCst);
    unsafe { put(game as *mut u8, 0xABB_EF40, 12_345u32) };
    let lamps = Lamps {
        horn: true,
        ..Lamps::default()
    };
    let honks = |place: [f32; 3]| {
        let scene = Scene {
            aim: None,
            mission: false,
            things: Vec::new(),
            host: true,
            live: false,
            me: Some(their_body),
            body: None,
            friend: Some((place, 255)),
            burning: false,
            ours: None,
            theirs: Some(van_id),
            cars: Vec::new(),
            copies: Vec::new(),
            ours_now: Vec::new(),
            car_copies: Vec::new(),
            told: vec![(van_id, Hurt::default(), lamps)],
        };
        unsafe {
            put(done, 0x324, 0u32);
            Battle::default().step(&here, &scene);
            done.add(0x324).cast::<u32>().read()
        }
    };
    // How marked we look is told once, until it changes.
    let looks = zeroed(0x980);
    let skin = zeroed(0x3C0);
    unsafe {
        put(looks, 0x970, 0.4f32);
        put(skin, 0x3A0, 0.9f32);
    }
    SKIN_PART.store(skin as usize, SeqCst);
    LOOKS_PART.store(looks as usize, SeqCst);
    there.events();
    let told_level = |friend: &Link| {
        std::thread::sleep(Duration::from_millis(200));
        let all = friend.events();
        let ours = |e: &Event| matches!(e, Event::Marked(talk::HOST, [40, 0, 90, 0, 0]));
        all.iter().filter(|e| ours(e)).count()
    };
    let [x, y, z] = where_is(body.entity);
    honks([x + 5.0, y, z]);
    LOOKS_PART.store(0, SeqCst);
    assert_eq!(told_level(&there), 1);
    let [x, y, z] = where_is(body.entity);
    assert_eq!(honks([x + 5.0, y, z]), 12_345);
    assert_eq!(honks([x + 90.0, y, z]), 0, "too far away");
    // A train here is told: by its first carriage, with its kind.
    let vehicles = Row8::new(game, 2);
    let kinds = zeroed(0x100);
    unsafe {
        put(kinds, 0x48, 0x7EAu32);
        put(game as *mut u8, 0xA4A_03D0, kinds);
        put(game as *mut u8, 0xA4A_03D8, 2u16);
    }
    let coaches = [0u8, 1].map(|which| {
        let number = 0x4_0060 + u32::from(which);
        let coach = vehicles.fill(which.into(), number, 0).entity;
        let part = zeroed(0x40);
        unsafe {
            put(coach, 0xFA, 0xDu8);
            put(part, 0x18, 1u8);
            put(part, 0x19, which);
            let id = coach.add(0x9C).cast::<u32>().read();
            CARRIAGES.lock().unwrap().push((id, part as usize));
        }
        coach
    });
    let on_rails = |battle: &mut Battle, host: bool, times: u32| {
        let scene = Scene {
            aim: None,
            mission: false,
            things: Vec::new(),
            host,
            live: true,
            me: None,
            body: None,
            friend: Some((near_me, 255)),
            burning: false,
            ours: None,
            theirs: None,
            cars: Vec::new(),
            copies: Vec::new(),
            ours_now: Vec::new(),
            car_copies: Vec::new(),
            told: Vec::new(),
        };
        for _ in 0..times {
            unsafe { battle.step(&here, &scene) };
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let mut rails = Battle::default();
    on_rails(&mut rails, true, 110);
    let trains = there.events().into_iter();
    let trains: Vec<_> = trains
        .filter_map(|e| match e {
            Event::Train(train) => Some(train),
            _ => None,
        })
        .collect();
    assert!(!trains.is_empty() && trains.iter().all(|t| *t == trains[0]));
    let told_train = trains[0];
    let there_is = where_is(coaches[0]);
    assert_eq!((told_train.kind, told_train.speed), (0x7EA, 0.0));
    assert!(close(told_train.place, there_is));
    // Both on it: each stands on the same spot of the same carriage in the
    // other game, wherever the train is there.
    *COACHES.lock().unwrap() = coaches.map(|c| c as usize).to_vec();
    stand(coaches[1], [500.0, 40.0, 7.0], std::f32::consts::FRAC_PI_2);
    unsafe { put(coaches[1], 0x60, [0.0f32, 0.0, 1.0, 0.0]) };
    let upright = [0.0, 0.0, 0.0, 1.0];
    let on_it = Ride {
        train: told_train.id,
        carriage: 1,
        place: [0.0, 3.0, 1.0],
        turn: upright,
    };
    let mut rider = host([490.0, 45.0, 8.0], JASON, 0.2);
    rider.heading = 0.0;
    rider.ride = Some(on_it);
    unsafe { one_world::trains::along(&mut rider, true) };
    assert!(close(rider.place, [497.0, 40.0, 8.0]), "{:?}", rider.place);
    assert!(near(rider.heading, std::f32::consts::FRAC_PI_2, 0.001));
    let gone = Ride { train: 1, ..on_it };
    let mut other = host([490.0, 45.0, 8.0], JASON, 0.2);
    other.ride = Some(gone);
    unsafe { one_world::trains::along(&mut other, true) };
    assert_eq!(other.place, [490.0, 45.0, 8.0], "no such train");
    let part = zeroed(0xC00);
    unsafe {
        put(coaches[1], 0x30, 2u8);
        put(part, 0x688, coaches[1] as u64);
        let id = me.entity.add(0x9C).cast::<u32>().read();
        STANDS_ON.lock().unwrap().push((id, part as usize, 0));
        let ride = || {
            let turn = [0.0, 0.0, 0.5f32.sqrt(), 0.5f32.sqrt()];
            one_world::trains::ride(me.entity, true, [497.0, 40.0, 8.0], turn)
        };
        assert_eq!(ride(), None, "in the air");
        put(part, 0xB79, 8u8);
        let ride = ride().expect("on the train");
        assert_eq!((ride.train, ride.carriage), (told_train.id, 1));
        assert!(close(ride.place, on_it.place), "{:?}", ride.place);
        assert!(near(ride.turn[3].abs(), 1.0, 0.001));
    }
    STANDS_ON.lock().unwrap().clear();
    unsafe { put(game as *mut u8, 0xABB_E7D0, 0usize) };
    // The host's train is made here, runs as told, is put right and goes away.
    let asked = || std::mem::take(&mut *RAILS.lock().unwrap());
    asked();
    let mut rails = Battle::default();
    let theirs = |x: f32, kind: u32| {
        Event::Train(Train {
            id: 77,
            kind,
            place: [x, 60.0, 7.0],
            heading: 0.0,
            speed: 1.0,
        })
    };
    there.tell(&theirs(300.0, 0x7EA));
    on_rails(&mut rails, false, 15);
    let [Rail::Order(0x7EA, place, [0.0, 1.0])] = asked()[..] else {
        panic!("no order");
    };
    assert!(near(place[0], 300.0, 0.01) && near(place[1], 60.0, 0.5));
    let coach = coaches[1];
    stand(coach, [300.0, 60.0, 7.0], 0.0);
    arrives(coach);
    on_rails(&mut rails, false, 3);
    assert_eq!(asked(), [Rail::Run(coach as u64, 1.0)]);
    there.tell(&theirs(320.0, 0x7EA));
    on_rails(&mut rails, false, 15);
    let put_right = asked();
    let puts: Vec<_> = put_right
        .iter()
        .filter(|r| matches!(r, Rail::Put(..)))
        .collect();
    let [Rail::Put(put, place, 0.0)] = puts[..] else {
        panic!("{put_right:?}");
    };
    assert_eq!(*put, coach as u64);
    assert!(near(place[0], 320.0, 0.01) && near(place[1], 60.0, 0.5));
    on_rails(&mut rails, false, 310);
    assert_eq!(asked().last(), Some(&Rail::Away(coach as usize)));
    // One that comes too late is not kept, and a kind that is not here.
    there.tell(&theirs(300.0, 0x7EA));
    on_rails(&mut rails, false, 15);
    unsafe { rails.stop(None) };
    asked();
    arrives(coaches[0]);
    there.tell(&theirs(300.0, 0x99));
    on_rails(&mut rails, false, 15);
    assert_eq!(asked(), [Rail::Away(coaches[0] as usize)]);
    on(1);

    // Long enough for a report.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(2300) {
        frame(host(near_me, JASON, 0.2));
    }
    assert!(!placed().is_empty());
    let log = std::fs::read_to_string(dll.with_file_name("one-world.log")).unwrap();
    for part in [
        "the friend is there",
        "changing to Lucia",
        "connected, you play Lucia",
    ] {
        assert!(log.contains(part), "{part}\n{log}");
    }
    assert_eq!(TELEPORT.load(SeqCst), 0, "only once");
    assert!(!log.contains("errors 1") && !log.contains(&key), "{log}");

    on(0);
    frame(host(near_me, JASON, 0.2));
    placed();
    frame(host(near_me, JASON, 0.2));
    assert!(placed().is_empty());
    assert_eq!(body.get(), own);
    assert_eq!(protected().last(), Some(&(1, who, 0)));
    assert_eq!(told().last(), Some(&(2, who)), "back to her own life");
}
