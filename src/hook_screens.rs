//! Whether the game stands still and which of its own screens is open, for the
//! word the friend sees next to our bars; and what the weather needs besides
//! its name: rain and wind the story asks for, how wet the ground is, the
//! water, the date.

use super::*;
use crate::bars::Screen;
use crate::world::{Sky, SkyAct};

/// `fn(name) -> bool`: one of the game's own screens is open, as scripts ask
/// it with `GET_UI_APP("map")`.
pub(super) const IS_OPEN: usize = 0x5B7_D380;
/// The game stands still when one of them is not 0.
const STANDS: [usize; 3] = [0xABB_E2E0, 0x744_6278, 0xABB_E2E1];

/// What is on our screen now.
///
/// # Safety
/// See `set_clock`.
pub unsafe fn screen() -> Screen {
    let open = |name: &str| unsafe { is_open(crate::props::name(name)) };
    if open("map") {
        Screen::Map
    } else if unsafe { hook_scenes::picture() } == hook_scenes::Picture::Photo {
        Screen::Photo
    } else if open("pause_menu") || stands() {
        Screen::Paused
    } else {
        Screen::Game
    }
}

/// One of the game's screens, by the number for its name, is open.
///
/// # Safety
/// See `set_clock`.
pub(super) unsafe fn is_open(name: u32) -> bool {
    unsafe {
        let _lock = ScriptLock::take();
        game::<unsafe extern "system" fn(u32) -> u8>(IS_OPEN)(name) != 0
    }
}

/// The game stands still. Any thread may ask.
pub fn stands() -> bool {
    let base = BASE.load(Ordering::Acquire);
    // SAFETY: three bytes of the game's own that are always there.
    base != 0
        && STANDS
            .iter()
            .any(|at| unsafe { ((base + at) as *const u8).read_volatile() } != 0)
}

/// `SET_RAIN(how much)`, below 0 for what the weather makes.
pub(super) const SET_RAIN: usize = 0x3E9_13F0;
/// `SET_WIND_SPEED(how fast)`, the same.
pub(super) const SET_WIND: usize = 0x3E9_21A0;
/// `WATER_OVERRIDE_SET_STRENGTH(how much)` and
/// `SET_CALMED_WAVE_HEIGHT_SCALER(how much)`.
pub(super) const SET_WATER: usize = 0x3E9_1F70;
pub(super) const SET_WAVES: usize = 0x4A8_E870;
/// `SET_CLOCK_DATE(day, month, year)`.
pub(super) const SET_DATE: usize = 0x3CD_68F0;
/// What they write, and the number that says whether the wind is set.
const RAIN: usize = 0xAB4_6404;
const WIND: usize = 0x9E7_0E00;
const WIND_IS_SET: usize = 0x9E7_0E08;
const WATER: usize = 0x9E6_FFDC;
const WAVES: usize = 0x6DC_9B98;
const DATE: usize = 0xAB5_CDC4;
/// How wet the ground is and how high the puddles stand. The game goes on from
/// these in every frame.
const WET: [usize; 2] = [0xAB4_6220, 0xAB4_622C];

/// # Safety
/// See `set_clock`.
pub unsafe fn sky() -> Sky {
    let base = BASE.load(Ordering::Acquire);
    let float = |rva: usize| unsafe { ((base + rva) as *const f32).read() };
    unsafe {
        let wind = ((base + WIND_IS_SET) as *const u8).read() == 1;
        Sky {
            rain: float(RAIN),
            wind: if wind { float(WIND) } else { -1.0 },
            water: float(WATER),
            waves: float(WAVES),
            wet: WET.map(float),
            date: ((base + DATE) as *const [u32; 3]).read(),
        }
        .sane()
    }
}

/// # Safety
/// See `set_clock`.
pub unsafe fn set_sky(act: SkyAct) {
    let one = |at: usize, to: f32| unsafe { call(at, &mut [to.to_bits().into()]) };
    match act {
        SkyAct::Rain(to) => {
            one(SET_RAIN, to);
        }
        SkyAct::Wind(to) => {
            one(SET_WIND, to);
        }
        SkyAct::Water(to) => {
            one(SET_WATER, to);
        }
        SkyAct::Waves(to) => {
            one(SET_WAVES, to);
        }
        SkyAct::Wet(to) => {
            let base = BASE.load(Ordering::Acquire);
            for (at, to) in WET.into_iter().zip(to) {
                // SAFETY: the game's scripts step, which nothing of it reads
                // them in.
                unsafe { ((base + at) as *mut f32).write(to) };
            }
        }
        SkyAct::Date(to) => {
            unsafe { call(SET_DATE, &mut to.map(u64::from)) };
        }
    }
}
