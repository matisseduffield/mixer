//! Between the popup and the sound: what there is to show, what's kept, and the icon on the bar, which has to follow along while
//! the window sleeps.

use mixer::{
    drawing,
    keep::Kept,
    mix::{App, Kind, State},
    sound::Ask,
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
        Self { state, kept, file, shown, ask }
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.ask.send(ask);
    }

    /// After changing what's kept: it's written down, and the icon may have another drawing now.
    pub fn save(&self) {
        let _ = self.kept.lock().unwrap().save(&self.file);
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
        kept.fill(&state.outputs);
        (Self { state: Arc::new(Mutex::new(state)), kept: Arc::new(Mutex::new(kept)), file, shown: Default::default(), ask }, asked)
    }
}

/// What the sound thread does when something changed: keeps what's worth keeping, and brings the icon up to date. True if it was
/// only how loud things are, which is thirty times a second while something plays.
fn take(state: &Mutex<State>, kept: &Mutex<Kept>, shown: &Mutex<Option<(Kind, String)>>, last: &Mutex<Option<State>>, file: &Path, calls: &BTreeMap<String, String>) -> bool {
    let fresh = state.lock().unwrap().clone();
    let louder = last.lock().unwrap().replace(fresh.clone()).is_some_and(|before| only_louder(&before, &fresh));
    if !louder {
        let mut kept = kept.lock().unwrap();
        if kept.fill(&fresh.outputs) || kept.calls != *calls {
            kept.calls = calls.clone();
            let _ = kept.save(file);
        }
    }
    // Always, as the popup may have changed the icon since: an output that Windows refuses twice looks the same here.
    follow(state, kept, shown);
    louder
}

/// Brings the icon up to date, if it isn't. Both threads do, so `shown` is held all the while: whoever comes last is right.
/// Always locked in this order: `shown`, `state`, `kept`.
fn follow(state: &Mutex<State>, kept: &Mutex<Kept>, shown: &Mutex<Option<(Kind, String)>>) {
    let mut shown = shown.lock().unwrap();
    let now = icon(&state.lock().unwrap(), &kept.lock().unwrap());
    if shown.as_ref() != Some(&now) {
        show_icon(&now);
        *shown = Some(now);
    }
}

/// Whether nothing but the loudness is different.
fn only_louder(a: &State, b: &State) -> bool {
    let quiet = |app: &App| App { peak: 0.0, ..app.clone() };
    (&a.outputs, &a.current, a.whole, a.refused) == (&b.outputs, &b.current, b.whole, b.refused) && a.apps.iter().map(quiet).eq(b.apps.iter().map(quiet))
}

/// The drawing on the bar and the words when pointing at it: where the sound goes.
fn icon(state: &State, kept: &Kept) -> (Kind, String) {
    let Some(output) = state.chosen() else { return (Kind::Speakers, "No sound output".into()) };
    let half = kept.switch.iter().flatten().find(|half| half.find(&state.outputs).is_some_and(|o| o.id == output.id));
    (half.map_or(output.kind, |half| half.kind), output.name.clone())
}

fn show_icon((kind, words): &(Kind, String)) {
    let size = platform::icon_size();
    platform::set_icon(Picture { size, dots: drawing::dots(&drawing::of(*kind), size, 0.86, 2.0, [255; 3]) }, words.clone());
}

#[cfg(not(feature = "pretend"))]
use mixer::sound::start as source;

/// Programs from `MIXER_PRETEND`, such as "discord:64 spotify:28 steam:80", with an x behind it for a muted one, on made-up outputs.
#[cfg(feature = "pretend")]
fn source(state: Arc<Mutex<State>>, calls: BTreeMap<String, String>, changed: impl Fn(&BTreeMap<String, String>) + Send + 'static) -> mpsc::Sender<Ask> {
    use mixer::mix::{Output, Whole};
    let text = std::env::var("MIXER_PRETEND").unwrap_or_else(|_| "discord:64 spotify:28 steam:80".into());
    let apps = text
        .split_whitespace()
        .map(|word| {
            let (name, volume) = word.split_once(':').unwrap_or((word, "100"));
            App { key: format!("{name}.exe"), name: name[..1].to_uppercase() + &name[1..], path: String::new(), volume: volume.trim_end_matches('x').parse().unwrap_or(100), muted: volume.ends_with('x'), playing: true, elsewhere: None, peak: 0.0 }
        })
        .collect();
    let output = |id: &str, name: &str, kind| Output { id: id.into(), name: name.into(), kind, made_up: false };
    let outputs = vec![output("a", "Studio Headphones", Kind::Headset), output("b", "Desk Speakers", Kind::Speakers), output("c", "Living Room TV", Kind::Screen), output("d", "Travel Buds", Kind::Earbuds)];
    *state.lock().unwrap() = State { outputs, current: Some("a".into()), apps, whole: Whole { volume: 70, muted: false }, refused: std::env::var_os("MIXER_REFUSED").is_some() };
    changed(&calls);
    let (ask, asked) = mpsc::channel();
    std::thread::spawn(move || {
        while let Ok(ask) = asked.recv() {
            if let Ask::Output(id) = ask {
                state.lock().unwrap().current = Some(id);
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
        let app = App { key: "a.exe".into(), name: "A".into(), path: String::new(), volume: 50, muted: false, playing: true, elsewhere: None, peak: 0.0 };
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
        let output = |id: &str, name: &str, kind| Output { id: id.into(), name: name.into(), kind, made_up: false };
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
            assert_eq!(*shown.lock().unwrap(), Some((Kind::Speakers, "Desk".into())));
            state.lock().unwrap().current = Some("a".into());
            hear();
            assert_eq!(*shown.lock().unwrap(), Some((Kind::Headset, "Phones".into())));
        }
        let _ = std::fs::remove_file(file);
    }
}
