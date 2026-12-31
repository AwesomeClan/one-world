//! Counts what this game does: how often each function for scripts is called,
//! and many of the game's own. Laid beside what the other game counted, it shows
//! what happened in one of them only.
//!
//! Each of them gets a jump to a few bytes of ours, which count, do the
//! function's own beginning and go back. Only the first call after a quiet time
//! asks who it was. Only with a file `one-world-code-log.txt` next to the mod:
//! ten thousand counters that all threads write to cost time in every frame.

use super::hook_places::{OUTSIDE, SCRIPTS};
use super::*;
use std::sync::OnceLock;

/// Nothing is counted without this.
const COUNTS: &str = "one-world-code-log.txt";
/// How much room each has in our page.
const WIDE: usize = 64;
/// Where in it the function's own beginning stands.
const OWN: usize = 15;
/// Where in it the way to `first` begins.
const ASKS: usize = 32;
/// What is replaced in one store.
const STORE: usize = 8;
const PAGE: usize = 4096;
/// What the game calls the running script, 0 for none.
pub(super) const THREAD_NOW: usize = 0x4F6_1E80;
/// A script by that number, null when it is gone.
pub(super) const THREAD: usize = 0x4F6_1F30;
pub(super) const SCRIPT_NAME: usize = 0x2B8;

/// Who called first since it was quiet.
#[derive(Default)]
struct By {
    /// The script's name, and where in the game's code the call came from.
    who: AtomicU64,
    /// The beginning of what a script told it.
    told: [AtomicU32; TOLD],
}

const TOLD: usize = 3;
/// Something that is no small number.
pub const LONG: u32 = u32::MAX;

struct All {
    base: usize,
    page: usize,
    at: Vec<u32>,
    /// Their first bytes.
    was: Vec<u64>,
    counts: &'static [AtomicU32],
    /// 1: the next call says who it is.
    asks: &'static [AtomicU8],
    by: Vec<By>,
    /// For each 16 bytes from the first function for scripts to the last: which
    /// one it is, from 1.
    which: Vec<u16>,
}

static ALL: OnceLock<All> = OnceLock::new();

/// How long the function's beginning is that moves: at least the five bytes of
/// a jump, and nothing that depends on where it stands.
fn begin(code: &[u8]) -> Option<usize> {
    let mut at = 0;
    while at < 5 {
        at += match code.get(at..)? {
            [0x50..=0x57, ..] => 1,
            [0x41, 0x50..=0x57, ..] => 2,
            [0x89 | 0x8B, 0xC0..=0xFF, ..] => 2,
            [0x41 | 0x44 | 0x45, 0x89 | 0x8B, 0xC0..=0xFF, ..] => 3,
            [0x48 | 0x49 | 0x4C | 0x4D, 0x89 | 0x8B, 0xC0..=0xFF, ..] => 3,
            [0x48, 0x83, 0xEC, ..] => 4,
            [0x83, 0x79, 0x10, 0x00, ..] => 4,
            [0x48, 0x81, 0xEC, ..] => 7,
            _ => return None,
        };
    }
    Some(at)
}

/// Our few bytes for the function at `back`, to stand at `here`.
fn code(
    here: usize,
    [count, ask, first]: [usize; 3],
    own: &[u8],
    back: usize,
    number: u32,
) -> Option<[u8; WIDE]> {
    let far = |to: usize, end: usize| {
        let far = to as isize - (here + end) as isize;
        i32::try_from(far).ok().map(i32::to_le_bytes)
    };
    let mut out = [0xCC; WIDE];
    let mut put = |at: usize, what: &[u8]| out[at..at + what.len()].copy_from_slice(what);
    // inc [count]; cmp byte [ask], 0; jne ASKS
    put(0, &[0xFF, 0x05]);
    put(2, &far(count, 6)?);
    put(6, &[0x80, 0x3D]);
    put(8, &far(ask, 13)?);
    put(12, &[0, 0x75, (ASKS - OWN) as u8]);
    put(OWN, own);
    let end = OWN + own.len();
    put(end, &[0xE9]);
    put(end + 1, &far(back + own.len(), end + 5)?);
    // push number; call first; lea rsp, [rsp + 8]; jmp OWN
    put(ASKS, &[0x68]);
    put(ASKS + 1, &number.to_le_bytes());
    put(ASKS + 5, &[0xE8]);
    put(ASKS + 6, &far(first, ASKS + 10)?);
    put(ASKS + 10, &[0x48, 0x8D, 0x64, 0x24, 0x08, 0xEB]);
    put(ASKS + 16, &[(OWN as isize - (ASKS + 17) as isize) as u8]);
    Some(out)
}

// Between a function and its caller: everything the function may get has to stay
// as it is. On the stack are the way back to our bytes, the number, and the way
// back to the caller.
std::arch::global_asm!(
    ".globl one_world_first",
    ".def one_world_first; .scl 2; .type 32; .endef",
    ".seh_proc one_world_first",
    "one_world_first:",
    "push rax",
    ".seh_pushreg rax",
    "push rcx",
    ".seh_pushreg rcx",
    "push rdx",
    ".seh_pushreg rdx",
    "push r8",
    ".seh_pushreg r8",
    "push r9",
    ".seh_pushreg r9",
    "push r10",
    ".seh_pushreg r10",
    "push r11",
    ".seh_pushreg r11",
    "sub rsp, 128",
    ".seh_stackalloc 128",
    ".seh_endprologue",
    "movups [rsp + 32], xmm0",
    "movups [rsp + 48], xmm1",
    "movups [rsp + 64], xmm2",
    "movups [rsp + 80], xmm3",
    "movups [rsp + 96], xmm4",
    "movups [rsp + 112], xmm5",
    "mov r8, rcx",
    "mov ecx, [rsp + 192]",
    "mov rdx, [rsp + 200]",
    "call {first}",
    "movups xmm0, [rsp + 32]",
    "movups xmm1, [rsp + 48]",
    "movups xmm2, [rsp + 64]",
    "movups xmm3, [rsp + 80]",
    "movups xmm4, [rsp + 96]",
    "movups xmm5, [rsp + 112]",
    "add rsp, 128",
    "pop r11",
    "pop r10",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rcx",
    "pop rax",
    "ret",
    ".seh_endproc",
    first = sym first,
);

unsafe extern "system" {
    fn one_world_first();
}

/// The first call since it was quiet. `from`: where the caller goes on. `call`:
/// what a script gives, for a function for scripts.
unsafe extern "system" fn first(number: u32, from: usize, call: *const Call) {
    let number = number as usize;
    let Some(all) = ALL.get().filter(|a| number < a.at.len()) else {
        return;
    };
    let (by, script) = (&all.by[number], number < SCRIPTS.len());
    let mut who = 0;
    if script {
        // SAFETY: how the game calls each of these functions.
        let call = unsafe { &*call };
        if call.kind < 0 {
            // It only asks which function this is.
            all.counts[number].fetch_sub(1, Ordering::Relaxed);
            return;
        }
        who = unsafe { running(all.base) };
        for (at, to) in by.told.iter().enumerate() {
            let one = match call.args.is_null() {
                true => 0,
                false => unsafe { call.args.add(at).read_unaligned() },
            };
            let one = u32::try_from(one).unwrap_or(LONG);
            to.store(one, Ordering::Relaxed);
        }
    }
    all.asks[number].store(0, Ordering::Relaxed);
    // Not from the game's own code: this mod, or another one.
    let from = from.checked_sub(all.base).filter(|f| *f < 0x1000_0000);
    let who = u64::from(who) << 32 | from.unwrap_or(0) as u64;
    by.who.store(who, Ordering::Relaxed);
}

/// The name of the script that runs on this thread, 0 without one.
unsafe fn running(base: usize) -> u32 {
    type Now = unsafe extern "system" fn(*mut u32);
    type Find = unsafe extern "system" fn(u32) -> *const u8;
    unsafe {
        let now = std::mem::transmute::<usize, Now>(base + THREAD_NOW);
        let find = std::mem::transmute::<usize, Find>(base + THREAD);
        let mut thread = 0;
        now(&mut thread);
        if thread == 0 {
            return 0;
        }
        let script = find(thread);
        if script.is_null() {
            return 0;
        }
        script.add(SCRIPT_NAME).cast::<u32>().read()
    }
}

/// The way into a function for scripts that counts nothing: what this mod calls
/// is not what the game did. 0 when nothing counts it.
pub(super) fn past(at: usize) -> usize {
    let Some(all) = ALL.get() else { return 0 };
    let Some(off) = at.checked_sub(SCRIPTS[0] as usize) else {
        return 0;
    };
    match all.which.get(off / 16) {
        Some(&which) if which != 0 && off % 16 == 0 => all.page + (which as usize - 1) * WIDE + OWN,
        _ => 0,
    }
}

/// Puts everything in place. Gives what to write in the log.
///
/// # Safety
/// Once, after the game's code is the expected one and after all other hooks.
pub(super) unsafe fn begin_all(base: usize) -> String {
    if !crate::beside_dll(COUNTS).exists() {
        return format!("code: nothing is counted, that needs a file {COUNTS} beside the mod");
    }
    match unsafe { prepare(base) } {
        Err(why) => format!("code: nothing is counted: {why}"),
        Ok(all) => {
            let many = all.at.len();
            let all = ALL.get_or_init(|| all);
            let done = unsafe { put_in(all) };
            let strange = all.was.iter().filter(|w| **w == 0).count();
            format!(
                "code: {done} of {many} functions are counted, the first {} are for scripts; \
                 {strange} have a hook already or look different",
                SCRIPTS.len()
            )
        }
    }
}

unsafe fn prepare(base: usize) -> Result<All, String> {
    let wanted = SCRIPTS.len() + OUTSIDE.len();
    let codes = (wanted * WIDE + WIDE).next_multiple_of(PAGE);
    let size = codes + (wanted * 5).next_multiple_of(PAGE);
    let page = page_near(base + SCRIPTS[0] as usize, size).ok_or("no free memory near")?;
    let (page_at, first) = (page as usize, page as usize + wanted * WIDE);
    // SAFETY: the memory is ours, zeroed and big enough, and it is never given
    // back. Every place is the start of a function in the game's code.
    unsafe {
        let numbers = page.add(codes);
        let counts = std::slice::from_raw_parts(numbers.cast::<AtomicU32>(), wanted);
        let asks = std::slice::from_raw_parts(numbers.add(wanted * 4).cast::<AtomicU8>(), wanted);
        asks.iter().for_each(|a| a.store(1, Ordering::Relaxed));
        let jump = jump_to(one_world_first as *const () as usize);
        std::ptr::copy_nonoverlapping(jump.as_ptr(), first as *mut u8, jump.len());
        let mut all = All {
            base,
            page: page_at,
            at: Vec::with_capacity(wanted),
            was: Vec::with_capacity(wanted),
            counts,
            asks,
            by: std::iter::repeat_with(By::default).take(wanted).collect(),
            which: Vec::new(),
        };
        let last = SCRIPTS[SCRIPTS.len() - 1] - SCRIPTS[0];
        all.which = vec![0; last as usize / 16 + 1];
        for (number, &at) in SCRIPTS.iter().chain(&OUTSIDE).enumerate() {
            let from = base + at as usize;
            let own = std::slice::from_raw_parts(from as *const u8, 32);
            // One that has a hook already has another beginning.
            let made = begin(own).filter(|_| at % 16 == 0).and_then(|long| {
                let here = page_at + number * WIDE;
                let to = [
                    &counts[number] as *const _ as usize,
                    &asks[number] as *const _ as usize,
                    first,
                ];
                code(here, to, &own[..long], from, number as u32)
            });
            all.at.push(at);
            all.was.push(match made {
                Some(made) => {
                    let to = page.add(number * WIDE);
                    std::ptr::copy_nonoverlapping(made.as_ptr(), to, WIDE);
                    if number < SCRIPTS.len() {
                        all.which[(at - SCRIPTS[0]) as usize / 16] = number as u16 + 1;
                    }
                    (from as *const u64).read()
                }
                // Not to be touched.
                None => 0,
            });
        }
        let mut old = 0;
        if VirtualProtect(page.cast(), codes, EXECUTE_READ, &mut old) == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        FlushInstructionCache(GetCurrentProcess(), page.cast(), codes);
        Ok(all)
    }
}

/// The jumps, all at once, while the game's other threads stand still. Gives how
/// many there are.
unsafe fn put_in(all: &All) -> usize {
    let mut pages: Vec<(usize, u32)> = all
        .at
        .iter()
        .map(|at| ((all.base + *at as usize) & !(PAGE - 1), 0))
        .collect();
    pages.sort_unstable();
    pages.dedup();
    let threads = others();
    let mut stands: Vec<usize> = Vec::with_capacity(threads.len());
    let mut done = 0;
    unsafe {
        for (page, old) in &mut pages {
            if VirtualProtect(*page as _, PAGE, EXECUTE_READWRITE, old) == 0 {
                *old = 0;
            }
        }
        // From here to the end of the second loop nothing may ask for memory:
        // whoever stands still may have it locked.
        for thread in &threads {
            SuspendThread(*thread);
        }
        for thread in &threads {
            let mut now = Stand([0; 1232]);
            now.0[0x30..0x34].copy_from_slice(&0x10_0001u32.to_le_bytes());
            if GetThreadContext(*thread, &mut now) != 0 {
                let [a, b, c, d, e, f, g, h, ..] = now.0[0xF8..] else {
                    continue;
                };
                stands.push(usize::from_le_bytes([a, b, c, d, e, f, g, h]));
            }
        }
        for (number, (&at, &was)) in all.at.iter().zip(&all.was).enumerate() {
            let at = all.base + at as usize;
            let far = (all.page + number * WIDE) as isize - (at as isize + 5);
            let open = pages.binary_search_by_key(&(at & !(PAGE - 1)), |p| p.0);
            let open = open.is_ok_and(|i| pages[i].1 != 0);
            let there = stands.iter().any(|s| (at + 1..at + STORE).contains(s));
            if was == 0 || !open || there {
                continue;
            }
            let mut code = was.to_le_bytes();
            code[0] = 0xE9;
            code[1..5].copy_from_slice(&(far as i32).to_le_bytes());
            (*(at as *const AtomicU64)).store(u64::from_le_bytes(code), Ordering::SeqCst);
            done += 1;
        }
        for thread in &threads {
            ResumeThread(*thread);
            CloseHandle(*thread);
        }
        for (page, old) in pages.into_iter().filter(|p| p.1 != 0) {
            let mut now = 0;
            VirtualProtect(page as _, PAGE, old, &mut now);
            FlushInstructionCache(GetCurrentProcess(), page as _, PAGE);
        }
    }
    done
}

/// The other threads of this program, open to be stopped for a moment.
fn others() -> Vec<*mut c_void> {
    const THREADS: u32 = 4;
    const STOP_AND_SEE: u32 = 2 | 8;
    let mut out = Vec::new();
    // SAFETY: the sizes match, and what is opened here is closed again.
    unsafe {
        let (program, own) = (GetCurrentProcessId(), GetCurrentThreadId());
        let list = CreateToolhelp32Snapshot(THREADS, 0);
        if list as isize == -1 {
            return out;
        }
        let mut one = [size_of::<[u32; 7]>() as u32, 0, 0, 0, 0, 0, 0];
        let mut more = Thread32First(list, &mut one);
        while more != 0 {
            let [_, _, id, of, ..] = one;
            if of == program && id != own {
                let thread = OpenThread(STOP_AND_SEE, 0, id);
                if !thread.is_null() {
                    out.push(thread);
                }
            }
            more = Thread32Next(list, &mut one);
        }
        CloseHandle(list);
    }
    out
}

/// How many functions are counted.
pub fn many() -> usize {
    ALL.get().map_or(0, |a| a.at.len())
}

/// How often each was called until now, in the order of their numbers.
pub fn counts() -> impl Iterator<Item = u32> {
    let counts = ALL.get().map_or(&[][..], |a| a.counts);
    counts.iter().map(|c| c.load(Ordering::Relaxed))
}

/// Where a function stands in the game's code.
pub fn place(number: usize) -> u32 {
    ALL.get().map_or(0, |a| a.at[number])
}

/// The next call says who it is.
pub fn ask(number: usize) {
    if let Some(all) = ALL.get() {
        all.asks[number].store(1, Ordering::Relaxed);
    }
}

/// Who called it first, for the log: a script by the number of its name with
/// what it told, or a place in the game's own code.
pub fn caller(number: usize) -> String {
    let Some(all) = ALL.get() else {
        return String::new();
    };
    let by = &all.by[number];
    let who = by.who.load(Ordering::Relaxed);
    let (script, from) = ((who >> 32) as u32, who as u32);
    if number >= SCRIPTS.len() {
        return format!("<{from:x}");
    }
    let told = by.told.each_ref().map(|t| t.load(Ordering::Relaxed));
    let told = told.map(|t| match t {
        LONG => "-".into(),
        t => format!("{t:x}"),
    });
    match script {
        0 => format!("<{from:x}({})", told.join(",")),
        script => format!("@{script:08x}({})", told.join(",")),
    }
}

/// Where scripts are run from: the same few places of the game for all of them.
pub fn run_from() -> Vec<u32> {
    let Some(all) = ALL.get() else {
        return Vec::new();
    };
    let whos = all.by[..SCRIPTS.len()].iter();
    let mut out: Vec<u32> = whos
        .map(|b| b.who.load(Ordering::Relaxed))
        .filter(|w| w >> 32 != 0)
        .map(|w| w as u32)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// It runs so often that counting it costs something: as it was before.
pub fn leave_out(number: usize) {
    let Some(all) = ALL.get().filter(|a| a.was[number] != 0) else {
        return;
    };
    let at = all.base + all.at[number] as usize;
    let mut old = 0;
    // SAFETY: the eight bytes that stood there, in one store. Whoever is in our
    // bytes finds the way back, for those stay.
    unsafe {
        if VirtualProtect(at as _, STORE, EXECUTE_READWRITE, &mut old) == 0 {
            return;
        }
        (*(at as *const AtomicU64)).store(all.was[number], Ordering::SeqCst);
        VirtualProtect(at as _, STORE, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as _, STORE);
    }
}

/// The game's own function behind one of our hooks.
fn own_way<T: Copy>(at: &AtomicUsize) -> T {
    assert_eq!(size_of::<T>(), size_of::<usize>());
    let at = at.load(Ordering::Acquire);
    // SAFETY: only used below, with the types of those functions.
    unsafe { std::mem::transmute_copy(&at) }
}

/// Everything the game tells itself goes through here: a crash, a shot, stars.
pub(super) const NEWS: usize = 0xC3_9290;
pub(super) static OWN_NEWS: AtomicUsize = AtomicUsize::new(0);
/// Kinds of news below this have a place of their own.
const KINDS: usize = 1024;
/// The others have long numbers, of which there are few.
const OTHERS: usize = 32;
static TOLD_OF: [AtomicU32; KINDS] = [const { AtomicU32::new(0) }; KINDS];
static OTHER: [(AtomicU32, AtomicU32); OTHERS] =
    [const { (AtomicU32::new(0), AtomicU32::new(0)) }; OTHERS];

/// In place of `NEWS`.
pub(super) unsafe extern "system" fn news(bus: usize, what: *const u8, how: u64) -> usize {
    type News = unsafe extern "system" fn(usize, *const u8, u64) -> usize;
    if !what.is_null() {
        // SAFETY: how the game itself finds out who wants to hear of it.
        let kind = unsafe { what.add(0x10).cast::<u32>().read() };
        match TOLD_OF.get(kind as usize) {
            Some(count) => {
                count.fetch_add(1, Ordering::Relaxed);
            }
            None => {
                let mine = OTHER.iter().find(|(name, _)| {
                    let free = name.compare_exchange(0, kind, Ordering::Relaxed, Ordering::Relaxed);
                    free.is_ok() || free == Err(kind)
                });
                if let Some((_, count)) = mine {
                    count.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
    unsafe { own_way::<News>(&OWN_NEWS)(bus, what, how) }
}

/// How often there was news of each kind: first the small numbers, then the
/// others in the order in which they came.
pub fn news_counts() -> impl Iterator<Item = u32> {
    let others = OTHER.iter().map(|(_, count)| count);
    let all = TOLD_OF.iter().chain(others);
    all.map(|c| c.load(Ordering::Relaxed))
}

/// Which kind has this place in `news_counts`.
pub fn news_kind(at: usize) -> u32 {
    match at.checked_sub(KINDS) {
        None => at as u32,
        Some(other) => OTHER[other].0.load(Ordering::Relaxed),
    }
}

/// The game puts a car on a hook, looks for one that hangs near enough, or
/// hitches a trailer. Each says 0 when it did, or why not.
pub(super) const HOLD: [usize; 3] = [0x388_D5A0, 0x388_D450, 0x185_FE10];
pub(super) static OWN_HOLD: [AtomicUsize; 3] = [const { AtomicUsize::new(0) }; 3];

/// Who took what, with the numbers of both and the game's answer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub how: usize,
    pub cars: [u32; 2],
    pub answer: u32,
}

static HELD: Mutex<Vec<(Held, Instant)>> = Mutex::new(Vec::new());

/// In place of `HOLD`.
pub(super) unsafe extern "system" fn hold<const N: usize>(
    a: usize,
    b: usize,
    c: u64,
    d: u64,
    e: u64,
) -> u64 {
    type Hold = unsafe extern "system" fn(usize, usize, u64, u64, u64) -> u64;
    // Two of them get a part of the car, which knows whose it is.
    let whole = |at: usize| match N {
        1 => at,
        _ => unsafe { (at as *const usize).add(1).read() & !0xF },
    };
    let number = |at: usize| match at {
        0 => 0,
        at => unsafe { (at as *const u8).add(0x9C).cast::<u32>().read() },
    };
    let cars = [a, b].map(|at| if at == 0 { 0 } else { number(whole(at)) });
    let answer = unsafe { own_way::<Hold>(&OWN_HOLD[N])(a, b, c, d, e) };
    let new = Held {
        how: N,
        cars,
        answer: answer as u32,
    };
    // It tries again in every frame.
    const AGAIN: Duration = Duration::from_secs(5);
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    held.retain(|(_, since)| since.elapsed() < AGAIN);
    if held.len() < 64 && !held.iter().any(|(h, _)| *h == new) {
        held.push((new, Instant::now()));
        FRESH
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(new);
    }
    answer
}

static FRESH: Mutex<Vec<Held>> = Mutex::new(Vec::new());

/// What is new of that since the last time.
pub fn take_held() -> Vec<Held> {
    std::mem::take(&mut FRESH.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Of a thread that stands still: where it is, and more. Which parts are told
/// is at 0x30, its stack at 0x98 and its code at 0xF8.
#[repr(C, align(16))]
pub(super) struct Stand(pub(super) [u8; 1232]);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcessId() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn CreateToolhelp32Snapshot(what: u32, program: u32) -> *mut c_void;
    fn Thread32First(list: *mut c_void, one: *mut [u32; 7]) -> i32;
    fn Thread32Next(list: *mut c_void, one: *mut [u32; 7]) -> i32;
    fn OpenThread(may: u32, inherit: i32, id: u32) -> *mut c_void;
    fn SuspendThread(thread: *mut c_void) -> u32;
    fn ResumeThread(thread: *mut c_void) -> u32;
    fn GetThreadContext(thread: *mut c_void, to: *mut Stand) -> i32;
    fn CloseHandle(what: *mut c_void) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_beginnings_that_can_move() {
        assert_eq!(
            begin(&[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x90, 0x90]),
            Some(5)
        );
        let call = [0x56, 0x48, 0x83, 0xEC, 0x30, 0x83, 0x79, 0x10, 0x00];
        assert_eq!(begin(&call), Some(5));
        assert_eq!(begin(&[0x56, 0x48, 0x8B, 0x05, 1, 2, 3, 4, 5]), None);
        assert_eq!(begin(&[0xE9, 1, 2, 3, 4, 5, 6, 7]), None);
    }

    #[test]
    fn the_ways_fit() {
        let own = [0x48, 0x83, 0xEC, 0x28, 0x83, 0x79, 0x10, 0x00];
        let made = code(0x1000, [0x9000, 0xA000, 0x8000], &own, 0x4000, 7).unwrap();
        let to = |at: usize| {
            let far = i32::from_le_bytes(made[at..at + 4].try_into().unwrap());
            (0x1000 + at as i64 + 4 + i64::from(far)) as usize
        };
        assert_eq!(to(2), 0x9000);
        // One more byte comes after this one.
        assert_eq!(to(8) + 1, 0xA000);
        assert_eq!(&made[OWN..OWN + 8], &own);
        assert_eq!((made[OWN + 8], to(OWN + 9)), (0xE9, 0x4008));
        assert_eq!((made[ASKS + 5], to(ASKS + 6)), (0xE8, 0x8000));
        assert!(code(0x1000, [0x9000, 0xA000, 1 << 40], &own, 0x4000, 7).is_none());
    }
}
