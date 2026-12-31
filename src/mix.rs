//! What there is to show: the outputs, and one row for each program that makes sound.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Which drawing an output has, and what it's called on the switch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Headset,
    Speakers,
    Screen,
    Earbuds,
    /// Not an output, but it's in the same lists.
    Mic,
}

impl Kind {
    pub const ALL: [Self; 4] = [Self::Headset, Self::Speakers, Self::Screen, Self::Earbuds];

    pub fn name(self) -> &'static str {
        match self {
            Self::Headset => "Headset",
            Self::Speakers => "Speakers",
            Self::Screen => "Monitor",
            Self::Earbuds => "Earbuds",
            Self::Mic => "Microphone",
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

/// An output, or a microphone.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    /// Short enough to read in a row.
    pub name: String,
    /// All of what Windows calls it.
    pub full: String,
    pub kind: Kind,
    /// Made by another program, such as SteelSeries Sonar, and passed on from there.
    pub made_up: bool,
    /// The real one behind a made-up one, if that's known.
    pub behind: Option<String>,
    /// Switched off in Windows. It's there, but can't be chosen.
    pub off: bool,
    /// What its owner calls it, which drawing it was given, and whether it's kept out of the lists. See `keep::Prefs`.
    pub called: Option<String>,
    pub drawn: Option<Kind>,
    pub hidden: bool,
}

impl Output {
    pub fn new(id: &str, name: &str, kind: Kind) -> Self {
        Self { id: id.into(), name: name.into(), full: String::new(), kind, made_up: false, behind: None, off: false, called: None, drawn: None, hidden: false }
    }

    /// Which of SteelSeries Sonar's own it is, such as "Gaming".
    pub fn sonar(&self) -> Option<&str> {
        self.name.strip_prefix("SteelSeries Sonar - ")
    }

    /// Sonar has one for each sort of sound, and all but these belong to programs, not to people.
    fn aside(&self, input: bool) -> bool {
        self.sonar().is_some_and(|role| role != if input { "Microphone" } else { "Gaming" })
    }
}

/// How something is shown: what it is, and under that what sets it apart.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub kind: Kind,
    pub name: String,
    pub under: String,
}

/// What Windows calls something: what it is, and in the last brackets what it's part of. Both may have brackets of their own, as in
/// "Digital Audio (S/PDIF) (High Definition Audio Device)".
fn halves(full: &str) -> Option<(&str, &str)> {
    let rest = full.strip_suffix(')')?;
    let mut open = 1;
    let start = rest.char_indices().rev().find(|(_, c)| {
        open += i32::from(*c == ')') - i32::from(*c == '(');
        open == 0
    });
    start.and_then(|(at, _)| Some((rest[..at].strip_suffix(' ')?, &rest[at + 1..]))).or_else(|| rest.split_once(" ("))
}

/// "Headphones (HyperX Cloud Alpha Wireless)" is a HyperX Cloud Alpha Wireless, but "Sonar - Gaming (Sonar Virtual Audio
/// Device)" is Sonar - Gaming. What Windows calls everything says nothing.
pub fn short_name(full: &str) -> String {
    const PLAIN: &[&str] = &["headphones", "headset", "speakers", "speaker", "headset earphone", "digital output", "digital audio", "line out", "output", "earphones", "microphone", "microphone array", "headset microphone", "internal microphone", "mic in", "line in"];
    let Some((what, of)) = halves(full) else { return full.trim().to_owned() };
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

/// Whether that's the name of a chip, on the mainboard or in a plug, and not of a thing on somebody's desk. What only has such a name in
/// common isn't one thing: a laptop's speakers and its microphone, or whatever is in the sockets of a PC.
fn is_chip(name: &str) -> bool {
    const CHIPS: &[&str] = &["realtek", "high definition audio", "hd audio", "conexant", "synaptics", "cirrus", "idt audio", "smart sound", "display audio", "amd audio", "sound blaster", "c-media", "usb audio", "usb pnp"];
    let name = name.to_lowercase();
    CHIPS.iter().any(|chip| name.contains(chip))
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
    /// The output that it was given for itself, by its id. Only known while that's switched on.
    pub own: Option<String>,
    /// It was given another output, but goes on where it was until it's started again.
    pub late: bool,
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
    pub mics: Vec<Output>,
    pub mic: Option<String>,
    pub apps: Vec<App>,
    /// The volume of everything on the chosen output, and of the microphone.
    pub whole: Whole,
    pub talk: Whole,
    /// Windows wouldn't change the output.
    pub refused: bool,
    /// Whether all of Sonar's are wanted in the lists.
    pub every: bool,
    /// Programs that no longer have the output they were given here, by their key. See `keep::Kept::given`.
    pub undone: Vec<String>,
    /// See `keep::Kept::hush`. Nothing until that was read.
    pub hush: Option<Hush>,
}

/// Whether the microphone is meant to be muted, whichever it is, and those that were muted here or while they were in use. Once it no longer
/// is, they're let go of as well.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hush {
    pub on: bool,
    pub mics: BTreeSet<String>,
}

impl State {
    pub fn output(&self, id: &str) -> Option<&Output> {
        self.outputs.iter().find(|output| output.id == id)
    }

    fn all(&self, input: bool) -> &[Output] {
        if input { &self.mics } else { &self.outputs }
    }

    fn used(&self, input: bool) -> Option<&String> {
        if input { self.mic.as_ref() } else { self.current.as_ref() }
    }

    /// What there is to choose from: Sonar first, then what's for the ears, and at the end what's switched off.
    pub fn choices(&self, input: bool) -> Vec<&Output> {
        let used = self.used(input);
        let mut all = self.known(input);
        all.retain(|o| !o.hidden || Some(&o.id) == used);
        all
    }

    /// The same with what's hidden.
    pub fn known(&self, input: bool) -> Vec<&Output> {
        let used = self.used(input);
        let mut all: Vec<&Output> = self.all(input).iter().filter(|o| self.every || !o.aside(input) || Some(&o.id) == used).collect();
        all.sort_by_key(|o| self.order(o));
        all
    }

    /// What there is to choose from for one program. What it has now is always there, or else nobody could see what that is.
    pub fn choices_for(&self, own: Option<&str>) -> Vec<&Output> {
        let its = |o: &Output| Some(o.id.as_str()) == own;
        let mut all: Vec<&Output> = self.outputs.iter().filter(|o| its(o) || !o.off && !o.hidden && (self.every || !o.aside(false))).collect();
        all.sort_by_key(|o| self.order(o));
        all
    }

    fn order(&self, one: &Output) -> (bool, bool, bool) {
        (one.off, one.sonar().is_none(), !matches!(self.kind(one), Kind::Headset | Kind::Earbuds))
    }

    /// What's in use now.
    pub fn using(&self, input: bool) -> Option<&Output> {
        let used = self.used(input)?;
        self.all(input).iter().find(|o| o.id == *used)
    }

    /// Windows doesn't say that a microphone is a headset's, but it's called the same.
    fn kind(&self, one: &Output) -> Kind {
        if let Some(drawn) = one.drawn {
            return drawn;
        }
        let headset = one.kind == Kind::Mic && !is_chip(&one.name) && self.outputs.iter().any(|o| o.name == one.name && o.kind == Kind::Headset);
        if headset { Kind::Headset } else { one.kind }
    }

    /// "Headset" says more than "HyperX Cloud Alpha Wireless", as long as there's only one.
    fn plain(&self, one: &Output) -> String {
        if let Some(called) = &one.called {
            return called.clone();
        }
        let input = self.mics.iter().any(|o| o.id == one.id);
        let short = |o: &Output| match self.kind(o) {
            kind @ (Kind::Headset | Kind::Earbuds | Kind::Screen) => kind.name().to_owned(),
            _ => o.name.clone(),
        };
        let name = short(one);
        let alike = self.all(input).iter().any(|o| o.id != one.id && !o.made_up && !o.off && short(o) == name);
        if alike && !one.off { one.name.clone() } else { name }
    }

    pub fn face(&self, one: &Output) -> Face {
        let input = self.mics.iter().any(|o| o.id == one.id);
        if let Some(role) = one.sonar() {
            let behind = one.behind.as_ref().and_then(|id| self.all(input).iter().find(|o| o.id == *id));
            let usual = !one.aside(input);
            return match behind {
                Some(real) => Face { kind: one.drawn.unwrap_or_else(|| self.kind(real)), name: one.called.clone().unwrap_or_else(|| self.plain(real)), under: if usual { "Sonar".into() } else { format!("Sonar {role}") } },
                None => Face { kind: self.kind(one), name: one.called.clone().unwrap_or_else(|| "Sonar".into()), under: role.into() },
            };
        }
        let (kind, name) = (self.kind(one), self.plain(one));
        let under = if one.off {
            "Off in Windows".into()
        } else if self.all(input).iter().any(|o| o.sonar().is_some() && o.behind.as_ref() == Some(&one.id)) {
            "Without Sonar".into()
        } else if self.is_socket(one) && one.called.is_none() {
            "Headphone socket".into()
        } else if name != one.name {
            one.name.clone()
        } else if name == kind.name() {
            String::new()
        } else {
            self.apart(one, kind, input).unwrap_or_else(|| kind.name().into())
        };
        Face { kind, name, under }
    }

    /// How it differs from others in its list that are called the same and are the same kind: "Line In" from "Microphone" on one chip.
    fn apart(&self, one: &Output, kind: Kind, input: bool) -> Option<String> {
        let (what, of) = halves(&one.full)?;
        let twins: Vec<_> = self.all(input).iter().filter(|o| o.id != one.id && o.name == one.name && self.kind(o) == kind).filter_map(|o| halves(&o.full)).collect();
        let differs = if twins.iter().any(|(other, _)| *other == what) { of } else { what };
        (!twins.is_empty() && differs != one.name).then(|| differs.to_owned())
    }

    /// Microphones such as the Yeti have a socket for headphones, and Windows calls that speakers.
    pub fn is_socket(&self, one: &Output) -> bool {
        one.kind == Kind::Speakers && !is_chip(&one.name) && self.mics.iter().any(|mic| mic.name == one.name)
    }

    pub fn chosen(&self) -> Option<&Output> {
        self.output(self.current.as_deref()?)
    }
}

/// How long a program that has gone quiet stays, in seconds, unless its owner wants something else.
pub const STAYS: u64 = 30 * 60;

/// Programs that only pass on what others play. Turning those down turns everything down.
const PASSING_ON: &[&str] = &["steelseriessonar.exe", "voicemeeter.exe", "voicemeeterpro.exe", "voicemeeter8.exe", "wavelink.exe", "audiodg.exe"];

/// Programs that only listen, to draw little bars that move with the music. To Windows that's the same as playing: the Smooth taskbar
/// would have a row for as long as anything plays, and its volume does nothing.
const LISTENING: &[&str] = &["smooth.exe"];

/// Whether a program never has a row, as nobody hears anything of its own.
pub fn is_silent(key: &str) -> bool {
    PASSING_ON.contains(&key) || LISTENING.contains(&key)
}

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
pub fn until_one_goes(streams: &[Stream], now: u64, stays: u64) -> Option<u64> {
    let quiet = streams.iter().filter(|stream| !stream.playing).filter_map(|stream| stream.heard);
    quiet.map(|at| at + stays + 1).filter(|goes| *goes > now).map(|goes| goes - now).min()
}

pub fn percent(volume: f32) -> u8 {
    (volume.clamp(0.0, 1.0) * 100.0).round() as u8
}

/// The rows: what plays now, then what did a moment ago. If that's nothing, or only what's `hidden`, whatever could play.
pub fn apps(streams: &[Stream], outputs: &[Output], current: Option<&str>, (now, stays): (u64, u64), hidden: &BTreeSet<String>, name: impl Fn(&str) -> String) -> Vec<App> {
    let mut keys: Vec<String> = Vec::new();
    for stream in streams {
        let key = key(&stream.path);
        if !key.is_empty() && !is_silent(&key) && !keys.contains(&key) {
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
            let app = App { name: name(&one.path), path: one.path.clone(), volume: percent(one.volume), muted: one.muted, playing, elsewhere, peak: 0.0, own: None, late: false, key };
            Some((playing, heard, app))
        })
        .collect();
    let lately = |(playing, heard, _): &(bool, Option<u64>, App)| *playing || heard.is_some_and(|at| now.saturating_sub(at) <= stays);
    if rows.iter().any(|row| lately(row) && !hidden.contains(&row.2.key)) {
        rows.retain(lately);
    }
    rows.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then_with(|| a.2.name.to_lowercase().cmp(&b.2.name.to_lowercase())));
    rows.into_iter().map(|(.., app)| app).collect()
}

/// A made-up PC, for pictures and for trying things out.
pub fn made_up_devices() -> (Vec<Output>, Vec<Output>) {
    let sonar = |id: &str, role: &str, kind, behind: &str| Output { made_up: true, behind: Some(behind.into()), ..Output::new(id, &format!("SteelSeries Sonar - {role}"), kind) };
    let outputs = vec![
        Output::new("headset", "Studio Wireless", Kind::Headset),
        sonar("sonar", "Gaming", Kind::Headset, "headset"),
        Output::new("socket", "Yeti X", Kind::Speakers),
        sonar("sonar chat", "Chat", Kind::Headset, "headset"),
        Output { off: true, ..Output::new("screen", "Wide Screen", Kind::Screen) },
    ];
    let mics = vec![sonar("sonar mic", "Microphone", Kind::Mic, "yeti"), Output::new("yeti", "Yeti X", Kind::Mic), Output::new("headset mic", "Studio Wireless", Kind::Mic)];
    (outputs, mics)
}
