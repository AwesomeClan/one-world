//! Dents of cars, as two games tell each other of them.

use one_world::dented::{Dent, MOST_MOVES, Shape};
use one_world::fight::{Event, Inbox, Outbox};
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
        let (first, count, bytes) = out.send(Instant::now()).unwrap();
        assert!(count == 1 && bytes.len() < 850, "{}", bytes.len());
        inbox.add(first, count, &bytes).unwrap();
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
