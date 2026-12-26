//! Two players in one world. The friend is the other main character here: their
//! body is moved to the friend's place every frame and takes their pose. The
//! host decides who plays whom; the guest always gets the other one.
//!
//! F6 turns it on and off, F7 goes to the friend, F8 gets into their car.

pub mod car;
pub mod garage;
pub mod hook;
pub mod link;
pub mod playback;
pub mod saves;
pub mod seal;
pub mod setup;
pub mod skeleton;
pub mod wire;

use car::{Car, Seat};
use garage::{Garage, Someone, Work};
use link::Link;
use skeleton::{Body, Bone, Skeleton, Source};
use std::ffi::c_void;
use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};
use wire::Player;

/// Farther away the friend is not shown: nothing is loaded there.
const IN_SIGHT: f32 = 150.0;
/// Moves from here on are another kind for the game.
const FAR: f32 = 20.0;
/// A player not drawn for this long is somewhere between two places.
const FRESH: Duration = Duration::from_millis(500);
/// How long a change of characters or a new body may take before asking again.
const PATIENCE: Duration = Duration::from_secs(8);
/// How far the clocks may be apart, in seconds of the game's day.
const CLOCK_APART: u32 = 90;

static ON: AtomicBool = AtomicBool::new(false);
/// This side decides who plays whom and what time it is.
static HOST: AtomicBool = AtomicBool::new(false);
static MODULE: AtomicUsize = AtomicUsize::new(0);
static STATE: Mutex<Option<State>> = Mutex::new(None);
static LINK: OnceLock<Link> = OnceLock::new();

/// The body that is the friend here.
struct Target {
    id: u32,
    handle: hook::Handle,
    /// Where the last move put them.
    put: Option<([f32; 3], f32)>,
    pose: Source,
}

/// A pose in place of the game's.
struct Posed {
    skeleton: usize,
    own: Vec<Bone>,
    written: Vec<Bone>,
}

/// Smallest things kept about a row of distances.
#[derive(Default)]
struct Spread {
    count: u32,
    sum: f32,
    most: f32,
}

impl Spread {
    fn add(&mut self, v: f32) {
        self.count += 1;
        self.sum += v;
        self.most = self.most.max(v);
    }
}

impl std::fmt::Display for Spread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mean = self.sum / self.count.max(1) as f32;
        write!(f, "{mean:.3} on average, {:.3} at most", self.most)
    }
}

#[derive(Default)]
struct Counts {
    steps: u32,
    moved: u32,
    /// From where they were put to where they are drawn.
    drawn: Spread,
    drawn_turned: Spread,
    /// How far the friend goes from frame to frame.
    stride: Spread,
    /// Frames in a car.
    seated: u32,
    posed: u32,
    other_body: u32,
    errors: u32,
}

#[derive(Default)]
struct State {
    /// The player's place, and when it was drawn.
    player: Option<([f32; 3], Instant)>,
    /// The player went out for this frame.
    sent: bool,
    played: u32,
    clock: u32,
    /// Our car and seat, for the friend.
    car: Option<Car>,
    seat: Option<Seat>,
    target: Option<Target>,
    posed: Option<Posed>,
    counts: Counts,
    asked_switch: Option<Instant>,
    /// Since when both are there and a character is played.
    ready: Option<Instant>,
    asked_body: Option<Instant>,
    set_clock: Option<Instant>,
    /// Why the friend is not to be seen, for the log.
    hidden: &'static str,
}

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn failed() {
    ON.store(false, Ordering::Relaxed);
    JOIN.store(2, Ordering::Relaxed);
    state().get_or_insert_default().counts.errors += 1;
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn degrees_apart(a: f32, b: f32) -> f32 {
    let turn = (a - b).rem_euclid(std::f32::consts::TAU);
    turn.min(std::f32::consts::TAU - turn).to_degrees()
}

/// The id of an entity that is a person.
unsafe fn person_id(entity: *const u8) -> Option<u32> {
    let (kind, id) = unsafe {
        (
            entity.add(0x30).read(),
            entity.add(0x9C).cast::<u32>().read(),
        )
    };
    (kind == 3 && id & 0x3E_0000 == 0x6_0000).then_some(id)
}

unsafe fn place_of(entity: *const u8) -> [f32; 3] {
    skeleton::metres(unsafe { entity.add(0x70).cast::<[f32; 4]>().read() })
}

/// As the game works it out in `0x440D80`, in radians.
unsafe fn heading_of(entity: *const u8) -> f32 {
    let [y, x] = [0x44, 0x54].map(|at| unsafe { entity.add(at).cast::<f32>().read() });
    y.atan2(x)
}

/// In place of the game's function: one entity, about to be drawn.
unsafe extern "system" fn drawn(drawable: *const u8, flags: u8) {
    if !drawable.is_null() && std::panic::catch_unwind(|| unsafe { look(drawable) }).is_err() {
        failed();
    }
    unsafe { hook::draw(drawable, flags) }
}

unsafe fn look(drawable: *const u8) {
    let on = ON.load(Ordering::Relaxed);
    let mut guard = state();
    let st = guard.get_or_insert_default();
    if !on && st.posed.is_none() {
        return;
    }
    let at = unsafe { hook::skeleton(drawable) };
    let Some(skel) = (unsafe { Skeleton::read(at) }) else {
        return;
    };
    // The skeleton points at the matrix inside its entity.
    let entity = unsafe { skel.parent.sub(0x40) };
    let Some(id) = (unsafe { person_id(entity) }) else {
        return;
    };
    let place = unsafe { place_of(entity) };
    if unsafe { hook::is_player(id) } {
        if on
            && !std::mem::replace(&mut st.sent, true)
            && let Some(link) = LINK.get()
        {
            link.send(Player {
                place,
                heading: unsafe { heading_of(entity) },
                car: st.car,
                seat: st.seat,
                character: st.played,
                clock: st.clock,
                body: Source {
                    pose: unsafe { skel.pose() },
                    slots: unsafe { skel.slots() },
                    base_bones: skel.base_bones,
                },
            });
        }
        st.player = Some((place, Instant::now()));
        // Someone who became the player keeps the game's pose.
        st.posed.take_if(|p| p.skeleton == at as usize);
        return;
    }

    let target = st.target.as_ref().filter(|t| on && t.id == id);
    if let Some((put, turned)) = target.and_then(|t| t.put) {
        st.counts.drawn.add(flat(put, place));
        st.counts
            .drawn_turned
            .add(degrees_apart(turned, unsafe { heading_of(entity) }));
    }
    let posed = st.posed.take_if(|p| p.skeleton == at as usize);
    if posed.is_none() && target.is_none() {
        return;
    }
    let now = unsafe { skel.pose() };
    // Still the last write: the game made no new pose, use the old one.
    let own = match posed {
        Some(p) if skeleton::same(&p.written, &now) => p.own,
        _ => now,
    };
    let Some(target) = target else {
        unsafe { skel.write(&own) };
        return;
    };
    let (slots, parents) = unsafe { (skel.slots(), skel.parents()) };
    let body = Body {
        pose: &own,
        slots: &slots,
        parents: &parents,
        base_bones: skel.base_bones,
    };
    match skeleton::transfer(&body, &target.pose) {
        Some(t) => {
            unsafe { skel.write(&t.pose) };
            st.counts.posed += 1;
            st.posed = Some(Posed {
                skeleton: at as usize,
                own,
                written: t.pose,
            });
        }
        None => {
            unsafe { skel.write(&own) };
            st.counts.other_body += 1;
        }
    }
}

/// The game opened its saves: from now on they stay as they are.
static SAVES_OPEN: Mutex<bool> = Mutex::new(false);
/// Nothing newer is on its way from the host.
static SAVES_SETTLED: AtomicBool = AtomicBool::new(false);
/// The longest the game's start is held for the host's save.
const HOLD: Duration = Duration::from_secs(20);

/// In place of the game's set-up of its saves.
unsafe extern "system" fn before_saves() {
    let start = Instant::now();
    while !SAVES_SETTLED.load(Ordering::Acquire) && start.elapsed() < HOLD {
        std::thread::sleep(Duration::from_millis(10));
    }
    *SAVES_OPEN.lock().unwrap_or_else(PoisonError::into_inner) = true;
    say(&format!(
        "the game opens its saves, held for {:.1} s",
        start.elapsed().as_secs_f32()
    ));
    unsafe { hook::saves() }
}

/// How far joining by itself has come: 0 waits for both, 1 is on, 2 is done.
static JOIN: AtomicU32 = AtomicU32::new(0);
/// After loading, before anything is done by itself.
const CALM: Duration = Duration::from_secs(5);
/// Closer than this there is nowhere to go.
const TOGETHER: f32 = 15.0;

/// Turns the mod on when both are there, then takes the guest to the host.
unsafe fn join() {
    let stage = JOIN.load(Ordering::Relaxed);
    let Some(link) = LINK.get().filter(|_| stage < 2) else {
        return;
    };
    let ready = match stage {
        0 => link.connected() && hook::other_than(unsafe { hook::played() }).is_some(),
        _ => link.friend().is_some_and(|f| f.seat.is_none()),
    };
    let mut guard = state();
    let st = guard.get_or_insert_default();
    let here = st.player.filter(|p| p.1.elapsed() < FRESH).map(|p| p.0);
    if !ready || (stage == 1 && here.is_none()) {
        st.ready = None;
        return;
    }
    if st.ready.get_or_insert_with(Instant::now).elapsed() < CALM {
        return;
    }
    st.ready = None;
    drop(guard);
    if stage == 0 {
        JOIN.store(1, Ordering::Relaxed);
        ON.store(true, Ordering::Relaxed);
        say("on by itself: you are both there");
        return;
    }
    JOIN.store(2, Ordering::Relaxed);
    let apart = link.friend().zip(here).map(|(f, h)| flat(f.place, h));
    if !HOST.load(Ordering::Relaxed) && apart.is_some_and(|a| a > TOGETHER) {
        say("joining the friend");
        ORDERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Order::Friend);
    }
}

/// In place of the game's step: its scripts, then ours, so ours is the last word.
unsafe extern "system" fn after_scripts() {
    unsafe { hook::scripts() };
    let own = || unsafe {
        join();
        orders();
    };
    if std::panic::catch_unwind(own).is_err() {
        failed();
    }
    // Our lock is free again before any of the game's functions run: those may
    // draw someone at once.
    match std::panic::catch_unwind(|| unsafe { next_steps() }) {
        Ok(steps) => {
            for step in steps {
                unsafe { step.run() };
            }
        }
        Err(_) => failed(),
    }
}

enum Step {
    Move {
        person: *const u8,
        to: [f32; 3],
        heading: f32,
        far: bool,
    },
    Protect(hook::Handle, bool),
    Car(Work),
    Bring(usize),
    Switch(u32),
    Clock(u32),
}

impl Step {
    /// # Safety
    /// In the frame it was made in, in place of the game's scripts step.
    unsafe fn run(self) {
        unsafe {
            match self {
                Step::Move {
                    person,
                    to,
                    heading,
                    far,
                } => hook::place(person, to, heading, far),
                Step::Protect(who, on) => hook::protect(who, on),
                Step::Car(work) => work.run(),
                Step::Bring(character) => hook::bring(character),
                Step::Switch(name) => {
                    say(&format!("changing to {}", name_of(name)));
                    hook::switch(name);
                }
                Step::Clock(clock) => hook::set_clock(clock),
            }
        }
    }
}

fn name_of(character: u32) -> &'static str {
    match character {
        hook::JASON => "Jason",
        hook::LUCIA => "Lucia",
        _ => "someone else",
    }
}

/// Seconds between two times of day, the short way round.
pub fn clock_apart(a: u32, b: u32) -> u32 {
    let apart = a.abs_diff(b) % wire::DAY;
    apart.min(wire::DAY - apart)
}

fn waited(since: &mut Option<Instant>) -> bool {
    let ready = since.is_none_or(|t| t.elapsed() >= PATIENCE);
    if ready {
        *since = Some(Instant::now());
    }
    ready
}

/// Only the scripts step takes it, so the game may draw meanwhile.
static GARAGE: Mutex<Option<Garage>> = Mutex::new(None);

unsafe fn share_cars(
    me: Option<Someone>,
    body: Option<Someone>,
    friend: Option<&Player>,
) -> garage::Shared {
    let mut garage = GARAGE.lock().unwrap_or_else(PoisonError::into_inner);
    let host = HOST.load(Ordering::Relaxed);
    let shared = unsafe {
        garage
            .get_or_insert_default()
            .step(host, me, body, friend, IN_SIGHT)
    };
    for line in &shared.news {
        say(&format!("cars: {line}"));
    }
    shared
}

/// # Safety
/// In place of the game's scripts step; null or a living entity.
unsafe fn someone(person: *const u8) -> Option<Someone> {
    if person.is_null() {
        return None;
    }
    let id = unsafe { person_id(person) }?;
    let handle = unsafe { hook::handle(person) };
    Some(Someone { person, id, handle })
}

unsafe fn next_steps() -> Vec<Step> {
    let mut steps = Vec::new();
    if !ON.load(Ordering::Relaxed) {
        let left = GARAGE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|g| !g.is_empty());
        if left {
            // Copies go away, but not from under anyone.
            let facts = unsafe { hook::facts() };
            let [me, body] = [facts.me, facts.person].map(|p| unsafe { someone(p as _) });
            let cars = unsafe { share_cars(me, body, None) };
            steps.extend(cars.work.into_iter().map(Step::Car));
        }
        let before = state().get_or_insert_default().target.take();
        steps.extend(before.map(|t| Step::Protect(t.handle, false)));
        return steps;
    }
    let facts = unsafe { hook::facts() };
    let friend = LINK.get().and_then(Link::friend);
    let person = facts.person as *const u8;
    let id = if person.is_null() {
        None
    } else {
        unsafe { person_id(person) }
    };
    let handle = id.map(|_| unsafe { hook::handle(person) });
    let me = unsafe { someone(facts.me as *const u8) };
    // The body of the one the friend plays, not of someone else.
    let fits = |f: &&Player| hook::other_than(facts.played) == Some(f.character);
    let body = unsafe { someone(person) }
        .filter(|b| friend.as_ref().is_some_and(|f| fits(&f)) && !unsafe { hook::is_player(b.id) });
    let cars = unsafe { share_cars(me, body, friend.as_ref()) };
    steps.extend(cars.work.into_iter().map(Step::Car));

    let mut guard = state();
    let st = guard.get_or_insert_default();
    st.sent = false;
    st.played = facts.played;
    st.clock = facts.clock;
    (st.car, st.seat) = (cars.car, cars.seat);
    st.counts.steps += 1;

    if let Some(friend) = &friend
        && !HOST.load(Ordering::Relaxed)
    {
        // The host has our character: ours is the other one now.
        if friend.character == facts.played
            && facts.available
            && let Some(other) = hook::other_than(facts.played)
            && waited(&mut st.asked_switch)
        {
            steps.push(Step::Switch(other));
        }
        if clock_apart(friend.clock, facts.clock) > CLOCK_APART && waited(&mut st.set_clock) {
            steps.push(Step::Clock(friend.clock));
        }
    }

    let here = st.player.filter(|p| p.1.elapsed() < FRESH).map(|p| p.0);
    let shown = match (friend, here) {
        (None, _) => Err("nothing comes from the friend"),
        (_, None) => Err("you are not in the world"),
        (Some(f), _) if hook::other_than(facts.played) != Some(f.character) => {
            Err("you both play the same character")
        }
        (Some(f), Some(here)) if flat(f.place, here) > IN_SIGHT => {
            Err("the friend is far away, F7 goes there")
        }
        (Some(f), _) => match (id, handle) {
            (Some(id), Some(handle)) if !unsafe { hook::is_player(id) } => Ok((f, id, handle)),
            _ => {
                if facts.character != 0 && waited(&mut st.asked_body) {
                    steps.push(Step::Bring(facts.character));
                }
                Err("the game has no body for the friend yet")
            }
        },
    };

    let before = st.target.take();
    let same = shown
        .as_ref()
        .is_ok_and(|s| before.as_ref().is_some_and(|t| t.id == s.1));
    if let Some(t) = before.as_ref().filter(|_| !same) {
        steps.push(Step::Protect(t.handle, false));
    }
    match shown {
        Err(why) => st.hidden = why,
        Ok((friend, id, handle)) => {
            st.hidden = "";
            if !same {
                steps.push(Step::Protect(handle, true));
            }
            if let Some((put, _)) = before.filter(|_| same).and_then(|t| t.put) {
                st.counts.stride.add(flat(put, friend.place));
            }
            let from = unsafe { place_of(person) };
            st.counts.moved += 1;
            // Their car takes them along.
            if cars.seated {
                st.counts.seated += 1;
            } else {
                steps.push(Step::Move {
                    person,
                    to: friend.place,
                    heading: friend.heading,
                    far: flat(from, friend.place) >= FAR
                        || (from[2] - friend.place[2]).abs() >= FAR,
                });
            }
            st.target = Some(Target {
                id,
                handle,
                put: (!cars.seated).then_some((friend.place, friend.heading)),
                pose: friend.body,
            });
        }
    }
    steps
}

/// What `one-world.txt` asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    On(bool),
    /// The hour of the day.
    Time(u32),
    Go([f32; 3]),
    /// To the friend.
    Friend,
    /// Into the friend's car.
    Ride,
}

pub fn read_order(line: &str) -> Option<Order> {
    fn number<T: std::str::FromStr>(words: &mut std::str::SplitWhitespace) -> Option<T> {
        words.next()?.parse().ok()
    }
    let mut words = line.split_whitespace();
    let order = match words.next()? {
        "on" => Order::On(true),
        "off" => Order::On(false),
        "time" => Order::Time(number(&mut words).filter(|h| *h < 24)?),
        "go" => {
            let mut to = [0f32; 3];
            for v in &mut to {
                *v = number(&mut words).filter(|v: &f32| v.abs() < 30_000.0)?;
            }
            Order::Go(to)
        }
        "friend" => Order::Friend,
        "ride" => Order::Ride,
        _ => return None,
    };
    words.next().is_none().then_some(order)
}

static ORDERS: Mutex<Vec<Order>> = Mutex::new(Vec::new());
/// Since when the player is on the way to another place.
static TRAVEL: Mutex<Option<Instant>> = Mutex::new(None);

unsafe fn orders() {
    let list = std::mem::take(&mut *ORDERS.lock().unwrap_or_else(PoisonError::into_inner));
    let mut travel = TRAVEL.lock().unwrap_or_else(PoisonError::into_inner);
    for order in list {
        match order {
            Order::On(on) => ON.store(on, Ordering::Relaxed),
            Order::Time(hour) => unsafe { hook::set_clock(hour * 3600) },
            Order::Go(to) => {
                unsafe { hook::start_teleport(to) };
                *travel = Some(Instant::now());
            }
            Order::Ride => {
                GARAGE
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get_or_insert_default()
                    .ride = true;
            }
            Order::Friend => match LINK.get().and_then(Link::friend) {
                Some(friend) => {
                    // Behind them, not into them.
                    let [x, y, z] = friend.place;
                    let (sin, cos) = friend.heading.sin_cos();
                    unsafe { hook::start_teleport([x + 1.5 * sin, y - 1.5 * cos, z]) };
                    *travel = Some(Instant::now());
                }
                None => say("nothing comes from the friend, can't go there"),
            },
        }
    }
    if let Some(since) = *travel {
        let there = unsafe { hook::teleported() };
        if there || since.elapsed() > Duration::from_secs(60) {
            *travel = None;
            say(&format!(
                "teleport: there {there} after {:.1} s",
                since.elapsed().as_secs_f32()
            ));
        }
    }
}

/// Reads the orders when the file has changed.
fn read_file(last: &mut Option<std::time::SystemTime>) {
    let file = beside_dll("one-world.txt");
    let Ok(changed) = std::fs::metadata(&file).and_then(|m| m.modified()) else {
        return;
    };
    if last.replace(changed) == Some(changed) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let order = read_order(line);
        let answer = if order.is_some() {
            "taken"
        } else {
            "not understood"
        };
        say(&format!("order \"{line}\": {answer}"));
        ORDERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(order);
    }
}

fn beside_dll(name: &str) -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let mut path = [0u16; 1024];
    // SAFETY: the buffer and its length match.
    let len =
        unsafe { GetModuleFileNameW(MODULE.load(Ordering::Relaxed) as _, path.as_mut_ptr(), 1024) };
    std::path::PathBuf::from(std::ffi::OsString::from_wide(&path[..len as usize]))
        .with_file_name(name)
}

fn say(line: &str) {
    static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
    let mut log = LOG.lock().unwrap_or_else(PoisonError::into_inner);
    if log.is_none() {
        *log = std::fs::File::create(beside_dll("one-world.log")).ok();
    }
    if let Some(file) = log.as_mut() {
        let mut t = [0u16; 8];
        // SAFETY: SYSTEMTIME is eight 16-bit numbers.
        unsafe { GetLocalTime(t.as_mut_ptr()) };
        let _ = writeln!(
            file,
            "[{:02}:{:02}:{:02}.{:03}] {line}",
            t[4], t[5], t[6], t[7]
        );
    }
}

fn report(link: &Link, since: Duration) {
    let mut guard = state();
    let Some(st) = guard.as_mut() else { return };
    let c = std::mem::take(&mut st.counts);
    let (hidden, played) = (st.hidden, st.played);
    drop(guard);
    let connected = if link.connected() {
        "connected"
    } else {
        "NOT connected"
    };
    say(&format!("{connected}, you play {}", name_of(played)));
    if !hidden.is_empty() {
        say(&format!("  friend not shown: {hidden}"));
    }
    say(&format!(
        "  shown in {} of {} frames, {} of them in a car, errors {}",
        c.moved, c.steps, c.seated, c.errors
    ));
    if c.moved > 0 {
        say(&format!(
            "  off when drawn, m: {}; degrees: {}",
            c.drawn, c.drawn_turned
        ));
        say(&format!("  step per frame, m: {}", c.stride));
        say(&format!(
            "  in the friend's pose {}, body does not fit {}",
            c.posed, c.other_body
        ));
    }
    let n = link.counts();
    let per_second = |v: f32| v / since.as_secs_f32();
    let (delay, guessed) = {
        let mut p = link.playback();
        (p.delay(), std::mem::take(&mut p.guessed))
    };
    say(&format!(
        "  network: out {:.0} moments and {:.0} KB a second, in {:.0} and {:.0} KB, lost {}, refused {}",
        per_second(n.sent_players.swap(0, Ordering::Relaxed) as f32),
        per_second(n.sent_bytes.swap(0, Ordering::Relaxed) as f32 / 1000.0),
        per_second(n.got_players.swap(0, Ordering::Relaxed) as f32),
        per_second(n.got_bytes.swap(0, Ordering::Relaxed) as f32 / 1000.0),
        n.lost.load(Ordering::Relaxed),
        n.refused.load(Ordering::Relaxed),
    ));
    say(&format!(
        "  there and back {} ms, shown {delay:.0} ms after arrival, guessed {guessed} frames",
        n.round_trip.load(Ordering::Relaxed) / 1000,
    ));
    let other = n.other_version.load(Ordering::Relaxed);
    if other != 0 {
        say(&format!(
            "  the friend has version {other} of the messages, this is {}",
            seal::VERSION
        ));
    }
    let game = n.other_game.load(Ordering::Relaxed);
    if game != 0 && game != hook::TIMESTAMP {
        say(&format!(
            "  the friend has another build of the game: {game}"
        ));
    }
    let same = n.other_host.load(Ordering::Relaxed) == HOST.load(Ordering::Relaxed);
    if game != 0 && same {
        say("  you both have the same role: one needs host, the other guest");
    }
}

/// Where larp keeps this game's saves.
fn save_folder() -> Option<std::path::PathBuf> {
    saves::folder(&beside_dll(""))
}

/// Before the game opens its saves. Without a readable link file the player's
/// own saves are the right ones.
fn arrange_saves() {
    let Some(folder) = save_folder() else {
        return;
    };
    let shared = std::fs::read_to_string(beside_dll("one-world-link.txt"))
        .ok()
        .and_then(|t| setup::read(&t).ok())
        .is_some_and(|s| !s.host && s.shared_saves);
    match saves::arrange(&folder, shared) {
        Ok(Some(done)) => say(&format!("saves: {done}")),
        Ok(None) => {}
        Err(e) => say(&format!("saves: left as they are: {e}")),
    }
}

/// Which set of the host's is here already, next to the saves.
const SAVE_ID: &str = "saves-id";

/// Without a word from the host for this long, the game starts without them.
const ALONE: Duration = Duration::from_secs(6);

struct Saves {
    watch: saves::Watch,
    looked: Option<Instant>,
    begun: Instant,
    /// A guest on the host's saves.
    shared: bool,
}

impl Saves {
    fn begin(link: &Link, shared: bool) -> Saves {
        if shared && let Some(folder) = save_folder() {
            let have = std::fs::read(folder.join(SAVE_ID))
                .ok()
                .and_then(|b| b.try_into().ok());
            link.want_saves(have);
        }
        Saves {
            watch: saves::Watch::default(),
            looked: None,
            begun: Instant::now(),
            shared: shared && save_folder().is_some(),
        }
    }

    fn step(&mut self, link: &Link) {
        if !SAVES_SETTLED.load(Ordering::Relaxed) {
            // Nobody there, or nothing new: the game need not wait.
            let alone = self.begun.elapsed() > ALONE && !link.connected();
            if !self.shared || alone || link.saves_current() {
                SAVES_SETTLED.store(true, Ordering::Release);
            }
        } else if self
            .looked
            .is_some_and(|t| t.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.looked = Some(Instant::now());
        let Some(folder) = save_folder() else {
            return;
        };
        if HOST.load(Ordering::Relaxed) {
            // An error here is a save being written: the next look is soon.
            if let Ok(Some(bytes)) = self.watch.look(&folder) {
                link.offer_saves(bytes);
            }
            return;
        }
        let Some((id, bytes)) = link.new_saves() else {
            return;
        };
        let stored =
            saves::store(&folder, &bytes).and_then(|()| std::fs::write(folder.join(SAVE_ID), id));
        // Held until the end, so that the game can't open them in between.
        let open = SAVES_OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        match stored {
            Err(e) => say(&format!("saves: the host's could not be stored: {e}")),
            Ok(()) if *open => {
                say("saves: the host's newest is here, it is used from the next start of larp");
            }
            Ok(()) => arrange_saves(),
        }
        drop(open);
        SAVES_SETTLED.store(true, Ordering::Release);
    }
}

fn connect() -> Result<(Link, bool), String> {
    let file = beside_dll("one-world-link.txt");
    let text = std::fs::read_to_string(&file)
        .map_err(|e| format!("one-world-link.txt next to the mod can't be read: {e}"))?;
    let setup = setup::read(&text).map_err(|e| format!("one-world-link.txt: {e}"))?;
    HOST.store(setup.host, Ordering::Relaxed);
    let friend = match &setup.friend {
        Some(name) => Some(setup::find(name).ok_or("one-world-link.txt: no such friend address")?),
        None if setup.host => None,
        None => return Err("one-world-link.txt: a guest needs a line with friend".into()),
    };
    let own: SocketAddr = match friend {
        Some(SocketAddr::V6(_)) => (Ipv6Addr::UNSPECIFIED, setup.port).into(),
        _ => (Ipv4Addr::UNSPECIFIED, setup.port).into(),
    };
    let socket = UdpSocket::bind(own).map_err(|e| format!("port {}: {e}", setup.port))?;
    Link::start(socket, friend, setup.key, hook::TIMESTAMP, setup.host)
        .map(|link| (link, !setup.host && setup.shared_saves))
        .map_err(|e| e.to_string())
}

fn game_in_front() -> bool {
    let mut process = 0u32;
    // SAFETY: plain queries.
    unsafe {
        GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
        process == GetCurrentProcessId()
    }
}

extern "system" fn run(_: *mut c_void) -> u32 {
    say("one world 0.4.0, waiting for the game");
    // Orders from an earlier start don't count.
    let mut file = std::fs::metadata(beside_dll("one-world.txt"))
        .and_then(|m| m.modified())
        .ok();
    let base = loop {
        match hook::find_game() {
            Some(base) => break base,
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    let since = Instant::now();
    while let Some(rva) = hook::mismatch(base) {
        if since.elapsed() > Duration::from_secs(60) {
            say(&format!(
                "the game's code at {rva:#x} is not the expected one, nothing changed"
            ));
            return 0;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    // First, so that the game's start can wait for the host's save.
    if let Err(e) = hook::install(base, drawn, after_scripts, before_saves) {
        SAVES_SETTLED.store(true, Ordering::Release);
        say(&format!("not started: {e}"));
        return 0;
    }
    let (link, shared) = match connect() {
        Ok((link, shared)) => (LINK.get_or_init(|| link), shared),
        Err(e) => {
            say(&format!("no connection: {e}"));
            SAVES_SETTLED.store(true, Ordering::Release);
            return 0;
        }
    };
    let mut saves = Saves::begin(link, shared);
    let role = if HOST.load(Ordering::Relaxed) {
        "host: you decide who plays whom"
    } else {
        "guest"
    };
    say(&format!(
        "ready, {role}. F6 = on or off, F7 = to the friend, F8 = into their car"
    ));

    const F6: i32 = 0x75;
    const F7: i32 = 0x76;
    const F8: i32 = 0x77;
    let mut down = [false; 3];
    let mut connected = false;
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(30));
        // Not 0 also for a press since the last look that is over already.
        // SAFETY: a plain query.
        let now = [F6, F7, F8].map(|key| unsafe { GetAsyncKeyState(key) } != 0);
        let pressed = [0, 1, 2].map(|i| now[i] && !down[i]);
        down = now;
        if pressed[0] && game_in_front() {
            let on = !ON.load(Ordering::Relaxed);
            one_world_on(on.into());
            // SAFETY: a plain call.
            unsafe { Beep(if on { 880 } else { 330 }, 110) };
        }
        for (key, order) in [(1, Order::Friend), (2, Order::Ride)] {
            if pressed[key] && game_in_front() {
                ORDERS
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(order);
            }
        }
        if link.connected() != connected {
            connected = !connected;
            say(if connected {
                "the friend is there"
            } else {
                "the friend is gone"
            });
        }
        saves.step(link);
        read_file(&mut file);
        if last.elapsed() >= Duration::from_secs(2) {
            let since = last.elapsed();
            last = Instant::now();
            if ON.load(Ordering::Relaxed) {
                report(link, since);
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn one_world_on(on: u32) {
    // Whoever decides themselves is not overruled.
    JOIN.store(2, Ordering::Relaxed);
    ON.store(on != 0, Ordering::Relaxed);
    say(if on != 0 { "on" } else { "off" });
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateThread(
        security: *const c_void,
        stack: usize,
        start: extern "system" fn(*mut c_void) -> u32,
        arg: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, len: u32) -> u32;
    fn GetLocalTime(time: *mut u16);
    fn GetCurrentProcessId() -> u32;
    fn Beep(frequency: u32, milliseconds: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(key: i32) -> i16;
    fn GetForegroundWindow() -> *mut c_void;
    fn GetWindowThreadProcessId(window: *mut c_void, process: *mut u32) -> u32;
}

#[unsafe(no_mangle)]
extern "system" fn DllMain(module: *mut c_void, reason: u32, _: *mut c_void) -> i32 {
    if reason == 1 {
        MODULE.store(module as usize, Ordering::Relaxed);
        // Here and not in the thread: larp goes on only after this. Files are
        // all it touches, which is fine while a DLL loads.
        let _ = std::panic::catch_unwind(arrange_saves);
        // SAFETY: the thread starts after the loader is done with this file.
        unsafe {
            let thread = CreateThread(
                std::ptr::null(),
                0,
                run,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
            );
            if !thread.is_null() {
                CloseHandle(thread);
            }
        }
    }
    1
}
