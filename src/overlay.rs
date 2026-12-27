//! Small windows of our own over the game, for the test menu and the chat. They
//! take no clicks and no keys, and need nothing of the game.

use std::ffi::c_void;
use std::sync::{Mutex, PoisonError};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub title: String,
    /// The words, whether it is the chosen one, and whether it can be chosen.
    pub lines: Vec<(String, bool, bool)>,
    pub foot: Vec<String>,
    /// The chat: at the bottom, wider and without a title.
    pub talk: bool,
    /// How the friend is doing, and nothing else.
    pub bars: Option<crate::bars::Bars>,
    /// Only the title, above somebody's head.
    pub name: bool,
}

type Handle = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Class {
    style: u32,
    call: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    more: [i32; 2],
    module: Handle,
    icon: Handle,
    cursor: Handle,
    back: Handle,
    menu: *const u16,
    name: *const u16,
}

#[repr(C)]
struct Paint {
    dc: Handle,
    erase: i32,
    rect: Rect,
    rest: [u8; 40],
}

#[repr(C)]
struct Message {
    window: Handle,
    what: u32,
    a: usize,
    b: isize,
    time: u32,
    at: [i32; 2],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const Class) -> u16;
    fn CreateWindowExW(
        more: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        wide: i32,
        high: i32,
        parent: Handle,
        menu: Handle,
        module: Handle,
        extra: *const c_void,
    ) -> Handle;
    fn DefWindowProcW(window: Handle, what: u32, a: usize, b: isize) -> isize;
    fn PeekMessageW(to: *mut Message, window: Handle, from: u32, until: u32, take: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn SetLayeredWindowAttributes(window: Handle, key: u32, alpha: u8, flags: u32) -> i32;
    fn SetWindowPos(w: Handle, after: Handle, x: i32, y: i32, cx: i32, cy: i32, f: u32) -> i32;
    fn ShowWindow(window: Handle, how: i32) -> i32;
    fn InvalidateRect(window: Handle, rect: *const Rect, erase: i32) -> i32;
    fn GetClientRect(window: Handle, rect: *mut Rect) -> i32;
    fn ClientToScreen(window: Handle, at: *mut [i32; 2]) -> i32;
    fn BeginPaint(window: Handle, paint: *mut Paint) -> Handle;
    fn EndPaint(window: Handle, paint: *const Paint) -> i32;
    fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    fn UpdateLayeredWindow(
        window: Handle,
        screen: Handle,
        at: *const [i32; 2],
        size: *const [i32; 2],
        from: Handle,
        corner: *const [i32; 2],
        key: u32,
        blend: *const [u8; 4],
        how: u32,
    ) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, rect: *mut Rect, how: u32) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmFlush() -> i32;
}

/// Waits until Windows has put the next picture together. False if it can't.
pub fn next_picture() -> bool {
    // SAFETY: takes nothing and only waits.
    unsafe { DwmFlush() >= 0 }
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> i32;
    fn CreateDIBSection(
        dc: Handle,
        info: *const [u32; 11],
        how: u32,
        bits: *mut *mut u8,
        section: Handle,
        at: u32,
    ) -> Handle;
    fn GdiFlush() -> i32;
    fn CreateSolidBrush(color: u32) -> Handle;
    fn DeleteObject(thing: Handle) -> i32;
    fn SelectObject(dc: Handle, thing: Handle) -> Handle;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn CreateFontW(
        high: i32,
        wide: i32,
        turn: i32,
        lean: i32,
        weight: i32,
        italic: u32,
        under: u32,
        strike: u32,
        set: u32,
        out: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;
}

/// Pixels at a game window 1080 high.
const WIDE: i32 = 380;
const TALK_WIDE: i32 = 520;
const EDGE: i32 = 14;
const TITLE: i32 = 40;
const LINE: i32 = 28;
const FOOT: i32 = 22;
const NAME_LETTER: i32 = 11;
const NAME_HIGH: i32 = 26;
/// Where the friend's bars are: under the game's own.
const BARS_AT: [i32; 2] = [32, 116];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// How big the window has to be for it.
pub fn size(view: &View, scale: f32) -> (i32, i32) {
    if view.bars.is_some() {
        return crate::drawn::size(scale).into();
    }
    if view.name {
        let long = view.title.chars().count() as i32 * NAME_LETTER + EDGE * 2;
        return (
            (long as f32 * scale) as i32,
            (NAME_HIGH as f32 * scale) as i32,
        );
    }
    let foot = view.foot.len() as i32;
    let (wide, title) = match view.talk {
        true => (TALK_WIDE, EDGE / 2),
        false => (WIDE, TITLE),
    };
    let high = title + view.lines.len() as i32 * LINE + foot * FOOT + EDGE;
    ((wide as f32 * scale) as i32, (high as f32 * scale) as i32)
}

/// # Safety
/// `dc` can be drawn on.
pub unsafe fn paint(dc: Handle, view: &View, scale: f32) {
    // Blue, green, red from the top byte down.
    const BACK: u32 = 0x241A16;
    const HEAD: u32 = 0x9A4FE8;
    const CHOSEN: u32 = 0x5C3A30;
    const WHITE: u32 = 0xFFFFFF;
    const GREY: u32 = 0x808080;
    const SOFT: u32 = 0xC8BEB4;
    // Left, in the middle, one line, cut with dots, & as it is.
    const HOW: u32 = 0x04 | 0x20 | 0x8000 | 0x800;
    let px = |v: i32| (v as f32 * scale) as i32;
    let (all, high) = size(view, scale);
    let fill = |rect: Rect, color: u32| unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &rect, brush);
        DeleteObject(brush);
    };
    let write = |text: &str, top: i32, tall: i32, letters: i32, weight: i32, color: u32| unsafe {
        let face = wide("Segoe UI");
        let font = CreateFontW(
            -px(letters),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            face.as_ptr(),
        );
        let before = SelectObject(dc, font);
        SetTextColor(dc, color);
        let mut rect = Rect {
            left: px(EDGE),
            top: px(top),
            right: all - px(EDGE),
            bottom: px(top + tall),
        };
        const MIDDLE: u32 = 1;
        let how = if view.name { HOW | MIDDLE } else { HOW };
        DrawTextW(dc, wide(text).as_ptr(), -1, &mut rect, how);
        SelectObject(dc, before);
        DeleteObject(font);
    };
    let rows = |top: i32, tall: i32| Rect {
        left: 0,
        top: px(top),
        right: all,
        bottom: px(top + tall),
    };
    unsafe { SetBkMode(dc, 1) };
    fill(
        Rect {
            left: 0,
            top: 0,
            right: all,
            bottom: high,
        },
        BACK,
    );
    if view.name {
        write(&view.title, 0, NAME_HIGH, 16, 700, WHITE);
        return;
    }
    let mut top = EDGE / 2;
    if !view.talk {
        fill(rows(0, TITLE - 6), HEAD);
        write(&view.title, 0, TITLE - 6, 18, 700, WHITE);
        top = TITLE;
    }
    for (text, chosen, usable) in &view.lines {
        if *chosen && !view.talk {
            fill(rows(top, LINE), CHOSEN);
        }
        let color = if *usable { WHITE } else { GREY };
        write(text, top, LINE, 16, if *chosen { 700 } else { 400 }, color);
        top += LINE;
    }
    top += EDGE / 2;
    for (i, text) in view.foot.iter().enumerate() {
        // The last one of the chat says which keys there are.
        let typed = view.talk && i + 1 < view.foot.len();
        let (letters, color) = if typed { (16, WHITE) } else { (13, SOFT) };
        write(text, top, FOOT, letters, 400, color);
        top += FOOT;
    }
}

/// The friend's bars in a picture of their own, handed to `with`.
///
/// # Safety
/// `with` leaves the picture as it is.
pub unsafe fn draw_bars(
    bars: &crate::bars::Bars,
    scale: f32,
    with: impl FnOnce(Handle, [i32; 2], &[u8]),
) {
    use crate::drawn;
    let [across, high] = drawn::size(scale);
    let many = (across * high) as usize * 4;
    let info = [
        40,
        across as u32,
        (-high) as u32,
        1 | 32 << 16,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let none = std::ptr::null_mut();
    // SAFETY: plain drawing functions on things of our own.
    unsafe {
        let dc = CreateCompatibleDC(none);
        let mut bits: *mut u8 = std::ptr::null_mut();
        let picture = CreateDIBSection(dc, &info, 0, &mut bits, none, 0);
        if picture.is_null() || bits.is_null() {
            DeleteDC(dc);
            return;
        }
        let before = SelectObject(dc, picture);
        let [left, top, letters] = drawn::NAME.map(|v| (v * scale) as i32);
        let face = wide("Bahnschrift SemiBold Condensed");
        // Soft in greys, not in colours.
        const GREYS: u32 = 4;
        let font = CreateFontW(
            -letters,
            0,
            0,
            0,
            700,
            0,
            0,
            0,
            1,
            0,
            0,
            GREYS,
            0,
            face.as_ptr(),
        );
        let old = SelectObject(dc, font);
        SetBkMode(dc, 1);
        let mut rect = Rect {
            left,
            top,
            right: across,
            bottom: high,
        };
        // The name in red and the word after it in blue, to tell them apart.
        const HOW: u32 = 0x20 | 0x800;
        const MEASURE: u32 = 0x400;
        SetTextColor(dc, 0x00_00FF);
        let name = wide(&bars.name);
        DrawTextW(dc, name.as_ptr(), -1, &mut rect, HOW);
        let mut room = rect;
        DrawTextW(dc, name.as_ptr(), -1, &mut room, HOW | MEASURE);
        rect.left = room.right + letters / 2;
        SetTextColor(dc, 0xFF_0000);
        DrawTextW(dc, wide(bars.status).as_ptr(), -1, &mut rect, HOW);
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(bits, many);
        let [name, status] = [2, 0].map(|c| pixels.chunks(4).map(|p| p[c]).collect::<Vec<u8>>());
        pixels.copy_from_slice(&drawn::picture(bars, scale, &name, &status));
        with(dc, [across, high], pixels);
        SelectObject(dc, old);
        DeleteObject(font);
        SelectObject(dc, before);
        DeleteObject(picture);
        DeleteDC(dc);
    }
}

/// The menu's, the chat's, the friend's bars and their name.
static SHOWN: [Mutex<Option<(View, f32)>>; 4] = [const { Mutex::new(None) }; 4];

unsafe extern "system" fn asked<const WHICH: usize>(
    window: Handle,
    what: u32,
    a: usize,
    b: isize,
) -> isize {
    const PAINT: u32 = 0x0F;
    const ERASE: u32 = 0x14;
    const HIT: u32 = 0x84;
    const THROUGH: isize = -1;
    match what {
        PAINT => {
            let shown = SHOWN[WHICH]
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let mut with = Paint {
                dc: std::ptr::null_mut(),
                erase: 0,
                rect: Rect::default(),
                rest: [0; 40],
            };
            // SAFETY: a window of ours, asked to draw itself.
            unsafe {
                let dc = BeginPaint(window, &mut with);
                if let Some((view, scale)) = shown.filter(|_| !dc.is_null()) {
                    paint(dc, &view, scale);
                }
                EndPaint(window, &with);
            }
            0
        }
        ERASE => 1,
        HIT => THROUGH,
        _ => unsafe { DefWindowProcW(window, what, a, b) },
    }
}

const TALK: usize = 1;
const THE_BARS: usize = 2;
const THE_NAME: usize = 3;

/// Belongs to the thread it was made on.
#[derive(Default)]
pub struct Overlay {
    window: Option<Handle>,
    failed: bool,
    which: usize,
    at: Rect,
    seen: bool,
    /// Where in the picture the name goes, from 0 to 1.
    pub spot: [f32; 2],
}

impl Overlay {
    /// The one the chat is in.
    pub fn for_talk() -> Overlay {
        Overlay {
            which: TALK,
            ..Overlay::default()
        }
    }

    /// The one with the friend's bars.
    pub fn for_bars() -> Overlay {
        Overlay {
            which: THE_BARS,
            ..Overlay::default()
        }
    }

    /// The one with the friend's name.
    pub fn for_name() -> Overlay {
        Overlay {
            which: THE_NAME,
            ..Overlay::default()
        }
    }

    /// Shows it at the top left of the game's window, or nothing. Every few
    /// frames, also without a change: the window lives by it.
    ///
    /// # Safety
    /// `module` is this DLL, and it is always called from the same thread.
    pub unsafe fn show(&mut self, module: Handle, game: Handle, view: Option<View>) {
        const HIDE: i32 = 0;
        const STAY_PUT: u32 = 0x10 | 0x40 | 0x200;
        const ON_TOP: Handle = -1isize as Handle;
        // SAFETY: plain window functions, all on this thread.
        unsafe {
            if let Some(window) = self.window {
                let mut message = std::mem::zeroed::<Message>();
                while PeekMessageW(&mut message, window, 0, 0, 1) != 0 {
                    DispatchMessageW(&message);
                }
            }
            let Some(view) = view else {
                if let Some(window) = self.window.filter(|_| self.seen) {
                    ShowWindow(window, HIDE);
                    self.seen = false;
                }
                return;
            };
            let Some(window) = self.window.or_else(|| self.make(module)) else {
                return;
            };
            let (mut inner, mut corner) = (Rect::default(), [0i32; 2]);
            if GetClientRect(game, &mut inner) == 0 || ClientToScreen(game, &mut corner) == 0 {
                return;
            }
            // The game's picture is always 16 to 9, with black around it in a
            // window of another shape.
            let [wide, high] = [inner.right, inner.bottom];
            let picture = [wide.min(high * 16 / 9), high.min(wide * 9 / 16)];
            corner[0] += (wide - picture[0]) / 2;
            corner[1] += (high - picture[1]) / 2;
            inner.bottom = picture[1];
            let least = if self.which == THE_BARS { 0.3 } else { 0.6 };
            let scale = (inner.bottom as f32 / 1080.0).clamp(least, 3.0);
            let (wide, high) = size(&view, scale);
            let edge = (24.0 * scale) as i32;
            // The map is at the bottom left: the chat goes above it.
            let px = |v: i32| (v as f32 * scale) as i32;
            let [aside, down] = match self.which {
                TALK => [edge, (inner.bottom * 66 / 100 - high).max(edge)],
                THE_BARS => BARS_AT.map(px),
                THE_NAME => [
                    (self.spot[0] * picture[0] as f32).round() as i32 - wide / 2,
                    (self.spot[1] * picture[1] as f32).round() as i32 - high,
                ],
                _ => [edge; 2],
            };
            let at = Rect {
                left: corner[0] + aside,
                top: corner[1] + down,
                right: wide,
                bottom: high,
            };
            let bars = view.bars.clone();
            let changed = {
                let mut shown = SHOWN[self.which]
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                let new = Some((view, scale));
                let changed = *shown != new;
                *shown = new;
                changed
            };
            if at != self.at || !self.seen {
                SetWindowPos(window, ON_TOP, at.left, at.top, wide, high, STAY_PUT);
                self.at = at;
            }
            if let Some(bars) = bars.filter(|_| changed || !self.seen) {
                // As it is, a little see-through, with the picture's own cover.
                const BLEND: [u8; 4] = [0, 0, 240, 1];
                const COVER: u32 = 2;
                let none = std::ptr::null_mut();
                draw_bars(&bars, scale, |dc, size, _| {
                    let place = std::ptr::null();
                    let corner = [0; 2];
                    UpdateLayeredWindow(window, none, place, &size, dc, &corner, 0, &BLEND, COVER);
                });
            } else if changed || !self.seen {
                InvalidateRect(window, std::ptr::null(), 0);
            }
            self.seen = true;
        }
    }

    unsafe fn make(&mut self, module: Handle) -> Option<Handle> {
        // On top, see-through, not for clicks, not in the task bar, never in front.
        const MORE: u32 = 0x8 | 0x8_0000 | 0x20 | 0x80 | 0x0800_0000;
        const POPUP: u32 = 0x8000_0000;
        if self.failed {
            return None;
        }
        let none = std::ptr::null_mut();
        let name = wide(
            [
                "one-world-menu",
                "one-world-chat",
                "one-world-bars",
                "one-world-name",
            ][self.which],
        );
        let class = Class {
            style: 0,
            call: match self.which {
                TALK => asked::<TALK>,
                THE_BARS => asked::<THE_BARS>,
                THE_NAME => asked::<THE_NAME>,
                _ => asked::<0>,
            },
            more: [0; 2],
            module,
            icon: none,
            cursor: none,
            back: none,
            menu: std::ptr::null(),
            name: name.as_ptr(),
        };
        let window = unsafe {
            RegisterClassW(&class);
            CreateWindowExW(
                MORE,
                name.as_ptr(),
                name.as_ptr(),
                POPUP,
                0,
                0,
                10,
                10,
                none,
                none,
                module,
                std::ptr::null(),
            )
        };
        if window.is_null() {
            self.failed = true;
            crate::say("the menu's window could not be made");
            return None;
        }
        // The bars bring their own.
        if self.which != THE_BARS {
            unsafe { SetLayeredWindowAttributes(window, 0, 235, 2) };
        }
        self.window = Some(window);
        self.window
    }
}
