//! What the test menu does in the game, and the notices about the friend. All
//! of it runs in place of the game's scripts step.

use super::*;
use crate::menu::{Held, Now, Visit, Visits, WEATHERS};
use crate::skeleton::apart;

struct Flight {
    id: u32,
    handle: hook::Handle,
    place: [f32; 3],
    heading: f32,
    last: Instant,
    /// When the game was told last that nothing holds them.
    told: Instant,
}

/// After a flight: nothing hurts until they stand.
struct Landing {
    id: u32,
    handle: hook::Handle,
    since: Instant,
    height: f32,
    still: Instant,
}

#[derive(Default)]
struct Tests {
    flight: Option<Flight>,
    landing: Option<Landing>,
    /// A model that is loading.
    car: Option<(u64, Instant)>,
    weather: usize,
    visits: Visits,
}

static TESTS: Mutex<Option<Tests>> = Mutex::new(None);
static FLYING: AtomicBool = AtomicBool::new(false);
/// The mod turned itself off, and nobody was told yet.
pub static GAVE_UP: AtomicBool = AtomicBool::new(false);

const LATE: Duration = Duration::from_secs(20);

pub fn flying() -> bool {
    FLYING.load(Ordering::Relaxed)
}

fn with<T>(work: impl FnOnce(&mut Tests) -> T) -> T {
    work(
        TESTS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_default(),
    )
}

unsafe fn me() -> Option<Someone> {
    unsafe { someone(hook::facts().me as *const u8) }.filter(|m| m.handle[0] != 0)
}

unsafe fn my_car(me: &Someone) -> *const u8 {
    unsafe { hook::vehicle_of(me.id) }
}

/// # Safety
/// In place of the game's scripts step.
pub unsafe fn order(order: Order) {
    let Some(me) = (unsafe { me() }) else {
        say("not in the world yet");
        return;
    };
    unsafe {
        match order {
            Order::Fly => with(|t| match t.flight.take() {
                Some(flight) => t.landing = Some(land(flight)),
                None if !my_car(&me).is_null() => say("noclip: get out of the car first"),
                None => {
                    // The last landing goes on in this flight.
                    t.landing = None;
                    t.flight = Some(take_off(&me));
                }
            }),
            Order::GetCar => match nearest_model(&me) {
                Some(model) => with(|t| t.car = Some((model, Instant::now()))),
                None => say("there is no car around to copy"),
            },
            Order::Repair => {
                let car = my_car(&me);
                if car.is_null() {
                    say("repair: sit in the car first");
                } else {
                    hook::repair(hook::handle(car));
                }
            }
            Order::Heal => {
                hook::set_health(me.person, me.handle, 255);
            }
            Order::Star => {
                let stars = hook::stars(me.handle);
                hook::put_stars(me.handle, (stars + 1).min(world::MOST_STARS));
            }
            Order::NoStars => hook::put_stars(me.handle, 0),
            Order::Later => {
                hook::set_clock((hook::facts().clock + 3 * 3600) % (24 * 3600));
            }
            Order::Weather => {
                let next = with(|t| {
                    t.weather += 1;
                    WEATHERS.get((t.weather - 1) % (WEATHERS.len() + 1))
                });
                // After all of them the game goes its own way again.
                let Some(name) = next else {
                    hook::free_weather();
                    say("weather: the game's own");
                    return;
                };
                let to = menu::number_of(name);
                hook::set_weather(world::Weather {
                    from: to,
                    to,
                    part: 1.0,
                });
                say(&format!("weather: {name}"));
            }
            Order::Toast => tell(Visit::Joined, true),
            Order::World(part) => common::turn(part),
            Order::Second => second::turn(),
            Order::Twin => crate::twin::turn(),
            Order::Log => crate::diary::turn(),
            _ => {}
        }
    }
}

unsafe fn take_off(me: &Someone) -> Flight {
    unsafe {
        hold(me.handle, true);
        FLYING.store(true, Ordering::Relaxed);
        say("noclip on");
        Flight {
            id: me.id,
            handle: me.handle,
            place: place_of(me.person),
            heading: heading_of(me.person),
            last: Instant::now(),
            told: Instant::now(),
        }
    }
}

unsafe fn hold(who: hook::Handle, on: bool) {
    unsafe {
        hook::protect(who, true);
        hook::bump(who, !on);
        hook::freeze(who, on);
    }
}

unsafe fn land(flight: Flight) -> Landing {
    unsafe { hold(flight.handle, false) };
    FLYING.store(false, Ordering::Relaxed);
    say("noclip off");
    Landing {
        id: flight.id,
        handle: flight.handle,
        since: Instant::now(),
        height: flight.place[2],
        still: Instant::now(),
    }
}

/// The car closest to us, as one to order.
unsafe fn nearest_model(me: &Someone) -> Option<u64> {
    let here = unsafe { place_of(me.person) };
    let cars = unsafe { hook::everyone(2) };
    let mut near: Vec<(f32, u64)> = cars
        .into_iter()
        .map(|(_, car)| unsafe { (flat(place_of(car), here), hook::entity_model(car)) })
        .filter(|(_, model)| *model != 0 && !unsafe { hook::is_train(*model) })
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.first().map(|n| n.1)
}

fn held() -> Held {
    if !game_in_front() {
        return Held::default();
    }
    // SAFETY: a plain query.
    let key = |code: i32| unsafe { GetAsyncKeyState(code) } < 0;
    Held {
        ahead: key(0x57),
        back: key(0x53),
        left: key(0x41),
        right: key(0x44),
        up: key(0x20),
        down: key(0x11),
        fast: key(0x10),
        slow: key(0x12),
    }
}

/// # Safety
/// In place of the game's scripts step, once a frame. `trip`: the player is
/// being taken to another place, which ends a flight.
pub unsafe fn frame(trip: bool) {
    if talk_open() {
        unsafe { hook::no_controls() };
    }
    let me = unsafe { me() };
    let now = Instant::now();
    unsafe {
        with(|t| {
            let same = |id: u32| me.as_ref().filter(|m| m.id == id);
            if let Some(mut flight) = t.flight.take() {
                match same(flight.id).filter(|m| !trip && my_car(m).is_null()) {
                    Some(me) => {
                        let turn = hook::looking().unwrap_or([0.0, 0.0, flight.heading]);
                        let time = (now - flight.last).as_secs_f32();
                        flight.place = menu::fly(flight.place, turn, held(), time);
                        flight.heading = turn[2];
                        flight.last = now;
                        if now - flight.told > Duration::from_secs(1) {
                            flight.told = now;
                            hold(flight.handle, true);
                        }
                        // They keep doing what they do: ending that while
                        // another thread is at it crashed the game or made
                        // it hang. And nobody is moved who is there already.
                        let off = (heading_of(me.person) - flight.heading).sin().abs();
                        if apart(place_of(me.person), flight.place) > 0.005 || off > 0.005 {
                            hook::place(me.person, flight.place, flight.heading, false);
                        }
                        t.flight = Some(flight);
                    }
                    // Somebody else is played now, or they sit in a car.
                    None => t.landing = Some(land(flight)),
                }
            }
            if let Some(landing) = &mut t.landing {
                let height = same(landing.id).map(|m| place_of(m.person)[2]);
                if height.is_some_and(|h| (h - landing.height).abs() > 0.02) {
                    landing.still = now;
                    landing.height = height.unwrap_or_default();
                }
                if now - landing.still > Duration::from_secs(1) || now - landing.since > LATE {
                    hook::protect(landing.handle, false);
                    t.landing = None;
                }
            }
            if let (Some((model, since)), Some(me)) = (t.car, &me) {
                if hook::model_loaded(model) {
                    t.car = None;
                    let heading = heading_of(me.person);
                    let (sin, cos) = heading.sin_cos();
                    let [x, y, z] = place_of(me.person);
                    let car = car::Car {
                        id: 0,
                        model,
                        place: [x - 5.0 * sin, y + 5.0 * cos, z + 0.5],
                        turn: [0.0, 0.0, 0.0, 1.0],
                        look: Default::default(),
                        hurt: Default::default(),
                        lamps: Default::default(),
                    };
                    if !hook::order_test_car(&car, heading) {
                        say("the game can't make that car here");
                    }
                } else if since.elapsed() > LATE {
                    t.car = None;
                    say("the car did not load");
                } else {
                    hook::load_model(model);
                }
            }
        });
        if hook::made_test_cars() > 0 {
            say("the car is here");
        }
        if me.is_some() && crate::diary::to_be_told() {
            let words = match crate::diary::state() {
                1 => "Your One World log goes to your friend while you play, to find bugs",
                _ => "Your log is not sent to the host. To send it: F4, Send my log to the host",
            };
            hook::toast("One World", words, 8.0);
        }
        if me.is_some() && GAVE_UP.swap(false, Ordering::Relaxed) {
            hook::toast("One World", "Turned off after errors. F6 turns it on", 8.0);
        }
        if me.is_some() && ON.load(Ordering::Relaxed) {
            // One who pauses or loads is quiet, and still there.
            let link = LINK.get();
            let there = link.and_then(Link::friend).is_some();
            let on = link.is_some_and(Link::connected);
            if let Some(visit) = with(|t| t.visits.step(there, on, now)) {
                tell(visit, false);
            }
        }
    }
}

unsafe fn tell(visit: Visit, test: bool) {
    let host = HOST.load(Ordering::Relaxed);
    let words = match (visit, host) {
        (Visit::Joined, true) => "Player joined your session",
        (Visit::Joined, false) => "You joined your friend's session",
        (Visit::Left, true) => "Player left your session",
        (Visit::Left, false) => "Your friend's session is gone",
    };
    let shown = unsafe { hook::toast("One World", words, 6.0) };
    let test = if test { " (test)" } else { "" };
    let shown = if shown { "shown" } else { "not taken" };
    say(&format!("notice \"{words}\"{test}: {shown}"));
}

/// The lines under the menu.
pub fn status(link: &Link) -> Vec<String> {
    let friend = link.friend().map(|f| name_of(f.character));
    let connected = match (link.connected(), friend) {
        (true, Some(name)) => format!("Friend: in the game as {name}"),
        (true, None) => "Friend: connected, still loading".into(),
        _ => "Friend: not connected".into(),
    };
    let hidden = {
        let guard = state();
        guard.as_ref().map_or("", |s| s.hidden)
    };
    let mut lines = vec![connected];
    lines.extend(Some(crate::looks::status()).filter(|s| !s.is_empty()));
    if !hidden.is_empty() && link.connected() {
        lines.push(format!("Not shown: {hidden}"));
    }
    lines
}

pub fn view(menu: &menu::Menu, now: Now, foot: &[String]) -> overlay::View {
    if !menu.open {
        return overlay::View {
            title: "Noclip".into(),
            lines: Vec::new(),
            foot: vec![
                "W A S D fly, Space up, Ctrl down".into(),
                "Shift fast, Alt slow, F4 menu".into(),
            ],
            talk: false,
            ..overlay::View::default()
        };
    }
    let people = menu.people.then(|| {
        let usable = menu::usable(Order::Looks, now);
        let from = menu.at / menu::PAGE * menu::PAGE;
        let names = crate::looks::names(from, menu::PAGE)
            .into_iter()
            .enumerate();
        names
            .map(|(i, name)| (name, from + i == menu.at, usable))
            .collect()
    });
    let lines = menu::LINES.iter().enumerate().map(|(i, (text, order))| {
        let on = match order {
            Order::Fly => Some(now.flying),
            Order::Toggle => Some(now.on),
            Order::World(part) => Some(common::is_on(*part)),
            Order::Second => Some(second::is_on()),
            Order::Twin => Some(crate::twin::is_on()),
            Order::Log => Some(crate::diary::state() == 1),
            _ => None,
        };
        let state = on.map_or("", |on| if on { ": ON" } else { ": OFF" });
        let usable = menu::usable(*order, now);
        let name = match order {
            Order::Name => match crate::names::mine() {
                name if name.is_empty() => ": none yet".into(),
                name => format!(": {name}"),
            },
            _ => String::new(),
        };
        (format!("{text}{state}{name}"), i == menu.at, usable)
    });
    let mut feet = vec![
        "Number pad 8 / 2 move, 5 choose, 0 close".into(),
        "or Page Up / Page Down, End, Home".into(),
    ];
    if menu.people {
        feet.push("Number pad 4 / 6 skip many at once".into());
    }
    feet.extend_from_slice(foot);
    overlay::View {
        title: match menu.people {
            true => format!(
                "My character, {} of {}",
                menu.at + 1,
                crate::looks::count().max(menu.at + 1)
            ),
            false => format!("One World {}", env!("CARGO_PKG_VERSION")),
        },
        lines: people.unwrap_or_else(|| lines.collect()),
        foot: feet,
        talk: false,
        ..overlay::View::default()
    }
}
