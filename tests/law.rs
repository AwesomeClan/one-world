use one_world::law::{Act, Both, Law, Record};
use std::time::{Duration, Instant};

fn has(stars: u8) -> Record {
    Record {
        stars,
        score: i32::from(stars) * 100,
    }
}
fn both(ours: u8, friend: u8, near: bool) -> Both {
    Both {
        who: [1, 2],
        ours: has(ours),
        friend: Some(has(friend)),
        alive: [true; 2],
        near,
        mission: false,
    }
}

#[test]
fn done_together_is_wanted_together() {
    let start = Instant::now();
    let at = |s: f32| start + Duration::from_secs_f32(s);
    // We do something, they are with us.
    let mut law = Law::default();
    assert_eq!(law.step(&both(0, 0, true), at(0.0)), (0, None));
    assert_eq!(
        law.step(&both(2, 0, true), at(0.1)),
        (0, Some(Act::Friend(2)))
    );
    assert_eq!(
        law.step(&both(2, 0, true), at(0.2)),
        (0, None),
        "takes a moment"
    );
    assert_eq!(law.step(&both(2, 2, true), at(0.3)), (2, None));
    // They get away, we do not: that is not given to them again.
    assert_eq!(law.step(&both(2, 0, false), at(20.0)), (0, None));
    assert_eq!(law.step(&both(2, 0, true), at(30.0)), (0, None));
    // We get away right after it: theirs do not come back to us.
    let mut law = Law::default();
    law.step(&both(0, 0, true), at(0.0));
    law.step(&both(3, 0, true), at(0.1));
    law.step(&both(3, 3, true), at(0.2));
    assert_eq!(law.step(&both(0, 3, true), at(2.0)), (3, None));
    // They do something with us, reported when we are just gone.
    let mut law = Law::default();
    law.step(&both(0, 0, true), at(0.0));
    assert_eq!(
        law.step(&both(0, 1, false), at(4.0)),
        (1, Some(Act::Ours(1)))
    );
}

#[test]
fn done_alone_is_wanted_alone() {
    let start = Instant::now();
    let at = |s: u64| start + Duration::from_secs(s);
    let mut law = Law::default();
    law.step(&both(0, 0, true), at(0));
    assert_eq!(law.step(&both(0, 3, false), at(11)), (3, None));
    assert_eq!(law.step(&both(2, 3, false), at(12)), (3, None));
    // Meeting afterwards changes nothing.
    assert_eq!(law.step(&both(2, 3, true), at(20)), (3, None));
    // Whoever dies is not wanted any more.
    let mut dead = both(2, 3, true);
    dead.alive[1] = false;
    assert_eq!(law.step(&dead, at(21)), (3, Some(Act::Friend(0))));
    // We play somebody else, who is wanted already.
    let mut other = both(4, 0, true);
    other.who = [2, 1];
    assert_eq!(law.step(&other, at(22)), (0, None));
    assert_eq!(law.step(&other, at(23)), (0, None));
}

#[test]
fn records_are_left_alone_in_missions() {
    let start = Instant::now();
    let at = |s: u64| start + Duration::from_secs(s);
    for record in [true, false] {
        let with = |ours, friend| Both {
            mission: record,
            friend: record.then(|| has(friend)),
            ..both(ours, friend, true)
        };
        let mut law = Law::default();
        law.step(&with(0, 0), at(0));
        assert_eq!(law.step(&with(2, 0), at(1)), (2, None), "only shown");
        assert_eq!(law.step(&with(1, 0), at(9)), (1, None));
        assert_eq!(law.step(&with(0, 0), at(10)), (0, None));
        assert_eq!(law.step(&with(0, 3), at(20)).1, None, "ours stay");
    }
}
