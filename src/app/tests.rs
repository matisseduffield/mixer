//! The popup without a window: frames are run by hand, and what's drawn is read back.

use super::*;
use eframe::egui::{Event as E, RawInput, Shape};
use super::pictures::Paper;
use mixer::{keep::Kept, mix::Whole};
use renew::Stage;

pub struct Screen {
    pub ctx: egui::Context,
    pub app: App,
    tell: mpsc::Sender<Event>,
    asked: mpsc::Receiver<Ask>,
    time: f64,
    texts: Vec<(String, Rect)>,
    /// The same, with what's cut off at the sides.
    whole: Vec<(String, Rect)>,
    /// How big the window was in the last frame. It only gets its next size after that.
    was: Vec2,
    /// Everything drawn, as one box.
    ink: Rect,
    delay: Duration,
    pub paper: Paper,
    focused: bool,
    /// How big the big window was pulled.
    pub wide: Vec2,
    /// What a screen reader is told.
    pub told: Option<egui::accesskit::TreeUpdate>,
}

impl Screen {
    fn with(apps: &[(&str, u8)]) -> Self {
        let output = Output::new;
        let outputs = vec![output("a", "Studio Headphones", Kind::Headset), output("b", "Desk Speakers", Kind::Speakers), output("c", "A very long name for a television in the living room", Kind::Screen)];
        let apps = apps.iter().map(|(name, volume)| Row { key: format!("{}.exe", name.to_lowercase()), name: name.to_string(), path: String::new(), volume: *volume, muted: false, playing: true, elsewhere: None, peak: 0.0, own: None, late: false }).collect();
        let mics = vec![output("m", "Desk Microphone", Kind::Mic), output("n", "Studio Headphones", Kind::Mic)];
        Self::of(State { outputs, current: Some("a".into()), mics, mic: Some("m".into()), apps, whole: Whole { volume: 70, muted: false }, talk: Whole { volume: 85, muted: false }, ..Default::default() })
    }

    fn of(state: State) -> Self {
        Self::scaled(state, 1.0)
    }

    pub fn scaled(state: State, scale: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(scale);
        look::style(&ctx);
        ctx.enable_accesskit();
        ctx.options_mut(|o| o.warn_on_id_clash = true);
        let file = {
            static MANY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let many = MANY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let folder = std::env::temp_dir().join(format!("mixer-app-{}-{many}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            folder.join("mixer.json")
        };
        let (reader, asked) = Reader::still(file, state);
        let (tell, events) = mpsc::channel();
        let window = Window::of(&eframe::CreationContext::_new_kittest(ctx.clone()));
        let mut screen = Self { ctx, app: App::with(window, reader, events), tell, asked, time: 0.0, texts: Vec::new(), whole: Vec::new(), was: Vec2::ZERO, ink: Rect::NOTHING, delay: Duration::MAX, focused: true, wide: vec2(820.0, 460.0), told: None, paper: Paper::default() };
        screen.frame(Vec::new());
        screen
    }

    pub fn open(&mut self, menu: bool) {
        self.tell.send(Event::Opened { menu }).unwrap();
        self.frame(Vec::new());
        self.tell.send(Event::Shown).unwrap();
        self.wait(1.0);
    }

    pub fn size(&self) -> Vec2 {
        if self.app.settings.is_some() { settings::SETTINGS } else if self.app.desk.as_ref().is_some_and(|desk| desk.shown) { self.wide } else { let whole = self.app.whole(&self.app.state()); whole + vec2(0.0, self.app.above(&self.ctx, whole.y)) }
    }

    fn asks(&self) -> Vec<Ask> {
        self.asked.try_iter().filter(|ask| !matches!(ask, Ask::Watch(_) | Ask::Rules(_))).collect()
    }

    pub fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            self.frame(Vec::new());
        }
    }

    pub fn frame(&mut self, events: Vec<E>) {
        self.time += 1.0 / 60.0;
        self.was = self.size();
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.was)), time: Some(self.time), events, focused: self.focused, ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().focused = Some(self.focused);
        self.app.take_events(&self.ctx.clone());
        let out = self.ctx.clone().run_ui(input, |ui| self.app.draw(ui));
        self.delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        self.told = out.platform_output.accesskit_update.clone();
        (self.texts, self.whole, self.ink) = (Vec::new(), Vec::new(), Rect::NOTHING);
        fn read(shape: &Shape, clip: Rect, texts: &mut Vec<(String, Rect)>, whole: &mut Vec<(String, Rect)>, ink: &mut Rect) {
            match shape {
                Shape::Vec(all) => all.iter().for_each(|s| read(s, clip, texts, whole, ink)),
                Shape::Text(t) if t.galley.text().is_empty() => {}
                Shape::Text(t) => {
                    // A name that goes by is only seen in part.
                    let seen = Rect::from_x_y_ranges(t.visual_bounding_rect().x_range().intersection(clip.x_range()), t.visual_bounding_rect().y_range());
                    texts.push((t.galley.text().to_owned(), seen));
                    whole.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                    *ink = ink.union(seen);
                }
                Shape::Noop => {}
                other => *ink = ink.union(other.visual_bounding_rect()),
            }
        }
        for shape in &out.shapes {
            read(&shape.shape, shape.clip_rect, &mut self.texts, &mut self.whole, &mut self.ink);
        }
        self.paper.take(out.textures_delta, out.shapes);
        assert!(!self.texts.iter().any(|(t, _)| t.contains('🔥')), "two things share an id");
    }

    pub fn click(&mut self, at: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![E::PointerMoved(at), E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
        }
    }

    pub fn right_click(&mut self, at: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![E::PointerMoved(at), E::PointerButton { pos: at, button: PointerButton::Secondary, pressed, modifiers: Default::default() }]);
        }
    }

    fn key(&mut self, key: Key, modifiers: egui::Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![E::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
        }
    }

    fn words(&self) -> Vec<&str> {
        self.texts.iter().map(|(t, _)| t.as_str()).filter(|t| !t.is_empty()).collect()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.app.reader.file.parent().unwrap());
    }
}

fn wheel(lines: f32) -> E {
    E::MouseWheel { source: egui::MouseWheelSource::Wheel, unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, lines), phase: egui::TouchPhase::Move, modifiers: Default::default() }
}

fn press(at: Pos2, pressed: bool) -> E {
    E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }
}

const THREE: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Steam", 80)];

/// The middle of a row, this far from the left of the popup.
pub fn at(row: usize, x: f32) -> Pos2 {
    pos2(ROOM + x, ROOM + MARGIN + SWITCH + ABOVE + ROW * (row as f32 + 0.5))
}

#[test]
fn shows_what_the_design_shows() {
    let mut s = Screen::with(THREE);
    s.open(false);
    assert_eq!(s.words(), ["Headset", "Studio Headphones", "Desk Microphone", "Microphone", "64", "28", "80"]);
    // The numbers end on one line.
    for (_, rect) in &s.texts[4..] {
        assert!((rect.max.x - ROOM - 286.0).abs() < 2.0, "{rect:?}");
    }
    assert_eq!(window_size(Page::Main, 3) - Vec2::splat(2.0 * ROOM), vec2(304.0, 202.0));
}

/// The button for one of the two, and a row of its list. While that's open everything above the programs is higher by that much, but
/// here the window grows along at once, so it's the same place.
fn top(input: bool) -> Pos2 {
    pos2(ROOM + if input { 230.0 } else { 80.0 }, ROOM + MARGIN + SWITCH / 2.0)
}

fn choice_at(at: usize) -> Pos2 {
    pos2(ROOM + 100.0, ROOM + MARGIN + SWITCH + BESIDE + AROUND + OPTION * (at as f32 + 0.5))
}

#[test]
fn an_output_is_chosen_from_the_list_under_its_button() {
    let mut s = Screen::with(THREE);
    s.open(false);
    let closed = s.size();
    s.click(top(false));
    s.wait(0.5);
    assert_eq!(s.size() - closed, vec2(0.0, BESIDE + 2.0 * AROUND + 3.0 * OPTION + ROW));
    assert!(s.words().contains(&"Desk Speakers") && s.words().contains(&"Monitor"), "{:?}", s.words());
    s.click(choice_at(1));
    assert_eq!(s.asks(), [Ask::Output("b".into())]);
    // It closes, and the button says it.
    s.wait(0.5);
    assert_eq!((s.size(), s.words()[0]), (closed, "Desk Speakers"));
    // The one that's in use already only closes it.
    s.click(top(false));
    s.wait(0.5);
    s.click(choice_at(1));
    s.wait(0.5);
    assert!(s.asks().is_empty() && s.size() == closed);
}

/// The rows move while the list closes, so the second click of a double one comes down on another.
#[test]
fn a_list_that_is_closing_takes_no_more_clicks() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.click(top(false));
    s.wait(0.5);
    let high = s.size().y;
    s.click(choice_at(2));
    s.wait(0.05);
    // At the same place on the screen: the window gets lower from its top.
    s.click(choice_at(2) - vec2(0.0, high - s.size().y));
    assert_eq!(s.asks(), [Ask::Output("c".into())]);
    // The same goes for the list under a program.
    let mut s = owning();
    s.right_click(at(1, 150.0));
    s.wait(0.5);
    let (high, last) = (s.size().y, at(1, 100.0) + vec2(0.0, ROW / 2.0 + AROUND + OPTION * 3.5));
    s.click(last);
    s.wait(0.05);
    s.click(last - vec2(0.0, high - s.size().y));
    assert_eq!(s.asks(), [Ask::Own("spotify.exe".into(), Some("c".into()))]);
}

/// Many click twice on whatever they choose. The buttons, the sliders or nothing at all can be there by then.
#[test]
fn a_double_click_on_a_list_chooses_and_does_nothing_else() {
    for wait in [0.05, 0.12, 0.2, 0.3] {
        for (which, x) in [(0, 0.0), (1, 0.0), (2, 0.0), (2, -90.0)] {
            let mut s = Screen::with(THREE);
            s.open(false);
            s.click(top(false));
            s.wait(0.5);
            s.asks();
            let (high, place) = (s.size().y, choice_at(which) + vec2(x, 0.0));
            s.click(place);
            s.wait(wait);
            let twice = place - vec2(0.0, high - s.size().y);
            s.click(twice);
            s.wait(0.5);
            assert!(s.app.watching && s.app.list.is_none(), "it stays, without the list: {which} after {wait}");
            let asks = s.asks();
            assert!(asks.iter().all(|ask| *ask == Ask::Output(["a", "b", "c"][which].into())), "{asks:?}");
            // The next click counts, also right there.
            s.click(top(true));
            s.wait(0.5);
            assert_eq!(s.app.list, Some(true));
        }
        // The list under a program. Its sliders come to where that was.
        for row in 0..4 {
            let mut s = owning();
            s.right_click(at(1, 150.0));
            s.wait(0.5);
            s.asks();
            let (high, place) = (s.size().y, at(1, 150.0) + vec2(0.0, ROW / 2.0 + AROUND + OPTION * (row as f32 + 0.5)));
            s.click(place);
            s.wait(wait);
            s.click(place - vec2(0.0, high - s.size().y));
            s.wait(0.5);
            let asks = s.asks();
            assert!(s.app.watching && s.app.open_at.is_none() && asks.iter().all(|ask| matches!(ask, Ask::Own(..))), "{row} after {wait}: {asks:?}");
        }
    }
}

#[test]
fn a_microphone_is_chosen_the_same_way_and_changes_no_output() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.click(top(false));
    s.wait(0.5);
    // Straight from one list to the other. The headset comes first here too.
    s.click(top(true));
    s.wait(0.5);
    assert_eq!(s.size() - window_size(Page::Main, 3), vec2(0.0, BESIDE + 2.0 * AROUND + 2.0 * OPTION + ROW));
    s.click(choice_at(0));
    assert_eq!(s.asks(), [Ask::Input("n".into())]);
    s.wait(0.5);
    assert_eq!(s.words()[2..4], ["Headset", "Studio Headphones"]);
    // Escape closes the list first, then the popup.
    s.click(top(true));
    s.wait(0.5);
    s.key(Key::Escape, Default::default());
    assert!(s.app.watching && s.app.list.is_none());
    s.wait(0.5);
    s.key(Key::Escape, Default::default());
    assert!(!s.app.watching);
}

#[test]
fn the_programs_stay_where_they_are_while_a_list_opens() {
    let mut s = Screen::with(THREE);
    s.open(false);
    // From the bottom, as that's what stands on the bar.
    // The list has a slider of its own, which is drawn before them.
    let numbers = |s: &Screen| s.texts.iter().filter(|(t, _)| THREE.iter().any(|(_, v)| *t == v.to_string())).map(|(_, r)| (s.was.y - r.center().y).round()).collect::<Vec<_>>();
    let before = numbers(&s);
    s.click(top(false));
    for _ in 0..30 {
        s.frame(Vec::new());
        assert_eq!(numbers(&s), before);
    }
    s.click(top(false));
    for _ in 0..30 {
        s.frame(Vec::new());
        assert_eq!(numbers(&s), before);
    }
}

/// Where a right-click on a row gives it its own output.
fn owning() -> Screen {
    let mut s = Screen::with(THREE);
    s.app.prefs.own = true;
    s.open(false);
    s
}

const PLACES: f32 = 2.0 * AROUND + UNDER + 4.0 * OPTION;

#[test]
fn a_program_gets_its_own_output_from_the_list_under_its_row() {
    let mut s = owning();
    let closed = s.size();
    s.right_click(at(1, 150.0));
    s.wait(0.5);
    assert_eq!(s.size() - closed, vec2(0.0, PLACES));
    assert!(s.words().contains(&"Same as the rest") && s.words().contains(&"Desk Speakers"), "{:?}", s.words());
    // It's right under the second row: the first of its own rows is what it is now.
    let choice = |which: usize| at(1, 100.0) + vec2(0.0, ROW / 2.0 + AROUND + OPTION * (which as f32 + 0.5));
    s.click(choice(2));
    assert_eq!(s.asks(), [Ask::Own("spotify.exe".into(), Some("b".into()))]);
    s.wait(0.5);
    assert_eq!((s.size(), s.app.rows[1].own.as_deref(), s.app.rows[0].own.as_deref()), (closed, Some("b"), None));
    // It's kept, so that it can be undone, and a rest is a rest.
    assert_eq!(Kept::load(&s.app.reader.file).given, std::collections::BTreeMap::from([("spotify.exe".into(), "b".into())]));
    assert!(s.delay > Duration::from_secs(1), "{:?}", s.delay);
    // The one it has already only closes the list.
    s.right_click(at(1, 150.0));
    s.wait(0.5);
    s.click(choice(2));
    assert!(s.asks().is_empty());
    s.wait(0.5);
    s.right_click(at(1, 150.0));
    s.wait(0.5);
    s.click(choice(0));
    assert_eq!(s.asks(), [Ask::Own("spotify.exe".into(), None)]);
    assert!(Kept::load(&s.app.reader.file).given.is_empty());
}

#[test]
fn only_one_list_is_open_and_nothing_below_it_moves() {
    let mut s = owning();
    // From the bottom, as that's what stands on the bar.
    let low = |s: &Screen, volume: &str| s.texts.iter().find(|(t, _)| t == volume).map(|(_, r)| (s.was.y - r.center().y).round()).unwrap();
    let before = low(&s, "80");
    s.right_click(at(1, 150.0));
    for _ in 0..30 {
        s.frame(Vec::new());
        assert_eq!(low(&s, "80"), before);
    }
    // The next one opens once this one has closed.
    s.right_click(at(2, 150.0) + vec2(0.0, PLACES));
    s.wait(1.0);
    assert_eq!((s.app.shown_at.as_deref(), s.size()), (Some("steam.exe"), window_size(Page::Main, 3) + vec2(0.0, PLACES)));
    s.click(top(false));
    s.wait(1.0);
    assert!(s.app.shown_at.is_none() && s.app.list == Some(false));
    // Escape closes the list first, then the popup.
    s.click(top(false));
    s.wait(0.5);
    s.right_click(at(0, 150.0));
    s.wait(0.5);
    s.key(Key::Escape, Default::default());
    s.wait(0.5);
    assert!(s.app.watching && s.app.shown_at.is_none() && s.size() == window_size(Page::Main, 3));
}

#[test]
fn a_right_click_only_opens_the_list() {
    let mut s = owning();
    // On the logo, the slider and the number: nothing is muted or turned.
    for x in [30.0, 100.0, 275.0] {
        s.right_click(at(1, x));
        s.wait(0.5);
        assert!(s.app.shown_at.as_deref() == Some("spotify.exe") && s.asks().is_empty(), "at {x}");
        // Right there again, now on the list, closes it.
        s.right_click(at(1, x));
        s.wait(0.5);
        assert!(s.app.shown_at.is_none() && s.asks().is_empty(), "at {x}");
    }
    // With the keys, on what's focused.
    s.key(Key::Tab, Default::default());
    while !s.ctx.memory(|m| m.focused()).is_some_and(|at| at == Id::unique(("row", "discord.exe")).with("logo")) {
        s.key(Key::Tab, Default::default());
    }
    for (key, modifiers) in [(Key::F10, egui::Modifiers::SHIFT), (Key::Menu, egui::Modifiers::NONE)] {
        s.key(key, modifiers);
        s.wait(0.5);
        assert_eq!(s.app.shown_at.as_deref(), Some("discord.exe"));
        s.key(key, modifiers);
        s.wait(0.5);
        assert!(s.app.shown_at.is_none() && s.asks().is_empty());
    }
}

#[test]
fn a_program_with_its_own_output_says_where_it_plays() {
    let mut s = owning();
    s.app.reader.state.lock().unwrap().apps[0].own = Some("b".into());
    s.frame(vec![E::PointerMoved(at(0, 150.0))]);
    s.wait(0.5);
    assert!(s.words().contains(&"Discord · Desk Speakers"), "{:?}", s.words());
}

#[test]
fn a_list_under_a_row_far_down_is_there_too() {
    let many: Vec<(String, u8)> = (0..12).map(|i| (format!("App{i}"), 50)).collect();
    let mut s = Screen::with(&many.iter().map(|(name, volume)| (name.as_str(), *volume)).collect::<Vec<_>>());
    s.app.prefs.own = true;
    s.open(false);
    for _ in 0..12 {
        s.frame(vec![E::PointerMoved(at(2, 30.0)), wheel(-1.0)]);
    }
    s.wait(0.5);
    s.right_click(at(5, 150.0));
    s.wait(0.5);
    let sheet = Rect::from_min_size(Pos2::ZERO, s.size()).shrink(ROOM);
    let last = s.texts.iter().filter(|(t, _)| t == "Monitor").map(|(_, r)| *r).next_back().unwrap();
    assert!(sheet.contains_rect(last), "{last:?} in {sheet:?}");
}

#[test]
fn the_wheel_over_the_list_under_a_row_leaves_the_programs_alone() {
    let many: Vec<(String, u8)> = (0..12).map(|i| (format!("App{i}"), 50)).collect();
    let mut s = Screen::with(&many.iter().map(|(name, volume)| (name.as_str(), *volume)).collect::<Vec<_>>());
    s.app.prefs.own = true;
    s.open(false);
    s.right_click(at(1, 150.0));
    s.wait(0.5);
    // On the drawing of one of its rows, right under the logos.
    s.frame(vec![E::PointerMoved(at(1, 30.0) + vec2(0.0, ROW / 2.0 + AROUND + OPTION * 1.5)), wheel(-1.0)]);
    assert_eq!(s.app.scroll[0], 0.0);
    // Over the logos it goes through them as ever, above that list and below it.
    s.frame(vec![E::PointerMoved(at(0, 30.0)), wheel(-1.0)]);
    assert_eq!(s.app.scroll[0], ROW);
    s.wait(0.5);
    s.frame(vec![E::PointerMoved(at(2, 30.0) + vec2(0.0, PLACES)), wheel(-1.0)]);
    assert_eq!(s.app.scroll[0], 2.0 * ROW);
}

#[test]
fn a_program_that_has_not_moved_yet_says_what_to_do() {
    let mut s = owning();
    s.app.reader.state.lock().unwrap().apps[0].late = true;
    s.frame(vec![E::PointerMoved(at(0, 150.0))]);
    s.wait(0.5);
    assert!(s.words().contains(&"Discord · restart to move"), "{:?}", s.words());
}

#[test]
fn an_output_for_each_app_is_off_until_its_switched_on() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.right_click(at(1, 150.0));
    s.wait(0.5);
    assert!(s.app.shown_at.is_none());
    s.app.open_settings(&s.ctx.clone(), settings::Section::Apps);
    s.wait(0.5);
    s.click_on("Pick an output per app");
    assert!(Kept::load(&s.app.reader.file).prefs.own);
    // What was given here goes along, so that it can be undone.
    s.app.reader.kept.lock().unwrap().given.insert("spotify.exe".into(), "b".into());
    s.click_on("Pick an output per app");
    let last = s.asked.try_iter().filter_map(|ask| if let Ask::Rules(rules) = ask { Some(rules) } else { None }).last().unwrap();
    assert_eq!((last.own, last.given.len()), (false, 1));
}

#[test]
fn a_double_click_swaps_the_two_favourites() {
    let mut s = Screen::with(THREE);
    s.tell.send(Event::Swap).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asks(), [Ask::Output("b".into())]);
    s.tell.send(Event::Swap).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asks(), [Ask::Output("a".into())]);
}

#[test]
fn swapping_never_waits_with_what_the_sound_thread_needs() {
    let mut s = Screen::with(THREE);
    let (state, kept) = (s.app.reader.state.clone(), s.app.reader.kept.clone());
    let (ready, go) = mpsc::channel();
    // As `reader::follow` does: first what's kept, and with that in hand how things are.
    let follows = std::thread::spawn(move || {
        let _kept = kept.lock().unwrap();
        ready.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        state.try_lock().is_ok()
    });
    go.recv().unwrap();
    s.app.other_side();
    assert!(follows.join().unwrap(), "each waits for the other for ever");
    assert_eq!(s.asks(), [Ask::Output("b".into())]);
}

#[test]
fn what_is_kept_out_is_not_there_right_after_a_start_either() {
    let s = Screen::with(THREE);
    let state = s.app.reader.state.lock().unwrap().clone();
    let (reader, _asked) = Reader::still(s.app.reader.file.clone(), state);
    reader.kept.lock().unwrap().prefs.hidden.insert("spotify.exe".into(), ("Spotify".into(), String::new()));
    // Started by hand it's open at once, and nothing takes the rows anew.
    let app = App::with(s.app.window, reader, mpsc::channel().1);
    assert_eq!(app.rows.iter().map(|row| row.name.as_str()).collect::<Vec<_>>(), ["Discord", "Steam"]);
}

#[cfg(windows)]
#[test]
fn a_choice_made_while_the_settings_cannot_be_opened_leaves_the_others_alone() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut s = Screen::with(THREE);
    let file = s.app.reader.file.clone();
    let mut before = Kept::default();
    (before.prefs.step, before.calls, before.hush) = (5, [("a".to_owned(), "b".to_owned())].into(), Some(mixer::mix::Hush { on: true, ..Default::default() }));
    before.save(&file).unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
    *s.app.reader.kept.lock().unwrap() = Kept::load(&file);
    s.app.prefs.numbers = false;
    s.app.keep_prefs();
    assert!(s.asks().is_empty());
    drop(held);
    assert_eq!(Kept::load(&file), before);
    // Nobody has to do anything for it: after a minute they're tried again.
    s.app.try_again(&s.ctx.clone());
    assert_eq!(s.app.prefs.step, 2, "not that soon");
    s.app.again = Instant::now();
    s.app.try_again(&s.ctx.clone());
    assert_eq!((s.app.prefs.step, s.app.prefs.numbers), (5, false));
    assert_eq!(s.asks(), [Ask::Calls(before.calls.clone()), Ask::Hushed(before.hush.clone())]);
    let now = Kept::load(&file);
    assert_eq!((&now.prefs, &now.calls, &now.hush), (&s.app.prefs, &before.calls, &before.hush));
}

#[test]
fn where_the_icon_was_pressed_is_written_down_once_it_closes() {
    let mut s = Screen::with(THREE);
    // It was pressed there before, and here nobody knows where it is.
    let before = |s: &mut Screen| {
        s.app.reader.kept.lock().unwrap().anchor = Some((7, 9));
        s.app.save();
        s.open(false);
        assert!(s.app.elsewhere && Kept::load(&s.app.reader.file).anchor == Some((7, 9)), "the popup doesn't wait for that");
    };
    let after = |s: &Screen| assert!(!s.app.elsewhere && Kept::load(&s.app.reader.file).anchor.is_none());
    before(&mut s);
    s.app.close(&s.ctx.clone());
    after(&s);
    before(&mut s);
    s.tell.send(Event::Closed).unwrap();
    s.frame(Vec::new());
    after(&s);
    // Nothing is written where nothing changed.
    std::fs::remove_file(&s.app.reader.file).unwrap();
    s.open(false);
    s.app.close(&s.ctx.clone());
    assert!(!s.app.reader.file.exists());
    // A new version opens in the same place, and reads it from there.
    before(&mut s);
    s.app.keep_place();
    after(&s);
}

#[test]
fn the_menu_can_be_opened_while_the_settings_are() {
    let mut s = Screen::with(THREE);
    s.open(true);
    let menu = s.size();
    assert_eq!(s.words(), ["Settings", "Quit"]);
    s.app.close(&s.ctx.clone());
    s.app.open_settings(&s.ctx.clone(), settings::Section::General);
    s.wait(0.5);
    assert!(s.app.settings.is_some());
    s.open(true);
    assert!(s.app.settings.is_none() && s.app.page == Page::Menu);
    assert_eq!(s.size(), menu);
    s.click_on("Settings");
    assert!(s.app.settings.is_some());
}

/// As quick as anyone can be: from the moment it's in view.
#[test]
fn the_menu_answers_at_once() {
    for early in 0..20 {
        let mut s = Screen::with(THREE);
        s.open(true);
        let row = s.texts.iter().find(|(words, _)| words == "Settings").unwrap().1.center();
        s.app.close(&s.ctx.clone());
        s.wait(0.2);
        s.tell.send(Event::Opened { menu: true }).unwrap();
        s.wait(0.1);
        s.tell.send(Event::Shown).unwrap();
        for _ in 0..early {
            s.frame(Vec::new());
        }
        s.click(row);
        assert!(s.app.settings.is_some(), "after {early} frames");
    }
}

/// Something half see-through, drawn over the end of a long name, would be a dark square there until the popup has come up.
#[test]
fn a_long_name_ends_softly_while_the_popup_comes_up() {
    let mut s = Screen::with(THREE);
    s.app.reader.state.lock().unwrap().current = Some("c".into());
    s.tell.send(Event::Opened { menu: false }).unwrap();
    s.wait(0.1);
    s.tell.send(Event::Shown).unwrap();
    let mut seen = 0;
    for _ in 0..40 {
        s.frame(Vec::new());
        let Some(end) = s.texts.iter().find(|(words, _)| words.starts_with("A very long")).map(|(_, end)| *end) else { continue };
        seen += 1;
        let paper = s.paper.draw(&s.ctx, s.size(), 1.0, Color32::WHITE);
        // From the soft end of the name to the arrow beside it there's nothing but the button.
        for y in end.top() as u32 + 1..end.bottom() as u32 - 1 {
            let dot = |x: f32| paper.get_pixel(x as u32, y).0.map(i32::from);
            let (ends, beside) = (dot(end.right() - 1.0), dot(end.right() + 2.0));
            assert!(ends.iter().zip(beside).all(|(a, b)| b - a <= 3), "{ends:?} beside {beside:?} at {y}");
        }
    }
    assert!(seen > 30);
}

#[test]
fn a_double_click_on_the_icon_swaps_and_shows_it() {
    let mut s = Screen::with(THREE);
    s.tell.send(Event::Opened { menu: false }).unwrap();
    s.frame(Vec::new());
    s.tell.send(Event::Swap).unwrap();
    s.tell.send(Event::Shown).unwrap();
    s.wait(1.0);
    assert_eq!(s.asks(), [Ask::Output("b".into())]);
    assert!(s.app.watching, "it stays open");
    // Not from one of the other pages: that has a switch of its own.
    assert_eq!(s.app.page, Page::Main);
}

#[test]
fn an_unplugged_favourite_is_left_alone() {
    let mut s = Screen::with(THREE);
    s.app.reader.state.lock().unwrap().outputs.remove(1);
    s.tell.send(Event::Swap).unwrap();
    s.frame(Vec::new());
    assert!(s.asks().is_empty());
    // One that's only switched off in Windows is there, and can't be used either.
    s.app.reader.state.lock().unwrap().outputs.push(Output { off: true, ..Output::new("b", "Desk Speakers", Kind::Speakers) });
    s.tell.send(Event::Swap).unwrap();
    s.frame(Vec::new());
    assert!(s.asks().is_empty());
}

#[test]
fn a_swap_goes_to_the_favourite_that_is_there() {
    let mut s = Screen::with(THREE);
    {
        // The headset is off, and Windows went on with something else.
        let mut state = s.app.reader.state.lock().unwrap();
        state.outputs.remove(0);
        state.current = Some("c".into());
    }
    // With the only one there in use, there's nothing to swap.
    for asks in [&[Ask::Output("b".into())][..], &[]] {
        s.tell.send(Event::Swap).unwrap();
        s.frame(Vec::new());
        assert_eq!(s.asks(), asks);
    }
}

#[test]
fn without_any_device_it_says_so() {
    let mut s = Screen::of(State::default());
    s.open(false);
    assert_eq!(s.words()[..2], ["None", "None"]);
    s.click(top(true));
    s.wait(0.5);
    assert!(s.words().contains(&"No microphone"), "{:?}", s.words());
}

#[test]
fn a_slider_can_be_pulled_turned_and_double_clicked() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.click(at(0, 56.0 + 194.0 / 2.0));
    assert_eq!(s.asks(), [Ask::Volume("discord.exe".into(), 50)]);
    // Pulled past the end, it stays there.
    s.wait(1.0);
    s.frame(vec![E::PointerMoved(at(1, 100.0)), press(at(1, 100.0), true)]);
    s.frame(vec![E::PointerMoved(at(1, 600.0) + vec2(0.0, 90.0))]);
    s.frame(vec![press(at(1, 600.0), false)]);
    assert_eq!(s.asks().last(), Some(&Ask::Volume("spotify.exe".into(), 100)));
    s.wait(1.0);
    s.frame(vec![E::PointerMoved(at(2, 200.0))]);
    s.frame(vec![wheel(-1.0)]);
    assert_eq!(s.asks(), [Ask::Volume("steam.exe".into(), 78)]);
    s.click(at(0, 100.0));
    s.click(at(0, 100.0));
    assert_eq!(s.asks().last(), Some(&Ask::Volume("discord.exe".into(), 100)));
    s.wait(1.0);
    assert!(s.asks().is_empty());
}

#[test]
fn clicking_a_logo_mutes_and_unmutes() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.click(at(1, 30.0));
    assert_eq!(s.asks(), [Ask::Mute("spotify.exe".into(), true)]);
    s.wait(0.5);
    assert!(s.words().contains(&"–") && !s.words().contains(&"28"));
    // Pointing at it says which it is.
    assert!(s.words().contains(&"Spotify"));
    s.click(at(1, 30.0));
    assert_eq!(s.asks(), [Ask::Mute("spotify.exe".into(), false)]);
}

#[test]
fn many_programs_scroll_over_their_logos() {
    let many: Vec<(String, u8)> = (0..9).map(|i| (format!("App{i}"), 10 + i)).collect();
    let mut s = Screen::with(&many.iter().map(|(name, volume)| (name.as_str(), *volume)).collect::<Vec<_>>());
    s.open(false);
    assert_eq!(s.size(), window_size(Page::Main, 6));
    assert!(s.words().contains(&"15") && !s.words().contains(&"16"));
    s.frame(vec![E::PointerMoved(at(2, 30.0))]);
    for _ in 0..9 {
        s.frame(vec![wheel(-1.0)]);
    }
    s.wait(0.5);
    assert!(s.words().contains(&"18") && !s.words().contains(&"12"), "{:?}", s.words());
    assert!(s.asks().is_empty(), "it changed a volume");
}

#[test]
fn without_programs_there_is_one_volume_for_everything() {
    let mut s = Screen::with(&[]);
    s.open(false);
    assert_eq!(s.words(), ["Headset", "Studio Headphones", "Desk Microphone", "Microphone", "All sound", "70"]);
    s.click(at(0, 56.0));
    s.click(at(0, 30.0));
    assert_eq!(s.asks(), [Ask::WholeVolume(0), Ask::WholeMute(true)]);
}

#[test]
fn rows_stay_put_while_it_is_open() {
    let mut s = Screen::with(THREE);
    s.open(false);
    {
        let mut state = s.app.reader.state.lock().unwrap();
        state.apps.reverse();
        state.apps.remove(1);
        state.apps[0].volume = 11;
    }
    s.frame(Vec::new());
    assert_eq!(s.words()[4..], ["64", "28", "11"]);
    s.open(false);
    assert_eq!(s.words()[4..], ["11", "64"]);
}



#[test]
fn words_stay_inside_and_never_cross() {
    let mut s = Screen::with(THREE);
    s.app.rows[0].name = "x".into();
    s.app.reader.state.lock().unwrap().apps[0].name = "A program with a name that goes on and on and on".into();
    s.app.reader.state.lock().unwrap().refused = true;
    for (menu, page) in [(false, Page::Main), (true, Page::Menu)] {
        s.open(menu);
        s.app.page = page;
        s.frame(vec![E::PointerMoved(at(0, 100.0))]);
        s.wait(0.5);
        if page == Page::Main {
            s.click(top(false));
            s.wait(0.5);
        }
        let sheet = Rect::from_min_size(Pos2::ZERO, s.size()).shrink(ROOM + 8.0);
        for (i, (text, rect)) in s.texts.iter().enumerate() {
            assert!(sheet.contains_rect(*rect), "{text} sticks out in {page:?}");
            assert!(s.texts[i + 1..].iter().all(|(_, other)| !other.shrink(1.0).intersects(*rect)), "{text} runs into something in {page:?}");
        }
        let window = Rect::from_min_size(Pos2::ZERO, s.size());
        assert!(window.expand(1.0).contains_rect(s.ink), "{:?} is cut off by {window:?}", s.ink);
    }
}

#[test]
fn the_knob_passes_under_the_words() {
    for (scale, names) in [1.0, 1.25, 1.5, 2.0].into_iter().flat_map(|scale| [(scale, false), (scale, true)]) {
        let state = Screen::with(THREE).app.state();
        let mut s = Screen::scaled(state, scale);
        (s.app.prefs.own, s.app.prefs.names) = (true, names);
        s.open(false);
        for (volume, late) in (0..=100).step_by(20).flat_map(|volume| [(volume, false), (volume, true)]) {
            for app in &mut s.app.reader.state.lock().unwrap().apps {
                (app.name, app.volume, app.own, app.late) = ("Jumpy Spotify".into(), volume, Some("c".into()), late);
            }
            s.frame(vec![E::PointerMoved(at(0, 150.0))]);
            s.wait(0.4);
            let (mut words, mut knob) = (None, None);
            for shape in &s.paper.shapes {
                match &shape.shape {
                    Shape::Text(t) if t.galley.text().starts_with("Jumpy") && words.is_none() => {
                        words = Some(t.visual_bounding_rect());
                        assert!(shape.clip_rect.top() <= t.visual_bounding_rect().top() + 0.3, "cut off at the top: {:?} in {:?}", t.visual_bounding_rect(), shape.clip_rect);
                    }
                    Shape::Circle(c) if c.fill == Color32::WHITE && knob.is_none() => knob = Some(Rect::from_center_size(c.center, Vec2::splat(2.0 * c.radius))),
                    _ => {}
                }
            }
            let (words, knob) = (words.unwrap(), knob.unwrap());
            // Pointed at, the knob is as big as it gets without being held.
            assert!(knob.top() - words.bottom() > -0.2, "{words:?} and {knob:?} at {volume}, {scale}, {names}");
        }
    }
}

#[test]
fn a_long_name_goes_by_while_it_is_pointed_at() {
    const LONG: &str = "A very long name for a television in the living room";
    let mut s = Screen::with(THREE);
    // What it is comes first there, and its name is under that.
    s.app.reader.state.lock().unwrap().current = Some("c".into());
    s.open(false);
    // Where all of it is, seen or not.
    let whole = |s: &Screen| s.whole.iter().find(|(text, _)| text == LONG).unwrap().1;
    let seen = |s: &Screen| s.texts.iter().find(|(text, _)| text == LONG).unwrap().1;
    let first = whole(&s);
    assert!((first.left() - seen(&s).left()).abs() < 1.0 && first.right() > seen(&s).right() + 100.0);
    assert!(s.delay > Duration::from_secs(3600), "it rests while nobody points at it");
    s.frame(vec![E::PointerMoved(top(false))]);
    s.wait(0.2);
    assert_eq!(whole(&s), first, "not at once, or every pointer on its way would set it off");
    s.wait(2.0);
    assert!(whole(&s).left() < first.left() - 20.0 && whole(&s).right() > seen(&s).right() + 20.0, "{:?}", whole(&s));
    s.wait(10.0);
    assert!((whole(&s).right() - seen(&s).right()).abs() < 1.5, "its end can be read: {:?}", whole(&s));
    assert!(s.delay > Duration::from_secs(3600), "and there it rests: {:?}", s.delay);
    s.frame(vec![E::PointerMoved(at(0, 100.0))]);
    s.wait(0.6);
    assert_eq!(whole(&s), first);
    assert!(s.delay > Duration::from_secs(3600));
    // Another device while it's pointed at begins at the front.
    s.frame(vec![E::PointerMoved(top(false))]);
    s.wait(12.0);
    s.app.reader.state.lock().unwrap().outputs[1].name = LONG.replace("television", "projector");
    s.app.reader.state.lock().unwrap().current = Some("b".into());
    s.frame(Vec::new());
    let new = s.whole.iter().find(|(text, _)| text.contains("projector")).unwrap().1;
    assert!((new.left() - first.left()).abs() < 1.0);
    // One that fits stays where it is.
    s.app.reader.state.lock().unwrap().outputs[1].name = "Desk".into();
    s.wait(0.5);
    let desk = |s: &Screen| s.whole.iter().find(|(text, _)| text == "Desk").unwrap().1;
    let first = desk(&s);
    s.wait(3.0);
    assert_eq!(desk(&s), first);
    assert!(s.delay > Duration::from_secs(3600));
}

#[test]
fn nothing_moves_once_it_has_arrived() {
    let mut s = Screen::with(THREE);
    for menu in [false, true] {
        s.open(menu);
        assert!(s.delay > Duration::from_secs(3600), "it wants another frame in {:?}", s.delay);
    }
}

#[test]
fn loudness_is_only_watched_while_it_is_open() {
    let mut s = Screen::with(THREE);
    s.open(false);
    assert_eq!(s.asked.try_iter().collect::<Vec<_>>(), [Ask::Watch(true)]);
    s.app.had_focus = true;
    s.frame(vec![E::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
    assert!(!s.app.had_focus);
    assert_eq!(s.asked.try_iter().collect::<Vec<_>>(), [Ask::Watch(false)]);
    s.open(false);
    s.click(at(0, 5.0));
    assert!(s.app.had_focus, "a click inside closed it");
    s.frame(vec![E::PointerMoved(pos2(5.0, 5.0)), E::PointerButton { pos: pos2(5.0, 5.0), button: PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
    assert!(!s.app.had_focus);
}

#[test]
fn a_slider_lets_go_when_it_closed_in_the_middle_of_a_pull() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.frame(vec![E::PointerMoved(at(0, 100.0)), press(at(0, 100.0), true)]);
    s.frame(vec![E::PointerMoved(at(0, 150.0))]);
    assert!(!s.asks().is_empty());
    // Another window takes the focus, and the button is let go over there.
    s.app.opened -= Duration::from_secs(1);
    s.focused = false;
    s.frame(vec![E::WindowFocused(false)]);
    assert!(!s.app.watching, "it should have closed");
    s.focused = true;
    s.asks();
    s.open(false);
    s.frame(vec![E::PointerMoved(at(0, 220.0))]);
    s.frame(vec![E::PointerMoved(at(0, 90.0))]);
    assert_eq!(s.asks(), []);
    s.click(at(0, 56.0));
    assert_eq!(s.asks(), [Ask::Volume("discord.exe".into(), 0)]);
}

#[test]
fn nothing_has_the_focus_when_it_opens_again() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.key(Key::Tab, Default::default());
    assert!(s.ctx.memory(|m| m.focused()).is_some());
    s.open(false);
    assert_eq!(s.ctx.memory(|m| m.focused()), None);
}

#[test]
fn a_wheel_that_turns_by_a_little_at_a_time_counts_too() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.frame(vec![E::PointerMoved(at(0, 200.0))]);
    for _ in 0..8 {
        s.frame(vec![wheel(0.125)]);
    }
    assert_eq!(s.asks().last(), Some(&Ask::Volume("discord.exe".into(), 66)));
    s.frame(vec![wheel(-0.5)]);
    assert_eq!(s.asks(), [Ask::Volume("discord.exe".into(), 65)]);
}

#[test]
fn between_two_rows_the_wheel_turns_only_one() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.frame(vec![E::PointerMoved(pos2(ROOM + 200.0, ROOM + MARGIN + SWITCH + ABOVE + ROW))]);
    s.frame(vec![wheel(1.0)]);
    assert_eq!(s.asks(), [Ask::Volume("spotify.exe".into(), 30)]);
}

#[test]
fn the_icon_goes_along_without_waiting_for_windows() {
    let mut s = Screen::with(THREE);
    s.tell.send(Event::Swap).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.app.reader.on_the_bar(), Some((Kind::Speakers, "Desk Speakers · Speakers".into())));
    // Windows said no.
    s.app.reader.state.lock().unwrap().current = Some("a".into());
    s.app.reader.follow();
    assert_eq!(s.app.reader.on_the_bar(), Some((Kind::Headset, "Headset · Studio Headphones".into())));
}

#[test]
fn rows_are_fresh_until_somebody_sees_them() {
    let mut s = Screen::with(THREE);
    s.tell.send(Event::Opened { menu: false }).unwrap();
    s.frame(Vec::new());
    // Only now the sound thread has looked again. Two of them stopped long ago.
    s.app.reader.state.lock().unwrap().apps.truncate(1);
    s.tell.send(Event::Shown).unwrap();
    s.wait(1.0);
    assert_eq!(s.words(), ["Headset", "Studio Headphones", "Desk Microphone", "Microphone", "64"]);
}

#[test]
fn the_keyboard_gets_to_every_program() {
    let many: Vec<(String, u8)> = (0..9).map(|i| (format!("App{i}"), 10 + i)).collect();
    let mut s = Screen::with(&many.iter().map(|(name, volume)| (name.as_str(), *volume)).collect::<Vec<_>>());
    s.open(false);
    // Both halves and the drawings in them, then a logo and a slider for each.
    for _ in 0..4 + 9 * 2 {
        s.key(Key::Tab, Default::default());
    }
    s.wait(0.5);
    assert!(s.words().contains(&"18") && !s.words().contains(&"12"), "{:?}", s.words());
    s.key(Key::ArrowRight, Default::default());
    assert_eq!(s.asks(), [Ask::Volume("app8.exe".into(), 20)]);
    for _ in 0..8 * 2 {
        s.key(Key::Tab, egui::Modifiers::SHIFT);
    }
    s.wait(0.5);
    assert!(s.words().contains(&"10") && !s.words().contains(&"16"), "{:?}", s.words());
    // Opened again, it starts at the top without moving there.
    s.app.scroll[0] = 3.0 * ROW;
    s.wait(0.5);
    s.tell.send(Event::Opened { menu: false }).unwrap();
    s.frame(Vec::new());
    assert_eq!(motion::follow(&s.ctx, scrolled(0), 0.0, motion::QUICK), 0.0);
}

/// 1920 x 1080 at 200%, 1366 x 768 at 150% and at 125%, with Windows' own bar.
#[test]
fn on_a_low_screen_a_list_and_eight_programs_fit() {
    for (scale, free) in [(2.0, 1080 - 96 - 32), (1.5, 768 - 72 - 24), (1.25, 768 - 60 - 20)] {
        for whole in [false, true] {
            let names = ["Discord", "Spotify", "Steam", "Chrome", "Zoom", "Slack", "Vlc", "Starfall"];
            let mut s = Screen::scaled(pictures::made_up(&names.map(|name| (name, 50))), scale);
            (s.app.prefs.rows, s.app.prefs.own, s.app.prefs.whole, s.app.prefs.names) = (8, true, whole, true);
            s.open(false);
            s.app.free = free;
            s.wait(0.5);
            let low = |s: &Screen, what: &str| {
                let high = (s.size().y - 2.0 * ROOM) * scale;
                assert!(high <= free as f32 + 1.0, "{what} is {high} high, with room for {free} at {scale}");
            };
            low(&s, "closed");
            let many = s.app.many();
            for input in [false, true] {
                s.click(top(input));
                for _ in 0..12 {
                    s.wait(0.03);
                    low(&s, "a list that opens");
                }
                s.wait(0.5);
                assert!(s.app.choices(&s.app.state(), input) >= 2);
                s.key_escape();
                for _ in 0..12 {
                    s.wait(0.03);
                    low(&s, "a list that closes");
                }
                s.wait(0.5);
            }
            // All the programs are back, and the lowest one's own list comes into view with its row.
            assert_eq!((s.app.many(), s.app.tuck), (many, 0.0));
            s.app.scroll[0] = 1000.0;
            s.wait(0.5);
            let last = s.texts.iter().find(|(text, _)| text == "Starfall").unwrap().1.center();
            s.right_click(last);
            for _ in 0..12 {
                s.wait(0.03);
                low(&s, "a program's own list");
            }
            s.wait(0.5);
            assert!(s.words().contains(&"Starfall") && s.words().contains(&"Same as the rest"), "{:?}", s.words());
            assert!(s.app.places(&s.app.state()) >= LEAST);
            s.key_escape();
            s.wait(1.0);
            low(&s, "closed again");
        }
    }
}

#[test]
fn more_outputs_than_fit_scroll() {
    let outputs = (0..20).map(|i| Output::new(&format!("o{i}"), &format!("Output {i}"), Kind::Speakers)).collect();
    let mut s = Screen::of(State { outputs, current: Some("o3".into()), ..Default::default() });
    for (free, rows) in [(900, CHOICES), (270, 3)] {
        s.open(false);
        s.app.free = free;
        s.click(top(false));
        s.wait(0.5);
        assert!(s.size().y - 2.0 * ROOM <= free as f32, "it's {} high", s.size().y);
        assert_eq!(s.app.choices(&s.app.state(), false), rows);
        assert!(s.words().contains(&"Output 0") && !s.words().contains(&"Output 19"));
        // The bar that says there's more has to be inside of what's drawn there.
        let bar = |shape: &Shape| if let Shape::Rect(bar) = shape && (bar.rect.width() - 3.0).abs() < 0.01 { Some(bar.rect) } else { None };
        assert!(s.paper.shapes.iter().any(|one| bar(&one.shape).is_some_and(|bar| one.clip_rect.contains_rect(bar))), "nothing says that there's more");
        s.frame(vec![E::PointerMoved(choice_at(1)), wheel(-30.0)]);
        s.wait(0.5);
        assert!(s.words().contains(&"Output 19") && !s.words().contains(&"Output 0"));
        let last = s.texts.iter().find(|(text, _)| text == "Output 19").unwrap().1.center();
        s.click(last);
        assert_eq!(s.asks(), [Ask::Output("o19".into())]);
        s.app.reader.state.lock().unwrap().current = Some("o3".into());
    }
}

#[test]
fn loudness_does_not_ask_for_every_picture_the_screen_can_show() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.app.reader.state.lock().unwrap().apps[0].peak = 0.5;
    s.frame(Vec::new());
    assert!(s.delay >= Duration::from_millis(10) && s.delay < Duration::from_millis(20), "{:?}", s.delay);
    s.wait(0.5);
    assert!(s.delay > Duration::from_secs(3600));
}

#[test]
fn loudness_that_is_not_shown_asks_for_no_picture() {
    let mut s = Screen::with(THREE);
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let to = asked.clone();
    s.ctx.set_request_repaint_callback(move |ask| to.lock().unwrap().push(ask.delay));
    // What the sound thread does, thirty times a second while something plays.
    let louder = |s: &mut Screen, loud: bool, menu: bool| {
        s.app.prefs.loud = loud;
        s.open(menu);
        asked.lock().unwrap().clear();
        wake(&s.ctx, true, &s.app.lively);
        let often = std::mem::take(&mut *asked.lock().unwrap()).len();
        wake(&s.ctx, false, &s.app.lively);
        assert!(!asked.lock().unwrap().is_empty(), "anything else is always drawn");
        often
    };
    assert_eq!([louder(&mut s, true, false), louder(&mut s, false, false), louder(&mut s, true, true), louder(&mut s, true, false)], [1, 0, 0, 1]);
}

#[test]
fn focus_lost_right_after_opening_is_looked_at_again() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.app.opened = Instant::now();
    s.focused = false;
    s.frame(vec![E::WindowFocused(false)]);
    s.frame(Vec::new());
    s.frame(Vec::new());
    assert!(s.app.watching && s.delay < Duration::from_millis(550), "{:?}", s.delay);
    s.app.opened -= Duration::from_secs(1);
    s.frame(Vec::new());
    assert!(!s.app.watching);
}

#[test]
fn a_click_on_the_icon_that_closes_it_stops_the_watching() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.asked.try_iter().for_each(drop);
    s.tell.send(Event::Closed).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asked.try_iter().collect::<Vec<_>>(), [Ask::Watch(false)]);
}

#[test]
fn a_logo_is_made_again_only_when_it_has_to_be() {
    let mut s = Screen::with(THREE);
    s.open(false);
    let of = |key: &str, path: &str| Row { path: path.into(), key: key.into(), ..s.app.rows[0].clone() };
    let (known, unknown, found) = (of("discord.exe", ""), of("explorer.exe", ""), of("explorer.exe", "C:\\Windows\\explorer.exe"));
    let ctx = s.ctx.clone();
    let first = s.app.logo(&ctx, &known).unwrap();
    assert_eq!(s.app.logo(&ctx, &known).unwrap().id(), first.id());
    // Another screen, with everything bigger. The small one isn't kept.
    ctx.set_pixels_per_point(2.0);
    s.frame(Vec::new());
    let big = s.app.logo(&ctx, &known).unwrap();
    assert_eq!((first.resolution(), big.resolution()), ([25; 2], [50; 2]));
    assert_eq!(s.app.logos.len(), 3);
    // There's nothing to find without a path, but with one there is.
    assert!(s.app.logo(&ctx, &unknown).is_none());
    // A test on Linux has no programs with logos around.
    assert!(!cfg!(windows) || s.app.logo(&ctx, &found).is_some());
    assert!(s.app.logo(&ctx, &unknown).is_none());
    s.open(false);
    assert!(!s.app.logos.contains_key("explorer.exe"), "it should be tried again");
}

#[test]
fn a_screen_reader_hears_how_far_a_slider_goes() {
    let mut s = Screen::with(THREE);
    s.open(false);
    let told = s.told.take().unwrap();
    let mut sliders: Vec<_> = told.nodes.iter().map(|(_, node)| node).filter(|node| node.role() == egui::accesskit::Role::Slider).map(|node| (node.numeric_value(), node.min_numeric_value(), node.max_numeric_value())).collect();
    sliders.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(sliders, [28.0, 64.0, 80.0].map(|volume| (Some(volume), Some(0.0), Some(100.0))));
}

#[test]
fn ctrl_and_plus_leave_its_size_alone() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.key(Key::Plus, egui::Modifiers::COMMAND);
    s.wait(0.1);
    assert_eq!(s.ctx.zoom_factor(), 1.0);
}

#[test]
fn a_row_stays_put_when_pointed_at() {
    let mut s = Screen::with(THREE);
    s.open(false);
    let numbers = |s: &Screen| s.texts.iter().filter(|(t, _)| t.parse::<u8>().is_ok()).cloned().collect::<Vec<_>>();
    let before = numbers(&s);
    s.frame(vec![E::PointerMoved(at(1, 150.0))]);
    for _ in 0..20 {
        s.frame(Vec::new());
        assert_eq!(numbers(&s), before);
    }
    // The name is there, over the slider's knob and at most a hair over its own row.
    let name = s.texts.iter().find(|(t, _)| t == "Spotify").expect("no name").1;
    let middle = at(1, 0.0).y;
    assert!(name.min.y >= middle - ROW / 2.0 - 1.0 && name.max.y <= middle - KNOB - 0.5, "{name:?} {middle}");
}

fn settings(section: settings::Section) -> Screen {
    let mut s = Screen::with(THREE);
    s.open(true);
    s.click_on("Settings");
    assert!(s.app.settings.is_some() && !s.app.watching);
    s.app.open_settings(&s.ctx.clone(), section);
    s.wait(0.5);
    s
}

#[test]
fn a_favourite_is_chosen_in_the_settings_and_kept() {
    let mut s = settings(settings::Section::Devices);
    s.click_on("Favourite 2");
    s.click_on("Monitor");
    assert_eq!(s.app.reader.kept.lock().unwrap().switch[1].as_ref().unwrap().id, "c");
    assert_eq!(Kept::load(&s.app.reader.file).switch[1].as_ref().unwrap().id, "c");
    s.app.close(&s.ctx.clone());
    s.tell.send(Event::Swap).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asks(), [Ask::Output("c".into())]);
}

#[test]
fn any_of_many_outputs_can_be_a_favourite() {
    let mut s = settings(settings::Section::Devices);
    s.app.reader.state.lock().unwrap().outputs.extend((0..14).map(|at| Output::new(&format!("more {at}"), &format!("Output {at}"), Kind::Speakers)));
    s.click_on("Favourite 2");
    s.wait(0.5);
    assert!(!s.words().contains(&"Output 13"), "there are more than fit");
    s.frame(vec![E::PointerMoved(s.texts.iter().filter(|(t, _)| t == "Output 2").last().unwrap().1.center())]);
    s.frame(vec![wheel(-20.0)]);
    s.wait(0.5);
    assert_eq!(s.app.scroll[0], 0.0, "what's behind it stays where it is");
    s.click_on("Output 13");
    assert_eq!(s.app.reader.kept.lock().unwrap().switch[1].as_ref().unwrap().id, "more 13");
    // Next time that one is in view from the start.
    s.wait(0.5);
    s.click_on("Favourite 2");
    s.frame(Vec::new());
    assert!(s.told.as_ref().unwrap().nodes.iter().any(|(_, node)| node.role() == egui::accesskit::Role::RadioButton && node.label().is_some_and(|label| label.starts_with("Output 13"))));
}

#[test]
fn the_keyboard_only_gets_to_what_is_open_over_a_page() {
    let mut s = settings(settings::Section::Devices);
    // What has the focus, by what a screen reader is told.
    let on = |s: &Screen| {
        let told = s.told.as_ref().unwrap();
        told.nodes.iter().find(|(id, _)| *id == told.focus).and_then(|(_, node)| node.label().map(str::to_owned)).unwrap_or_default()
    };
    let tab = |s: &mut Screen| {
        s.key(Key::Tab, Default::default());
        on(s)
    };
    let all: Vec<String> = (0..20).map(|_| tab(&mut s)).collect();
    assert!(all.iter().all(|name| !name.is_empty()), "nobody knows what one of these is: {all:?}");
    assert!((0..30).any(|_| tab(&mut s).starts_with("Favourite 2")));
    s.key(Key::Enter, Default::default());
    s.wait(0.3);
    // It begins at the one it is, and stays in there.
    let mut went = vec![on(&s)];
    went.extend((0..3).map(|_| tab(&mut s)));
    assert_eq!(went, ["Desk Speakers Speakers", "Monitor A very long name for a television in the living room", "Headset Studio Headphones", "Desk Speakers Speakers"]);
    s.key(Key::Tab, Default::default());
    s.key(Key::Enter, Default::default());
    assert_eq!(s.app.reader.kept.lock().unwrap().switch[1].as_ref().unwrap().id, "c");
    // Back to where it was opened, also after Escape.
    s.wait(0.3);
    assert!(on(&s).starts_with("Favourite 2"), "{}", on(&s));
    s.key(Key::Enter, Default::default());
    s.wait(0.3);
    s.key(Key::Escape, Default::default());
    s.wait(0.3);
    assert!(on(&s).starts_with("Favourite 2"), "{}", on(&s));
    // A device's name is typed right away.
    assert!((0..30).any(|_| tab(&mut s).starts_with("Desk Speakers")));
    s.key(Key::Enter, Default::default());
    s.wait(0.3);
    s.frame(vec![E::Text("Kitchen".into())]);
    assert_eq!(s.app.prefs.called["b"], "Kitchen");
}

#[test]
fn a_device_gets_another_name_and_drawing_and_leaves_the_list() {
    let mut s = settings(settings::Section::Devices);
    s.click_on("Desk Speakers");
    s.click(s.texts.iter().filter(|(t, _)| t == "Desk Speakers").last().unwrap().1.center());
    s.frame(vec![E::Text("Kitchen".into())]);
    s.click_on("Earbuds");
    s.click_on("In the list");
    let prefs = s.app.prefs.clone();
    assert_eq!((prefs.called["b"].as_str(), prefs.drawn["b"], prefs.away.contains("b")), ("Kitchen", Kind::Earbuds, true));
    assert_eq!(Kept::load(&s.app.reader.file).prefs, prefs);
    // Escape closes that first, and then the window.
    s.key(Key::Escape, Default::default());
    assert!(s.app.settings.is_some());
    s.key(Key::Escape, Default::default());
    assert!(s.app.settings.is_none());
    s.open(false);
    s.click(top(false));
    s.wait(0.5);
    assert!(!s.words().contains(&"Kitchen") && !s.words().contains(&"Desk Speakers"), "{:?}", s.words());
}

#[test]
fn a_click_beside_what_is_open_only_closes_that() {
    let mut s = settings(settings::Section::Devices);
    s.click_on("Desk Speakers");
    assert!(s.words().contains(&"In the list"));
    // Right on something else to press.
    let there = s.texts.iter().find(|(t, _)| t == "General").unwrap().1.center();
    s.click(there);
    s.wait(0.3);
    assert!(!s.words().contains(&"In the list") && s.app.settings.as_ref().unwrap().section == settings::Section::Devices);
}

#[test]
fn a_program_is_kept_out_of_the_popup_and_comes_back() {
    let mut s = settings(settings::Section::Apps);
    s.click_on("Spotify");
    s.app.close(&s.ctx.clone());
    s.open(false);
    assert_eq!(s.words()[4..], ["64", "80"]);
    // It isn't playing any more, and is still there to be brought back.
    s.app.reader.state.lock().unwrap().apps.remove(1);
    s.app.open_settings(&s.ctx.clone(), settings::Section::Apps);
    s.wait(0.5);
    s.click_on("Spotify");
    assert!(s.app.prefs.hidden.is_empty());
}

#[test]
fn a_taskbar_kept_out_by_hand_before_is_not_offered_any_more() {
    let mut s = settings(settings::Section::Apps);
    s.app.prefs.hidden.insert("smooth.exe".into(), ("Smooth".into(), String::new()));
    s.app.prefs.hidden.insert("vlc.exe".into(), ("Vlc".into(), String::new()));
    s.wait(0.5);
    assert!(s.words().contains(&"Vlc") && !s.words().contains(&"Smooth"), "{:?}", s.words());
}

#[test]
fn a_shortcut_is_pressed_to_be_set() {
    let both = egui::Modifiers { ctrl: true, alt: true, ..Default::default() };
    let mut s = settings(settings::Section::General);
    s.click_on("Mute microphone");
    s.key(Key::M, egui::Modifiers { ctrl: true, ..Default::default() });
    s.wait(0.1);
    assert!(s.app.prefs.keys[2].is_none() && s.words().contains(&"Hold two of Ctrl, Alt and Shift"), "{:?}", s.words());
    s.key(Key::M, both);
    s.wait(0.1);
    assert_eq!(s.app.prefs.keys, [None, None, Some((3, 0x4D))]);
    // Each on a key of its own.
    assert!(["Ctrl", "Alt", "M"].iter().all(|key| s.words().contains(key)), "{:?}", s.words());
    // The same keys for something else are taken from the first.
    s.click_on("Swap output");
    s.key(Key::M, both);
    assert_eq!(s.app.prefs.keys, [None, Some((3, 0x4D)), None]);
    s.tell.send(Event::Refused(1)).unwrap();
    s.wait(0.1);
    assert!(s.words().contains(&"Another app has these keys"));
    s.click_on("No shortcut: Swap output");
    assert_eq!(s.app.prefs.keys, [None; 3]);
    s.tell.send(Event::Keys(2)).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asks(), [Ask::TalkMute(true)]);
    assert_eq!(s.app.reader.on_the_bar(), Some((Kind::Mic, "Microphone muted".into())));
}

/// With Shift or AltGr held, a digit's key is known by the sign that's on it as well: "!" on an American keyboard, "{" on a German one.
#[test]
fn a_shortcut_can_be_a_digit_whatever_else_is_on_that_key() {
    let mut s = settings(settings::Section::General);
    let (shift, alt) = (egui::Modifiers { ctrl: true, shift: true, ..Default::default() }, egui::Modifiers { ctrl: true, alt: true, ..Default::default() });
    for (sign, digit, modifiers, says) in [(Key::Exclamationmark, Key::Num1, shift, "Ctrl + Shift + 1"), (Key::OpenCurlyBracket, Key::Num7, alt, "Ctrl + Alt + 7")] {
        s.click_on("Mute microphone");
        s.frame(vec![E::Key { key: sign, physical_key: Some(digit), pressed: true, repeat: false, modifiers }]);
        s.wait(0.1);
        assert!(says.split(" + ").all(|key| s.words().contains(&key)), "{:?}", s.words());
    }
    // On the keys to the right, without their numbers, it's something else.
    s.click_on("Mute microphone");
    s.frame(vec![E::Key { key: Key::End, physical_key: Some(Key::Num1), pressed: true, repeat: false, modifiers: shift }]);
    s.wait(0.1);
    assert!(s.words().contains(&"Press the keys") && s.app.prefs.keys[2] == Some((3, 0x37)), "{:?}", s.words());
}

#[test]
fn shortcuts_work_again_once_someone_goes_elsewhere_instead_of_pressing_new_ones() {
    let mut s = settings(settings::Section::General);
    s.click_on("Swap output");
    s.wait(0.5);
    assert!(s.app.settings.as_ref().unwrap().listening(), "it waits as long as the window is in front");
    s.focused = false;
    s.frame(vec![E::WindowFocused(false)]);
    s.wait(0.1);
    assert!(!s.app.settings.as_ref().unwrap().listening() && s.words().contains(&"Off"), "{:?}", s.words());
}

#[test]
fn the_drawings_at_the_top_mute_without_opening_a_list() {
    let mut s = Screen::with(&[("Discord", 64)]);
    s.open(false);
    let y = ROOM + MARGIN + SWITCH / 2.0;
    let (out, talk) = (pos2(ROOM + MARGIN + 20.0, y), pos2(WIDTH / 2.0 + ROOM + BESIDE / 2.0 + 20.0, y));
    let muted = |s: &Screen| { let state = s.app.reader.state.lock().unwrap(); (state.whole.muted, state.talk.muted) };
    for (at, now, ask) in [(talk, (false, true), Ask::TalkMute(true)), (out, (true, true), Ask::WholeMute(true)), (talk, (true, false), Ask::TalkMute(false)), (out, (false, false), Ask::WholeMute(false))] {
        s.click(at);
        s.wait(0.5);
        assert_eq!((muted(&s), s.app.list), (now, None));
        assert_eq!(s.asks(), [ask]);
        assert_eq!(s.words().iter().filter(|word| **word == "Muted").count(), usize::from(now.0) + usize::from(now.1));
    }
    assert_eq!(s.delay, Duration::MAX);
    // Right beside it, the list opens as ever.
    s.click(talk + vec2(22.0, 0.0));
    s.wait(0.5);
    assert_eq!((muted(&s), s.app.list), ((false, false), Some(true)));
    // While it's open the drawing still only mutes.
    s.click(talk);
    s.wait(0.5);
    assert_eq!((muted(&s), s.app.list), ((false, true), Some(true)));
}

#[test]
fn without_a_microphone_its_drawing_is_part_of_the_button() {
    let mut s = Screen::of(State::default());
    s.open(false);
    for (input, left) in [(false, MARGIN), (true, WIDTH / 2.0 + BESIDE / 2.0)] {
        s.click(pos2(ROOM + left + 20.0, ROOM + MARGIN + SWITCH / 2.0));
        s.wait(0.5);
        assert_eq!(s.app.list, Some(input));
        assert!(s.asks().is_empty());
    }
}

#[test]
fn a_screen_reader_hears_what_stands_behind_a_line() {
    let mut s = settings(settings::Section::General);
    let says = |s: &mut Screen, what: &str| {
        s.frame(Vec::new());
        assert!(s.told.as_ref().unwrap().nodes.iter().any(|(_, node)| node.label() == Some(what)), "nobody said {what}");
    };
    s.app.prefs.keys[0] = Some((3, 0x4D));
    says(&mut s, "Open Mixer: Ctrl + Alt + M");
    says(&mut s, "Swap output: Off");
    s.app.taken[0] = true;
    says(&mut s, "Open Mixer: Ctrl + Alt + M is taken");
    s.click_on("Swap output");
    says(&mut s, "Swap output: Press the keys");
    s.key(Key::M, Default::default());
    says(&mut s, "Swap output: Hold two of Ctrl, Alt and Shift");
    s.click_on("Reset settings");
    says(&mut s, "Reset settings: Press again");
}

#[test]
fn everything_goes_back_only_when_asked_twice() {
    let mut s = settings(settings::Section::General);
    s.click_on("Double-click the icon to swap");
    assert!(!s.app.prefs.swap);
    s.app.close(&s.ctx.clone());
    s.tell.send(Event::Swap).unwrap();
    s.frame(Vec::new());
    assert!(s.asks().is_empty());
    s.app.open_settings(&s.ctx.clone(), settings::Section::General);
    s.click_on("Reset settings");
    assert!(!s.app.prefs.swap);
    s.click_on("Reset settings");
    assert_eq!(s.app.prefs, Prefs::default());
}

#[test]
fn the_popup_is_the_way_the_settings_say() {
    let mut s = settings(settings::Section::Popup);
    for what in ["Always", "4", "Volume for all sound", "Show numbers", "Scroll wheel step 10", "Close after choosing"] {
        s.click_on(what);
    }
    s.app.close(&s.ctx.clone());
    s.open(false);
    assert_eq!(s.words()[4..], ["All sound", "Discord", "Spotify", "Steam"]);
    s.frame(vec![E::PointerMoved(at(1, 150.0)), wheel(-1.0)]);
    assert_eq!(s.asks(), [Ask::Volume("discord.exe".into(), 54)]);
    s.click(top(false));
    s.wait(0.5);
    assert!(s.app.watching);
    s.click(choice_at(1));
    assert!(!s.app.watching, "it should have closed");
}

#[test]
fn the_settings_fit_and_rest() {
    use settings::Section::*;
    for section in [Devices, Apps, Popup, General, About] {
        let mut s = settings(section);
        s.wait(0.5);
        assert!(s.delay > Duration::from_secs(3600), "{section:?} wants another frame in {:?}", s.delay);
        let window = Rect::from_min_size(Pos2::ZERO, settings::SETTINGS).shrink(12.0);
        for (i, (text, rect)) in s.texts.iter().enumerate() {
            assert!(window.contains_rect(*rect), "{text} sticks out in {section:?}");
            assert!(s.texts[i + 1..].iter().all(|(_, other)| !other.shrink(1.0).intersects(*rect)), "{text} runs into something in {section:?}");
        }
    }
}

#[test]
fn on_a_low_screen_all_of_the_settings_are_smaller() {
    // As high as a usual screen at 200%, without its bar.
    const LOW: (i32, i32) = (1920, 984);
    let mut s = Screen::scaled(State::default(), 2.0);
    s.app.room = |_| Some(LOW);
    s.open(true);
    assert_eq!(s.ctx.pixels_per_point(), 2.0);
    s.click_on("Settings");
    s.wait(0.5);
    let size = settings::SETTINGS * s.ctx.pixels_per_point();
    assert!(size.y <= LOW.1 as f32 + 0.5 && size.y > LOW.1 as f32 - 2.0, "{size}");
    assert!(s.delay > Duration::from_secs(3600), "it settles at that");
    // On a screen with room for it they're as big as ever, and so is the popup.
    s.app.room = |_| Some((3840, 2064));
    s.wait(0.1);
    assert_eq!(s.ctx.pixels_per_point(), 2.0);
    s.app.room = |_| Some(LOW);
    s.wait(0.1);
    s.app.close(&s.ctx.clone());
    s.open(false);
    assert_eq!(s.ctx.pixels_per_point(), 2.0);
}

#[test]
fn the_settings_rest_with_the_keyboard_on_a_row_and_the_wheel_still_works() {
    let mut s = settings(settings::Section::Devices);
    s.app.reader.state.lock().unwrap().outputs.extend((0..9).map(|at| Output::new(&format!("more {at}"), &format!("Output {at}"), Kind::Speakers)));
    assert!((0..30).any(|_| {
        s.key(Key::Tab, Default::default());
        s.ctx.memory(|m| m.focused()) == Some(Id::unique(("device", "a")))
    }));
    s.wait(0.5);
    assert!(s.delay > Duration::from_secs(3600), "it wants another frame in {:?}", s.delay);
    let row = s.texts.iter().filter(|(t, _)| t == "Desk Speakers").last().unwrap().1.center();
    s.frame(vec![E::PointerMoved(row), wheel(-3.0)]);
    s.wait(0.5);
    assert!(s.app.scroll[0] > 0.0);
}

#[test]
fn sounds_are_off_until_somebody_turns_them_on() {
    let mut s = settings(settings::Section::General);
    s.tell.send(Event::Keys(2)).unwrap();
    s.frame(Vec::new());
    assert!(s.app.rung.is_empty());
    s.click_on("Sounds Quiet");
    assert_eq!((s.app.prefs.sounds, s.app.rung.as_slice()), (1, &[Chime::Swap][..]));
    s.app.rung.clear();
    s.app.close(&s.ctx.clone());
    s.open(false);
    s.click(at(0, 24.0));
    s.click(at(0, 24.0));
    s.tell.send(Event::Keys(1)).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.app.rung, [Chime::Mute, Chime::Unmute, Chime::Swap]);
    // Letting go of everything's volume says how loud that is; a program's says nothing.
    s.app.rung.clear();
    s.click(at(0, 100.0));
    s.wait(1.0);
    s.click(top(false));
    s.wait(0.5);
    let foot = s.app.drawer - AROUND - ROW / 2.0;
    s.click(pos2(ROOM + 150.0, ROOM + MARGIN + SWITCH + foot));
    assert_eq!(s.app.rung, [Chime::Level]);
}

#[test]
fn a_slider_glides_and_is_never_behind_the_pointer() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.frame(vec![E::PointerMoved(at(0, 150.0))]);
    s.wait(0.5);
    s.frame(vec![wheel(5.0)]);
    // The number is right at once, and the knob is on its way.
    s.frame(Vec::new());
    assert!(s.words().contains(&"74") && s.delay < Duration::from_millis(20));
    s.wait(0.5);
    assert!(s.delay > Duration::from_secs(3600));
}

#[test]
fn a_popup_without_the_focus_goes_when_someone_clicks_beside_it() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.asked.try_iter().for_each(drop);
    s.tell.send(Event::Beside).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asked.try_iter().collect::<Vec<_>>(), [Ask::Watch(false)], "it closed");
    // The settings are an ordinary window, and stay.
    let mut s = settings(settings::Section::Devices);
    s.tell.send(Event::Beside).unwrap();
    s.wait(0.2);
    assert!(s.app.settings.is_some());
}

/// A new version, as if it had been found.
pub fn found(s: &Screen, stage: Stage) {
    s.app.updates.pretend("9.8.7", &["Remembers each headset", "Opens quicker"], stage);
}

#[test]
fn a_new_version_is_told_about_on_the_corner() {
    let mut s = opened();
    let (words, size) = (s.words().len(), s.size());
    found(&s, Stage::Found);
    s.wait(0.5);
    // Only the badge: the popup keeps its size and its words.
    assert_eq!((s.words().len(), s.size()), (words, size));
    assert!(s.delay > Duration::from_secs(3600), "it rests");
    // The half of it that's outside the popup counts as well, and doesn't close it.
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    s.click(sheet.right_top() + vec2(2.0, -2.0));
    s.wait(0.5);
    assert_eq!(s.words(), ["Mixer 9.8.7", "Remembers each headset", "Opens quicker", "Later", "Update"]);
    s.click_on("Update");
    assert_eq!(s.app.updates.stage(), Stage::Getting(0));
    for (stage, words) in [
        (Stage::Getting(62), &["Getting 9.8.7", "62%", "Stop"][..]),
        (Stage::Ready, &["Got 9.8.7", "Waits until it’s free", "Stop"]),
        (Stage::Starting, &["Starting 9.8.7", "One moment"]),
        (Stage::Trouble("It didn’t start. The old one is back".into()), &["Didn’t update", "It didn’t start. The old one is back", "Later", "Again"]),
        (Stage::Done, &["Mixer is up to date", "This is the new version", "OK"]),
    ] {
        found(&s, stage.clone());
        s.wait(0.5);
        assert_eq!(s.words(), words);
        assert!(s.delay > Duration::from_secs(3600), "{stage:?} wants another frame");
        let sheet = Rect::from_min_size(Pos2::ZERO, s.size()).shrink(ROOM + 7.0);
        assert!(s.texts.iter().all(|(_, rect)| sheet.contains_rect(*rect)), "{stage:?} sticks out");
    }
    // Once it's been read that it's up to date, that goes.
    s.click_on("OK");
    s.wait(0.5);
    assert_ne!(s.app.updates.stage(), Stage::Done);
    assert_eq!((s.app.page, s.size()), (Page::Main, size));
}

/// The badge goes, and it can still be had from the menu and from the About page.
#[test]
fn later_leaves_it_one_press_away() {
    let mut s = opened();
    let size = s.size();
    found(&s, Stage::Found);
    s.wait(0.5);
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    s.click(sheet.right_top() + vec2(2.0, -2.0));
    s.wait(0.5);
    s.click_on("Later");
    s.wait(0.5);
    assert_eq!((s.app.updates.stage(), s.app.page, s.size()), (Stage::Quiet, Page::Main, size));
    assert!(!s.app.updates.dot());
    let sheet = Rect::from_min_size(Pos2::ZERO, size).shrink(ROOM);
    assert!(!notice::on_badge(&s.app.updates, sheet, sheet.right_top()));
    s.open(true);
    assert_eq!(s.words()[0], "Update to 9.8.7");
    s.click_on("Update to 9.8.7");
    s.wait(0.5);
    assert_eq!((s.app.updates.stage(), s.app.page), (Stage::Getting(0), Page::News));
    // Stopped, it's as left alone as before.
    s.click_on("Stop");
    found(&s, Stage::Quiet);
    s.wait(0.5);
    assert!(s.words().contains(&"Update") && s.words().contains(&"Later"));
    s.app.open_settings(&s.ctx.clone(), settings::Section::About);
    s.wait(0.5);
    assert!(s.words().contains(&"Mixer 9.8.7") && s.words().contains(&"Update"), "{:?}", s.words());
    // Escape goes back to the popup first.
    s.app.close(&s.ctx.clone());
    s.open(false);
    s.app.page = Page::News;
    s.wait(0.3);
    s.key(Key::Escape, Default::default());
    assert_eq!(s.app.page, Page::Main);
}

/// The bar and Alt + F4 can ask for it, also when nothing is drawn.
#[test]
fn closing_a_window_leaves_mixer_running() {
    let mut s = opened();
    for big in [false, true] {
        if big {
            s.app.open_settings(&s.ctx.clone(), settings::Section::General);
        }
        let mut input = RawInput::default();
        input.viewports.entry(input.viewport_id).or_default().events.push(egui::ViewportEvent::Close);
        let out = s.ctx.clone().run_logic(&input, |ctx| s.app.asked_to_close(ctx));
        assert!(out.viewport_commands.values().flatten().any(|command| *command == egui::ViewportCommand::CancelClose), "all of Mixer would end");
        assert!(s.app.settings.is_none());
    }
}

fn opened() -> Screen {
    let mut s = Screen::with(THREE);
    s.open(false);
    s
}

/// Every time it opens until there's an answer, and never after.
#[test]
fn it_asks_once_how_someone_wants_new_versions() {
    const ASKS: &str = "Keep Mixer up to date?";
    for (answer, on, auto) in [("Automatically", true, true), ("Just tell me", true, false), ("No", false, false)] {
        let mut s = Screen::with(THREE);
        s.open(false);
        let (small, page) = (s.size(), s.app.page);
        assert!(!s.words().contains(&ASKS));
        s.app.updates.pretend_new();
        for _ in 0..2 {
            s.app.close(&s.ctx.clone());
            s.open(false);
            assert_eq!(s.size() - small, vec2(0.0, 114.0));
            assert!(s.words().contains(&ASKS) && s.app.page == page);
            assert!(!s.app.updates.on() && !s.app.reader.file.with_file_name("updates.json").exists(), "nothing goes online before that");
        }
        // Beside its buttons nothing happens, and the popup stays.
        s.click(s.texts.iter().find(|(text, _)| text == ASKS).unwrap().1.center());
        assert!(s.app.updates.asks() && s.words().contains(&ASKS) && s.app.page == page);
        s.click_on(answer);
        s.wait(0.5);
        assert_eq!((s.app.updates.on(), s.app.updates.auto()), (on, auto));
        assert!(!s.words().contains(&ASKS) && s.app.page == page);
        s.app.close(&s.ctx.clone());
        s.open(false);
        assert!(!s.words().contains(&ASKS) && s.size() == small);
        s.app.open_settings(&s.ctx.clone(), settings::Section::About); s.wait(0.5);
        s.click_on("Update automatically");
        assert_eq!((s.app.updates.on(), s.app.updates.auto()), (on, !auto));
    }
}

#[test]
fn looking_for_versions_is_off_until_its_switched_on() {
    let mut s = settings(settings::Section::About);
    let said = s.app.reader.file.with_file_name("updates.json");
    assert!(!s.app.updates.on() && !said.exists());
    s.click_on("Tell me about new versions");
    assert!(s.app.updates.on() && std::fs::read_to_string(&said).unwrap().contains("\"on\": true"));
    found(&s, Stage::Found);
    s.wait(0.5);
    assert!(s.words().contains(&"Opens quicker") && !s.words().iter().any(|words| words.starts_with("New in")) && s.words().contains(&"Show its files"));
    s.click_on("Tell me about new versions");
    assert!(!s.app.updates.on());
    // Putting everything back switches it off too.
    s.click_on("Tell me about new versions");
    s.app.open_settings(&s.ctx.clone(), settings::Section::General);
    s.wait(0.5);
    s.click_on("Reset settings");
    s.click_on("Reset settings");
    assert!(!s.app.updates.on());
}

#[cfg(windows)]
#[test]
fn what_could_not_be_written_down_is_written_a_minute_later() {
    use std::os::windows::fs::OpenOptionsExt;
    let mut s = Screen::with(THREE);
    let file = s.app.reader.file.clone();
    s.app.save();
    // A backup has it for longer than the popup waits: it can be read, but not replaced.
    let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
    s.app.prefs.step = 5;
    s.app.keep_prefs();
    drop(held);
    let step = || Kept::load(&file).prefs.step;
    s.app.try_again(&s.ctx.clone());
    assert_eq!(step(), 2, "not that soon");
    s.app.again = Instant::now();
    s.app.try_again(&s.ctx.clone());
    assert_eq!(step(), 5);
    // And then it's done.
    std::fs::remove_file(&file).unwrap();
    s.app.again = Instant::now();
    s.app.try_again(&s.ctx.clone());
    assert!(!file.exists());
}

#[test]
fn about_leads_to_the_site_the_source_and_someone_to_write_to() {
    let mut s = opened();
    s.app.open_settings(&s.ctx.clone(), settings::Section::About);
    s.wait(0.5);
    let new = &*format!("New in {VERSION}");
    for link in ["Website", "Source code", new, "Contact"] {
        s.click_on(link);
    }
    s.wait(0.5);
    // A PC without anything to write mail with still says where to.
    assert!(s.words().contains(&popup::links::CONTACT) && !s.words().contains(&"Contact"), "{:?}", s.words());
}

/// The log is written before a version goes out, and its first line has to fit into its row.
#[test]
fn the_log_starts_with_this_version() {
    let (version, line) = popup::links::newest(CHANGELOG).expect("CHANGELOG.md has no newest version");
    assert_eq!(version, VERSION, "CHANGELOG.md doesn't have this version yet");
    assert!(line.chars().count() <= 60 && !line.contains(['*', '`', '[', '#']), "{line}");
}

#[test]
fn the_wheel_opens_the_settings_wherever_it_was() {
    // While it's closed, over the popup, over its menu, and over the popup as it's going.
    for before in 0..4 {
        let mut s = Screen::with(THREE);
        if before > 0 {
            s.open(before == 2);
        }
        if before == 3 {
            s.app.close(&s.ctx.clone());
        }
        s.tell.send(Event::Middle).unwrap();
        s.frame(Vec::new());
        assert!(s.app.settings.is_some(), "{before}");
        s.tell.send(Event::Shown).unwrap();
        s.wait(1.0);
        assert!(s.app.settings.is_some() && s.app.settings.as_ref().unwrap().section == settings::Section::Devices, "{before}");
        // Once more, and they stay on the page they're on.
        s.app.settings.as_mut().unwrap().section = settings::Section::About;
        s.tell.send(Event::Middle).unwrap();
        s.wait(1.0);
        assert!(s.app.settings.is_some() && !(s.app.settings.as_ref().unwrap().section == settings::Section::Devices), "{before}");
    }
}

// ------------------------------------------------------------ the big window

const SEVEN: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Chrome", 90), ("Steam", 80), ("Slack", 40), ("Zoom", 12), ("Starfall", 50)];

/// The same with the big window open.
fn desk(apps: &[(&str, u8)]) -> Screen {
    let mut s = Screen::with(apps);
    s.tell.send(Event::Big).unwrap();
    s.wait(1.0);
    s.asks();
    s
}

impl Screen {
    /// Where something is that a screen reader would be told about.
    fn place(&self, name: &str) -> Rect {
        let told = self.told.as_ref().expect("nothing was told");
        let mut all = told.nodes.iter().filter(|(_, node)| node.label().is_some_and(|label| label == name)).filter_map(|(_, node)| node.bounds());
        let at = all.next().unwrap_or_else(|| panic!("there's no {name}"));
        Rect::from_min_max(pos2(at.x0 as f32, at.y0 as f32), pos2(at.x1 as f32, at.y1 as f32))
    }

    fn has(&self, name: &str) -> bool {
        self.told.as_ref().is_some_and(|told| told.nodes.iter().any(|(_, node)| node.label() == Some(name)))
    }

    fn up(&self) -> bool {
        self.app.desk.as_ref().is_some_and(|desk| desk.shown)
    }
}

#[test]
fn a_switch_in_the_settings_makes_it_a_window_or_the_popup_again() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.app.open_settings(&s.ctx.clone(), settings::Section::General);
    s.wait(0.5);
    s.click_on("Opens as Window");
    assert!(s.app.prefs.big && !s.up() && s.app.settings.is_some());
    s.click_on("Close");
    assert!(s.up() && s.app.watching && s.app.reader.kept.lock().unwrap().up);
    s.wait(1.0);
    // Those for everything first, then the programs as they were, each with its name.
    let words = s.words();
    assert_eq!(words[..4], ["70", "All sound", "85", "Mic"]);
    assert_eq!(words[4..10], ["64", "Discord", "28", "Spotify", "80", "Steam"]);
    // A press beside it or the focus going elsewhere means nothing here.
    s.focused = false;
    s.wait(1.0);
    assert!(s.up() && s.app.watching);
    // And back.
    s.focused = true;
    s.app.open_settings(&s.ctx.clone(), settings::Section::General);
    s.wait(0.5);
    s.click_on("Opens as Popup");
    s.click_on("Close");
    assert!(s.app.desk.is_none() && !s.app.prefs.big && !s.app.reader.kept.lock().unwrap().up);
    // Closed by itself, it isn't brought back by another switch.
    s.app.opens_as(true);
    s.app.close(&s.ctx.clone());
    s.app.close(&s.ctx.clone());
    s.app.open_settings(&s.ctx.clone(), settings::Section::General);
    s.app.prefs.step = 5;
    s.app.keep_prefs();
    s.app.close(&s.ctx.clone());
    assert!(s.app.desk.is_none() && s.app.prefs.big);
}

#[test]
fn a_strip_does_what_a_row_of_the_popup_does() {
    let mut s = desk(SEVEN);
    let slider = s.place("Spotify");
    // Three quarters up. Its ends are half a handle further in.
    let (top, bottom) = (slider.top() + 12.0, slider.bottom() - 12.0);
    s.click(pos2(slider.center().x, bottom - 0.75 * (bottom - top)));
    assert_eq!(s.asks(), [Ask::Volume("spotify.exe".into(), 75)]);
    s.frame(vec![E::PointerMoved(s.place("Steam").center()), wheel(-1.0)]);
    assert_eq!(s.asks(), [Ask::Volume("steam.exe".into(), 78)]);
    s.click(s.place("Mute Discord").center());
    assert_eq!(s.asks(), [Ask::Mute("discord.exe".into(), true)]);
    s.wait(0.3);
    assert!(s.words().contains(&"–") && s.has("Unmute Discord"));
    s.click(s.place("Mute Microphone").center());
    assert_eq!(s.asks(), [Ask::TalkMute(true)]);
    s.frame(vec![E::PointerMoved(s.place("All sound").center()), wheel(1.0)]);
    assert_eq!(s.asks(), [Ask::WholeVolume(72)]);
    // With the keyboard.
    let id = Id::unique(("row", "zoom.exe")).with("slider");
    s.ctx.memory_mut(|m| m.request_focus(id));
    s.wait(0.1);
    s.key(Key::ArrowUp, Default::default());
    s.key(Key::ArrowDown, Default::default());
    assert_eq!(s.asks(), [Ask::Volume("zoom.exe".into(), 14), Ask::Volume("zoom.exe".into(), 12)]);
}

#[test]
fn an_output_is_chosen_in_the_window_too_and_nothing_behind_the_list_hears_it() {
    let mut s = desk(SEVEN);
    s.click_on("Output: Headset Studio Headphones");
    assert_eq!(s.app.list, Some(false));
    // Over a slider, where nobody means that.
    s.click(s.place("Steam").center());
    s.wait(0.3);
    assert!(s.asks().is_empty() && s.app.list.is_none());
    s.click_on("Output: Headset Studio Headphones");
    s.click_on("Input: ");
    assert_eq!(s.app.list, Some(true), "from one straight to the other");
    s.click_on("Headset Studio Headphones");
    assert_eq!(s.asks(), [Ask::Input("n".into())]);
    s.click_on("Output: Headset Studio Headphones");
    let place = s.place("Desk Speakers Speakers").center();
    s.click(place);
    s.click(place);
    s.wait(0.5);
    assert_eq!(s.asks(), [Ask::Output("b".into())], "the second click of a double one does nothing");
    // Escape only closes what's open.
    s.click_on("Output: ");
    s.key_escape();
    assert!(s.app.list.is_none() && s.up());
    s.key_escape();
    assert!(s.up());
}

#[test]
fn a_program_gets_its_own_output_in_the_window() {
    let mut s = desk(SEVEN);
    s.right_click(s.place("Spotify").center());
    assert!(s.app.open_at.is_none(), "it's off at first");
    s.app.prefs.own = true;
    s.right_click(s.place("Spotify").center());
    s.wait(0.3);
    s.click_on("Desk Speakers Speakers");
    assert_eq!(s.asks(), [Ask::Own("spotify.exe".into(), Some("b".into()))]);
    s.wait(0.3);
    assert!(s.words().contains(&"Desk Speakers"), "{:?}", s.words());
    s.right_click(s.place("Spotify").center());
    s.wait(0.3);
    s.click_on("Same as the rest");
    assert_eq!(s.asks(), [Ask::Own("spotify.exe".into(), None)]);
}

#[test]
fn programs_come_and_go_in_the_window_but_never_under_a_finger() {
    let mut s = desk(THREE);
    let order = |s: &Screen| s.app.rows.iter().map(|row| row.name.clone()).collect::<Vec<_>>();
    let set = |s: &Screen, names: &[&str]| {
        let apps = Screen::with(&names.iter().map(|name| (*name, 50)).collect::<Vec<_>>()).app.state().apps;
        s.app.reader.state.lock().unwrap().apps = apps;
    };
    // Whoever played last is first now, and nothing moves for that.
    set(&s, &["Zoom", "Steam", "Discord", "Spotify"]);
    s.wait(0.5);
    assert_eq!(order(&s), ["Discord", "Spotify", "Steam", "Zoom"]);
    let at = s.place("Steam").center();
    s.frame(vec![E::PointerMoved(at), press(at, true)]);
    set(&s, &["Zoom", "Steam"]);
    s.wait(0.5);
    assert_eq!(order(&s), ["Discord", "Spotify", "Steam", "Zoom"]);
    s.frame(vec![press(at, false)]);
    s.wait(0.5);
    assert_eq!(order(&s), ["Steam", "Zoom"]);
    set(&s, &[]);
    s.wait(0.5);
    assert!(s.words().contains(&"Apps appear here once they play"));
}

#[test]
fn more_programs_than_fit_can_all_be_reached() {
    let mut s = desk(SEVEN);
    s.wide = vec2(440.0, 300.0);
    s.wait(0.5);
    assert!(s.has("Discord") && !s.has("Starfall"));
    let names = s.place("Mute Discord").center();
    for _ in 0..8 {
        s.frame(vec![E::PointerMoved(names), wheel(-1.0)]);
    }
    s.wait(0.5);
    assert!(s.asks().is_empty() && s.has("Starfall") && !s.has("Discord"));
    let last = s.place("Starfall");
    assert!(last.right() < 440.0, "{last:?}");
    // And back with the keyboard.
    for _ in 0..40 {
        s.key(Key::Tab, egui::Modifiers::SHIFT);
        if s.ctx.memory(|m| m.focused()) == Some(Id::unique(("row", "discord.exe")).with("logo")) {
            break;
        }
    }
    s.wait(0.5);
    assert!(s.has("Discord"));
}

#[test]
fn the_window_comes_back_after_its_settings_and_the_icons_menu() {
    let mut s = desk(SEVEN);
    s.click_on("Settings");
    assert!(s.app.settings.is_some() && !s.up() && !s.app.watching);
    s.click_on("Close");
    assert!(s.app.settings.is_none() && s.up() && s.app.watching);
    // The menu, closed again without choosing anything.
    s.open(true);
    assert!(!s.up() && s.words().contains(&"Quit"));
    s.key_escape();
    assert!(s.up());
    s.open(true);
    s.tell.send(Event::Closed).unwrap();
    s.wait(0.3);
    assert!(s.up());
    // The wheel on the icon.
    s.tell.send(Event::Middle).unwrap();
    s.wait(0.3);
    assert!(s.app.settings.is_some());
    s.click_on("Close");
    assert!(s.up());
    // A double-click on the icon still swaps.
    s.asks();
    s.tell.send(Event::Swap).unwrap();
    s.wait(0.3);
    assert!(s.up() && matches!(s.asks()[..], [Ask::Output(_)]));
    s.click_on("Close");
    assert!(s.app.desk.is_none() && !s.app.watching && !s.app.reader.kept.lock().unwrap().up);
    // From here on it's the popup again.
    s.open(false);
    assert!(s.app.desk.is_none() && s.app.watching);
}

#[test]
fn where_the_window_was_is_kept() {
    let s = desk(THREE);
    {
        let mut kept = s.app.reader.kept.lock().unwrap();
        kept.desk = Some((-900, 40, 640, 420));
        kept.prefs.big = true;
        kept.save(&s.app.reader.file).unwrap();
    }
    let read = Kept::load(&s.app.reader.file);
    assert_eq!((read.desk, read.up, read.prefs.big), (Some((-900, 40, 640, 420)), true, true));
    // One from before there was a window.
    std::fs::write(&s.app.reader.file, r#"{"anchor":[1,2],"prefs":{"rows":4}}"#).unwrap();
    let read = Kept::load(&s.app.reader.file);
    assert_eq!((read.desk, read.up, read.prefs.big, read.prefs.rows), (None, false, false, 4));
}

/// Anything pressed in any order, at any size.
#[test]
fn nothing_goes_wrong_whatever_is_pressed_in_the_window() {
    let seed = std::env::var("SEED").ok().and_then(|seed| seed.parse().ok()).unwrap_or(7u64);
    for round in 0..6 {
        let mut now = seed * 1000 + round + 1;
        let mut pick = |most: usize| {
            now ^= now << 13;
            now ^= now >> 7;
            now ^= now << 17;
            (now % most as u64) as usize
        };
        let mut s = desk(SEVEN);
        s.app.prefs.own = true;
        for _ in 0..250 {
            let size = s.size();
            let at = pos2(pick(size.x as usize) as f32, pick(size.y as usize) as f32);
            match pick(12) {
                0 => s.wide = vec2(440.0 + pick(1600) as f32, 300.0 + pick(900) as f32),
                1 => s.right_click(at),
                2 => s.frame(vec![E::PointerMoved(at), wheel(pick(7) as f32 - 3.0)]),
                3 => s.key([Key::Escape, Key::Tab, Key::Enter, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft][pick(6)], Default::default()),
                4 => {
                    let many = pick(8);
                    let apps = Screen::with(&SEVEN[pick(many + 1).min(6)..many.min(7).max(pick(many + 1).min(6))].to_vec()).app.state().apps;
                    s.app.reader.state.lock().unwrap().apps = apps;
                }
                5 => {
                    let mut state = s.app.reader.state.lock().unwrap();
                    let on = pick(2) == 0;
                    match pick(3) {
                        0 => state.refused = on,
                        1 => state.mic = on.then(|| "m".into()),
                        _ => state.current = on.then(|| "a".into()),
                    }
                }
                6 => s.tell.send([Event::Big, Event::Swap, Event::Middle, Event::Opened { menu: true }, Event::Closed, Event::Shown][pick(6)]).unwrap(),
                7 => s.wait(0.3),
                8 if s.up() => {
                    let to = pos2(pick(size.x as usize) as f32, pick(size.y as usize) as f32);
                    s.frame(vec![E::PointerMoved(at), press(at, true)]);
                    s.frame(vec![E::PointerMoved(to)]);
                    s.frame(vec![press(to, false)]);
                }
                // Not Quit, which would end the test, nor what opens something of Windows'.
                _ if s.up() => s.click(at),
                _ => s.key_escape(),
            }
            if !s.up() && s.app.desk.is_none() {
                s.tell.send(Event::Big).unwrap();
                s.wait(0.1);
            }
            if s.up() {
                // Strips that are further along are cut off at the side, so they don't count.
                assert!(s.ink.top() > -30.0 && s.ink.bottom() < s.was.y + 30.0, "{:?} is out of {:?}", s.ink, s.was);
            }
            s.asks();
        }
    }
}
