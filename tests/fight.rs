use one_world::broken::{Broken, Do, Knocked, Worn};
use one_world::car;
use one_world::cash::{self, Account, Cash, Change, Stack};
use one_world::doors::{self, FLAGS, FREE, OPEN, Order, Swings, USE};
use one_world::fight::{self, Blood, Glass};
use one_world::fight::{
    Blast, Causes, Dents, Event, Front, Hit, Hurt, Inbox, MINE, Mend, NOBODY, NONE, Outbox, Shot,
    Verdict, YOURS,
};
use one_world::hook::Loose;
use one_world::hook::hook_scenes::Made;
use one_world::lights::{Held, Light, Lights};
use one_world::map;
use one_world::marks::{self, MOST_CHANGES, Mark};
use one_world::scenes::{Part, Told, Who};
use one_world::shots::{ShotsIn, ShotsOut};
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
        ..Front::default()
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
        if let Some(message) = out.send(now, Duration::from_millis(60)) {
            // Four in ten are lost, some come twice and out of order.
            for m in [Some(message.clone()), late.take()].into_iter().flatten() {
                if lucky() {
                    let (next, more) = inbox.add(m.oldest, m.first, m.count, &m.data);
                    if lucky() {
                        out.got(next, more);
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
    let patience = Duration::from_millis(60);
    assert!(out.send(start, patience).is_none());
    out.add(&hit(7));
    let sent = out.send(start, patience).unwrap();
    let (first, bytes) = (sent.first, sent.data);
    let (next, more) = inbox.add(sent.oldest, first, sent.count, &bytes);
    out.got(next, more);
    assert_eq!(inbox.take(), [hit(7)]);
    assert!(out.send(start + Duration::from_secs(9), patience).is_none());
    // Broken ones change nothing.
    // What is broken is left out, and what comes after it still counts.
    inbox.take();
    assert_eq!(inbox.add(first, first + 1, 1, &bytes[..9]), (first + 2, 0));
    assert_eq!(inbox.add(first, first + 2, 2, &bytes), (first + 4, 0));
    assert_eq!(inbox.take(), [hit(7)]);
    assert!(inbox.take().is_empty());
}

#[test]
fn nonsense_is_refused() {
    let read = |event: Event| {
        let mut bytes = Vec::new();
        event.pack(&mut bytes);
        let bytes = [&(bytes.len() as u16).to_le_bytes()[..], &bytes].concat();
        let mut inbox = Inbox::default();
        inbox.add(0, 0, 1, &bytes);
        inbox.take() == [event]
    };
    assert!(read(Event::Contact(0x60001, 0)));
    assert!(read(Event::Contact(0x60001, 42)));
    assert!(!read(Event::Contact(0x40001, 1)));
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
    let part = |who, given| Part {
        role: 3,
        who,
        how: 1,
        given,
    };
    let told = |parts| {
        Event::Scene(Told {
            own: 9,
            made: Made {
                name: 5,
                flags: 1 << 40,
                list: 0,
                place: [1.0, 2.0, 3.0],
                turn: [0.0, 0.0, -3.0],
            },
            parts,
        })
    };
    let all = [
        part(Who::Host, true),
        part(Who::Guest, false),
        part(Who::Hosts(3 << 17 | 4), true),
        part(Who::Guests(2 << 17 | 4), false),
    ];
    assert!(read(told(all.to_vec())) && read(told(Vec::new())) && read(Event::SceneOver(9)));
    assert!(!read(told(vec![part(Who::Hosts(4 << 17), true)])));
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
    let knocked = |push: f32, piece| {
        Event::Knocked(Knocked {
            model: 7,
            from: [1.0, 2.0, 3.0],
            place: [2.0, 2.0, 3.0],
            turn: [0.0, 0.0, 0.0, 1.0],
            push: [push, 0.0, 1.0],
            spin: [0.0, 3.0, 0.0],
            piece,
        })
    };
    let arrives = |event: Event| {
        let (mut bytes, mut inbox) = (Vec::new(), Inbox::default());
        event.pack(&mut bytes);
        let bytes = [&(bytes.len() as u16).to_le_bytes()[..], &bytes].concat();
        inbox.add(0, 0, 1, &bytes);
        inbox.take()
    };
    for piece in [None, Some(0), Some(u64::MAX)] {
        let told = arrives(knocked(20.0, piece));
        let ([Event::Knocked(a)], Event::Knocked(b)) = (&told[..], knocked(20.0, piece)) else {
            panic!("{told:?}")
        };
        // A turn is rounded on its way.
        assert!((a.turn[3] - 1.0).abs() < 0.001);
        assert_eq!(Knocked { turn: b.turn, ..*a }, b);
    }
    assert_eq!(arrives(knocked(500.0, None)), []);
    assert_eq!(arrives(knocked(f32::NAN, None)), []);
    let worn = |parts| {
        let place = [1.0, 2.0, 3.0];
        Event::Worn(Worn {
            model: 7,
            place,
            parts,
        })
    };
    assert!(read(worn(5)) && !read(worn(0)));
    assert!(read(blood(0.5)) && !read(blood(f32::NAN)));
    assert!(!read(talk(0, 0, 1)) && !read(talk(9, 2_001, 1)));
    assert!(!read(Event::Swing(0, 5)) && read(Event::Music(u32::MAX)));
    let song = |at, next| {
        let (now, long) = ([1, 2], 180.0);
        Event::Song(
            7,
            fight::Song {
                at,
                long,
                now,
                next,
            },
        )
    };
    assert!(read(song(12.5, None)) && read(song(12.5, Some([3, 4]))));
    assert!(!read(song(f32::NAN, None)));
    let light = |at, held| {
        let (node, round) = (7, 60_000);
        Event::Light(Light {
            node,
            round,
            at,
            held,
        })
    };
    let held = Held {
        how: [1, 0, 1, 0],
        ways: 5,
        left: 900,
    };
    assert!(read(light(59_999, None)) && read(light(0, Some(held))));
    assert!(!read(light(60_000, None)), "no such moment");
    assert!(read(Event::Arm(5, 6)) && !read(Event::Arm(0, 6)));
    for on in [Some(true), Some(false), None] {
        assert!(read(Event::Flag(528, on)) && !read(Event::Flag(1200, on)));
    }
    let cash = |now, sums| {
        let told = cash::Told {
            now,
            start: 9,
            sums,
        };
        Event::Cash(true, told)
    };
    assert!(read(cash([Some(0), None], [-5_000_000_000, 5])));
    assert!(!read(cash([Some(1 << 41), None], [0; 2])) && !read(cash([None; 2], [0, 1 << 41])));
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
}

#[test]
fn every_shot_comes_once() {
    let shot = |n: u32| Shot {
        shooter: n,
        from: [1.0; 3],
        to: [2.0; 3],
        weapon: 4,
        quiet: 0,
    };
    let ms = Duration::from_millis;
    let begun = Instant::now();
    let (mut out, mut there) = (ShotsOut::default(), ShotsIn::default());
    let mut dice = 7u32;
    let mut lost = || {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        dice >> 30 == 0
    };
    let mut shown = Vec::new();
    for step in 0..400u32 {
        let now = begun + ms(u64::from(step) * 10);
        if step < 200 {
            assert_eq!(out.add(shot(step), 1 + step * 10, now), Some(step));
        }
        while let Some((oldest, bytes)) = out.send(now, ms(40)) {
            if lost() {
                continue;
            }
            // Some come twice.
            for _ in 0..1 + step % 2 {
                assert!(there.add(oldest, &bytes).is_some());
            }
            let (next, more) = there.answer();
            if !lost() {
                out.got(next, more, now);
            }
        }
        let (good, late) = there.take(4, 1 + step * 10);
        assert!(late.is_empty());
        shown.extend(good.iter().map(|n| n.shot.shooter));
    }
    shown.sort_unstable();
    assert!(shown.iter().copied().eq(0..200), "{shown:?}");
    assert_eq!(out.sent.given_up, 0);
    assert!(out.waits(begun).is_none());
}

#[test]
fn one_bad_shot_does_not_hide_the_others() {
    let now = Instant::now();
    let (mut out, mut there) = (ShotsOut::default(), ShotsIn::default());
    let good = Shot {
        shooter: 3,
        from: [1.0; 3],
        to: [2.0; 3],
        weapon: 4,
        quiet: 0,
    };
    let to = [f32::NAN, 0.0, 0.0];
    for one in [good, Shot { to, ..good }, good] {
        out.add(one, 5, now);
    }
    let (oldest, bytes) = out.send(now, Duration::ZERO).unwrap();
    let come = there.add(oldest, &bytes).unwrap();
    assert_eq!((come.new.len(), come.bad, come.double), (2, 1, 0));
    assert_eq!(there.answer(), (3, 0));
    assert!(there.add(oldest, &bytes[1..]).is_none());
    // Too old to be shown.
    let (shown, late) = there.take(9, 5_000);
    assert_eq!((shown.len(), late.len()), (0, 2));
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
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut ours = Swings::default();
    let mut look = |near: &[(u64, f32, bool)], ms| ours.look(near, &[9], at(ms));
    let shut = [(1, 0.5, true), (2, 0.0, true), (9, 0.0, true)];
    assert_eq!(look(&shut, 0), []);
    let open = [(1, 0.51, true), (2, 0.4, true), (9, 0.7, true)];
    assert_eq!(look(&open, 50), [Event::Swing(2, 40)], "9 is a mission's");
    assert_eq!(look(&open, 100), [], "said once");
    // We leave it, it swings shut, and one nobody of us touched moves.
    let left = |open: f32| [(1, 0.9, false), (2, open, false)];
    assert_eq!(look(&left(-0.2), 150), [Event::Swing(2, -20)], "both ways");
    assert_eq!(look(&left(0.03), 200), [Event::Swing(2, 3)]);
    assert_eq!(look(&left(0.021), 250), [], "too little to tell now");
    assert_eq!(look(&left(0.0), 300), [Event::Swing(2, 0)]);
    assert_eq!(look(&left(0.0), 700), [], "still, and nobody's again");
    assert_eq!(look(&left(0.6), 750), []);
    assert_eq!(look(&[(2, 0.8, true)], 800), [Event::Swing(2, 80)]);
    assert_eq!(
        look(&[(2, 0.812, true)], 850),
        [],
        "the last bit has to wait"
    );
    assert_eq!(look(&[(2, 0.812, true)], 1200), [Event::Swing(2, 81)]);
    assert_eq!(look(&[(2, 0.6, true)], 1250), [Event::Swing(2, 60)]);
    assert_eq!(look(&[], 1300), [Event::Swing(2, 0)], "out of sight");
}

#[test]
fn doors_that_follow() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut theirs = Swings::default();
    theirs.look(&[(3, 0.0, true)], &[], start);
    // It is pushed open and falls shut again, a word each 50 ms.
    let word = |ms: u64| {
        let t = ms as f32 / 1000.0;
        (if t < 0.4 { t * 2.0 } else { 0.8 - (t - 0.4) }).max(0.0)
    };
    let (mut was, mut furthest, mut pushed) = (0.0f32, 0.0f32, 0);
    for ms in (0..3000).step_by(10) {
        if ms % 50 == 0 && ms <= 1200 {
            assert!(theirs.heard(3, word(ms), was, false, at(ms)));
        }
        for (door, open) in theirs.follow(at(ms)) {
            assert_eq!(door, 3);
            assert!((open - was).abs() < 0.04, "a jump at {ms}: {was} to {open}");
            (was, furthest, pushed) = (open, furthest.max(open), pushed + 1);
        }
        if ms <= 1200 {
            let back = theirs.look(&[(3, was, true)], &[], at(ms));
            assert_eq!(back, [], "that is theirs");
        }
    }
    assert!(furthest > 0.6 && furthest <= 0.8, "{furthest}");
    assert_eq!(was, 0.0, "shut, not ajar");
    assert!(pushed < 200, "nothing holds it when it is there: {pushed}");
    // Then it is ours to push.
    theirs.look(&[(3, 0.0, true)], &[], at(3000));
    let back = theirs.look(&[(3, 0.3, true)], &[], at(3050));
    assert_eq!(back, [Event::Swing(3, 30)]);
    // Both push the same one: the host keeps it, the guest lets go.
    assert!(!theirs.heard(3, 0.5, 0.3, true, at(3060)));
    assert_eq!(theirs.follow(at(3070)), []);
    assert!(theirs.heard(3, 0.5, 0.3, false, at(3080)));
    assert_eq!(theirs.look(&[(3, 0.4, true)], &[], at(3100)), []);
}

#[test]
fn money_comes_to_the_same_amount() {
    let stack = |id: u32, amount: i64| Stack {
        id: [id; 4],
        amount,
    };
    let account = |stacks: &[Stack]| Account {
        id: [9; 4],
        slot: 77,
        stacks: stacks.to_vec(),
    };
    let give = |much| Some(Change::Give(much, [9; 4], 77));
    let bank = account(&[stack(1, 30), stack(2, 500), stack(3, 0)]);
    let empty = account(&[]);
    assert_eq!(bank.next(530), None);
    assert_eq!(bank.next(700), give(170));
    assert_eq!(empty.next(700), give(700));
    assert_eq!(bank.next(520), Some(Change::Use([2; 4], 10)));
    assert_eq!(bank.next(0), Some(Change::Use([2; 4], 500)), "one by one");
    assert_eq!(bank.next(i64::MAX / 2), give(i32::MAX));
    assert_eq!(empty.next(0), None);
}

/// Two games and their accounts; messages between them can be lost.
struct Banks {
    sides: [Cash; 2],
    money: [[i64; 2]; 2],
}

impl Banks {
    fn look(&mut self, guest: bool, arrives: bool) {
        let side = usize::from(guest);
        let accounts = self.money[side].map(|amount| {
            Some(Account {
                id: [9; 4],
                slot: 77,
                stacks: vec![Stack { id: [1; 4], amount }],
            })
        });
        let (changes, tell) = self.sides[side].look(&accounts, !guest);
        for (money, change) in self.money[side].iter_mut().zip(changes) {
            match change {
                Some(Change::Give(much, ..)) => *money += i64::from(much),
                Some(Change::Use(_, much)) => *money -= i64::from(much),
                None => {}
            }
        }
        if let Some(tell) = tell.filter(|_| arrives) {
            self.sides[1 - side].heard(tell, guest);
        }
    }

    fn settle(&mut self) {
        for _ in 0..6 {
            self.look(true, true);
            self.look(false, true);
        }
    }
}

#[test]
fn one_bank_for_both() {
    let mut banks = Banks {
        sides: Default::default(),
        money: [[1000, 50], [700, 50]],
    };
    banks.settle();
    assert_eq!(banks.money, [[1000, 50]; 2], "the host's amounts count");
    // The guest pays in and spends, the host earns meanwhile.
    banks.money[1] = [1500, 20];
    banks.money[0][0] += 7;
    banks.settle();
    assert_eq!(banks.money, [[1507, 20]; 2]);
    // Some words are lost on the way.
    banks.money[1][0] += 100;
    banks.look(true, false);
    banks.look(false, false);
    banks.money[1][0] += 10;
    banks.settle();
    assert_eq!(banks.money, [[1617, 20]; 2]);
    // The host's game starts again: nothing counts twice.
    banks.sides[0] = Cash::default();
    banks.settle();
    assert_eq!(banks.money, [[1617, 20]; 2]);
    // The guest's game loads another save.
    banks.sides[1].look(&[None, None], false);
    banks.money[1] = [3, 4];
    banks.settle();
    assert_eq!(banks.money, [[1617, 20]; 2]);
    // The guest's game starts again.
    banks.sides[1] = Cash::default();
    banks.money[1] = [0, 0];
    banks.settle();
    assert_eq!(banks.money, [[1617, 20]; 2]);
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

#[test]
fn traffic_lights_go_together() {
    let from = Instant::now();
    let after = |ms| from + Duration::from_millis(ms);
    let light = |node, at| Light {
        node,
        round: 60_000,
        at,
        held: None,
    };
    let (mut host, mut guest) = (Lights::default(), Lights::default());
    let news = host.news(&[light(1, 59_000), light(2, 100)], from);
    assert_eq!(news.len(), 2);
    news.iter().for_each(|l| guest.heard(*l, from));
    // It goes on around, and nobody has to say so.
    assert_eq!(
        host.news(&[light(1, 1_010), light(2, 2_100)], after(2_000)),
        []
    );
    assert_eq!(
        guest.wrong(&[light(1, 59_900), light(3, 5)], after(1_000)),
        []
    );
    assert_eq!(
        guest.wrong(&[light(1, 30_000), light(3, 5)], after(2_000)),
        [light(1, 1_000)]
    );
    let other = Light {
        round: 50_000,
        ..light(1, 30_000)
    };
    assert_eq!(guest.wrong(&[other], after(2_000)), [], "another junction");
    // Somebody crossed the street and it went on early.
    let jumped = [light(1, 9_000), light(2, 3_100)];
    assert_eq!(host.news(&jumped, after(3_000)), [jumped[0]]);
    let held = Held {
        how: [1, 0, 1, 0],
        ways: 0,
        left: 5_000,
    };
    let stopped = Light {
        held: Some(held),
        ..light(1, 10_000)
    };
    let all = [stopped, light(2, 4_100)];
    assert_eq!(host.news(&all, after(4_000)), [stopped]);
    guest.heard(stopped, after(4_000));
    let wrong = guest.wrong(&[light(1, 11_000)], after(5_000));
    assert_eq!(wrong[0].held.map(|h| h.left), Some(4_000));
    assert_eq!(guest.wrong(&[light(1, 16_000)], after(10_000)), [], "over");
    assert_eq!(host.news(&all[1..], after(4_000)), []);
    assert_eq!(host.news(&all, after(4_000)).len(), 1, "it was gone");
    assert_eq!(guest.wrong(&[light(1, 3)], after(60_000)), [], "long ago");
}

/// A sign on its base, in one game.
fn sign(id: u32, x: f32) -> Loose {
    Loose {
        id,
        at: std::ptr::null(),
        matrix: standing(x),
        off: 0,
        worn: 0,
        solid: true,
        rooted: true,
        active: false,
        piece: false,
    }
}
fn standing(x: f32) -> car::Matrix {
    let mut m = [[0.0; 4]; 4];
    (0..3).for_each(|i| m[i][i] = 1.0);
    car::moved(&m, [x, 0.0, 5.0], [0.0, 0.0, 0.0, 1.0])
}
fn sees(game: &mut Broken, things: &[Loose]) -> Vec<Event> {
    game.look(things, 0.1, |_| 7, |_| [9.0, 0.0, 1.0])
}
fn does(game: &mut Broken, host: bool, told: Vec<Event>) -> Vec<Do> {
    told.into_iter().for_each(|event| game.heard(event));
    game.wanted(host, |_| 7)
}

#[test]
fn a_sign_falls_in_both_games() {
    let (mut here, mut there) = (Broken::default(), Broken::default());
    let (mut ours, mut theirs) = (sign(1, 10.0), sign(9, 10.02));
    for _ in 0..3 {
        assert_eq!(sees(&mut here, &[ours, sign(2, 14.0)]), []);
        assert_eq!(sees(&mut there, &[theirs, sign(8, 14.0)]), []);
    }
    // Off its base it is told at once, even before it moves far.
    (ours.rooted, ours.active) = (false, true);
    ours.matrix = car::moved(&ours.matrix, [10.05, 0.0, 5.0], [0.0, 0.05, 0.0, 0.998]);
    let told = sees(&mut here, &[ours, sign(2, 14.0)]);
    let [Event::Knocked(k)] = told[..] else {
        panic!("{told:?}")
    };
    assert_eq!((k.push, k.piece), ([9.0, 0.0, 1.0], None));
    assert!((k.spin[1] - 1.0).abs() < 0.1, "{:?}", k.spin);
    let acts = does(&mut there, false, told);
    let [Do::Knock(9, now)] = acts[..] else {
        panic!("{acts:?}")
    };
    assert_eq!(now, k);
    // Sender still owns an impulse even if local physics stalls.
    theirs.matrix = ours.matrix;
    theirs.rooted = false;
    theirs.active = true;
    for _ in 0..8 {
        assert!(sees(&mut there, &[theirs, sign(8, 14.)]).is_empty());
    }
    // It flies and falls: once told here, never told back there.
    let lying = [0.0, 0.707, 0.0, 0.707];
    let mut back = Vec::new();
    let mut more = Vec::new();
    for step in 0..12 {
        let x = 10.0 + step.min(6) as f32;
        for one in [&mut ours, &mut theirs] {
            (one.rooted, one.active) = (false, step < 6);
            one.matrix = car::moved(&one.matrix, [x, 0.0, 5.0], lying);
        }
        // The one they told about lands elsewhere at first.
        theirs.matrix = car::moved(&theirs.matrix, [x + 1.0, 0.0, 5.0], lying);
        more.extend(sees(&mut here, &[ours, sign(2, 14.0)]));
        back.extend(sees(&mut there, &[theirs, sign(8, 14.0)]));
    }
    assert_eq!(back, []);
    let [Event::Moved(moved)] = more[..] else {
        panic!("{more:?}")
    };
    assert_eq!(
        (moved.from, moved.place),
        ([10.0, 0.0, 5.0], [16.0, 0.0, 5.0])
    );
    let acts = does(&mut there, false, more);
    assert!(acts.is_empty(), "keep the local landing: {acts:?}");
    assert_eq!(car::place_of(&theirs.matrix)[0], 17.);
    for _ in 0..5 {
        assert_eq!(sees(&mut there, &[theirs, sign(8, 14.0)]), []);
    }
    // Later they push the same one: identified by its original base.
    theirs.active = true;
    theirs.matrix = car::moved(&theirs.matrix, [18.5, 0.0, 5.0], lying);
    let told = sees(&mut there, &[theirs, sign(8, 14.0)]);
    let acts = does(&mut here, true, told);
    assert!(
        matches!(acts[..], [Do::Knock(1, k)] if k.place[0]==16.),
        "{acts:?}"
    );
}

#[test]
fn a_sign_that_only_tips_over_is_told() {
    let mut game = Broken::default();
    let mut one = sign(1, 10.0);
    (0..3).for_each(|_| assert_eq!(sees(&mut game, &[one]), []));
    one.rooted = false;
    one.matrix = car::moved(&one.matrix, [10.0, 0.0, 5.0], [0.0, 0.707, 0.0, 0.707]);
    let told: Vec<_> = (0..6).flat_map(|_| sees(&mut game, &[one])).collect();
    assert!(
        matches!(told[..], [Event::Knocked(_), Event::Moved(_)]),
        "{told:?}"
    );
}

#[test]
fn both_hit_it_at_once() {
    let mut told = Vec::new();
    let mut games = [Broken::default(), Broken::default()];
    let mut one = sign(1, 10.0);
    for game in &mut games {
        one = sign(1, 10.0);
        (0..3).for_each(|_| assert_eq!(sees(game, &[one]), []));
        (one.rooted, one.active) = (false, true);
        one.matrix = car::moved(&one.matrix, [10.5, 0.0, 5.0], [0.0, 0.0, 0.0, 1.0]);
        told.push(sees(game, &[one]));
    }
    let [host, guest] = &mut games;
    assert_eq!(
        does(host, true, told.pop().unwrap()),
        [],
        "the host's counts"
    );
    assert_eq!(does(guest, false, told.pop().unwrap()).len(), 1);
    let ends = |game: &mut Broken| (0..5).flat_map(|_| sees(game, &[one])).collect::<Vec<_>>();
    assert!(matches!(ends(host)[..], [Event::Moved(_)]));
    assert_eq!(ends(guest), []);
}

#[test]
fn pieces_and_damage_are_told_once() {
    let (mut here, mut there) = (Broken::default(), Broken::default());
    let mut lamp = sign(1, 10.0);
    for game in [&mut here, &mut there] {
        (0..3).for_each(|_| assert_eq!(sees(game, &[lamp]), []));
    }
    lamp.worn = 0b1;
    let told = sees(&mut here, &[lamp]);
    assert!(matches!(told[..], [Event::Worn(Worn { parts: 1, .. })]));
    assert_eq!(does(&mut there, false, told), [Do::Wear(1, 1)]);
    assert_eq!(sees(&mut there, &[lamp]), [], "that is theirs");
    lamp.off = 0b110;
    let top = Loose {
        id: 5,
        off: 0b001,
        rooted: false,
        active: true,
        piece: true,
        ..lamp
    };
    let told = sees(&mut here, &[lamp, top]);
    let [Event::Broke(_), Event::Knocked(k)] = told[..] else {
        panic!("{told:?}")
    };
    assert_eq!(k.piece, Some(0b001));
    // Their piece comes a moment after the part was broken off.
    assert_eq!(does(&mut there, false, told), [Do::Break(1, 0b110)]);
    assert_eq!(sees(&mut there, &[lamp, top]), [], "that is theirs");
    let acts = does(&mut there, false, vec![]);
    assert!(matches!(acts[..], [Do::Knock(5, _)]), "{acts:?}");
    assert_eq!(sees(&mut here, &[lamp, top]), []);
}

#[test]
fn what_someone_holds_is_left_alone() {
    let (mut here, mut there) = (Broken::default(), Broken::default());
    let mut one = sign(1, 10.0);
    let sees = |game: &mut Broken, one: Loose| game.look(&[one], 0.1, |_| 0, |_| [0.0; 3]);
    for _ in 0..3 {
        assert_eq!(sees(&mut here, one), []);
        assert_eq!(sees(&mut there, one), []);
    }
    (one.rooted, one.active) = (false, true);
    one.matrix = car::moved(&one.matrix, [11.0, 0.0, 5.0], [0.0, 0.0, 0.0, 1.0]);
    assert_eq!(sees(&mut here, one), []);
    there.heard(Event::Worn(Worn {
        model: 7,
        place: [10.0, 0.0, 5.0],
        parts: 1,
    }));
    assert_eq!(there.wanted(false, |_| 0), []);
}

#[test]
fn a_car_that_cant_be_looked_at_is_not_damaged() {
    use one_world::fight::{Hurt, Looks};
    let mut looks = Looks::default();
    let now = Duration::ZERO;
    assert_eq!(looks.at(1, now, || None), Hurt::default());
    let hurt = Hurt {
        windows: 0b101,
        ..Hurt::default()
    };
    assert_eq!(looks.at(1, now, || Some(hurt)), hurt);
    assert_eq!(looks.at(1, now, || None), hurt, "as it was");
    assert_eq!(looks.last(1), Some(hurt));
}

#[test]
fn sign_hit_immediately_after_streaming_has_a_final_position() {
    let mut world = Broken::default();
    let mut s = sign(42, 10.);
    sees(&mut world, &[s]);
    s.active = true;
    s.rooted = false;
    s.matrix = car::moved(&s.matrix, [16., 0., 5.], [0., 0., 0., 1.]);
    assert!(matches!(sees(&mut world, &[s])[..], [Event::Knocked(_)]));
    let events: Vec<_> = (0..6).flat_map(|_| sees(&mut world, &[s])).collect();
    assert!(matches!(events[..],[Event::Moved(m)] if m.from[0]==10. && m.place[0]==16.));
}

#[test]
fn upright_sign_gets_fallback_if_local_physics_did_not_start() {
    let mut g = Broken::default();
    let s = sign(1, 10.);
    for _ in 0..3 {
        sees(&mut g, &[s]);
    }
    let from = car::place_of(&s.matrix);
    let impulse = Knocked {
        model: 7,
        from,
        place: from,
        turn: [0., 0., 0., 1.],
        push: [5., 0., 0.],
        spin: [0., 2., 0.],
        piece: None,
    };
    assert!(matches!(
        does(&mut g, false, vec![Event::Knocked(impulse)])[..],
        [Do::Knock(1, _)]
    ));
    let end = one_world::broken::Moved {
        model: 7,
        from,
        place: [15., 0., 5.],
        turn: [0., 0.707, 0., 0.707],
    };
    assert!(does(&mut g, false, vec![Event::Moved(end)]).is_empty());
    for _ in 0..4 {
        sees(&mut g, &[s]);
    }
    assert!(matches!(
        does(&mut g, false, vec![])[..],
        [Do::Move(1, _, _)]
    ));
}
