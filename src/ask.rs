//! What the thread that looks after the sound is asked, on Windows and on Linux.

use crate::{
    mix::{self, Hush},
    sonar::Routes,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The popup opened or closed.
    Watch(bool),
    Output(String),
    Input(String),
    Volume(String, u8),
    Mute(String, bool),
    /// A program's own output, or nothing for the same as all others.
    Own(String, Option<String>),
    WholeVolume(u8),
    WholeMute(bool),
    /// The microphone's.
    TalkVolume(u8),
    TalkMute(bool),
    Rules(Rules),
    /// Where calls went, see `Kept::calls`, if that was only read by now.
    Calls(BTreeMap<String, String>),
    /// How the microphones were left the last time, see `Kept::hush`. Nothing if that was never written down.
    Hushed(Option<Hush>),
    /// Windows said that something changed.
    Look,
    /// The same, but only about programs or how loud something is. Windows takes long to say which devices there are, and those are
    /// still the same.
    Programs,
    /// Sonar said where it sends things, or didn't answer.
    Sonar(Option<Routes>),
}

/// What the settings say about how things are done.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// How long a program that has gone quiet stays, in seconds.
    pub stays: u64,
    /// Whether calls go along to another output.
    pub calls_along: bool,
    /// The keys of programs that never show up. They're told about all the same, as the settings have them.
    pub hidden: BTreeSet<String>,
    /// Whether programs can have an output of their own, and which were given one here. Switched off, those lose it again.
    pub own: bool,
    pub given: BTreeMap<String, String>,
}

impl Default for Rules {
    fn default() -> Self {
        Self { stays: mix::STAYS, calls_along: true, hidden: BTreeSet::new(), own: false, given: BTreeMap::new() }
    }
}
