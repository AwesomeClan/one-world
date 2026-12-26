//! The built DLL against the game's real code, without running the game: the
//! image is mapped but never started. Needs `POSE_TEST_IMAGE`, larp's image
//! of the game.

use one_world::hook::{JASON, LUCIA};
use one_world::link::Link;
use one_world::skeleton::Source;
use one_world::wire::Player;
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
        let f = Fake {
            entity: zeroed(0x200),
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
extern "system" fn set_clock(call: *const *const u64) {
    let args = unsafe { std::slice::from_raw_parts(*call, 3) };
    CLOCK.store((args[0] * 3600 + args[1] * 60 + args[2]) as u32, SeqCst);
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

/// The mod plays the guest's PC, this test is the host.
#[test]
fn the_friend_goes_along() {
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
        let table = zeroed(0x400).cast::<u16>();
        for i in 0..0x200 {
            table.add(i).write(0xFFFF);
        }
        table.add(0x33).write(0);
        let pools = zeroed(0x400);
        put(pools, 0x330, 1u64);
        put(game as *mut u8, 0xABB_EECC, 0x40u32);
        put(game as *mut u8, 0xABB_EED8, table);
        put(game as *mut u8, 0xABB_EEE8, pools);
    }

    // A larp folder with a story of its own, and the host's newer one.
    let exe = std::env::current_exe().unwrap();
    let larp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("larp-real");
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

    let module = load(&dll, 0);
    let start = Instant::now();
    // The last of the hooks: the jump there now goes to the mod.
    while unsafe { ((game + 0x28D_4690) as *const u8).read_volatile() } == 0x48 {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "no hook, see one-world.log"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    // The game sets up its saves: held until the host's are in place. Of the
    // game's own function only its frame stays here.
    patch(0x28D_469A, &[0x48, 0x83, 0xC4, 0x38, 0xC3]);
    let saves: extern "system" fn() = unsafe { std::mem::transmute(game + 0x28D_4690) };
    let start = Instant::now();
    saves();
    println!("the game's start was held for {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(std::fs::read(live.join("0")).unwrap(), b"host");
    let own_saves = larp.join("data/7952987A/saves-own").join(slot);
    assert_eq!(std::fs::read(own_saves.join("0")).unwrap(), b"own");
    // Its own code is back.
    assert_eq!(unsafe { ((game + 0x28D_4690) as *const u8).read() }, 0x48);
    // What needs a running game.
    for rva in [0xB1_AE10, 0x4B40, 0x4D9_DAB0, 0x529_F910, 0x450_AC70] {
        patch(rva, &[0xC3]);
    }
    patch(0x4DD_7510, &[0x31, 0xC0, 0xC3]);
    // Available: yes.
    patch(0x43E_FC20, &[0xB0, 0x01, 0xC3]);
    for (rva, to) in [
        (0x59B_F440, place as *const () as usize),
        (0x20F_4D80, played as *const () as usize),
        (0x4FC_D1C0, definition as *const () as usize),
        (0x4FD_EC90, person_of as *const () as usize),
        (0x16C_3F40, bring as *const () as usize),
        (0x550_6990, switcher as *const () as usize),
        (0x5CC_9AC0, news as *const () as usize),
        (0x284_AA10, switch as *const () as usize),
        (0x2A_6520, handle as *const () as usize),
        (0x3C1_4370, invincible as *const () as usize),
        (0x4BD_5CB0, calm as *const () as usize),
        (0x450_9330, teleport as *const () as usize),
        (0x3CD_69A0, set_clock as *const () as usize),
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
    let placed = || std::mem::take(&mut *PLACED.lock().unwrap());
    let protected = || std::mem::take(&mut *PROTECTED.lock().unwrap());

    let (me, body) = (Fake::new(0, 0.0), Fake::new(1, 5.0));
    stand(me.entity, [100.0, 50.0, 7.0], 0.0);
    stand(body.entity, [105.0, 50.0, 7.0], 0.0);
    HIDDEN_BODY.store(body.entity as usize, SeqCst);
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
    };
    let host = |place: [f32; 3], character: u32, k: f32| Player {
        place,
        heading: 1.0,
        in_vehicle: false,
        character,
        clock: 13 * 3600,
        body: pose(k),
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
    assert_eq!(protected(), [(0, who, 1), (1, who, 1)]);
    assert_eq!(CLOCK.load(SeqCst), 13 * 3600, "the host's time of day");
    let sent = friend.friend().expect("the guest sends itself");
    assert_eq!((sent.character, sent.place), (JASON, [100.0, 50.0, 7.0]));
    assert!(SWITCHES.lock().unwrap().is_empty());

    // The host becomes Jason: we have to be Lucia now, asked for once.
    (0..60).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert_eq!(*SWITCHES.lock().unwrap(), [(LUCIA, [1, 1, 0], 0)]);
    assert_eq!(*NEWS.lock().unwrap(), [LUCIA]);
    assert_eq!(ASKED.load(SeqCst), JASON);
    placed();
    (0..20).for_each(|_| frame(host(near_me, JASON, 0.2)));
    assert!(!placed().is_empty() && shows(0.2));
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
}
