//! Dents of cars, as two games tell each other of them.

use one_world::dented::{Dent, MOST_MOVES, Rest, Shape, Turns};
use one_world::fight::{Event, Inbox, Outbox};
use one_world::shed::{MOST_GROUPS, Off, Shed};
use std::time::{Duration, Instant};

type Points = Vec<[f32; 3]>;

/// A car of one game: the memory its dents are in, and how often it changed.
struct Car(Shape, Option<([usize; 2], Points)>, usize);

impl Car {
    fn new(memory: usize, points: Option<Points>) -> Car {
        Car(Shape::default(), points.map(|p| ([memory, 1], p)), memory)
    }

    fn look(&mut self, mine: bool, ours: bool) -> Option<Dent> {
        let work = self.0.look(self.1.clone(), mine, ours);
        if let Some(to) = work.set {
            let times = self.1.as_ref().map_or(0, |n| n.0[1]);
            let seen = [self.2, times + 1];
            self.0.done(&to, Some(seen));
            self.1 = Some((seen, to));
        }
        work.tell
    }

    /// Something ran into it.
    fn dent(&mut self, at: usize, by: [f32; 3]) {
        let now = self.1.as_mut().unwrap();
        now.1[at] = by;
        now.0[1] += 1;
    }

    fn point(&self, at: usize) -> [f32; 3] {
        self.1.as_ref().unwrap().1[at]
    }
}

fn close(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 0.004)
}

/// All that `from` has to tell goes over the network to `to`.
fn share(from: &mut Car, to: &mut Car, ours: bool) -> usize {
    let mut messages = 0;
    while let Some(dent) = from.look(ours, true) {
        assert!(dent.is_good() && dent.moves.len() <= MOST_MOVES);
        let (mut out, mut inbox) = (Outbox::default(), Inbox::default());
        out.add(&Event::Dent(7, dent));
        let sent = out.send(Instant::now(), Duration::ZERO).unwrap();
        assert!(sent.count == 1 && sent.data.len() < 850, "{sent:?}");
        inbox.add(sent.oldest, sent.first, sent.count, &sent.data);
        let [Event::Dent(7, dent)] = &inbox.take()[..] else {
            panic!("not what was sent");
        };
        to.0.heard(dent);
        assert_eq!(to.look(!ours, false), None, "no echo");
        messages += 1;
        assert!(messages < 100);
    }
    messages
}

#[test]
fn an_old_wreck_and_new_dents_are_the_same_in_both() {
    // Dented before anybody came: most of it, and one long way off.
    let mut old = vec![[0.0; 3]; 900];
    for (i, p) in old.iter_mut().enumerate().filter(|p| p.0 % 3 != 0) {
        *p = [0.3 * (i as f32).sin(), -0.2, 0.1 * (i as f32).cos()];
    }
    let mut mine = Car::new(1, Some(old));
    let mut copy = Car::new(2, None);
    assert_eq!(share(&mut mine, &mut copy, true), 3);
    assert!((0..900).all(|i| close(mine.point(i), copy.point(i))));
    // Only what is new is told.
    mine.dent(5, [0.0, 0.5, 0.0]);
    mine.dent(890, [0.1, 0.0, 0.0]);
    let two = share(&mut mine, &mut copy, true);
    assert_eq!(two, 2, "too far apart for one message");
    assert!(close(copy.point(5), [0.0, 0.5, 0.0]) && close(copy.point(890), [0.1, 0.0, 0.0]));
    // Dented in the other game by nobody there: put back.
    copy.dent(10, [0.4; 3]);
    assert_eq!(copy.look(false, false), None);
    assert!(close(copy.point(10), mine.point(10)));
    // By the friend: ours gets it too.
    copy.dent(10, [0.4; 3]);
    assert_eq!(share(&mut copy, &mut mine, false), 1);
    assert!(close(mine.point(10), [0.4; 3]));
    // Repaired: the game has no dents for it any more.
    mine.1 = None;
    share(&mut mine, &mut copy, true);
    assert!((0..900).all(|i| close(copy.point(i), [0.0; 3])));
}

/// What the game does to a shape that was changed: a point here and there ends
/// up a little further on, and it counts as one more change.
fn worked_on(car: &mut Car, by: f32) {
    let now = car.1.as_mut().unwrap();
    now.0[1] += 1;
    for (i, p) in now.1.iter_mut().enumerate().step_by(7) {
        p[i % 3] += by;
    }
}

#[test]
fn a_car_is_made_like_the_friends_once() {
    let mut mine = Car::new(1, Some(vec![[0.2; 3]; 150]));
    let mut copy = Car::new(2, None);
    assert_eq!(share(&mut mine, &mut copy, true), 1);
    // The game works on it, and again whenever it was put right.
    let mut sets = 0;
    for _ in 0..100 {
        worked_on(&mut copy, 0.01);
        let was = copy.1.clone();
        assert_eq!(copy.look(false, false), None);
        sets += usize::from(copy.1 != was);
    }
    assert!(sets <= 2, "put right {sets} times");
    // Also when it refuses: a long way off each time.
    let mut sets = 0;
    for _ in 0..100 {
        worked_on(&mut copy, 0.5);
        let was = copy.1.clone();
        assert_eq!(copy.look(false, false), None);
        sets += usize::from(copy.1 != was);
    }
    assert!(sets <= 2, "put right {sets} times");
    // News still gets in at once, and what is far off is put right with it.
    mine.dent(70, [0.0, 0.6, 0.0]);
    assert_eq!(share(&mut mine, &mut copy, true), 1);
    assert!((0..150).all(|i| close(copy.point(i), mine.point(i))));
    // What is only a little off stays as the game made it.
    worked_on(&mut copy, 0.01);
    assert_eq!(copy.look(false, false), None);
    let was = copy.point(0);
    mine.dent(71, [0.0, 0.6, 0.0]);
    assert_eq!(share(&mut mine, &mut copy, true), 1);
    assert!(close(copy.point(71), [0.0, 0.6, 0.0]));
    assert_eq!(copy.point(0), was);
}

#[test]
fn what_the_game_makes_of_a_dent_is_not_told_back() {
    // Both stand beside it: each takes what changes there for its own.
    let mut mine = Car::new(1, Some(vec![[0.0; 3]; 60]));
    let mut copy = Car::new(2, None);
    mine.dent(7, [0.0, 0.3, 0.0]);
    let mut told = 0;
    for _ in 0..50 {
        for turn in [true, false] {
            let (from, to) = match turn {
                true => (&mut mine, &mut copy),
                false => (&mut copy, &mut mine),
            };
            if let Some(dent) = from.look(turn, true) {
                told += 1;
                to.0.heard(&dent);
                assert_eq!(to.look(!turn, true), None);
                worked_on(to, 0.012);
            }
        }
    }
    assert_eq!(told, 1);
    // What really happens there is.
    copy.dent(20, [0.2, 0.0, 0.0]);
    assert!(copy.look(false, true).is_some());
}

#[test]
fn a_car_that_cant_be_dented_waits_longer_each_time() {
    let start = Instant::now();
    let mut turns = Turns::default();
    let looks = (0..240).map(|i| start + Duration::from_millis(250 * i));
    let count = looks.filter(|now| turns.take(*now)).count();
    assert!((3..=8).contains(&count), "{count} in a minute");
    let late = start + Duration::from_millis(60_100);
    assert!(!turns.take(late));
    turns.news();
    assert!(turns.take(late));
}

#[test]
fn a_car_that_is_dented_all_the_time_is_told_seldom() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut rest = Rest::default();
    let mut told = Vec::new();
    for ms in (0..60_000).step_by(250) {
        if rest.over(at(ms)) {
            rest.told(at(ms));
            told.push(ms);
        }
    }
    assert_eq!(told[..4], [0, 1000, 3000, 7000]);
    assert!(told.len() <= 11, "{told:?}");
    // After a while without any it goes at once again.
    let late = 60_000 + 20_000;
    assert!(rest.over(at(late)));
    rest.told(at(late));
    assert!(!rest.over(at(late + 750)) && rest.over(at(late + 1000)));
}

#[test]
fn a_copy_that_was_made_anew_is_dented_again() {
    let mut mine = Car::new(1, Some(vec![[0.2; 3]; 50]));
    let mut copy = Car::new(2, None);
    share(&mut mine, &mut copy, true);
    (copy.1, copy.2) = (None, 3);
    // Also when a bomb went off beside it: that it is whole is no news.
    assert_eq!(copy.look(false, true), None);
    assert!(close(copy.point(49), [0.2; 3]));
    // One that can't be dented yet is tried again.
    copy.1 = None;
    let work = copy.0.look(None, false, false);
    copy.0.done(&work.set.unwrap(), None);
    assert!(copy.0.look(None, false, false).set.is_some());
}

#[test]
fn another_car_and_nonsense_do_no_harm() {
    let dent = |points, first, moves: Vec<_>| Dent {
        points,
        first,
        step: 0.002,
        moves,
    };
    let good = dent(50, 49, vec![(0, [1, 2, 3])]);
    assert!(good.is_good());
    assert!(!dent(50, 49, vec![(0, [1; 3]), (1, [1; 3])]).is_good());
    assert!(!dent(0, 0, vec![(0, [1; 3])]).is_good() && !dent(50, 0, vec![]).is_good());
    let odd = |step| Dent {
        step,
        ..good.clone()
    };
    assert!(!odd(f32::NAN).is_good() && !odd(1.0).is_good());
    let mut car = Car::new(1, Some(vec![[0.0; 3]; 60]));
    car.0.heard(&good);
    assert_eq!(car.look(false, false), None);
    assert_eq!(car.point(49), [0.0; 3]);
    let start = Instant::now();
    let mut big = Car::new(1, Some(vec![[0.3; 3]; 4096]));
    let mut copy = Car::new(2, None);
    share(&mut big, &mut copy, true);
    println!("the biggest car: {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_millis(500));
}

/// A car of one game that can lose parts, and the memory it is in.
struct Wreck {
    shed: Shed,
    memory: usize,
    off: Off,
    fell: bool,
    /// The game doesn't take these off.
    firm: Off,
}

impl Wreck {
    fn new(memory: usize, off: &[u8]) -> Wreck {
        Wreck {
            shed: Shed::default(),
            memory,
            off: off.iter().copied().collect(),
            fell: false,
            firm: Off::new(),
        }
    }

    fn look(&mut self, mine: bool, ours: bool, now: Instant) -> Option<(bool, Off)> {
        let off = self.off.clone();
        let work = self.shed.look(self.memory, off, mine, ours, now);
        if work.mend {
            assert!(work.take.is_empty(), "not at once");
            self.off.clear();
        }
        if !work.take.is_empty() {
            self.off.extend(work.take.difference(&self.firm));
            self.fell = work.fall;
            self.shed.done(self.off.clone());
        }
        work.tell
    }
}

fn off(groups: &[u8]) -> Off {
    groups.iter().copied().collect()
}

/// What one game tells goes over the network to the other.
fn send(told: (bool, Off), to: &mut Wreck, now: Instant) {
    let (mut out, mut inbox) = (Outbox::default(), Inbox::default());
    let event = Event::Shed(7, told.0, told.1);
    out.add(&event);
    let sent = out.send(now, Duration::ZERO).unwrap();
    inbox.add(sent.oldest, sent.first, sent.count, &sent.data);
    assert_eq!(inbox.take(), std::slice::from_ref(&event));
    if let Event::Shed(_, anew, off) = event {
        to.shed.heard(anew, &off, now);
    }
}

#[test]
fn parts_come_off_in_both_games() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let (mut mine, mut copy) = (Wreck::new(1, &[]), Wreck::new(2, &[]));
    assert_eq!(mine.look(true, true, at(0)), None);
    assert_eq!(copy.look(false, false, at(0)), None);
    // A door falls off: over there too, once its window is known to be gone.
    mine.off.extend([5, 6]);
    let told = mine.look(true, true, at(250)).unwrap();
    assert_eq!(told, (false, off(&[5, 6])));
    send(told, &mut copy, at(300));
    assert_eq!(copy.look(false, true, at(400)), None);
    assert_eq!(copy.off, off(&[]));
    assert_eq!(copy.look(false, true, at(900)), None);
    assert_eq!((&copy.off, copy.fell), (&off(&[5, 6]), true));
    // No echo.
    assert_eq!(copy.look(false, true, at(1200)), None);
    assert_eq!(mine.look(true, true, at(1200)), None);
    // We ram it: told, and theirs is not told back.
    copy.off.insert(9);
    let told = copy.look(false, true, at(1500)).unwrap();
    assert_eq!(told, (false, off(&[9])));
    send(told, &mut mine, at(1500));
    assert_eq!(mine.look(true, true, at(2100)), None);
    assert_eq!(mine.off, off(&[5, 6, 9]));
    assert_eq!(mine.look(true, true, at(2400)), None);
    // It came off here by itself: whose car it is knows better.
    copy.off.insert(11);
    assert_eq!(copy.look(false, false, at(2700)), None);
}

#[test]
fn a_mended_car_is_whole_in_both_games() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let (mut mine, mut copy) = (Wreck::new(1, &[3, 4]), Wreck::new(2, &[]));
    send(mine.look(true, true, at(0)).unwrap(), &mut copy, at(0));
    copy.look(false, false, at(600));
    assert_eq!(copy.off, off(&[3, 4]));
    mine.look(true, true, at(700));
    mine.off.clear();
    let told = mine.look(true, true, at(1000)).unwrap();
    assert_eq!(told, (true, off(&[])));
    send(told, &mut copy, at(1000));
    for ms in [1100, 1400, 1700, 2000] {
        assert_eq!(copy.look(false, true, at(ms)), None);
        assert_eq!(mine.look(true, true, at(ms)), None);
    }
    assert_eq!((&copy.off, &mine.off), (&off(&[]), &off(&[])));
    // Mended, but one part is gone again by the time it is looked at.
    mine.off.extend([3, 4]);
    send(
        mine.look(true, true, at(3000)).unwrap(),
        &mut copy,
        at(3000),
    );
    copy.look(false, true, at(3600));
    mine.look(true, true, at(3600));
    mine.off = off(&[4]);
    send(
        mine.look(true, true, at(4000)).unwrap(),
        &mut copy,
        at(4000),
    );
    for ms in [4100, 4400, 4700] {
        assert_eq!(copy.look(false, true, at(ms)), None);
    }
    assert_eq!(copy.off, off(&[4]));
}

#[test]
fn who_sees_a_car_later_sees_it_without_its_parts() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let (mut mine, mut copy) = (Wreck::new(1, &[2, 8]), Wreck::new(2, &[]));
    send(mine.look(true, true, at(0)).unwrap(), &mut copy, at(0));
    // Known before the car is there: they are gone, nothing falls.
    copy.look(false, false, at(9000));
    assert_eq!((&copy.off, copy.fell), (&off(&[2, 8]), false));
    // Made anew here: no news, and the parts go again.
    copy.memory = 3;
    copy.off.clear();
    assert_eq!(copy.look(false, true, at(9300)), None);
    assert_eq!((&copy.off, copy.fell), (&off(&[2, 8]), false));
    // The same after the car became ours meanwhile.
    copy.memory = 4;
    copy.off.clear();
    assert_eq!(copy.look(true, true, at(9600)), None);
    assert_eq!(copy.off, off(&[2, 8]));
}

#[test]
fn parts_that_stay_on_are_left_alone() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut copy = Wreck::new(2, &[]);
    copy.firm = off(&[1]);
    copy.look(false, false, at(0));
    copy.shed.heard(false, &off(&[1, 2]), at(0));
    let takes = (0..20).filter(|i| {
        let now = copy.off.clone();
        let work = copy.shed.look(2, now, false, true, at(600 + i * 250));
        assert_eq!((work.tell, work.mend), (None, false));
        copy.off.extend(work.take.difference(&copy.firm));
        copy.shed.done(copy.off.clone());
        !work.take.is_empty()
    });
    assert_eq!(takes.count(), 3);
    assert_eq!(copy.off, off(&[2]));
}

#[test]
fn news_of_parts_that_make_no_sense_are_refused() {
    let good = |event: Event| {
        let (mut out, mut inbox) = (Outbox::default(), Inbox::default());
        out.add(&event);
        let sent = out.send(Instant::now(), Duration::ZERO).unwrap();
        inbox.add(sent.oldest, sent.first, sent.count, &sent.data);
        inbox.take() == [event]
    };
    assert!(good(Event::Shed(7, false, (0..MOST_GROUPS).collect())));
    assert!(good(Event::Shed(7, true, Off::new())));
    assert!(!good(Event::Shed(7, false, Off::new())));
    assert!(!good(Event::Shed(0, true, Off::new())));
    assert!(!good(Event::Shed(7, true, off(&[MOST_GROUPS]))));
}
