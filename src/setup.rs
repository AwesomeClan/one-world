//! `one-world-link.txt`: who decides, the key, and where the friend is.

use std::net::{SocketAddr, ToSocketAddrs};

pub const PORT: u16 = 47_650;

pub struct Setup {
    /// Decides who plays whom and what time it is.
    pub host: bool,
    pub key: [u8; 32],
    pub port: u16,
    /// `address` or `address:port`.
    pub friend: Option<String>,
    /// As a guest, play on the host's saves.
    pub shared_saves: bool,
}

/// The error is for the log and never holds the key.
pub fn read(text: &str) -> Result<Setup, String> {
    let (mut host, mut key, mut port, mut friend) = (None, None, PORT, None);
    let mut shared = true;
    // Notepad may put a mark in front.
    for line in text.trim_start_matches('\u{FEFF}').lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (word, value) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let value = value.trim();
        match word {
            "role" => {
                host = Some(match value {
                    "host" => true,
                    "guest" => false,
                    _ => return Err("role must be host or guest".into()),
                });
            }
            "key" => key = Some(read_key(value).ok_or("the key is not complete")?),
            "port" => {
                port = value
                    .parse()
                    .ok()
                    .filter(|p| *p > 0)
                    .ok_or("the port is not a number")?;
            }
            "saves" => {
                shared = match value {
                    "shared" => true,
                    "own" => false,
                    _ => return Err("saves must be shared or own".into()),
                };
            }
            "friend" => friend = (!value.is_empty()).then(|| value.to_owned()),
            _ => return Err(format!("\"{word}\" is not known")),
        }
    }
    Ok(Setup {
        host: host.ok_or("no line with role")?,
        key: key.ok_or("no line with key")?,
        port,
        friend,
        shared_saves: shared,
    })
}

fn read_key(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// May ask the internet for a name. An address of the old kind is preferred,
/// since both sides are more likely to have one.
pub fn find(friend: &str) -> Option<SocketAddr> {
    let list: Vec<SocketAddr> = match friend.to_socket_addrs() {
        Ok(list) => list.collect(),
        Err(_) => (friend.trim_matches(['[', ']']), PORT)
            .to_socket_addrs()
            .ok()?
            .collect(),
    };
    list.iter().find(|a| a.is_ipv4()).or(list.first()).copied()
}
