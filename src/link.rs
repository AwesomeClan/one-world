//! The connection to the other player, straight from one PC to the other over
//! UDP. Both send first, which opens most home routers for the answer.

use crate::car::Car;
use crate::clock::Moment;
use crate::crowd::{self, Raw, RawCar, Seen, SeenCar, Shown, ShownCar, Stage, Teller};
use crate::fight::{Event, Inbox, MINE, Outbox, Shot};
use crate::lead::{self, Lead, Whose};
use crate::meter::{PLAYER, STREET, Why, meters};
use crate::playback::Playback;
use crate::saves;
use crate::seal::{self, Opened, Refused, Seal};
use crate::shots::{self, Numbered, Sent, ShotsIn, ShotsOut};
use crate::squeeze::{Heard, Told};
use crate::wire::{self, Assembler, Id, Packet, Player};
use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};
use std::os::windows::io::AsRawSocket;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Without a word for this long, the friend is gone.
const SILENT_US: u64 = 5_000_000;
/// Saves go in pieces of this size, at most 33 for each time they are asked
/// for: about 3 megabits a second, which leaves room for the game.
const PIECE: usize = 1100;
const ASK_EVERY: Duration = Duration::from_millis(100);
/// So often it is looked whether something has to go out again.
const LOOK_AGAIN: Duration = Duration::from_millis(15);
/// Messages with events that go out at once, at most.
const EVENTS_AT_ONCE: usize = 8;

#[derive(Default)]
pub struct Counts {
    pub sent_players: AtomicU32,
    pub sent_bytes: AtomicU64,
    pub got_players: AtomicU32,
    pub got_bytes: AtomicU64,
    pub lost: AtomicU32,
    /// Messages about the street, in either direction.
    pub streets: AtomicU32,
    pub refused: AtomicU32,
    /// Hits and the like that found no room.
    pub lost_events: AtomicU32,
    /// There and back, in millionths of a second.
    pub round_trip: AtomicU64,
    /// Not 0: the version the other side has instead of ours.
    pub other_version: AtomicU32,
    /// Not 0: the game build the other side has.
    pub other_game: AtomicU32,
    /// The other side decides who plays whom too.
    pub other_host: AtomicBool,
}

/// A set of saves on its way in.
struct Fetch {
    id: Id,
    bytes: Vec<u8>,
    have: Vec<bool>,
    left: usize,
}

impl Fetch {
    fn new(id: Id, size: u32) -> Option<Fetch> {
        let size = usize::try_from(size).ok()?;
        if !(1..=saves::MOST).contains(&size) {
            return None;
        }
        let left = size.div_ceil(PIECE);
        Some(Fetch {
            id,
            bytes: vec![0; size],
            have: vec![false; left],
            left,
        })
    }

    fn missing(&self) -> Option<Packet<'static>> {
        let first = self.have.iter().position(|h| !h)?;
        let more = (0..32)
            .filter(|i| self.have.get(first + 1 + i) == Some(&false))
            .fold(0, |m, i| m | 1 << i);
        Some(Packet::Want {
            id: self.id,
            first: first as u32,
            more,
        })
    }

    fn add(&mut self, index: u32, data: &[u8]) {
        let index = index as usize;
        if self.have.get(index) != Some(&false) {
            return;
        }
        let at = index * PIECE;
        let end = (at + PIECE).min(self.bytes.len());
        if data.len() == end - at {
            self.bytes[at..end].copy_from_slice(data);
            self.have[index] = true;
            self.left -= 1;
        }
    }
}

fn id_of(bytes: &[u8]) -> Option<Id> {
    seal::hmac(b"one-world saves", bytes)?
        .first_chunk()
        .copied()
}

struct Shared {
    /// The host's saves, on offer.
    offer: Mutex<Option<(Id, Vec<u8>)>>,
    fetch: Mutex<Option<Fetch>>,
    /// The last set that came in, and the set itself until it is collected.
    got: Mutex<(Option<Id>, Option<Vec<u8>>)>,
    /// A guest who plays on the host's saves.
    wants_saves: AtomicBool,
    /// The host's newest set is the one that is here.
    current: AtomicBool,
    socket: UdpSocket,
    /// Where the friend should be, as far as anyone said.
    told: Option<SocketAddr>,
    /// Where they really are.
    found: Mutex<Option<SocketAddr>>,
    seal: Mutex<Seal>,
    game: u32,
    host: bool,
    start: Instant,
    post: Post,
    clocks: Mutex<Clocks>,
    /// When the friend was last heard, by `now`; 0 = never.
    heard: AtomicU64,
    playback: Mutex<Playback>,
    /// The people and cars around, as the host has them.
    stage: Mutex<Stage>,
    /// What must reach the other side, and what came from there.
    outbox: Mutex<Outbox>,
    inbox: Mutex<Inbox>,
    shots_out: Mutex<ShotsOut>,
    shots_in: Mutex<ShotsIn>,
    /// Our moments as the friend has them, and which street messages came in.
    moments: Mutex<Told>,
    streets: Mutex<Streets>,
    /// The friend's cars where they are now.
    lead: Mutex<Lead>,
    /// The other side started again and knows nothing.
    anew: AtomicBool,
    counts: Counts,
}

enum Out {
    Player(Box<Player>),
    Street(Vec<RawCar>, Vec<Raw>),
}

impl Out {
    fn kind(&self) -> usize {
        match self {
            Out::Player(_) => PLAYER,
            Out::Street(..) => STREET,
        }
    }
}

/// What the game's thread leaves for the sender: the newest moments, and a bell
/// for what waits elsewhere. The game itself never waits.
#[derive(Default)]
struct Post {
    inside: Mutex<Inside>,
    bell: Condvar,
}

#[derive(Default)]
struct Inside {
    moments: VecDeque<(u64, Out)>,
    rung: bool,
    over: bool,
}

enum Next {
    Moment(u64, Out),
    /// Time to look at everything else.
    Look,
    Over,
}

impl Post {
    /// Old news makes room for new.
    fn put(&self, at: u64, out: Out) {
        const MOST: usize = 4;
        let mut inside = locked(&self.inside);
        if inside.moments.len() >= MOST
            && let Some((_, old)) = inside.moments.pop_front()
        {
            meters().skipped[old.kind()] += 1;
        }
        inside.moments.push_back((at, out));
        drop(inside);
        self.bell.notify_one();
    }

    fn ring(&self) {
        locked(&self.inside).rung = true;
        self.bell.notify_one();
    }

    fn close(&self) {
        locked(&self.inside).over = true;
        self.bell.notify_one();
    }

    fn next(&self, patience: Duration) -> Next {
        let inside = locked(&self.inside);
        let nothing = |i: &mut Inside| i.moments.is_empty() && !i.rung && !i.over;
        let waited = self.bell.wait_timeout_while(inside, patience, nothing);
        let (mut inside, _) = waited.unwrap_or_else(PoisonError::into_inner);
        inside.rung = false;
        if inside.over {
            return Next::Over;
        }
        match inside.moments.pop_front() {
            Some((at, out)) => Next::Moment(at, out),
            None => Next::Look,
        }
    }
}

/// How much the friend's clock is ahead of ours. An answer that took long says
/// little about it: the fastest of the last ones counts.
#[derive(Default)]
struct Clocks {
    /// There and back, and how much ahead.
    looks: VecDeque<(u64, i64)>,
    ahead: Option<i64>,
    /// There and back, evened out.
    trip: u64,
}

impl Clocks {
    fn add(&mut self, trip: u64, ahead: i64) {
        const LOOKS: usize = 12;
        self.looks.push_back((trip, ahead));
        if self.looks.len() > LOOKS {
            self.looks.pop_front();
        }
        self.ahead = self.looks.iter().min_by_key(|l| l.0).map(|l| l.1);
        self.trip = match self.trip {
            0 => trip,
            old => (old * 7 + trip) / 8,
        };
    }
}

/// Messages about the street on their way, oldest first.
#[derive(Default)]
struct Streets {
    sent: VecDeque<u32>,
    /// One that went out before another one that came in did not come in.
    lost: u32,
}

impl Streets {
    fn send(&mut self, number: u32) {
        const MOST: usize = 128;
        self.sent.push_back(number);
        if self.sent.len() > MOST {
            self.sent.pop_front();
            self.lost += 1;
        }
    }

    fn took(&mut self, number: u32) {
        if let Some(at) = self.sent.iter().position(|n| *n == number) {
            self.sent.drain(..=at);
            self.lost += at as u32;
        }
    }
}

/// A moment is many packets at once, and Windows by itself has room for few. The
/// two threads have little to do but should not wait for the game's.
fn make_room(socket: &UdpSocket) {
    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn setsockopt(socket: usize, level: i32, name: i32, value: *const i32, size: i32) -> i32;
    }
    const SOCKET: i32 = 0xFFFF;
    const TO_SEND: i32 = 0x1001;
    const TO_RECEIVE: i32 = 0x1002;
    const ROOM: i32 = 1 << 20;
    let at = socket.as_raw_socket() as usize;
    for name in [TO_SEND, TO_RECEIVE] {
        // SAFETY: the socket is ours, and Windows only reads the number.
        unsafe { setsockopt(at, SOCKET, name, &ROOM, 4) };
    }
}

fn go_first() {
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut std::ffi::c_void;
        fn SetThreadPriority(thread: *mut std::ffi::c_void, to: i32) -> i32;
    }
    const HIGHEST: i32 = 2;
    // SAFETY: of this thread itself.
    unsafe { SetThreadPriority(GetCurrentThread(), HIGHEST) };
}

pub struct Link {
    shared: Arc<Shared>,
    /// The moment of this frame, and when that was, by `now`.
    moment: Mutex<Option<(Moment, u64)>>,
}

/// So long the moment of a frame counts, in millionths of a second. After that
/// the game stands still.
const FRAME: u64 = 500_000;

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Link {
    fn drop(&mut self) {
        self.shared.post.close();
    }
}

impl Link {
    /// The host's clock in thousandths of a second, the same in both games; 0
    /// as long as the guest does not know it.
    pub fn time(&self) -> u64 {
        let now = self.shared.now();
        let time = if self.shared.host {
            Some(now)
        } else {
            self.shared.there(now)
        };
        time.map_or(0, |t| (t / 1000).max(1))
    }

    /// Without a friend's address, waits for them to come.
    pub fn start(
        socket: UdpSocket,
        friend: Option<SocketAddr>,
        key: [u8; 32],
        game: u32,
        host: bool,
    ) -> std::io::Result<Link> {
        let seal = Seal::new(key).ok_or_else(|| std::io::Error::other("Windows has no key"))?;
        make_room(&socket);
        let shared = Arc::new(Shared {
            offer: Mutex::default(),
            fetch: Mutex::default(),
            got: Mutex::default(),
            wants_saves: AtomicBool::new(false),
            current: AtomicBool::new(false),
            socket,
            told: friend,
            found: Mutex::default(),
            seal: Mutex::new(seal),
            game,
            host,
            start: Instant::now(),
            post: Post::default(),
            clocks: Mutex::default(),
            heard: AtomicU64::new(0),
            playback: Mutex::default(),
            stage: Mutex::default(),
            outbox: Mutex::default(),
            inbox: Mutex::default(),
            shots_out: Mutex::default(),
            shots_in: Mutex::default(),
            moments: Mutex::default(),
            streets: Mutex::default(),
            lead: Mutex::default(),
            anew: AtomicBool::new(false),
            counts: Counts::default(),
        });
        let (a, b) = (shared.clone(), shared.clone());
        std::thread::Builder::new()
            .name("one-world send".into())
            .spawn(move || send(&a))?;
        std::thread::Builder::new()
            .name("one-world receive".into())
            .spawn(move || receive(&b))?;
        let moment = Mutex::new(None);
        Ok(Link { shared, moment })
    }

    pub fn counts(&self) -> &Counts {
        &self.shared.counts
    }

    /// Events the friend's game does not have yet, and since when.
    pub fn waits(&self) -> Option<(usize, Duration)> {
        let (many, since) = locked(&self.shared.outbox).waits()?;
        Some((many, since.elapsed()))
    }

    /// By this side's clock, in millionths of a second.
    pub fn now(&self) -> u64 {
        self.shared.now()
    }

    /// A new frame: all that is told and shown until the next one is of this
    /// moment.
    pub fn frame(&self, moment: Moment) {
        *locked(&self.moment) = Some((moment, self.now()));
    }

    /// Of this frame, or now when there are no frames.
    pub fn moment(&self) -> Moment {
        let now = self.now();
        let frame = locked(&self.moment).filter(|m| now.saturating_sub(m.1) < FRAME);
        frame.map_or(
            Moment {
                world: now,
                drawn: now,
            },
            |m| m.0,
        )
    }

    pub fn playback(&self) -> MutexGuard<'_, Playback> {
        locked(&self.shared.playback)
    }

    pub fn connected(&self) -> bool {
        self.shared.connected()
    }

    /// See `Seal::packets`.
    pub fn packets(&self) -> (u64, u64) {
        locked(&self.shared.seal).packets()
    }

    /// The host's side.
    pub fn offer_saves(&self, bytes: Vec<u8>) {
        if let Some(id) = id_of(&bytes) {
            *locked(&self.shared.offer) = Some((id, bytes));
        }
    }

    /// The guest's side. `have` is the set they already hold.
    pub fn want_saves(&self, have: Option<Id>) {
        locked(&self.shared.got).0 = have;
        self.shared.wants_saves.store(true, Ordering::Relaxed);
    }

    /// The host's newest set needs no fetching.
    pub fn saves_current(&self) -> bool {
        self.shared.current.load(Ordering::Relaxed)
    }

    /// A complete set, once.
    pub fn new_saves(&self) -> Option<(Id, Vec<u8>)> {
        let mut got = locked(&self.shared.got);
        let bytes = got.1.take()?;
        Some((got.0?, bytes))
    }

    pub fn send(&self, player: Player) {
        let out = Out::Player(Box::new(player));
        self.shared.post.put(self.moment().world, out);
    }

    /// The host's side: everyone and every car around, at this moment. The
    /// guest's: those of the host's people whom it has.
    pub fn send_street(&self, cars: Vec<RawCar>, people: Vec<Raw>) {
        let out = Out::Street(cars, people);
        self.shared.post.put(self.moment().world, out);
    }

    /// Reaches the other side, or they are gone.
    pub fn tell(&self, event: &Event) {
        if !self.connected() {
            return;
        }
        count(event, 0);
        if locked(&self.shared.outbox).add(event) {
            self.shared.post.ring();
        } else {
            let lost = &self.shared.counts.lost_events;
            lost.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Events that went out more than once since the last look.
    pub fn events_again(&self) -> u32 {
        std::mem::take(&mut locked(&self.shared.outbox).again)
    }

    /// What the other side told since the last time, in order.
    pub fn events(&self) -> Vec<Event> {
        let events = locked(&self.shared.inbox).take();
        events.iter().for_each(|event| count(event, 1));
        events
    }

    /// Reach the other side once each, if they do so before they are too old.
    pub fn tell_shots(&self, shots: impl IntoIterator<Item = Shot>) {
        if !self.connected() {
            return;
        }
        let (at, now) = (self.time() as u32, Instant::now());
        for shot in shots {
            let ours = shot.shooter == MINE;
            if !crate::shots::is_sane(&shot) {
                meters().unfit += 1;
                if ours {
                    crate::notice::shot("UNFIT", None, at, at, &shot);
                }
                continue;
            }
            let id = locked(&self.shared.shots_out).add(shot, at, now);
            if id.is_none() {
                meters().no_room += 1;
            }
            if ours {
                crate::notice::shot_queue(id.is_some(), true);
                let what = if id.is_some() { "sent" } else { "NO-ROOM" };
                crate::notice::shot(what, id, at, at, &shot);
            }
        }
        self.shared.post.ring();
    }

    /// The friend's shots to show now, at most so many; the rest is there in
    /// the next frame.
    pub fn shots(&self, most: usize) -> Vec<Numbered> {
        let now = self.time() as u32;
        let (shots, late) = locked(&self.shared.shots_in).take(most, now);
        meters().late += late.len() as u32;
        for one in late.iter().filter(|n| n.shot.shooter == MINE) {
            crate::notice::incoming_shot(one.shot.weapon, None);
            crate::notice::shot("TOO-LATE", Some(one.id), one.at, now, &one.shot);
        }
        shots
    }

    /// What became of our shots since the last look, and those on the way now:
    /// how many, and for how long the oldest.
    pub fn shots_sent(&self) -> (Sent, Option<(usize, Duration)>) {
        let mut out = locked(&self.shared.shots_out);
        let waits = out.waits(Instant::now());
        (std::mem::take(&mut out.sent), waits)
    }

    /// See `crowd::Sums`; they begin anew. And how much later than the friend
    /// they are shown, in milliseconds.
    pub fn street_sums(&self) -> (crowd::Sums, f64) {
        let mut stage = locked(&self.shared.stage);
        (std::mem::take(&mut stage.sums), stage.later())
    }

    /// The people and cars that belong to the friend `friend` gave last, `None`
    /// when the host says nothing about them.
    pub fn street(&self, near: impl Fn([f32; 3]) -> bool) -> Option<(Vec<ShownCar>, Vec<Shown>)> {
        let (time, behind) = {
            let friend = self.playback();
            (friend.shown()?, friend.behind()?)
        };
        let mut stage = locked(&self.shared.stage);
        stage.keep_up(behind);
        stage.go(time);
        if !stage.is_told() {
            return None;
        }
        let (mut cars, people) = (stage.cars(&near), stage.people(&near));
        drop(stage);
        if let Some((mut lead, time)) = self.now_there() {
            for car in cars.iter_mut().map(|c| &mut c.car) {
                lead_on(&mut lead, Whose::Street, car, time);
            }
        }
        Some((cars, people))
    }

    /// What is known of the friend's cars, and what their clock says when this
    /// frame is drawn. `None` when they are to be shown as late as people.
    fn now_there(&self) -> Option<(MutexGuard<'_, Lead>, f64)> {
        let ahead = locked(&self.shared.clocks).ahead;
        let ahead = ahead.filter(|_| lead::is_on())?;
        let mut lead = locked(&self.shared.lead);
        let time = lead.time(self.moment().drawn, ahead);
        Some((lead, time))
    }

    /// See `Lead::told`.
    pub fn lead(&self) -> Option<String> {
        locked(&self.shared.lead).told()
    }

    /// The other player as they are to be shown now.
    pub fn friend(&self) -> Option<Player> {
        let now = self.moment().drawn;
        let mut friend = self.playback().at(now)?;
        // A film has its own time.
        if friend.shot.is_none()
            && let Some((mut lead, time)) = self.now_there()
        {
            if let Some(car) = &mut friend.car {
                let from = car.place;
                lead_on(&mut lead, Whose::Friend, car, time);
                // Whoever sits in it goes with it.
                if friend.seat.is_some_and(|s| s.0 == car.id) {
                    let went = car.place.iter().zip(from).map(|(to, from)| to - from);
                    friend
                        .place
                        .iter_mut()
                        .zip(went)
                        .for_each(|(p, by)| *p += by);
                }
            }
            if let Some(towed) = &mut friend.trailer {
                lead_on(&mut lead, Whose::Friend, towed, time);
            }
        }
        Some(friend)
    }
}

/// Puts it where it is now.
fn lead_on(lead: &mut Lead, whose: Whose, car: &mut Car, time: f64) {
    if let Some((place, turn)) = lead.at(whose, car.id, time) {
        (car.place, car.turn) = (place, turn);
    }
}

/// For the log: every kind of event, by its first byte, how many went out and
/// how many came, and how long those that went out took until the other game had
/// them: how many of them, all their time and the longest.
struct Kind {
    first: u8,
    name: String,
    many: [u32; 2],
    took: (u32, Duration, Duration),
}

static KINDS: Mutex<Vec<Kind>> = Mutex::new(Vec::new());

fn took(kinds: Vec<(u8, Instant)>) {
    let mut all = locked(&KINDS);
    for (first, since) in kinds {
        if let Some(kind) = all.iter_mut().find(|k| k.first == first) {
            let time = since.elapsed();
            let (many, sum, most) = kind.took;
            kind.took = (many + 1, sum + time, most.max(time));
        }
    }
}

fn count(event: &Event, way: usize) {
    let mut bytes = Vec::new();
    event.pack(&mut bytes);
    let first = bytes.first().copied().unwrap_or(u8::MAX);
    let mut all = locked(&KINDS);
    let at = all.iter().position(|k| k.first == first);
    let at = at.unwrap_or_else(|| {
        let name = format!("{event:?}");
        let end = name.find(|c: char| !c.is_alphanumeric());
        let name = name[..end.unwrap_or(name.len())].to_owned();
        all.push(Kind {
            first,
            name,
            many: [0; 2],
            took: Default::default(),
        });
        all.len() - 1
    });
    all[at].many[way] += 1;
    drop(all);
    about_people(event, way);
}

/// What the games tell each other about people, word for word in the log, but
/// no more than so many a second.
fn about_people(event: &Event, way: usize) {
    const MOST: u32 = 10;
    const LONG: usize = 160;
    static LATELY: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
    let people = matches!(
        event,
        Event::Contact(..)
            | Event::Hit(_)
            | Event::Lend(..)
            | Event::Back(..)
            | Event::Died(..)
            | Event::Sit(..)
            | Event::Arm(..)
            | Event::Words(..)
            | Event::Marked(..)
            | Event::Enter(..)
            | Event::Take(_)
            | Event::Picked(_)
            | Event::Gone(_)
            | Event::Became(..)
            | Event::Turn(..)
            | Event::Freed(_)
            | Event::Grip(..)
    );
    if !people {
        return;
    }
    {
        let mut lately = locked(&LATELY);
        let (since, many) = lately.get_or_insert_with(|| (Instant::now(), 0));
        if since.elapsed() >= Duration::from_secs(1) {
            (*since, *many) = (Instant::now(), 0);
        }
        *many += 1;
        if *many > MOST {
            return;
        }
    }
    let text: String = format!("{event:x?}").chars().take(LONG).collect();
    crate::say(&format!("{}: {text}", ["told", "heard"][way]));
}

/// Since the last time, `None` when there was nothing.
pub fn told_and_heard() -> Option<String> {
    let mut all = locked(&KINDS);
    let ways = [0, 1].map(|way| {
        let some = all.iter().filter(|k| k.many[way] > 0);
        some.map(|k| format!("{} {}", k.name, k.many[way]))
            .collect::<Vec<_>>()
            .join(", ")
    });
    let slow: Vec<_> = all
        .iter()
        .filter(|k| k.took.0 > 0)
        .map(|k| {
            let (many, sum, most) = k.took;
            let usual = (sum / many).as_millis();
            format!("{} {usual} and {}", k.name, most.as_millis())
        })
        .collect();
    for kind in all.iter_mut() {
        (kind.many, kind.took) = ([0; 2], Default::default());
    }
    let [told, heard] = ways.map(|w| if w.is_empty() { "nothing".into() } else { w });
    if told == "nothing" && heard == "nothing" && slow.is_empty() {
        return None;
    }
    let slow = match slow.is_empty() {
        true => String::new(),
        false => format!(
            "\n  ms until the friend's game had them, usual and longest: {}",
            slow.join(", ")
        ),
    };
    Some(format!("  events told: {told}; heard: {heard}{slow}"))
}

impl Shared {
    fn now(&self) -> u64 {
        self.start.elapsed().as_micros() as u64
    }

    /// The same moment by the friend's clock, once that is known.
    fn there(&self, now: u64) -> Option<u64> {
        let ahead = locked(&self.clocks).ahead;
        ahead.map(|ahead| now.saturating_add_signed(ahead))
    }

    /// Without an answer for this long something goes out again.
    fn patience(&self) -> Duration {
        shots::patience(Duration::from_micros(locked(&self.clocks).trip))
    }

    /// Something was told that has no answer yet.
    fn waits(&self) -> bool {
        locked(&self.outbox).waits().is_some()
            || locked(&self.shots_out).waits(Instant::now()).is_some()
    }

    /// Something that came in is no good.
    fn refuse(&self, why: Why) {
        self.counts.refused.fetch_add(1, Ordering::Relaxed);
        meters().refuse(why);
    }

    /// A whole moment came in that the friend's game had at `sent`.
    fn came(&self, which: usize, sent: u64, last: &mut Option<u64>) {
        let now = self.now();
        let there = self.there(now);
        let before = last.replace(now);
        let mut meters = meters();
        if let Some(there) = there {
            meters.way[which].between(sent, there);
        }
        if let Some(before) = before {
            meters.gap[which].between(before, now);
        }
    }

    /// The friend's shots, and the answer to them.
    fn shots(&self, oldest: u32, data: &[u8]) {
        let (come, (next, more)) = {
            let mut list = locked(&self.shots_in);
            let Some(come) = list.add(oldest, data) else {
                drop(list);
                return self.refuse(Why::Shots);
            };
            (come, list.answer())
        };
        self.say(&Packet::GotShots { next, more });
        for _ in 0..come.bad {
            self.refuse(Why::Shots);
        }
        let now = self.now();
        let now = if self.host {
            Some(now)
        } else {
            self.there(now)
        };
        let now = now.map_or(0, |t| (t / 1000).max(1)) as u32;
        {
            let mut meters = meters();
            meters.new += come.new.len() as u32;
            meters.double += come.double;
            meters.bad += come.bad;
            meters.full += come.full.len() as u32;
            for age in come.new.iter().filter_map(|n| crate::shots::age(n.at, now)) {
                meters.came.add(age);
            }
        }
        for (list, room) in [(&come.new, true), (&come.full, false)] {
            for one in list.iter().filter(|n| n.shot.shooter == MINE) {
                crate::notice::shot_queue(room, false);
                let what = if room { "came" } else { "NO-ROOM" };
                crate::notice::shot(what, Some(one.id), one.at, now, &one.shot);
            }
        }
    }

    fn connected(&self) -> bool {
        let heard = self.heard.load(Ordering::Relaxed);
        heard != 0 && self.now().saturating_sub(heard) < SILENT_US
    }

    fn put(&self, bytes: &[u8], to: SocketAddr) {
        if self.socket.send_to(bytes, to).is_ok() {
            self.counts
                .sent_bytes
                .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        }
    }

    fn say(&self, packet: &Packet) {
        let Some(to) = *locked(&self.found) else {
            return;
        };
        let sealed = locked(&self.seal).seal(&wire::write(packet));
        if let Some(bytes) = sealed {
            self.put(&bytes, to);
        }
    }

    fn offered(&self, id: Id, size: u32) {
        if self.host || !self.wants_saves.load(Ordering::Relaxed) {
            return;
        }
        let current = locked(&self.got).0 == Some(id);
        self.current.store(current, Ordering::Relaxed);
        if current {
            return;
        }
        let mut fetch = locked(&self.fetch);
        if fetch.as_ref().is_none_or(|f| f.id != id) {
            *fetch = Fetch::new(id, size);
        }
    }

    fn give(&self, id: Id, first: u32, more: u32) {
        let offer = locked(&self.offer);
        let Some((_, bytes)) = offer.as_ref().filter(|(i, _)| *i == id) else {
            return;
        };
        let asked = (0..32).filter(|i| more >> i & 1 == 1).map(|i| i + 1);
        for n in std::iter::once(0).chain(asked) {
            let Some(index) = first.checked_add(n) else {
                return;
            };
            let Some(data) = bytes.chunks(PIECE).nth(index as usize) else {
                return;
            };
            self.say(&Packet::Piece { id, index, data });
        }
    }

    fn piece(&self, id: Id, index: u32, data: &[u8]) {
        let mut fetch = locked(&self.fetch);
        let Some(f) = fetch.as_mut().filter(|f| f.id == id) else {
            return;
        };
        f.add(index, data);
        if f.left > 0 {
            return;
        }
        let Some(done) = fetch.take() else { return };
        // Never the wrong content under the right name.
        if id_of(&done.bytes) == Some(id) {
            *locked(&self.got) = (Some(id), Some(done.bytes));
        }
    }

    /// Events and shots that are new or were not answered.
    fn flush(&self) {
        if !self.connected() {
            locked(&self.outbox).clear();
            locked(&self.shots_out).clear();
            return;
        }
        let (now, patience) = (Instant::now(), self.patience());
        for _ in 0..EVENTS_AT_ONCE {
            let due = locked(&self.outbox).send(now, patience);
            let Some(due) = due else { break };
            self.say(&Packet::Events {
                oldest: due.oldest,
                first: due.first,
                count: due.count,
                data: &due.data,
            });
        }
        let trip = Duration::from_micros(locked(&self.clocks).trip);
        // All that are due fit into so many.
        for _ in 0..3 {
            let due = locked(&self.shots_out).send(Instant::now(), trip);
            let Some((oldest, data)) = due else { break };
            let data = &data;
            self.say(&Packet::Shots { oldest, data });
        }
        if let Some(parts) = crate::bars::next() {
            self.say(&Packet::Bars(parts));
        }
        if !self.host
            && let Some((run, at, data)) = crate::diary::next()
        {
            let data = &data;
            self.say(&Packet::Log { run, at, data });
        }
    }

    fn greet(&self, to: SocketAddr) {
        let greeting = locked(&self.seal).greet();
        if let Some(bytes) = greeting {
            self.put(&bytes, to);
        }
    }
}

fn send(shared: &Shared) {
    go_first();
    let mut number = 0u32;
    let mut teller = Teller::default();
    let mut greeted: Option<Instant> = None;
    let mut asked = Instant::now();
    loop {
        if greeted.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            greeted = Some(Instant::now());
            let found = *locked(&shared.found);
            if let Some(to) = found {
                shared.greet(to);
                shared.say(&Packet::Hello {
                    game: shared.game,
                    host: shared.host,
                    log: crate::diary::state(),
                });
                let name = crate::names::mine();
                if !name.is_empty() {
                    shared.say(&Packet::Name(name.as_bytes()));
                }
                shared.say(&Packet::Ping(shared.now()));
                let offer = locked(&shared.offer).as_ref().map(|(i, b)| (*i, b.len()));
                if let Some((id, size)) = offer {
                    let size = size as u32;
                    shared.say(&Packet::Saves { id, size });
                }
            }
            if let Some(to) = shared.told
                && Some(to) != found
                && !shared.connected()
            {
                shared.greet(to);
            }
        }
        if asked.elapsed() >= ASK_EVERY && shared.connected() {
            asked = Instant::now();
            let want = locked(&shared.fetch).as_ref().and_then(Fetch::missing);
            if let Some(want) = want {
                shared.say(&want);
            }
        }
        shared.flush();
        let patience = match shared.waits() {
            true => LOOK_AGAIN,
            false => ASK_EVERY,
        };
        let (sent, out) = match shared.post.next(patience) {
            Next::Moment(sent, out) => (sent, out),
            Next::Look => continue,
            Next::Over => return,
        };
        if !shared.connected() {
            continue;
        }
        if shared.anew.swap(false, Ordering::Relaxed) {
            teller = Teller::default();
        }
        meters().queue[out.kind()].between(sent, shared.now());
        let (bytes, street) = match out {
            Out::Player(player) => {
                let (now, good) = wire::sure_moment(*player);
                if !good {
                    continue;
                }
                let now = Arc::new(now);
                let plan = locked(&shared.moments).plan(number, &now);
                let bytes = plan.write(&now);
                meters().squeezed(now.bytes.len(), bytes.len(), plan.is_whole());
                (bytes, false)
            }
            Out::Street(cars, people) => {
                let lost = {
                    let mut streets = locked(&shared.streets);
                    streets.send(number);
                    std::mem::take(&mut streets.lost)
                };
                if lost > 0 {
                    teller.lost();
                    meters().streets_lost += lost;
                }
                let people = people.into_iter().map(Seen::from).collect();
                let cars = cars.into_iter().map(SeenCar::from).collect();
                (crowd::sure_pack(teller.tell(cars, people)), true)
            }
        };
        let count = bytes.len().div_ceil(wire::PART) as u8;
        for (index, data) in bytes.chunks(wire::PART).enumerate() {
            shared.say(&Packet::Part {
                street,
                number,
                sent,
                index: index as u8,
                count,
                data,
            });
        }
        number = number.wrapping_add(1);
        let c = &shared.counts;
        let count = if street { &c.streets } else { &c.sent_players };
        count.fetch_add(1, Ordering::Relaxed);
    }
}

fn receive(shared: &Shared) {
    go_first();
    let c = &shared.counts;
    let mut buffer = [0u8; 2048];
    let mut parts = Assembler::default();
    let mut streets = Assembler::default();
    let mut heard = Heard::default();
    let mut last = [None; 2];
    loop {
        // Windows also reports here that the other side is not there yet.
        let Ok((len, from)) = shared.socket.recv_from(&mut buffer) else {
            std::thread::sleep(Duration::from_millis(5));
            continue;
        };
        let opened = locked(&shared.seal).open(&buffer[..len]);
        let data = match opened {
            Ok(Opened::Greeting { new, answer }) => {
                if new {
                    // They started again: their clock did too.
                    *locked(&shared.found) = Some(from);
                    parts = Assembler::default();
                    streets = Assembler::default();
                    heard = Heard::default();
                    last = [None; 2];
                    *locked(&shared.playback) = Playback::default();
                    *locked(&shared.stage) = Stage::default();
                    *locked(&shared.clocks) = Clocks::default();
                    *locked(&shared.moments) = Told::default();
                    *locked(&shared.streets) = Streets::default();
                    *locked(&shared.lead) = Lead::default();
                    locked(&shared.outbox).clear();
                    *locked(&shared.inbox) = Inbox::default();
                    locked(&shared.shots_out).clear();
                    *locked(&shared.shots_in) = ShotsIn::default();
                    shared.anew.store(true, Ordering::Relaxed);
                }
                if answer {
                    shared.greet(from);
                }
                continue;
            }
            Ok(Opened::Data(data)) => data,
            Err(why) => {
                shared.refuse(match why {
                    Refused::NotOurs => Why::Foreign,
                    Refused::OtherVersion(v) => {
                        c.other_version.store(v.into(), Ordering::Relaxed);
                        Why::Version
                    }
                    Refused::Locked => Why::Locked,
                });
                continue;
            }
        };
        // From here on it is the friend, wherever their router moved them.
        *locked(&shared.found) = Some(from);
        shared.heard.store(shared.now().max(1), Ordering::Relaxed);
        c.got_bytes.fetch_add(len as u64, Ordering::Relaxed);
        match wire::read(&data) {
            None => shared.refuse(Why::Packet),
            Some(Packet::Hello { game, host, log }) => {
                if shared.host {
                    crate::diary::told(log);
                }
                c.other_game.store(game, Ordering::Relaxed);
                c.other_host.store(host, Ordering::Relaxed);
            }
            Some(Packet::Name(name)) => crate::names::heard(name),
            Some(Packet::Ping(time)) => shared.say(&Packet::Pong(time, shared.now())),
            Some(Packet::Pong(time, there)) => {
                let now = shared.now();
                let trip = now.saturating_sub(time);
                // Theirs is from the middle of the trip.
                let then = now.saturating_sub(trip / 2);
                let mut clocks = locked(&shared.clocks);
                clocks.add(trip, there.wrapping_sub(then) as i64);
                c.round_trip.store(clocks.trip, Ordering::Relaxed);
            }
            Some(Packet::Saves { id, size }) => shared.offered(id, size),
            Some(Packet::Want { id, first, more }) => shared.give(id, first, more),
            Some(Packet::Piece { id, index, data }) => shared.piece(id, index, data),
            Some(Packet::Events {
                oldest,
                first,
                count,
                data,
            }) => {
                let (next, more) = locked(&shared.inbox).add(oldest, first, count, data);
                shared.say(&Packet::Got { next, more });
            }
            Some(Packet::Got { next, more }) => {
                let done = locked(&shared.outbox).got(next, more);
                took(done);
            }
            Some(Packet::Took { street, number }) => match street {
                true => locked(&shared.streets).took(number),
                false => locked(&shared.moments).took(number),
            },
            Some(Packet::Log { run, at, data }) => {
                if shared.host {
                    let next = crate::diary::heard(run, at, data);
                    shared.say(&Packet::LogGot { run, next });
                }
            }
            Some(Packet::LogGot { run, next }) => crate::diary::got(run, next),
            Some(Packet::Bars(parts)) => crate::bars::heard(parts),
            Some(Packet::Shots { oldest, data }) => shared.shots(oldest, data),
            Some(Packet::GotShots { next, more }) => {
                let took = locked(&shared.shots_out).got(next, more, Instant::now());
                let mut meters = meters();
                took.into_iter().for_each(|t| meters.answered.add(t));
            }
            Some(Packet::Part {
                street: true,
                number,
                sent,
                index,
                count,
                data,
            }) => {
                let whole = streets.add(number, sent, index, count, data);
                let Some((sent, bytes)) = whole else {
                    continue;
                };
                shared.came(STREET, sent, &mut last[STREET]);
                let Some(news) = crowd::unpack(&bytes) else {
                    shared.refuse(Why::Street);
                    continue;
                };
                c.streets.fetch_add(1, Ordering::Relaxed);
                {
                    let mut lead = locked(&shared.lead);
                    for car in &news.cars {
                        lead.add(Whose::Street, car.id, sent, car.place, car.turn);
                    }
                }
                let now = shared.now();
                let used = {
                    let mut stage = locked(&shared.stage);
                    stage.came(now, sent, number);
                    stage.add(sent, news)
                };
                // One that is not used has to be told again.
                if used {
                    shared.say(&Packet::Took {
                        street: true,
                        number,
                    });
                }
            }
            Some(Packet::Part {
                street: false,
                number,
                sent,
                index,
                count,
                data,
            }) => {
                let whole = parts.add(number, sent, index, count, data);
                c.lost.store(parts.lost, Ordering::Relaxed);
                let Some((sent, bytes)) = whole else { continue };
                shared.came(PLAYER, sent, &mut last[PLAYER]);
                let Some(moment) = heard.read(number, &bytes) else {
                    shared.refuse(Why::Moment);
                    continue;
                };
                shared.say(&Packet::Took {
                    street: false,
                    number,
                });
                let Some(player) = wire::unpack(&moment.bytes) else {
                    shared.refuse(Why::Player);
                    continue;
                };
                c.got_players.fetch_add(1, Ordering::Relaxed);
                {
                    let mut lead = locked(&shared.lead);
                    for car in player.car.iter().chain(&player.trailer) {
                        lead.add(Whose::Friend, car.id, sent, car.place, car.turn);
                    }
                }
                let now = shared.now();
                locked(&shared.playback).add(now, sent, number, player);
            }
        }
    }
}
