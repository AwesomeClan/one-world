//! The connection to the other player, straight from one PC to the other over
//! UDP. Both send first, which opens most home routers for the answer.

use crate::clock::Moment;
use crate::crowd::{self, Raw, RawCar, Seen, SeenCar, Shown, ShownCar, Stage, Teller};
use crate::fight::{Event, Inbox, MOST_SHOTS, Outbox, Shot, pack_shots, read_shots};
use crate::playback::Playback;
use crate::saves;
use crate::seal::{self, Opened, Refused, Seal};
use crate::wire::{self, Assembler, Id, Packet, Player};
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Without a word for this long, the friend is gone.
const SILENT_US: u64 = 5_000_000;
/// Saves go in pieces of this size, at most 33 for each time they are asked
/// for: about 3 megabits a second, which leaves room for the game.
const PIECE: usize = 1100;
const ASK_EVERY: Duration = Duration::from_millis(100);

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
    /// How much the friend's clock is ahead of ours.
    ahead: Mutex<Option<i64>>,
    /// When the friend was last heard, by `now`; 0 = never.
    heard: AtomicU64,
    playback: Mutex<Playback>,
    /// The people and cars around, as the host has them.
    stage: Mutex<Stage>,
    /// What must reach the other side, and what came from there.
    outbox: Mutex<Outbox>,
    inbox: Mutex<Inbox>,
    shots_out: Mutex<Vec<Shot>>,
    shots_in: Mutex<Vec<Shot>>,
    /// The other side started again and knows nothing.
    anew: AtomicBool,
    counts: Counts,
}

enum Out {
    Player(Box<Player>),
    Street(Vec<RawCar>, Vec<Raw>),
}

pub struct Link {
    shared: Arc<Shared>,
    out: SyncSender<(u64, Out)>,
    /// The moment of this frame, and when that was, by `now`.
    moment: Mutex<Option<(Moment, u64)>>,
}

/// So long the moment of a frame counts, in millionths of a second. After that
/// the game stands still.
const FRAME: u64 = 500_000;

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Link {
    /// The host's clock in thousandths of a second, the same in both games; 0
    /// as long as the guest does not know it.
    pub fn time(&self) -> u64 {
        let now = self.shared.now();
        let time = if self.shared.host {
            Some(now)
        } else {
            locked(&self.shared.ahead).map(|ahead| now.saturating_add_signed(ahead))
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
            ahead: Mutex::new(None),
            heard: AtomicU64::new(0),
            playback: Mutex::default(),
            stage: Mutex::default(),
            outbox: Mutex::default(),
            inbox: Mutex::default(),
            shots_out: Mutex::default(),
            shots_in: Mutex::default(),
            anew: AtomicBool::new(false),
            counts: Counts::default(),
        });
        let (out, players) = sync_channel(3);
        let (a, b) = (shared.clone(), shared.clone());
        std::thread::Builder::new()
            .name("one-world send".into())
            .spawn(move || send(&a, &players))?;
        std::thread::Builder::new()
            .name("one-world receive".into())
            .spawn(move || receive(&b))?;
        let moment = Mutex::new(None);
        Ok(Link {
            shared,
            out,
            moment,
        })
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

    /// Never waits: a player that can't go out now is old news anyway.
    pub fn send(&self, player: Player) {
        let out = Out::Player(Box::new(player));
        let _ = self.out.try_send((self.moment().world, out));
    }

    /// The host's side: everyone and every car around, at this moment. The
    /// guest's: those of the host's people whom it has.
    pub fn send_street(&self, cars: Vec<RawCar>, people: Vec<Raw>) {
        let out = Out::Street(cars, people);
        let _ = self.out.try_send((self.moment().world, out));
    }

    /// Reaches the other side, or they are gone.
    pub fn tell(&self, event: &Event) {
        if self.connected() {
            count(event, 0);
        }
        if self.connected() && !locked(&self.shared.outbox).add(event) {
            self.shared
                .counts
                .lost_events
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    /// What the other side told since the last time, in order.
    pub fn events(&self) -> Vec<Event> {
        let events = locked(&self.shared.inbox).take();
        events.iter().for_each(|event| count(event, 1));
        events
    }

    pub fn tell_shots(&self, shots: impl IntoIterator<Item = Shot>) {
        let mut out = locked(&self.shared.shots_out);
        let room = MOST_SHOTS.saturating_sub(out.len());
        for shot in shots.into_iter().take(room) {
            if shot.shooter == crate::fight::MINE {
                crate::notice::shot_queue(true, true);
            }
            out.push(shot);
        }
    }

    pub fn shots(&self) -> Vec<Shot> {
        std::mem::take(&mut *locked(&self.shared.shots_in))
    }

    /// The people and cars that belong to the friend `friend` gave last, `None`
    /// when the host says nothing about them.
    pub fn street(&self, near: impl Fn([f32; 3]) -> bool) -> Option<(Vec<ShownCar>, Vec<Shown>)> {
        let time = self.playback().shown()?;
        let mut stage = locked(&self.shared.stage);
        stage.go(time);
        stage
            .is_told()
            .then(|| (stage.cars(&near), stage.people(&near)))
    }

    /// The other player as they are to be shown now.
    pub fn friend(&self) -> Option<Player> {
        let now = self.moment().drawn;
        self.playback().at(now)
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

    /// Events that are new or were not answered, and the last shots.
    fn flush(&self) {
        let shots = std::mem::take(&mut *locked(&self.shots_out));
        if !self.connected() {
            locked(&self.outbox).clear();
            return;
        }
        let events = locked(&self.outbox).send(Instant::now());
        if let Some((first, count, data)) = events {
            let data = &data;
            self.say(&Packet::Events { first, count, data });
        }
        if !shots.is_empty() {
            self.say(&Packet::Shots(&pack_shots(&shots)));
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

fn send(shared: &Shared, players: &Receiver<(u64, Out)>) {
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
        let (sent, out) = match players.recv_timeout(ASK_EVERY) {
            Ok(p) => p,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if !shared.connected() {
            continue;
        }
        if shared.anew.swap(false, Ordering::Relaxed) {
            teller = Teller::default();
        }
        let (bytes, street) = match out {
            Out::Player(player) => (wire::pack(&player), false),
            Out::Street(cars, people) => {
                let people = people.into_iter().map(Seen::from).collect();
                let cars = cars.into_iter().map(SeenCar::from).collect();
                (crowd::pack(&teller.tell(cars, people)), true)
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
    let c = &shared.counts;
    let mut buffer = [0u8; 2048];
    let mut parts = Assembler::default();
    let mut streets = Assembler::default();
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
                    *locked(&shared.playback) = Playback::default();
                    *locked(&shared.stage) = Stage::default();
                    *locked(&shared.ahead) = None;
                    locked(&shared.outbox).clear();
                    *locked(&shared.inbox) = Inbox::default();
                    shared.anew.store(true, Ordering::Relaxed);
                }
                if answer {
                    shared.greet(from);
                }
                continue;
            }
            Ok(Opened::Data(data)) => data,
            Err(why) => {
                if let Refused::OtherVersion(v) = why {
                    c.other_version.store(v.into(), Ordering::Relaxed);
                }
                c.refused.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        };
        // From here on it is the friend, wherever their router moved them.
        *locked(&shared.found) = Some(from);
        shared.heard.store(shared.now().max(1), Ordering::Relaxed);
        c.got_bytes.fetch_add(len as u64, Ordering::Relaxed);
        match wire::read(&data) {
            None => {
                c.refused.fetch_add(1, Ordering::Relaxed);
            }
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
                c.round_trip.store(trip, Ordering::Relaxed);
                // Theirs is from the middle of the trip.
                let then = now.saturating_sub(trip / 2);
                *locked(&shared.ahead) = Some(there.wrapping_sub(then) as i64);
            }
            Some(Packet::Saves { id, size }) => shared.offered(id, size),
            Some(Packet::Want { id, first, more }) => shared.give(id, first, more),
            Some(Packet::Piece { id, index, data }) => shared.piece(id, index, data),
            Some(Packet::Events { first, count, data }) => {
                let next = locked(&shared.inbox).add(first, count, data);
                match next {
                    Some(next) => shared.say(&Packet::Got(next)),
                    None => {
                        c.refused.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            Some(Packet::Got(next)) => {
                let done = locked(&shared.outbox).got(next);
                took(done);
            }
            Some(Packet::Log { run, at, data }) => {
                if shared.host {
                    let next = crate::diary::heard(run, at, data);
                    shared.say(&Packet::LogGot { run, next });
                }
            }
            Some(Packet::LogGot { run, next }) => crate::diary::got(run, next),
            Some(Packet::Bars(parts)) => crate::bars::heard(parts),
            Some(Packet::Shots(data)) => match read_shots(data) {
                Some(shots) => {
                    let mut all = locked(&shared.shots_in);
                    // The game may be loading and take none for a while.
                    let room = all.len() < 4 * MOST_SHOTS;
                    for _ in shots.iter().filter(|s| s.shooter == crate::fight::MINE) {
                        crate::notice::shot_queue(room, false);
                    }
                    if room {
                        all.extend(shots);
                    }
                }
                None => {
                    c.refused.fetch_add(1, Ordering::Relaxed);
                }
            },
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
                match crowd::unpack(&bytes) {
                    Some(news) => {
                        c.streets.fetch_add(1, Ordering::Relaxed);
                        locked(&shared.stage).add(sent, news);
                    }
                    None => {
                        c.refused.fetch_add(1, Ordering::Relaxed);
                    }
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
                let Some(player) = wire::unpack(&bytes) else {
                    c.refused.fetch_add(1, Ordering::Relaxed);
                    continue;
                };
                c.got_players.fetch_add(1, Ordering::Relaxed);
                let now = shared.now();
                locked(&shared.playback).add(now, sent, player);
            }
        }
    }
}
