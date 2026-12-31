//! Only the friend gets in: both sides hold the same key, everything is locked
//! with it, and nothing recorded earlier is taken again.
//!
//! Each start has a random session. A greeting carries the session its sender
//! last heard of, so an answer with our own in it was made just now by someone
//! with the key. Then both have a key per direction made from both sessions.

use std::ffi::c_void;

const MAGIC: [u8; 4] = *b"1WLD";
/// Other versions are refused, so both sides always mean the same.
pub const VERSION: u8 = 27;
/// Magic, version, kind, session, number.
const HEAD: usize = 30;
const TAG: usize = 16;
/// What a sealed packet is longer than its content.
pub const EXTRA: usize = HEAD + TAG;
const GREETING: u8 = 0;
const DATA: u8 = 1;

pub type Session = [u8; 16];

#[repr(C)]
struct CipherInfo {
    size: u32,
    version: u32,
    nonce: *const u8,
    nonce_len: u32,
    open: *const u8,
    open_len: u32,
    tag: *mut u8,
    tag_len: u32,
    mac: *mut u8,
    mac_len: u32,
    open_total: u32,
    data_total: u64,
    flags: u32,
}

#[link(name = "bcrypt", kind = "raw-dylib")]
unsafe extern "system" {
    fn BCryptGenRandom(from: *mut c_void, out: *mut u8, len: u32, flags: u32) -> i32;
    fn BCryptHash(
        kind: *mut c_void,
        key: *const u8,
        key_len: u32,
        data: *const u8,
        len: u32,
        out: *mut u8,
        out_len: u32,
    ) -> i32;
    fn BCryptGenerateSymmetricKey(
        kind: *mut c_void,
        out: *mut *mut c_void,
        object: *mut u8,
        object_len: u32,
        key: *const u8,
        key_len: u32,
        flags: u32,
    ) -> i32;
    fn BCryptDestroyKey(key: *mut c_void) -> i32;
    fn BCryptEncrypt(
        key: *mut c_void,
        data: *const u8,
        len: u32,
        info: *const CipherInfo,
        iv: *mut u8,
        iv_len: u32,
        out: *mut u8,
        out_len: u32,
        done: *mut u32,
        flags: u32,
    ) -> i32;
    fn BCryptDecrypt(
        key: *mut c_void,
        data: *const u8,
        len: u32,
        info: *const CipherInfo,
        iv: *mut u8,
        iv_len: u32,
        out: *mut u8,
        out_len: u32,
        done: *mut u32,
        flags: u32,
    ) -> i32;
}

/// Windows' ready-made HMAC-SHA256 and AES-GCM.
const HMAC_SHA256: *mut c_void = 0xB1 as _;
const AES_GCM: *mut c_void = 0x1E1 as _;

fn random() -> Option<Session> {
    let mut out = [0u8; 16];
    // SAFETY: the length matches; flag 2 = the system's own source.
    let state = unsafe { BCryptGenRandom(std::ptr::null_mut(), out.as_mut_ptr(), 16, 2) };
    (state == 0).then_some(out)
}

pub fn hmac(key: &[u8], data: &[u8]) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    // SAFETY: all lengths match.
    let state = unsafe {
        BCryptHash(
            HMAC_SHA256,
            key.as_ptr(),
            key.len() as u32,
            data.as_ptr(),
            data.len() as u32,
            out.as_mut_ptr(),
            32,
        )
    };
    (state == 0).then_some(out)
}

/// An AES-256-GCM key.
pub struct Key(*mut c_void);

// SAFETY: only used through `Seal`, which stands behind a lock.
unsafe impl Send for Key {}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: made by `Key::new` and dropped once.
        unsafe { BCryptDestroyKey(self.0) };
    }
}

impl Key {
    pub fn new(key: &[u8; 32]) -> Option<Key> {
        let mut out = std::ptr::null_mut();
        // SAFETY: Windows keeps its own memory for the key.
        let state = unsafe {
            BCryptGenerateSymmetricKey(
                AES_GCM,
                &mut out,
                std::ptr::null_mut(),
                0,
                key.as_ptr(),
                32,
                0,
            )
        };
        (state == 0).then_some(Key(out))
    }

    fn run(
        &self,
        lock: bool,
        nonce: &[u8; 12],
        open: &[u8],
        data: &[u8],
        tag: &mut [u8; TAG],
    ) -> Option<Vec<u8>> {
        let info = CipherInfo {
            size: size_of::<CipherInfo>() as u32,
            version: 1,
            nonce: nonce.as_ptr(),
            nonce_len: 12,
            open: open.as_ptr(),
            open_len: open.len() as u32,
            tag: tag.as_mut_ptr(),
            tag_len: TAG as u32,
            mac: std::ptr::null_mut(),
            mac_len: 0,
            open_total: 0,
            data_total: 0,
            flags: 0,
        };
        let mut out = vec![0u8; data.len()];
        let mut done = 0u32;
        let step = if lock { BCryptEncrypt } else { BCryptDecrypt };
        // SAFETY: everything `info` points at outlives the call, lengths match.
        let state = unsafe {
            step(
                self.0,
                data.as_ptr(),
                data.len() as u32,
                &info,
                std::ptr::null_mut(),
                0,
                out.as_mut_ptr(),
                out.len() as u32,
                &mut done,
                0,
            )
        };
        (state == 0 && done as usize == data.len()).then_some(out)
    }

    pub fn lock(&self, nonce: &[u8; 12], open: &[u8], data: &[u8]) -> Option<(Vec<u8>, [u8; 16])> {
        let mut tag = [0u8; TAG];
        let out = self.run(true, nonce, open, data, &mut tag)?;
        Some((out, tag))
    }

    pub fn unlock(
        &self,
        nonce: &[u8; 12],
        open: &[u8],
        data: &[u8],
        tag: &[u8; 16],
    ) -> Option<Vec<u8>> {
        self.run(false, nonce, open, data, &mut { *tag })
    }
}

/// Remembers the last 128 numbers.
#[derive(Default)]
struct Seen {
    newest: u64,
    /// Bit n: `newest - n` was there.
    list: u128,
}

impl Seen {
    fn is_new(&self, number: u64) -> bool {
        match self.newest.checked_sub(number) {
            None => true,
            Some(age) => age < 128 && self.list >> age & 1 == 0,
        }
    }

    fn note(&mut self, number: u64) {
        if let Some(ahead) = number.checked_sub(self.newest).filter(|a| *a > 0) {
            self.list = if ahead < 128 { self.list << ahead } else { 0 };
            self.newest = number;
        }
        self.list |= 1 << (self.newest - number);
    }
}

struct Peer {
    session: Session,
    out: Key,
    sent: u64,
    into: Key,
    seen: Seen,
    /// Packets of theirs that came in.
    got: u64,
}

pub struct Seal {
    key: [u8; 32],
    me: Session,
    greeting: Key,
    greeted: u64,
    /// The session last heard of, given back in greetings.
    heard: Session,
    peer: Option<Peer>,
    /// Sessions that were the friend's before: never again.
    old: Vec<Session>,
}

#[derive(Debug, PartialEq)]
pub enum Opened {
    /// `new`: the friend is there, or started again. `answer`: they wait for a
    /// greeting from us.
    Greeting {
        new: bool,
        answer: bool,
    },
    Data(Vec<u8>),
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    NotOurs,
    OtherVersion(u8),
    /// Another key, changed on the way, or taken before.
    Locked,
}

fn nonce(number: u64) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[4..].copy_from_slice(&number.to_le_bytes());
    out
}

impl Seal {
    /// `None` when Windows refuses.
    pub fn new(key: [u8; 32]) -> Option<Seal> {
        let me = random()?;
        Some(Seal {
            key,
            me,
            greeting: Self::greeting_key(&key, &me)?,
            greeted: 0,
            heard: [0; 16],
            peer: None,
            old: Vec::new(),
        })
    }

    fn greeting_key(key: &[u8; 32], from: &Session) -> Option<Key> {
        Key::new(&hmac(key, &[b"greeting".as_slice(), from].concat())?)
    }

    fn data_key(&self, from: &Session, to: &Session) -> Option<Key> {
        Key::new(&hmac(&self.key, &[b"data".as_slice(), from, to].concat())?)
    }

    pub fn connected(&self) -> bool {
        self.peer.is_some()
    }

    /// How many packets the friend sent since they are there, as far as we
    /// know, and how many of them came in.
    pub fn packets(&self) -> (u64, u64) {
        let peer = self.peer.as_ref();
        peer.map_or((0, 0), |p| (p.seen.newest, p.got))
    }

    fn write(kind: u8, me: &Session, number: u64, key: &Key, data: &[u8]) -> Option<Vec<u8>> {
        let mut out = Vec::with_capacity(data.len() + EXTRA);
        out.extend(MAGIC);
        out.extend([VERSION, kind]);
        out.extend(me);
        out.extend(number.to_le_bytes());
        let (locked, tag) = key.lock(&nonce(number), &out, data)?;
        out.extend(locked);
        out.extend(tag);
        Some(out)
    }

    pub fn greet(&mut self) -> Option<Vec<u8>> {
        self.greeted += 1;
        Self::write(
            GREETING,
            &self.me,
            self.greeted,
            &self.greeting,
            &self.heard,
        )
    }

    /// `None` as long as the friend is not there.
    pub fn seal(&mut self, data: &[u8]) -> Option<Vec<u8>> {
        let peer = self.peer.as_mut()?;
        peer.sent += 1;
        Self::write(DATA, &self.me, peer.sent, &peer.out, data)
    }

    pub fn open(&mut self, packet: &[u8]) -> Result<Opened, Refused> {
        if packet.get(..4) != Some(&MAGIC) {
            return Err(Refused::NotOurs);
        }
        match packet.get(4) {
            Some(&VERSION) => {}
            Some(&other) => return Err(Refused::OtherVersion(other)),
            None => return Err(Refused::NotOurs),
        }
        self.open_ours(packet).ok_or(Refused::Locked)
    }

    fn open_ours(&mut self, packet: &[u8]) -> Option<Opened> {
        let (head, rest) = packet.split_first_chunk::<HEAD>()?;
        let (data, tag) = rest.split_last_chunk::<TAG>()?;
        let from: Session = head[6..22].try_into().ok()?;
        let number = u64::from_le_bytes(head[22..].try_into().ok()?);
        // Our own, sent back by someone.
        if from == self.me {
            return None;
        }
        match head[5] {
            GREETING => {
                let key = Self::greeting_key(&self.key, &from)?;
                let heard = key.unlock(&nonce(number), head, data, tag)?;
                self.greeted_by(from, heard.try_into().ok()?)
            }
            DATA => {
                let peer = self.peer.as_mut().filter(|p| p.session == from)?;
                if !peer.seen.is_new(number) {
                    return None;
                }
                let data = peer.into.unlock(&nonce(number), head, data, tag)?;
                peer.seen.note(number);
                peer.got += 1;
                Some(Opened::Data(data))
            }
            _ => None,
        }
    }

    fn greeted_by(&mut self, from: Session, heard: Session) -> Option<Opened> {
        if self.old.contains(&from) {
            return None;
        }
        self.heard = from;
        let known = self.peer.as_ref().is_some_and(|p| p.session == from);
        let new = !known && heard == self.me;
        if new {
            let peer = Peer {
                session: from,
                out: self.data_key(&self.me, &from)?,
                sent: 0,
                into: self.data_key(&from, &self.me)?,
                seen: Seen::default(),
                got: 0,
            };
            self.old
                .extend(self.peer.replace(peer).map(|before| before.session));
        }
        Some(Opened::Greeting {
            new,
            answer: new || heard != self.me,
        })
    }
}
