//! What is kept for next time: the two outputs on the switch, and where the popup was.

use crate::mix::{Kind, Output};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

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
        outputs.iter().find(|o| o.id == self.id).or_else(|| outputs.iter().find(|o| o.name == self.name && !o.name.is_empty()))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub switch: [Option<Half>; 2],
    /// Where calls went while an output was chosen, if that was another one.
    pub calls: BTreeMap<String, String>,
    pub anchor: Option<(i32, i32)>,
}

impl Kept {
    /// Fills what's empty on the switch: something for the ears on the left, something for the room on the right. What was plugged in
    /// elsewhere gets its new id, or else it could be put on the other side as well. True if anything changed.
    pub fn fill(&mut self, outputs: &[Output]) -> bool {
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
        for (side, likes) in [(0, [Kind::Headset, Kind::Earbuds]), (1, [Kind::Speakers, Kind::Screen])] {
            if self.switch[side].is_none() {
                let taken = self.switch[1 - side].as_ref().and_then(|half| half.find(outputs)).map(|o| o.id.clone());
                let free = || outputs.iter().filter(|o| !o.made_up && Some(&o.id) != taken.as_ref());
                self.switch[side] = likes.iter().find_map(|kind| free().find(|o| o.kind == *kind)).map(Half::of);
            }
        }
        self.switch != before
    }

    /// Puts an output on one side. If it was on the other, they trade places.
    pub fn put(&mut self, side: usize, output: &Output) {
        let on_other = self.switch[1 - side].as_ref().is_some_and(|half| half.id == output.id);
        if on_other {
            self.switch.swap(0, 1);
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
        Self { switch: [0, 1].map(|side| read(all["switch"].get(side))), calls, anchor: read(all.get("anchor")) }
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
