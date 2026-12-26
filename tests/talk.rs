use one_world::fight::Event;
use one_world::talk::{Act, FRIEND, HOST, Heard, Running, Talk, Told};
use std::time::{Duration, Instant};

const ID: u32 = 0x1A29_6B0D;

fn talk(line: u16) -> Talk {
    Talk {
        id: ID,
        line,
        cast: vec![(1, HOST), (2, FRIEND)],
    }
}

fn after(start: Instant, ms: u64) -> Instant {
    start + Duration::from_millis(ms)
}

fn at(state: i32, line: u16) -> [Running; 1] {
    [Running {
        id: ID,
        state,
        line,
    }]
}

#[test]
fn the_host_tells_each_line_once_and_now_and_then() {
    let (mut told, start) = (Told::default(), Instant::now());
    let mut step = |ms, now: Vec<Talk>| told.step(now, after(start, ms));
    assert_eq!(step(0, vec![talk(0)]), [Event::Talk(talk(0))]);
    assert_eq!(step(100, vec![talk(0)]), []);
    assert_eq!(step(200, vec![talk(1)]), [Event::Talk(talk(1))]);
    assert_eq!(step(1_100, vec![talk(1)]), []);
    assert_eq!(step(1_200, vec![talk(1)]), [Event::Talk(talk(1))]);
    assert_eq!(step(1_300, vec![]), [Event::NoTalk(ID)]);
    assert_eq!(step(1_400, vec![]), []);
}

#[test]
fn the_guest_says_it_too() {
    let (mut heard, start) = (Heard::default(), Instant::now());
    let t = |ms| after(start, ms);
    heard.talk(talk(0), t(0));
    assert_eq!(heard.step(&[], t(0)), [Act::Make(talk(0))]);
    assert_eq!(heard.step(&at(1, 0), t(100)), [Act::Run(ID)]);
    assert_eq!(heard.step(&at(6, 0), t(200)), []);
    // A line behind is fine for a moment, two are not, and ahead always is.
    heard.talk(talk(1), t(1_000));
    assert_eq!(heard.step(&at(6, 0), t(1_000)), []);
    assert_eq!(heard.step(&at(6, 0), t(2_400)), []);
    assert_eq!(heard.step(&at(6, 0), t(2_500)), [Act::Go(ID, 1)]);
    heard.talk(talk(3), t(2_600));
    assert_eq!(heard.step(&at(6, 1), t(2_600)), [Act::Go(ID, 3)]);
    assert_eq!(heard.step(&at(6, 5), t(2_700)), []);
    // Said to the end here first: not once more.
    assert_eq!(heard.step(&[], t(2_800)), []);
    assert_eq!(heard.step(&[], t(5_000)), []);
    heard.over(ID, t(5_100));
    assert_eq!(heard.step(&[], t(5_100)), []);
    assert!(heard.is_empty());
}

#[test]
fn one_that_comes_late_goes_on_where_the_host_is() {
    let (mut heard, start) = (Heard::default(), Instant::now());
    let t = |ms| after(start, ms);
    heard.talk(talk(7), t(0));
    assert_eq!(heard.step(&[], t(0)), [Act::Make(talk(7))]);
    assert_eq!(heard.step(&at(2, 0), t(100)), [Act::Run(ID)], "not yet");
    let both = [Act::Run(ID), Act::Go(ID, 7)];
    assert_eq!(heard.step(&at(3, 0), t(200)), both);
}

#[test]
fn it_ends_and_is_not_forced() {
    let (mut heard, start) = (Heard::default(), Instant::now());
    let t = |ms| after(start, ms);
    // The game does not have it: a few tries.
    heard.talk(talk(0), t(0));
    let mut tries = 0;
    for ms in (0..20_000).step_by(100) {
        heard.talk(talk(0), t(ms));
        tries += heard.step(&[], t(ms)).len();
    }
    assert_eq!(tries, 5);
    assert_eq!(heard.stop(), Vec::<u32>::new());
    // One that a script here has already.
    heard.talk(talk(4), t(0));
    assert_eq!(heard.step(&at(6, 0), t(0)), []);
    heard.over(ID, t(100));
    assert_eq!(heard.step(&at(6, 0), t(9_000)), []);
    assert!(heard.is_empty());
    // The last words, and a host who is not heard of any more.
    heard.talk(talk(0), t(0));
    heard.step(&[], t(0));
    assert_eq!(heard.step(&at(6, 0), t(3_400)), []);
    assert_eq!(heard.step(&at(6, 0), t(3_500)), []);
    assert_eq!(heard.step(&at(6, 0), t(5_400)), []);
    assert_eq!(heard.step(&at(6, 0), t(5_500)), [Act::End(ID)]);
    assert!(heard.is_empty());
    heard.talk(talk(0), t(0));
    heard.step(&[], t(0));
    heard.step(&at(6, 0), t(100));
    assert_eq!(heard.stop(), [ID]);
}
