//! The popup without a window: frames are run by hand, and what's drawn is read back.

use super::*;
use eframe::egui::{Event as E, RawInput, Shape};
use super::pictures::Paper;
use mixer::mix::Whole;

pub struct Screen {
    pub ctx: egui::Context,
    pub app: App,
    tell: mpsc::Sender<Event>,
    asked: mpsc::Receiver<Ask>,
    time: f64,
    texts: Vec<(String, Rect)>,
    /// Everything drawn, as one box.
    ink: Rect,
    delay: Duration,
    pub paper: Paper,
    focused: bool,
    /// What a screen reader is told.
    told: Option<egui::accesskit::TreeUpdate>,
}

impl Screen {
    fn with(apps: &[(&str, u8)]) -> Self {
        let output = |id: &str, name: &str, kind| Output { id: id.into(), name: name.into(), kind, made_up: false };
        let outputs = vec![output("a", "Studio Headphones", Kind::Headset), output("b", "Desk Speakers", Kind::Speakers), output("c", "A very long name for a television in the living room", Kind::Screen)];
        let apps = apps.iter().map(|(name, volume)| Row { key: format!("{}.exe", name.to_lowercase()), name: name.to_string(), path: String::new(), volume: *volume, muted: false, playing: true, elsewhere: None, peak: 0.0 }).collect();
        Self::of(State { outputs, current: Some("a".into()), apps, whole: Whole { volume: 70, muted: false }, refused: false })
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
        let file = std::env::temp_dir().join(format!("mixer-app-{}-{:?}.json", std::process::id(), std::thread::current().id()));
        let (reader, asked) = Reader::still(file, state);
        let (tell, events) = mpsc::channel();
        let window = Window::of(&eframe::CreationContext::_new_kittest(ctx.clone()));
        let mut screen = Self { ctx, app: App::with(window, reader, events), tell, asked, time: 0.0, texts: Vec::new(), ink: Rect::NOTHING, delay: Duration::MAX, focused: true, told: None, paper: Paper::default() };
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
        self.app.whole(&self.app.state())
    }

    fn asks(&self) -> Vec<Ask> {
        self.asked.try_iter().filter(|ask| !matches!(ask, Ask::Watch(_))).collect()
    }

    pub fn wait(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            self.frame(Vec::new());
        }
    }

    pub fn frame(&mut self, events: Vec<E>) {
        self.time += 1.0 / 60.0;
        let mut input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size())), time: Some(self.time), events, focused: self.focused, ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().focused = Some(self.focused);
        self.app.take_events(&self.ctx.clone());
        let out = self.ctx.clone().run_ui(input, |ui| self.app.draw(ui));
        self.delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(Duration::MAX);
        self.told = out.platform_output.accesskit_update.clone();
        (self.texts, self.ink) = (Vec::new(), Rect::NOTHING);
        fn read(shape: &Shape, texts: &mut Vec<(String, Rect)>, ink: &mut Rect) {
            match shape {
                Shape::Vec(all) => all.iter().for_each(|s| read(s, texts, ink)),
                Shape::Text(t) if t.galley.text().is_empty() => {}
                Shape::Text(t) => {
                    texts.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
                    *ink = ink.union(t.visual_bounding_rect());
                }
                Shape::Noop => {}
                other => *ink = ink.union(other.visual_bounding_rect()),
            }
        }
        for shape in &out.shapes {
            read(&shape.shape, &mut self.texts, &mut self.ink);
        }
        self.paper.take(out.textures_delta, out.shapes);
        assert!(!self.texts.iter().any(|(t, _)| t.contains('🔥')), "two things share an id");
    }

    pub fn click(&mut self, at: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![E::PointerMoved(at), E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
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
        let _ = std::fs::remove_file(&self.app.reader.file);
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
    assert_eq!(s.words(), ["Headset", "Speakers", "64", "28", "80"]);
    // The numbers end on one line.
    for (_, rect) in &s.texts[2..] {
        assert!((rect.max.x - ROOM - 286.0).abs() < 2.0, "{rect:?}");
    }
    assert_eq!(window_size(Page::Main, 3) - Vec2::splat(2.0 * ROOM), vec2(304.0, 192.0));
}

#[test]
fn the_switch_moves_the_sound_once() {
    let mut s = Screen::with(THREE);
    s.open(false);
    let right = pos2(ROOM + 220.0, ROOM + 28.0);
    s.click(right);
    assert_eq!(s.asks(), [Ask::Output("b".into())]);
    s.click(right);
    assert!(s.asks().is_empty(), "it was there already");
    // The wheel on the taskbar icon goes back and forth, without opening.
    s.tell.send(Event::Middle).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asks(), [Ask::Output("a".into())]);
    s.tell.send(Event::Middle).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.asks(), [Ask::Output("b".into())]);
}

#[test]
fn an_unplugged_half_says_so_and_does_nothing() {
    let mut s = Screen::with(THREE);
    s.app.reader.state.lock().unwrap().outputs.remove(1);
    s.open(false);
    let right = pos2(ROOM + 220.0, ROOM + 28.0);
    s.click(right);
    assert!(s.asks().is_empty());
    assert!(s.words().contains(&"Unplugged"));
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
    assert_eq!(s.words(), ["Headset", "Speakers", "All sound", "70"]);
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
    assert_eq!(s.words()[2..], ["64", "28", "11"]);
    s.open(false);
    assert_eq!(s.words()[2..], ["11", "64"]);
}

#[test]
fn it_says_where_the_sound_goes_if_that_is_neither_side() {
    let mut s = Screen::with(THREE);
    s.app.reader.state.lock().unwrap().current = Some("c".into());
    s.open(false);
    let name = "A very long name for a television in the living room";
    assert!(s.words().contains(&name), "{:?}", s.words());
    // It stays once another is used, as the way back, and the switch stays where it is.
    let size = s.size();
    s.click(pos2(ROOM + 80.0, ROOM + 28.0));
    s.wait(0.5);
    assert_eq!(s.size(), size);
    assert!(s.words().contains(&name), "{:?}", s.words());
    s.click(pos2(ROOM + 150.0, ROOM + MARGIN + SWITCH + 10.0));
    assert_eq!(s.asks(), [Ask::Output("a".into()), Ask::Output("c".into())]);
    s.app.reader.state.lock().unwrap().current = Some("a".into());
    s.open(false);
    assert!(!s.words().contains(&name));
    assert_eq!(s.size(), window_size(Page::Main, 3));
}

#[test]
fn the_menu_has_the_other_outputs_and_the_way_to_the_chooser() {
    let mut s = Screen::with(THREE);
    s.open(true);
    assert_eq!(s.words()[1..], ["Choose outputs", "Start with Windows", "Quit Mixer"]);
    let row = |i: usize| pos2(ROOM + 100.0, ROOM + MARGIN + OPTION * (i as f32 + 0.5));
    s.click(row(0));
    assert_eq!(s.asks(), [Ask::Output("c".into())]);
    s.click(row(1) + vec2(0.0, BREAK));
    s.wait(0.5);
    assert_eq!(s.app.page, Page::Choose(0));
    // The other side, another output for it, and another drawing.
    s.click(pos2(ROOM + 220.0, ROOM + 28.0));
    assert_eq!(s.app.page, Page::Choose(1));
    s.click(pos2(ROOM + 100.0, ROOM + 3.0 * MARGIN + SWITCH + CHIP + 2.5 * OPTION));
    s.click(pos2(ROOM + 280.0, ROOM + 2.0 * MARGIN + SWITCH + CHIP / 2.0));
    let half = s.app.reader.kept.lock().unwrap().switch[1].clone().unwrap();
    assert_eq!((half.id.as_str(), half.kind), ("c", Kind::Earbuds));
    assert!(s.asks().is_empty(), "choosing isn't switching");
}

#[test]
fn words_stay_inside_and_never_cross() {
    let mut s = Screen::with(THREE);
    s.app.rows[0].name = "x".into();
    s.app.reader.state.lock().unwrap().apps[0].name = "A program with a name that goes on and on and on".into();
    s.app.reader.state.lock().unwrap().refused = true;
    for (menu, page) in [(false, Page::Main), (true, Page::Menu), (true, Page::Choose(0))] {
        s.open(menu);
        s.app.page = page;
        s.frame(vec![E::PointerMoved(at(0, 100.0))]);
        s.wait(0.5);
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
    s.tell.send(Event::Middle).unwrap();
    s.frame(Vec::new());
    assert_eq!(s.app.reader.on_the_bar(), Some((Kind::Speakers, "Desk Speakers".into())));
    // Windows said no.
    s.app.reader.state.lock().unwrap().current = Some("a".into());
    s.app.reader.follow();
    assert_eq!(s.app.reader.on_the_bar(), Some((Kind::Headset, "Studio Headphones".into())));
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
    assert_eq!(s.words(), ["Headset", "Speakers", "64"]);
}

#[test]
fn the_keyboard_gets_to_every_program() {
    let many: Vec<(String, u8)> = (0..9).map(|i| (format!("App{i}"), 10 + i)).collect();
    let mut s = Screen::with(&many.iter().map(|(name, volume)| (name.as_str(), *volume)).collect::<Vec<_>>());
    s.open(false);
    // Both halves, then a logo and a slider for each.
    for _ in 0..2 + 9 * 2 {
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
    s.app.scroll = 3.0 * ROW;
    s.wait(0.5);
    s.tell.send(Event::Opened { menu: false }).unwrap();
    s.frame(Vec::new());
    assert_eq!(motion::follow(&s.ctx, scrolled(), 0.0, motion::QUICK), 0.0);
}

#[test]
fn more_outputs_than_fit_on_the_screen_scroll() {
    let outputs = (0..20).map(|i| Output { id: format!("o{i}"), name: format!("Output {i}"), kind: Kind::Screen, made_up: true }).collect();
    let mut s = Screen::of(State { outputs, current: Some("o0".into()), ..Default::default() });
    for page in [Page::Menu, Page::Choose(0)] {
        s.open(true);
        s.app.turn_to(&s.ctx.clone(), page);
        s.app.free = 500;
        s.wait(0.5);
        assert!(s.size().y - 2.0 * ROOM <= 500.0, "{page:?} is {} high", s.size().y);
        assert!(s.words().contains(&"Output 0") && !s.words().contains(&"Output 19"));
        assert_eq!(s.words().contains(&"Quit Mixer"), page == Page::Menu);
        let over = pos2(ROOM + 100.0, ROOM + 200.0);
        s.frame(vec![E::PointerMoved(over), wheel(-30.0)]);
        s.wait(0.5);
        assert!(s.words().contains(&"Output 19") && !s.words().contains(&"Output 0"));
        let last = s.texts.iter().find(|(text, _)| text == "Output 19").unwrap().1.center();
        s.click(last);
        match page {
            Page::Menu => assert_eq!(s.asks(), [Ask::Output("o19".into())]),
            _ => assert_eq!(s.app.reader.kept.lock().unwrap().switch[0].as_ref().unwrap().id, "o19"),
        }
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
fn focus_lost_right_after_opening_is_looked_at_again() {
    let mut s = Screen::with(THREE);
    s.open(false);
    s.app.opened = Instant::now();
    s.focused = false;
    s.frame(vec![E::WindowFocused(false)]);
    s.frame(Vec::new());
    s.frame(Vec::new());
    assert!(s.app.watching && s.delay < Duration::from_millis(300), "{:?}", s.delay);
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
    assert!(s.app.logo(&ctx, &found).is_some());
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
