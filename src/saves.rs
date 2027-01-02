//! The host's saves on the guest's PC. The guest's own are set aside, never
//! written over, and come back with `saves own` in the link file.
//!
//! Next to larp's `saves` folder:
//! - `saves-own`: the guest's own. While it is there, `saves` is the host's.
//! - `saves-new`: a complete set from the host, not in use yet.
//! - `saves-shared`: the host's set that was in use last.
//! - `saves-start`: the stories of the host's set as they were when the game
//!   started last.
//! - `saves-swapped`: a mark. The guest played a character the story has locked
//!   (`swap.rs`), so those go back to `saves-start` at the next start.

use std::fs;
use std::io::{Error, Result};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Far above a full set of slots (about 2 MB).
pub const MOST: usize = 32 << 20;
/// A version younger than this may still be written.
const SETTLED: Duration = Duration::from_secs(3);

/// larp's folder of this game, from the mod's own folder.
pub fn folder(mods: &Path) -> Option<PathBuf> {
    let data = mods.parent()?.join("data");
    let mut found = fs::read_dir(data)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| ["saves", "saves-own"].iter().any(|n| p.join(n).is_dir()));
    let one = found.next()?;
    // More than one game: no guessing.
    found.next().is_none().then_some(one)
}

/// The game's story slots and the profile that goes with them, not settings.
fn wanted(container: &str) -> bool {
    container.starts_with("Player~")
        || container
            .strip_prefix("SARC")
            .and_then(|r| r.split_once('~'))
            .is_some_and(|(n, _)| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `title/profile/container/v12/file`, with nothing in it that leads elsewhere.
fn allowed(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let plain = |p: &str| {
        (1..=80).contains(&p.len())
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'~')
    };
    let number = |p: &str| (1..=9).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
    let hex = |p: &str| p.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    parts.len() == 5
        && parts.iter().all(|p| plain(p))
        && parts[..2].iter().all(|p| p.len() >= 8 && hex(p))
        && wanted(parts[2])
        && parts[3].strip_prefix('v').is_some_and(number)
        && (number(parts[4]) || ["manifest", "blobs"].contains(&parts[4]))
}

fn folders(at: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(at)? {
        let entry = entry?;
        if entry.file_type()?.is_dir()
            && let Ok(name) = entry.file_name().into_string()
        {
            out.push((name, entry.path()));
        }
    }
    out.sort();
    Ok(out)
}

/// The newest version of every story slot, as (path from `saves`, file, time).
fn newest(saves: &Path) -> Result<Vec<(String, PathBuf, SystemTime)>> {
    let mut out = Vec::new();
    for (title, at) in folders(saves)? {
        for (profile, at) in folders(&at)? {
            for (container, at) in folders(&at)? {
                if !wanted(&container) {
                    continue;
                }
                let version = folders(&at)?
                    .into_iter()
                    .filter_map(|(n, p)| Some((n.strip_prefix('v')?.parse::<u32>().ok()?, n, p)))
                    .filter(|(_, _, p)| p.join("manifest").is_file())
                    .max();
                let Some((_, version, at)) = version else {
                    continue;
                };
                for file in fs::read_dir(&at)? {
                    let file = file?;
                    let name = file.file_name().to_string_lossy().into_owned();
                    let path = format!("{title}/{profile}/{container}/{version}/{name}");
                    if allowed(&path) {
                        out.push((path, file.path(), file.metadata()?.modified()?));
                    }
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The host's side: looks for a changed set of saves.
#[derive(Default)]
pub struct Watch {
    known: Vec<(String, SystemTime)>,
}

impl Watch {
    /// The whole set as one piece, when it changed and nothing is being written.
    pub fn look(&mut self, folder: &Path) -> Result<Option<Vec<u8>>> {
        let files = newest(&folder.join("saves"))?;
        let now: Vec<_> = files.iter().map(|(n, _, t)| (n.clone(), *t)).collect();
        let writing = |t: &SystemTime| t.elapsed().is_ok_and(|e| e < SETTLED);
        if files.is_empty() || now == self.known || now.iter().any(|(_, t)| writing(t)) {
            return Ok(None);
        }
        let mut out = Vec::new();
        for (name, path, _) in &files {
            let data = fs::read(path)?;
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(name.as_bytes());
            out.extend((data.len() as u32).to_le_bytes());
            out.extend(data);
        }
        if out.len() > MOST {
            return Err(Error::other("the saves are too large"));
        }
        self.known = now;
        Ok(Some(out))
    }
}

fn unpack(mut rest: &[u8]) -> Option<Vec<(&str, &[u8])>> {
    let mut out: Vec<(&str, &[u8])> = Vec::new();
    while !rest.is_empty() {
        let (len, r) = rest.split_first_chunk::<2>()?;
        let (name, r) = r.split_at_checked(u16::from_le_bytes(*len).into())?;
        let (len, r) = r.split_first_chunk::<4>()?;
        let (data, r) = r.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        let name = std::str::from_utf8(name).ok()?;
        if !allowed(name) || out.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            return None;
        }
        out.push((name, data));
        rest = r;
    }
    let slots = out.iter().any(|(n, _)| n.contains("/SARC"));
    slots.then_some(out)
}

/// Every container of the story in there, with its path from `saves`.
fn stories(saves: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut out = Vec::new();
    for (title, at) in folders(saves)? {
        for (profile, at) in folders(&at)? {
            for (container, at) in folders(&at)? {
                if wanted(&container) {
                    out.push((Path::new(&title).join(&profile).join(container), at));
                }
            }
        }
    }
    Ok(out)
}

fn copy_all(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_all(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

const START: &str = "saves-start";
const SWAPPED: &str = "saves-swapped";

/// What is saved from now on does not count, see `put_back`.
pub fn mark(folder: &Path) -> Result<()> {
    fs::write(folder.join(SWAPPED), b"")
}

/// The stories of the host's set as they were at the last start, if they were
/// marked. Only before the game opens its saves. Stopped halfway it begins anew
/// the next time.
pub fn put_back(folder: &Path) -> Result<bool> {
    let [live, own, start, mark] = ["saves", "saves-own", START, SWAPPED].map(|n| folder.join(n));
    if !mark.exists() {
        return Ok(false);
    }
    let all = if live.exists() && own.exists() && start.exists() {
        stories(&start)?
    } else {
        Vec::new()
    };
    if !all.is_empty() {
        for (_, at) in stories(&live)? {
            fs::remove_dir_all(at)?;
        }
        for (path, at) in &all {
            copy_all(at, &live.join(path))?;
        }
    }
    fs::remove_file(mark)?;
    Ok(!all.is_empty())
}

/// Keeps the stories of the host's set as they are now. False if it is not the
/// host's set that is in place. Only before the game opens its saves.
pub fn keep_start(folder: &Path) -> Result<bool> {
    let [live, own, start, part] =
        ["saves", "saves-own", START, "saves-start-part"].map(|n| folder.join(n));
    if !live.exists() || !own.exists() {
        return Ok(false);
    }
    remove(&part)?;
    let all = stories(&live)?;
    for (path, at) in &all {
        copy_all(at, &part.join(path))?;
    }
    remove(&start)?;
    if all.is_empty() {
        return Ok(false);
    }
    fs::rename(part, start)?;
    Ok(true)
}

fn remove(at: &Path) -> Result<()> {
    if at.exists() {
        fs::remove_dir_all(at)
    } else {
        Ok(())
    }
}

/// The guest's side: keeps a complete set for `arrange`.
pub fn store(folder: &Path, bytes: &[u8]) -> Result<()> {
    let files = unpack(bytes).ok_or_else(|| Error::other("not a set of saves"))?;
    let part = folder.join("saves-part");
    remove(&part)?;
    for (name, data) in files {
        let to = part.join(name);
        debug_assert!(
            Path::new(name)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        );
        fs::create_dir_all(to.parent().unwrap_or(&part))?;
        fs::write(to, data)?;
    }
    remove(&folder.join("saves-new"))?;
    fs::rename(part, folder.join("saves-new"))
}

/// The guest keeps their own picture and sound settings.
fn keep_settings(from: &Path, to: &Path) -> Result<()> {
    for (title, at) in folders(from)? {
        for (profile, at) in folders(&at)? {
            for (container, at) in folders(&at)? {
                let target = to.join(&title).join(&profile).join(&container);
                if wanted(&container) || target.exists() {
                    continue;
                }
                for (version, at) in folders(&at)? {
                    fs::create_dir_all(target.join(&version))?;
                    for file in fs::read_dir(at)? {
                        let file = file?;
                        fs::copy(file.path(), target.join(&version).join(file.file_name()))?;
                    }
                }
            }
        }
    }
    Ok(())
}

/// Moves `a` to `b` and `c` to `a`, or nothing.
fn turn(a: &Path, b: &Path, c: &Path) -> Result<()> {
    fs::rename(a, b)?;
    fs::rename(c, a).inspect_err(|_| {
        let _ = fs::rename(b, a);
    })
}

/// Puts the right set in place. Only before the game opens its saves.
/// Returns what was done, if anything.
pub fn arrange(folder: &Path, shared: bool) -> Result<Option<&'static str>> {
    let [live, own, new, last] =
        ["saves", "saves-own", "saves-new", "saves-shared"].map(|n| folder.join(n));
    // Stopped halfway the last time.
    if !live.exists() && own.exists() {
        fs::rename(&own, &live)?;
    }
    if !live.exists() {
        return Ok(None);
    }
    if !shared {
        if !own.exists() {
            return Ok(None);
        }
        remove(&last)?;
        turn(&live, &last, &own)?;
        return Ok(Some("your own saves are back"));
    }
    if own.exists() {
        if !new.exists() {
            return Ok(None);
        }
        keep_settings(&live, &new)?;
        remove(&last)?;
        turn(&live, &last, &new)?;
        return Ok(Some("the host's newest save is in place"));
    }
    let from = if new.exists() { new } else { last };
    if !from.exists() {
        return Ok(None);
    }
    keep_settings(&live, &from)?;
    turn(&live, &own, &from)?;
    Ok(Some(
        "the host's save is in place, your own are kept in saves-own",
    ))
}
