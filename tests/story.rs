use one_world::fight::Event;
use one_world::skeleton::Source;
use one_world::story::{Led, Order, Us};
use one_world::wire::{Clothes, Player};
use std::time::{Duration, Instant};

fn us(x: f32) -> Us {
    Us {
        place: [x, 0.0, 10.0],
        heading: 0.0,
        character: 1,
        mission: true,
    }
}

fn friend(x: f32) -> Player {
    Player {
        trailer: None,
        aim: None,
        place: [x, 0.0, 10.0],
        health: 255,
        burning: false,
        heading: 0.0,
        lean: None,
        car: None,
        seat: None,
        character: 2,
        clock: 0,
        body: Source {
            pose: Vec::new(),
            slots: Vec::new(),
            base_bones: 0,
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
    }
}

fn go(x: f32) -> Order {
    Order::Go {
        car: false,
        place: [x, 0.0, 10.0],
        heading: Some(1.0),
    }
}

#[test]
fn the_body_waits_where_the_story_put_it() {
    let mut led = Led::default();
    let now = Instant::now();
    let there = friend(0.0);
    assert!(matches!(
        led.hear(go(300.0), &there, now),
        Some(Event::Go { car: false, .. })
    ));
    assert_eq!(led.hear(go(300.0), &there, now), None, "told once");
    let mut seen = friend(0.0);
    led.bend(&mut seen, None, now + Duration::from_secs(1));
    assert_eq!((seen.place[0], seen.heading), (300.0, 1.0));
    // They have come, and walk on.
    let mut seen = friend(302.0);
    led.bend(&mut seen, None, now + Duration::from_secs(2));
    assert_eq!(seen.place[0], 302.0);
    let mut seen = friend(320.0);
    led.bend(&mut seen, None, now + Duration::from_secs(3));
    assert_eq!(seen.place[0], 320.0);
    // Who never comes is not held for good.
    led.hear(go(900.0), &there, now);
    let mut seen = friend(0.0);
    led.bend(&mut seen, None, now + Duration::from_secs(9));
    assert_eq!(seen.place[0], 0.0);
}

#[test]
fn a_seat_comes_instead_of_a_place() {
    let mut led = Led::default();
    let now = Instant::now();
    led.hear(go(300.0), &friend(0.0), now);
    let sit = Order::Sit(77, 0);
    assert_eq!(led.hear(sit, &friend(0.0), now), Some(Event::Sit(77, 0)));
    assert_eq!(led.hear(sit, &friend(0.0), now), None);
    let mut seen = friend(0.0);
    led.bend(&mut seen, Some([50.0, 0.0, 10.0]), now);
    assert_eq!((seen.seat, seen.place[0]), (Some((77, 0)), 50.0));
    let mut sits = friend(0.0);
    sits.seat = Some((77, 0));
    led.bend(&mut sits, None, now);
    // It is theirs to get out again.
    let mut seen = friend(0.0);
    led.bend(&mut seen, None, now);
    assert_eq!(seen.seat, None);
    assert_eq!(led.hear(sit, &sits, now), None, "they sit there");
}

#[test]
fn killed_by_the_story() {
    let mut led = Led::default();
    let now = Instant::now();
    let kill = Order::Health(0);
    assert_eq!(led.hear(kill, &friend(0.0), now), Some(Event::Health(0)));
    let mut seen = friend(0.0);
    led.bend(&mut seen, None, now + Duration::from_secs(2));
    assert_eq!(seen.health, 0, "not alive again until they know");
    let mut dead = friend(0.0);
    dead.health = 0;
    led.bend(&mut dead, None, now + Duration::from_secs(3));
    let mut back = friend(0.0);
    led.bend(&mut back, None, now + Duration::from_secs(4));
    assert_eq!(back.health, 255);
}

#[test]
fn failing_and_starting_again() {
    let mut led = Led::default();
    let now = Instant::now() + Duration::from_secs(60);
    let far = friend(500.0);
    assert_eq!(led.bring(&us(0.0), &far, now), None, "apart is allowed");
    let own = || b"Get in the car".to_vec();
    assert_eq!(led.hear(Order::Failed, &far, now), None);
    let words = led.goal(own(), &us(0.0), "Jason", far.place);
    assert_eq!(words, b"Mission failed");
    led.hear(Order::Over, &far, now);
    assert_eq!(led.goal(own(), &us(0.0), "Jason", [1.0; 3]), own());
    let soon = now + Duration::from_secs(1);
    assert_eq!(led.bring(&us(0.0), &far, soon), None, "it still loads");
    let then = now + Duration::from_secs(4);
    let Some(Event::Go { place, .. }) = led.bring(&us(0.0), &far, then) else {
        panic!("left behind")
    };
    assert!((place[0].powi(2) + place[1].powi(2)).sqrt() < 2.0);
    let later = then + Duration::from_secs(20);
    assert_eq!(led.bring(&us(0.0), &far, later), None, "once");
}

#[test]
fn the_host_calls_the_friend() {
    let mut led = Led::default();
    let now = Instant::now();
    // Also from close by, where a wall may be between us.
    for (x, s) in [(500.0, 0), (6.0, 20)] {
        let then = now + Duration::from_secs(s);
        let Some(Event::Go { place, car, .. }) = led.call(&us(0.0), &friend(x), then) else {
            panic!("not from {x}")
        };
        assert!(!car && place[0].hypot(place[1]) < 2.0);
    }
    let mut dead = friend(500.0);
    dead.health = 0;
    assert_eq!(led.call(&us(0.0), &dead, now), None);
}

#[test]
fn the_story_jumps() {
    let mut led = Led::default();
    let mut now = Instant::now() + Duration::from_secs(60);
    let near = friend(3.0);
    led.bend(&mut near.clone(), None, now);
    assert_eq!(led.bring(&us(0.0), &near, now), None);
    now += Duration::from_secs(20);
    assert_eq!(led.bring(&us(700.0), &near, now), None);
    now += Duration::from_secs(4);
    assert!(led.bring(&us(701.0), &near, now).is_some());
    // Somebody else is played now: that is no jump.
    let mut led = Led::default();
    let mut other = us(700.0);
    other.character = 2;
    led.bring(&us(0.0), &near, now);
    now += Duration::from_secs(20);
    led.bring(&other, &near, now);
    now += Duration::from_secs(4);
    assert_eq!(led.bring(&other, &near, now), None);
}

#[test]
fn a_warning_before_the_mission_fails() {
    let mut led = Led::default();
    let own = || b"Follow the van".to_vec();
    let at = |x: f32| [x, 0.0, 0.0];
    let warning = b"Stay close to Jason".to_vec();
    assert_eq!(led.goal(own(), &us(0.0), "Jason", at(35.0)), own());
    assert_eq!(led.goal(own(), &us(0.0), "Jason", at(45.0)), warning);
    assert_eq!(led.goal(own(), &us(0.0), "Jason", at(35.0)), warning);
    assert_eq!(led.goal(own(), &us(0.0), "Jason", at(25.0)), own());
    let mut free = us(0.0);
    free.mission = false;
    assert_eq!(led.goal(own(), &free, "Jason", at(900.0)), own());
}

#[test]
fn the_friend_gets_in_themselves() {
    let mut led = Led::default();
    let now = Instant::now();
    let after = |s| now + Duration::from_secs(s);
    let (car, place) = ([9, 1], Some([20.0, 0.0, 10.0]));
    let own = || b"own".to_vec();
    assert_eq!(led.hear(Order::Enter(7, -1, car), &friend(0.0), now), None);
    assert_eq!(led.boards(), Some(car));
    assert_eq!(
        led.goal(own(), &us(0.0), "Jason", [0.0; 3]),
        b"Get in the vehicle"
    );
    // On the way, however long that takes.
    let board = |led: &mut Led, f: &Player, ours, s| led.board(f, place, ours, true, after(s));
    assert_eq!(board(&mut led, &friend(0.0), None, 60), None);
    assert_eq!(board(&mut led, &friend(18.0), None, 61), None);
    led.hear(Order::Enter(7, -1, car), &friend(18.0), after(64));
    assert_eq!(board(&mut led, &friend(18.0), None, 65), None);
    assert_eq!(
        board(&mut led, &friend(18.0), None, 66),
        Some(Event::Sit(7, -1))
    );
    assert_eq!(led.boards(), None);
    // In the wrong seat of the right car, and we are where they should be.
    let mut led = Led::default();
    let mut inside = friend(20.0);
    inside.seat = Some((7, 2));
    led.hear(Order::Enter(7, 0, car), &inside, now);
    assert_eq!(board(&mut led, &inside, Some(0), 1), None);
    assert_eq!(
        board(&mut led, &inside, Some(0), 7),
        Some(Event::Sit(7, -1))
    );
    // They did it themselves; any seat is good.
    let mut led = Led::default();
    led.hear(Order::Enter(7, -2, car), &friend(18.0), now);
    assert_eq!(board(&mut led, &inside, None, 1), None);
    assert_eq!(led.boards(), None);
    led.hear(Order::Enter(7, -2, car), &inside, now);
    assert_eq!(led.boards(), None, "already there");
    // The car is gone, or the mission.
    led.hear(Order::Enter(7, -1, car), &friend(18.0), now);
    assert_eq!(led.board(&friend(18.0), None, None, true, after(9)), None);
    assert_eq!(led.boards(), None);
    let flag = Order::Flag(528, Some(true));
    assert_eq!(
        led.hear(flag, &friend(0.0), now),
        Some(Event::Flag(528, Some(true)))
    );
}

#[test]
fn weapons_are_handed_over_once() {
    let mut led = Led::default();
    let now = Instant::now();
    let mut arm = |which, s| {
        let order = Order::Arm(which, 1);
        led.hear(order, &friend(0.0), now + Duration::from_secs(s))
    };
    assert_eq!(arm(5, 0), Some(Event::Arm(5, 1)));
    assert_eq!(arm(5, 2), None);
    assert_eq!(arm(6, 2), Some(Event::Arm(6, 1)));
    assert_eq!(arm(6, 9), Some(Event::Arm(6, 1)), "the mission began again");
}

#[test]
fn a_late_body_is_taken() {
    let mut orders = one_world::stand_in::Orders::default();
    assert!(!orders.has(0) && !orders.has(1));
    let (first, second) = (orders.another(), orders.another());
    assert!(orders.has(first) && orders.has(second) && !orders.has(second + 1));
    // Somebody else's looks now.
    orders.forget();
    assert!(!orders.has(first) && !orders.has(second));
    let third = orders.another();
    assert!(orders.has(third) && !orders.has(second));
}

#[test]
fn a_body_stays_while_the_game_hangs() {
    let mut body = one_world::stand_in::StandIn::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    assert!(!body.waits(false, at(0)));
    assert!(body.waits(true, at(1)) && body.waits(true, at(5)));
    // Back in time: the next gap counts from its own start.
    assert!(!body.waits(false, at(5)));
    assert!(body.waits(true, at(8)) && body.waits(true, at(12)));
    assert!(!body.waits(true, at(13)), "really gone");
}
