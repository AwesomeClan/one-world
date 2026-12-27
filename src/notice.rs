//! For the log: what the people around do about the two players. Who aims at
//! them, whom the game offers to talk to, whose game they live in, and whether
//! they are scared, run, fight or answer. A line for each change.

use crate::garage::Someone;
use crate::hook::{self, Handle};
use std::collections::HashMap;
use std::time::{Duration, Instant};

const LOOK: Duration = Duration::from_millis(250);
const NEAR: f32 = 20.0;
/// People looked at each time, the nearest first.
const MOST: usize = 10;
/// Lines each time: a panic in the street is no reason to fill the log.
const LINES: usize = 5;
/// Somebody not seen for this long starts anew.
const GONE: Duration = Duration::from_secs(20);

/// Who is aimed at or spoken to and does nothing about it for this long is
/// said to ignore it.
const PATIENCE: Duration = Duration::from_millis(1500);

#[derive(Default)]
struct Known {
    said: String,
    seen: Option<Instant>,
    /// What they did at the last look.
    doing: Vec<u16>,
    /// Since when we or the friend aim at them, and whether it was judged.
    aimed: [Option<(Instant, bool)>; 2],
    /// Which keys were pressed with the prompt on them, when, and what they
    /// did before.
    asked: Option<(String, Instant, Vec<u16>)>,
}

#[derive(Default)]
pub struct Notices {
    looked: Option<Instant>,
    known: HashMap<u32, Known>,
    /// What was held down at the last look.
    keys: String,
}

/// The other side of it.
pub struct Friend {
    pub body: Option<Handle>,
    pub place: [f32; 3],
    /// Whom they aim at, by the host's number.
    pub aim: Option<u32>,
}

impl Notices {
    /// # Safety
    /// In place of the game's scripts step, with people of this frame.
    pub unsafe fn step(&mut self, host: bool, me: Someone, friend: Option<Friend>) {
        if self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return;
        }
        let now = Instant::now();
        self.looked = Some(now);
        self.known
            .retain(|_, k| k.seen.is_some_and(|t| now - t < GONE));
        let keys = unsafe { hook::keys() };
        let pressed = keys != self.keys && keys != "none";
        let place = |at: *const u8| crate::car::place_of(&unsafe { hook::matrix(at) });
        let here = place(me.person);
        let body = friend.as_ref().and_then(|f| f.body);
        let body_at = body.map_or(std::ptr::null(), |b| unsafe { hook::person(b) });
        let (aimed, focused) = unsafe { (hook::aimed_person(), hook::focused_person()) };
        // Whose they are and the number both games know them by.
        let mut whose: HashMap<*const u8, (u32, &str)> = HashMap::new();
        crate::with_street(|s| {
            let copies = s.copies().into_iter().map(|(at, id)| (at, (id, "a copy")));
            let ours = s
                .ours()
                .into_iter()
                .map(|(at, id)| (at, (id, "given to us")));
            whose.extend(copies.chain(ours));
        });
        let far = |at: *const u8| {
            let to_us = crate::skeleton::apart(place(at), here);
            let to_them = friend.as_ref().map(|f| f.place);
            let to_them = to_them.map_or(f32::MAX, |p| crate::skeleton::apart(place(at), p));
            (to_us, to_them)
        };
        const PEOPLE: usize = 3;
        let mut near: Vec<_> = unsafe { hook::everyone(PEOPLE) }
            .into_iter()
            .filter(|(id, at)| {
                *at != me.person && *at != body_at && !unsafe { hook::is_player(*id) }
            })
            .map(|(id, at)| (id, at, far(at)))
            .filter(|p| p.2.0.min(p.2.1) < NEAR)
            .collect();
        near.sort_by(|a, b| a.2.0.min(a.2.1).total_cmp(&b.2.0.min(b.2.1)));
        let mut lines = 0;
        for (number, at, (to_us, to_them)) in near.into_iter().take(MOST) {
            let (id, whose) = match (whose.get(&at), host) {
                (Some((id, whose)), _) => (*id, *whose),
                (None, true) if crate::with_street(|s| s.is_lent(number)) => {
                    (number, "given to the friend")
                }
                (None, true) => (number, "ours"),
                (None, false) => (number, "only here"),
            };
            let lives_here = !matches!(whose, "a copy" | "given to the friend");
            let mut what: Vec<String> = Vec::new();
            if at == aimed {
                what.push("we aim at them".into());
            }
            if at == focused {
                what.push("our prompt is on them".into());
            }
            if friend.as_ref().is_some_and(|f| f.aim == Some(id)) {
                what.push("the friend aims at them".into());
            }
            let theirs_aim = friend.as_ref().is_some_and(|f| f.aim == Some(id));
            let watched = at == aimed || at == focused || theirs_aim;
            let mood = match unsafe { hook::spare_handle(at) } {
                Some(who) => unsafe { hook::mood(who, me.handle, body) },
                None => vec!["no handle".into()],
            };
            // Hands up because we told them to is no mood of the game.
            let up = unsafe { hook::hook_world::hands_up(at) };
            let calm = mood.is_empty() && !up;
            what.extend(mood);
            if up {
                what.push("hands up for us or the friend".into());
            }
            if !unsafe { hook::visible(at) } {
                what.push("NOT SHOWN".into());
            }
            let doing = unsafe { hook::doing(at) };
            let list = |all: &[u16]| {
                let all: Vec<_> = all.iter().map(|k| format!("{k:x}")).collect();
                all.join(" ")
            };
            let known = self.known.entry(number).or_default();
            known.seen = Some(now);
            let model = unsafe { hook::entity_model(at) } as u32;
            let to_them = match to_them < f32::MAX {
                true => format!(", {to_them:.0} m from the friend"),
                false => String::new(),
            };
            let name = format!("npc {id:x} ({model:08x}, {whose}, {to_us:.0} m from us{to_them})");
            // Aimed at and nothing came of it.
            let aims = [(at == aimed, "us"), (theirs_aim, "the friend")];
            for (i, (aims, who)) in aims.into_iter().enumerate() {
                if !aims {
                    known.aimed[i] = None;
                    continue;
                }
                let (since, judged) = known.aimed[i].get_or_insert((now, false));
                if !*judged && now - *since >= PATIENCE {
                    *judged = true;
                    // A copy shows nothing of what they think: the game they
                    // live in judges it.
                    if calm && lives_here {
                        let doing = list(&doing);
                        crate::say(&format!("{name}: IGNORES the aim of {who}, does {doing}"));
                    }
                }
            }
            // Spoken to, or whatever the key is for right now.
            if at == focused && pressed {
                known.asked = Some((keys.clone(), now, known.doing.clone()));
            }
            if let Some((what, _, before)) = known.asked.take_if(|a| now - a.1 >= PATIENCE) {
                let answer = match calm && before == doing {
                    true if !lives_here => "nothing to see on a copy".to_owned(),
                    true => "IGNORES it".to_owned(),
                    false => format!("did {}, now does {}", list(&before), list(&doing)),
                };
                crate::say(&format!("{name}: we pressed {what}, {answer}"));
            }
            let what = if what.is_empty() {
                "calm".to_owned()
            } else {
                what.join(", ")
            };
            let before = match known.said.as_str() {
                "" => "calm",
                said => said,
            };
            // Those who are calm from the start are not worth a line. What
            // exactly they do is, as soon as somebody has to do with them.
            let other = known.doing != doing && (watched || !calm);
            if before != what || other {
                if lines >= LINES {
                    continue;
                }
                lines += 1;
                crate::say(&format!("{name}: {what}; does {}", list(&doing)));
            }
            (known.said, known.doing) = (what, doing);
        }
        // What is pressed while the game offers nobody: a prompt that is missing.
        if pressed && focused.is_null() && !self.known.is_empty() {
            crate::say(&format!("npc: keys {keys} with the prompt on nobody"));
        }
        self.keys = keys;
    }
}
