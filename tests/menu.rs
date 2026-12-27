//! The test menu: keys, flying, who joined, and what it looks like.

use one_world::Order;
use one_world::chat::{Chat, Typed, Who};
use one_world::menu::{self, Held, Key, LINES, Menu, Now, Visit, Visits, fly, number_of};
use one_world::overlay::{self, View};
use std::ffi::c_void;
use std::time::{Duration, Instant};

const HOST: Now = Now {
    host: true,
    on: true,
    flying: false,
};

#[test]
fn keys_move_and_choose() {
    let mut menu = Menu::default();
    assert_eq!(menu.press(Key::Choose, HOST), None, "closed");
    menu.press(Key::Open, HOST);
    assert_eq!(menu.press(Key::Choose, HOST), Some(Order::Fly));
    menu.press(Key::Up, HOST);
    assert_eq!(menu.at, LINES.len() - 1);
    assert_eq!(menu.press(Key::Choose, HOST), Some(Order::Toggle));
    menu.press(Key::Down, HOST);
    assert_eq!(menu.at, 0);
    menu.press(Key::Back, HOST);
    assert!(!menu.open);
}

#[test]
fn a_key_works_more_than_once() {
    let mut held = false;
    let seen = [false, true, true, false, false, true, false, true];
    let new = seen.map(|now| menu::newly(&mut held, now));
    assert_eq!(new, [false, true, false, false, false, true, false, true]);
}

#[test]
fn a_guest_leaves_the_time_alone() {
    let guest = Now {
        host: false,
        ..HOST
    };
    for order in [Order::Later, Order::Weather, Order::Bring] {
        assert!(menu::usable(order, HOST) && !menu::usable(order, guest));
        let mut menu = Menu {
            open: true,
            at: LINES.iter().position(|l| l.1 == order).unwrap(),
            ..Menu::default()
        };
        assert_eq!(menu.press(Key::Choose, guest), None);
    }
    assert!(menu::usable(Order::Fly, guest));
}

#[test]
fn everyone_is_announced_once() {
    let mut visits = Visits::default();
    let start = Instant::now();
    let mut told = Vec::new();
    for tenth in 0..1000u64 {
        let there = match tenth {
            0..50 => false,
            // Here from second 5, a gap of 3 s at 30, gone at 60.
            300..330 => false,
            50..600 => true,
            _ => false,
        };
        let now = start + Duration::from_millis(tenth * 100);
        told.extend(visits.step(there, false, now).map(|v| (v, tenth)));
    }
    assert_eq!(told, [(Visit::Joined, 70), (Visit::Left, 680)]);
}

#[test]
fn flying_goes_where_the_camera_looks() {
    let ahead = Held {
        ahead: true,
        ..Held::default()
    };
    let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
    let from = [10.0, 20.0, 30.0];
    let quarter = std::f32::consts::FRAC_PI_2;
    assert_eq!(fly(from, [0.3, 0.0, 1.0], Held::default(), 0.1), from);
    assert!(close(fly(from, [0.0; 3], ahead, 0.1), [10.0, 21.2, 30.0]));
    assert!(close(
        fly(from, [0.0, 0.0, quarter], ahead, 0.1),
        [8.8, 20.0, 30.0]
    ));
    assert!(close(
        fly(from, [quarter, 0.0, 0.0], ahead, 0.1),
        [10.0, 20.0, 31.2]
    ));
    let right = Held {
        right: true,
        fast: true,
        ..Held::default()
    };
    assert!(close(
        fly(from, [0.5, 0.0, 0.0], right, 0.1),
        [16.0, 20.0, 30.0]
    ));
    // The game hung for a second: no leap.
    assert!(close(fly(from, [0.0; 3], ahead, 1.0), [10.0, 21.2, 30.0]));
}

#[test]
fn names_have_the_games_numbers() {
    // As they are in the game's scripts.
    assert_eq!(number_of("_category"), 0x9BF4_BF46);
    assert_eq!(number_of("_title"), 0x0DAD_1543);
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: *mut c_void) -> *mut c_void;
    fn CreateDIBSection(
        dc: *mut c_void,
        info: *const [u32; 11],
        usage: u32,
        bits: *mut *mut u8,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn SelectObject(dc: *mut c_void, thing: *mut c_void) -> *mut c_void;
    fn GdiFlush() -> i32;
}

/// Drawn into a picture, never onto the screen.
#[test]
fn it_can_be_drawn() {
    let view = View {
        title: "One World".into(),
        lines: (LINES.iter().enumerate())
            .map(|(i, l)| (l.0.to_string(), i == 2, i != 3))
            .collect(),
        foot: vec![
            "Number pad 8 / 2 move, 5 choose, 0 close".into(),
            "or Page Up / Page Down, End, Home".into(),
            "Friend: in the game as Lucia".into(),
        ],
        talk: false,
        ..View::default()
    };
    draw(&view, "menu");
}

fn draw(view: &View, name: &str) {
    let (wide, high) = overlay::size(view, 1.0);
    let info = [
        40,
        wide as u32,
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
    let mut bits = std::ptr::null_mut();
    let none = std::ptr::null_mut();
    let pixels = unsafe {
        let dc = CreateCompatibleDC(none);
        let picture = CreateDIBSection(dc, &info, 0, &mut bits, none, 0);
        assert!(!picture.is_null());
        SelectObject(dc, picture);
        overlay::paint(dc, view, 1.0);
        GdiFlush();
        std::slice::from_raw_parts(bits, (wide * high * 4) as usize)
    };
    let white = pixels.chunks(4).filter(|p| p[..3] == [255; 3]).count();
    assert!(white > 300, "words: {white}");
    let mut file = b"BM".to_vec();
    file.extend((54 + pixels.len() as u32).to_le_bytes());
    file.extend([0, 54].map(u32::to_le_bytes).concat());
    file.extend(info[..10].iter().flat_map(|v| v.to_le_bytes()));
    file.extend(pixels);
    std::fs::write(format!("{}/{name}.bmp", env!("CARGO_TARGET_TMPDIR")), file).unwrap();
}

#[test]
fn the_chat_can_be_drawn() {
    let mut chat = Chat::default();
    let now = Instant::now();
    chat.add(Who::Us, "where are you?", now);
    let long = "at the beach WITH THE RED CAR, come over when you are done there, I wait for you";
    chat.add(Who::Friend, long, now);
    chat.add(Who::Note, "Not sent: your friend is not in the game", now);
    chat.open();
    ("on my way ".repeat(8).chars()).for_each(|c| assert!(chat.press(Typed::Letter(c)).is_none()));
    draw(&chat.view(now).unwrap(), "chat");
}
