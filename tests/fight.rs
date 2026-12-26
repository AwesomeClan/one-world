use one_world::cash::{Change, Stack, next};
use one_world::doors::{self, FLAGS, FREE, OPEN, Order, Swings, USE};
use one_world::fight::{
    Blast, Causes, Dents, Event, Front, Hit, Hurt, Inbox, MINE, Mend, NOBODY, NONE, Outbox, Shot,
    Verdict, YOURS, pack_shots, read_shots,
};
use one_world::fight::{Blood, Glass};
use one_world::map;
use one_world::marks::{self, MOST_CHANGES, Mark};
use one_world::talk::Talk;
use one_world::trains::{self, Train};
use std::time::{Duration, Instant};

const ME: u32 = 10 | 3 << 17;
const CAR: u32 = 4 | 2 << 17;
const FRIEND: u32 = 11 | 3 << 17;
const THEIR_CAR: u32 = 5 | 2 << 17;
const COPY: u32 = 12 | 3 << 17;
const OTHER: u32 = 13 | 3 << 17;

fn front(host: bool) -> Front {
    let copies = [(0x500, 77)].into_iter().filter(|_| !host);
    Front {
        host,
        me: (0x100, ME),
        car: (0x200, CAR),
        friend: (0x300, FRIEND),
        friend_car: (0x400, THEIR_CAR),
        copies: copies.clone().collect(),
        numbers: copies.map(|_| (COPY, 77)).collect(),
        live: !host,
    }
}

#[test]
fn who_may_hurt_whom() {
    use Verdict::{Pass, Refuse};
    let tell = |victim, attacker| Verdict::Tell { victim, attacker };
    let host = front(true);
    // On the friend: only what does not come from us is told to them.
    assert_eq!(host.judge(0x300, OTHER, false), tell(YOURS, OTHER));
    assert_eq!(host.judge(0x300, NONE, false), Refuse, "falling is theirs");
    assert_eq!(host.judge(0x300, NONE, true), tell(YOURS, NOBODY));
    assert_eq!(host.judge(0x300, FRIEND, true), tell(YOURS, NOBODY));
    for us in [ME, CAR] {
        assert_eq!(host.judge(0x300, us, false), Refuse);
        assert_eq!(host.judge(0x300, us, true), Refuse);
        assert_eq!(host.judge(0x900, us, false), Pass);
    }
    // By the friend: bullets are only shown, explosions are real, but not
    // for the other player.
    for them in [FRIEND, THEIR_CAR] {
        assert_eq!(host.judge(0x900, them, false), Refuse);
        assert_eq!(host.judge(0x900, them, true), Pass);
        assert_eq!(host.judge(0x100, them, true), Refuse);
    }
    assert_eq!(host.judge(0x100, OTHER, false), Pass);
    assert_eq!(host.judge(0x100, NONE, false), Pass);

    let guest = front(false);
    for us in [ME, CAR] {
        assert_eq!(guest.judge(0x500, us, false), tell(77, MINE));
        assert_eq!(
            guest.judge(0x900, us, false),
            Pass,
            "a story person of ours"
        );
    }
    assert_eq!(guest.judge(0x500, OTHER, false), Refuse);
    assert_eq!(guest.judge(0x500, NONE, true), Refuse);
    assert_eq!(guest.judge(0x100, COPY, false), Refuse, "the host tells");
    assert_eq!(guest.judge(0x100, FRIEND, true), Refuse);
    assert_eq!(guest.judge(0x100, NONE, false), Pass, "falling is ours");
    for by in [ME, OTHER, NONE] {
        assert_eq!(guest.judge(0x300, by, true), Refuse);
    }
    // Nobody is there: nothing changes, not even for entity number 0.
    let empty = Front::default();
    for by in [0, ME, NONE] {
        assert_eq!(empty.judge(0x100, by, false), Pass);
    }
}

fn hit(n: u32) -> Event {
    Event::Hit(Hit {
        victim: 9,
        attacker: MINE,
        amount: n as f32,
        weapon: 1,
        bone: 2,
        flags: 3,
    })
}

#[test]
fn events_survive_a_bad_line() {
    let (mut out, mut inbox) = (Outbox::default(), Inbox::default());
    let mut dice = 88172645463325252u64;
    let mut lucky = || {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        dice % 10 < 6
    };
    let start = Instant::now();
    let mut got = Vec::new();
    let mut late = None;
    for tick in 0..4000u32 {
        if tick < 1000 {
            assert!(out.add(&hit(tick)));
        }
        let now = start + Duration::from_millis(u64::from(tick) * 20);
        if let Some(message) = out.send(now) {
            // Four in ten are lost, some come twice and out of order.
            for (first, count, bytes) in [Some(message.clone()), late.take()].into_iter().flatten()
            {
                if lucky() {
                    let answer = inbox.add(first, count, &bytes).unwrap();
                    if lucky() {
                        out.got(answer);
                    }
                }
            }
            late = Some(message);
        }
        got.extend(inbox.take());
    }
    assert_eq!(got.len(), 1000);
    assert!((0..1000).all(|n| got[n as usize] == hit(n)));

    // Gone for a while: what was given up does not come back, the rest goes on.
    (0..5).for_each(|n| assert!(out.add(&hit(n))));
    out.clear();
    assert!(out.send(start).is_none());
    out.add(&hit(7));
    let (first, count, bytes) = out.send(start).unwrap();
    out.got(inbox.add(first, count, &bytes).unwrap());
    assert_eq!(inbox.take(), [hit(7)]);
    assert!(out.send(start + Duration::from_secs(9)).is_none());
    // Broken ones change nothing.
    assert_eq!(inbox.add(first + 1, 1, &bytes[..9]), None);
    assert_eq!(inbox.add(first + 1, 2, &bytes), None);
    assert!(inbox.take().is_empty());
}

#[test]
fn nonsense_is_refused() {
    let read = |event: Event| {
        let mut bytes = Vec::new();
        event.pack(&mut bytes);
        let mut inbox = Inbox::default();
        inbox.add(0, 1, &bytes).is_some() && inbox.take() == [event]
    };
    let blast = Blast {
        kind: 4,
        place: [1.0, 2.0, 3.0],
        scale: 1.0,
        shake: 1.0,
        heard: false,
        unseen: true,
        owner: 0,
    };
    let Event::Hit(good) = hit(5) else { return };
    assert!(read(Event::Hit(good)) && read(Event::Blast(blast)));
    assert!(read(Event::Loss(5, Hurt::default())));
    let go = |place, heading| Event::Go {
        car: true,
        place,
        heading,
    };
    assert!(read(go([1.0; 3], None)) && read(go([1.0; 3], Some(-3.0))));
    assert!(!read(go([f32::NAN; 3], None)) && !read(go([1.0; 3], Some(99.0))));
    assert!(read(Event::Burn));
    let mark = Mark {
        style: 5,
        label: 6,
        sprite: 7,
        changes: vec![8; MOST_CHANGES],
        scale: 0.5,
        round: 40.0,
        place: [1.0, 2.0, 3.0],
    };
    assert!(read(Event::Mark(9, mark.clone())) && read(Event::NoMark(9)));
    let door = |what, first| Order {
        door: 0x1234_5678_9ABC_DEF0,
        what,
        with: [first, 2, 3, 4],
    };
    assert!(read(Event::Door(3, door(OPEN, 0.8f32.to_bits()))));
    assert!(read(Event::Swing(7, -100)) && !read(Event::Swing(7, 101)));
    let talk = |id, line, many| {
        Event::Talk(Talk {
            id,
            line,
            cast: vec![(5, u32::MAX); many],
        })
    };
    assert!(read(talk(9, 0, 0)) && read(talk(9, 2_000, 16)) && read(Event::NoTalk(9)));
    let change = |what, a, b| {
        Event::Map(map::Change {
            what,
            a,
            b,
            place: [1.0, 2.0, 3.0],
            round: 5.0,
            flags: [true, false],
        })
    };
    assert!((0..9).all(|what| read(change(what, u64::MAX, 7))));
    assert!(!read(change(9, 1, 1)) && !read(change(0, 0, 1)));
    assert!(!read(change(2, 1, 0)) && !read(change(8, 1, 0)) && read(change(4, 1, 0)));
    let train = |kind: u32, speed: f32| {
        Event::Train(Train {
            id: 9,
            kind,
            place: [1.0, 2.0, 3.0],
            heading: -3.0,
            speed,
        })
    };
    assert!(read(train(5, -20.0)) && !read(train(0, 1.0)) && !read(train(5, 1e6)));
    let blood = |a: f32| {
        let flags = [true, false, true];
        Event::Blood(
            3,
            Blood {
                pack: 8,
                how: [a, 1.0],
                flags,
            },
        )
    };
    let glass = |push: f32| {
        Event::Glass(Glass {
            how: 9,
            pane: [1.0, -2.0, 3.0],
            at: [4.0, 5.0, 6.0],
            push: [push, 0.0, 1.0],
        })
    };
    assert!(read(glass(5000.0)) && !read(glass(f32::INFINITY)));
    assert!(
        read(Event::Marked(3, [100, 0, 1, 2, 3])) && !read(Event::Marked(3, [0, 0, 0, 0, 101]))
    );
    assert!(read(blood(0.5)) && !read(blood(f32::NAN)));
    assert!(!read(talk(0, 0, 1)) && !read(talk(9, 2_001, 1)));
    assert!(!read(Event::Swing(0, 5)) && read(Event::Music(u32::MAX)));
    assert!(read(Event::Song(7, [12.5, 180.0])) && !read(Event::Song(7, [f32::NAN, 1.0])));
    assert!(read(Event::Cash([0, 5_000_000_000])) && !read(Event::Cash([5, -1])));
    assert!(!read(Event::Door(3, door(OPEN, f32::NAN.to_bits()))));
    assert!(read(Event::Door(4, door(FLAGS, 1))) && !read(Event::Door(4, door(4, 1))));
    let bad = |change: &dyn Fn(&mut Mark)| {
        let mut mark = mark.clone();
        change(&mut mark);
        !read(Event::Mark(9, mark))
    };
    assert!(bad(&|m| m.style = 0) && bad(&|m| m.scale = f32::NAN));
    assert!(bad(&|m| m.round = -1.0) && bad(&|m| m.changes.push(1)));
    let fire = Hurt {
        burning: true,
        ..Hurt::default()
    };
    assert!(read(Event::Loss(5, fire)));
    assert!(read(Event::Sit(5, -1)) && read(Event::Health(0)));
    assert!(!read(Event::Sit(5, -2)) && !read(Event::Sit(0, 0)));
    for amount in [-1.0, f32::NAN, 1e9] {
        assert!(!read(Event::Hit(Hit { amount, ..good })));
    }
    assert!(!read(Event::Hit(Hit { victim: 0, ..good })));
    assert!(!read(Event::Loss(0, Hurt::default())));
    assert!(!read(Event::Blast(Blast { kind: -1, ..blast })));
    let place = [f32::INFINITY, 0.0, 0.0];
    assert!(!read(Event::Blast(Blast { place, ..blast })));

    let shot = Shot {
        shooter: 3,
        from: [1.0; 3],
        to: [2.0; 3],
        weapon: 4,
    };
    let bytes = pack_shots(&[shot; 500]);
    let back = read_shots(&bytes).unwrap();
    assert_eq!(back.len(), one_world::fight::MOST_SHOTS);
    assert!(back.iter().all(|s| *s == shot));
    assert!(read_shots(&bytes[..40]).is_none());
}

#[test]
fn damage_goes_to_whoever_moves_the_car() {
    let whole = Hurt::default();
    let worse = |part: u8| Hurt {
        parts: [255, part, 255],
        ..whole
    };
    let mut dents = Dents::default();
    let nothing = Mend::default();
    assert_eq!(dents.look(1, whole, whole, false), nothing);
    // Nobody did it: put right.
    let set = |to| Mend {
        set: Some(to),
        tell: None,
    };
    assert_eq!(dents.look(1, whole, worse(200), false), set(whole));
    assert_eq!(dents.look(1, whole, whole, false), nothing);
    // We did: told once, and it stays while the word is on its way.
    let loss = whole.loss(&worse(200)).unwrap();
    let mend = dents.look(1, whole, worse(200), true);
    assert_eq!((mend.set, mend.tell), (None, Some(loss)));
    assert_eq!(whole.after(&loss), worse(200));
    assert_eq!(dents.look(1, whole, worse(200), true), nothing);
    assert_eq!(dents.look(1, worse(200), worse(200), true), nothing);
    // They repair it.
    assert_eq!(dents.look(1, whole, worse(200), false), set(whole));
    assert_eq!(whole.loss(&whole), None);
    assert_eq!(worse(3).loss(&whole), None, "better is no loss");

    let mut causes = Causes::default();
    let now = Instant::now();
    causes.shot(now, [0.0; 3], [100.0, 0.0, 0.0]);
    causes.blast(now, [0.0, 200.0, 0.0]);
    assert!(causes.near([50.0, 3.0, 0.0]) && !causes.near([50.0, 9.0, 0.0]));
    assert!(!causes.near([120.0, 0.0, 0.0]) && causes.near([10.0, 190.0, 0.0]));
    causes.forget(now + Duration::from_secs(2));
    assert!(!causes.near([50.0, 0.0, 0.0]));
}

#[test]
fn markers_are_told_once_and_when_they_change() {
    let mark = |x: f32, style: u32| Mark {
        style,
        place: [x, 0.0, 0.0],
        ..Mark::default()
    };
    let mut told = marks::Told::default();
    assert!(told.due() && !told.due());
    assert_eq!(
        told.step(vec![(1, mark(0.0, 5)), (2, mark(9.0, 5))]).len(),
        2
    );
    assert!(
        told.step(vec![(1, mark(0.5, 5)), (2, mark(9.0, 5))])
            .is_empty()
    );
    let moved = told.step(vec![(1, mark(1.5, 5)), (2, mark(9.0, 5))]);
    assert_eq!(moved, [Event::Mark(1, mark(1.5, 5))]);
    let other = told.step(vec![(1, mark(1.5, 6))]);
    assert_eq!(other, [Event::NoMark(2), Event::Mark(1, mark(1.5, 6))]);
    assert_eq!(told.step(Vec::new()), [Event::NoMark(1)]);
}

/// An order for a door stands until another takes its place.
#[test]
fn doors_are_told() {
    let order = |what, with| Order {
        door: 5,
        what,
        with,
    };
    let lock = order(FLAGS, [1, 0x10, 0x10, 0]);
    let unlock = order(FLAGS, [1, 0x10, 0, 0]);
    let other = order(FLAGS, [1, 0x20, 0, 0]);
    let (open, free) = (order(OPEN, [0; 4]), order(FREE, [1, 0, 0, 0]));
    assert!(unlock.replaces(&lock) && !other.replaces(&lock));
    assert!(free.replaces(&open) && free.replaces(&lock) && !open.replaces(&lock));
    assert!(!free.replaces(&order(USE, [3, 0, 0, 0])));
    assert!(!open.replaces(&Order { door: 6, ..open }));
    let mut told = doors::Told::default();
    let all = [(1, lock), (2, open)];
    assert_eq!(told.step(&all[..1]), [Event::Door(1, lock)]);
    assert_eq!(told.step(&all), [Event::Door(2, open)], "only what is new");
    assert_eq!(told.step(&all), []);
}

#[test]
fn doors_that_somebody_pushes() {
    let mut ours = Swings::default();
    let mut look = |near: &[(u64, f32, bool)]| ours.look(near, &[9]);
    assert_eq!(look(&[(1, 0.5, true), (2, 0.0, true), (9, 0.0, true)]), []);
    let open = [(1, 0.55, true), (2, 0.4, true), (9, 0.7, true)];
    assert_eq!(look(&open), [Event::Swing(2, 40)], "9 is a mission's");
    assert_eq!(look(&open), [], "said once");
    // We leave it, it falls shut, and one nobody of us touched moves.
    let left = [(1, 0.9, false), (2, 0.0, false)];
    assert_eq!(look(&left), [Event::Swing(2, 0)]);
    assert_eq!(look(&[(2, 0.6, false)]), []);
    assert_eq!(look(&[(2, 0.8, true)]), [Event::Swing(2, 80)]);
    assert_eq!(look(&[]), [Event::Swing(2, 0)], "out of sight");
    // What they told does not go back to them while it moves.
    let mut theirs = Swings::default();
    theirs.look(&[(3, 0.0, true)], &[]);
    theirs.heard(3, 0.7);
    for open in [0.2, 0.5, 0.7] {
        assert_eq!(theirs.look(&[(3, open, true)], &[]), []);
    }
}

#[test]
fn money_comes_to_the_same_amount() {
    let stack = |id: u32, amount: i64| Stack {
        id: [id; 4],
        amount,
    };
    let purse = [stack(1, 30), stack(2, 500), stack(3, 0)];
    assert_eq!(next(&purse, 530), None);
    assert_eq!(next(&purse, 700), Some(Change::Give(170)));
    assert_eq!(next(&[], 700), Some(Change::Give(700)));
    assert_eq!(next(&purse, 520), Some(Change::Use([2; 4], 10)));
    assert_eq!(
        next(&purse, 0),
        Some(Change::Use([2; 4], 500)),
        "one by one"
    );
    assert_eq!(next(&purse, i64::MAX / 2), Some(Change::Give(i32::MAX)));
    assert_eq!(next(&[], 0), None);
}

#[test]
fn trains_are_told() {
    let mut told = trains::Told::default();
    let from = Instant::now();
    // Heading west: ahead is where x falls.
    let west = std::f32::consts::FRAC_PI_2;
    let look = |x: f32| [(7, 0x7EA, [x, 50.0, 3.0], west)];
    let us = [[100.0, 0.0, 0.0]];
    assert!(told.step(&look(200.0), &us, from).is_empty());
    let half = from + Duration::from_millis(500);
    let [Event::Train(train)] = told.step(&look(190.0), &us, half)[..] else {
        panic!("one train");
    };
    assert_eq!((train.id, train.kind), (7, 0x7EA));
    assert!((train.speed - 20.0).abs() < 0.01, "{}", train.speed);
    // Backwards, and one that nobody is near.
    let whole = from + Duration::from_secs(1);
    let [Event::Train(train)] = told.step(&look(195.0), &us, whole)[..] else {
        panic!("one train");
    };
    assert!((train.speed + 10.0).abs() < 0.01);
    let far = [[5000.0, 0.0, 0.0]];
    let later = from + Duration::from_millis(1500);
    assert!(told.step(&look(195.0), &far, later).is_empty());
}
