//! What there is to show: the outputs, and one row for each program that makes sound.

use serde::{Deserialize, Serialize};

/// Which drawing an output has, and what it's called on the switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Headset,
    Speakers,
    Screen,
    Earbuds,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Headset, Self::Speakers, Self::Screen, Self::Earbuds];

    pub fn name(self) -> &'static str {
        match self {
            Self::Headset => "Headset",
            Self::Speakers => "Speakers",
            Self::Screen => "Screen",
            Self::Earbuds => "Earbuds",
        }
    }

    /// `form` is Windows' own idea of it: 3 headphones, 5 a headset, 9 a screen.
    pub fn guess(form: u32, name: &str) -> Self {
        let name = name.to_lowercase();
        if ["buds", "airpods"].iter().any(|word| name.contains(word)) {
            return Self::Earbuds;
        }
        match form {
            3 | 5 => Self::Headset,
            9 => Self::Screen,
            _ => Self::Speakers,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    /// Short enough to read in a row.
    pub name: String,
    pub kind: Kind,
    /// Made by another program, such as SteelSeries Sonar, and passed on from there.
    pub made_up: bool,
}

/// "Headphones (HyperX Cloud Alpha Wireless)" is a HyperX Cloud Alpha Wireless, but "Sonar - Gaming (Sonar Virtual Audio
/// Device)" is Sonar - Gaming. What Windows calls everything says nothing.
pub fn short_name(full: &str) -> String {
    const PLAIN: &[&str] = &["headphones", "headset", "speakers", "speaker", "headset earphone", "digital output", "digital audio", "line out", "output", "earphones"];
    let Some((what, of)) = full.strip_suffix(')').and_then(|rest| rest.split_once(" (")) else { return full.trim().to_owned() };
    // Windows numbers a second one of the same: "Speakers (2- Yeti X)", "1 - LG ULTRAGEAR".
    let plain = |text: &str| {
        let rest = text.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() == text.len() { text.trim().to_owned() } else { rest.trim_start().strip_prefix('-').map_or(text, str::trim).to_owned() }
    };
    if PLAIN.contains(&plain(what).to_lowercase().as_str()) { plain(of) } else { plain(what) }
}

pub fn is_made_up(full: &str) -> bool {
    let full = full.to_lowercase();
    ["virtual", "voicemeeter", "vb-audio", "wave link"].iter().any(|word| full.contains(word))
}

/// One program's sound on one output. A program can have several.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    /// The program's file, whole.
    pub path: String,
    pub output: String,
    pub volume: f32,
    pub muted: bool,
    pub playing: bool,
    /// When it last made sound, in seconds of any clock. `None` if it hasn't.
    pub heard: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub key: String,
    pub name: String,
    pub path: String,
    pub volume: u8,
    pub muted: bool,
    pub playing: bool,
    /// The output it plays on, if that isn't the chosen one.
    pub elsewhere: Option<String>,
    /// How loud it is right now, from 0 to 1.
    pub peak: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Whole {
    pub volume: u8,
    pub muted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub outputs: Vec<Output>,
    pub current: Option<String>,
    pub apps: Vec<App>,
    /// The volume of everything on the chosen output.
    pub whole: Whole,
    /// Windows wouldn't change the output.
    pub refused: bool,
}

impl State {
    pub fn output(&self, id: &str) -> Option<&Output> {
        self.outputs.iter().find(|output| output.id == id)
    }

    pub fn chosen(&self) -> Option<&Output> {
        self.output(self.current.as_deref()?)
    }
}

/// How long a program that has gone quiet stays, in seconds.
const STAYS: u64 = 30 * 60;

/// Programs that only pass on what others play. Turning those down turns everything down.
const PASSING_ON: &[&str] = &["steelseriessonar.exe", "voicemeeter.exe", "voicemeeterpro.exe", "voicemeeter8.exe", "wavelink.exe", "audiodg.exe"];

/// Streams with the same key share a row.
pub fn key(path: &str) -> String {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path).to_lowercase();
    if file == "steamwebhelper.exe" { "steam.exe".into() } else { file }
}

fn of<'a>(streams: &'a [Stream], key: &'a str) -> impl Iterator<Item = &'a Stream> {
    streams.iter().filter(move |stream| self::key(&stream.path) == key)
}

/// The stream that speaks for a program: one that plays, or else one on the chosen output.
fn speaker<'a>(streams: &'a [Stream], key: &'a str, current: Option<&str>) -> Option<&'a Stream> {
    of(streams, key).max_by_key(|s| (s.playing, Some(s.output.as_str()) == current, s.heard))
}

/// The output on which a program's volume is changed. Windows keeps one for every output.
pub fn where_it_plays(streams: &[Stream], key: &str, current: Option<&str>) -> Option<String> {
    speaker(streams, key, current).map(|stream| stream.output.clone())
}

/// How long until a program has been quiet for long enough to go, in seconds. Nothing else would say so.
pub fn until_one_goes(streams: &[Stream], now: u64) -> Option<u64> {
    let quiet = streams.iter().filter(|stream| !stream.playing).filter_map(|stream| stream.heard);
    quiet.map(|at| at + STAYS + 1).filter(|goes| *goes > now).map(|goes| goes - now).min()
}

pub fn percent(volume: f32) -> u8 {
    (volume.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// The rows: what plays now, then what did a moment ago. If that's nothing, whatever could play.
pub fn apps(streams: &[Stream], outputs: &[Output], current: Option<&str>, now: u64, name: impl Fn(&str) -> String) -> Vec<App> {
    let mut keys: Vec<String> = Vec::new();
    for stream in streams {
        let key = key(&stream.path);
        if !key.is_empty() && !PASSING_ON.contains(&key.as_str()) && !keys.contains(&key) {
            keys.push(key);
        }
    }
    let mut rows: Vec<(bool, Option<u64>, App)> = keys
        .into_iter()
        .filter_map(|key| {
            let one = speaker(streams, &key, current)?;
            let playing = of(streams, &key).any(|s| s.playing);
            let heard = of(streams, &key).filter_map(|s| s.heard).max();
            let elsewhere = (Some(one.output.as_str()) != current && one.playing).then(|| outputs.iter().find(|o| o.id == one.output).map(|o| o.name.clone())).flatten();
            let app = App { name: name(&one.path), path: one.path.clone(), volume: percent(one.volume), muted: one.muted, playing, elsewhere, peak: 0.0, key };
            Some((playing, heard, app))
        })
        .collect();
    let lately = |(playing, heard, _): &(bool, Option<u64>, App)| *playing || heard.is_some_and(|at| now.saturating_sub(at) <= STAYS);
    if rows.iter().any(lately) {
        rows.retain(lately);
    }
    rows.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then_with(|| a.2.name.to_lowercase().cmp(&b.2.name.to_lowercase())));
    rows.into_iter().map(|(.., app)| app).collect()
}
