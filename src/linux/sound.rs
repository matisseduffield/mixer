//! The sound of this computer on Linux: which outputs there are, which programs play on them and how loud. One thread does all of it. It
//! sleeps until the sound server says something changed or somebody asks something, and only listens to how loud things are while the popup
//! is open. All of the talking is in `popup::pulse`.

use crate::mix::{self, Hush, Kind, Output, State, Stream, Whole};
use popup::{
    around,
    pulse::{Device, Meter, News, Playing, Pulse, Side},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

pub use crate::ask::{Ask, Rules};

/// Which logo a program has, by its path.
static LOGOS: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

pub fn logo_of(path: &str) -> Option<String> {
    LOGOS.lock().unwrap().get(path).cloned()
}

/// The desktop's own page for sound, or the mixer that most have.
pub fn open_settings() {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let usual: &[&[&str]] = &[&["pavucontrol"], &["pwvucontrol"], &["systemsettings", "kcm_pulseaudio"], &["gnome-control-center", "sound"], &["cinnamon-settings", "sound"], &["mate-volume-control"]];
    let first = ["kde", "gnome", "cinnamon", "mate"].iter().zip(2..).find(|(name, _)| desktop.contains(**name)).map(|(_, at)| usual[at]);
    let found = first.into_iter().chain(usual.iter().copied()).find(|words| around::find_program(words[0]).is_some());
    if let Some(words) = found {
        let _ = around::start(&words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>(), None);
    }
}

// ------------------------------------------------------------ devices

/// What the screen on a graphics card's socket is called. Only if there's one, as nobody says which socket is which.
fn screen_on(card: &str) -> Option<String> {
    let files = std::fs::read_dir(format!("/proc/asound/card{card}")).ok()?.flatten().filter(|file| file.file_name().to_string_lossy().starts_with("eld#"));
    let mut names: Vec<String> = files.filter_map(|file| std::fs::read_to_string(file.path()).ok()).filter_map(|text| screen_in(&text)).collect();
    names.dedup();
    if names.len() == 1 { names.pop() } else { None }
}

fn screen_in(text: &str) -> Option<String> {
    let said = |what: &str| text.lines().find_map(|line| line.strip_prefix(what)).map(str::trim);
    (said("monitor_present") == Some("1")).then(|| said("monitor_name").filter(|name| !name.is_empty()).map(str::to_owned)).flatten()
}

/// The way Windows puts it: what it is, and in brackets what it's part of.
fn described(one: &Device, input: bool) -> Output {
    let says = |what: &str| one.says.get(what).map(|text| text.to_lowercase()).unwrap_or_default();
    let form = match (says("device.form_factor").as_str(), one.port.to_lowercase()) {
        ("headset" | "headphone" | "hands-free", _) => 5,
        ("tv", _) => 9,
        (_, port) if port.contains("hdmi") || port.contains("displayport") => 9,
        (_, port) if port.contains("headphone") || port.contains("headset") => 3,
        _ if says("device.icon_name").contains("headset") || says("device.icon_name").contains("headphone") => 5,
        _ if one.name.contains(".hdmi") => 9,
        _ => 1,
    };
    // "Harbour H1 Wireless Analog Stereo" has how it's wired at its end.
    let wired = one.says.get("device.profile.description").map_or("", String::as_str);
    let about = one.about.strip_suffix(wired).unwrap_or(&one.about).trim().trim_end_matches([',', '-']).trim();
    let about = if about.is_empty() { &one.about } else { about };
    let what = match (input, form) {
        (true, _) => "Microphone",
        (_, 3 | 5) => "Headphones",
        (_, 9) => "Digital Output",
        _ => "Speakers",
    };
    let screen = (form == 9).then(|| one.says.get("alsa.card").and_then(|card| screen_on(card))).flatten();
    let full = match screen {
        Some(screen) => format!("{screen} ({about})"),
        None => format!("{what} ({about})"),
    };
    let kind = if input { Kind::Mic } else { Kind::guess(form, &full) };
    let virtually = says("node.virtual") == "true" || matches!(says("device.class").as_str(), "abstract" | "filter");
    Output { made_up: virtually || mix::is_made_up(&full), ..Output { full: full.clone(), ..Output::new(&one.name, &mix::short_name(&full), kind) } }
}

// ------------------------------------------------------------ programs

/// What Steam calls a game, as the game itself often doesn't say. See the same for Windows.
fn steam_name(path: &str) -> Option<String> {
    const COMMON: &str = "/steamapps/common/";
    let at = path.to_ascii_lowercase().rfind(COMMON)?;
    let (apps, folder) = (&path[..at + "/steamapps".len()], path[at + COMMON.len()..].split_once('/')?.0);
    let said = |text: &str, what: &str| {
        let line = text.lines().find_map(|line| line.trim().strip_prefix(what))?;
        line.trim().strip_prefix('"')?.strip_suffix('"').map(str::to_owned)
    };
    let files = std::fs::read_dir(apps).ok()?.flatten().filter(|file| file.file_name().to_str().is_some_and(|name| name.starts_with("appmanifest_") && name.ends_with(".acf")));
    let games = files.filter_map(|file| std::fs::read_to_string(file.path()).ok()).filter(|text| said(text, "\"installdir\"").is_some_and(|there| there.eq_ignore_ascii_case(folder)));
    games.filter_map(|text| said(&text, "\"name\"")).map(|name| name.replace(['®', '™'], "")).filter(|name| !name.is_empty()).min_by_key(|name| name.chars().count())
}

/// Names that say nothing of the program: what its parts for sound are called.
fn says_nothing(name: &str) -> bool {
    let name = name.to_lowercase();
    name.is_empty() || name.chars().count() > 40 || ["alsa plug-in", "webrtc", "voiceengine", "audiostream", "playback", "audio stream", "libcanberra", "sdl application", "openal", "python", "java", "unknown"].iter().any(|word| name.contains(word))
}

/// The file of whoever plays, and what it's called.
fn program(one: &Playing) -> (String, String) {
    let says = |what: &str| one.says.get(what).cloned().unwrap_or_default();
    let (called, binary) = (says("application.name"), says("application.process.binary"));
    let id = says("application.process.id").parse::<u32>().ok();
    let exe = id.and_then(|id| std::fs::read_link(format!("/proc/{id}/exe")).ok()).map(|path| path.to_string_lossy().trim_end_matches(" (deleted)").to_owned());
    // One in a box of its own has a number that's somebody else out here.
    let exe = exe.filter(|path| binary.is_empty() || Path::new(path).file_name().is_some_and(|name| name.to_string_lossy().starts_with(&binary)));
    let file = exe.as_deref().unwrap_or(&binary).rsplit('/').next().unwrap_or_default().to_lowercase();
    let path = if file.starts_with("wine") {
        // A program for Windows: its first word says where it is.
        let line = id.and_then(|id| std::fs::read(format!("/proc/{id}/cmdline")).ok()).unwrap_or_default();
        let words: Vec<String> = line.split(|byte| *byte == 0).map(|word| String::from_utf8_lossy(word).replace('\\', "/")).collect();
        let its = words.into_iter().find(|word| word.to_lowercase().ends_with(".exe")).unwrap_or_else(|| called.clone());
        its.strip_prefix("Z:").or(its.strip_prefix("z:")).map_or(its.clone(), str::to_owned)
    } else if ["python", "perl", "gjs", "java", "node", "electron", "mono"].iter().any(|name| file.starts_with(name)) && !says_nothing(&called) {
        called.clone()
    } else {
        exe.unwrap_or(if binary.is_empty() { called.clone() } else { binary })
    };
    let path = if path.ends_with("/steamwebhelper") { path.replace("steamwebhelper", "steam") } else { path };
    let app = [says("pipewire.access.portal.app_id"), says("application.id")].into_iter().find(|id| !id.is_empty());
    let launcher = around::launcher_of(&path, app.as_deref());
    let logo = launcher.as_ref().map(|one| one.icon.clone()).filter(|icon| !icon.is_empty()).or_else(|| Some(says("application.icon_name")).filter(|icon| !icon.is_empty()));
    if let Some(logo) = logo {
        LOGOS.lock().unwrap().insert(path.clone(), logo);
    }
    let stem = || {
        let stem = path.rsplit('/').next().unwrap_or(&path).trim_end_matches(".exe").trim_end_matches(".bin");
        let mut letters = stem.chars();
        letters.next().map(|first| first.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
    };
    let name = steam_name(&path).or_else(|| launcher.map(|one| one.name).filter(|name| !name.is_empty() && name.chars().count() <= 40)).or_else(|| Some(called).filter(|name| !says_nothing(name) && !name.ends_with(".exe"))).unwrap_or_else(stem);
    (path, name)
}

/// The desktop's own dings, and what Mixer itself plays.
fn is_aside(one: &Playing) -> bool {
    let says = |what: &str| one.says.get(what).map_or("", String::as_str);
    says("media.role").eq_ignore_ascii_case("event") || says("application.process.id") == std::process::id().to_string() || says("application.process.binary") == "mixer"
}

// ------------------------------------------------------------ all of it

struct Known { path: String, heard: Option<u64>, playing: bool, muted: bool, seen_on_own: bool }

/// A program that was given another output a moment ago.
struct Going { to: Option<String>, since: u64 }

/// How many seconds a program gets to move before that's said.
const MOVES: u64 = 2;

struct Sound {
    pulse: Option<Arc<Pulse>>,
    ear: mpsc::Sender<Ask>,
    outs: Vec<Device>,
    ins: Vec<Device>,
    usual: (String, String),
    playing: Vec<Playing>,
    /// By the sound server's number for each.
    known: HashMap<u32, Known>,
    names: HashMap<String, String>,
    /// When each program made sound the last time.
    heard: HashMap<String, u64>,
    /// Programs that were muted here, or no longer. That counts for all they play from then on.
    hushed: HashMap<String, bool>,
    /// The output that each program was given here. The sound server has no such thing for a program, only for what it plays.
    owns: BTreeMap<String, String>,
    undone: Vec<String>,
    going: HashMap<String, Going>,
    meters: HashMap<u32, Meter>,
    hush: Hush,
    hush_read: bool,
    hush_new: bool,
    hush_said: bool,
    hush_seen: Option<bool>,
    /// The microphone that was in use the last time, and already is as muted as it should be.
    mic: Option<String>,
    rules: Rules,
    refused: bool,
    begun: Instant,
}

impl Sound {
    fn new(ear: mpsc::Sender<Ask>) -> Self {
        Self { pulse: None, ear, outs: Vec::new(), ins: Vec::new(), usual: Default::default(), playing: Vec::new(), known: HashMap::new(), names: HashMap::new(), heard: HashMap::new(), hushed: HashMap::new(), owns: BTreeMap::new(), undone: Vec::new(), going: HashMap::new(), meters: HashMap::new(), hush: Hush::default(), hush_read: false, hush_new: true, hush_said: false, hush_seen: None, mic: None, rules: Rules::default(), refused: false, begun: Instant::now() }
    }

    fn now(&self) -> u64 {
        self.begun.elapsed().as_secs()
    }

    /// The line to the sound server, made again if that went away.
    fn line(&mut self) -> Option<Arc<Pulse>> {
        if self.pulse.as_ref().is_none_or(|pulse| pulse.is_over()) {
            self.meters.clear();
            self.known.clear();
            let ear = self.ear.clone();
            self.pulse = Pulse::open(crate::NAME, move |news| _ = ear.send(if news == News::Programs { Ask::Programs } else { Ask::Look })).map(Arc::new);
        }
        self.pulse.clone()
    }

    /// Goes over everything there is. Nothing if nobody answers.
    fn look(&mut self) -> Option<State> {
        let pulse = self.line()?;
        // What's given first may be gone by the time the last is, and then that says so again.
        self.usual = pulse.usual()?;
        self.outs = pulse.devices(Side::Out)?;
        self.ins = pulse.devices(Side::In)?;
        self.ins.retain(|one| !one.echo);
        let usual = self.usual.clone();
        self.outs.retain(|one| !one.empty || one.name == usual.0);
        self.ins.retain(|one| !one.empty || one.name == usual.1);
        self.playing = pulse.playing()?;
        self.playing.retain(|one| !is_aside(one));
        let now = self.now();
        self.follow_programs(&pulse, now);
        self.follow_mic();
        self.hear_mute();
        Some(self.state(now))
    }

    fn sink(&self, index: u32) -> Option<&Device> {
        self.outs.iter().find(|one| one.index == index)
    }

    fn follow_programs(&mut self, pulse: &Arc<Pulse>, now: u64) {
        let there: HashSet<u32> = self.playing.iter().map(|one| one.index).collect();
        self.known.retain(|index, _| there.contains(index));
        self.meters.retain(|index, _| there.contains(index));
        let names: HashMap<u32, String> = self.outs.iter().map(|one| (one.index, one.name.clone())).collect();
        for one in &mut self.playing {
            let new = !self.known.contains_key(&one.index);
            if new {
                let (path, name) = program(one);
                self.names.insert(path.clone(), name);
                let heard = self.heard.get(&path).copied();
                self.known.insert(one.index, Known { path, heard, playing: false, muted: one.muted, seen_on_own: false });
            }
            let Some(known) = self.known.get_mut(&one.index) else { continue };
            let key = mix::key(&known.path);
            if new && let Some(on) = self.hushed.get(&key).filter(|on| **on != one.muted) {
                if pulse.mute_of(one.index, *on) {
                    (one.muted, known.muted) = (*on, *on);
                }
            }
            if one.muted != known.muted {
                // Somebody did that elsewhere, and what was said here no longer counts.
                self.hushed.remove(&key);
                known.muted = one.muted;
            }
            if one.still == known.playing {
                known.playing = !one.still;
                known.heard = Some(now);
                self.heard.insert(known.path.clone(), now);
            }
            // Its own output, if that's there.
            let Some(own) = self.owns.get(&key).filter(|own| names.values().any(|name| name == *own)).cloned() else { continue };
            let on_it = names.get(&one.sink) == Some(&own);
            if !self.rules.own {
                continue;
            }
            if on_it {
                known.seen_on_own = true;
            } else if !known.seen_on_own || self.going.contains_key(&key) {
                if let Some(to) = self.outs.iter().find(|out| out.name == own).map(|out| out.index)
                    && pulse.send(one.index, &own)
                {
                    one.sink = to;
                    known.seen_on_own = true;
                }
            } else {
                // It was there, and someone has sent it elsewhere since.
                self.owns.remove(&key);
                self.undone.push(key);
            }
        }
        if !self.rules.own {
            self.take_back(pulse);
        }
        let usual = self.usual.0.clone();
        let mut going = std::mem::take(&mut self.going);
        going.retain(|key, going| {
            let goal = going.to.clone().unwrap_or_else(|| usual.clone());
            now < going.since + MOVES || self.playing.iter().any(|one| !one.still && self.key_of(one.index).as_deref() == Some(key) && names.get(&one.sink) != Some(&goal))
        });
        self.going = going;
    }

    fn key_of(&self, index: u32) -> Option<String> {
        self.known.get(&index).map(|known| mix::key(&known.path))
    }

    /// Programs that were given an output here lose it once that's switched off. Those that don't run have to wait: the sound server may
    /// remember where they were.
    fn take_back(&mut self, pulse: &Pulse) {
        for key in self.owns.keys().cloned().collect::<Vec<_>>() {
            let its: Vec<u32> = self.playing.iter().map(|one| one.index).filter(|index| self.key_of(*index).as_ref() == Some(&key)).collect();
            if !its.is_empty() && its.into_iter().filter(|index| pulse.send(*index, &self.usual.0)).count() > 0 {
                self.owns.remove(&key);
                self.undone.push(key);
            }
        }
    }

    fn streams(&self) -> Vec<Stream> {
        self.playing.iter().filter_map(|one| {
            let known = self.known.get(&one.index)?;
            Some(Stream { path: known.path.clone(), output: self.sink(one.sink)?.name.clone(), volume: one.loud, muted: one.muted, playing: known.playing, heard: known.heard })
        }).collect()
    }

    fn whole(&self, side: Side) -> Whole {
        let (all, name) = if side == Side::Out { (&self.outs, &self.usual.0) } else { (&self.ins, &self.usual.1) };
        all.iter().find(|one| one.name == *name).map(|one| Whole { volume: mix::percent(one.loud), muted: one.muted }).unwrap_or_default()
    }

    fn state(&mut self, now: u64) -> State {
        let outputs: Vec<Output> = self.outs.iter().map(|one| described(one, false)).collect();
        let mics: Vec<Output> = self.ins.iter().map(|one| described(one, true)).collect();
        let there = |all: &[Output], name: &str| all.iter().find(|one| one.id == name).map(|one| one.id.clone());
        let (current, mic) = (there(&outputs, &self.usual.0), there(&mics, &self.usual.1));
        let streams = self.streams();
        let mut apps = mix::apps(&streams, &outputs, current.as_deref(), (now, self.rules.stays), &self.rules.hidden, |path| self.names.get(path).cloned().unwrap_or_default());
        if self.rules.own {
            for app in &mut apps {
                app.own = self.owns.get(&app.key).cloned();
                app.late = self.going.get(&app.key).is_some_and(|going| now >= going.since + MOVES);
            }
        }
        State { undone: std::mem::take(&mut self.undone), apps, whole: self.whole(Side::Out), talk: self.whole(Side::In), outputs, current, mics, mic, refused: self.refused, every: false, hush: self.hush_read.then(|| self.hush.clone()) }
    }

    /// Those of a program wherever it plays now, or on the output where it would.
    fn of(&self, key: &str) -> Vec<&Playing> {
        let place = mix::where_it_plays(&self.streams(), key, Some(&self.usual.0));
        self.playing.iter().filter(|one| self.key_of(one.index).as_deref() == Some(key) && (!one.still || self.sink(one.sink).map(|sink| &sink.name) == place.as_ref())).collect()
    }

    // -------------------------------------------------------- the microphone

    fn mic_muted(&self) -> Option<bool> {
        self.ins.iter().find(|one| one.name == self.usual.1).map(|one| one.muted)
    }

    fn mute_mic(&mut self, name: &str, on: bool) -> bool {
        let done = self.pulse.as_ref().is_some_and(|pulse| pulse.mute(Side::In, name, on));
        if done && let Some(one) = self.ins.iter_mut().find(|one| one.name == name) {
            one.muted = on;
        }
        done
    }

    /// Mutes one, and remembers it if it wasn't already: only those are let go of again.
    fn hush_one(&mut self, name: &str) -> bool {
        let live = self.ins.iter().any(|one| one.name == name && !one.muted);
        live && self.mute_mic(name, true) && self.hush.mics.insert(name.to_owned())
    }

    /// One that took over is as muted as the one before it. Otherwise whoever muted that one would be heard without knowing.
    fn follow_mic(&mut self) {
        let now = Some(self.usual.1.clone()).filter(|name| self.ins.iter().any(|one| one.name == *name));
        if self.mic == now {
            return;
        }
        self.mic = now.clone();
        let Some(name) = now else { return };
        let first = self.hush_seen.is_none() && !self.hush_said;
        let live = self.mic_muted() == Some(false);
        if first && self.hush.mics.contains(&name) && live {
            // It was muted when Mixer closed, so somebody wanted to be heard since.
            self.hush.on = false;
            self.hush.mics.remove(&name);
        }
        if self.hush.on {
            self.hush_one(&name);
        } else if !first && self.hush.mics.contains(&name) && self.mute_mic(&name, false) {
            self.hush.mics.remove(&name);
        }
        self.hush_seen = self.mic_muted();
        if first && self.hush_new {
            self.hush.on = self.hush_seen == Some(true);
        }
    }

    /// Somebody may have muted it with a button on it or in another program, and that counts just as much as doing it here.
    fn hear_mute(&mut self) {
        let Some(now) = self.mic_muted() else { return };
        if self.hush_seen.replace(now).is_none_or(|before| before == now) {
            return;
        }
        (self.hush.on, self.hush_said) = (now, true);
        let name = self.usual.1.clone();
        if now {
            self.hush.mics.insert(name);
        } else {
            self.hush.mics.remove(&name);
            self.let_go();
        }
    }

    /// Nobody is muted any more, so those that aren't in use needn't be either. What's unplugged has to wait until it's back.
    fn let_go(&mut self) {
        for name in self.hush.mics.iter().filter(|name| self.ins.iter().any(|one| one.name == **name)).cloned().collect::<Vec<_>>() {
            if self.mute_mic(&name, false) {
                self.hush.mics.remove(&name);
            }
        }
    }

    fn mute_talk(&mut self, on: bool) {
        (self.hush.on, self.hush_said) = (on, true);
        let name = self.usual.1.clone();
        if on {
            self.hush_one(&name);
        } else {
            if self.mute_mic(&name, false) {
                self.hush.mics.remove(&name);
            }
            self.let_go();
        }
        self.hush_seen = self.mic_muted();
    }

    /// How it was left the last time.
    fn recall(&mut self, last: Option<Hush>) {
        self.hush_read = true;
        let Some(last) = last else { return };
        self.hush.mics.extend(last.mics);
        if !self.hush_said {
            (self.hush.on, self.hush_new, self.hush_seen, self.mic) = (last.on, false, None, None);
            if self.pulse.is_some() {
                self.follow_mic();
            }
        }
    }

    // -------------------------------------------------------- doing things

    /// Everything goes there but what has an output of its own.
    fn choose(&mut self, pulse: &Pulse, name: &str) -> bool {
        if !self.outs.iter().any(|one| one.name == name) || !pulse.make_usual(Side::Out, name) {
            return false;
        }
        if pulse.usual().is_none_or(|now| now.0 != name) {
            return false;
        }
        self.usual.0 = name.to_owned();
        // Not every sound server takes along what already plays.
        let there = self.outs.iter().find(|one| one.name == name).map(|one| one.index);
        for one in &self.playing {
            let own = self.rules.own && self.key_of(one.index).is_some_and(|key| self.owns.contains_key(&key));
            if !own && Some(one.sink) != there {
                pulse.send(one.index, name);
            }
        }
        true
    }

    /// Does it. False if everything has to be looked at afterwards: after anything but a volume, and after a volume that failed.
    fn act(&mut self, ask: &Ask) -> bool {
        match ask {
            Ask::Rules(rules) => {
                self.rules = rules.clone();
                for (key, to) in &rules.given {
                    self.owns.entry(key.clone()).or_insert_with(|| to.clone());
                }
                return false;
            }
            Ask::Hushed(last) => {
                self.recall(last.clone());
                return false;
            }
            Ask::Calls(_) | Ask::Sonar(_) => return true,
            Ask::Watch(false) => return !std::mem::take(&mut self.refused),
            Ask::Watch(true) | Ask::Look | Ask::Programs => return false,
            _ => {}
        }
        let Some(pulse) = self.line() else { return false };
        match ask {
            Ask::Volume(key, to) => {
                let loud = f32::from(*to) / 100.0;
                let its: Vec<u32> = self.of(key).iter().filter(|one| !one.fixed).map(|one| one.index).collect();
                let failed = its.iter().filter(|index| !pulse.set_loud_of(**index, loud)).count();
                self.playing.iter_mut().filter(|one| its.contains(&one.index)).for_each(|one| one.loud = loud);
                return failed == 0 && !its.is_empty();
            }
            Ask::WholeVolume(to) => return self.loud(&pulse, Side::Out, *to),
            Ask::TalkVolume(to) => return self.loud(&pulse, Side::In, *to),
            Ask::Mute(key, on) => {
                self.hushed.insert(key.clone(), *on);
                for index in self.playing.iter().map(|one| one.index).filter(|index| self.key_of(*index).as_ref() == Some(key)).collect::<Vec<_>>() {
                    if pulse.mute_of(index, *on) && let Some(known) = self.known.get_mut(&index) {
                        known.muted = *on;
                    }
                }
            }
            Ask::Own(key, to) => {
                match to {
                    Some(to) => self.owns.insert(key.clone(), to.clone()),
                    None => self.owns.remove(key),
                };
                let goal = to.clone().unwrap_or_else(|| self.usual.0.clone());
                let its: Vec<u32> = self.playing.iter().map(|one| one.index).filter(|index| self.key_of(*index).as_ref() == Some(key)).collect();
                self.refused = !its.is_empty() && its.iter().filter(|index| pulse.send(**index, &goal)).count() == 0;
                self.going.insert(key.clone(), Going { to: to.clone(), since: self.now() });
            }
            Ask::WholeMute(on) => _ = pulse.mute(Side::Out, &self.usual.0, *on),
            Ask::TalkMute(on) => self.mute_talk(*on),
            Ask::Output(name) => self.refused = !self.choose(&pulse, name),
            Ask::Input(name) => {
                // Muted before anybody can hear it.
                let ahead = self.hush.on && self.hush_one(name);
                let done = self.ins.iter().any(|one| one.name == *name) && pulse.make_usual(Side::In, name) && pulse.usual().is_some_and(|now| now.1 == *name);
                self.refused = !done;
                if done {
                    self.usual.1 = name.clone();
                    self.follow_mic();
                } else if ahead && self.mute_mic(name, false) {
                    self.hush.mics.remove(name);
                }
            }
            _ => {}
        }
        false
    }

    fn loud(&mut self, pulse: &Pulse, side: Side, to: u8) -> bool {
        let loud = f32::from(to) / 100.0;
        let (all, name) = if side == Side::Out { (&mut self.outs, &self.usual.0) } else { (&mut self.ins, &self.usual.1) };
        let Some(one) = all.iter_mut().find(|one| one.name == *name) else { return false };
        one.loud = loud;
        pulse.set_loud(side, name, loud)
    }

    /// How loud each program is. True if anything moved.
    fn peaks(&mut self, state: &mut State) -> bool {
        let Some(pulse) = self.pulse.clone() else { return false };
        for one in self.playing.iter().filter(|one| !one.still) {
            if !self.meters.contains_key(&one.index)
                && let Some(meter) = self.outs.iter().find(|out| out.index == one.sink).and_then(|out| pulse.meter(one.index, &out.monitor))
            {
                self.meters.insert(one.index, meter);
            }
        }
        let mut moved = false;
        for app in &mut state.apps {
            let its = self.playing.iter().filter(|one| !one.still && !one.muted && self.key_of(one.index).as_ref() == Some(&app.key));
            let peak = its.filter_map(|one| self.meters.get(&one.index)).map(Meter::loud).fold(0.0, f32::max).min(1.0);
            // Quieter than anyone could see is still.
            let peak = if peak < 0.002 { 0.0 } else { peak };
            moved |= (app.peak - peak).abs() > 0.001;
            app.peak = peak;
        }
        moved
    }
}

/// How long to wait before trying something again that didn't work.
fn pause(tries: u32) -> Duration {
    Duration::from_secs(1 << tries.min(6))
}

/// Shows what was asked for as if it's done already, just as the popup does.
fn expect(state: &mut State, ask: &Ask) {
    match ask {
        Ask::Output(id) => state.current = Some(id.clone()),
        Ask::Input(id) => state.mic = Some(id.clone()),
        Ask::Volume(key, to) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| app.volume = *to),
        Ask::Mute(key, on) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| app.muted = *on),
        Ask::Own(key, to) => state.apps.iter_mut().filter(|app| app.key == *key).for_each(|app| (app.own, app.late) = (to.clone(), false)),
        Ask::WholeVolume(to) => state.whole.volume = *to,
        Ask::WholeMute(on) => state.whole.muted = *on,
        Ask::TalkVolume(to) => state.talk.volume = *to,
        Ask::TalkMute(on) => state.talk.muted = *on,
        _ => {}
    }
}

/// What the thread does all day.
struct Desk<F> {
    sound: Sound,
    asked: mpsc::Receiver<Ask>,
    /// Came in during a look.
    waiting: Vec<Ask>,
    /// What everybody sees. The popup changes it too, ahead of the sound server.
    shown: Arc<Mutex<State>>,
    told: State,
    calls: BTreeMap<String, String>,
    changed: F,
    watched: bool,
    wake: Option<Instant>,
    tries: u32,
}

impl<F: Fn(&BTreeMap<String, String>)> Desk<F> {
    /// Waits for something to do, and does it. False once nobody can ask anything any more.
    fn turn(&mut self) -> bool {
        let mut asks = std::mem::take(&mut self.waiting);
        if asks.is_empty() {
            let until = self.wake.map(|at| at.saturating_duration_since(Instant::now()));
            let long = if self.watched { Some(until.map_or(Duration::from_millis(33), |until| until.min(Duration::from_millis(33)))) } else { until };
            let first = match long {
                Some(long) => self.asked.recv_timeout(long),
                None => self.asked.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            match first {
                Ok(first) => asks.push(first),
                Err(mpsc::RecvTimeoutError::Timeout) if self.wake.is_some_and(|at| at <= Instant::now()) => asks.push(Ask::Look),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if self.watched {
                        self.listen();
                    }
                    return true;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            }
        }
        // Changes come in bunches. A new microphone is muted before anything else if it has to be.
        let news = |ask: &Ask| matches!(ask, Ask::Look | Ask::Programs);
        if !self.watched && asks.iter().all(|ask| *ask == Ask::Programs) {
            let until = Instant::now() + Duration::from_millis(30);
            while asks.last().is_none_or(|ask| *ask == Ask::Programs)
                && let Ok(ask) = self.asked.recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                asks.push(ask);
            }
        }
        asks.extend(self.asked.try_iter());
        let mut look = false;
        for (at, ask) in asks.iter().enumerate() {
            if let Ask::Watch(on) = ask {
                self.watched = *on;
                if !on {
                    self.sound.meters.clear();
                }
            }
            if let Ask::Calls(late) = ask {
                late.iter().for_each(|(at, calls)| _ = self.calls.entry(at.clone()).or_insert_with(|| calls.clone()));
            }
            // Only the last of a row of volumes for the same thing counts.
            let again = asks.get(at + 1).is_some_and(|next| match (ask, next) {
                (Ask::Volume(a, _), Ask::Volume(b, _)) => a == b,
                (Ask::WholeVolume(_), Ask::WholeVolume(_)) | (Ask::TalkVolume(_), Ask::TalkVolume(_)) => true,
                _ => false,
            });
            look |= !again && !if news(ask) { false } else { self.sound.act(ask) };
        }
        if look {
            self.look();
        } else {
            self.waiting.extend(self.asked.try_iter());
            let mut shown = self.shown.lock().unwrap();
            let before = shown.clone();
            asks.iter().chain(&self.waiting).for_each(|ask| expect(&mut shown, ask));
            let differs = *shown != before;
            drop(shown);
            if differs {
                (self.changed)(&self.calls);
            }
        }
        true
    }

    fn look(&mut self) {
        let mut again = None;
        let mut fresh = match self.sound.look() {
            Some(fresh) => {
                self.tries = 0;
                fresh
            }
            None => {
                // No sound server, or it's only just starting.
                again = Some(pause(self.tries));
                self.tries += 1;
                State { hush: self.told.hush.clone(), ..State::default() }
            }
        };
        if self.watched {
            self.sound.peaks(&mut fresh);
        }
        let now = self.sound.now();
        let late = self.sound.going.values().map(|going| going.since + MOVES).filter(|at| *at > now).map(|at| at - now).min();
        let goes = mix::until_one_goes(&self.sound.streams(), now, self.sound.rules.stays).into_iter().chain(late).min().map(Duration::from_secs);
        self.wake = again.into_iter().chain(goes).min().map(|long| Instant::now() + long);
        let mut show = fresh.clone();
        self.waiting.extend(self.asked.try_iter());
        self.waiting.iter().for_each(|ask| expect(&mut show, ask));
        let mut news = fresh != self.told;
        {
            let mut shown = self.shown.lock().unwrap();
            news |= *shown != show;
            *shown = show;
        }
        self.told = fresh;
        if news {
            (self.changed)(&self.calls);
        }
    }

    /// Only how loud things are.
    fn listen(&mut self) {
        if !self.sound.peaks(&mut self.told) {
            return;
        }
        {
            let mut shown = self.shown.lock().unwrap();
            for app in &mut shown.apps {
                if let Some(now) = self.told.apps.iter().find(|now| now.key == app.key) {
                    app.peak = now.peak;
                }
            }
        }
        (self.changed)(&self.calls);
    }
}

/// Starts the thread. `changed` hears whenever there's something new, with where calls went, which Linux has nothing about.
pub fn start(state: Arc<Mutex<State>>, calls: BTreeMap<String, String>, changed: impl Fn(&BTreeMap<String, String>) + Send + 'static) -> mpsc::Sender<Ask> {
    let (ask, asked) = mpsc::channel();
    let (ear, ready) = (ask.clone(), mpsc::channel());
    std::thread::spawn(move || {
        let mut desk = Desk { sound: Sound::new(ear), asked, waiting: Vec::new(), shown: state, told: State::default(), calls, changed, watched: false, wake: None, tries: 0 };
        desk.look();
        // Also if there's nothing at all, as the icon has to be there.
        (desk.changed)(&desk.calls);
        let _ = ready.0.send(());
        while desk.turn() {}
    });
    let _ = ready.1.recv_timeout(Duration::from_secs(3));
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, about: &str, port: &str, says: &[(&'static str, &str)]) -> Device {
        Device { name: name.into(), about: about.into(), port: port.into(), says: says.iter().map(|(what, text)| (*what, (*text).to_owned())).collect(), ..Default::default() }
    }

    #[test]
    fn devices_are_called_what_people_call_them() {
        let wired = ("device.profile.description", "Analog Stereo");
        for (one, input, name, kind) in [
            (device("alsa_output.usb", "Studio Wireless Analog Stereo", "analog-output", &[wired, ("device.form_factor", "headset")]), false, "Studio Wireless", Kind::Headset),
            (device("alsa_output.pci", "Built-in Audio Analog Stereo", "analog-output-headphones", &[wired]), false, "Built-in Audio", Kind::Headset),
            (device("alsa_output.pci", "Built-in Audio Analog Stereo", "analog-output-lineout", &[wired]), false, "Built-in Audio", Kind::Speakers),
            (device("alsa_output.pci.hdmi-stereo", "Navi 31 HDMI/DP Audio Digital Stereo (HDMI)", "hdmi-output-0", &[("device.profile.description", "Digital Stereo (HDMI)")]), false, "Navi 31 HDMI/DP Audio", Kind::Screen),
            (device("bluez", "Somebody's Buds", "headset-output", &[]), false, "Somebody's Buds", Kind::Earbuds),
            (device("alsa_input.usb", "Yeti X Analog Stereo", "analog-input-mic", &[wired]), true, "Yeti X", Kind::Mic),
        ] {
            let found = described(&one, input);
            assert_eq!((found.name.as_str(), found.kind), (name, kind), "{}", found.full);
        }
        assert!(described(&device("x", "Loop", "", &[("node.virtual", "true")]), false).made_up);
    }

    #[test]
    fn a_screen_says_its_name() {
        let text = "monitor_present\t\t1\neld_valid\t\t1\nmonitor_name\t\tWIDE SCREEN\nconnection_type\t\tDisplayPort\n";
        assert_eq!(screen_in(text).as_deref(), Some("WIDE SCREEN"));
        assert_eq!(screen_in("monitor_present\t\t0\neld_valid\t\t0\n"), None);
    }

    #[test]
    fn programs_have_their_own_names() {
        let named = |says: &[(&'static str, &str)]| program(&Playing { says: says.iter().map(|(what, text)| (*what, (*text).to_owned())).collect(), ..Default::default() });
        // A chat program whose sound is called after its engine.
        assert_eq!(named(&[("application.name", "WEBRTC VoiceEngine"), ("application.process.binary", "nobodyschat")]), ("nobodyschat".into(), "Nobodyschat".into()));
        assert_eq!(named(&[("application.name", "Nobody’s Player"), ("application.process.binary", "nbplayer-bin")]).1, "Nobody’s Player");
        // Its number is somebody else's out here.
        assert_eq!(named(&[("application.name", "Boxed"), ("application.process.binary", "boxed"), ("application.process.id", "1")]).0, "boxed");
    }

    #[test]
    fn a_game_has_the_name_that_steam_gives_it() {
        let apps = std::env::temp_dir().join(format!("mixer-steam-{}", std::process::id())).join("steamapps");
        std::fs::create_dir_all(apps.join("common/Odd Name")).unwrap();
        std::fs::write(apps.join("appmanifest_1.acf"), "\"AppState\"\n{\n\t\"name\"\t\t\"The Real Name™\"\n\t\"installdir\"\t\t\"Odd Name\"\n}\n").unwrap();
        assert_eq!(steam_name(&format!("{}/common/Odd Name/bin/game.x86_64", apps.display())).as_deref(), Some("The Real Name"));
        assert_eq!(steam_name("/usr/bin/game"), None);
        std::fs::remove_dir_all(apps.parent().unwrap()).unwrap();
    }
}
