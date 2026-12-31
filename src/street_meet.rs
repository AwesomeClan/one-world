//! The two streets when the players meet and when they part. Whoever was around
//! the guest goes on: into the host's game when they meet, and by themselves
//! in the guest's game when they part. What the game made an entity for is
//! never changed. What the mod made it also takes away; what the guest's game
//! had itself it only ever lets go of.

use super::*;
use crate::car::Look;
use crate::link::Link;

/// Told from this close to the guest, and at most so many.
const BRINGS: f32 = 80.0;
const MOST_PEOPLE: usize = 12;
const MOST_CARS: usize = 6;
/// The most that the host's game holds of them, and cars among those. A mission
/// of the guest's brought 46 people at once.
const MOST_HELD: usize = 64;
const HELD_CARS: usize = 24;
/// Let go when they part, from this close.
const STAYS_NEAR: f32 = 150.0;
const MOST_FREE: usize = 30;
/// Nobody needs them any more this far away.
const GONE: f32 = 250.0;
const WAITS: Duration = Duration::from_secs(12);
/// One of the guest's that the host has no place for is told again after this.
const ANEW: Duration = Duration::from_secs(10);
/// Something that would not go is tried again after this.
const TRIES: Duration = Duration::from_secs(1);
/// The host may have them still, and says so within this.
const SAME: Duration = Duration::from_secs(3);
const DRIVES: f32 = 12.0;

/// Somebody or a car of the guest's street, for the host's game to make.
#[derive(Clone, Debug, PartialEq)]
pub struct Bring {
    /// The guest's number.
    pub key: u32,
    pub model: u64,
    pub place: [f32; 3],
    pub turn: [f32; 4],
    /// Of a car.
    pub look: Option<Look>,
    /// The guest's number of the car, and where they sit in it.
    pub seat: Option<(u32, i8)>,
    pub clothes: Clothes,
}

/// One of the guest's that waits to be a copy of the host's.
struct Kept {
    key: u32,
    handle: Handle,
    model: u64,
    car: bool,
    /// The host's number of it.
    id: Option<u32>,
    offered: bool,
    /// The host answered that it has no place for it.
    no: bool,
    since: Instant,
}

/// One that the guest's game had itself when the two streets became one. It is
/// known by the game's number for it, which nothing else ever gets: a handle
/// may not be had, and what the game says of it changes.
struct Origin {
    model: u64,
    since: Instant,
    /// When the host may be told again.
    again: Option<Instant>,
    /// A script made it here since: a car that drives by, and who sits in it.
    script: bool,
}

/// One the mod made that has to go, until it is really gone.
struct Going {
    handle: Handle,
    car: bool,
    since: Instant,
    next: Instant,
    tries: u32,
    waits: bool,
}

/// One that was a copy and lives by itself since the two parted.
struct Free {
    id: u32,
    handle: Handle,
    model: u64,
    car: bool,
}

/// The host's side: one that was asked for.
struct Making {
    number: Option<u32>,
    what: Bring,
    since: Instant,
}

/// The host's side: one that was made for the guest.
struct Held {
    key: u32,
    id: u32,
    handle: Handle,
    car: bool,
}

struct Wearing {
    handle: Handle,
    list: List,
    since: Instant,
}

#[derive(Default)]
pub(super) struct Meet {
    live: bool,
    kept: Vec<Kept>,
    free: Vec<Free>,
    making: Vec<Making>,
    held: Vec<Held>,
    wearing: Vec<Wearing>,
    checked: Option<Instant>,
    origin: HashMap<u32, Origin>,
    /// Cars with a driver that a script made here, and since when.
    passing: HashMap<u32, Instant>,
    going: Vec<Going>,
    /// Those of this game with a name, by the game's number, who are the body of
    /// the host's of that name. A script here has to do with them: they are only
    /// ever given back to it.
    stand: HashSet<u32>,
    /// Answers of the host for what is not waited for any more.
    late: Vec<(u32, u32)>,
    looked: Option<Instant>,
    counted: Option<Instant>,
}

unsafe fn alive(handle: Handle, car: bool) -> *const u8 {
    unsafe {
        match car {
            true => hook::vehicle(handle),
            false => hook::person(handle),
        }
    }
}

/// The mod has no more to do with one of the guest's own.
unsafe fn release(handle: Handle, entity: *const u8, car: bool) {
    unsafe {
        if car {
            hook::freeze(handle, false);
        } else if hook::dead(entity) {
            hook::lie_free(handle);
        } else {
            hook::release_copy(handle);
            hook::available(handle);
            let inside = hook::vehicle_of(part_number(entity));
            if inside.is_null() {
                let [_, forward, ..] = hook::matrix(entity);
                hook::wander(handle, (-forward[0]).atan2(forward[1]));
            } else if hook::seat_of(entity) == i32::from(crate::car::WHEEL) {
                hook::drive_on(handle, hook::handle(inside), DRIVES);
            }
        }
    }
}

/// One with a name goes on as this game wants it.
unsafe fn give_back(handle: Handle, entity: *const u8) {
    unsafe {
        if hook::dead(entity) {
            hook::lie_free(handle);
        } else {
            hook::release_copy(handle);
            hook::bump(handle, true);
            hook::available(handle);
        }
    }
}

impl Meet {
    /// Those of the guest's that the sweep has to leave alone.
    pub(super) fn spared(&self) -> Vec<*const u8> {
        let kept = self.kept.iter().map(|k| (k.handle, k.car));
        let free = self.free.iter().map(|f| (f.handle, f.car));
        let all = kept.chain(free);
        all.map(|(h, car)| unsafe { alive(h, car) })
            .filter(|p| !p.is_null())
            .collect()
    }

    /// Whether the guest's game had this one itself. Those are never deleted.
    pub(super) fn is_own(&self, number: u32) -> bool {
        self.origin.contains_key(&number)
    }

    unsafe fn owns(&self, entity: *const u8) -> bool {
        unsafe { hook::number(entity) }.is_some_and(|n| self.is_own(n))
    }

    /// The only way anything of the two streets goes: one of the guest's own is
    /// let go of, and what the mod made is tried until it is gone.
    ///
    /// # Safety
    /// See `refresh`.
    pub(super) unsafe fn retire(&mut self, handle: Handle, car: bool) {
        let entity = unsafe { alive(handle, car) };
        if entity.is_null() {
            return;
        }
        let number = unsafe { hook::number(entity) };
        if number.is_some_and(|n| self.stand.remove(&n)) {
            unsafe { give_back(handle, entity) };
            return;
        }
        if let Some(own) = number.and_then(|n| self.origin.get_mut(&n)) {
            own.again = Some(Instant::now() + ANEW);
            unsafe { release(handle, entity, car) };
            crate::say(&format!(
                "meet: {:x} is of this game itself: let go of, not deleted, a car: {car}",
                number.unwrap_or(0)
            ));
            return;
        }
        if self.going.iter().all(|g| g.handle != handle) {
            let now = Instant::now();
            self.going.push(Going {
                handle,
                car,
                since: now,
                next: now,
                tries: 0,
                waits: false,
            });
        }
    }

    /// Something here still has to be looked after when the street is over.
    pub(super) fn is_empty(&self) -> bool {
        self.going.is_empty() && self.free.is_empty() && self.kept.is_empty()
    }

    /// The same for the host's side.
    pub(super) fn is_done(&self) -> bool {
        self.going.is_empty()
            && self.held.is_empty()
            && self.making.is_empty()
            && self.wearing.is_empty()
    }

    /// Whether the host's game made this one for the guest.
    pub(super) fn holds(&self, id: u32) -> bool {
        self.held.iter().any(|h| h.id == id)
    }
}

impl Street {
    /// The guest's side: whoever has the same name in both games is one body
    /// here, this game's own. It does what the host's does, and what a script of
    /// this game has them for, like selling things, still works.
    ///
    /// # Safety
    /// See `refresh`.
    pub(super) unsafe fn stands(&mut self, people: &[&Shown], scene: &Scene) {
        self.models.clear();
        self.models.extend(people.iter().map(|p| (p.id, p.model)));
        if self.stands.is_empty() && self.meet.stand.is_empty() {
            return;
        }
        let stands = match scene.live {
            true => std::mem::take(&mut self.stands),
            false => Vec::new(),
        };
        // Whose body went away with this game's own doing.
        let there: HashSet<u32> = self
            .people
            .iter()
            .filter_map(|p| unsafe { hook::number(p.person) })
            .collect();
        self.meet.stand.retain(|n| there.contains(n));
        let meet = &mut self.meet;
        self.people.retain(|p| {
            let ours = unsafe { hook::number(p.person) }.is_some_and(|n| meet.stand.contains(&n));
            let stays = stands.iter().any(|s| (s.id, s.handle) == (p.id, p.handle));
            if ours && !stays {
                unsafe { meet.retire(p.handle, false) };
            }
            !ours || stays
        });
        for stand in &stands {
            let told = |p: &&Shown| p.id == stand.id && p.model == stand.model;
            let person = unsafe { hook::person(stand.handle) };
            if !people.iter().any(told)
                || person.is_null()
                || self.people.iter().any(|p| p.person == person)
                || unsafe { hook::dead(person) }
            {
                continue;
            }
            let Some(number) = (unsafe { hook::number(person) }) else {
                continue;
            };
            let copy = self.people.iter().position(|p| p.id == stand.id);
            if let Some(at) = copy {
                let p = &self.people[at];
                if p.ours.is_some() || p.borne || p.fell || p.dead || p.pulled.is_some() {
                    continue;
                }
                let copy = self.people.remove(at);
                unsafe { self.meet.retire(copy.handle, false) };
            }
            self.ordered.retain(|o| o.car || o.id != stand.id);
            self.meet.stand.insert(number);
            self.people
                .push(PersonCopy::new(stand.id, stand.handle, person, stand.model));
            crate::say(&format!(
                "world: {:x} of the friend's is our own {number:x} here, in place of a copy: {}",
                stand.id,
                copy.is_some()
            ));
        }
        self.stands = stands;
    }

    /// The guest's side, before the copies are looked through.
    ///
    /// # Safety
    /// See `refresh`.
    pub(super) unsafe fn meet(&mut self, cars: &[&Car], people: &[&Shown], scene: &Scene) {
        let was = std::mem::replace(&mut self.meet.live, scene.live);
        unsafe {
            match (was, scene.live) {
                (true, false) => self.part(scene),
                (false, true) => self.join(scene),
                _ => {}
            }
            if scene.live {
                self.offer(scene);
                self.adopt(cars, people, scene);
            }
            self.tidy(scene);
        }
    }

    /// The copies around our player go on by themselves.
    unsafe fn part(&mut self, scene: &Scene) {
        // The host's numbers mean nothing in the next game of theirs.
        let same = crate::LINK.get().is_some_and(|l| l.connected());
        self.meet.late.clear();
        for kept in std::mem::take(&mut self.meet.kept) {
            // Its own street goes on anyway, only a former copy needs a keeper.
            let entity = unsafe { alive(kept.handle, kept.car) };
            let id = kept.id.filter(|_| same);
            if !entity.is_null() && (id.is_some() || !unsafe { self.meet.owns(entity) }) {
                self.meet.free.push(Free {
                    // 0 is nobody of the host's.
                    id: id.unwrap_or(0),
                    handle: kept.handle,
                    model: kept.model,
                    car: kept.car,
                });
            }
        }
        let Some(here) = scene.here else {
            return;
        };
        let near = |e: *const u8| flat(here, place_of(&unsafe { hook::matrix(e) })) < STAYS_NEAR;
        let before = self.meet.free.len();
        let cars = std::mem::take(&mut self.cars);
        for car in cars {
            let room = self.meet.free.len() - before < MOST_FREE;
            if self.towed == Some(car.id) || !room || !near(car.vehicle) {
                self.cars.push(car);
                continue;
            }
            unsafe { hook::freeze(car.handle, false) };
            self.meet.free.push(Free {
                id: if same { car.id } else { 0 },
                handle: car.handle,
                model: car.model,
                car: true,
            });
        }
        let (mut walk, mut drive) = (0, 0);
        for one in std::mem::take(&mut self.people) {
            let room = self.meet.free.len() - before < MOST_FREE * 2;
            let inside = unsafe { hook::vehicle_of(one.own) };
            let car = self.meet.free.iter().find(|f| {
                f.car && !inside.is_null() && unsafe { hook::vehicle(f.handle) } == inside
            });
            let rides = !inside.is_null();
            if one.borne || !one.ready || !room || !near(one.person) || rides && car.is_none() {
                self.people.push(one);
                continue;
            }
            if !one.dead && !one.fell && one.ours.is_none() {
                unsafe {
                    hook::release_copy(one.handle);
                    hook::available(one.handle);
                    if let Some(car) = car {
                        if hook::seat_of(one.person) == i32::from(crate::car::WHEEL) {
                            hook::drive_on(one.handle, car.handle, DRIVES);
                            drive += 1;
                        }
                    } else {
                        let heading = one.put.as_ref().map_or(0.0, |p| p.at.1);
                        hook::wander(one.handle, heading);
                        walk += 1;
                    }
                }
            }
            self.meet.free.push(Free {
                id: if same { one.id } else { 0 },
                handle: one.handle,
                model: one.model,
                car: false,
            });
        }
        crate::say(&format!(
            "meet: we part, {} of the host's street stay here: {walk} walk on, {drive} drive on, \
             {} go",
            self.meet.free.len() - before,
            self.cars.len() + self.people.len()
        ));
    }

    /// The streets become one: whoever is here now is this game's own.
    unsafe fn join(&mut self, scene: &Scene) {
        let now = Instant::now();
        let mut not = self.taken(scene);
        for free in &self.meet.free {
            not.insert(unsafe { alive(free.handle, free.car) });
        }
        for going in &self.meet.going {
            not.insert(unsafe { alive(going.handle, going.car) });
        }
        let mut count = [0, 0];
        for kind in [hook::CARS, PEOPLE] {
            for (number, entity) in unsafe { hook::everyone(kind) } {
                // What the game makes to fill its streets, a script's or not.
                let street = (1..=5).contains(&unsafe { hook::made_for(entity) }.0);
                if !street || not.contains(&entity) || self.meet.is_own(number) {
                    continue;
                }
                count[usize::from(kind == PEOPLE)] += 1;
                let model = unsafe { hook::entity_model(entity) };
                self.meet.origin.insert(
                    number,
                    Origin {
                        model,
                        since: now,
                        again: None,
                        script: false,
                    },
                );
            }
        }
        for free in std::mem::take(&mut self.meet.free) {
            self.meet.kept.push(Kept {
                key: 0,
                handle: free.handle,
                model: free.model,
                car: free.car,
                id: Some(free.id),
                offered: false,
                no: false,
                since: now,
            });
        }
        crate::say(&format!(
            "meet: we meet, {} cars and {} people of this game are its own from now on",
            count[0], count[1]
        ));
    }

    /// Those that somebody looks after already.
    fn taken(&self, scene: &Scene) -> HashSet<*const u8> {
        let players = [scene.me, scene.body];
        let mut taken: HashSet<*const u8> = self.people.iter().map(|p| p.person).collect();
        taken.extend(self.cars.iter().map(|c| c.vehicle));
        taken.extend(players.iter().flatten().map(|p| p.person));
        taken.extend(scene.cars.iter().map(|c| c.2));
        taken.insert(scene.other);
        taken
    }

    /// A car that a script of this game made, or a menu of the guest's, is here
    /// only: it becomes one of this game's own, which the host is told of. One
    /// with nobody in it only if it does not belong to a mission: the host's game
    /// has those of its own.
    unsafe fn passing(
        &mut self,
        cars: &[(u32, *const u8)],
        people: &[(u32, *const u8)],
        taken: &HashSet<*const u8>,
        here: [f32; 3],
        now: Instant,
    ) {
        /// By then a copy of the host's is known as one.
        const SURE: Duration = Duration::from_secs(2);
        /// Whoever put it there may sit down in it, then it is told another way.
        const EMPTY: Duration = Duration::from_secs(4);
        let mut seen = HashSet::new();
        for (number, car) in cars {
            let place = place_of(&unsafe { hook::matrix(*car) });
            if taken.contains(car)
                || self.meet.is_own(*number)
                || flat(here, place) >= BRINGS
                || unsafe { hook::by_chance(*car) || hook::carriage(*car).is_some() }
            {
                continue;
            }
            let model = unsafe { hook::entity_model(*car) };
            let riders: Vec<_> = people
                .iter()
                .filter(|p| unsafe { hook::vehicle_of(p.0) } == *car)
                .collect();
            let street = |p: &&(u32, *const u8)| unsafe {
                !taken.contains(&p.1)
                    && !hook::dead(p.1)
                    && hook::hook_world::name_of(p.1).is_none()
                    && (1..=7).contains(&hook::made_for(p.1).0)
            };
            let wheel = i32::from(crate::car::WHEEL);
            let driven = riders
                .iter()
                .any(|p| unsafe { hook::seat_of(p.1) } == wheel);
            let comes = self.ordered.iter().any(|o| o.car && o.model == model);
            let empty = riders.is_empty()
                && unsafe {
                    hook::made_for(*car).0 == hook::A_SCRIPTS
                        && hook::visible(*car)
                        && !hook::is_made_by_us(*number)
                        && !hook::hook_stage::of_mission(*car)
                };
            if !(driven || empty) || comes || !riders.iter().all(street) {
                continue;
            }
            seen.insert(*number);
            let sure = if driven { SURE } else { EMPTY };
            if now - *self.meet.passing.entry(*number).or_insert(now) < sure {
                continue;
            }
            for (number, entity) in riders.iter().copied().chain([&(*number, *car)]) {
                self.meet.origin.insert(
                    *number,
                    Origin {
                        model: unsafe { hook::entity_model(*entity) },
                        since: now,
                        again: None,
                        script: true,
                    },
                );
            }
            crate::say(&format!(
                "meet: car {number:x}, model {model:016x}, with {} people, made by a script here, \
                 {:.0} m from us: the host is told of it",
                riders.len(),
                flat(here, place)
            ));
        }
        self.meet.passing.retain(|n, _| seen.contains(n));
    }

    /// Our own street is told to the host, the nearest first and before them
    /// whoever fights us, as far as there is room: a car with everyone in it.
    unsafe fn offer(&mut self, scene: &Scene) {
        const LOOKS: Duration = Duration::from_secs(1);
        const COUNTS: Duration = Duration::from_secs(60);
        if self.meet.looked.is_some_and(|t| t.elapsed() < LOOKS) {
            return;
        }
        let now = Instant::now();
        self.meet.looked = Some(now);
        let mut taken = self.taken(scene);
        taken.extend(self.meet.spared());
        let cars = unsafe { hook::everyone(hook::CARS) };
        let people = unsafe { hook::everyone(PEOPLE) };
        let there: HashSet<u32> = cars.iter().chain(&people).map(|e| e.0).collect();
        // The game itself took the others away.
        self.meet.origin.retain(|n, _| there.contains(n));
        let (Some(here), Some(me)) = (scene.here, scene.me) else {
            return;
        };
        let away = |e: *const u8| flat(here, place_of(&unsafe { hook::matrix(e) }));
        if self.meet.counted.is_none_or(|t| t.elapsed() >= COUNTS) {
            self.meet.counted = Some(now);
            let only = |list: &[(u32, *const u8)]| {
                let own = |e: &&(u32, *const u8)| self.meet.is_own(e.0) && !taken.contains(&e.1);
                let far = list.iter().filter(own).map(|e| away(e.1));
                far.fold((0, 0.0f32), |sum, far| (sum.0 + 1, sum.1.max(far)))
            };
            let ((many_cars, far_cars), (many, far)) = (only(&cars), only(&people));
            let oldest = self.meet.origin.values().map(|o| o.since.elapsed());
            crate::say(&format!(
                "meet: only in this game: {many_cars} cars up to {far_cars:.0} m away, {many} \
                 people up to {far:.0} m, the oldest for {} s; {} are asked for, {} have to go",
                oldest.max().unwrap_or_default().as_secs(),
                self.meet.kept.len(),
                self.meet.going.len()
            ));
        }
        for (key, id) in std::mem::take(&mut self.meet.late) {
            let one = cars.iter().chain(&people).find(|e| e.0 == key);
            let one = one.filter(|e| self.meet.is_own(key) && !taken.contains(&e.1));
            let handle = one.and_then(|e| unsafe { hook::spare_handle(e.1) });
            if let (Some((_, entity)), Some(handle)) = (one, handle) {
                taken.insert(*entity);
                self.meet.kept.push(Kept {
                    key,
                    handle,
                    model: unsafe { hook::entity_model(*entity) },
                    car: cars.iter().any(|c| c.0 == key),
                    id: Some(id),
                    offered: true,
                    no: false,
                    since: now,
                });
            }
        }
        unsafe { self.passing(&cars, &people, &taken, here, now) };
        let ready = |number: u32, entity: *const u8| {
            let own = self.meet.origin.get(&number);
            own.is_some_and(|o| {
                o.again.is_none_or(|t| t <= now) && o.model == unsafe { hook::entity_model(entity) }
            }) && !taken.contains(&entity)
                && (own.is_some_and(|o| o.script) || unsafe { hook::by_chance(entity) })
        };
        let alone = |number: u32, person: *const u8| {
            ready(number, person)
                && unsafe { !hook::dead(person) && hook::hook_world::name_of(person).is_none() }
        };
        let mut inside: HashMap<*const u8, Vec<(u32, *const u8)>> = HashMap::new();
        for (number, person) in &people {
            let car = unsafe { hook::vehicle_of(part_number(*person)) };
            inside.entry(car).or_default().push((*number, *person));
        }
        // Each is a car with those in it, or somebody by themselves.
        type One = (u32, *const u8);
        let mut units: Vec<(Option<One>, Vec<One>)> = Vec::new();
        for (number, car) in &cars {
            let riders = inside.get(car).cloned().unwrap_or_default();
            let ours = self.cars.iter().any(|c| c.vehicle == *car) && self.meet.is_own(*number);
            if ours {
                // The host has the car, but not everyone who sits in it.
                let left = riders.into_iter().filter(|r| alone(r.0, r.1));
                units.extend(left.map(|r| (None, vec![r])));
            } else if ready(*number, *car)
                && unsafe { hook::carriage(*car) }.is_none()
                && riders.iter().all(|r| alone(r.0, r.1))
            {
                units.push((Some((*number, *car)), riders));
            }
        }
        let on_foot = inside.remove(&std::ptr::null()).unwrap_or_default();
        let on_foot = on_foot.into_iter().filter(|p| alone(p.0, p.1));
        units.extend(on_foot.map(|p| (None, vec![p])));
        let mut units: Vec<_> = units
            .into_iter()
            .filter_map(|(car, riders)| {
                let far = away(car.or(riders.first().copied())?.1);
                let fights = |p: &One| unsafe {
                    hook::has_handle(p.1) && hook::is_after(hook::handle(p.1), me.handle)
                };
                (far < BRINGS).then(|| (!riders.iter().any(fights), far, car, riders))
            })
            .collect();
        units.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let waiting = |car: bool| self.meet.kept.iter().filter(|k| k.car == car).count();
        let (mut many_cars, mut many) = (waiting(true), waiting(false));
        let mut new = Vec::new();
        for (_, _, car, riders) in units {
            let full = many_cars + usize::from(car.is_some()) > MOST_CARS;
            if full || many + riders.len() > MOST_PEOPLE {
                continue;
            }
            let all = car.iter().map(|c| (*c, true));
            let all = all.chain(riders.iter().map(|r| (*r, false)));
            let kept: Option<Vec<Kept>> = all
                .map(|((key, entity), car)| {
                    Some(Kept {
                        key,
                        handle: unsafe { hook::spare_handle(entity) }?,
                        model: unsafe { hook::entity_model(entity) },
                        car,
                        id: None,
                        offered: false,
                        no: false,
                        since: now,
                    })
                })
                .collect();
            let Some(kept) = kept else {
                break;
            };
            many_cars += usize::from(car.is_some());
            many += riders.len();
            new.extend(kept);
        }
        if !new.is_empty() {
            let cars = new.iter().filter(|k| k.car).count();
            crate::say(&format!(
                "meet: {} people and {cars} cars of ours are told to the host",
                new.len() - cars
            ));
            self.meet.kept.extend(new);
        }
        // Told in this order: first a car, then who sits in it.
        self.meet.kept.sort_by_key(|k| !k.car);
    }

    /// Those of ours that the host has now are the copies of theirs.
    unsafe fn adopt(&mut self, cars: &[&Car], people: &[&Shown], scene: &Scene) {
        let Some(link) = crate::LINK.get() else {
            return;
        };
        let used: Vec<*const u8> = [scene.me, scene.body]
            .iter()
            .flatten()
            .map(|p| unsafe { hook::vehicle_of(part_number(p.person)) })
            .collect();
        for mut kept in std::mem::take(&mut self.meet.kept) {
            let entity = unsafe { alive(kept.handle, kept.car) };
            if entity.is_null() {
                continue;
            }
            let own = unsafe { self.meet.owns(entity) };
            if let Some(id) = kept.id {
                let told = match kept.car {
                    true => cars.iter().any(|c| c.id == id && c.model == kept.model),
                    false => people.iter().any(|p| p.id == id && p.model == kept.model),
                };
                // Made here before the host's answer came: ours takes its place,
                // unless a player or the story has to do with the other.
                let copy = match kept.car {
                    true => self.cars.iter().find(|c| c.id == id).map(|c| {
                        let busy = used.contains(&c.vehicle) || self.towed == Some(id);
                        (c.handle, c.vehicle, busy)
                    }),
                    false => self.people.iter().find(|p| p.id == id).map(|p| {
                        let busy = p.ours.is_some() || p.borne || p.fell || p.dead;
                        (p.handle, p.person, busy || p.pulled.is_some())
                    }),
                };
                if copy.is_some_and(|c| c.1 == entity) {
                    continue;
                }
                let stays = copy.is_some_and(|c| c.2 || !own || unsafe { self.meet.owns(c.1) });
                if told && !stays {
                    if let Some((handle, ..)) = copy {
                        match kept.car {
                            true => self.cars.retain(|c| c.id != id),
                            false => self.people.retain(|p| p.id != id),
                        }
                        unsafe { self.meet.retire(handle, kept.car) };
                    }
                    self.ordered.retain(|o| o.id != id);
                    match kept.car {
                        true => self.cars.push(CarCopy {
                            id,
                            handle: kept.handle,
                            vehicle: entity,
                            model: kept.model,
                            frozen: false,
                            put: None,
                        }),
                        false => {
                            self.people
                                .push(PersonCopy::new(id, kept.handle, entity, kept.model))
                        }
                    }
                    crate::say(&format!(
                        "meet: the host's {id:x} is the one we had already, in place of a copy: {}",
                        copy.is_some()
                    ));
                    continue;
                }
                if !kept.offered && kept.since.elapsed() >= SAME {
                    // The host has let it go meanwhile: they get ours.
                    (kept.id, kept.since) = (None, Instant::now());
                }
            }
            if kept.id.is_none() && !kept.offered {
                kept.offered = true;
                kept.since = Instant::now();
                kept.key = unsafe { hook::number(entity) }.unwrap_or(kept.key);
                let matrix = unsafe { hook::matrix(entity) };
                let inside = match kept.car {
                    true => std::ptr::null(),
                    false => unsafe { hook::vehicle_of(part_number(entity)) },
                };
                let seat = (!inside.is_null())
                    .then(|| unsafe { hook::number(inside).zip(seat(entity)) })
                    .flatten();
                link.tell(&crate::fight::Event::Bring(Box::new(Bring {
                    key: kept.key,
                    model: kept.model,
                    place: place_of(&matrix),
                    turn: turn_of(&matrix),
                    look: kept.car.then(|| unsafe { hook::look(entity) }),
                    seat,
                    clothes: match kept.car {
                        true => Clothes::default(),
                        false => unsafe { hook::worn(kept.handle) }.unwrap_or_default(),
                    },
                })));
            }
            if kept.no || kept.offered && kept.since.elapsed() >= WAITS {
                crate::say(&format!(
                    "meet: the host has no {:x}, it said so: {}, and it is this game's own: {own}",
                    kept.key, kept.no
                ));
                if !own {
                    unsafe { self.meet.retire(kept.handle, kept.car) };
                } else if let Some(origin) =
                    unsafe { hook::number(entity) }.and_then(|n| self.meet.origin.get_mut(&n))
                {
                    // It stays, and the host is told again.
                    origin.again = Some(Instant::now() + ANEW);
                }
                continue;
            }
            self.meet.kept.push(kept);
        }
    }

    /// The host made one of ours, or could not: 0.
    pub fn brought(&mut self, key: u32, id: u32) {
        const MOST_LATE: usize = 64;
        let mine = |k: &&mut Kept| k.offered && k.key == key;
        if let Some(kept) = self.meet.kept.iter_mut().find(mine) {
            // Told of in a moment.
            (kept.id, kept.no) = ((id != 0).then_some(id), id == 0);
            kept.since = Instant::now();
        } else if id != 0 && self.meet.late.len() < MOST_LATE {
            self.meet.late.push((key, id));
        }
    }

    /// Those that live by themselves are the mod's to take away, if it made them.
    unsafe fn tidy(&mut self, scene: &Scene) {
        const LOOKS: Duration = Duration::from_secs(1);
        if self.meet.checked.is_some_and(|t| t.elapsed() < LOOKS) {
            return;
        }
        self.meet.checked = Some(Instant::now());
        let Some(me) = scene.me else {
            return;
        };
        let here = place_of(&unsafe { hook::matrix(me.person) });
        for free in std::mem::take(&mut self.meet.free) {
            let entity = unsafe { alive(free.handle, free.car) };
            if entity.is_null() {
                continue;
            }
            if flat(here, place_of(&unsafe { hook::matrix(entity) })) < GONE {
                self.meet.free.push(free);
            } else if !unsafe { self.meet.owns(entity) } {
                unsafe { self.meet.retire(free.handle, free.car) };
            }
        }
    }

    /// Takes away what the mod made and does not need any more: people first,
    /// and a car only when nobody at all is in it and it pulls nothing that is
    /// not the mod's. Each is looked after until the game has it no more.
    ///
    /// # Safety
    /// See `refresh`. `players` are the people of the two players here.
    pub(super) unsafe fn clear(&mut self, players: &[*const u8]) {
        const LOOKS: Duration = Duration::from_millis(250);
        if self.meet.going.is_empty() {
            return;
        }
        let now = Instant::now();
        let car_of = |p: *const u8| unsafe { hook::vehicle_of(part_number(p)) };
        let used: Vec<*const u8> = players
            .iter()
            .filter(|p| !p.is_null())
            .map(|p| car_of(*p))
            .filter(|c| !c.is_null())
            .collect();
        let mut made: Vec<*const u8> = self.cars.iter().map(|c| c.vehicle).collect();
        let held = self.meet.held.iter().map(|h| (h.handle, h.car));
        let free = self.meet.free.iter().map(|f| (f.handle, f.car));
        let going = self.meet.going.iter().map(|g| (g.handle, g.car));
        let cars = held.chain(free).chain(going).filter(|e| e.1);
        made.extend(cars.map(|(h, _)| unsafe { hook::vehicle(h) }));
        // One of the guest's own is none of the mod's, copy or not.
        made.retain(|c| !c.is_null() && !unsafe { self.meet.owns(*c) });
        for car in [false, true] {
            let due = |g: &Going| g.car == car && g.next <= now;
            if !self.meet.going.iter().any(due) {
                continue;
            }
            let (mut inside, mut pulls) = (Vec::new(), Vec::new());
            if car {
                let people = unsafe { hook::everyone(PEOPLE) }.into_iter();
                inside.extend(people.map(|p| car_of(p.1)));
                // Only one with a handle was ever told to pull something, or
                // is asked what it pulls.
                for (_, one) in unsafe { hook::everyone(hook::CARS) } {
                    if made.contains(&one) || unsafe { hook::has_handle(one) } {
                        let behind = unsafe { hook::towed(hook::handle(one)) };
                        if !behind.is_null() {
                            pulls.push((one, behind));
                        }
                    }
                }
            }
            self.meet.going.retain_mut(|going| {
                if going.car != car {
                    return true;
                }
                let entity = unsafe { alive(going.handle, car) };
                if entity.is_null() {
                    if going.tries > 1 || going.waits {
                        crate::say(&format!(
                            "meet: {:x?} is gone after {} tries",
                            going.handle, going.tries
                        ));
                    }
                    return false;
                }
                if car && used.contains(&entity) {
                    crate::say("meet: a player has a car that was to go: it is theirs now");
                    unsafe { hook::freeze(going.handle, false) };
                    return false;
                }
                if going.next > now {
                    return true;
                }
                let strange = |c: &*const u8| !made.contains(c);
                let linked = pulls.iter().any(|(one, behind)| {
                    *one == entity && strange(behind) || *behind == entity && strange(one)
                });
                let ridden = inside.contains(&entity);
                if ridden || linked {
                    going.next = now + LOOKS;
                    if !std::mem::replace(&mut going.waits, true) {
                        unsafe { hook::freeze(going.handle, false) };
                        crate::say(&format!(
                            "meet: car {:x?} has to wait, somebody is in it: {ridden}, it hangs \
                             on one that is not the mod's: {linked}",
                            going.handle
                        ));
                    }
                    return true;
                }
                going.tries += 1;
                going.next = now + TRIES;
                let said = unsafe {
                    match car {
                        true => hook::remove_car(entity),
                        false => hook::remove_person(entity),
                    }
                };
                if going.tries == 3 || going.tries % 60 == 0 {
                    crate::say(&format!(
                        "meet: {:x?}, a car: {car}, does not go: {} tries in {} s, the game said \
                         {said}, made for and held by a script: {:?}",
                        going.handle,
                        going.tries,
                        going.since.elapsed().as_secs(),
                        unsafe { hook::made_for(entity) }
                    ));
                }
                true
            });
        }
    }

    /// One of the cars that the players had.
    ///
    /// # Safety
    /// See `refresh`.
    pub unsafe fn retire_car(&mut self, car: Handle) {
        unsafe { self.meet.retire(car, true) };
    }

    /// The host's side: the guest had this around them.
    /// Every time it is told there is an answer, and for the same one the same.
    pub fn bring(&mut self, what: Bring) {
        let answer = |id: u32| {
            if let Some(link) = crate::LINK.get() {
                link.tell(&crate::fight::Event::Brought(what.key, id));
            }
        };
        self.meet
            .held
            .retain(|h| h.key != what.key || !unsafe { alive(h.handle, h.car) }.is_null());
        if let Some(held) = self.meet.held.iter().find(|h| h.key == what.key) {
            answer(held.id);
            return;
        }
        if self.meet.making.iter().any(|m| m.what.key == what.key) {
            // The answer comes when it is made.
            return;
        }
        let there = self.meet.held.iter().map(|h| h.car);
        let there = there.chain(self.meet.making.iter().map(|m| m.what.look.is_some()));
        let (cars, all) = there.fold((0, 0), |n, car| (n.0 + usize::from(car), n.1 + 1));
        // A car only with room for those in it.
        let full = match what.look.is_some() {
            true => cars >= HELD_CARS || all + 8 > MOST_HELD,
            false => all >= MOST_HELD,
        };
        if full {
            crate::say(&format!(
                "meet: no room for the friend's {:x}, {cars} cars and {all} in all",
                what.key
            ));
            answer(0);
            return;
        }
        self.meet.making.push(Making {
            number: None,
            what,
            since: Instant::now(),
        });
    }

    /// The host's side, one frame.
    ///
    /// # Safety
    /// See `refresh`.
    pub(super) unsafe fn host_meets(&mut self, link: &Link, who: &Players) {
        if !link.connected() {
            // The guest's numbers are others the next time.
            self.meet.making.clear();
            self.meet.held.iter_mut().for_each(|h| h.key = 0);
        }
        unsafe {
            self.make(link);
            self.put_on();
            self.let_go(who);
            let players = [who.not[0], who.not[1]].map(|p| p as *const u8);
            self.clear(&players);
        }
    }

    unsafe fn make(&mut self, link: &Link) {
        /// Another car stands there.
        const TAKEN: f32 = 4.0;
        let at_once = if BackgroundRequests::low() { 1 } else { 3 };
        let mut made: Vec<_> = hook::made_street_cars()
            .into_iter()
            .map(|m| (m, true))
            .collect();
        made.extend(hook::made_street_people().into_iter().map(|m| (m, false)));
        for ((number, handle), car) in made {
            let at = self
                .meet
                .making
                .iter()
                .position(|m| m.number == Some(number) && m.what.look.is_some() == car);
            let Some(at) = at else {
                unsafe { self.meet.retire(handle, car) };
                continue;
            };
            let what = self.meet.making.swap_remove(at).what;
            let entity = unsafe { alive(handle, car) };
            let id = match entity.is_null() {
                true => None,
                false => unsafe { hook::number(entity) },
            };
            let Some(id) = id else {
                link.tell(&crate::fight::Event::Brought(what.key, 0));
                continue;
            };
            if !car {
                unsafe { self.set_out(handle, &what) };
            }
            self.meet.held.push(Held {
                key: what.key,
                id,
                handle,
                car,
            });
            crate::say(&format!(
                "meet: the friend's {:x} is {id:x} here, a car: {car}",
                what.key
            ));
            link.tell(&crate::fight::Event::Brought(what.key, id));
        }
        if self.meet.making.is_empty() {
            return;
        }
        let full = self.meet.held.len() >= MOST_HELD;
        // Those of the guest's stand to each other as they do over there.
        let theirs: HashSet<u32> = self.meet.held.iter().map(|h| h.id).collect();
        let cars: Vec<[f32; 3]> = unsafe { hook::everyone(hook::CARS) }
            .into_iter()
            .filter(|c| !theirs.contains(&c.0))
            .map(|c| place_of(&unsafe { hook::matrix(c.1) }))
            .collect();
        let waits: HashSet<u32> = self
            .meet
            .making
            .iter()
            .filter(|m| m.what.look.is_some())
            .map(|m| m.what.key)
            .collect();
        let there: HashSet<u32> = self.meet.held.iter().map(|h| h.key).collect();
        let mut on_the_way = self
            .meet
            .making
            .iter()
            .filter(|m| m.number.is_some())
            .count();
        let number = &mut self.number;
        self.meet.making.retain_mut(|one| {
            let what = &one.what;
            let late = one.since.elapsed() >= LATE;
            let car = what.look.is_some();
            let blocked = car
                && one.number.is_none()
                && cars
                    .iter()
                    .any(|c| crate::skeleton::apart(*c, what.place) < TAKEN);
            // Their car did not come: nobody is left standing in the road.
            let left = what
                .seat
                .is_some_and(|s| !waits.contains(&s.0) && !there.contains(&s.0));
            let blocked = blocked || left && one.number.is_none();
            if late || full && one.number.is_none() || blocked {
                crate::say(&format!(
                    "meet: the friend's {:x} does not come here: late {late}, full {full}, \
                     something is there {blocked}",
                    what.key
                ));
                link.tell(&crate::fight::Event::Brought(what.key, 0));
                return false;
            }
            // First the car, then who sits in it.
            let rides = what.seat.is_some_and(|s| waits.contains(&s.0));
            if one.number.is_some() || on_the_way >= at_once || rides || !self.requests.available()
            {
                return true;
            }
            let next = number.wrapping_add(1);
            let sent = match what.look {
                Some(look) => {
                    let [_, forward, ..] = crate::car::moved(&[[0.0; 4]; 4], what.place, what.turn);
                    let car = Car {
                        id: 0,
                        model: what.model,
                        place: what.place,
                        turn: what.turn,
                        look,
                        hurt: Default::default(),
                        lamps: Default::default(),
                    };
                    let heading = (-forward[0]).atan2(forward[1]);
                    unsafe { hook::order_street_car(next, &car, heading) }
                }
                None if unsafe { hook::model_loaded(what.model) } => unsafe {
                    hook::order_street_person(next, what.model, what.place)
                },
                None => {
                    unsafe { self.requests.request(what.model) };
                    false
                }
            };
            if sent {
                self.requests.mark();
                *number = next;
                one.number = Some(next);
                on_the_way += 1;
            }
            true
        });
    }

    /// Somebody of the guest's goes on here with what they did there.
    unsafe fn set_out(&mut self, handle: Handle, what: &Bring) {
        let car = what
            .seat
            .and_then(|(key, seat)| Some((self.meet.held.iter().find(|h| h.key == key)?, seat)));
        unsafe {
            hook::available(handle);
            match car {
                Some((car, seat)) => {
                    hook::sit(handle, car.handle, seat);
                    if seat == crate::car::WHEEL {
                        hook::drive_on(handle, car.handle, DRIVES);
                    }
                }
                None => {
                    let [_, forward, ..] = crate::car::moved(&[[0.0; 4]; 4], what.place, what.turn);
                    hook::wander(handle, (-forward[0]).atan2(forward[1]));
                }
            }
            if !what.clothes.items.is_empty()
                && let Some(list) = hook::build(&what.clothes)
            {
                self.meet.wearing.push(Wearing {
                    handle,
                    list,
                    since: Instant::now(),
                });
            }
        }
    }

    unsafe fn put_on(&mut self) {
        if self.meet.wearing.is_empty() {
            return;
        }
        let ours: Vec<List> = self.meet.wearing.iter().map(|w| w.list).collect();
        for (list, what) in hook::dressing(|l| ours.contains(&l)) {
            let Some(at) = self.meet.wearing.iter().position(|w| w.list == list) else {
                continue;
            };
            let person = unsafe { hook::person(self.meet.wearing[at].handle) };
            let ready = what == Dressing::Ready && !person.is_null();
            if ready && unsafe { hook::wear(person, list) } {
                continue;
            }
            self.meet.wearing.swap_remove(at);
            unsafe { hook::end_list(list) };
        }
        self.meet.wearing.retain(|w| {
            let stays = w.since.elapsed() < LATE;
            if !stays {
                unsafe { hook::end_list(w.list) };
            }
            stays
        });
    }

    /// The host's side: far from both players they go.
    unsafe fn let_go(&mut self, who: &Players) {
        const LOOKS: Duration = Duration::from_secs(1);
        if self.meet.held.is_empty() || self.meet.checked.is_some_and(|t| t.elapsed() < LOOKS) {
            return;
        }
        self.meet.checked = Some(Instant::now());
        let spots: Vec<[f32; 3]> = [who.here, who.friend].into_iter().flatten().collect();
        if spots.is_empty() {
            return;
        }
        let used: Vec<*const u8> = who.not[..2]
            .iter()
            .map(|p| *p as *const u8)
            .filter(|p| !p.is_null())
            .map(|p| unsafe { hook::vehicle_of(part_number(p)) })
            .collect();
        let lent: HashSet<u32> = self.lent.keys().copied().collect();
        for held in std::mem::take(&mut self.meet.held) {
            let entity = unsafe { alive(held.handle, held.car) };
            // Whatever a player took is theirs from now on.
            if entity.is_null() || held.car && used.contains(&entity) {
                continue;
            }
            let place = place_of(&unsafe { hook::matrix(entity) });
            if lent.contains(&held.id) || spots.iter().any(|s| flat(*s, place) < GONE) {
                self.meet.held.push(held);
            } else {
                crate::say(&format!("meet: {:x} is far from both, it goes", held.id));
                unsafe { self.meet.retire(held.handle, held.car) };
            }
        }
    }
}
