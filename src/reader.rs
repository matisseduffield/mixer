//! Between the popup and the sound: what there is to show, what's kept, and the icon on the bar, which has to follow along while
//! the window sleeps.

use mixer::{
    drawing,
    keep::{Kept, Prefs},
    mix::{App, Kind, State},
    sound::{Ask, Rules},
};
use popup::platform::{self, Picture};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
};

pub struct Reader {
    pub state: Arc<Mutex<State>>,
    pub kept: Arc<Mutex<Kept>>,
    pub file: PathBuf,
    /// What the icon on the bar shows by now.
    shown: Arc<Mutex<Option<(Kind, String)>>>,
    ask: mpsc::Sender<Ask>,
}

impl Reader {
    /// `changed` is called when there's something new to draw, with true if that's only how loud things are.
    pub fn start(file: PathBuf, changed: impl Fn(bool) + Send + 'static) -> Self {
        let kept = Arc::new(Mutex::new(Kept::load(&file)));
        let state = Arc::new(Mutex::new(State::default()));
        let calls = kept.lock().unwrap().calls.clone();
        let shown = Arc::new(Mutex::new(None));
        let ask = {
            let (state, kept, file, shown) = (state.clone(), kept.clone(), file.clone(), shown.clone());
            let last = Mutex::new(None);
            source(state.clone(), calls, move |calls| changed(take(&state, &kept, &shown, &last, &file, calls)))
        };
        let reader = Self { state, kept, file, shown, ask };
        reader.tell_rules();
        reader.tell_hush();
        reader
    }

    pub fn tell_rules(&self) {
        let (prefs, given) = {
            let kept = self.kept.lock().unwrap();
            (kept.prefs.clone(), kept.given.clone())
        };
        self.ask(Ask::Rules(Rules { stays: prefs.stays, calls_along: prefs.calls_along, hidden: prefs.hidden.into_keys().collect(), own: prefs.own, given }));
    }

    /// How the microphones were left. If the file couldn't be read yet, nobody knows.
    fn tell_hush(&self) {
        let kept = self.kept.lock().unwrap();
        if !kept.unread {
            self.ask(Ask::Hushed(kept.hush.clone()));
        }
    }

    pub fn prefs(&self) -> Prefs {
        self.kept.lock().unwrap().prefs.clone()
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.ask.send(ask);
    }

    /// Another try with the file, if that couldn't be opened before. True if it's read now, and everything in it counts from then on.
    pub fn read_late(&self) -> bool {
        // Not while a new version has the file to itself.
        if platform::is_aside() {
            return false;
        }
        let calls = {
            let mut kept = self.kept.lock().unwrap();
            if !kept.read_late(&self.file) {
                return false;
            }
            // What was plugged in elsewhere, as in `take`.
            kept.fill(&self.state.lock().unwrap());
            kept.calls.clone()
        };
        self.ask(Ask::Calls(calls));
        self.tell_rules();
        self.tell_hush();
        true
    }

    pub fn unread(&self) -> bool {
        self.kept.lock().unwrap().unread
    }

    pub fn unsaved(&self) -> bool {
        self.kept.lock().unwrap().unsaved
    }

    /// After changing what's kept: it's written down, and the icon may have another drawing now.
    pub fn save(&self) {
        if !platform::is_aside() {
            self.kept.lock().unwrap().keep(&self.file);
        }
        self.follow();
    }

    /// After changing the state: the icon goes along at once. The sound thread only speaks up if Windows did something else.
    pub fn follow(&self) {
        follow(&self.state, &self.kept, &self.shown);
    }

    #[cfg(test)]
    pub fn on_the_bar(&self) -> Option<(Kind, String)> {
        self.shown.lock().unwrap().clone()
    }

    /// Without sound, for tests.
    #[cfg(test)]
    pub fn still(file: PathBuf, state: State) -> (Self, mpsc::Receiver<Ask>) {
        let (ask, asked) = mpsc::channel();
        let mut kept = Kept::default();
        kept.fill(&state);
        (Self { state: Arc::new(Mutex::new(state)), kept: Arc::new(Mutex::new(kept)), file, shown: Default::default(), ask }, asked)
    }
}

/// What the sound thread does when something changed: keeps what's worth keeping, and brings the icon up to date. True if it was
/// only how loud things are, which is thirty times a second while something plays.
fn take(state: &Mutex<State>, kept: &Mutex<Kept>, shown: &Mutex<Option<(Kind, String)>>, last: &Mutex<Option<(State, BTreeMap<String, String>)>>, file: &Path, calls: &BTreeMap<String, String>) -> bool {
    let fresh = state.lock().unwrap().clone();
    let before = last.lock().unwrap().replace((fresh.clone(), calls.clone()));
    // The popup shows a switch before it's done, so where calls went may be all that's new after it.
    let louder = fresh.undone.is_empty() && before.as_ref().is_some_and(|(before, said)| said == calls && only_louder(before, &fresh));
    // It's awake now anyway, so an icon that a bar lost doesn't stay away for long. Not while a slider moves, though.
    let plays = |state: &State| (state.outputs.clone(), state.current.clone(), state.apps.iter().map(|app| (app.key.clone(), app.playing)).collect::<Vec<_>>());
    if !louder && before.is_none_or(|(before, _)| plays(&before) != plays(&fresh)) {
        platform::check_icon();
    }
    // A new version that's starting has the file to itself.
    if !louder && !platform::is_aside() {
        let mut kept = kept.lock().unwrap();
        let given = kept.given.len();
        kept.given.retain(|key, _| !fresh.undone.contains(key));
        let hush = fresh.hush.is_some() && kept.hush != fresh.hush;
        if kept.fill(&fresh) || kept.calls != *calls || kept.given.len() != given || hush {
            kept.calls = calls.clone();
            if hush {
                kept.hush = fresh.hush.clone();
            }
            kept.keep(file);
        }
    }
    // Always, as the popup may have changed the icon since: an output that Windows refuses twice looks the same here.
    follow(state, kept, shown);
    louder
}

/// Brings the icon up to date, if it isn't. Both threads do, so `shown` is held all the while: whoever comes last is right.
/// Always locked in this order: `shown`, `kept`, `state`.
fn follow(state: &Mutex<State>, kept: &Mutex<Kept>, shown: &Mutex<Option<(Kind, String)>>) {
    let mut shown = shown.lock().unwrap();
    let kept = kept.lock().unwrap();
    let mut now = state.lock().unwrap().clone();
    kept.prefs.dress(&mut now);
    drop(kept);
    let now = icon(&now);
    if shown.as_ref() != Some(&now) {
        show_icon(&now);
        *shown = Some(now);
    }
}

/// Whether nothing but the loudness is different.
fn only_louder(a: &State, b: &State) -> bool {
    let quiet = |app: &App| App { peak: 0.0, ..app.clone() };
    (&a.outputs, &a.current, &a.mics, &a.mic, a.whole, a.talk, a.refused, &a.hush) == (&b.outputs, &b.current, &b.mics, &b.mic, b.whole, b.talk, b.refused, &b.hush) && a.apps.iter().map(quiet).eq(b.apps.iter().map(quiet))
}

/// The drawing on the bar and the words when pointing at it: where the sound goes.
fn icon(state: &State) -> (Kind, String) {
    // Whoever is muted wants to know.
    if state.mic.is_some() && state.talk.muted {
        return (Kind::Mic, "Microphone muted".into());
    }
    let Some(output) = state.chosen() else { return (Kind::Speakers, "No sound output".into()) };
    let face = state.face(output);
    (face.kind, if face.under.is_empty() { face.name } else { format!("{} · {}", face.name, face.under) })
}

fn show_icon((kind, words): &(Kind, String)) {
    let size = platform::icon_size();
    platform::set_icon(Picture { size, dots: drawing::dots(&if *kind == Kind::Mic { drawing::muted(Kind::Mic) } else { drawing::of(*kind) }, size, 0.86, 2.0, [255; 3]) }, words.clone());
}

#[cfg(not(feature = "pretend"))]
use mixer::sound::start as source;

/// Programs from `MIXER_PRETEND`, such as "discord:64 spotify:28 steam:80", with an x behind it for a muted one, on made-up outputs.
#[cfg(feature = "pretend")]
fn source(state: Arc<Mutex<State>>, calls: BTreeMap<String, String>, changed: impl Fn(&BTreeMap<String, String>) + Send + 'static) -> mpsc::Sender<Ask> {
    use mixer::mix::Whole;
    let text = std::env::var("MIXER_PRETEND").unwrap_or_else(|_| "discord:64 spotify:42 steam:80 chrome:55".into());
    let apps = text
        .split_whitespace()
        .map(|word| {
            let (name, volume) = word.split_once(':').unwrap_or((word, "100"));
            App { key: format!("{name}.exe"), name: name[..1].to_uppercase() + &name[1..], path: String::new(), volume: volume.trim_end_matches('x').parse().unwrap_or(100), muted: volume.ends_with('x'), playing: true, elsewhere: None, peak: 0.0, own: None, late: false }
        })
        .collect();
    let (outputs, mics) = mixer::mix::made_up_devices();
    *state.lock().unwrap() = State { outputs, current: Some("sonar".into()), mics, mic: Some("sonar mic".into()), apps, whole: Whole { volume: 70, muted: false }, talk: Whole { volume: 85, muted: false }, refused: std::env::var_os("MIXER_REFUSED").is_some(), ..Default::default() };
    changed(&calls);
    let (ask, asked) = mpsc::channel();
    std::thread::spawn(move || {
        let (since, mut watched) = (std::time::Instant::now(), false);
        loop {
            // While somebody looks, everything plays: some louder than others, and none of it steady.
            let ask = if watched { asked.recv_timeout(std::time::Duration::from_millis(33)) } else { asked.recv().map_err(Into::into) };
            let ask = match ask {
                Ok(ask) => ask,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let now = since.elapsed().as_secs_f32();
                    for (at, app) in state.lock().unwrap().apps.iter_mut().enumerate() {
                        let at = at as f32;
                        let beat = (now * (5.0 + 1.7 * at)).sin().abs() * (now * (1.3 + 0.4 * at) + at).sin().abs();
                        app.peak = if app.muted { 0.0 } else { 0.08 + 0.55 * beat };
                    }
                    changed(&calls);
                    continue;
                }
            };
            match ask {
                Ask::Watch(on) => watched = on,
                Ask::Output(id) => state.lock().unwrap().current = Some(id),
                Ask::Input(id) => state.lock().unwrap().mic = Some(id),
                Ask::Own(key, to) => state.lock().unwrap().apps.iter_mut().filter(|app| app.key == key).for_each(|app| app.own = to.clone()),
                Ask::TalkMute(on) => state.lock().unwrap().talk.muted = on,
                _ => {}
            }
            changed(&calls);
        }
    });
    ask
}

#[cfg(test)]
mod tests {
    use super::*;
    use mixer::mix::Output;

    #[test]
    fn only_loudness_counts_as_loudness() {
        let app = App { key: "a.exe".into(), name: "A".into(), path: String::new(), volume: 50, muted: false, playing: true, elsewhere: None, peak: 0.0, own: None, late: false };
        let before = State { apps: vec![app], ..Default::default() };
        let after = |how: fn(&mut State)| {
            let mut state = before.clone();
            how(&mut state);
            only_louder(&before, &state)
        };
        assert!(after(|state| state.apps[0].peak = 0.7));
        let others: [fn(&mut State); 5] = [|state| state.apps[0].volume = 51, |state| state.apps.clear(), |state| state.refused = true, |state| state.whole.volume = 9, |state| state.current = Some("b".into())];
        for how in others {
            assert!(!after(how));
        }
    }
    #[test]
    fn the_icon_comes_back_every_time_windows_refuses() {
        let output = Output::new;
        let file = std::env::temp_dir().join(format!("mixer-reader-{}.json", std::process::id()));
        let (state, kept, shown, last) = (Mutex::new(State::default()), Mutex::new(Kept::default()), Mutex::new(None), Mutex::new(None));
        let hear = || take(&state, &kept, &shown, &last, &file, &BTreeMap::new());
        assert!(!hear());
        assert!(shown.lock().unwrap().is_some(), "there has to be an icon, even without any output");
        *state.lock().unwrap() = State { outputs: vec![output("a", "Phones", Kind::Headset), output("b", "Desk", Kind::Speakers)], current: Some("a".into()), refused: true, ..Default::default() };
        assert!(!hear());
        for _ in 0..2 {
            state.lock().unwrap().current = Some("b".into());
            follow(&state, &kept, &shown);
            assert_eq!(*shown.lock().unwrap(), Some((Kind::Speakers, "Desk · Speakers".into())));
            state.lock().unwrap().current = Some("a".into());
            hear();
            assert_eq!(*shown.lock().unwrap(), Some((Kind::Headset, "Headset · Phones".into())));
        }
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn where_calls_went_is_written_down_although_the_popup_showed_the_switch_first() {
        let file = std::env::temp_dir().join(format!("mixer-calls-{}.json", std::process::id()));
        let (state, kept, shown, last) = (Mutex::new(State::default()), Mutex::new(Kept::default()), Mutex::new(None), Mutex::new(None));
        let hear = |calls: &BTreeMap<String, String>| take(&state, &kept, &shown, &last, &file, calls);
        *state.lock().unwrap() = State { outputs: vec![Output::new("a", "Phones", Kind::Headset), Output::new("b", "Desk", Kind::Speakers)], current: Some("a".into()), ..Default::default() };
        hear(&BTreeMap::new());
        // The popup shows the other one at once, and before the sound thread gets to that it says how loud something is.
        state.lock().unwrap().current = Some("b".into());
        hear(&BTreeMap::new());
        let calls = BTreeMap::from([("a".to_owned(), "chat".to_owned())]);
        hear(&calls);
        assert_eq!(Kept::load(&file).calls, calls);
        // Nor is it forgotten that somebody was muted, and not knowing it changes nothing.
        let hush = Some(mixer::mix::Hush { on: true, mics: ["m".to_owned()].into() });
        state.lock().unwrap().hush = hush.clone();
        hear(&calls);
        state.lock().unwrap().hush = None;
        hear(&BTreeMap::new());
        assert_eq!(Kept::load(&file).hush, hush);
        let _ = std::fs::remove_file(file);
    }
}
