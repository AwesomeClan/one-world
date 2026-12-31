//! For the log: where the two games differ. What the other game says about its
//! cars and people is laid beside what is here, once a second, and whatever
//! stays different for some seconds gets a line, and another when it is over.

use crate::car::{Car, Seat, place_of};
use crate::crowd::{Shown, ShownCar};
use crate::fight::Hurt;
use crate::hook;
use crate::skeleton::apart;
use crate::street::Scene;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_secs(1);
/// A copy takes a moment to follow. This long is no moment any more.
const LASTS: Duration = Duration::from_secs(3);
/// Lines each time, the rest is said later or only counted.
const LINES: usize = 6;
const SUMS: Duration = Duration::from_secs(10);
/// Numbers named for each kind in the sum.
const NAMED: usize = 6;
const NEAR: f32 = 80.0;
/// Metres. Copies are put where the other game has them in every frame.
const OFF: f32 = 0.6;
const PEOPLE: usize = 3;

/// What this game has of the host's: cars, people, and those of the people who
/// live in this game for now or died in it.
pub type Here = [Vec<(u32, *const u8)>; 3];

/// One difference: of whom, what, and how it is there and here.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: u32,
    pub what: &'static str,
    pub text: String,
}

struct Open {
    since: Instant,
    said: bool,
}

#[derive(Default)]
pub struct Gaps {
    looked: Option<Instant>,
    summed: Option<Instant>,
    open: HashMap<(u32, &'static str), Open>,
    /// Cars and people we were told about near us, and those of them here.
    counts: [[usize; 2]; 2],
}

/// Which parts of the damage are not the same.
pub fn damage(there: &Hurt, here: &Hurt) -> Option<String> {
    /// Of 255: less is lost on the way.
    const ALIKE: u8 = 12;
    let mut out = Vec::new();
    let parts = there.parts.iter().zip(here.parts);
    if parts.clone().any(|(a, b)| a.abs_diff(b) > ALIKE) {
        out.push(format!(
            "health of its parts {:?} there, {:?} here",
            there.parts, here.parts
        ));
    }
    for (what, a, b) in [
        ("tyres", there.tyres, here.tyres),
        ("windows", there.windows, here.windows),
        ("windows rolled down", there.down, here.down),
    ] {
        if a != b {
            out.push(format!("{what} {a:08b} there, {b:08b} here"));
        }
    }
    for (what, a, b) in [
        ("wrecked", there.wrecked, here.wrecked),
        ("burning", there.burning, here.burning),
    ] {
        if a != b {
            out.push(format!("{what} {a} there, {b} here"));
        }
    }
    (!out.is_empty()).then(|| out.join(", "))
}

impl Gaps {
    /// What to write about the differences of this look.
    pub fn note(&mut self, now: Instant, found: Vec<Found>) -> Vec<String> {
        let mut lines = Vec::new();
        let seen: HashSet<_> = found.iter().map(|f| (f.id, f.what)).collect();
        self.open.retain(|key, open| {
            let stays = seen.contains(key);
            if !stays && open.said {
                let (id, what) = key;
                let lasted = (now - open.since).as_secs_f32();
                lines.push(format!("gap over: {what} {id:x}, after {lasted:.0} s"));
            }
            stays
        });
        for Found { id, what, text } in found {
            let new = Open {
                since: now,
                said: false,
            };
            let open = self.open.entry((id, what)).or_insert(new);
            if !open.said && now - open.since >= LASTS && lines.len() < LINES {
                open.said = true;
                lines.push(format!("gap: {what} {id:x}: {text}"));
            }
        }
        lines
    }

    /// All differences that last, by kind, the oldest first.
    pub fn sum(&self, now: Instant) -> String {
        let mut kinds: HashMap<&str, Vec<(Duration, u32)>> = HashMap::new();
        for ((id, what), open) in &self.open {
            let lasts = now - open.since;
            if lasts >= LASTS {
                kinds.entry(what).or_default().push((lasts, *id));
            }
        }
        let mut kinds: Vec<_> = kinds.into_iter().collect();
        kinds.sort_unstable_by_key(|k| k.0);
        let kinds = kinds.into_iter().map(|(what, mut all)| {
            all.sort_unstable_by(|a, b| b.cmp(a));
            let some = all.iter().take(NAMED);
            let some = some.map(|(lasts, id)| format!("{id:x} {} s", lasts.as_secs()));
            let some: Vec<_> = some.collect();
            format!("{what} {} ({})", all.len(), some.join(", "))
        });
        let kinds: Vec<_> = kinds.collect();
        let [cars, people] = self.counts;
        let known = match cars[0] + people[0] {
            0 => String::new(),
            _ => format!(
                "of {} cars near us {} are here, of {} people {}; ",
                cars[0], cars[1], people[0], people[1]
            ),
        };
        let all = match kinds.is_empty() {
            true => "none".into(),
            false => kinds.join("; "),
        };
        format!("gaps to the friend's game: {known}{all}")
    }

    fn say(&mut self, found: Vec<Found>) {
        let now = Instant::now();
        let lines = self.note(now, found);
        lines.iter().for_each(|l| crate::say(l));
        if self.summed.is_none_or(|t| now - t >= SUMS) {
            self.summed = Some(now);
            crate::say(&self.sum(now));
        }
    }

    fn due(&mut self) -> bool {
        let due = self.looked.is_none_or(|t| t.elapsed() >= LOOK);
        // Nobody was there for a while: what was open then is another matter.
        if self.looked.is_some_and(|t| t.elapsed() >= LASTS) {
            self.open.clear();
        }
        if due {
            self.looked = Some(Instant::now());
        }
        due
    }

    /// The host's side: the friend's car, and those of the street whom the
    /// friend's game has for now.
    ///
    /// # Safety
    /// In place of the game's scripts step.
    pub unsafe fn host(
        &mut self,
        theirs: Option<&Car>,
        cars: &[(u32, *const u8)],
        lent: &[(&Shown, *const u8)],
    ) {
        if !self.due() {
            return;
        }
        let mut found = Vec::new();
        if let Some(car) = theirs {
            unsafe { car_gaps(car, cars, &mut found) };
        }
        for (told, person) in lent {
            unsafe { person_gaps(told, *person, &mut found) };
        }
        self.counts = [[0; 2]; 2];
        self.say(found);
    }

    /// The guest's side, right after the street was made like the host's.
    ///
    /// # Safety
    /// See `host`.
    pub unsafe fn guest(
        &mut self,
        [cars, people, ours]: &Here,
        (told_cars, told_people): (&[ShownCar], &[Shown]),
        scene: &Scene,
    ) {
        if !self.due() {
            return;
        }
        let Some(here) = scene.here.filter(|_| scene.live) else {
            return;
        };
        let theirs = scene.theirs.as_ref();
        let mut found = Vec::new();
        let near = |place: [f32; 3]| apart(place, here) < NEAR;
        let told: Vec<&Car> = told_cars
            .iter()
            .map(|c| &c.car)
            .filter(|c| near(c.place) && theirs.is_none_or(|t| t.id != c.id))
            .collect();
        // Far from us there is no copy of theirs either.
        for car in told.iter().copied().chain(theirs.filter(|c| near(c.place))) {
            unsafe { car_gaps(car, cars, &mut found) };
        }
        let told_people: Vec<&Shown> = told_people.iter().filter(|p| near(p.place)).collect();
        let mine = |id: u32| ours.iter().any(|o| o.0 == id);
        for told in &told_people {
            match people.iter().find(|p| p.0 == told.id) {
                Some((_, person)) => unsafe { person_gaps(told, *person, &mut found) },
                None if mine(told.id) => {}
                None => found.push(Found {
                    id: told.id,
                    what: "person missing",
                    text: format!(
                        "at {}, model {:x}, {}, not here",
                        spot(told.place),
                        told.model,
                        if told.dead { "dead" } else { "alive" }
                    ),
                }),
            }
        }
        let have = |id: u32, list: &[(u32, *const u8)]| list.iter().any(|c| c.0 == id);
        let cars_here = told.iter().filter(|c| have(c.id, cars)).count();
        let people_here = told_people
            .iter()
            .filter(|p| have(p.id, people) || mine(p.id))
            .count();
        self.counts = [[told.len(), cars_here], [told_people.len(), people_here]];
        let known: HashSet<*const u8> = [cars, people, ours]
            .iter()
            .flat_map(|l| l.iter().map(|e| e.1))
            .chain([scene.me, scene.body].iter().flatten().map(|p| p.person))
            .chain([scene.other])
            .collect();
        let riders: HashSet<*const u8> = unsafe { hook::everyone(PEOPLE) }
            .iter()
            .map(|p| unsafe { hook::vehicle_of(p.0) })
            .collect();
        let train = |kind, at| kind == hook::CARS && unsafe { hook::carriage(at) }.is_some();
        for (kind, what) in [(PEOPLE, "person only here"), (hook::CARS, "car only here")] {
            for (id, at) in unsafe { hook::everyone(kind) } {
                let place = place_of(&unsafe { hook::matrix(at) });
                if known.contains(&at) || !near(place) || train(kind, at) {
                    continue;
                }
                let person = kind == PEOPLE;
                let name = person.then(|| unsafe { hook::hook_world::name_of(at) });
                found.push(Found {
                    id,
                    what,
                    text: format!(
                        "at {}, {:.0} m from us, model {:x}, {}{}{}",
                        spot(place),
                        apart(place, here),
                        unsafe { hook::entity_model(at) },
                        match unsafe { hook::by_chance(at) } {
                            true => "one of the street",
                            false => "made by a script",
                        },
                        match name.flatten() {
                            Some(name) => format!(", known to the game as {name:08x}"),
                            None => String::new(),
                        },
                        match person {
                            true if !unsafe { hook::vehicle_of(id) }.is_null() => ", in a car",
                            false if riders.contains(&at) => ", somebody sits in it",
                            _ => "",
                        }
                    ),
                });
            }
        }
        self.say(found);
    }
}

/// One of the two players, for the log.
pub struct Side {
    pub who: &'static str,
    pub place: [f32; 3],
    pub heading: f32,
    pub health: u8,
    pub seat: Option<Seat>,
    pub model: u64,
    pub clock: u32,
}

/// Where both players are, the same way in both logs. `before` are their
/// places at the last look and how many seconds ago that was.
pub fn both(us: &Side, friend: &Side, before: Option<([[f32; 3]; 2], f32)>) -> String {
    let speed = |i: usize, now: [f32; 3]| match before {
        Some((places, took)) if took > 0.0 => {
            format!(", {:.1} m/s", apart(places[i], now) / took)
        }
        _ => String::new(),
    };
    let side = |i: usize, s: &Side| {
        let rides = match s.seat {
            Some((id, seat)) => format!("in car {id:x} seat {seat} model {:x}", s.model),
            None => "on foot".into(),
        };
        let clock = s.clock;
        format!(
            "{} at {}, heading {:.0}{}, health {}, {rides}, clock {:02}:{:02}:{:02}",
            s.who,
            spot(s.place),
            s.heading.to_degrees().rem_euclid(360.0),
            speed(i, s.place),
            s.health,
            clock / 3600,
            clock / 60 % 60,
            clock % 60
        )
    };
    format!(
        "we are {}; the friend is {}; {:.1} m apart, we are {:.1} m higher",
        side(0, us),
        side(1, friend),
        apart(us.place, friend.place),
        us.place[2] - friend.place[2]
    )
}

fn spot([x, y, z]: [f32; 3]) -> String {
    format!("{x:.1} {y:.1} {z:.1}")
}

/// # Safety
/// The cars are alive in this frame. In place of the game's scripts step.
unsafe fn car_gaps(told: &Car, cars: &[(u32, *const u8)], found: &mut Vec<Found>) {
    let mut add = |what, text| {
        found.push(Found {
            id: told.id,
            what,
            text,
        })
    };
    let Some((_, car)) = cars.iter().find(|c| c.0 == told.id && !c.1.is_null()) else {
        let place = spot(told.place);
        add(
            "car missing",
            format!("at {place}, model {:x}, not here", told.model),
        );
        return;
    };
    let car = *car;
    let place = place_of(&unsafe { hook::matrix(car) });
    let off = apart(place, told.place);
    if off > OFF {
        add(
            "car place",
            format!(
                "{off:.1} m off, {} there, {} here",
                spot(told.place),
                spot(place)
            ),
        );
    }
    let model = unsafe { hook::entity_model(car) };
    // Of the one in memory only the lower half is sure to be the name.
    if model as u32 != told.model as u32 {
        add(
            "car model",
            format!("{:x} there, {model:x} here", told.model),
        );
    }
    let hurt = unsafe { hook::car_hurt(hook::spare_handle(car).unwrap_or_default()) };
    if let Some(text) = hurt.and_then(|h| damage(&told.hurt, &h)) {
        add("car damage", text);
    }
    let (there, here) = (told.lamps, unsafe { hook::lamps(car) });
    if there.radio != here.radio {
        let plays = unsafe { hook::tuned(car) };
        let plays = plays.map_or("no radio".into(), |t| t.to_string());
        add(
            "car radio",
            format!("station {:08x} there, here: {plays}", there.radio),
        );
    }
    if there.engine != here.engine {
        let text = format!("runs: {} there, {} here", there.engine, here.engine);
        add("car engine", text);
    }
    if there.on != here.on || there.siren != here.siren {
        add(
            "car lamps",
            format!(
                "{:x} and siren {} there, {:x} and siren {} here",
                there.on, there.siren, here.on, here.siren
            ),
        );
    }
    let dirt = there.dirt.iter().zip(here.dirt);
    if dirt.clone().any(|(a, b)| a.abs_diff(b) > 1) {
        add(
            "car dirt",
            format!("{:?} there, {:?} here", there.dirt, here.dirt),
        );
    }
    let look = unsafe { hook::look(car) };
    let differ = told.look.iter().zip(look).enumerate();
    let differ: Vec<_> = differ
        .filter(|(_, (a, b))| **a != *b)
        .map(|(i, (a, b))| format!("{i}: {a:x}/{b:x}"))
        .collect();
    if !differ.is_empty() {
        add(
            "car looks",
            format!("there/here by place: {}", differ.join(" ")),
        );
    }
}

/// # Safety
/// See `car_gaps`.
unsafe fn person_gaps(told: &Shown, person: *const u8, found: &mut Vec<Found>) {
    let mut add = |what, text| {
        found.push(Found {
            id: told.id,
            what,
            text,
        })
    };
    let place = place_of(&unsafe { hook::matrix(person) });
    let off = apart(place, told.place);
    // Whoever rides is where their car is.
    if off > OFF && told.seat.is_none() && !told.carried {
        add(
            "person place",
            format!(
                "{off:.1} m off, {} there, {} here",
                spot(told.place),
                spot(place)
            ),
        );
    }
    let dead = unsafe { hook::dead(person) };
    if dead != told.dead {
        let text = format!("dead: {} there, {dead} here", told.dead);
        add("person alive", text);
    }
    let sits = unsafe { hook::seat_of(person) } >= -1;
    if sits != told.seat.is_some() {
        add(
            "person seat",
            format!("{:?} there, sits: {sits} here", told.seat),
        );
    }
}
