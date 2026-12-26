//! The host's saves on the guest's PC, with folders like larp's.

use one_world::link::Link;
use one_world::saves::{Watch, arrange, folder, store};
use std::fs;
use std::net::UdpSocket;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const PROFILE: &str = "0009000000000001/00000000-0000-0000-0000-00007952987a";

fn put(saves: &Path, slot: &str, data: &[u8]) {
    let at = saves.join(PROFILE).join(slot);
    fs::create_dir_all(&at).unwrap();
    for (name, data) in [("0", data), ("1", b"head"), ("manifest", b"m")] {
        fs::write(at.join(name), data).unwrap();
        let f = fs::File::options().write(true).open(at.join(name)).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(60))
            .unwrap();
    }
}

fn get(saves: &Path, slot: &str) -> Option<Vec<u8>> {
    fs::read(saves.join(PROFILE).join(slot).join("0")).ok()
}

/// A larp folder of its own, with one save and settings.
fn larp(name: &str, story: &[u8], settings: &[u8]) -> PathBuf {
    let at = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&at);
    fs::create_dir_all(at.join("mods")).unwrap();
    let saves = at.join("data/7952987A/saves");
    put(&saves, "SARC0015~f3ad/v9", b"older");
    put(&saves, "SARC0015~f3ad/v10", story);
    put(&saves, "Player~333d/v4", b"player");
    put(&saves, "SettingsProfileSettings~0b4e/v5", settings);
    folder(&at.join("mods")).unwrap()
}

const SLOT: &str = "SARC0015~f3ad/v10";
const SETTINGS: &str = "SettingsProfileSettings~0b4e/v5";

#[test]
fn both_stories_stay_apart() {
    let host = larp("host", b"host 1", b"host settings");
    let guest = larp("guest", b"own", b"own settings");
    let live = guest.join("saves");
    let mut watch = Watch::default();
    let first = watch.look(&host).unwrap().unwrap();
    assert!(watch.look(&host).unwrap().is_none(), "only when it changed");

    // Nothing from the host yet: nothing moves.
    assert_eq!(arrange(&guest, true).unwrap(), None);
    store(&guest, &first).unwrap();
    assert_eq!(
        get(&live, SLOT).unwrap(),
        b"own",
        "not before the next start"
    );
    arrange(&guest, true).unwrap().unwrap();
    assert_eq!(get(&live, SLOT).unwrap(), b"host 1");
    assert_eq!(get(&live, "SARC0015~f3ad/v9"), None);
    assert_eq!(get(&live, SETTINGS).unwrap(), b"own settings");
    assert_eq!(get(&guest.join("saves-own"), SLOT).unwrap(), b"own");

    // The guest's game saves too, the host's next one counts.
    put(&live, "SARC0015~f3ad/v11", b"guest's copy");
    assert_eq!(arrange(&guest, true).unwrap(), None);
    put(&host.join("saves"), "SARC0015~f3ad/v11", b"host 2");
    store(&guest, &watch.look(&host).unwrap().unwrap()).unwrap();
    arrange(&guest, true).unwrap().unwrap();
    assert_eq!(get(&live, "SARC0015~f3ad/v11").unwrap(), b"host 2");
    assert_eq!(get(&live, SETTINGS).unwrap(), b"own settings");

    // Back to the own story, and to the shared one again.
    for _ in 0..2 {
        arrange(&guest, false).unwrap().unwrap();
        assert_eq!(get(&live, SLOT).unwrap(), b"own");
        assert_eq!(arrange(&guest, false).unwrap(), None);
        arrange(&guest, true).unwrap().unwrap();
        assert_eq!(get(&live, "SARC0015~f3ad/v11").unwrap(), b"host 2");
        assert_eq!(get(&guest.join("saves-own"), SLOT).unwrap(), b"own");
    }

    // The PC went off between the two moves.
    fs::rename(&live, guest.join("saves-shared")).unwrap();
    arrange(&guest, false).unwrap();
    assert_eq!(get(&live, SLOT).unwrap(), b"own");

    // A file in use: everything stays.
    let open = fs::File::open(live.join(PROFILE).join(SLOT).join("0")).unwrap();
    assert!(arrange(&guest, true).is_err());
    drop(open);
    assert_eq!(get(&live, SLOT).unwrap(), b"own");
}

#[test]
fn not_while_it_is_written() {
    let host = larp("writing", b"1", b"s");
    fs::write(host.join("saves").join(PROFILE).join(SLOT).join("0"), b"2").unwrap();
    assert!(Watch::default().look(&host).unwrap().is_none());
}

#[test]
fn nothing_outside_the_folder() {
    let guest = larp("outside", b"own", b"s");
    let pack = |name: &str| {
        let mut out = (name.len() as u16).to_le_bytes().to_vec();
        out.extend(name.as_bytes());
        out.extend(1u32.to_le_bytes());
        out.push(7);
        out
    };
    let good = format!("{PROFILE}/{SLOT}/0");
    store(&guest, &pack(&good)).unwrap();
    for bad in [
        "../../../mods/evil.dll",
        "C:/x/y/v1/0",
        "0009000000000001/../SARC0001~a/v1/0",
        &good.replace("/0", "/evil.dll"),
        &good.replace("SARC0015~f3ad", "SARC0015~f3ad/.."),
        &good.replace("SARC0015~f3ad", "SettingsProfileSettings~0b4e"),
        &good.replace('/', "\\"),
        &format!("/{good}"),
    ] {
        assert!(store(&guest, &pack(bad)).is_err(), "{bad}");
    }
    let whole = pack(&good);
    assert!(store(&guest, &[whole.clone(), whole.clone()].concat()).is_err());
    assert!(store(&guest, &[]).is_err());
    for len in 1..whole.len() {
        assert!(store(&guest, &whole[..len]).is_err());
    }
}

#[test]
fn over_the_network() {
    let socket = || UdpSocket::bind("127.0.0.1:0").unwrap();
    let (a, b) = (socket(), socket());
    let at = a.local_addr().unwrap();
    let host = Link::start(a, None, [5; 32], 1, true).unwrap();
    let guest = Link::start(b, Some(at), [5; 32], 1, false).unwrap();
    // As large as a real set.
    let first: Vec<u8> = (0..2_000_000u32).map(|i| ((i * i) >> 7) as u8).collect();
    host.offer_saves(first.clone());
    guest.want_saves(None);
    let wait = || {
        let start = Instant::now();
        loop {
            if let Some(got) = guest.new_saves() {
                return (got, start.elapsed());
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let ((id, got), took) = wait();
    assert!(got == first);
    println!("2 MB in {took:?}");
    std::thread::sleep(Duration::from_millis(1500));
    assert!(guest.new_saves().is_none(), "not again");
    host.offer_saves(b"next".to_vec());
    let ((other, got), _) = wait();
    assert!(got == b"next" && other != id);
}
