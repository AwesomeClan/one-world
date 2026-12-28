//! Catches a crash inside a function of the game that the mod asked for: the
//! call ends there and the mod goes on without its answer. What the game's own
//! threads do by themselves is not caught.

use super::*;
use std::sync::atomic::AtomicBool;

// A second item request in the same frame repeated the access violation
// just before a watchdog hang. Quarantine these calls on the first fault.
fn limit(at: usize) -> u8 {
    match at {
        CARRY_ASK | CARRY_READY | CARRIABLE | CREATE_PICKUP | PICKUP_OBJECT => 1,
        SENSE_ENTRY | SEE_CACHED | HEAR_TARGET | EVENTS_BLOCKED | DUCKING_NOW | RUNNING_NOW
        | SPRINTING_NOW => 1,
        _ => 2,
    }
}
/// After so many the game is not whole any more. It may end then, instead of
/// going on with who knows what and saving it.
const MOST_ALL: u32 = 10;

thread_local! {
    /// The stack to go back to, 0 while nothing is caught.
    static BACK_TO: Cell<usize> = const { Cell::new(0) };
}

static CAUGHT: AtomicU32 = AtomicU32::new(0);
static ANY: AtomicBool = AtomicBool::new(false);
static WHERE: Mutex<Vec<(usize, u8)>> = Mutex::new(Vec::new());

// `(work, data, where to keep the stack)`: 1 when the work came to its end. A
// caught crash goes on at `one_world_caught` with that stack, and gives 0.
std::arch::global_asm!(
    ".globl one_world_catch",
    ".globl one_world_caught",
    ".def one_world_catch; .scl 2; .type 32; .endef",
    ".seh_proc one_world_catch",
    "one_world_catch:",
    "push rbp",
    ".seh_pushreg rbp",
    "push rbx",
    ".seh_pushreg rbx",
    "push rsi",
    ".seh_pushreg rsi",
    "push rdi",
    ".seh_pushreg rdi",
    "push r12",
    ".seh_pushreg r12",
    "push r13",
    ".seh_pushreg r13",
    "push r14",
    ".seh_pushreg r14",
    "push r15",
    ".seh_pushreg r15",
    "sub rsp, 200",
    ".seh_stackalloc 200",
    "movaps [rsp + 32], xmm6",
    ".seh_savexmm xmm6, 32",
    "movaps [rsp + 48], xmm7",
    ".seh_savexmm xmm7, 48",
    "movaps [rsp + 64], xmm8",
    ".seh_savexmm xmm8, 64",
    "movaps [rsp + 80], xmm9",
    ".seh_savexmm xmm9, 80",
    "movaps [rsp + 96], xmm10",
    ".seh_savexmm xmm10, 96",
    "movaps [rsp + 112], xmm11",
    ".seh_savexmm xmm11, 112",
    "movaps [rsp + 128], xmm12",
    ".seh_savexmm xmm12, 128",
    "movaps [rsp + 144], xmm13",
    ".seh_savexmm xmm13, 144",
    "movaps [rsp + 160], xmm14",
    ".seh_savexmm xmm14, 160",
    "movaps [rsp + 176], xmm15",
    ".seh_savexmm xmm15, 176",
    ".seh_endprologue",
    "mov [r8], rsp",
    "mov rax, rcx",
    "mov rcx, rdx",
    "call rax",
    "mov eax, 1",
    "2:",
    "movaps xmm6, [rsp + 32]",
    "movaps xmm7, [rsp + 48]",
    "movaps xmm8, [rsp + 64]",
    "movaps xmm9, [rsp + 80]",
    "movaps xmm10, [rsp + 96]",
    "movaps xmm11, [rsp + 112]",
    "movaps xmm12, [rsp + 128]",
    "movaps xmm13, [rsp + 144]",
    "movaps xmm14, [rsp + 160]",
    "movaps xmm15, [rsp + 176]",
    "add rsp, 200",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rdi",
    "pop rsi",
    "pop rbx",
    "pop rbp",
    "ret",
    "one_world_caught:",
    "cld",
    "vzeroupper",
    "xor eax, eax",
    "jmp 2b",
    ".seh_endproc",
);

unsafe extern "system" {
    fn one_world_catch(
        work: unsafe extern "system" fn(*mut c_void),
        data: *mut c_void,
        keep: *mut usize,
    ) -> u32;
    fn one_world_caught();
}

/// How deep this thread holds the game's lock for script functions.
unsafe fn held() -> u32 {
    /// What the game calls this thread, in the first block of its own memory.
    const THREAD: usize = 0x1454;
    unsafe {
        let blocks: *const *const u8;
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) blocks, options(nostack, readonly));
        let own = blocks.read().add(THREAD).cast::<u32>().read();
        let lock = (BASE.load(Ordering::Acquire) + SCRIPT_LOCK) as *const u32;
        if own == u32::MAX || lock.add(1).read_volatile() != own {
            return 0;
        }
        lock.add(4).read_volatile()
    }
}

pub(super) fn given_up(at: usize) -> bool {
    ANY.load(Ordering::Relaxed)
        && WHERE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|w| w.0 == at && w.1 >= limit(at))
}

/// Does `work`, which asks the function at `at` and nothing else: whatever it
/// holds is not given back after a crash. False if it did not get to the end.
///
/// # Safety
/// What `work` needs.
pub(super) unsafe fn guarded(at: usize, mut work: impl FnMut()) -> bool {
    unsafe extern "system" fn run<T: FnMut()>(work: *mut c_void) {
        unsafe { (*work.cast::<T>())() }
    }
    fn runner<T: FnMut()>(_: &T) -> unsafe extern "system" fn(*mut c_void) {
        run::<T>
    }
    if given_up(at) {
        return false;
    }
    unsafe {
        let run = runner(&work);
        let deep = held();
        let before = BACK_TO.get();
        let whole = BACK_TO.with(|b| one_world_catch(run, (&raw mut work).cast(), b.as_ptr())) != 0;
        BACK_TO.set(before);
        if whole {
            return true;
        }
        type Lock = unsafe extern "system" fn(usize);
        while held() > deep {
            game::<Lock>(UNLOCK)(BASE.load(Ordering::Acquire) + SCRIPT_LOCK);
        }
        let mut all = WHERE.lock().unwrap_or_else(PoisonError::into_inner);
        let times = match all.iter_mut().find(|w| w.0 == at) {
            Some(w) => {
                w.1 += 1;
                w.1
            }
            None => {
                all.push((at, 1));
                1
            }
        };
        drop(all);
        ANY.store(true, Ordering::Relaxed);
        crate::say(&format!(
            "CAUGHT a crash in {at:x}, {times} times now{}",
            if times >= limit(at) {
                ", it is not asked any more"
            } else {
                ""
            }
        ));
        false
    }
}

/// Whether this crash was one to catch: the thread goes on in `guarded`.
///
/// # Safety
/// `thread` is the state of this thread, from the handler of its crash.
pub(super) unsafe fn catch(thread: *mut u8) -> bool {
    const STACK: usize = 0x98;
    const CODE: usize = 0xF8;
    let to = BACK_TO.replace(0);
    if to == 0 || CAUGHT.fetch_add(1, Ordering::Relaxed) >= MOST_ALL {
        return false;
    }
    unsafe {
        thread.add(STACK).cast::<usize>().write(to);
        let on = one_world_caught as unsafe extern "system" fn();
        thread.add(CODE).cast::<usize>().write(on as usize);
    }
    true
}
