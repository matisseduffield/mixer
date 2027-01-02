//! What is kept for next time: the two outputs on the switch, and where the popup was.

use crate::mix::{Hush, Kind, Output, State};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
    time::Duration,
};

/// An output on the switch. Plugged in elsewhere it gets another id, so its name counts as well.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Half {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    /// Others just like it that were there beside it, such as a second screen of the same make. Those are never it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    twins: BTreeSet<String>,
}

impl Half {
    pub fn of(output: &Output) -> Self {
        Self { id: output.id.clone(), name: output.name.clone(), kind: output.kind, twins: BTreeSet::new() }
    }

    /// The speakers and the headphones of one chip have the same name.
    fn is_like(&self, output: &Output) -> bool {
        output.name == self.name && output.kind == self.kind && !output.name.is_empty()
    }

    /// Whether it may be this one, plugged in elsewhere.
    fn may_be(&self, output: &Output) -> bool {
        self.is_like(output) && !self.twins.contains(&output.id)
    }

    /// The output it stands for, if that's plugged in.
    pub fn find<'a>(&self, outputs: &'a [Output]) -> Option<&'a Output> {
        let there = || outputs.iter().filter(|o| !o.off);
        there().find(|o| o.id == self.id).or_else(|| there().find(|o| self.may_be(o)))
    }
}

/// Keys held down, and the last one, as Windows counts them.
pub type Keys = Option<(u32, u32)>;

/// What the settings are about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    /// Whether a double-click on the icon swaps the two favourites.
    pub swap: bool,
    /// Those that open the popup, swap the favourites and mute the microphone.
    pub keys: [Keys; 3],
    /// Whether calls go along when another output is chosen.
    pub calls_along: bool,
    pub moving: bool,
    /// 0 is none, then quiet, then normal.
    pub sounds: u8,
    /// Whether programs have their name over the slider all the time.
    pub names: bool,
    /// How many of them are in view.
    pub rows: usize,
    /// Whether sliders show how loud it is right now.
    pub loud: bool,
    /// Whether there's a slider for everything over those of the programs.
    pub whole: bool,
    pub numbers: bool,
    /// How much one turn of the wheel does.
    pub step: u8,
    /// Whether a click on the icon opens the window rather than the popup.
    pub big: bool,
    /// Whether the popup goes once something was chosen from a list.
    pub close_after: bool,
    /// How long a program that has gone quiet stays, in seconds.
    pub stays: u64,
    /// Programs that never show up, by their key, with their name and file.
    pub hidden: BTreeMap<String, (String, String)>,
    /// Whether all of Sonar's outputs are in the lists, and not just the one for people.
    pub every: bool,
    /// Whether every program can be given an output of its own.
    pub own: bool,
    /// Outputs and microphones that are kept out of the lists, by their id, and what their owner calls and draws them.
    pub away: BTreeSet<String>,
    pub called: BTreeMap<String, String>,
    pub drawn: BTreeMap<String, Kind>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            swap: true,
            keys: [None; 3],
            calls_along: true,
            moving: true,
            sounds: 0,
            names: false,
            rows: 6,
            loud: true,
            whole: false,
            numbers: true,
            step: 2,
            big: false,
            close_after: false,
            stays: crate::mix::STAYS,
            hidden: BTreeMap::new(),
            every: false,
            own: false,
            away: BTreeSet::new(),
            called: BTreeMap::new(),
            drawn: BTreeMap::new(),
        }
    }
}

impl Prefs {
    /// One by one, so that something from a later version doesn't take the rest along.
    fn read(from: &serde_json::Value) -> Self {
        let mut good = serde_json::to_value(Self::default()).unwrap_or_default();
        for (name, value) in from.as_object().into_iter().flatten() {
            let mut tried = good.clone();
            tried[name] = value.clone();
            if serde_json::from_value::<Self>(tried.clone()).is_ok() {
                good = tried;
            }
        }
        let mut read: Self = serde_json::from_value(good).unwrap_or_default();
        read.rows = read.rows.clamp(1, 8);
        read.step = read.step.clamp(1, 20);
        read.sounds = read.sounds.min(2);
        // Two hours is the most there is to choose. With far more, Windows' clock couldn't say when that's over.
        read.stays = read.stays.min(24 * 60 * 60);
        read
    }

    /// What was said about a device goes along to its new id.
    pub fn carry(&mut self, from: &str, to: &str) {
        if let Some(called) = self.called.remove(from) {
            self.called.insert(to.to_owned(), called);
        }
        if let Some(drawn) = self.drawn.remove(from) {
            self.drawn.insert(to.to_owned(), drawn);
        }
        if self.away.remove(from) {
            self.away.insert(to.to_owned());
        }
    }

    /// Read later than it should have been: what was chosen meanwhile, when the usual counted, comes on top.
    fn after(self, meanwhile: &Self) -> Self {
        let read = |prefs: &Self| serde_json::to_value(prefs).unwrap_or_default();
        let (mut all, new, usual) = (read(&self), read(meanwhile), read(&Self::default()));
        for (name, value) in new.as_object().into_iter().flatten().filter(|(name, value)| usual[name.as_str()] != **value) {
            match (all.get_mut(name), value) {
                (Some(serde_json::Value::Object(all)), serde_json::Value::Object(more)) => all.extend(more.clone()),
                _ => all[name.as_str()] = value.clone(),
            }
        }
        let mut both = Self::read(&all);
        both.away.extend(self.away);
        // No two do the same.
        both.keys = [0, 1, 2].map(|at| meanwhile.keys[at].or(self.keys[at].filter(|keys| !meanwhile.keys.contains(&Some(*keys)))));
        both
    }

    /// Writes on every output and microphone what its owner made of it.
    pub fn dress(&self, state: &mut State) {
        for one in state.outputs.iter_mut().chain(&mut state.mics) {
            one.called = self.called.get(&one.id).cloned();
            one.drawn = self.drawn.get(&one.id).copied();
            one.hidden = self.away.contains(&one.id);
        }
        for place in state.apps.iter_mut().filter_map(|app| app.elsewhere.as_mut()) {
            let mut same = state.outputs.iter().filter(|o| o.name == *place);
            // Of two that are alike, nobody knows which it is.
            if let (Some(Output { called: Some(called), .. }), None) = (same.next(), same.next()) {
                *place = called.clone();
            }
        }
        state.every = self.every;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    /// The two that a double-click goes between.
    pub switch: [Option<Half>; 2],
    /// Whether somebody put it there. If not, something that fits better takes its place.
    pub picked: [bool; 2],
    /// Where calls went while an output was chosen, if that was another one.
    pub calls: BTreeMap<String, String>,
    /// Programs that were given an output here, by their key, and which one. Windows remembers that by itself: this is only to undo it once
    /// it's switched off, for those that don't run then as soon as they do.
    pub given: BTreeMap<String, String>,
    /// Whether the microphone was muted, so that another one is too if it takes over while Mixer is closed.
    pub hush: Option<Hush>,
    pub anchor: Option<(i32, i32)>,
    /// Where the window was and how big, in the screen's own dots, and whether it's open. A new version opens it again.
    pub desk: Option<(i32, i32, i32, i32)>,
    pub up: bool,
    pub prefs: Prefs,
    /// Favourites that were plugged in elsewhere, from which id to which. The popup has a copy of `prefs` where that has to be done too.
    #[serde(skip)]
    pub moved: Vec<(String, String)>,
    /// The file is there but couldn't be opened yet. Until it's read nothing is written over it.
    #[serde(skip)]
    pub unread: bool,
    /// Something here isn't in the file, as that couldn't be replaced the last time.
    #[serde(skip)]
    pub unsaved: bool,
}

impl Kept {
    /// Fills what's empty on the switch: something for the ears on the left, something for the room on the right. What was plugged in
    /// elsewhere gets its new id, or else it could be put on the other side as well. True if anything changed.
    pub fn fill(&mut self, state: &State) -> bool {
        let outputs = &state.outputs;
        let before = self.switch.clone();
        for side in [0, 1] {
            let other = self.switch[1 - side].as_ref().map(|half| half.id.clone());
            let Some(half) = &mut self.switch[side] else { continue };
            if outputs.iter().any(|o| o.id == half.id) {
                let twins: Vec<String> = outputs.iter().filter(|o| o.id != half.id && half.is_like(o)).map(|o| o.id.clone()).collect();
                half.twins.extend(twins);
                continue;
            }
            let mut same = outputs.iter().filter(|o| half.may_be(o) && Some(&o.id) != other.as_ref());
            // Of two that are alike, nobody knows which it was.
            if let (Some(moved), None) = (same.next(), same.next()) {
                let from = std::mem::replace(&mut half.id, moved.id.clone());
                self.prefs.carry(&from, &moved.id);
                self.moved.push((from, moved.id.clone()));
            }
        }
        for side in [0, 1] {
            let now = self.switch[side].as_ref();
            let here = now.and_then(|half| half.find(outputs));
            // What's unplugged keeps its place.
            if now.is_none() || here.is_some() && !self.picked[side] {
                let taken = self.switch[1 - side].as_ref().and_then(|half| half.find(outputs)).map(|o| o.id.clone());
                // Until Sonar says where it goes, nobody knows how well it fits. It may only not have started yet.
                let asked = here.is_some_and(|o| o.sonar() == Some("Gaming") && o.behind.is_none());
                let least = if asked { u8::MAX } else { here.map_or(0, |o| fits(state, side, o)) };
                let free = outputs.iter().rev().filter(|o| !o.off && Some(&o.id) != taken.as_ref());
                if let Some(best) = free.filter(|o| fits(state, side, o) > least).max_by_key(|o| fits(state, side, o)) {
                    self.switch[side] = Some(Half::of(best));
                }
            }
        }
        self.switch != before
    }

    /// Puts an output on one side. If it was on the other, they trade places.
    pub fn put(&mut self, side: usize, output: &Output) {
        self.put_half(side, Half::of(output));
    }

    fn put_half(&mut self, side: usize, new: Half) {
        let on_other = self.switch[1 - side].as_ref().is_some_and(|half| half.id == new.id);
        self.picked[side] = true;
        if on_other {
            self.switch.swap(0, 1);
            self.picked = [true; 2];
        } else if self.switch[side].as_ref().is_none_or(|half| half.id != new.id) {
            self.switch[side] = Some(new);
        }
    }

    /// Whatever can't be read, such as something a later version wrote, is left out and the rest still counts. If that's all of it, the
    /// file stays beside the new one, as `mixer.bad`. If it can't even be opened, or nothing can be put beside it, it's `unread`.
    pub fn load(path: &Path) -> Self {
        match patiently(&[10, 30, 60, 120, 250, 500, 1000], || std::fs::read(path)) {
            Ok(bytes) => Self::from(bytes, path).unwrap_or_else(|| Self { unread: true, ..Self::default() }),
            Err(why) => Self { unread: why.kind() != std::io::ErrorKind::NotFound, ..Self::default() },
        }
    }

    /// Another try, without waiting, if the file couldn't be opened before. True if it's read now. What was done meanwhile still counts.
    pub fn read_late(&mut self, path: &Path) -> bool {
        if !self.unread {
            return false;
        }
        let found = match std::fs::read(path) {
            Ok(bytes) => match Self::from(bytes, path) {
                Some(found) => found,
                None => return false,
            },
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(_) => return false,
        };
        let meanwhile = std::mem::replace(self, found);
        self.prefs = std::mem::take(&mut self.prefs).after(&meanwhile.prefs);
        self.anchor = meanwhile.anchor.or(self.anchor);
        self.desk = meanwhile.desk.or(self.desk);
        self.up = meanwhile.up;
        self.calls.extend(meanwhile.calls);
        self.given.extend(meanwhile.given);
        for (side, half) in meanwhile.switch.into_iter().enumerate() {
            if let Some(half) = half.filter(|_| meanwhile.picked[side]) {
                self.put_half(side, half);
            }
        }
        true
    }

    /// `None` if it's damaged and couldn't be kept beside the new one: then it mustn't be written over yet.
    fn from(bytes: Vec<u8>, path: &Path) -> Option<Self> {
        // Some editors put a mark in front.
        let Some(all) = serde_json::from_slice::<serde_json::Value>(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).ok().filter(serde_json::Value::is_object) else {
            return std::fs::write(path.with_extension("bad"), bytes).is_ok().then(Self::default);
        };
        fn read<T: serde::de::DeserializeOwned>(from: Option<&serde_json::Value>) -> Option<T> {
            from.and_then(|v| serde_json::from_value(v.clone()).ok())
        }
        // One by one, so that a side that can't be read doesn't take the other along.
        let pairs = |what: &str| all[what].as_object().into_iter().flatten().filter_map(|(at, to)| Some((at.clone(), to.as_str()?.to_owned()))).collect();
        Some(Self { switch: [0, 1].map(|side| read(all["switch"].get(side))), picked: read(all.get("picked")).unwrap_or_default(), calls: pairs("calls"), given: pairs("given"), hush: read(all.get("hush")), anchor: read(all.get("anchor")), desk: read(all.get("desk")), up: read(all.get("up")).unwrap_or_default(), prefs: Prefs::read(&all["prefs"]), moved: Vec::new(), unread: false, unsaved: false })
    }

    /// Saves it, and remembers if that failed.
    pub fn keep(&mut self, path: &Path) {
        self.unsaved = self.save(path).is_err() && !self.unread;
    }

    /// Written beside the old one first, and all the way to the disk, so there's always a whole one, also after a power cut.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if self.unread {
            return Err(std::io::ErrorKind::ResourceBusy.into());
        }
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let fresh = path.with_extension("new");
        let mut file = patiently(SHORTLY, || std::fs::File::create(&fresh))?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.sync_all()?;
        drop(file);
        patiently(SHORTLY, || std::fs::rename(&fresh, path))
    }
}

/// The popup waits for what's written.
const SHORTLY: &[u64] = &[10, 30, 60, 120];

/// Virus scanners and backups hold on to a file for a moment, and Windows then lets nobody else at it.
fn patiently<T>(waits: &[u64], action: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    for &wait in waits {
        match action() {
            // 5 is access denied, 32 and 33 mean another program has it open.
            Err(why) if matches!(why.raw_os_error(), Some(5 | 32 | 33)) => std::thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    action()
}

/// How well an output fits a side by itself, 0 being not at all. Sonar's counts as what's behind it, and a little more: whoever has
/// it wants to hear it.
fn fits(state: &State, side: usize, one: &Output) -> u8 {
    let real = one.behind.as_ref().and_then(|id| state.output(id));
    if one.made_up && (real.is_none() || one.sonar() != Some("Gaming")) {
        return 0;
    }
    match (side, real.unwrap_or(one).kind) {
        (0, Kind::Headset) => 3 + u8::from(real.is_some()),
        (0, Kind::Earbuds) => 1 + u8::from(real.is_some()),
        (1, Kind::Speakers) if !state.is_socket(one) => 3,
        (1, Kind::Screen) => 2,
        (1, Kind::Speakers) => 1,
        _ => 0,
    }
}
