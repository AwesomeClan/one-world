use one_world::car::{self, Car, Lamps, MOST_WHEELS, Slip};
use one_world::crowd::{
    self, CarNews, Held, Moves, News, PersonNews, Raw, RawCar, Seen, SeenCar, Stage, Teller,
};
use one_world::fight::{Blast, Event, Hit, Hurt, MINE, Shot, YOURS};
use one_world::link::Link;
use one_world::playback::Playback;
use one_world::seal::{self, Key, Opened, Refused, Seal};
use one_world::setup;
use one_world::skeleton::{Piece, Source};
use one_world::wire::{self, Actor, Assembler, Clothes, Film, Packet, Player, Ride, Thing};
use one_world::world::{Act, Follow, Weather, World};
use one_world::{Order, clock_apart, read_order};
use std::net::UdpSocket;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Someone who walks in a circle of 5 metres at 1.8 metres a second.
fn walker(seconds: f64) -> Player {
    let round = seconds * 1.8 / 5.0;
    let mut dice = Dice(7);
    let bones = 560;
    let pose = (0..bones)
        .map(|i| {
            let swing = (seconds * 6.0 + f64::from(i)).sin() * 0.5;
            let mut b = [0.0f32; 12];
            b[0] = (swing / 2.0).sin() as f32;
            b[3] = (swing / 2.0).cos() as f32;
            for v in &mut b[4..7] {
                *v = (dice.roll() * 2.0 - 1.0) as f32;
            }
            b
        })
        .collect();
    Player {
        trailer: None,
        aim: None,
        marker: None,
        fitted: None,
        place: [
            (-1300.0 + 5.0 * round.cos()) as f32,
            (1500.0 + 5.0 * round.sin()) as f32,
            2.5,
        ],
        lean: None,
        health: 255,
        burning: false,
        heading: ((round + 3.0).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI) as f32,
        car: None,
        seat: None,
        character: 7,
        guise: 0x1234_5678_9ABC_DEF0,
        clock: 3600,
        body: Source {
            pose,
            slots: (0..bones as i16)
                .map(|i| if i % 9 == 4 { -1 } else { i })
                .collect(),
            base_bones: bones as usize,
            pieces: Vec::new(),
        },
        parts: None,
        clothes: Clothes::default(),
        things: Vec::new(),
        world: None,
        shot: None,
        dark: false,
        ride: None,
        slips: Vec::new(),
        motor: None,
    }
}

fn car(id: u32, place: [f32; 3], turn: [f32; 4]) -> Car {
    Car {
        id,
        model: 0x1234_5678_9ABC,
        place,
        turn: car::normal(turn).unwrap(),
        look: [0; 19],
        hurt: Hurt::default(),
        lamps: Lamps::default(),
    }
}

#[test]
fn everything_arrives_as_it_was() {
    let mut p = walker(1.0);
    let mut c = car(9, [1.0, 2.0, 3.0], [0.0, 0.0, 0.6, 0.8]);
    c.look = std::array::from_fn(|i| i as u32 * 77);
    c.lamps = Lamps {
        horn: true,
        radio: 0x4AEC_77DA,
        dirt: [15, 3],
        on: 1 << 63 | 5,
        siren: 5,
        engine: true,
        locks: 0,
        alarm: false,
    };
    c.hurt = Hurt {
        parts: [200, 3, 0],
        tyres: 0b10_0001,
        windows: 0b1000_0001,
        down: 0b0000_0100,
        wrecked: true,
        burning: false,
    };
    (p.lean, p.health) = (Some([0.6, 0.0, 0.0, 0.8]), 17);
    p.car = Some(c);
    // A long car: a wheel 14 metres behind the middle.
    let mut parts = p.body.clone();
    parts.pose[3][4] = -14.0;
    p.parts = Some(parts);
    p.clothes = Clothes {
        items: (0..255).map(|i| [i, i * 3]).collect(),
        marks: (1..65).map(|i| [i, 2, 3]).collect(),
    };
    p.things = (1..=24)
        .map(|id| Thing {
            id,
            model: 0x1234_5678_9ABC,
            place: [id as f32, 2.0, 3.0],
            turn: [0.0, 0.0, 0.0, 1.0],
            tint: 9,
            carry: 0x55AC_3519,
            turns: 3,
            yours: true,
            away: false,
            gun: None,
            arm: None,
            lit: false,
            on: None,
        })
        .collect();
    p.slips = (0..4).map(slip).collect();
    p.ride = Some(Ride {
        train: 0x4_0060,
        carriage: 3,
        place: [1.0, -9.5, 0.5],
        turn: [0.0, 0.0, 0.0, 1.0],
    });
    p.world = Some(World {
        weather: Some(weather(0.25)),
        pace: 0.5,
        goal: vec![b'x'; 511],
        stars: 6,
        sky: Default::default(),
    });
    let bytes = wire::pack(&p);
    println!("the most there is: {} bytes", bytes.len());
    assert!(bytes.len() <= wire::MOST_PARTS * wire::PART);
    let got = wire::unpack(&bytes).unwrap();
    // In a scene there is the friend's pose in place of the car's parts.
    let mut scene = p.clone();
    scene.shot = Some(shot(1.0, 0.2));
    let bytes = wire::pack(&scene);
    assert!(bytes.len() <= wire::MOST_PARTS * wire::PART);
    let seen = wire::unpack(&bytes).unwrap();
    assert!(seen.parts.is_none());
    let (seen, was) = (seen.shot.unwrap(), scene.shot.unwrap());
    assert_eq!(
        (seen.place, seen.turn, seen.wide),
        (was.place, was.turn, was.wide)
    );
    let (seen, was) = (seen.you.unwrap(), was.you.unwrap());
    assert_eq!((seen.place, seen.heading), (was.place, was.heading));
    assert!(seen.lean.is_none() && seen.body.base_bones == was.body.base_bones);
    let bad = |change: &dyn Fn(&mut Film)| {
        let mut p = p.clone();
        let mut film = shot(1.0, 0.2);
        change(&mut film);
        p.shot = Some(film);
        wire::unpack(&wire::pack(&p)).is_none()
    };
    assert!(bad(&|s| s.wide = 0.0) && bad(&|s| s.turn[1] = f32::NAN));
    assert_eq!((got.car, &got.clothes), (p.car, &p.clothes));
    assert_eq!((&got.things, &got.world), (&p.things, &p.world));
    let lean = got.lean.unwrap();
    assert!((lean[0] - 0.6).abs() < 1e-3 && (lean[3] - 0.8).abs() < 1e-3);
    assert_eq!(got.health, 17);
    let far = got.parts.unwrap().pose[got.body.slots[3] as usize][4];
    assert!((far + 14.0).abs() < 0.001, "{far}");
    // Cut off anywhere it is no player.
    for end in 0..bytes.len() {
        assert!(wire::unpack(&bytes[..end]).is_none(), "{end}");
    }
    p.things[0].turn = [0.0; 4];
    assert!(wire::unpack(&wire::pack(&p)).is_none());
}

fn weather(part: f32) -> Weather {
    Weather {
        from: 11,
        to: 22,
        part,
    }
}

#[test]
fn a_broken_world_is_refused() {
    let with = |change: &dyn Fn(&mut World)| {
        let mut world = World {
            weather: Some(weather(0.5)),
            ..World::default()
        };
        change(&mut world);
        let mut p = walker(1.0);
        p.world = Some(world);
        wire::unpack(&wire::pack(&p)).is_some()
    };
    assert!(with(&|_| {}));
    assert!(!with(&|w| w.pace = -0.1));
    assert!(!with(&|w| w.pace = f32::NAN));
    assert!(!with(&|w| w.stars = 7));
    assert!(!with(&|w| w.weather = Some(weather(1.5))));
    assert!(!with(&|w| w.goal = b"go\0there".to_vec()));
}

/// The guest's world becomes the host's, stays so, and is given back.
#[test]
fn the_world_follows_the_host() {
    let mut follow = Follow::default();
    let own = Weather {
        from: 5,
        to: 5,
        part: 0.0,
    };
    let mut here = World {
        weather: Some(own),
        ..World::default()
    };
    let mut run = |host: Option<&World>, here: &mut World| {
        let acts = follow.step(host, here);
        for act in &acts {
            match act {
                Act::Weather(w) => here.weather = Some(*w),
                Act::Pace(p) => here.pace = *p,
                Act::Goal(g) => here.goal = g.clone(),
                Act::NoGoal => here.goal.clear(),
                Act::FreeWeather => {}
                Act::Stars(s) => here.stars = *s,
                Act::Sky(_) => {}
            }
        }
        (acts.len(), follow.is_idle())
    };
    assert_eq!(run(None, &mut here), (0, true));
    let mut host = World {
        weather: Some(weather(0.3)),
        pace: 0.4,
        goal: b"Get in the car".to_vec(),
        stars: 3,
        sky: Default::default(),
    };
    assert_eq!(run(Some(&host), &mut here), (4, false));
    assert_eq!(here, host);
    assert_eq!(run(Some(&host), &mut here), (0, false), "once is enough");
    // The guest's own story wants something else.
    (here.weather, here.pace) = (Some(own), 1.0);
    assert_eq!(run(Some(&host), &mut here), (2, false));
    assert_eq!(here, host);
    host.weather = Some(weather(0.305));
    assert_eq!(run(Some(&host), &mut here).0, 0, "not for every drop");
    host.weather = Some(weather(0.4));
    host.goal.clear();
    assert_eq!(run(Some(&host), &mut here).0, 2);
    assert_eq!(here, host);
    // The police go on and on, but the game is asked once a second.
    here.stars = 1;
    assert_eq!(run(Some(&host), &mut here).0, 0, "asked just now");
    host.stars = 2;
    assert_eq!(run(Some(&host), &mut here).0, 1);
    // Nobody to follow any more: normal speed, its own weather, no police.
    assert_eq!(run(None, &mut here), (3, true));
    assert_eq!((here.pace, here.stars), (1.0, 0));
    assert_eq!(run(None, &mut here), (0, true));
    // Not into a game that has no weather yet.
    here.weather = None;
    (host.pace, host.stars) = (1.0, 0);
    assert_eq!(run(Some(&host), &mut here), (0, true));
}

fn shot(x: f32, turn: f32) -> Film {
    let actor = walker(0.0);
    Film {
        place: [x, 0.0, 2.0],
        turn: [0.0, 0.0, turn],
        wide: 50.0,
        you: Some(Actor {
            place: [x + 5.0, 0.0, 1.0],
            heading: 3.1,
            lean: None,
            body: actor.body,
        }),
        plays: Some((7, x)),
    }
}

/// The camera of a scene glides, and jumps where it is cut.
#[test]
fn a_scene_is_seen_smoothly() {
    let at = |x: f32, turn: f32| {
        let mut p = Playback::default();
        for i in 0..60u64 {
            let mut player = walker(0.0);
            // The other end of the circle comes in the middle of a move.
            let first = shot(0.0, 3.1);
            player.shot = Some(if i < 58 { first } else { shot(x, turn) });
            p.add(i * 33_333, i * 33_333, i as u32, player);
        }
        let mut seen = Vec::new();
        for ms in 1700..2050u64 {
            seen.extend(p.at(ms * 1000).and_then(|p| p.shot));
        }
        seen
    };
    use std::f32::consts::TAU;
    let glides = at(0.5, 3.2 - TAU);
    let between = |s: &&Film| s.place[0] > 0.1 && s.place[0] < 0.4;
    let middle: Vec<&Film> = glides.iter().filter(between).collect();
    assert!(!middle.is_empty());
    for shot in middle {
        assert!((3.1..3.21).contains(&shot.turn[2]), "{:?}", shot.turn);
        let you = shot.you.as_ref().unwrap();
        assert!((you.place[0] - 5.0 - shot.place[0]).abs() < 1e-3);
    }
    for (x, turn) in [(4.0, 3.1), (0.5, 1.0)] {
        let cut = at(x, turn);
        let whole = |s: &Film| [0.0, x].contains(&s.place[0]) && [3.1, turn].contains(&s.turn[2]);
        assert!(cut.iter().all(whole), "a cut");
    }
}

/// A bottle in the hand of someone who walks stays there between two moments.
#[test]
fn things_go_along() {
    let with = |t: f64| {
        let mut p = walker(t);
        let [x, y, z] = p.place;
        p.things = vec![Thing {
            id: 4,
            model: 1,
            place: [x + 0.4, y, z + 1.0],
            turn: [0.0, 0.0, 0.0, 1.0],
            tint: 9,
            carry: 0x55AC_3519,
            turns: 3,
            yours: true,
            away: false,
            gun: None,
            arm: None,
            lit: false,
            on: None,
        }];
        p
    };
    let mut p = Playback::default();
    for i in 0..60u64 {
        p.add(i * 33_333, i * 33_333, i as u32, with(i as f64 / 30.0));
        let Some(shown) = p.at(i * 33_333 + 11_000) else {
            continue;
        };
        let (thing, body) = (shown.things[0].place, shown.place);
        assert!((thing[0] - body[0] - 0.4).abs() < 0.001);
        assert!((thing[1] - body[1]).abs() < 0.001);
    }
}

fn apart(a: &Player, b: &Player) -> f32 {
    (0..3)
        .map(|i| (a.place[i] - b.place[i]).powi(2))
        .sum::<f32>()
        .sqrt()
}

/// Largest difference of any bone's turn or position.
fn pose_apart(a: &Player, b: &Player) -> f32 {
    let bone = |p: &Player, i: usize| {
        usize::try_from(p.body.slots[i])
            .ok()
            .map(|s| p.body.pose[s])
    };
    (0..a.body.base_bones)
        .map(|i| match (bone(a, i), bone(b, i)) {
            (Some(x), Some(y)) => {
                let same = (0..4).map(|n| x[n] * y[n]).sum::<f32>().signum();
                (0..7)
                    .map(|n| {
                        if n < 4 {
                            x[n] * same - y[n]
                        } else {
                            x[n] - y[n]
                        }
                    })
                    .fold(0.0f32, |m, d| m.max(d.abs()))
            }
            (None, None) => 0.0,
            _ => f32::INFINITY,
        })
        .fold(0.0, f32::max)
}

fn slip(wheel: i16) -> Slip {
    Slip {
        wheel,
        spin: -87.5,
        moves: [0.5, -1.5, 0.0],
        tread: [3.0, 28.0, 0.25],
        now: [0.5, 6.0],
        best: [0.0, 1.0],
        worst: [0.0, 3.0],
        ground: [4 << 32 | 7, 1 << 50 | 9],
    }
}

#[test]
fn wheels_that_slip_arrive() {
    let mut p = walker(1.0);
    p.slips = (0..20).map(slip).collect();
    let bytes = wire::pack(&p);
    let back = wire::unpack(&bytes).unwrap().slips;
    assert_eq!(back, p.slips[..MOST_WHEELS]);
    p.slips = vec![Slip {
        spin: f32::NAN,
        ..slip(0)
    }];
    assert!(wire::unpack(&wire::pack(&p)).is_none());
    // As the game has it: up to 1 the tyre holds, beyond it lets go.
    let loose = |now: f32, worst: f32| {
        let (now, best, worst) = ([0.0, now], [0.0, 2.0], [0.0, worst]);
        Slip {
            now,
            best,
            worst,
            ..slip(0)
        }
        .loose()
    };
    assert_eq!([loose(1.0, 4.0), loose(2.0, 4.0)], [0.5, 1.0]);
    assert_eq!([loose(4.0, 4.0), loose(4.0, 0.0)], [2.5, 0.0]);
    assert_eq!(Slip::default().loose(), 0.0);
}

#[test]
fn a_player_survives_the_trip() {
    let mut p = walker(3.0);
    p.car = Some(car(9, [-1300.0, 1500.0, 2.0], [0.0, 0.0, 0.6, 0.8]));
    p.seat = Some((9, 3));
    // The last forty are those of a shirt and hair.
    p.body.base_bones -= 40;
    let piece = |kind, bones| Piece { kind, bones };
    p.body.pieces = vec![piece(0xABCD_1234, 25), piece(7, 0), piece(0xFFFF_FFFF, 15)];
    let bytes = wire::pack(&p);
    let got = wire::unpack(&bytes).unwrap();
    assert_eq!(
        (got.body.base_bones, got.body.slots.len(), &got.body.pieces),
        (p.body.base_bones, p.body.slots.len(), &p.body.pieces)
    );
    assert_eq!(
        (got.place, got.heading, got.car, got.seat),
        (p.place, p.heading, p.car, p.seat)
    );
    assert!(pose_apart(&got, &p) < 0.00011, "{}", pose_apart(&got, &p));
    println!(
        "{} bytes a moment, {} packets",
        bytes.len(),
        bytes.len().div_ceil(wire::PART)
    );

    // In any order, some twice.
    let mut parts = Assembler::default();
    let list: Vec<&[u8]> = bytes.chunks(wire::PART).collect();
    for (i, data) in list.iter().enumerate().skip(1).rev().chain([(1, &list[1])]) {
        assert!(parts.add(5, 77, i as u8, list.len() as u8, data).is_none());
    }
    assert_eq!(
        parts.add(5, 77, 0, list.len() as u8, list[0]),
        Some((77, bytes.clone()))
    );

    // Bones no body has are still only numbers.
    p.body.pose[3] = [f32::NAN; 12];
    p.body.pose[5] = [1e30; 12];
    let got = wire::unpack(&wire::pack(&p)).unwrap();
    assert!(got.body.pose.iter().flatten().all(|v| v.is_finite()));
}

#[test]
fn broken_packets_are_refused() {
    let part = Packet::Part {
        street: false,
        number: 1,
        sent: 2,
        index: 0,
        count: 3,
        data: &[1, 2, 3],
    };
    let whole = wire::write(&part);
    assert_eq!(wire::read(&whole), Some(part));
    for len in 0..16 {
        assert_eq!(wire::read(&whole[..len]), None);
    }

    let good = wire::pack(&walker(1.0));
    let mut dice = Dice(99);
    let mut taken = 0;
    for _ in 0..200_000 {
        // A small player is broken in more interesting places than a big one.
        let mut bytes = if dice.roll() < 0.02 {
            good.clone()
        } else {
            good[..90].to_vec()
        };
        if bytes.len() == 90 {
            bytes[25] = 4 + (dice.roll() * 3.0) as u8;
            bytes[26] = 0;
        }
        for _ in 0..1 + (dice.roll() * 6.0) as usize {
            let at = (dice.roll() * bytes.len() as f64) as usize;
            bytes[at] = (dice.roll() * 256.0) as u8;
        }
        bytes.truncate((dice.roll() * 2.0 * bytes.len() as f64) as usize);
        let _ = wire::read(&bytes);
        if let Some(p) = wire::unpack(&bytes) {
            taken += 1;
            let numbers = p
                .place
                .iter()
                .chain([&p.heading])
                .chain(p.body.pose.iter().flatten());
            assert!(
                numbers
                    .into_iter()
                    .all(|v| v.is_finite() && v.abs() <= 30_000.0)
            );
            assert!(
                p.body
                    .slots
                    .iter()
                    .all(|s| (*s as isize) < p.body.pose.len() as isize)
            );
            assert!((1..=p.body.slots.len()).contains(&p.body.base_bones));
        }
    }
    println!("{taken} of 200000 broken players were still sane");
}

/// Plays a walk through a connection and returns the largest error in metres,
/// the largest and smallest step per frame and the delay behind the fastest packet.
fn play(delay: f64, jitter: f64, loss: f64, drift: f64) -> (f32, f32, f32, f64) {
    let mut dice = Dice(4242);
    let mut arriving: Vec<(f64, f64, u32)> = Vec::new();
    // Their clock starts elsewhere and runs a little fast.
    let theirs = |t: f64| 500.0 + t * (1.0 + drift);
    let mut t = 0.0;
    let mut number = 0;
    while t < 40.0 {
        // Seven packets make one moment.
        if (0..7).all(|_| dice.roll() >= loss) {
            let late = (0..7).map(|_| dice.roll() * jitter).fold(0.0, f64::max);
            arriving.push((t + (delay + late) / 1000.0, t, number));
        }
        number += 1;
        t += 0.028 + dice.roll() * 0.012;
    }
    arriving.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut arriving = arriving.into_iter().peekable();
    let mut p = Playback::default();
    let (mut error, mut most, mut least) = (0.0f32, 0.0f32, f32::INFINITY);
    let mut last: Option<Player> = None;
    let mut now = 0.0;
    while now < 39.0 {
        while let Some((_, sent, number)) = arriving.next_if(|a| a.0 <= now) {
            p.add(
                (now * 1e6) as u64,
                (theirs(sent) * 1e6) as u64,
                number,
                walker(sent),
            );
        }
        if let Some(shown) = p.at((now * 1e6) as u64) {
            // Where on the real way is that? The speed is known, so search nearby.
            if now > 5.0 {
                let near = (0..4000)
                    .map(|i| now - 0.5 + f64::from(i) * 0.000_125)
                    .map(|t| apart_place(t, &shown))
                    .fold(f32::INFINITY, f32::min);
                error = error.max(near);
                if let Some(last) = &last {
                    let step = apart(last, &shown);
                    (most, least) = (most.max(step), least.min(step));
                }
            }
            last = Some(shown);
        }
        now += 1.0 / 60.0;
    }
    (error, most, least, p.delay())
}

fn apart_place(t: f64, p: &Player) -> f32 {
    let round = t * 1.8 / 5.0;
    let (x, y) = (-1300.0 + 5.0 * round.cos(), 1500.0 + 5.0 * round.sin());
    (x - f64::from(p.place[0])).hypot(y - f64::from(p.place[1])) as f32
}

#[test]
fn walks_smoothly_over_a_bad_connection() {
    // Delay, jitter and share lost per packet, the clock's drift; then the
    // error allowed and how much a step of 30 mm may grow or shrink, in mm.
    let cases = [
        ("good", 15.0, 3.0, 0.0, 0.0, 5.0, 10.0),
        ("between homes", 60.0, 20.0, 0.01, 0.0001, 20.0, 20.0),
        ("bad", 90.0, 60.0, 0.03, -0.0001, 60.0, 90.0),
    ];
    for (name, delay, jitter, loss, drift, error_mm, change_mm) in cases {
        let (error, most, least, late) = play(delay, jitter, loss, drift);
        println!(
            "{name}: off the way {:.1} mm, steps {:.1} to {:.1} mm, shown {late:.0} ms after arrival",
            error * 1000.0,
            least * 1000.0,
            most * 1000.0
        );
        assert!(error * 1000.0 < error_mm, "{name}");
        assert!(most * 1000.0 < 30.0 + change_mm, "{name}");
    }
}

#[test]
fn jumps_and_silence() {
    let mut p = Playback::default();
    assert!(p.at(0).is_none());
    let mut far = walker(0.0);
    far.place[0] += 500.0;
    for i in 0..20u64 {
        let who = if i < 10 { walker(0.0) } else { far.clone() };
        p.add(i * 33_000, i * 33_000, i as u32, who);
        if let Some(shown) = p.at(i * 33_000) {
            // Either place, never on the way between them.
            assert!(apart(&shown, &walker(0.0)) < 1.0 || apart(&shown, &far) < 1.0);
        }
    }
    // Their game hangs: they stand where they are, in the pose they had.
    let still = p.at(1_200_000).unwrap();
    let later = p.at(4_500_000).expect("a hang is not the end");
    assert!(apart(&still, &later) < 0.01);
    assert_eq!(still.body.pose, later.body.pose);
    assert!(p.at(6_500_000).is_none(), "gone after five seconds");
    p.add(9_000_000, 9_000_000, 20, walker(0.0));
    assert!(p.at(9_010_000).is_some(), "and back");
}

fn socket() -> UdpSocket {
    UdpSocket::bind("127.0.0.1:0").unwrap()
}

const KEY: [u8; 32] = [42; 32];

fn hex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap())
        .collect()
}

#[test]
fn the_ciphers_are_the_standard_ones() {
    // RFC 4231, case 2, and case 14 of the GCM specification.
    let mac = seal::hmac(b"Jefe", b"what do ya want for nothing?").unwrap();
    let right = "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843";
    assert_eq!(mac.to_vec(), hex(right));
    let key = Key::new(&[0; 32]).unwrap();
    let (locked, tag) = key.lock(&[0; 12], &[], &[0; 16]).unwrap();
    assert_eq!(locked, hex("cea7403d4d606b6e074ec5d3baf39d18"));
    assert_eq!(tag.to_vec(), hex("d0d1c8a799996bf0265b98b5d48ab919"));
    assert_eq!(key.unlock(&[0; 12], &[], &locked, &tag).unwrap(), [0; 16]);
}

/// Both know each other after three greetings.
fn meet(a: &mut Seal, b: &mut Seal) {
    let first = a.greet().unwrap();
    assert_eq!(
        b.open(&first),
        Ok(Opened::Greeting {
            new: false,
            answer: true
        })
    );
    let second = b.greet().unwrap();
    assert_eq!(
        a.open(&second),
        Ok(Opened::Greeting {
            new: true,
            answer: true
        })
    );
    let third = a.greet().unwrap();
    assert_eq!(
        b.open(&third),
        Ok(Opened::Greeting {
            new: true,
            answer: true
        })
    );
    let fourth = b.greet().unwrap();
    assert_eq!(
        a.open(&fourth),
        Ok(Opened::Greeting {
            new: false,
            answer: false
        })
    );
}

#[test]
fn only_the_friend_gets_in() {
    let (mut a, mut b) = (Seal::new(KEY).unwrap(), Seal::new(KEY).unwrap());
    assert!(a.seal(b"early").is_none());
    let recorded = b.greet().unwrap();
    meet(&mut a, &mut b);
    let one = a.seal(b"one").unwrap();
    let two = a.seal(b"two").unwrap();
    assert!(!one.windows(3).any(|w| w == b"one"), "readable on the way");
    // Late is fine, twice is not, nor is back to the sender.
    assert_eq!(b.open(&two), Ok(Opened::Data(b"two".to_vec())));
    assert_eq!(b.open(&one), Ok(Opened::Data(b"one".to_vec())));
    assert_eq!(b.open(&one), Err(Refused::Locked));
    assert_eq!(a.open(&two), Err(Refused::Locked));
    // Any changed bit, any missing end.
    let three = a.seal(b"three").unwrap();
    for bit in 5 * 8..three.len() * 8 {
        let mut bad = three.clone();
        bad[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(b.open(&bad), Err(Refused::Locked), "bit {bit}");
    }
    for len in 5..three.len() {
        assert_eq!(b.open(&three[..len]), Err(Refused::Locked));
    }
    assert_eq!(b.open(&three), Ok(Opened::Data(b"three".to_vec())));
    let mut other = three.clone();
    other[4] += 1;
    let version = other[4];
    assert_eq!(b.open(&other), Err(Refused::OtherVersion(version)));
    assert_eq!(b.open(b"GET / HTTP/1.1"), Err(Refused::NotOurs));

    // Another key.
    let mut stranger = Seal::new([43; 32]).unwrap();
    assert_eq!(a.open(&stranger.greet().unwrap()), Err(Refused::Locked));

    // The friend starts again; what was recorded before opens nothing.
    let last = b.greet().unwrap();
    let old_data = b.seal(b"old").unwrap();
    let mut again = Seal::new(KEY).unwrap();
    a.open(&again.greet().unwrap()).unwrap();
    again.open(&a.greet().unwrap()).unwrap();
    assert_eq!(
        a.open(&again.greet().unwrap()),
        Ok(Opened::Greeting {
            new: true,
            answer: true
        })
    );
    for old in [&last, &recorded, &old_data] {
        assert_eq!(a.open(old), Err(Refused::Locked));
    }
    let hello = again.seal(b"back").unwrap();
    assert_eq!(a.open(&hello), Ok(Opened::Data(b"back".to_vec())));
}

/// Sends for a while and returns what the other side shows last.
fn talk(from: &Link, to: &Link, place: f32) -> Option<Player> {
    let mut who = walker(0.0);
    who.place[2] = place;
    let mut seen = None;
    for _ in 0..60 {
        from.send(who.clone());
        std::thread::sleep(Duration::from_millis(16));
        seen = to.friend();
    }
    seen
}

fn wait_for(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(start.elapsed() < Duration::from_secs(6), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn two_ends_talk() {
    let (a, b) = (socket(), socket());
    let (at_a, at_b) = (a.local_addr().unwrap(), b.local_addr().unwrap());
    // The host does not know where the guest is.
    let a = Link::start(a, None, KEY, 1, true).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    let first = Link::start(b.try_clone().unwrap(), Some(at_a), KEY, 2, false).unwrap();
    wait_for("connected", || a.connected() && first.connected());
    assert_eq!(talk(&a, &first, 11.0).unwrap().place[2], 11.0);
    assert_eq!(talk(&first, &a, 22.0).unwrap().place[2], 22.0);
    wait_for("ping", || a.counts().round_trip.load(Ordering::Relaxed) > 0);
    assert_eq!(a.counts().other_game.load(Ordering::Relaxed), 2);
    assert!(first.counts().other_host.load(Ordering::Relaxed));
    assert!(!a.counts().other_host.load(Ordering::Relaxed));

    // Another key is not listened to, and changes nothing.
    let stranger = Link::start(socket(), Some(at_a), [1; 32], 9, false).unwrap();
    wait_for("refused", || a.counts().refused.load(Ordering::Relaxed) > 0);
    assert!(!stranger.connected() && a.connected());
    assert_eq!(a.counts().other_game.load(Ordering::Relaxed), 2);

    // The guest comes back on another port, as after a restart.
    let second = Link::start(socket(), Some(at_a), KEY, 3, false).unwrap();
    wait_for("back", || {
        a.counts().other_game.load(Ordering::Relaxed) == 3
    });
    assert_eq!(talk(&second, &a, 33.0).unwrap().place[2], 33.0);
    let _ = at_b;
}

/// A bad line between two homes: late, mixed up, doubled and lost packets.
fn bad_line(to: std::net::SocketAddr) -> std::net::SocketAddr {
    let (front, back) = (socket(), socket());
    let at = front.local_addr().unwrap();
    let guest = std::sync::Arc::new(std::sync::Mutex::new(None));
    for (from, out, inwards) in [
        (front.try_clone().unwrap(), back.try_clone().unwrap(), true),
        (back, front, false),
    ] {
        let guest = guest.clone();
        std::thread::spawn(move || {
            let mut dice = Dice(if inwards { 5 } else { 6 });
            let mut buffer = [0u8; 2048];
            loop {
                let Ok((len, who)) = from.recv_from(&mut buffer) else {
                    continue;
                };
                if inwards {
                    *guest.lock().unwrap() = Some(who);
                }
                let Some(target) = (if inwards {
                    Some(to)
                } else {
                    *guest.lock().unwrap()
                }) else {
                    continue;
                };
                if dice.roll() < 0.02 {
                    continue;
                }
                let times = if dice.roll() < 0.05 { 2 } else { 1 };
                for _ in 0..times {
                    let (out, bytes) = (out.try_clone().unwrap(), buffer[..len].to_vec());
                    let late = Duration::from_secs_f64(0.05 + dice.roll() * 0.03);
                    std::thread::spawn(move || {
                        std::thread::sleep(late);
                        let _ = out.send_to(&bytes, target);
                    });
                }
            }
        });
    }
    at
}

#[test]
fn a_walk_over_a_bad_line() {
    let host = socket();
    let line = bad_line(host.local_addr().unwrap());
    let a = Link::start(host, None, KEY, 1, true).unwrap();
    let b = Link::start(socket(), Some(line), KEY, 1, false).unwrap();
    wait_for("connected", || a.connected() && b.connected());
    let start = Instant::now();
    let (mut most, mut frames) = (0.0f32, 0);
    let mut last: Option<Player> = None;
    while start.elapsed() < Duration::from_secs(6) {
        let t = start.elapsed().as_secs_f64();
        b.send(walker(t));
        a.send(walker(t));
        std::thread::sleep(Duration::from_millis(16));
        let Some(shown) = a.friend() else { continue };
        if t > 2.0 {
            frames += 1;
            most = most.max(last.map_or(0.0, |l| apart(&l, &shown)));
        }
        last = Some(shown);
    }
    println!(
        "largest step {:.0} mm where about 30 is right, {frames} frames",
        most * 1000.0
    );
    assert!(frames > 100 && most < 0.2);
    assert_eq!(a.counts().round_trip.load(Ordering::Relaxed) / 100_000, 1);
}

#[test]
fn the_link_file() {
    let key = "0123456789abcdefABCDEF00112233445566778899aabbccddeeff0011223344";
    let s = setup::read(&format!(
        "\u{feff}# x\r\nrole host\r\nkey {key}\r\nfriend\r\n"
    ))
    .unwrap();
    assert!(s.host && s.friend.is_none() && s.port == setup::PORT);
    assert_eq!(s.key[..3], [0x01, 0x23, 0x45]);
    let s = setup::read(&format!(
        "role guest\nkey {key}\nport 5000\nfriend 10.0.0.1:77"
    ))
    .unwrap();
    assert!(!s.host && s.port == 5000);
    assert_eq!(
        setup::find(&s.friend.unwrap()),
        Some("10.0.0.1:77".parse().unwrap())
    );
    assert_eq!(
        setup::find("10.0.0.1"),
        Some("10.0.0.1:47650".parse().unwrap())
    );
    assert_eq!(setup::find("::1"), Some("[::1]:47650".parse().unwrap()));
    for bad in ["", "role host", "role boss", "key 12", "port 0", "what 1"] {
        let e = setup::read(bad).err().unwrap();
        assert!(!e.contains("0123"));
    }
    let short = format!("role host\nkey {}", &key[..63]);
    assert!(!setup::read(&short).err().unwrap().contains("0123"));
}

#[test]
fn orders() {
    assert_eq!(read_order("on"), Some(Order::On(true)));
    assert_eq!(read_order("friend"), Some(Order::Friend));
    assert_eq!(
        read_order(" go -347.4 1571.7 2.5"),
        Some(Order::Go([-347.4, 1571.7, 2.5]))
    );
    for bad in ["", "on on", "time 24", "go 1 2", "go NaN 1 1", "friend 1"] {
        assert_eq!(read_order(bad), None, "{bad}");
    }
    assert_eq!(clock_apart(10, 86_390), 20);
    assert_eq!(clock_apart(3600, 0), 3600);
}

#[test]
fn costs_little() {
    let mut p = Playback::default();
    let (a, b) = (walker(0.0), walker(0.033));
    let start = Instant::now();
    for i in 0..1000u64 {
        p.add(
            i * 33_000,
            i * 33_000,
            i as u32,
            if i % 2 == 0 { a.clone() } else { b.clone() },
        );
        std::hint::black_box(p.at(i * 33_000 + 7_000));
    }
    let show = start.elapsed() / 1000;
    let start = Instant::now();
    for _ in 0..1000 {
        std::hint::black_box(wire::unpack(&wire::pack(&a)));
    }
    let network = start.elapsed() / 1000;
    println!("a frame: {show:?} to show, {network:?} on the network threads");
    assert!(show + network < Duration::from_millis(1));
}

#[test]
fn cars_are_checked_on_arrival() {
    let mut p = walker(1.0);
    let good = car(9, [1.0, 2.0, 3.0], [0.0, 0.0, 0.6, 0.8]);
    let sane = |p: &Player| wire::unpack(&wire::pack(p)).is_some();
    p.car = Some(good);
    assert!(sane(&p));
    for bad in [
        Car { id: 0, ..good },
        Car { model: 0, ..good },
        Car {
            turn: [0.0; 4],
            ..good
        },
        Car {
            place: [f32::NAN, 0.0, 0.0],
            ..good
        },
        Car {
            place: [1e9, 0.0, 0.0],
            ..good
        },
    ] {
        p.car = Some(bad);
        assert!(!sane(&p), "{bad:?}");
    }
    p.car = None;
    for seat in [(9, -2), (9, 32), (0, 0)] {
        p.seat = Some(seat);
        assert!(!sane(&p), "{seat:?}");
    }
}

/// 60 metres a second round a wide bend, with one moment in ten lost.
#[test]
fn a_fast_car_drives_smoothly() {
    let driver = |t: f64| {
        let round = t * 60.0 / 200.0;
        let place = [
            (200.0 * round.cos()) as f32,
            (200.0 * round.sin()) as f32,
            5.0,
        ];
        let half = round / 2.0;
        let mut p = walker(0.0);
        p.place = place;
        p.car = Some(car(
            9,
            place,
            [0.0, 0.0, half.sin() as f32, half.cos() as f32],
        ));
        p.seat = Some((9, -1));
        p
    };
    let mut dice = Dice(77);
    let mut p = Playback::default();
    let mut last: Option<Player> = None;
    let (mut most, mut least, mut off) = (0.0f32, f32::INFINITY, 0.0f32);
    let mut sent = 0.0;
    let mut number = 0;
    for frame in 0..1200 {
        let now = f64::from(frame) / 60.0;
        while sent <= now {
            if dice.roll() > 0.1 {
                p.add(
                    (now * 1e6) as u64,
                    (sent * 1e6) as u64,
                    number,
                    driver(sent),
                );
            }
            number += 1;
            sent += 1.0 / 30.0;
        }
        let Some(shown) = p.at((now * 1e6) as u64) else {
            continue;
        };
        let c = shown.car.unwrap();
        // The bend is 200 metres wide everywhere, and the nose follows it.
        if now > 3.0 {
            off = off.max((c.place[0].hypot(c.place[1]) - 200.0).abs());
            let turned = 2.0 * c.turn[2].atan2(c.turn[3]);
            let along = c.place[1].atan2(c.place[0]);
            let wrong = (turned - along).sin().abs();
            assert!(wrong < 0.02, "{wrong}");
            let l = last.as_ref().unwrap().car.unwrap().place;
            let step = (c.place[0] - l[0]).hypot(c.place[1] - l[1]);
            (most, least) = (most.max(step), least.min(step));
        }
        last = Some(shown);
    }
    println!("off the road {off:.2} m, steps {least:.2} to {most:.2} m, 1.00 is right");
    assert!(off < 0.3 && most < 1.3 && least > 0.7);
}

/// The parents of the walker's bones: a chain with branches.
fn parents() -> Vec<i16> {
    (0..560)
        .map(|i| if i == 0 { -1 } else { (i - 1) / 2 })
        .collect()
}

const GUN: Held = Held {
    model: 0x77,
    place: [0.3, 0.4, 1.1],
    turn: [0.0, 0.0, 0.0, 1.0],
};

/// A car whose wheels turn, near enough to be seen.
fn rolls(car: Car, seconds: f64, away: f32) -> RawCar {
    let mut body = walker(0.0).body;
    body.base_bones = 60;
    body.slots.truncate(60);
    for wheel in [40, 42, 44, 46] {
        let half = seconds as f32 * 30.0;
        body.pose[wheel][..4].copy_from_slice(&[half.sin(), 0.0, 0.0, half.cos()]);
    }
    let parents = parents()[..60].to_vec();
    let parts = (away <= 60.0).then_some((body, parents));
    RawCar {
        car,
        away,
        motor: None,
        parts,
    }
}

fn passer(id: u32, seconds: f64, away: f32) -> Raw {
    let who = walker(seconds);
    Raw {
        seen: Seen {
            id: 0x6_0000 | id,
            place: [who.place[0] + away, who.place[1], who.place[2]],
            heading: who.heading,
            lean: (id == 3).then_some([0.6, 0.0, 0.0, 0.8]),
            dead: id == 3,
            seat: id.is_multiple_of(5).then_some((0x4_0001, 0)),
            model: 0xABCD,
            clothes: Clothes {
                items: (0..30).map(|i| [i, id]).collect(),
                marks: vec![[1, 2, 3]; 4],
            },
            held: (id == 2).then_some(GUN),
            holds: Vec::new(),
            burning: id == 4,
            carried: false,
            with: Default::default(),
            joints: Vec::new(),
            reach: Vec::new(),
            away,
        },
        body: who.body,
        parents: parents(),
    }
}

fn street_at(teller: &mut Teller, people: u32, cars: u32, seconds: f64) -> Vec<u8> {
    let cars = (0..cars).map(|i| {
        let mut car = car(
            0x4_0000 | i,
            [i as f32 * 3.0, seconds as f32 * 20.0, 1.0],
            [0.0, 0.0, 0.1, 1.0],
        );
        car.hurt.burning = i == 3;
        car.lamps.on = i as u64;
        // A few of them are near, the others only stand for themselves.
        SeenCar::from(rolls(car, seconds, 10.0 + i as f32 * 20.0))
    });
    let people = (0..people).map(|i| passer(i, seconds, 2.0 + i as f32 * 2.0));
    crowd::pack(&teller.tell(cars.collect(), people.map(Seen::from).collect()))
}

#[test]
fn a_street_over_a_bad_line() {
    let (mut teller, mut stage, mut dice) = (Teller::default(), Stage::default(), Dice(99));
    let (mut most, mut sum) = (0, 0);
    let messages = 200u64;
    for n in 0..messages {
        let seconds = n as f64 * 0.055;
        // They stand still at the end: everything settles.
        let bytes = street_at(&mut teller, 40, 40, seconds.min(5.5));
        most = most.max(bytes.len());
        sum += bytes.len();
        assert!(
            bytes.len() <= wire::MOST_PARTS * wire::PART,
            "{} bytes",
            bytes.len()
        );
        if dice.roll() > 0.05 {
            let news = crowd::unpack(&bytes).expect("what we send is understood");
            stage.add(1_000_000 + n * 55_000, news);
        }
        stage.go(1_000_000.0 + n as f64 * 55_000.0);
    }
    println!(
        "a street message: {} bytes on average, {most} at most",
        sum as u64 / messages
    );
    let (cars, people) = (stage.cars(|_| true), stage.people(|_| true));
    assert_eq!((cars.len(), people.len()), (40, 40));
    assert_eq!(cars[7].car.model, 0x1234_5678_9ABC);
    let shown = |n: usize| cars[n].joints.is_some();
    assert!(
        shown(0) && shown(2) && !shown(3),
        "only parts that are near"
    );
    assert!(cars.iter().any(|c| c.car.lamps.on == 3));
    let fires: Vec<u32> = cars.iter().map(|c| c.car.hurt.burning.into()).collect();
    assert_eq!((fires[3], fires.iter().sum()), (1, 1));
    let mut worst = 0.0f32;
    for (i, shown) in people.iter().enumerate() {
        let truth = Seen::from(passer(i as u32, 5.5, 2.0 + i as f32 * 2.0));
        assert_eq!((shown.seat, shown.model), (truth.seat, truth.model));
        assert_eq!((shown.dead, shown.lean.is_some()), (i == 3, i == 3));
        assert_eq!(*shown.clothes, truth.clothes);
        let gun = |h: Option<Held>| h.map(|h| (h.model, h.place));
        assert_eq!(gun(shown.held), gun(truth.held));
        assert_eq!(shown.burning, truth.burning);
        let joints = shown.joints.as_ref().expect("all of the body came");
        let got = one_world::skeleton::assembled(joints, &parents());
        let right = walker(5.5).body;
        for bone in 0..right.base_bones {
            let (Ok(a), Ok(b)) = (
                usize::try_from(got.slots[bone]),
                usize::try_from(right.slots[bone]),
            ) else {
                assert_eq!(got.slots[bone] < 0, right.slots[bone] < 0);
                continue;
            };
            let off = (4..7).map(|k| (got.pose[a][k] - right.pose[b][k]).abs());
            // Those far away may be a little off.
            if i == 0 {
                worst = off.fold(worst, f32::max);
            }
        }
    }
    println!("the nearest one's bones are off by {worst} m at most");
    assert!(worst < 0.25, "{worst}");

    // Whoever is not told about is gone, and silence ends all of it.
    let end = 1_000_000 + messages * 55_000;
    let bytes = street_at(&mut teller, 3, 0, 5.5);
    stage.add(end, crowd::unpack(&bytes).unwrap());
    stage.go(end as f64 + 80_000.0);
    assert_eq!(
        (stage.cars(|_| true).len(), stage.people(|_| true).len()),
        (0, 3)
    );
    stage.go(end as f64 + 3_000_000.0);
    assert!(!stage.is_told());
}

#[test]
fn people_and_cars_move_smoothly() {
    let mut stage = Stage::default();
    let news = |n: u64| News {
        cars: vec![CarNews {
            id: 0x4_0001,
            place: [n as f32, 0.0, 0.0],
            turn: [0.0, 0.0, 0.0, 1.0],
            what: Some((5, [0; 19])),
            motor: None,
            hurt: Hurt::default(),
            lamps: Lamps::default(),
            pose: Moves::default(),
        }],
        people: vec![PersonNews {
            id: 0x6_0001,
            place: [0.0, n as f32 * 0.1, 0.0],
            heading: 1.0,
            lean: None,
            dead: false,
            seat: None,
            what: Some((6, Clothes::default())),
            held: None,
            holds: Vec::new(),
            burning: false,
            carried: false,
            with: Default::default(),
            pose: Moves {
                bones: 1,
                total: 1,
                ..Moves::default()
            },
        }],
    };
    for n in 0..10 {
        stage.add(1_000_000 + n * 50_000, news(n));
    }
    let mut last = None;
    for ms in 0..300u64 {
        stage.go(1_120_000.0 + ms as f64 * 1000.0);
        let x = stage.cars(|_| true)[0].car.place[0];
        if let Some(before) = last {
            let step: f32 = x - before;
            assert!((step - 0.02).abs() < 2e-3, "{step} at {ms}");
        }
        last = Some(x);
        let shown = &stage.people(|_| true)[0];
        assert!((shown.place[1] - x * 0.1).abs() < 1e-3);
        assert!(shown.joints.is_none(), "one bone is still missing");
    }
}

#[test]
fn a_broken_street_is_refused() {
    let bytes = street_at(&mut Teller::default(), 6, 3, 0.0);
    assert!(crowd::unpack(&bytes).is_some());
    for len in (0..bytes.len()).step_by(7) {
        assert!(crowd::unpack(&bytes[..len]).is_none(), "{len}");
    }
    let mut dice = Dice(5);
    for _ in 0..20_000 {
        let mut broken = bytes.clone();
        for _ in 0..3 {
            let at = (dice.roll() * broken.len() as f64) as usize;
            broken[at] = (dice.roll() * 256.0) as u8;
        }
        let Some(news) = crowd::unpack(&broken) else {
            continue;
        };
        assert!(news.cars.iter().all(|c| crowd::is_car(c.id)));
        assert!(news.people.iter().all(|p| crowd::is_person(p.id)));
        let mut stage = Stage::default();
        stage.add(1, news);
        stage.go(1e5);
        for p in stage.people(|_| true) {
            assert!(p.place.iter().all(|v| v.is_finite()));
        }
    }
}

#[test]
fn the_street_goes_to_the_guest_only() {
    let (a, b) = (socket(), socket());
    let at_a = a.local_addr().unwrap();
    let host = Link::start(a, None, KEY, 1, true).unwrap();
    let guest = Link::start(b, Some(at_a), KEY, 1, false).unwrap();
    wait_for("connected", || host.connected() && guest.connected());
    let run = |from: &Link, to: &Link| {
        for n in 0..90 {
            from.send(walker(0.0));
            if n % 3 == 0 {
                from.send_street(
                    vec![rolls(
                        car(0x4_0002, [1.0; 3], [0.0, 0.0, 0.0, 1.0]),
                        0.0,
                        5.0,
                    )],
                    (0..2).map(|i| passer(i, 0.0, 3.0)).collect(),
                );
            }
            std::thread::sleep(Duration::from_millis(16));
            to.friend();
        }
        to.street(|_| true)
    };
    let (cars, people) = run(&host, &guest).expect("the guest hears of it");
    assert_eq!((cars.len(), people.len()), (1, 2));
    assert!(people.iter().all(|p| p.joints.is_some()));
    assert!(cars[0].joints.is_some(), "its wheels too");
    assert!(run(&guest, &host).is_none(), "the host does not listen");
}

#[test]
fn hits_arrive_once_and_in_order() {
    let (a, b) = (socket(), socket());
    let at_a = a.local_addr().unwrap();
    let host = Link::start(a, None, KEY, 1, true).unwrap();
    let guest = Link::start(b, Some(at_a), KEY, 1, false).unwrap();
    wait_for("connected", || host.connected() && guest.connected());
    let hit = |n: u32| {
        Event::Hit(Hit {
            victim: YOURS,
            attacker: MINE,
            amount: n as f32,
            weapon: 7,
            bone: 8,
            flags: 9,
        })
    };
    let mut sent = vec![
        Event::Blast(Blast {
            kind: 3,
            place: [1.0, 2.0, 3.0],
            scale: 1.0,
            shake: 0.5,
            heard: true,
            unseen: false,
            owner: MINE,
        }),
        Event::Loss(9, Hurt::default()),
    ];
    sent.extend((0..300).map(hit));
    let mut got = Vec::new();
    for some in sent.chunks(40) {
        some.iter().for_each(|e| guest.tell(e));
        std::thread::sleep(Duration::from_millis(20));
        got.extend(host.events());
    }
    wait_for("all of them", || {
        got.extend(host.events());
        got.len() >= sent.len()
    });
    std::thread::sleep(Duration::from_millis(300));
    got.extend(host.events());
    assert!(got == sent, "{} of {}", got.len(), sent.len());
    let shot = Shot {
        shooter: MINE,
        from: [1.0, 2.0, 3.0],
        to: [50.0, 2.0, 3.0],
        weapon: 5,
        quiet: 0,
    };
    host.tell_shots([shot; 3]);
    let mut shots = Vec::new();
    wait_for("shots", || {
        shots.extend(guest.shots(usize::MAX).into_iter().map(|n| n.shot));
        shots.len() == 3
    });
    assert_eq!(shots, [shot; 3]);
}

#[test]
fn trailer_requires_a_distinct_nearby_vehicle_and_driver() {
    let mut p = walker(1.);
    let truck = car(9, [1., 2., 3.], [0., 0., 0., 1.]);
    p.car = Some(truck);
    p.trailer = Some(Car { id: 10, ..truck });
    let read = |p: &Player| wire::unpack(&wire::pack(p));
    assert!(read(&p).is_none());
    p.seat = Some((9, -1));
    assert_eq!(read(&p).unwrap().trailer.unwrap().id, 10);
    p.trailer = Some(truck);
    assert!(read(&p).is_none());
    p.trailer = Some(Car {
        id: 10,
        place: [1., 2., 100.],
        ..truck
    });
    assert!(read(&p).is_none());
}

#[test]
fn aim_only_names_people() {
    let mut p = walker(1.);
    p.aim = Some(0x60001);
    assert_eq!(wire::unpack(&wire::pack(&p)).unwrap().aim, p.aim);
    p.aim = Some(0x40001);
    assert!(wire::unpack(&wire::pack(&p)).is_none());
}
