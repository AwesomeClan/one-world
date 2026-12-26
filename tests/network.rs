use one_world::car::{self, Car};
use one_world::link::Link;
use one_world::playback::Playback;
use one_world::seal::{self, Key, Opened, Refused, Seal};
use one_world::setup;
use one_world::skeleton::Source;
use one_world::wire::{self, Assembler, Packet, Player};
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
        place: [
            (-1300.0 + 5.0 * round.cos()) as f32,
            (1500.0 + 5.0 * round.sin()) as f32,
            2.5,
        ],
        heading: ((round + 3.0).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI) as f32,
        car: None,
        seat: None,
        character: 7,
        clock: 3600,
        body: Source {
            pose,
            slots: (0..bones as i16)
                .map(|i| if i % 9 == 4 { -1 } else { i })
                .collect(),
            base_bones: bones as usize,
        },
    }
}

fn car(id: u32, place: [f32; 3], turn: [f32; 4]) -> Car {
    Car {
        id,
        model: 0x1234_5678_9ABC,
        place,
        turn: car::normal(turn).unwrap(),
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

#[test]
fn a_player_survives_the_trip() {
    let mut p = walker(3.0);
    p.car = Some(car(9, [-1300.0, 1500.0, 2.0], [0.0, 0.0, 0.6, 0.8]));
    p.seat = Some((9, 3));
    let bytes = wire::pack(&p);
    let got = wire::unpack(&bytes).unwrap();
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
            assert_eq!(p.body.slots.len(), p.body.base_bones);
        }
    }
    println!("{taken} of 200000 broken players were still sane");
}

/// Plays a walk through a connection and returns the largest error in metres,
/// the largest and smallest step per frame and the delay behind the fastest packet.
fn play(delay: f64, jitter: f64, loss: f64, drift: f64) -> (f32, f32, f32, f64) {
    let mut dice = Dice(4242);
    let mut arriving: Vec<(f64, f64)> = Vec::new();
    // Their clock starts elsewhere and runs a little fast.
    let theirs = |t: f64| 500.0 + t * (1.0 + drift);
    let mut t = 0.0;
    while t < 40.0 {
        // Seven packets make one moment.
        if (0..7).all(|_| dice.roll() >= loss) {
            let late = (0..7).map(|_| dice.roll() * jitter).fold(0.0, f64::max);
            arriving.push((t + (delay + late) / 1000.0, t));
        }
        t += 0.028 + dice.roll() * 0.012;
    }
    arriving.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut arriving = arriving.into_iter().peekable();
    let mut p = Playback::default();
    let (mut error, mut most, mut least) = (0.0f32, 0.0f32, f32::INFINITY);
    let mut last: Option<Player> = None;
    let mut now = 0.0;
    while now < 39.0 {
        while let Some((_, sent)) = arriving.next_if(|a| a.0 <= now) {
            p.add(
                (now * 1e6) as u64,
                (theirs(sent) * 1e6) as u64,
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
        p.add(i * 33_000, i * 33_000, who);
        if let Some(shown) = p.at(i * 33_000) {
            // Either place, never on the way between them.
            assert!(apart(&shown, &walker(0.0)) < 1.0 || apart(&shown, &far) < 1.0);
        }
    }
    assert!(p.at(1_200_000).is_some());
    assert!(
        p.at(2_000_000).is_none(),
        "gone after a second without news"
    );
    p.add(5_000_000, 5_000_000, walker(0.0));
    assert!(p.at(5_010_000).is_some(), "and back");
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
    other[4] = 9;
    assert_eq!(b.open(&other), Err(Refused::OtherVersion(9)));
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

fn wait_for(what: &str, ready: impl Fn() -> bool) {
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
    for frame in 0..1200 {
        let now = f64::from(frame) / 60.0;
        while sent <= now {
            if dice.roll() > 0.1 {
                p.add((now * 1e6) as u64, (sent * 1e6) as u64, driver(sent));
            }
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
