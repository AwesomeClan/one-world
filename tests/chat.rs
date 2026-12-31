//! The chat: what is typed, which keys the game still hears, and the way over.

use one_world::chat::{Chat, LONGEST, Typed, Who, clean};
use one_world::fight::{Event, Inbox, Outbox};
use one_world::typing::Keys;
use std::time::{Duration, Instant};

const T: u32 = 0x54;
const W: u32 = 0x57;
const ENTER: u32 = 0x0D;
const ESCAPE: u32 = 0x1B;
const SHIFT: u32 = 0xA0;

/// A plain keyboard: small letters, big ones with shift.
fn letters(key: u32) -> impl Fn(&[u8; 256]) -> Vec<char> {
    move |state| {
        let big = state[0x10] & 0x80 != 0;
        let c = char::from(key as u8);
        vec![if big { c } else { c.to_ascii_lowercase() }]
    }
}

/// Whether the game hears of it.
fn stroke(keys: &mut Keys, chat: &mut Chat, key: u32, down: bool) -> (bool, Option<String>) {
    let done = keys.stroke(key, down, chat.is_open(), letters(key));
    let sent = done.typed.into_iter().filter_map(|t| chat.press(t)).last();
    (done.pass, sent)
}

#[test]
fn the_game_hears_nothing_while_it_is_open() {
    let mut chat = Chat::default();
    chat.open();
    // T opened it and is still held, and so is W: they were walking.
    let mut keys = Keys::new(|k| k == T || k == W, false);
    let mut go = |chat: &mut Chat, key, down| stroke(&mut keys, chat, key, down);
    assert_eq!(go(&mut chat, T, true), (false, None), "still held");
    assert_eq!(go(&mut chat, T, false), (true, None), "let go");
    assert_eq!(go(&mut chat, W, false), (true, None), "stands still");
    for (key, down) in [
        (SHIFT, true),
        (W, true),
        (W, false),
        (SHIFT, false),
        (0x41, true),
        (0x41, true),
        (0x41, false),
        (0x20, true),
        (0x20, false),
        (T, true),
        (T, false),
    ] {
        assert_eq!(go(&mut chat, key, down), (false, None), "{key:x} {down}");
    }
    // The keys of larp and the mod, and Alt+Tab, still work.
    assert!(go(&mut chat, 0x78, true).0 && go(&mut chat, 0x78, false).0);
    assert!(go(&mut chat, 0xA4, true).0 && go(&mut chat, 0x09, true).0);
    assert!(go(&mut chat, 0x09, false).0 && go(&mut chat, 0xA4, false).0);
    assert_eq!(go(&mut chat, ENTER, true), (false, Some("Waa t".into())));
    assert!(!chat.is_open());
    // Enter is still held: the game doesn't hear of that one.
    assert_eq!(go(&mut chat, ENTER, true), (false, None));
    // Everything else is the game's again at once.
    assert_eq!(go(&mut chat, W, true), (true, None));
    assert_eq!(go(&mut chat, ENTER, false), (false, None));
    assert!(keys.is_free());
}

#[test]
fn escape_sends_nothing_and_gives_the_keys_back() {
    let mut chat = Chat::default();
    chat.open();
    let mut keys = Keys::new(|_| false, false);
    stroke(&mut keys, &mut chat, W, true);
    stroke(&mut keys, &mut chat, W, false);
    assert_eq!(stroke(&mut keys, &mut chat, ESCAPE, true), (false, None));
    assert!(!chat.is_open() && !keys.is_free());
    assert_eq!(stroke(&mut keys, &mut chat, ESCAPE, false), (false, None));
    assert!(keys.is_free());
    assert_eq!(stroke(&mut keys, &mut chat, ESCAPE, true), (true, None));
    // What was typed is gone, and nothing typed is nothing sent.
    chat.open();
    assert_eq!(chat.press(Typed::Send), None);
    assert!(!chat.is_open());
}

#[test]
fn words_stay_a_while() {
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let mut chat = Chat::default();
    assert_eq!(chat.view(start), None);
    chat.add(Who::Friend, "hi", start);
    chat.add(Who::Us, "hello", at(8));
    let words = |chat: &Chat, s| -> Vec<String> {
        let view = chat.view(at(s));
        view.map_or(Vec::new(), |v| v.lines.into_iter().map(|l| l.0).collect())
    };
    assert_eq!(words(&chat, 9), ["Friend: hi", "You: hello"]);
    assert_eq!(words(&chat, 15), ["You: hello"]);
    assert_eq!(chat.view(at(30)), None);
    chat.open();
    assert_eq!(words(&chat, 30), ["Friend: hi", "You: hello"], "all of it");
    // Nobody can fill the screen.
    (0..90).for_each(|_| chat.add(Who::Friend, &"x".repeat(LONGEST), at(30)));
    assert_eq!(words(&chat, 30).len(), 10);
    chat.close();
    assert_eq!(words(&chat, 31).len(), 5);
}

#[test]
fn it_goes_over_whole() {
    let longest = "😀".repeat(LONGEST);
    assert_eq!(clean(&"😀".repeat(LONGEST + 9)), Some(longest.clone()));
    assert_eq!(clean(" a\nb\u{202E}\0 "), Some("ab".into()));
    assert_eq!(clean(" \n "), None);
    let (mut out, mut inbox) = (Outbox::default(), Inbox::default());
    let said = [Event::Say(longest), Event::Say("ça va?".into())];
    said.iter().for_each(|e| assert!(out.add(e)));
    let sent = out.send(Instant::now(), Duration::ZERO).unwrap();
    assert_eq!(sent.count, 2);
    inbox.add(sent.oldest, sent.first, sent.count, &sent.data);
    assert_eq!(inbox.take(), said);
    // Not what this mod would send.
    let (mut out, mut inbox) = (Outbox::default(), Inbox::default());
    out.add(&Event::Say("two\nlines".into()));
    // It does not even go out, and holds nothing up.
    assert!(out.send(Instant::now(), Duration::ZERO).is_none());
    out.add(&Event::Burn);
    let sent = out.send(Instant::now(), Duration::ZERO).unwrap();
    inbox.add(sent.oldest, sent.first, sent.count, &sent.data);
    assert_eq!(inbox.take(), [Event::Burn]);
}
