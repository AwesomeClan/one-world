//! What is the guest's own and is kept on their PC, in `one-world-me.txt` next
//! to the mod: who they look like, their clothes, their cash, their weapons,
//! and where they were. They play on a copy of the host's save, which knows nothing of it.
//!
//! Looking like somebody else: the game makes that person out of sight, what
//! they wear (their head and hair are pieces like the clothes) is read and put
//! on our own body, and they go away again.

use crate::arms::{Arms, Back, MOST_BULLETS, MOST_GUNS};
use crate::garage::Someone;
use crate::hook::hook_guns::{Arm, MOST_ON_IT};
use crate::hook::{self, Handle};
use crate::say;
use crate::skeleton::{Skeleton, apart};
use crate::wardrobe::Wardrobe;
use crate::wire::Clothes;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// What those without a name are called.
const NAMELESS: &str = "Person ";

/// Whom one can look like, as the menu shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Own,
    /// Whoever stands next to us, just as they are.
    Near,
    Model(u64),
}

static PEOPLE: Mutex<Vec<(String, Source)>> = Mutex::new(Vec::new());

fn people<T>(work: impl FnOnce(&mut Vec<(String, Source)>) -> T) -> T {
    let mut people = PEOPLE.lock().unwrap_or_else(PoisonError::into_inner);
    if people.is_empty() {
        people.push(("My own look".into(), Source::Own));
        people.push(("The person next to me".into(), Source::Near));
    }
    work(&mut people)
}

pub fn count() -> usize {
    people(|p| p.len())
}

/// The names from `from` on, `many` at most.
pub fn names(from: usize, many: usize) -> Vec<String> {
    people(|p| {
        p.iter()
            .skip(from)
            .take(many)
            .map(|p| p.0.clone())
            .collect()
    })
}

/// Everybody the game has: first those of the story by name, then the others.
///
/// # Safety
/// See `hook::set_clock`.
pub unsafe fn list_people() {
    let mut named = Vec::new();
    let mut nameless = Vec::new();
    let mut seen = HashSet::new();
    for (number, text) in unsafe { hook::characters() } {
        let model = unsafe { hook::model_of(number) };
        if model == 0 || !seen.insert(model) {
            continue;
        }
        match printable(&text) {
            text if text.is_empty() => nameless.push(model),
            text => named.push((text, Source::Model(model))),
        }
    }
    let story = seen.len();
    let street = unsafe { hook::people_models() };
    nameless.extend(street.into_iter().filter(|m| seen.insert(*m)));
    named.sort_by_key(|n| n.0.to_lowercase());
    nameless.sort_unstable();
    say(&format!(
        "me: {} people to choose, {} with a name, {story} of the story",
        named.len() + nameless.len(),
        named.len()
    ));
    let nameless = nameless.into_iter().enumerate();
    let nameless = nameless.map(|(n, m)| (format!("{NAMELESS}{}", n + 1), Source::Model(m)));
    people(|p| {
        p.truncate(2);
        p.extend(named);
        p.extend(nameless);
    });
}

/// Without the signs the game's texts are formatted with.
fn printable(text: &str) -> String {
    let mut out = String::new();
    for (at, part) in text.split('~').enumerate() {
        if at % 2 == 0 {
            out.extend(part.chars().filter(|c| !c.is_control()).take(40));
        }
    }
    out.trim().into()
}

/// After loading or a change of characters, before anything is put on.
const CALM: Duration = Duration::from_secs(3);
/// Somebody who does not come, with a model to load.
const LATE: Duration = Duration::from_secs(15);
/// They are dressed piece by piece: for so long nothing may change.
const DRESSED: Duration = Duration::from_secs(1);
/// Clothes nobody says anything about any more: the mod was off, or a load.
const LOST: Duration = Duration::from_secs(40);
/// Metres below us, where nobody sees them.
const BELOW: f32 = 40.0;
const KEEPS: Duration = Duration::from_secs(10);
/// After something new was put on.
const SOON: Duration = Duration::from_secs(2);
/// Whoever falls, flies or climbs is not at a place to come back to.
const STEADY: f32 = 1.5;
/// More pieces than anybody wears.
const MOST: usize = 256;
/// More than anybody carries.
const MOST_CASH: i64 = 1 << 40;
/// The game needs a moment for a change of money, and may refuse it.
const PAYS: Duration = Duration::from_secs(3);
const TRIES: u8 = 8;
/// Far outside of the map.
const WORLD: f32 = 20_000.0;

/// The look for while the host is our character and the other one is not free.
/// Not the name of anybody.
const SOMEBODY_ELSE: u32 = u32::MAX;
/// For so long it has to be the same who the host is.
const SURE: Duration = Duration::from_secs(3);
/// Fewer pieces than this are not all of a person.
const WHOLE: usize = 20;

const NOBODY: usize = usize::MAX;
static CHOSEN: AtomicUsize = AtomicUsize::new(NOBODY);
static STATUS: Mutex<String> = Mutex::new(String::new());

pub fn choose(which: usize) {
    CHOSEN.store(which, Ordering::Relaxed);
}

/// For the menu, empty for nothing.
pub fn status() -> String {
    STATUS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

fn tell(text: String) {
    say(&format!("me: {text}"));
    *STATUS.lock().unwrap_or_else(PoisonError::into_inner) = text;
}

/// One of the two main characters, as the guest has them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub wears: Clothes,
    /// Before they looked like somebody else; empty while they do not.
    pub own: Clothes,
    /// That somebody: their model, and all that they wear. On a body of another
    /// model only some of it fits.
    pub guise: Option<(u64, Clothes)>,
    /// What they carry, not what is in the bank.
    pub cash: Option<i64>,
    /// `None` until it was looked at once: then it is what the host's save has.
    pub arms: Option<Arms>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Saved {
    pub place: Option<[f32; 3]>,
    pub who: BTreeMap<u32, Kept>,
}

fn write_clothes(out: &mut String, what: &str, clothes: &Clothes) {
    for [a, b] in &clothes.items {
        let _ = writeln!(out, "{what} piece {a:08x} {b:08x}");
    }
    for [a, b, c] in &clothes.marks {
        let _ = writeln!(out, "{what} mark {a:08x} {b:08x} {c:08x}");
    }
}

impl Saved {
    pub fn text(&self) -> String {
        let mut out = String::from("one world me 1\n");
        if let Some([x, y, z]) = self.place {
            let _ = writeln!(out, "place {x} {y} {z}");
        }
        for (who, kept) in &self.who {
            let _ = writeln!(out, "who {who:08x}");
            if let Some(cash) = kept.cash {
                let _ = writeln!(out, "cash {cash}");
            }
            if let Some(arms) = &kept.arms {
                let _ = writeln!(out, "arms");
                for arm in &arms.guns {
                    let _ = write!(out, "gun {:08x}", arm.kind);
                    for part in &arm.parts {
                        let _ = write!(out, " {part:08x}");
                    }
                    out.push('\n');
                }
                for [kind, many] in &arms.bullets {
                    let _ = writeln!(out, "bullets {kind:08x} {many}");
                }
            }
            write_clothes(&mut out, "wears", &kept.wears);
            write_clothes(&mut out, "own", &kept.own);
            if let Some((model, wears)) = &kept.guise {
                let _ = writeln!(out, "guise {model:016x}");
                write_clothes(&mut out, "guise", wears);
            }
        }
        out + "end\n"
    }

    /// `None` for anything that is not whole: better nothing than half a body.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != "one world me 1" {
            return None;
        }
        let mut saved = Self::default();
        let mut who = None;
        for line in lines {
            let words: Vec<&str> = line.split_whitespace().collect();
            let hex = |at: usize| u32::from_str_radix(words.get(at)?, 16).ok();
            match words[..] {
                ["end"] => return Some(saved),
                ["place", x, y, z] => {
                    let place = [x.parse().ok()?, y.parse().ok()?, z.parse().ok()?];
                    let good = |v: &f32| v.is_finite() && v.abs() < WORLD;
                    saved.place = Some(place).filter(|p| p.iter().all(good));
                }
                ["who", _] => {
                    who = Some(hex(1)?);
                    saved.who.entry(who?).or_default();
                }
                ["cash", cash] => {
                    let cash = cash.parse().ok().filter(|c| (0..=MOST_CASH).contains(c))?;
                    saved.who.get_mut(&who?)?.cash = Some(cash);
                }
                ["arms"] => saved.who.get_mut(&who?)?.arms = Some(Arms::default()),
                ["gun", _, ..] => {
                    let guns = &mut saved.who.get_mut(&who?)?.arms.as_mut()?.guns;
                    let parts: Option<Vec<u32>> = (2..words.len()).map(hex).collect();
                    let parts = parts.filter(|p| p.len() <= MOST_ON_IT)?;
                    if guns.len() >= MOST_GUNS {
                        return None;
                    }
                    let kind = hex(1)?;
                    guns.push(Arm { kind, parts });
                }
                ["bullets", _, many] => {
                    let bullets = &mut saved.who.get_mut(&who?)?.arms.as_mut()?.bullets;
                    let many = many.parse().ok().filter(|m| *m <= MOST_BULLETS)?;
                    if bullets.len() >= MOST_GUNS {
                        return None;
                    }
                    bullets.push([hex(1)?, many]);
                }
                ["guise", model] => {
                    let model = u64::from_str_radix(model, 16).ok()?;
                    saved.who.get_mut(&who?)?.guise = Some((model, Clothes::default()));
                }
                [which @ ("wears" | "own" | "guise"), sort, ..] => {
                    let kept = saved.who.get_mut(&who?)?;
                    let clothes = match which {
                        "own" => &mut kept.own,
                        "guise" => &mut kept.guise.as_mut()?.1,
                        _ => &mut kept.wears,
                    };
                    if clothes.items.len() + clothes.marks.len() >= MOST {
                        return None;
                    }
                    match (sort, words.len()) {
                        ("piece", 4) => clothes.items.push([hex(2)?, hex(3)?]),
                        ("mark", 5) => clothes.marks.push([hex(2)?, hex(3)?, hex(4)?]),
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
        None
    }
}

/// Somebody on their way, to be read and sent away.
struct Fetch {
    who: String,
    model: u64,
    number: u32,
    since: Instant,
    ordered: bool,
    body: Option<Handle>,
    seen: Option<(Clothes, Instant)>,
}

/// How we are in this frame.
#[derive(Clone, Copy)]
pub struct Now {
    pub me: Someone,
    pub character: u32,
    /// Whether the host is the same character and we can't be the other one,
    /// `None` while that is not known.
    pub doubled: Option<bool>,
    /// A mission, a scene, a trip or noclip: nothing is put on or kept.
    pub busy: bool,
}

#[derive(Default)]
pub struct Me {
    saved: Saved,
    /// The text of the file, once it was looked for.
    file: Option<String>,
    who: Option<(u32, u32, Instant)>,
    back: bool,
    fetch: Option<Fetch>,
    numbers: u32,
    /// We are somebody else because the host is our character.
    other: bool,
    /// Since when that is not right any more.
    turned: Option<Instant>,
    /// And the player chose who; the other main character if not.
    chose: bool,
    /// Before the new look is on: what to keep when it is.
    before: Option<Clothes>,
    /// How many pieces of somebody were asked for, and when they were put on:
    /// what does not fit is left out by the game without a word.
    fits: Option<(usize, Option<Instant>)>,
    /// Since when something is on its way onto us.
    putting: Option<Instant>,
    looked: Option<Instant>,
    /// What we carried the last time, until we have it again; how often the
    /// game was asked, and when.
    owed: Option<(i64, u8, Option<Instant>)>,
    arms: Back,
    last: Option<[f32; 3]>,
}

impl Me {
    fn load(&mut self) {
        if self.file.is_some() {
            return;
        }
        let text = std::fs::read_to_string(crate::beside_dll(FILE)).unwrap_or_default();
        if let Some(saved) = Saved::read(&text) {
            say(&format!(
                "me: kept from last time, {} characters, place {}",
                saved.who.len(),
                saved.place.is_some()
            ));
            self.saved = saved;
        } else if !text.is_empty() {
            say("me: what was kept can't be read, it begins anew");
        }
        self.file = Some(text);
    }

    /// Where we were the last time.
    pub fn place(&mut self) -> Option<[f32; 3]> {
        self.load();
        self.saved.place
    }

    pub fn is_fetching(&self) -> bool {
        self.fetch.is_some()
    }

    /// # Safety
    /// See `hook::set_clock`.
    pub unsafe fn stop(&mut self) {
        if let Some(body) = self.fetch.take().and_then(|f| f.body) {
            unsafe { hook::delete_person(body) };
        }
    }

    /// # Safety
    /// In place of the game's scripts step, with people of this frame.
    pub unsafe fn step(&mut self, now: Now, wardrobe: &mut Wardrobe) {
        self.load();
        unsafe {
            self.arrivals();
            let who = (now.me.id, now.character);
            if self.who.is_none_or(|w| (w.0, w.1) != who) {
                self.stop();
                self.who = Some((who.0, who.1, Instant::now()));
                (self.back, self.putting) = (false, None);
                (self.before, self.last, self.owed) = (None, None, None);
                self.arms.begin(None);
                (self.other, self.turned) = (false, None);
                (self.chose, self.fits) = (false, None);
            }
            if self.who.is_some_and(|w| w.2.elapsed() < CALM) {
                return;
            }
            if let Some(worn) = wardrobe.put_on() {
                self.is_on(worn, now.character);
            } else if self.putting.is_some_and(|t| t.elapsed() >= LOST) {
                self.is_on(false, now.character);
            }
            if now.busy {
                return;
            }
            if !self.back {
                self.back = true;
                let kept = self.saved.who.get(&now.character);
                self.owed = kept.and_then(|k| Some((k.cash?, 0, None)));
                // The first time as the other one they have what they had.
                let other = || {
                    let other = hook::other_than(now.character)?;
                    self.saved.who.get(&other)?.arms.clone()
                };
                self.arms
                    .begin(kept.and_then(|k| k.arms.clone()).or_else(other));
                if let Some(wears) = kept.map(|k| &k.wears).filter(|w| !w.items.is_empty())
                    && hook::worn(now.me.handle).as_ref() != Some(wears)
                {
                    say("me: the clothes from last time go on");
                    self.putting = Some(Instant::now());
                    wardrobe.put(wears.clone());
                }
                return;
            }
            self.pay(now.character);
            self.arms.step(now.me);
            self.turn(now, wardrobe);
            let chosen = CHOSEN.swap(NOBODY, Ordering::Relaxed);
            let chosen = people(|p| p.get(chosen).cloned());
            if let Some((who, source)) = chosen.filter(|_| self.putting.is_none()) {
                self.stop();
                self.begin(who, source, now, wardrobe);
            }
            if self.putting.is_none() {
                self.whole(now, wardrobe);
            }
            if self.fetch.is_some() {
                self.go_on(now, wardrobe);
            } else if self.putting.is_none() && self.looked.is_none_or(|t| t.elapsed() >= KEEPS) {
                self.looked = Some(Instant::now());
                self.keep(now);
            }
        }
    }

    /// Whose look it is that we have on.
    fn look(&self, character: u32) -> u32 {
        if self.other && self.chose {
            SOMEBODY_ELSE
        } else {
            character
        }
    }

    /// Whether we have settled on being somebody else by now.
    pub fn is_other(&self) -> bool {
        self.other
    }

    /// Whose body the host is to show us with, and all that one wears, while
    /// both play the same character.
    ///
    /// # Safety
    /// See `step`.
    pub unsafe fn guise(&self, character: u32) -> Option<(u64, Clothes)> {
        if !self.other {
            return None;
        }
        if self.chose {
            return self.saved.who.get(&SOMEBODY_ELSE)?.guise.clone();
        }
        let other = hook::other_than(character)?;
        let kept = self.saved.who.get(&other)?;
        let on = match kept.own.items.is_empty() {
            true => &kept.wears,
            false => &kept.own,
        };
        if on.items.len() < WHOLE {
            return None;
        }
        let model = unsafe { hook::model_of(other) };
        (model != 0).then(|| (model, on.clone()))
    }

    /// Whether all of somebody is on us: their own look comes back if not. The
    /// friend sees the whole person anyway while we are somebody else.
    unsafe fn whole(&mut self, now: Now, wardrobe: &mut Wardrobe) {
        let Some((asked, Some(when))) = self.fits else {
            return;
        };
        if when.elapsed() < SOON {
            return;
        }
        let Some(worn) = (unsafe { hook::worn(now.me.handle) }) else {
            return;
        };
        self.fits = None;
        let on = worn.items.len();
        say(&format!("me: {on} of {asked} pieces are on us"));
        if on * 4 >= asked * 3 {
            return;
        }
        let look = self.look(now.character);
        let kept = self.saved.who.entry(look).or_default();
        let own = std::mem::take(&mut kept.own);
        if look != SOMEBODY_ELSE {
            kept.guise = None;
        }
        if own.items.is_empty() {
            return;
        }
        tell(match look {
            SOMEBODY_ELSE => "That does not fit your body, so you keep your own look here. \
                              Your friend sees you as who you chose"
                .into(),
            _ => "That does not fit your body, your own look comes back".into(),
        });
        self.putting = Some(Instant::now());
        wardrobe.put(own);
    }

    /// The host became our character or is not any more: another look.
    unsafe fn turn(&mut self, now: Now, wardrobe: &mut Wardrobe) {
        let Some(doubled) = now.doubled.filter(|d| *d != self.other) else {
            self.turned = None;
            return;
        };
        let since = *self.turned.get_or_insert_with(Instant::now);
        if since.elapsed() < SURE || self.putting.is_some() {
            return;
        }
        let Some(worn) = (unsafe { hook::worn(now.me.handle) }) else {
            return;
        };
        unsafe { self.stop() };
        self.turned = None;
        if doubled {
            let mine = self.saved.who.entry(now.character).or_default();
            if mine.own.items.is_empty() {
                mine.wears = worn.clone();
            } else {
                // They chose somebody already, that stays.
                mine.wears = std::mem::take(&mut mine.own);
                let chosen = Kept {
                    wears: worn.clone(),
                    own: mine.wears.clone(),
                    guise: mine.guise.take(),
                    ..Kept::default()
                };
                self.saved.who.insert(SOMEBODY_ELSE, chosen);
            }
        }
        // Before 0.17.32 nobody kept whose body it was: those looks were never
        // whole.
        // And up to then their clothes went onto our own body.
        if let Some(k) = self.saved.who.get_mut(&SOMEBODY_ELSE)
            && !k.own.items.is_empty()
        {
            k.wears = std::mem::take(&mut k.own);
        }
        let known = self.saved.who.get(&SOMEBODY_ELSE);
        self.chose = doubled && known.is_some_and(|k| k.guise.is_some());
        self.other = doubled;
        if doubled && !self.chose {
            self.saved.who.remove(&SOMEBODY_ELSE);
        }
        let kept = self.saved.who.get(&self.look(now.character));
        let wears = kept.map(|k| k.wears.clone()).unwrap_or_default();
        say(&format!(
            "me: {}, chosen before: {}",
            if doubled {
                "the host is our character, we are somebody else"
            } else {
                "we are our character again"
            },
            self.chose
        ));
        if !wears.items.is_empty() && wears != worn {
            self.putting = Some(Instant::now());
            wardrobe.put(wears);
        }
        if doubled {
            let seen = unsafe { self.guise(now.character) }.is_some();
            unsafe { explain(now.character, self.chose, seen) };
        }
    }

    fn look_for(&mut self, who: String, model: u64) {
        tell(format!("Looking for {who}"));
        self.numbers = self.numbers.wrapping_add(1);
        self.fetch = Some(Fetch {
            who,
            model,
            number: self.numbers,
            since: Instant::now(),
            ordered: false,
            body: None,
            seen: None,
        });
    }

    unsafe fn begin(&mut self, who: String, source: Source, now: Now, wardrobe: &mut Wardrobe) {
        match source {
            Source::Own => {
                let look = self.look(now.character);
                let chose = std::mem::take(&mut self.chose);
                let own = match look {
                    SOMEBODY_ELSE => self.saved.who.remove(&SOMEBODY_ELSE).map(|k| k.own),
                    _ => self.saved.who.get_mut(&look).map(|k| {
                        k.guise = None;
                        k.own.clone()
                    }),
                };
                let Some(own) = own.filter(|o| !o.items.is_empty()) else {
                    let other = match hook::other_than(now.character) {
                        Some(hook::JASON) => "Jason",
                        _ => "Lucia",
                    };
                    tell(match (chose, self.other) {
                        (true, _) => format!("Your friend sees you as {other} again"),
                        (_, true) => format!("Your friend sees you as {other} already"),
                        _ => "You have your own look already".into(),
                    });
                    return;
                };
                tell("Your own look comes back".into());
                self.putting = Some(Instant::now());
                self.before = Some(Clothes::default());
                wardrobe.put(own);
            }
            Source::Near => match unsafe { nearest(now.me.person) } {
                Some((body, model, worn)) => unsafe {
                    self.wear("Them", body, model, worn, now, wardrobe);
                },
                None => tell("Nobody stands next to you".into()),
            },
            Source::Model(model) => self.look_for(who, model),
        }
    }

    /// Puts on what somebody else wears. While the friend is shown somebody else
    /// anyway, only they see it: clothes made for another body do not belong on
    /// ours.
    unsafe fn wear(
        &mut self,
        who: &str,
        body: *const u8,
        model: u64,
        worn: Clothes,
        now: Now,
        wardrobe: &mut Wardrobe,
    ) {
        let ours = unsafe { hook::worn(now.me.handle) }.unwrap_or_default();
        if self.other {
            let whole = ours.items.len() >= WHOLE;
            if !std::mem::replace(&mut self.chose, true) && whole {
                // What we have on stays with our character.
                let mine = self.saved.who.entry(now.character).or_default();
                if mine.own.items.is_empty() {
                    mine.wears = ours.clone();
                }
            }
            let as_who = if who == "Them" { "them" } else { who };
            let too = match crate::twin::is_on() {
                true => ", and so do you in a moment",
                false => "",
            };
            tell(format!("Your friend sees you as {as_who} now{too}"));
            let kept = self.saved.who.entry(SOMEBODY_ELSE).or_default();
            kept.guise = Some((model, worn));
            kept.wears = ours;
            return;
        }
        let (own, theirs) = unsafe { (bones_of(now.me.person), bones_of(body)) };
        if own != theirs {
            say(&format!("me: {who} has {theirs:?} bones, we have {own:?}"));
            tell("Their clothes are made for another body than yours".into());
            return;
        }
        let look = self.look(now.character);
        let kept = self.saved.who.entry(look).or_default();
        // The own look is what was worn before the first of the others.
        self.before = Some(match kept.own.items.is_empty() {
            true => ours,
            false => kept.own.clone(),
        });
        kept.guise = Some((model, worn.clone()));
        self.fits = Some((worn.items.len(), None));
        tell(format!("{who}: {} pieces go on", worn.items.len()));
        self.putting = Some(Instant::now());
        wardrobe.put(worn);
    }

    unsafe fn arrivals(&mut self) {
        for (number, handle) in hook::made_models() {
            match &mut self.fetch {
                Some(f) if f.number == number && f.body.is_none() => {
                    unsafe { hook::hold_body(handle) };
                    f.body = Some(handle);
                }
                _ => unsafe { hook::delete_person(handle) },
            }
        }
    }

    unsafe fn go_on(&mut self, now: Now, wardrobe: &mut Wardrobe) {
        let Some(fetch) = &mut self.fetch else { return };
        let who = fetch.who.clone();
        if fetch.since.elapsed() >= LATE {
            tell(format!("{who} did not come"));
            unsafe { self.stop() };
            return;
        }
        if let Some(body) = fetch.body {
            let worn = unsafe {
                if hook::person(body).is_null() {
                    None
                } else {
                    hook::worn(body)
                }
            };
            let Some(worn) = worn else { return };
            if !unsafe { hook::is_human(body) } {
                tell(format!("{who} is an animal, that does not fit"));
                unsafe { self.stop() };
                return;
            }
            match &fetch.seen {
                Some((seen, since)) if *seen == worn => {
                    if since.elapsed() < DRESSED {
                        return;
                    }
                }
                _ => {
                    fetch.seen = Some((worn, Instant::now()));
                    return;
                }
            }
            let model = fetch.model;
            // They go last: until then it is looked at.
            unsafe {
                self.wear(&who, hook::person(body), model, worn, now, wardrobe);
                self.stop();
            }
            return;
        }
        if fetch.ordered {
            return;
        }
        let model = fetch.model;
        unsafe {
            if hook::model_loaded(model) {
                let [x, y, z] = crate::car::place_of(&hook::matrix(now.me.person));
                fetch.ordered = hook::order_model(fetch.number, model, [x, y, z - BELOW]);
            } else {
                hook::load_model(model);
            }
        }
    }

    /// Our cash from the last time instead of what the host's save has.
    unsafe fn pay(&mut self, character: u32) {
        let Some((wanted, tries, asked)) = self.owed else {
            return;
        };
        if asked.is_some_and(|t| t.elapsed() < PAYS) {
            return;
        }
        let Some(purse) = (unsafe { hook::money(character, hook::WALLET) }) else {
            return;
        };
        match purse.next(wanted) {
            Some(change) if tries < TRIES => {
                unsafe { hook::change_cash(character, change) };
                self.owed = Some((wanted, tries + 1, Some(Instant::now())));
            }
            left => {
                let how = if left.is_none() {
                    "is back"
                } else {
                    "did not come back"
                };
                say(&format!("me: the cash from last time {how}"));
                self.owed = None;
            }
        }
    }

    /// What came of the clothes we asked for.
    ///
    /// # Safety
    /// See `step`.
    unsafe fn is_on(&mut self, worn: bool, character: u32) {
        self.putting = None;
        let before = self.before.take();
        if !worn {
            self.fits = None;
            tell("The game could not put that on".into());
            return;
        }
        if let Some((_, when)) = &mut self.fits {
            *when = Some(Instant::now());
        }
        if let Some(before) = before {
            let look = self.look(character);
            self.saved.who.entry(look).or_default().own = before;
            tell("Done, your friend sees it too".into());
        }
        // Kept once they are really there.
        self.looked = Instant::now().checked_sub(KEEPS - SOON);
    }

    unsafe fn keep(&mut self, now: Now) {
        unsafe {
            if hook::dead(now.me.person) {
                self.last = None;
                return;
            }
            if let Some(worn) = hook::worn(now.me.handle)
                && worn.items.len() + worn.marks.len() < MOST
            {
                let look = self.look(now.character);
                self.saved.who.entry(look).or_default().wears = worn;
            }
            if self.owed.is_none()
                && let Some(purse) = hook::money(now.character, hook::WALLET)
            {
                self.saved.who.entry(now.character).or_default().cash = Some(purse.sum().max(0));
            }
            let kept = self.saved.who.entry(now.character).or_default();
            if let Some(arms) = self.arms.now(now.me, kept.arms.as_ref()) {
                kept.arms = Some(arms);
            }
            let here = crate::car::place_of(&hook::matrix(now.me.person));
            let on_foot = hook::vehicle_of(now.me.id).is_null();
            let steady = self.last.is_some_and(|l| (l[2] - here[2]).abs() < STEADY);
            self.last = on_foot.then_some(here);
            if on_foot && steady && self.saved.place.is_none_or(|p| apart(p, here) > 1.0) {
                self.saved.place = Some(here);
            }
        }
        let text = self.saved.text();
        if self.file.as_ref() == Some(&text) {
            return;
        }
        let (part, whole) = (
            crate::beside_dll("one-world-me.part"),
            crate::beside_dll(FILE),
        );
        if let Err(e) = std::fs::write(&part, &text).and_then(|()| std::fs::rename(part, whole)) {
            say(&format!("me: can't be kept: {e}"));
        }
        self.file = Some(text);
    }
}

/// Why they are somebody else, in the game.
unsafe fn explain(character: u32, chose: bool, seen: bool) {
    if crate::swap::is_coming() {
        return;
    }
    let locked = if character == hook::JASON {
        "Lucia"
    } else {
        "Jason"
    };
    let words = match (chose, seen) {
        (true, _) => "Your friend sees you as who you chose. F4 changes who".into(),
        (_, true) if crate::twin::is_on() => format!(
            "{locked} is not free yet: you play on, and you both see you as {locked}. \
             F4 changes who"
        ),
        (_, true) => format!(
            "{locked} is not free yet: you play on, and your friend sees you as {locked}. \
             F4 changes who"
        ),
        _ => format!("{locked} is not free yet. F4 makes you somebody else for your friend"),
    };
    unsafe { hook::toast("One World", &words, 10.0) };
}

/// How many bones somebody has without their clothes.
unsafe fn bones_of(person: *const u8) -> Option<usize> {
    if person.is_null() {
        return None;
    }
    unsafe { Skeleton::read(hook::skeleton_of(person)) }.map(|s| s.base_bones)
}

/// The closest person around, who it is and what they wear.
unsafe fn nearest(me: *const u8) -> Option<(*const u8, u64, Clothes)> {
    unsafe {
        let here = crate::car::place_of(&hook::matrix(me));
        hook::everyone(KIND)
            .into_iter()
            .filter(|p| p.1 != me)
            .map(|p| (apart(here, crate::car::place_of(&hook::matrix(p.1))), p.1))
            .filter(|p| p.0 < NEAR)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|p| (p.1, hook::handle(p.1)))
            .filter(|p| p.1[0] != 0 && hook::is_human(p.1))
            .and_then(|(body, h)| Some((body, hook::model(h), hook::worn(h)?)))
    }
}

/// The game's list of people, and how close they have to be in metres.
const KIND: usize = 3;
const NEAR: f32 = 6.0;
const FILE: &str = "one-world-me.txt";
