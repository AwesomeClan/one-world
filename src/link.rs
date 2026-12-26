//! The connection to the other player, straight from one PC to the other over
//! UDP. Both send first, which opens most home routers for the answer.

use crate::playback::Playback;
use crate::seal::{Opened, Refused, Seal};
use crate::wire::{self, Assembler, Packet, Player};
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Without a word for this long, the friend is gone.
const SILENT_US: u64 = 5_000_000;

#[derive(Default)]
pub struct Counts {
    pub sent_players: AtomicU32,
    pub sent_bytes: AtomicU64,
    pub got_players: AtomicU32,
    pub got_bytes: AtomicU64,
    pub lost: AtomicU32,
    pub refused: AtomicU32,
    /// There and back, in millionths of a second.
    pub round_trip: AtomicU64,
    /// Not 0: the version the other side has instead of ours.
    pub other_version: AtomicU32,
    /// Not 0: the game build the other side has.
    pub other_game: AtomicU32,
    /// The other side decides who plays whom too.
    pub other_host: AtomicBool,
}

struct Shared {
    socket: UdpSocket,
    /// Where the friend should be, as far as anyone said.
    told: Option<SocketAddr>,
    /// Where they really are.
    found: Mutex<Option<SocketAddr>>,
    seal: Mutex<Seal>,
    game: u32,
    host: bool,
    start: Instant,
    /// When the friend was last heard, by `now`; 0 = never.
    heard: AtomicU64,
    playback: Mutex<Playback>,
    counts: Counts,
}

pub struct Link {
    shared: Arc<Shared>,
    out: SyncSender<(u64, Player)>,
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Link {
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
            socket,
            told: friend,
            found: Mutex::default(),
            seal: Mutex::new(seal),
            game,
            host,
            start: Instant::now(),
            heard: AtomicU64::new(0),
            playback: Mutex::default(),
            counts: Counts::default(),
        });
        let (out, players) = sync_channel(2);
        let (a, b) = (shared.clone(), shared.clone());
        std::thread::Builder::new()
            .name("one-world send".into())
            .spawn(move || send(&a, &players))?;
        std::thread::Builder::new()
            .name("one-world receive".into())
            .spawn(move || receive(&b))?;
        Ok(Link { shared, out })
    }

    pub fn counts(&self) -> &Counts {
        &self.shared.counts
    }

    pub fn playback(&self) -> MutexGuard<'_, Playback> {
        locked(&self.shared.playback)
    }

    pub fn connected(&self) -> bool {
        self.shared.connected()
    }

    /// Never waits: a player that can't go out now is old news anyway.
    pub fn send(&self, player: Player) {
        let _ = self.out.try_send((self.shared.now(), player));
    }

    /// The other player as they are to be shown now.
    pub fn friend(&self) -> Option<Player> {
        let now = self.shared.now();
        self.playback().at(now)
    }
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

    fn greet(&self, to: SocketAddr) {
        let greeting = locked(&self.seal).greet();
        if let Some(bytes) = greeting {
            self.put(&bytes, to);
        }
    }
}

fn send(shared: &Shared, players: &Receiver<(u64, Player)>) {
    let mut number = 0u32;
    let mut greeted: Option<Instant> = None;
    loop {
        if greeted.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
            greeted = Some(Instant::now());
            let found = *locked(&shared.found);
            if let Some(to) = found {
                shared.greet(to);
                shared.say(&Packet::Hello {
                    game: shared.game,
                    host: shared.host,
                });
                shared.say(&Packet::Ping(shared.now()));
            }
            if let Some(to) = shared.told
                && Some(to) != found
                && !shared.connected()
            {
                shared.greet(to);
            }
        }
        let (sent, player) = match players.recv_timeout(Duration::from_millis(250)) {
            Ok(p) => p,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if !shared.connected() {
            continue;
        }
        let bytes = wire::pack(&player);
        let count = bytes.len().div_ceil(wire::PART) as u8;
        for (index, data) in bytes.chunks(wire::PART).enumerate() {
            shared.say(&Packet::Part {
                number,
                sent,
                index: index as u8,
                count,
                data,
            });
        }
        number = number.wrapping_add(1);
        shared.counts.sent_players.fetch_add(1, Ordering::Relaxed);
    }
}

fn receive(shared: &Shared) {
    let c = &shared.counts;
    let mut buffer = [0u8; 2048];
    let mut parts = Assembler::default();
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
                    *locked(&shared.playback) = Playback::default();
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
            Some(Packet::Hello { game, host }) => {
                c.other_game.store(game, Ordering::Relaxed);
                c.other_host.store(host, Ordering::Relaxed);
            }
            Some(Packet::Ping(time)) => shared.say(&Packet::Pong(time)),
            Some(Packet::Pong(time)) => {
                c.round_trip
                    .store(shared.now().saturating_sub(time), Ordering::Relaxed);
            }
            Some(Packet::Part {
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
