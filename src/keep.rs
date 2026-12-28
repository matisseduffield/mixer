//! What is kept for next time: the two outputs on the switch, and where the popup was.

use crate::mix::{Kind, Output, State};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

/// An output on the switch. Plugged in elsewhere it gets another id, so its name counts as well.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Half {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

impl Half {
    pub fn of(output: &Output) -> Self {
        Self { id: output.id.clone(), name: output.name.clone(), kind: output.kind }
    }

    /// The output it stands for, if that's plugged in.
    pub fn find<'a>(&self, outputs: &'a [Output]) -> Option<&'a Output> {
        let there = || outputs.iter().filter(|o| !o.off);
        there().find(|o| o.id == self.id).or_else(|| there().find(|o| o.name == self.name && !o.name.is_empty()))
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
    /// Whether the popup goes once something was chosen from a list.
    pub close_after: bool,
    /// How long a program that has gone quiet stays, in seconds.
    pub stays: u64,
    /// Programs that never show up, by their key, with their name and file.
    pub hidden: BTreeMap<String, (String, String)>,
    /// Whether all of Sonar's outputs are in the lists, and not just the one for people.
    pub every: bool,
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
            close_after: false,
            stays: crate::mix::STAYS,
            hidden: BTreeMap::new(),
            every: false,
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
        read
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
    pub anchor: Option<(i32, i32)>,
    pub prefs: Prefs,
}

impl Kept {
    /// Fills what's empty on the switch: something for the ears on the left, something for the room on the right. What was plugged in
    /// elsewhere gets its new id, or else it could be put on the other side as well. True if anything changed.
    pub fn fill(&mut self, state: &State) -> bool {
        let outputs = &state.outputs;
        let before = self.switch.clone();
        for side in [0, 1] {
            let other = self.switch[1 - side].as_ref().map(|half| half.id.clone());
            if let Some(half) = &mut self.switch[side]
                && outputs.iter().all(|o| o.id != half.id)
            {
                let mut same = outputs.iter().filter(|o| o.name == half.name && !o.name.is_empty() && Some(&o.id) != other.as_ref());
                // Of two that are alike, nobody knows which it was.
                if let (Some(moved), None) = (same.next(), same.next()) {
                    half.id = moved.id.clone();
                }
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
        let on_other = self.switch[1 - side].as_ref().is_some_and(|half| half.id == output.id);
        self.picked[side] = true;
        if on_other {
            self.switch.swap(0, 1);
            self.picked = [true; 2];
        } else if self.switch[side].as_ref().is_none_or(|half| half.id != output.id) {
            self.switch[side] = Some(Half::of(output));
        }
    }

    /// Whatever can't be read, such as something a later version wrote, is left out and the rest still counts.
    pub fn load(path: &Path) -> Self {
        let Some(all) = std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok()) else { return Self::default() };
        fn read<T: serde::de::DeserializeOwned>(from: Option<&serde_json::Value>) -> Option<T> {
            from.and_then(|v| serde_json::from_value(v.clone()).ok())
        }
        // One by one, so that a side that can't be read doesn't take the other along.
        let calls = all["calls"].as_object().into_iter().flatten().filter_map(|(at, to)| Some((at.clone(), to.as_str()?.to_owned()))).collect();
        Self { switch: [0, 1].map(|side| read(all["switch"].get(side))), picked: read(all.get("picked")).unwrap_or_default(), calls, anchor: read(all.get("anchor")), prefs: Prefs::read(&all["prefs"]) }
    }

    /// Written beside the old one first, so there's always a whole one.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let fresh = path.with_extension("new");
        std::fs::write(&fresh, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&fresh, path)
    }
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
