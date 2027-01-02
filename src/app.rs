//! The popup: what's in use, a row for each program, and the menu behind the other mouse button.

use crate::reader::Reader;
use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Key, Painter, PointerButton, Pos2, Rect, Sense, TextureHandle, Vec2, pos2, vec2};
use mixer::{
    chime::Chime,
    NAME, drawing, icon, logos,
    keep::Prefs,
    mix::{App as Row, Face, Kind, Output, State},
    sound::Ask,
};
use popup::{
    look::{self, AMBER, BLUE, GREEN, QUIET, RED, ROOM, TEXT, WIDTH, bold, medium, white},
    menu::{self, Choice},
    motion, notice, paint,
    platform::{self, Event, How, Window},
    pull::{self, Limits},
};
use renew::Stage;
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    time::{Duration, Instant},
};

mod desk;
mod panes;
mod parts;
#[cfg(test)]
mod pictures;
mod settings;
#[cfg(test)]
mod tests;

const MARGIN: f32 = 8.0;
const ROW: f32 = 42.0;
/// How high it gets at most, once the popup is pulled higher than the programs need.
const TALL_ROW: f32 = 60.0;
/// How wide the popup can be pulled.
const WIDEST: f32 = 680.0;
/// From the switch to the first row and from the last one to the edge: as far as logos are from each other, and from the sides.
const ABOVE: f32 = 8.5;
const BELOW: f32 = 9.5;
/// The row that says that Windows refused something, and one in a list: as far around its tile on every side.
const OPTION: f32 = 38.0;
/// How high the two buttons at the top are.
const SWITCH: f32 = 50.0;
/// What the menu has.
const MENU: [Choice; 2] = [Choice::Settings, Choice::Quit];
/// The drawings to choose from in the settings.
const CHIP: f32 = 40.0;
/// Between the two buttons, and from them to their list.
const BESIDE: f32 = 6.0;
/// The badge on a program's logo that says it plays somewhere of its own.
const BADGE: f32 = 14.0;
/// From the list under a program's row to the next one.
const UNDER: f32 = 4.0;
/// How wide a program's name is beside its logo, in a popup that was pulled wide.
const SPELLED: f32 = 124.0;
/// Around the rows of that list.
const AROUND: f32 = 4.0;
/// Rows of it in view.
const CHOICES: usize = 6;
/// On a low screen, the programs make room for this many of them.
const LEAST: usize = 3;
const LOGO: f32 = 25.0;
/// How long the focus may be gone right after opening. The second click of a double one on the bar takes it.
const SETTLES: Duration = Duration::from_millis(500);
/// How long until settings that couldn't be opened are tried again.
const AGAIN: Duration = Duration::from_secs(60);
/// Half as wide as the round thing on a slider.
const KNOB: f32 = 7.5;
/// The sliders' own blue is a little lighter than the one on buttons.
const LINE: Color32 = Color32::from_rgb(0x4B, 0x8F, 0xF5);
const VIOLET: Color32 = Color32::from_rgb(0x8B, 0x7B, 0xFF);
const ORANGE: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x5C);
const CARD: Color32 = Color32::from_rgb(0x20, 0x23, 0x25);
const LEAF: Color32 = Color32::from_rgb(0x34, 0xC1, 0x6B);

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What each version brought. The newest is on the About page.
const CHANGELOG: &str = include_str!("../CHANGELOG.md");

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Main,
    Menu,
    /// What the new version brings.
    News,
}

/// With the room for its shadow, for this many programs. The menu has a size of its own.
pub fn window_size(page: Page, many: usize) -> Vec2 {
    let height = match page {
        Page::Main | Page::Menu => MARGIN + SWITCH + ABOVE + ROW * many.max(1) as f32 + BELOW,
        Page::News => notice::PAGE,
    };
    vec2(WIDTH, height) + Vec2::splat(2.0 * ROOM)
}

pub struct App {
    window: Window,
    reader: Reader,
    events: mpsc::Receiver<Event>,
    page: Page,
    /// The rows as they were when the popup opened. They're kept up to date, but none comes or goes under the pointer.
    rows: Vec<Row>,
    /// How far the rows of the page are scrolled, those of the list under the buttons, the microphones in the settings, and what's open
    /// over those.
    scroll: [f32; 4],
    /// What had the keyboard's focus in the last frame.
    focus: Option<Id>,
    /// How high the popup can be, in the screen's own dots, and in points as of this frame.
    free: i32,
    tall: f32,
    logos: HashMap<String, Logo>,
    prefs: Prefs,
    /// The settings, while they're open. The window is theirs then.
    settings: Option<settings::Settings>,
    /// The big window, while it's open. Its settings and the icon's menu take its place for a while.
    desk: Option<desk::Desk>,
    /// How that comes up, once the window library has shown its window for the first time.
    starts: Option<How>,
    /// Which shortcuts another program has.
    taken: [bool; 3],
    along: bool,
    problem: bool,
    /// Which list is open under the buttons, false being the outputs. It's still there while it closes.
    list: Option<bool>,
    shown: bool,
    /// How much of it there is by now, with the gap over it.
    drawer: f32,
    /// How much lower the programs are by now for a list that's open.
    tuck: f32,
    /// The same for the list under a program's row: whose is wanted, whose is there, and how much of it. Another one waits until the last
    /// has closed.
    open_at: Option<String>,
    shown_at: Option<String>,
    under: f32,
    /// Drawn, but nobody has seen it yet: everything's still at its start.
    unseen: bool,
    /// Started with Windows, and not opened since.
    waiting: bool,
    watching: bool,
    /// When and where something was chosen from a list, and whether the button of the mouse is down there once more.
    chose: Option<(f64, Vec2)>,
    twice: bool,
    /// Whether how loud things are is drawn anywhere now. The sound thread looks at it.
    lively: Arc<AtomicBool>,
    /// The icon was pressed somewhere else than what's written down.
    elsewhere: bool,
    opened: Instant,
    had_focus: bool,
    size: Vec2,
    /// How much smaller everything is than it should be, as the settings wouldn't fit otherwise. Usually 1.
    fitted: f32,
    /// Tests have a screen of their own.
    room: fn(Window) -> Option<(i32, i32)>,
    updates: renew::Updates,
    /// When the settings are tried again, if they couldn't be opened.
    again: Instant,
    /// What would have been heard.
    #[cfg(test)]
    rung: Vec<Chime>,
}

/// A program's logo as it was made: from which file, at which size. No picture if there was none to find.
struct Logo {
    path: String,
    size: u32,
    picture: Option<TextureHandle>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, quietly: bool) -> Self {
        look::style(&cc.egui_ctx);
        let window = Window::of(cc);
        let waker = cc.egui_ctx.clone();
        let lively = Arc::new(AtomicBool::new(true));
        let shows = lively.clone();
        pull::remember(&platform::data_folder());
        let reader = Reader::start(platform::data_folder().join("mixer.json"), move |louder| wake(&waker, louder, &shows));
        platform::set_anchor(reader.kept.lock().unwrap().anchor);
        let (tell, events) = mpsc::channel();
        let waker = cc.egui_ctx.clone();
        platform::start_shell(window, move |event| {
            let _ = tell.send(event);
            waker.request_repaint();
        });
        let mut app = Self::with(window, reader, events);
        app.lively = lively;
        // The one with made-up sound isn't the one to replace.
        if !cfg!(feature = "pretend") {
            app.updates = notice::begin(&cc.egui_ctx, NAME, VERSION, &["mixer.json"]);
        }
        app.ask_for_keys();
        let up = app.reader.kept.lock().unwrap().up;
        let renewed = std::env::args().any(|arg| arg == "--renewed");
        platform::opens_big(app.prefs.big);
        // Closed when a new version went in by itself, it stays closed.
        if quietly && app.prefs.big && (up || !renewed) {
            (app.waiting, app.starts) = (true, Some(How::Minimised));
        } else if quietly {
            app.waiting = true;
            window.hide_once_drawn();
        } else if !quietly && app.prefs.big {
            (app.waiting, app.starts) = (true, Some(How::Front));
        } else {
            // Nothing opened it, so nothing will say that it can be seen either.
            motion::settle(!app.prefs.moving);
            app.unseen = false;
            app.free = platform::free_height();
            app.watch(true);
            app.asks_again(&cc.egui_ctx);
            motion::begin(&cc.egui_ctx, opening());
            // Windows may have given the focus to nobody.
            platform::watch();
        }
        app
    }

    fn with(window: Window, reader: Reader, events: mpsc::Receiver<Event>) -> Self {
        let prefs = reader.prefs();
        let updates = notice::asleep(NAME, VERSION, reader.file.parent().unwrap_or(&reader.file));
        let mut app = Self {
            updates,
            window,
            reader,
            events,
            page: Page::Main,
            rows: Vec::new(),
            scroll: [0.0; 4],
            focus: None,
            free: i32::MAX,
            tall: f32::INFINITY,
            logos: HashMap::new(),
            prefs,
            settings: None,
            desk: None,
            starts: None,
            taken: [false; 3],
            along: false,
            problem: false,
            list: None,
            shown: false,
            drawer: 0.0,
            tuck: 0.0,
            open_at: None,
            shown_at: None,
            under: 0.0,
            unseen: true,
            waiting: false,
            watching: false,
            chose: None,
            twice: false,
            lively: Arc::new(AtomicBool::new(true)),
            elsewhere: false,
            opened: Instant::now(),
            had_focus: false,
            size: Vec2::ZERO,
            fitted: 1.0,
            room: Window::room,
            again: Instant::now() + AGAIN,
            #[cfg(test)]
            rung: Vec::new(),
        };
        app.take_rows();
        app
    }

    fn watch(&mut self, on: bool) {
        if self.watching != on {
            self.watching = on;
            self.reader.ask(Ask::Watch(on));
        }
    }

    /// Whether the card that asks about new versions is there this time.
    fn asks_again(&self, ctx: &egui::Context) {
        notice::opened(ctx, &self.updates, (!cfg!(test)).then(platform::room));
    }

    /// How much higher the window is for it, over a popup that's this high.
    fn above(&self, ctx: &egui::Context, high: f32) -> f32 {
        if self.page == Page::Main { notice::extra(ctx, high - 2.0 * ROOM) } else { 0.0 }
    }

    fn take_events(&mut self, ctx: &egui::Context) {
        // Someone went elsewhere instead of pressing new keys. The old ones wouldn't do anything until the settings are closed.
        if self.settings.as_ref().is_some_and(settings::Settings::listening) && ctx.input(|i| i.viewport().focused == Some(false)) {
            self.listen(ctx, None);
        }
        while let Ok(event) = self.events.try_recv() {
            // The wheel leads to the settings as the menu does, without showing that.
            let wheel = event == Event::Middle;
            if wheel && self.settings.is_some() {
                continue;
            }
            let event = if wheel { Event::Opened { menu: true } } else { event };
            self.starts = None;
            match event {
                Event::Opened { menu } => {
                    motion::settle(!self.prefs.moving);
                    // The menu was asked for while they were open.
                    if self.settings.take().is_some() {
                        self.ask_for_keys();
                    }
                    // So does the big window, and it comes back afterwards.
                    if let Some(desk) = &mut self.desk {
                        desk.shown = false;
                    }
                    self.turn_to(ctx, if menu { Page::Menu } else { Page::Main });
                    self.free = platform::free_height();
                    // A file that couldn't be read the last time gets another chance.
                    self.logos.retain(|_, logo| logo.picture.is_some());
                    // If it closed with a button held down, nobody heard it being let go, and a slider would still hang on to the
                    // pointer. Nor should something still have the focus from last time.
                    ctx.input_mut(|i| i.pointer = Default::default());
                    ctx.memory_mut(|m| m.stop_text_input());
                    (self.waiting, self.unseen, self.problem, self.list, self.open_at, self.shown_at) = (false, true, false, None, None, None);
                    [drawer(), under(), tuck(), passed(false, false), passed(false, true), passed(true, false), passed(true, true)].into_iter().for_each(|id| motion::jump(ctx, id, 0.0));
                    (self.drawer, self.under, self.tuck) = (0.0, 0.0, 0.0);
                    (self.opened, self.had_focus) = (Instant::now(), false);
                    self.watch(true);
                    self.asks_again(ctx);
                    // Written down once it closes: saving takes a moment, and the popup would come that much later.
                    let mut kept = self.reader.kept.lock().unwrap();
                    let here = platform::anchor();
                    self.elsewhere |= std::mem::replace(&mut kept.anchor, here) != here;
                }
                Event::Shown if self.desk.as_ref().is_some_and(|desk| desk.shown) => {}
                Event::Big => {
                    motion::settle(!self.prefs.moving);
                    self.logos.retain(|_, logo| logo.picture.is_some());
                    self.show_desk(ctx, How::Front);
                }
                Event::Shown => {
                    self.take_rows();
                    self.unseen = false;
                    motion::begin(ctx, opening());
                }
                Event::Beside if self.settings.is_some() || self.desk.as_ref().is_some_and(|desk| desk.shown) => {}
                Event::Beside => self.close(ctx),
                Event::Closed => {
                    self.put_away();
                    if self.desk.is_some() {
                        self.show_desk(ctx, How::Back);
                    }
                    self.keep_place();
                }
                Event::Swap if self.prefs.swap && self.settings.is_none() => self.other_side(),
                Event::Swap | Event::Middle => {}
                Event::Keys(1) => self.other_side(),
                Event::Keys(_) => self.hush(None),
                Event::Refused(which) => self.taken[which] = true,
            }
            if wheel {
                self.open_settings(ctx, settings::Section::Devices);
            }
        }
    }

    /// A small sound, if somebody turned those on.
    fn ring(&mut self, chime: Chime, wait: Duration) {
        let loud = match self.prefs.sounds {
            0 => return,
            1 => 0.16,
            _ => 0.4,
        };
        #[cfg(test)]
        {
            let _ = (loud, wait);
            self.rung.push(chime);
        }
        #[cfg(not(test))]
        mixer::chime::play(chime, loud, wait);
    }

    fn take_rows(&mut self) {
        self.rows = self.state().apps;
    }

    /// Another page, from its top.
    fn turn_to(&mut self, ctx: &egui::Context, page: Page) {
        self.scroll[0] = 0.0;
        motion::jump(ctx, scrolled(0), 0.0);
        self.page = page;
    }

    /// To the output on the other side of the switch, without opening anything.
    fn other_side(&mut self) {
        let to = {
            // In the order that `reader::follow` has them. The other way round, each thread could wait for the other for ever.
            let kept = self.reader.kept.lock().unwrap();
            let state = self.reader.state.lock().unwrap();
            let sides = [0, 1].map(|side| kept.switch[side].as_ref().and_then(|half| half.find(&state.outputs)).map(|o| o.id.clone()));
            // The first that's there and isn't in use. If neither is in use, that's the first favourite.
            sides.into_iter().flatten().find(|id| Some(id) != state.current.as_ref())
        };
        if let Some(to) = to {
            self.choose(to);
        }
    }

    fn choose(&mut self, id: String) {
        {
            let mut state = self.reader.state.lock().unwrap();
            if state.current.as_ref() == Some(&id) {
                return;
            }
            // It shows at once, and is put right if Windows says no.
            state.current = Some(id.clone());
        }
        self.reader.follow();
        self.reader.ask(Ask::Output(id));
        // Heard from the new one.
        self.ring(Chime::Swap, Duration::from_millis(250));
    }

    fn choose_mic(&mut self, id: String) {
        if self.reader.state.lock().unwrap().mic.replace(id.clone()).as_ref() == Some(&id) {
            return;
        }
        self.ring(Chime::Swap, Duration::ZERO);
        self.reader.ask(Ask::Input(id));
    }

    /// Gives a program its own output, or the same as all others.
    fn give(&mut self, key: &str, to: Option<String>) {
        if self.rows.iter().any(|row| row.key == key && row.own == to) {
            return;
        }
        {
            let mut kept = self.reader.kept.lock().unwrap();
            match &to {
                Some(id) => kept.given.insert(key.to_owned(), id.clone()),
                None => kept.given.remove(key),
            };
        }
        self.change(key, |app| (app.own, app.late) = (to.clone(), false));
        self.reader.ask(Ask::Own(key.to_owned(), to));
        self.save();
        self.reader.tell_rules();
        self.ring(Chime::Swap, Duration::from_millis(250));
    }

    /// Mutes the microphone or not, or whichever it isn't now.
    fn hush(&mut self, on: Option<bool>) {
        let on = {
            let mut state = self.reader.state.lock().unwrap();
            if state.mic.is_none() {
                return;
            }
            state.talk.muted = on.unwrap_or(!state.talk.muted);
            state.talk.muted
        };
        self.reader.follow();
        self.reader.ask(Ask::TalkMute(on));
        self.ring(if on { Chime::Mute } else { Chime::Unmute }, Duration::ZERO);
    }

    /// Mutes everything or not.
    fn silence(&mut self, on: bool) {
        self.reader.state.lock().unwrap().whole.muted = on;
        self.reader.ask(Ask::WholeMute(on));
    }

    /// How things are, the way the settings want them shown.
    fn state(&self) -> State {
        let mut state = self.reader.state.lock().unwrap().clone();
        self.prefs.dress(&mut state);
        state.apps.retain(|app| !self.prefs.hidden.contains_key(&app.key));
        state
    }

    /// What was said about an output goes along when that's plugged in elsewhere. What's kept already has it.
    fn carry(&mut self) {
        let moved = std::mem::take(&mut self.reader.kept.lock().unwrap().moved);
        moved.iter().for_each(|(from, to)| self.prefs.carry(from, to));
    }

    /// Another try with settings that another program had open. What they say counts from now on.
    fn read_late(&mut self) -> bool {
        self.again = Instant::now() + AGAIN;
        let late = self.reader.read_late();
        if late {
            self.prefs = self.reader.prefs();
            platform::set_anchor(self.reader.kept.lock().unwrap().anchor);
            platform::opens_big(self.prefs.big || self.desk.is_some());
            self.ask_for_keys();
            motion::settle(!self.prefs.moving);
        }
        late
    }

    /// Settings that couldn't be opened are tried again every minute, and so are those that couldn't be written.
    fn try_again(&mut self, ctx: &egui::Context) {
        let waits = |reader: &Reader| reader.unread() || reader.unsaved();
        if waits(&self.reader) && self.again <= Instant::now() && (self.read_late() || !self.reader.unread()) {
            self.reader.save();
        }
        if waits(&self.reader) {
            ctx.request_repaint_after(self.again.saturating_duration_since(Instant::now()));
        }
    }

    /// Writes down what's kept. If the file couldn't be opened before, what's in there comes first.
    fn save(&mut self) {
        self.elsewhere = false;
        self.read_late();
        self.reader.save();
    }

    /// After changing them: they're written down, and everybody who goes by them hears it.
    fn keep_prefs(&mut self) {
        {
            let mut kept = self.reader.kept.lock().unwrap();
            kept.moved.drain(..).for_each(|(from, to)| self.prefs.carry(&from, &to));
            kept.prefs = self.prefs.clone();
        }
        self.save();
        self.reader.tell_rules();
        self.ask_for_keys();
        platform::opens_big(self.prefs.big || self.desk.is_some());
        motion::settle(!self.prefs.moving);
    }

    /// While the settings listen for new keys, the old ones must be free to be pressed.
    fn ask_for_keys(&mut self) {
        self.taken = [false; 3];
        let busy = self.settings.as_ref().is_some_and(settings::Settings::listening);
        platform::set_shortcuts(if busy { [None; 3] } else { self.prefs.keys });
    }

    /// How big the window has to be for what's shown now.
    fn whole(&self, state: &State) -> Vec2 {
        if self.page == Page::Menu {
            return menu::size(&MENU, &self.updates) + Vec2::splat(2.0 * ROOM);
        }
        let mut size = window_size(self.page, self.many());
        if self.page == Page::Main {
            size = self.main_size();
            // While the list closes, the window stays: it's see-through where nothing's drawn, and changing its size takes long.
            let (drawn, opened, tucked) = (self.drawn_out(state), self.opened_out(state), self.tucked(state));
            size.y += self.extra(state) + if self.tuck.max(tucked) > 0.0 { (self.drawer + self.under - self.tuck).max(drawn + opened - tucked) } else { self.drawer.max(drawn) + self.under.max(opened) };
        }
        size
    }

    /// How high the popup is without the rows.
    const BARE: f32 = MARGIN + SWITCH + ABOVE + BELOW;

    /// The main page with its shadow, as wide and as high as it was pulled, without what may open in it.
    fn main_size(&self) -> Vec2 {
        vec2(pull::across(), Self::BARE + self.row() * self.many() as f32) + Vec2::splat(2.0 * ROOM)
    }

    /// How small and how big it can be pulled: from as it comes to where every program has a high row.
    fn limits(&self) -> Limits {
        let rows = |many: usize, high: f32| Self::BARE + high * (many + usize::from(self.over_everything())) as f32;
        let least = rows(self.many_by_itself(), ROW);
        Limits { least: vec2(WIDTH, least), most: vec2(WIDEST, rows(self.rows.len().max(1), TALL_ROW).max(least)) }
    }

    /// How many programs are in view and how high each row is, going by how high the popup was pulled. First there are more rows, then
    /// they spread out.
    fn spread(&self) -> (usize, f32) {
        let itself = self.many_by_itself();
        if !pull::is_high() {
            return (itself, ROW);
        }
        let limits = self.limits();
        let over = usize::from(self.over_everything());
        let high = pull::high(limits.least.y, limits.most.y) - Self::BARE;
        // A hair more, as the numbers aren't whole.
        let many = ((high / ROW + 0.01) as usize).saturating_sub(over).clamp(itself, self.rows.len().max(itself));
        (many, (high / (many + over) as f32).clamp(ROW, TALL_ROW))
    }

    fn row(&self) -> f32 {
        self.spread().1
    }

    /// Whether there's a slider for everything over the programs.
    fn over_everything(&self) -> bool {
        self.prefs.whole && !self.rows.is_empty()
    }

    /// What's there besides the programs: the slider for everything, and that Windows refused something.
    fn extra(&self, state: &State) -> f32 {
        self.over_all() + if state.refused { OPTION } else { 0.0 }
    }

    /// How high the slider for everything over the programs is. Without any, it's there in their place.
    fn over_all(&self) -> f32 {
        if self.over_everything() { self.row() } else { 0.0 }
    }

    /// Whether the list has a slider at its foot. For the outputs there may be one already.
    fn has_level(&self, state: &State, input: bool) -> bool {
        if input { state.mic.is_some() } else { state.current.is_some() && !self.prefs.whole && !self.rows.is_empty() }
    }

    /// How high the list under the buttons is once it's open, with the gap over it.
    fn drawn_out(&self, state: &State) -> f32 {
        self.list.map_or(0.0, |input| BESIDE + 2.0 * AROUND + OPTION * self.choices(state, input) as f32 + if self.has_level(state, input) { ROW } else { 0.0 })
    }

    /// The same for the list under a program's row.
    fn opened_out(&self, state: &State) -> f32 {
        let open = self.shown_at.is_some() && self.shown_at == self.open_at;
        if open { 2.0 * AROUND + UNDER + OPTION * self.places(state) as f32 } else { 0.0 }
    }

    /// The program whose list that is.
    fn at(&self) -> Option<&Row> {
        self.rows.iter().find(|row| self.shown_at.as_ref() == Some(&row.key))
    }

    /// How many rows of it are in view.
    fn places(&self, state: &State) -> usize {
        let rest = self.main_size().y - 2.0 * ROOM - self.tucked(state) + self.extra(state) + 2.0 * AROUND + UNDER;
        let room = ((self.tall - rest) / OPTION).max(2.0) as usize;
        (1 + state.choices_for(self.at().and_then(|row| row.own.as_deref())).len()).min(CHOICES).min(room)
    }

    /// How many rows of that list are in view.
    fn choices(&self, state: &State, input: bool) -> usize {
        let rest = self.main_size().y - 2.0 * ROOM - self.tucked(state) + self.extra(state) + BESIDE + 2.0 * AROUND + if self.has_level(state, input) { ROW } else { 0.0 };
        let room = ((self.tall - rest) / OPTION).max(2.0) as usize;
        state.choices(input).len().clamp(1, CHOICES).min(room)
    }

    /// How many programs are in view. With more, they scroll.
    fn many(&self) -> usize {
        self.spread().0
    }

    /// The same while nobody has pulled the popup.
    fn many_by_itself(&self) -> usize {
        // Whatever else is open, the lists need some room too.
        let room = ((self.tall - MARGIN - SWITCH - ABOVE - BELOW - ROW) / ROW).max(1.0) as usize;
        self.rows.len().clamp(1, self.prefs.rows).min(room)
    }

    /// How much lower the programs get for the list that's open, on a screen without room for both. They scroll then.
    fn tucked(&self, state: &State) -> f32 {
        let list = if let Some(input) = self.list {
            BESIDE + 2.0 * AROUND + OPTION * state.choices(input).len().clamp(1, LEAST) as f32 + if self.has_level(state, input) { ROW } else { 0.0 }
        } else if self.shown_at.is_some() && self.shown_at == self.open_at {
            2.0 * AROUND + UNDER + OPTION * LEAST as f32
        } else {
            return 0.0;
        };
        let room = ((self.tall - MARGIN - SWITCH - ABOVE - BELOW - self.extra(state) - list) / self.row()).max(1.0) as usize;
        self.row() * self.many().saturating_sub(room) as f32
    }

    /// Where a list is that may be longer than what's in view of it. The wheel moves it over `zone`.
    fn roll(&mut self, ui: &egui::Ui, which: usize, sheet: Rect, list: Rect, all: f32, each: f32, zone: Rect) -> f32 {
        let more = (all - list.height()).max(0.0);
        // What's behind something else stays where it is.
        let behind = which != 3 && self.settings.as_ref().is_some_and(settings::Settings::covered);
        if more > 0.0 && !behind && ui.rect_contains_pointer(zone) {
            self.scroll[which] -= notches(ui.ctx()) * each;
        }
        self.scroll[which] = self.scroll[which].clamp(0.0, more);
        let scroll = motion::follow(ui.ctx(), scrolled(which), self.scroll[which], motion::QUICK);
        if more > 0.0 {
            let track = Rect::from_min_max(pos2(sheet.right() - 6.0, list.top() + 8.0), pos2(sheet.right() - 3.0, list.bottom() - 8.0));
            let long = track.height() * list.height() / (list.height() + more);
            let bar = Rect::from_min_size(track.min + vec2(0.0, (track.height() - long) * scroll.min(more) / more), vec2(3.0, long));
            ui.painter().rect_filled(bar, CornerRadius::same(2), white(46));
        }
        scroll
    }

    /// Whether it's the second click of a double one on a list that closed with the first. By then something else is there, or the popup
    /// no longer reaches that far, and nobody means that.
    fn second_click(&mut self, ctx: &egui::Context) -> bool {
        let (pressed, over) = ctx.input(|i| (i.pointer.any_pressed(), !i.pointer.any_down()));
        if pressed {
            let now = pressed_at(ctx);
            self.twice = self.chose.take().zip(now).is_some_and(|((then, there), (now, here))| now - then < 0.5 && (here - there).length() < 6.0);
        }
        let twice = self.twice;
        self.twice &= !over;
        twice
    }

    /// Whether a row is more than one away from what's in view. The very next one has to be there for the keyboard to get to it, and
    /// that may be quicker than the list, so where the list is going counts as well.
    fn far(&self, which: usize, at: usize, each: f32, scroll: f32, list: Rect) -> bool {
        self.far_from(which, at as f32 * each, each, scroll, list)
    }

    fn far_from(&self, which: usize, top: f32, each: f32, scroll: f32, list: Rect) -> bool {
        [scroll, self.scroll[which]].iter().all(|scroll| top + each < scroll - 1.0 || top > scroll + list.height() + 1.0)
    }

    /// When the keyboard gets to a row that's out of view, the list goes along.
    fn reveal(&mut self, ctx: &egui::Context, which: usize, list: Rect, at: usize, each: f32, parts: &[Id]) {
        self.reveal_from(ctx, which, list, at as f32 * each, each, parts);
    }

    fn reveal_from(&mut self, ctx: &egui::Context, which: usize, list: Rect, top: f32, each: f32, parts: &[Id]) {
        let focus = ctx.memory(|m| m.focused());
        if focus != self.focus && focus.is_some_and(|id| parts.contains(&id)) {
            self.scroll[which] = self.scroll[which].min(top).max(top + each - list.height()).max(0.0);
            ctx.request_repaint();
        }
    }

    /// The bar and Alt + F4 can ask any window to close. That's for the window: Mixer goes on.
    fn asked_to_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close(ctx);
        }
    }

    /// On a low screen all of the settings are drawn smaller, or their lower part would be out of reach. False if this frame is still
    /// the size it was.
    fn fit(&mut self, ctx: &egui::Context) -> bool {
        let dots = settings::SETTINGS * ctx.pixels_per_point() / self.fitted;
        let room = if self.settings.is_some() { (self.room)(self.window) } else { None };
        let fitted = room.map_or(1.0, |(wide, high)| (wide as f32 / dots.x).min(high as f32 / dots.y).min(1.0));
        if (fitted - self.fitted).abs() < 0.001 {
            return true;
        }
        ctx.set_zoom_factor(ctx.zoom_factor() / self.fitted * fitted);
        self.fitted = fitted;
        false
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        notice::drawn(&ctx);
        self.carry();
        let fits = self.fit(&ctx);
        if self.settings.is_some() {
            self.draw_settings(ui);
            if self.settings.is_some() && fits {
                let size = (settings::SETTINGS * ctx.pixels_per_point()).round();
                self.window.centre((size.x as i32, size.y as i32));
            }
            self.focus = ctx.memory(|m| m.focused());
            return;
        }
        let state = self.state();
        if self.desk.as_ref().is_some_and(|desk| desk.shown) {
            self.draw_desk(ui, &state);
            self.focus = ctx.memory(|m| m.focused());
            return;
        }
        self.tall = self.free as f32 / ctx.pixels_per_point();
        pull::begin(&ctx, WIDEST);
        if self.unseen {
            // The sound thread is still taking a fresh look: who played last may have been a while ago.
            self.take_rows();
        }
        for row in &mut self.rows {
            if let Some(now) = state.apps.iter().find(|app| app.key == row.key) {
                *row = now.clone();
            } else {
                row.peak = 0.0;
            }
        }
        if self.page != Page::Main {
            (self.list, self.open_at) = (None, None);
        }
        self.drawer = motion::near(&ctx, motion::follow(&ctx, drawer(), self.drawn_out(&state), motion::SMOOTH));
        self.under = motion::near(&ctx, motion::follow(&ctx, under(), self.opened_out(&state), motion::SMOOTH));
        let tuck = motion::near(&ctx, motion::follow(&ctx, tuck(), self.tucked(&state), motion::SMOOTH));
        if tuck != self.tuck {
            self.tuck = tuck;
            // The program whose list opens stays in view.
            if let Some(at) = self.open_at.as_ref().and_then(|open| self.rows.iter().position(|row| row.key == *open)) {
                let (each, high) = (self.row(), self.row() * self.many() as f32 - tuck);
                self.scroll[0] = self.scroll[0].max(each * (at + 1) as f32 - high).min(each * at as f32);
            }
        }
        if self.under == 0.0 && self.shown_at != self.open_at {
            // The last one has closed. Another that's waiting for its turn starts at its top.
            self.shown_at = self.open_at.clone();
            self.scroll[1] = 0.0;
            motion::jump(&ctx, scrolled(1), 0.0);
            ctx.request_repaint();
        }
        let whole = self.whole(&state);
        // It's drawn against the bar, wherever the window is by now: when that grows, nothing below the list moves.
        let seen = if self.page == Page::Main { self.main_size() + vec2(0.0, self.extra(&state) + self.drawer + self.under - self.tuck) } else { whole };
        let above = self.above(&ctx, seen.y);
        let top = if platform::hangs() { 0.0 } else { motion::near(&ctx, ctx.content_rect().height() - seen.y - above) };
        let seen = seen + vec2(0.0, above);
        let all = Rect::from_min_size(pull::corner(&ctx, seen).unwrap_or(pos2(menu::across(&ctx, seen.x), top)), seen).shrink(ROOM);
        let sheet = notice::beside(&ctx, all, above);
        let asks = notice::card_at(&ctx, all);
        let (focused, escape, beside) = ctx.input(|i| {
            let beside = i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !sheet.contains(at) && !(self.page == Page::Main && pull::holds(i, sheet, at)) && !(self.page == Page::Main && notice::on_badge(&self.updates, sheet, at)) && !asks.is_some_and(|card| card.contains(at)));
            (i.viewport().focused == Some(true), i.key_pressed(Key::Escape), beside)
        });
        let again = self.second_click(&ctx);
        let beside = beside && !again;
        // Clicking anywhere else closes it, on the shadow too.
        let left = !focused && self.had_focus && self.opened.elapsed() > SETTLES;
        if focused && !self.had_focus {
            self.had_focus = true;
            platform::has_focus();
        }
        let back = escape && (self.list.is_some() || self.open_at.is_some() || self.page == Page::News);
        let escape = escape && !back;
        if back {
            (self.list, self.open_at, self.page) = (None, None, Page::Main);
        }
        if escape || beside || left {
            self.close(&ctx);
        } else if !focused && self.had_focus {
            // Lost right after opening. It may come back, but if it doesn't, nothing else would ask again.
            ctx.request_repaint_after((SETTLES + Duration::from_millis(10)).saturating_sub(self.opened.elapsed()));
        }
        // How far along opening it is, from 0 to 1.
        let open = if self.unseen {
            0.0
        } else {
            motion::run(&ctx, opening(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH))
        };
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            // It comes up a little from the bar.
            let up = vec2(0.0, motion::near(ui.ctx(), 8.0 * (1.0 - open)));
            let (sheet, all) = (sheet.translate(up), all.translate(up));
            ui.multiply_opacity(open);
            look::sheet(ui.painter(), sheet);
            if again {
                // Nothing can be pressed, and it looks as it did.
                ui.visuals_mut().disabled_alpha = 1.0;
                ui.disable();
            }
            let page = self.page;
            let logo = self.mark(ui.ctx(), 56.0);
            let draw = |painter: &Painter, at: Pos2, big: f32| {
                painter.image(logo.id(), Rect::from_center_size(at, Vec2::splat(big)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            };
            match page {
                Page::Main => {
                    self.buttons(ui, sheet, &state);
                    self.programs(ui, sheet, &state, open);
                    if state.refused {
                        // Its tile is right under the logos.
                        let row = Rect::from_min_max(sheet.left_bottom() + vec2(12.0, -MARGIN - OPTION), sheet.right_bottom() - vec2(12.0, MARGIN));
                        if refused(ui, row, popup::here("Windows wouldn’t switch", "That didn’t work")) {
                            platform::open_page("ms-settings:sound");
                            self.close(&ui.ctx().clone());
                        }
                    }
                    if notice::badge(ui, sheet, &self.updates) {
                        self.page = Page::News;
                    }
                }
                Page::Menu => self.menu(ui, sheet),
                Page::News => {
                    if !notice::page(ui, sheet, &self.updates, NAME, &draw) {
                        self.page = Page::Main;
                    }
                }
            }
            if page == Page::Main && self.page == Page::Main && self.settings.is_none() && self.drawer == 0.0 && self.under == 0.0 && !state.refused {
                pull::edges(ui, sheet, self.limits(), |at| notice::on_badge(&self.updates, sheet, at));
            }
            if page == Page::Main && self.page == Page::Main && self.settings.is_none()
                && let Some(answer) = notice::ask(ui, all, NAME, &draw)
            {
                self.updates.answer(answer);
            }
        });
        self.focus = ctx.memory(|m| m.focused());
        if self.settings.is_some() || self.desk.as_ref().is_some_and(|desk| desk.shown) {
            // It's another window from the next frame on.
            return;
        }
        self.lively.store(self.page == Page::Main && self.prefs.loud, Relaxed);
        // Another page may have been asked for just now.
        let size = if escape || beside || left { whole } else { self.whole(&state) };
        let size = size + vec2(0.0, self.above(&ctx, size.y));
        let size = (size * ctx.pixels_per_point()).round();
        if size != self.size {
            self.size = size;
            ctx.request_repaint();
        }
        if !self.waiting && fits {
            pull::place(self.window, (size.x as i32, size.y as i32));
        }
    }

    fn close(&mut self, ctx: &egui::Context) {
        self.put_away();
        let settings = self.settings.take().is_some();
        if settings {
            self.ask_for_keys();
        }
        match &self.desk {
            // The settings or the menu had its place.
            Some(desk) if !desk.shown => self.show_desk(ctx, if settings { How::Front } else { How::Back }),
            Some(_) => self.close_desk(),
            None if settings => self.window.gather(),
            None => self.window.hide(),
        }
        self.keep_place();
    }

    fn put_away(&mut self) {
        pull::let_go();
        self.had_focus = false;
        self.updates.seen();
        self.watch(false);
    }

    /// Where the icon was pressed, if that isn't written down yet.
    fn keep_place(&mut self) {
        if self.elsewhere {
            self.save();
        }
    }

    /// Where sound comes out and where it goes in, each with a list to choose from.
    fn buttons(&mut self, ui: &mut egui::Ui, sheet: Rect, state: &State) {
        let wide = (sheet.width() - 2.0 * MARGIN - BESIDE) / 2.0;
        for input in [false, true] {
            let left = sheet.left() + MARGIN + if input { wide + BESIDE } else { 0.0 };
            let rect = Rect::from_min_size(pos2(left, sheet.top() + MARGIN), vec2(wide, SWITCH));
            let face = state.using(input).map(|one| state.face(one));
            let muted = if input { state.talk.muted } else { state.whole.muted };
            let can = if input { state.mic.is_some() } else { state.current.is_some() };
            let (pressed, hush) = top_button(ui, rect, input, face, can.then_some(muted), self.list == Some(input));
            if hush {
                if input { self.hush(None) } else { self.silence(!muted) }
            }
            if pressed {
                self.list = if self.list == Some(input) { None } else { Some(input) };
                if self.list.is_some() {
                    self.open_at = None;
                    self.shown = input;
                    self.scroll[1] = 0.0;
                    motion::jump(ui.ctx(), scrolled(1), 0.0);
                }
            }
        }
        if self.drawer <= BESIDE {
            return;
        }
        let top = sheet.top() + MARGIN + SWITCH;
        let seen = Rect::from_min_max(pos2(sheet.left() + MARGIN, top + BESIDE), pos2(sheet.right() - MARGIN, top + self.drawer));
        ui.painter().rect_filled(seen, CornerRadius::same(11), CARD);
        let input = self.shown;
        let choices = state.choices(input);
        let list = Rect::from_min_size(seen.min + Vec2::splat(AROUND), vec2(seen.width() - 2.0 * AROUND, OPTION * self.choices(state, input) as f32));
        let used = state.using(input).map(|one| &one.id);
        let mut chosen = None;
        ui.scope(|ui| {
            ui.set_clip_rect(seen.shrink(1.0).intersect(ui.clip_rect()));
            // Its bar goes between the rows and the edge of the card, as nothing is drawn beyond that.
            let scroll = self.roll(ui, 1, seen.expand2(vec2(2.0, 0.0)), list, OPTION * choices.len() as f32, OPTION, list);
            ui.set_clip_rect(list.intersect(ui.clip_rect()));
            for (at, one) in choices.iter().enumerate() {
                let rect = Rect::from_min_size(list.min + vec2(0.0, motion::near(ui.ctx(), at as f32 * OPTION - scroll)), vec2(list.width(), OPTION));
                if self.far(1, at, OPTION, scroll, list) {
                    continue;
                }
                // Once it closes its rows move, and the second click of a double one would be on another.
                if choice(ui, rect, &one.id, &state.face(one), input, used == Some(&one.id), one.off) && self.list == Some(input) {
                    chosen = Some((one.id.clone(), one.off));
                }
                self.reveal(ui.ctx(), 1, list, at, OPTION, &[Id::unique(("choice", one.id.as_str()))]);
            }
        });
        if choices.is_empty() {
            let words = if input { "No microphone" } else { "No output" };
            ui.painter().with_clip_rect(seen).text(list.center(), Align2::CENTER_CENTER, words, medium(13.0), QUIET);
        }
        if self.has_level(state, input) {
            let row = Rect::from_min_size(pos2(sheet.left(), list.bottom() + 1.0), vec2(sheet.width(), ROW));
            let mut foot = parts::part(ui, seen);
            foot.painter().hline(seen.left() + 10.0..=seen.right() - 10.0, motion::near(ui.ctx(), list.bottom() + 2.0) + 0.5, egui::Stroke::new(1.0, white(18)));
            self.level(&mut foot, row, state, input, false, true, 1.0);
        }
        if chosen.is_some() {
            self.chose = pressed_at(ui.ctx());
        }
        match chosen {
            // Only Windows can switch it on.
            Some((_, true)) => {
                platform::open_page("ms-settings:sound-devices");
                self.close(&ui.ctx().clone());
            }
            Some((id, false)) => {
                self.list = None;
                if input { self.choose_mic(id) } else { self.choose(id) }
                if self.prefs.close_after {
                    self.close(&ui.ctx().clone());
                }
            }
            None => {}
        }
    }

    /// The slider for everything, or for the microphone.
    fn level(&mut self, ui: &mut egui::Ui, rect: Rect, state: &State, input: bool, named: bool, foot: bool, open: f32) {
        let now = if input { state.talk } else { state.whole };
        let kind = if input { Kind::Mic } else { state.chosen().map_or(Kind::Speakers, |o| state.face(o).kind) };
        let (key, name) = if input { ("/mic", "Microphone") } else { ("/all", "All sound") };
        let shown = Line { key, name, volume: now.volume, muted: now.muted, peak: 0.0, named, foot, own: None, late: false, open: false };
        if let Some(change) = line(ui, rect, &shown, Mark::Drawing(kind), self.feel(open)) {
            self.turned_all(change, input);
        }
    }

    /// What was done with the slider for everything, or for the microphone.
    fn turned_all(&mut self, change: Change, input: bool) {
        match (change, input) {
            (Change::Volume(to), false) => {
                self.reader.state.lock().unwrap().whole.volume = to;
                self.reader.ask(Ask::WholeVolume(to));
            }
            (Change::Mute(on), false) => self.silence(on),
            (Change::Volume(to), true) => {
                self.reader.state.lock().unwrap().talk.volume = to;
                self.reader.ask(Ask::TalkVolume(to));
            }
            (Change::Mute(on), true) => self.hush(Some(on)),
            (Change::Rest, false) => self.ring(Chime::Level, Duration::ZERO),
            (Change::Rest, true) => {}
        }
    }

    fn feel(&self, open: f32) -> Feel {
        Feel { open, step: f32::from(self.prefs.step), loud: self.prefs.loud, numbers: self.prefs.numbers }
    }

    fn programs(&mut self, ui: &mut egui::Ui, sheet: Rect, state: &State, open: f32) {
        let (wide, each) = (sheet.width(), self.row());
        let top = sheet.top() + MARGIN + SWITCH + ABOVE + self.drawer;
        let first = Rect::from_min_size(pos2(sheet.left(), top), vec2(wide, each));
        if self.rows.is_empty() {
            // Nothing plays, so there's the one volume that always counts.
            return self.level(ui, first, state, false, true, false, open);
        }
        if self.prefs.whole {
            self.level(ui, first, state, false, self.prefs.names, false, open);
        }
        let list = Rect::from_min_size(first.min + vec2(0.0, self.over_all()), vec2(wide, each * self.many() as f32 - self.tuck + self.under));
        // The wheel changes volumes, but over the logos it goes through the rows. Not over the list between them.
        let logos = list.with_max_x(list.left() + 50.0);
        let open_at = self.rows.iter().position(|row| self.shown_at.as_ref() == Some(&row.key));
        let between = open_at.is_some_and(|open| {
            let top = list.top() + each * (open + 1) as f32 - motion::follow(ui.ctx(), scrolled(0), self.scroll[0], motion::QUICK);
            ui.rect_contains_pointer(list.with_min_y(top).with_max_y(top + self.under))
        });
        let scroll = self.roll(ui, 0, sheet, list, each * self.rows.len() as f32 + self.under, each, if between { Rect::NOTHING } else { logos });
        ui.scope(|ui| {
            ui.set_clip_rect(list.intersect(ui.clip_rect()));
            for (at, row) in self.rows.clone().into_iter().enumerate() {
                let down = at as f32 * each + if open_at.is_some_and(|open| at > open) { self.under } else { 0.0 };
                let rect = Rect::from_min_size(list.min + vec2(0.0, motion::near(ui.ctx(), down - scroll)), vec2(wide, each));
                if open_at == Some(at) && self.under > 0.0 {
                    self.places_under(ui, rect, &row, state);
                }
                if self.far_from(0, down, each, scroll, list) {
                    continue;
                }
                let id = Id::unique(("row", row.key.as_str()));
                let logo = self.logo(ui.ctx(), &row);
                let own = row.own.as_ref().filter(|_| self.prefs.own).and_then(|id| state.output(id)).map(|one| state.face(one));
                let place = if row.late { Some("restart to move") } else { row.elsewhere.as_deref().or(own.as_ref().map(|own| own.name.as_str())) };
                let name = place.map_or(row.name.clone(), |place| format!("{} · {place}", row.name));
                let open_here = self.open_at.as_ref() == Some(&row.key);
                let shown = Line { key: &row.key, name: &name, volume: row.volume, muted: row.muted, peak: row.peak, named: self.prefs.names, foot: false, own: own.map(|own| own.kind), late: row.late, open: open_here };
                match line(ui, rect, &shown, logo.as_ref().map_or(Mark::Letter, Mark::Logo), self.feel(cascade(open, at.saturating_sub((scroll / each) as usize)))) {
                    Some(Change::Volume(to)) => {
                        self.change(&row.key, |app| app.volume = to);
                        self.reader.ask(Ask::Volume(row.key.clone(), to));
                    }
                    Some(Change::Mute(on)) => {
                        self.change(&row.key, |app| app.muted = on);
                        self.reader.ask(Ask::Mute(row.key.clone(), on));
                        self.ring(if on { Chime::Mute } else { Chime::Unmute }, Duration::ZERO);
                    }
                    Some(Change::Rest) | None => {}
                }
                if self.prefs.own && asks_for_more(ui, rect, id) {
                    self.list = None;
                    self.open_at = if open_here { None } else { Some(row.key.clone()) };
                    ui.ctx().request_repaint();
                }
                self.reveal_from(ui.ctx(), 0, list, down, each, &[id.with("logo"), id.with("slider")]);
            }
        });
    }

    /// The outputs that a program can have for itself, in a list right under its row.
    fn places_under(&mut self, ui: &mut egui::Ui, row: Rect, app: &Row, state: &State) {
        let seen = Rect::from_min_size(pos2(row.left() + MARGIN, row.bottom()), vec2(row.width() - 2.0 * MARGIN, (self.under - UNDER).max(0.0)));
        ui.painter().rect_filled(seen, CornerRadius::same(11), CARD);
        let choices = state.choices_for(app.own.as_deref());
        let list = Rect::from_min_size(seen.min + Vec2::splat(AROUND), vec2(seen.width() - 2.0 * AROUND, OPTION * self.places(state) as f32));
        let mut chosen = None;
        ui.scope(|ui| {
            ui.set_clip_rect(seen.shrink(1.0).intersect(ui.clip_rect()));
            let scroll = self.roll(ui, 1, seen.expand2(vec2(2.0, 0.0)), list, OPTION * (1 + choices.len()) as f32, OPTION, list);
            ui.set_clip_rect(list.intersect(ui.clip_rect()));
            for (at, one) in [None].into_iter().chain(choices.into_iter().map(Some)).enumerate() {
                let rect = Rect::from_min_size(list.min + vec2(0.0, motion::near(ui.ctx(), at as f32 * OPTION - scroll)), vec2(list.width(), OPTION));
                if self.far(1, at, OPTION, scroll, list) {
                    continue;
                }
                let key = format!("own {}", one.map_or("", |one| one.id.as_str()));
                let id = one.map(|one| one.id.clone());
                let pressed = match one {
                    Some(one) => choice(ui, rect, &key, &state.face(one), false, app.own == id, one.off),
                    // Its drawing is that of where the rest goes.
                    None => {
                        let rest = state.chosen().map(|one| state.face(one));
                        let face = Face { kind: rest.as_ref().map_or(Kind::Speakers, |rest| rest.kind), name: "Same as the rest".into(), under: rest.map_or(String::new(), |rest| rest.name) };
                        choice(ui, rect, &key, &face, false, app.own.is_none(), false)
                    }
                };
                // As with the list under the buttons.
                if pressed && self.open_at.as_ref() == Some(&app.key) {
                    chosen = Some(id);
                }
                self.reveal(ui.ctx(), 1, list, at, OPTION, &[Id::unique(("choice", key.as_str()))]);
            }
        });
        if ui.rect_contains_pointer(seen) && ui.input(|i| i.pointer.secondary_clicked()) {
            // The row went up when it opened, so this is where the pointer still is.
            self.open_at = None;
        }
        if let Some(to) = chosen {
            self.chose = pressed_at(ui.ctx());
            self.open_at = None;
            self.give(&app.key, to);
            if self.prefs.close_after {
                self.close(&ui.ctx().clone());
            }
        }
    }

    fn change(&mut self, key: &str, how: impl Fn(&mut Row)) {
        self.rows.iter_mut().filter(|row| row.key == key).for_each(&how);
        self.reader.state.lock().unwrap().apps.iter_mut().filter(|row| row.key == key).for_each(&how);
    }

    /// Made once for each program, at just the size it's drawn. Made again on a screen with another scale, or when another program's
    /// file is called the same.
    fn logo(&mut self, ctx: &egui::Context, row: &Row) -> Option<TextureHandle> {
        self.logo_at(ctx, row, LOGO)
    }

    fn logo_at(&mut self, ctx: &egui::Context, row: &Row, big: f32) -> Option<TextureHandle> {
        let size = (big * ctx.pixels_per_point()).round() as u32;
        if let Some(logo) = self.logos.get(&row.key)
            && (logo.size, &logo.path) == (size, &row.path)
        {
            return logo.picture.clone();
        }
        let make = || {
            let picture = logos::find(&row.key).and_then(logos::pixels).or_else(|| icon::of_program(&row.path))?;
            let picture = shrunk(&picture, size);
            let dots = egui::ColorImage::from_rgba_unmultiplied([size as usize; 2], picture.as_raw());
            Some(ctx.load_texture(&row.key, dots, egui::TextureOptions::LINEAR))
        };
        let picture = make();
        self.logos.insert(row.key.clone(), Logo { path: row.path.clone(), size, picture: picture.clone() });
        picture
    }

    /// The app's own picture.
    fn mark(&mut self, ctx: &egui::Context, big: f32) -> TextureHandle {
        let id = Id::unique(("mark", (big * ctx.pixels_per_point()).round() as u32));
        ctx.data(|d| d.get_temp::<TextureHandle>(id)).unwrap_or_else(|| {
            let size = (big * ctx.pixels_per_point()).round() as u32;
            let whole = image::load_from_memory(include_bytes!("../assets/icon.png")).map(|picture| picture.to_rgba8()).unwrap_or_default();
            let made = ctx.load_texture("mark", egui::ColorImage::from_rgba_unmultiplied([size as usize; 2], shrunk(&whole, size).as_raw()), egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(id, made.clone()));
            made
        })
    }

    fn menu(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        match menu::draw(ui, sheet, &MENU, &self.updates) {
            None => {}
            Some(menu::Pressed::Update) => {
                platform::left_menu();
                self.turn_to(&ui.ctx().clone(), Page::News);
            }
            Some(menu::Pressed::Of(Choice::Quit)) => {
                self.window.hide();
                self.keep_place();
                platform::leave();
            }
            Some(menu::Pressed::Of(_)) => self.open_settings(&ui.ctx().clone(), settings::Section::Devices),
        }
    }
}

impl eframe::App for App {
    /// Also runs while the popup is hidden.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.asked_to_close(ctx);
        // A new version is taking over, and whatever comes in is for that one.
        if platform::is_aside() {
            return;
        }
        self.take_events(ctx);
        self.tend_desk(ctx);
        self.try_again(ctx);
        // The new version opens where this one was, and reads that from the file.
        if self.updates.stage() == Stage::Ready {
            self.keep_place();
        }
        notice::tend(&self.updates, NAME, true, true);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

/// There's something new to draw, `louder` being that it's only how loud things are. That changes all the time: it can wait for the next
/// picture that's due, and where it isn't drawn nobody needs one.
fn wake(ctx: &egui::Context, louder: bool, lively: &AtomicBool) {
    if !louder {
        ctx.request_repaint();
    } else if lively.load(Relaxed) {
        ctx.request_repaint_after(motion::BEAT);
    }
}

/// When and where the pointer is, from the corner of the window that stays where it is while that gets lower.
fn pressed_at(ctx: &egui::Context) -> Option<(f64, Vec2)> {
    ctx.input(|i| i.pointer.interact_pos().map(|at| (i.time, at - i.content_rect().max)))
}

/// How far a row has come while the popup opens: each starts a little after the one over it.
fn cascade(open: f32, at: usize) -> f32 {
    let (even, later) = (1.0 - (1.0 - open).cbrt(), 0.07 * at.min(6) as f32);
    motion::ease((even - later) / (1.0 - later))
}

/// From 0 to 1 after `what` became something else, and 1 when it has been that for a while.
fn renewed(ctx: &egui::Context, id: Id, what: &str) -> f32 {
    let last = ctx.data_mut(|d| std::mem::replace(d.get_temp_mut_or_insert_with(id, || what.to_owned()), what.to_owned()));
    let id = id.with("since");
    if last != what {
        motion::begin(ctx, id);
    }
    motion::run(ctx, id, motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH))
}

fn opening() -> Id {
    Id::unique("opening")
}

fn scrolled(which: usize) -> Id {
    Id::unique(("scroll", which))
}

fn under() -> Id {
    Id::unique("under")
}

fn tuck() -> Id {
    Id::unique("tuck")
}

fn drawer() -> Id {
    Id::unique("drawer")
}

/// Whether any of a row can be seen, and not just its edge touches.
fn in_view(ui: &egui::Ui, rect: Rect) -> bool {
    ui.is_rect_visible(rect.shrink(1.0))
}

/// How far the wheel turned in this frame, up being more.
fn notches(ctx: &egui::Context) -> f32 {
    ctx.input(|i| {
        let turned = i.events.iter().filter_map(|event| match event {
            egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                egui::MouseWheelUnit::Point => delta.y / 50.0,
                egui::MouseWheelUnit::Line => delta.y,
                egui::MouseWheelUnit::Page => delta.y * 5.0,
            }),
            _ => None,
        });
        turned.sum()
    })
}

/// Smaller without fringes: see-through dots have a colour too, which mustn't count.
fn shrunk(picture: &image::RgbaImage, size: u32) -> image::RgbaImage {
    let mut solid = image::Rgba32FImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, a] = picture.get_pixel(x, y).0.map(|c| f32::from(c) / 255.0);
        image::Rgba([r * a, g * a, b * a, a])
    });
    if picture.width() != size {
        solid = image::imageops::resize(&solid, size, size, image::imageops::FilterType::Triangle);
    }
    image::RgbaImage::from_fn(size, size, |x, y| {
        let [r, g, b, a] = solid.get_pixel(x, y).0;
        let whole = |c: f32| if a > 0.0 { (c / a * 255.0).round().clamp(0.0, 255.0) as u8 } else { 0 };
        image::Rgba([whole(r), whole(g), whole(b), (a * 255.0).round() as u8])
    })
}

/// One of the line drawings, `size` high.
fn sketch(painter: &Painter, at: Pos2, kind: Kind, size: f32, width: f32, ink: Color32) {
    // The speaker is lower than the others, and looked smaller beside them.
    let size = if kind == Kind::Speakers { size * 1.12 } else { size };
    strokes(painter, at, &drawing::of(kind), size, width, ink);
}

fn strokes(painter: &Painter, at: Pos2, lines: &[drawing::Line], size: f32, width: f32, ink: Color32) {
    for line in lines {
        let points: Vec<Pos2> = line.points.iter().map(|(x, y)| at + vec2(*x, *y) * (size / 20.0)).collect();
        paint::line(painter, &points, line.closed, width, ink);
    }
}

/// What's in use, and that there's more to choose from. Its drawing is a button of its own, which mutes, unless there's nothing to mute.
/// Which of the two was pressed.
fn top_button(ui: &egui::Ui, rect: Rect, input: bool, face: Option<Face>, muted: Option<bool>, open: bool) -> (bool, bool) {
    let (can, muted) = (muted.is_some(), muted == Some(true));
    let id = Id::unique(("top", input));
    let answer = ui.interact(rect, id, Sense::click());
    let face = face.unwrap_or_else(|| Face { kind: if input { Kind::Mic } else { Kind::Speakers }, name: "None".into(), under: String::new() });
    let face = if muted { Face { under: "Muted".into(), ..face } } else { face };
    let says = format!("{}: {} {}", if input { "Input" } else { "Output" }, face.name, face.under);
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, says.trim()));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    painter.rect_filled(rect, CornerRadius::same(11), white(15));
    let on = motion::turn(ctx, id.with("open"), open, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), !open && (answer.hovered() || answer.has_focus()), motion::QUICK);
    for (at, strong) in [(near, 12), (on, 30)] {
        if at > 0.0 {
            let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.9 + 0.1 * at, 0.8 + 0.2 * at));
            painter.rect_filled(grown, CornerRadius::same(11), white(strong).gamma_multiply(at));
        }
    }
    if answer.has_focus() {
        painter.rect_stroke(rect, CornerRadius::same(11), egui::Stroke::new(1.5, BLUE), egui::StrokeKind::Inside);
    }
    // All of the button's left end can be pressed, and the tile in it says so.
    let tile = Rect::from_center_size(rect.left_center() + vec2(20.0, 0.0), Vec2::splat(30.0));
    let mark = can.then(|| {
        let mark = ui.interact(rect.with_max_x(rect.left() + 37.0), id.with("mute"), Sense::click());
        let says = format!("{} the {}", if muted { "Unmute" } else { "Mute" }, if input { "microphone" } else { "sound" });
        mark.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &says));
        mark
    });
    let hush = mark.as_ref().is_some_and(egui::Response::clicked);
    let lit = motion::turn(ctx, id.with("mark near"), mark.as_ref().is_some_and(|mark| mark.hovered() || mark.has_focus()), motion::QUICK);
    let quiet = motion::turn(ctx, id.with("quiet"), muted, motion::QUICK);
    for (at, colour) in [(quiet, RED.gamma_multiply(0.2)), (lit, if muted { RED.gamma_multiply(0.14) } else { white(26) })] {
        if at > 0.0 {
            painter.rect_filled(Rect::from_center_size(tile.center(), tile.size() * (0.7 + 0.3 * at)), CornerRadius::same(9), colour.gamma_multiply(at));
        }
    }
    if mark.is_some_and(|mark| mark.has_focus()) {
        painter.rect_stroke(tile, CornerRadius::same(9), egui::Stroke::new(1.5, BLUE), egui::StrokeKind::Inside);
    }
    // What's new comes up from below, and its drawing grows from the middle.
    let fresh = renewed(ctx, id.with("face"), &says);
    let rise = 4.0 * (1.0 - fresh);
    // The left one is for listening and the right one for talking, whatever they are.
    let (middle, ink) = (tile.center(), TEXT.lerp_to_gamma(RED, quiet).gamma_multiply(fresh));
    let size = 18.0 * (0.7 + 0.3 * fresh);
    let kind = if input { Kind::Mic } else { face.kind };
    if muted {
        strokes(painter, middle, &drawing::muted(kind), if kind == Kind::Speakers { size * 1.12 } else { size }, 1.6, ink);
    } else {
        sketch(painter, middle, kind, size, 1.6, ink);
    }
    let left = rect.left() + 38.0;
    let room = rect.right() - 22.0 - left;
    let y = motion::near(ctx, rect.center().y);
    let up = if face.under.is_empty() { 0.0 } else { 7.5 };
    let line = |at: f32, high: f32| Rect::from_center_size(pos2(left + room / 2.0, y + at + rise), vec2(room, high));
    passing(ui, passed(input, false), line(-up, 18.0), (&face.name, 13.5, TEXT.gamma_multiply(fresh)), answer.hovered());
    if up > 0.0 {
        passing(ui, passed(input, true), line(8.0, 15.0), (&face.under, 11.0, QUIET.gamma_multiply(fresh)), answer.hovered());
    }
    // It turns over when the list opens.
    let (tip, lift) = (pos2(rect.right() - 13.5, y), 2.0 * (1.0 - 2.0 * on));
    paint::line(painter, &[tip + vec2(-3.8, -lift), tip + vec2(0.0, lift), tip + vec2(3.8, -lift)], false, 1.5, QUIET);
    (answer.clicked(), hush)
}

/// A row of the list under the buttons.
fn choice(ui: &egui::Ui, rect: Rect, key: &str, face: &Face, input: bool, on: bool, off: bool) -> bool {
    let id = Id::unique(("choice", key));
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("{} {}", face.name, face.under)));
    if !in_view(ui, rect) {
        return answer.clicked();
    }
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let lit = motion::turn(ctx, id.with("on"), on, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), !on && (answer.hovered() || answer.has_focus()), motion::QUICK);
    for (at, colour) in [(near, white(16)), (lit, BLUE.gamma_multiply(0.2))] {
        if at > 0.0 {
            let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.9 + 0.1 * at, 0.8 + 0.2 * at));
            painter.rect_filled(grown, CornerRadius::same(9), colour.gamma_multiply(at));
        }
    }
    if answer.has_focus() {
        painter.rect_stroke(rect, CornerRadius::same(9), egui::Stroke::new(1.5, BLUE), egui::StrokeKind::Inside);
    }
    let there = if off { 0.45 } else { 1.0 };
    let square = Rect::from_center_size(rect.left_center() + vec2(19.0, 0.0), Vec2::splat(25.0));
    let kind = face.kind;
    sketch(painter, square.center(), if input && kind != Kind::Headset { Kind::Mic } else { kind }, 18.0, 1.6, parts::ICON.lerp_to_gamma(TEXT, lit).gamma_multiply(there));
    // The tick has its place only where it is, so that the rest has more room.
    let end = rect.right() - 10.0 - 21.0 * lit;
    let start = square.right() + 10.0;
    let name = cut(painter, &face.name, 13.5, (end - start) * if face.under.is_empty() { 1.0 } else { 0.62 }, TEXT.gamma_multiply(there));
    let left = start + name.size().x + 12.0;
    painter.galley(pos2(start, motion::near(ctx, rect.center().y - name.size().y / 2.0)), name, TEXT);
    let under = cut(painter, &face.under, 11.5, end - left, QUIET.gamma_multiply(there));
    painter.galley(pos2(motion::near(ctx, end - under.size().x), motion::near(ctx, rect.center().y - under.size().y / 2.0)), under, QUIET);
    if lit > 0.0 {
        let middle = rect.right_center() - vec2(16.0, 0.0);
        // It's drawn as by hand: down first, and then the long way up.
        let [start, low, end] = [(-5.0, 0.3), (-1.6, 3.7), (5.0, -3.6)].map(|(x, y)| middle + vec2(x, y));
        let (down, up) = ((lit / 0.35).min(1.0), ((lit - 0.35) / 0.65).max(0.0));
        let mut points = vec![start, start.lerp(low, down)];
        if up > 0.0 {
            points.push(low.lerp(end, up));
        }
        paint::line(painter, &points, false, 2.0, Color32::from_rgb(0x6A, 0xA3, 0xFF).gamma_multiply((3.0 * lit).min(1.0)));
    }
    answer.clicked()
}

/// What a row with a slider shows.
struct Line<'a> {
    key: &'a str,
    name: &'a str,
    volume: u8,
    muted: bool,
    peak: f32,
    /// Whether its name is there without pointing at it.
    named: bool,
    /// At the foot of a list, which already says what it's for.
    foot: bool,
    /// What it plays on, if that's an output of its own.
    own: Option<Kind>,
    /// Whether it hasn't gone there yet.
    late: bool,
    /// Whether the list under it is open.
    open: bool,
}

enum Mark<'a> {
    Logo(&'a TextureHandle),
    /// Its first letter on a coloured tile.
    Letter,
    Drawing(Kind),
}

enum Change {
    /// Let go, without anything new.
    Rest,
    Volume(u8),
    Mute(bool),
}

/// How every slider is, by the settings. `open` is how far they've filled up.
#[derive(Clone, Copy)]
struct Feel {
    open: f32,
    /// What one turn of the wheel does.
    step: f32,
    loud: bool,
    numbers: bool,
}

/// A logo, a slider and the number. Clicking the logo mutes, and the wheel changes the volume wherever the row is pointed at.
fn line(ui: &egui::Ui, rect: Rect, row: &Line, face: Mark, feel: Feel) -> Option<Change> {
    let id = Id::unique(("row", row.key));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let (left, y) = (rect.left(), rect.center().y);
    let mut change = None;
    // Its last bit belongs to the next row, or the wheel would turn both there.
    let whole = rect.with_max_y(rect.bottom() - 0.1);
    let pointed = ui.rect_contains_pointer(whole);

    let logo = Rect::from_min_size(pos2(left + 18.0, motion::near(ctx, y - LOGO / 2.0)), Vec2::splat(LOGO));
    let button = ui.interact(logo.expand2(vec2(8.0, 9.0)), id.with("logo"), Sense::click());
    let says = if row.muted { "Unmute" } else { "Mute" };
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{says} {}", row.name)));
    if button.clicked() {
        change = Some(Change::Mute(!row.muted));
    }
    // With more room there's a place for the name between the logo and the slider.
    let beside = if row.named || row.foot { 0.0 } else { (rect.width() - 380.0).clamp(0.0, SPELLED) };
    let end = rect.right() - 18.0;
    let track = Rect::from_min_max(pos2(left + 56.0 + beside, y - 2.5), pos2(end - if feel.numbers { 36.0 } else { 0.0 }, y + 2.5));
    // The knob stays inside at both ends, so it's never close to the logo or the number.
    let (first, last) = (track.left() + KNOB, track.right() - KNOB);
    let slider = ui.interact(track.expand2(vec2(9.0, 15.0)), id.with("slider"), Sense::click_and_drag());
    slider.widget_info(|| egui::WidgetInfo::slider(true, f64::from(row.volume), row.name));
    // Without these a screen reader takes it to go from 0 to 0.
    ctx.accesskit_node_builder(slider.id, |node| {
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_numeric_value_step(2.0);
    });
    if !in_view(ui, rect) {
        return change;
    }
    let lit = motion::turn(ctx, id.with("lit"), row.open || button.hovered() || button.has_focus(), motion::QUICK);
    if lit > 0.0 {
        painter.rect_filled(Rect::from_center_size(logo.center(), Vec2::splat(30.0 + 5.0 * lit)), CornerRadius::same(10), white(18).gamma_multiply(lit));
    }
    let quiet = motion::turn(ctx, id.with("quiet"), row.muted, motion::QUICK);
    let shine = 1.0 - 0.68 * quiet;
    // It gives a little under the finger.
    let pressed = motion::turn(ctx, id.with("pressed"), button.is_pointer_button_down_on(), motion::QUICK);
    let logo = Rect::from_center_size(logo.center(), logo.size() * (1.0 - 0.1 * pressed));
    match face {
        Mark::Logo(picture) => {
            painter.image(picture.id(), logo, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(shine));
        }
        Mark::Letter => {
            letter(painter, logo, row.key, row.name, shine);
        }
        Mark::Drawing(kind) => {
            sketch(painter, logo.center(), kind, 18.0 * (1.0 - 0.1 * pressed), 1.6, parts::ICON.gamma_multiply(shine));
        }
    }

    own_mark(ui, id, logo.right_bottom() - Vec2::splat(3.5), row, shine);

    let mut to = f32::from(row.volume);
    let held = ui.is_enabled() && slider.is_pointer_button_down_on() && ctx.input(|i| i.pointer.button_down(PointerButton::Primary));
    if held && let Some(at) = slider.interact_pointer_pos() {
        to = (at.x - first) / (last - first) * 100.0;
    }
    if slider.double_clicked() {
        to = 100.0;
    }
    // Over the logos the wheel may be for the list.
    let turned = feel.step * notches(ctx);
    if turned != 0.0 && ui.rect_contains_pointer(whole.with_min_x(left + 50.0)) {
        // Touchpads and fine wheels turn by a little at a time. What's less than 1 counts along with the next.
        let id = id.with("turned");
        let turned = turned + ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        ctx.data_mut(|d| d.insert_temp(id, turned.fract()));
        to += turned.trunc();
    }
    if slider.has_focus() {
        ctx.memory_mut(|m| m.set_focus_lock_filter(slider.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
        to += 2.0 * ctx.input(|i| i.num_presses(Key::ArrowRight) as f32 - i.num_presses(Key::ArrowLeft) as f32);
    }
    let to = to.round().clamp(0.0, 100.0) as u8;
    if to != row.volume {
        change = Some(Change::Volume(to));
    } else if change.is_none() && (slider.drag_stopped() || slider.clicked()) {
        change = Some(Change::Rest);
    }

    // The logo says enough until it's pointed at. Then the name appears over the slider, and nothing moves out of its way: a row
    // that jumps under the pointer looks broken. One that always has a name has its slider lower to begin with. The knob passes right
    // under the words, so they're as high as the row allows.
    let spelled = ((beside - 44.0) / 16.0).clamp(0.0, 1.0);
    if spelled > 0.0 {
        let ink = TEXT.gamma_multiply(spelled * (1.0 - 0.5 * quiet));
        let galley = cut(painter, row.name, 13.0, beside - 14.0, ink);
        painter.galley(pos2(left + 56.0, motion::near(ctx, y - galley.size().y / 2.0)), galley, ink);
    }
    let (over, lower) = if row.named { (10.0, 6.0) } else { (16.0, 0.0) };
    let named = if row.named { 1.0 } else { motion::turn(ctx, id.with("named"), !row.foot && spelled == 0.0 && (row.open || pointed || button.has_focus() || slider.has_focus()), motion::QUICK) };
    if named > 0.0 {
        let galley = cut(painter, row.name, 12.0, track.width(), QUIET.gamma_multiply(named));
        // They may reach a little over the row, and so over the list for the first one.
        let mut painter = painter.clone();
        painter.set_clip_rect(painter.clip_rect().with_min_y(painter.clip_rect().top() - 2.0));
        painter.galley(pos2(track.left(), motion::near(ctx, y - over - galley.size().y / 2.0)), galley, QUIET);
    }
    let y = y + lower;
    let track = track.translate(vec2(0.0, y - rect.center().y));

    // It fills up when the popup opens.
    // The wheel, a double-click and other programs make it glide there; a finger has it right under itself.
    let glides = id.with("glides");
    if held || feel.open < 1.0 {
        motion::jump(ctx, glides, f32::from(to));
    }
    let full = motion::follow(ctx, glides, f32::from(to), motion::QUICK) / 100.0 * feel.open;
    let knob = pos2(egui::lerp(first..=last, full), y);
    let round = CornerRadius::same(3);
    painter.rect_filled(track, round, white(30));
    let blue = LINE.lerp_to_gamma(Color32::from_rgb(0x55, 0x5A, 0x60), quiet);
    painter.rect_filled(track.with_max_x(knob.x), round, blue);
    // How loud it is right now, inside the blue.
    let peak = motion::drift(ctx, id.with("peak"), if row.muted || !feel.loud { 0.0 } else { row.peak.clamp(0.0, 1.0).sqrt() }, motion::QUICK);
    if peak * full > 0.01 {
        painter.rect_filled(track.with_max_x(track.left() + (knob.x - track.left()) * peak), round, white(84));
    }
    let grown = motion::turn(ctx, id.with("held"), held, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), slider.hovered() || slider.has_focus(), motion::QUICK);
    let radius = KNOB + 0.5 * near + 1.0 * grown;
    painter.add(egui::Shadow { offset: [0, 1], blur: 4, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(Rect::from_center_size(knob, Vec2::splat(2.0 * radius)), CornerRadius::same(radius as u8)));
    painter.circle_filled(knob, radius, Color32::WHITE.lerp_to_gamma(Color32::from_rgb(0xA6, 0xAA, 0xAF), quiet));
    if slider.has_focus() {
        painter.circle_stroke(knob, radius + 2.5, egui::Stroke::new(1.5, BLUE));
    }

    if !feel.numbers {
        return change;
    }
    let number = if row.muted { "–".to_owned() } else { to.to_string() };
    painter.text(pos2(end, y), Align2::RIGHT_CENTER, number, medium(13.0), QUIET.lerp_to_gamma(TEXT, grown));
    change
}

/// On the corner of a program's logo: what it plays on, if that's an output of its own. Only a dot until it has gone there.
fn own_mark(ui: &egui::Ui, id: Id, middle: Pos2, row: &Line, shine: f32) {
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let there = motion::turn(ctx, id.with("own"), row.own.is_some() && !row.late, motion::QUICK);
    let late = motion::turn(ctx, id.with("late"), row.late, motion::QUICK);
    // The last one is still there while it goes.
    let last = id.with("own kind");
    let kind = row.own.or_else(|| ctx.data(|d| d.get_temp(last)));
    if let Some(kind) = row.own {
        ctx.data_mut(|d| d.insert_temp(last, kind));
    }
    if there > 0.0 && let Some(kind) = kind {
        let square = Rect::from_center_size(middle, Vec2::splat(BADGE * there));
        painter.rect_filled(square.expand(2.0 * there), CornerRadius::same((6.0 * there) as u8), look::PANEL);
        painter.rect_filled(square, CornerRadius::same((4.0 * there) as u8), look::PANEL.lerp_to_gamma(parts::GREY, shine));
        sketch(painter, middle, kind, 9.0 * there, 1.2, Color32::WHITE.gamma_multiply(shine * there));
    }
    if late > 0.0 {
        painter.circle_filled(middle, 6.0 * late, look::PANEL);
        painter.circle_filled(middle, 4.0 * late, look::PANEL.lerp_to_gamma(AMBER, shine));
    }
}

/// A right-click on a program's row, or the keys for that on its logo or slider. A screen reader can ask for it as well.
fn asks_for_more(ui: &egui::Ui, rect: Rect, id: Id) -> bool {
    use egui::accesskit::Action;
    let ctx = ui.ctx();
    let logo = id.with("logo");
    ctx.accesskit_node_builder(logo, |node| node.add_action(Action::ShowContextMenu));
    let focused = ctx.memory(|m| m.focused()).is_some_and(|at| at == logo || at == id.with("slider"));
    let pointed = ui.rect_contains_pointer(rect.with_max_y(rect.bottom() - 0.1));
    ctx.input(|i| {
        let keys = i.events.iter().any(|event| matches!(event, egui::Event::Key { key, pressed: true, modifiers, .. } if *key == Key::Menu || *key == Key::F10 && modifiers.shift));
        pointed && i.pointer.secondary_clicked() || focused && keys || i.has_accesskit_action_request(logo, Action::ShowContextMenu)
    })
}

/// How far a name on a top button has gone by, or what's under it.
fn passed(input: bool, under: bool) -> Id {
    Id::unique(("passed", input, under))
}

/// How long the pointer has to stay before a long name sets off, how many points it then goes in a second, and how wide its soft end is.
const STAYS: f64 = 0.35;
const WALK: f32 = 45.0;
const SOFT: f32 = 20.0;

/// Words on one line: what they say, their size and colour. Those that are too long end softly, and go by once while someone points at
/// them, until their end can be read.
fn passing(ui: &egui::Ui, id: Id, line: Rect, (words, size, ink): (&str, f32, Color32), pointed: bool) {
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let galley = painter.layout_no_wrap(words.to_owned(), medium(size), ink);
    let over = galley.size().x - line.width();
    let top = motion::near(ctx, line.center().y - galley.size().y / 2.0);
    if over <= 0.0 {
        ctx.data_mut(|d| d.remove::<(String, f64)>(id));
        motion::jump(ctx, id, 0.0);
        painter.galley(pos2(line.left(), top), galley, ink);
        return;
    }
    let gone = if pointed {
        let now = ctx.input(|i| i.time);
        let since = ctx.data_mut(|d| {
            let known = d.get_temp_mut_or_insert_with(id, || (galley.text().to_owned(), now));
            if known.0 != galley.text() {
                *known = (galley.text().to_owned(), now);
            }
            known.1
        });
        let long = f64::from(over / WALK).max(0.4);
        let at = now - since - STAYS;
        if at < 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(-at));
        } else if at < long && !motion::calm() {
            ctx.request_repaint();
        }
        // Slow at both ends.
        let part = if motion::calm() { f32::from(at >= 0.0) } else { (at / long).clamp(0.0, 1.0) as f32 };
        let gone = over * part * part * (3.0 - 2.0 * part);
        motion::jump(ctx, id, gone);
        gone
    } else {
        ctx.data_mut(|d| d.remove::<(String, f64)>(id));
        motion::follow(ctx, id, 0.0, motion::SMOOTH)
    };
    let painter = painter.with_clip_rect(line.intersect(painter.clip_rect()));
    let left = motion::near(ctx, line.left() - gone);
    // As soft as there's still something behind that end.
    let ends = [(line.left() - left, SOFT.min(gone)), (line.right() - left, SOFT.min(over - gone))];
    painter.galley(pos2(left, top), softened(galley, ends), ink);
}

/// The letters themselves get fainter towards both ends, each at its place and that wide. Something drawn over them would be seen
/// while the popup is still see-through.
fn softened(mut galley: std::sync::Arc<egui::Galley>, [left, right]: [(f32, f32); 2]) -> std::sync::Arc<egui::Galley> {
    use std::sync::Arc;
    let seen = |x: f32, (end, soft): (f32, f32), inwards: f32| if soft > 0.0 { ((x - end) * inwards / soft).clamp(0.0, 1.0) } else { 1.0 };
    for row in &mut Arc::make_mut(&mut galley).rows {
        let from = row.pos.x;
        for corner in &mut Arc::make_mut(&mut row.row).visuals.mesh.vertices {
            let x = from + corner.pos.x;
            corner.color = corner.color.gamma_multiply(seen(x, left, 1.0) * seen(x, right, -1.0));
        }
    }
    galley
}

/// On one line, with dots at the end if it's too long.
fn cut(painter: &Painter, words: &str, size: f32, wide: f32, ink: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), medium(size), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
    painter.layout_job(job)
}

/// One of the drawings to choose from.
fn chip(ui: &egui::Ui, rect: Rect, kind: Kind, on: bool) -> bool {
    let id = Id::unique(("chip", kind.name()));
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, kind.name()));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let lit = motion::turn(ctx, id.with("on"), on, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK);
    painter.rect_filled(rect, CornerRadius::same(10), white(13));
    if near > 0.0 && lit < 1.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * (0.86 + 0.14 * near));
        painter.rect_filled(grown, CornerRadius::same(10), white(14).gamma_multiply(near));
    }
    if lit > 0.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * (0.86 + 0.14 * lit));
        painter.rect_filled(grown, CornerRadius::same(10), BLUE.gamma_multiply(lit));
    }
    sketch(painter, rect.center(), kind, 19.0, 1.9, QUIET.lerp_to_gamma(Color32::WHITE, lit));
    answer.clicked()
}

/// A row for when something went wrong: a sign, and words.
fn refused(ui: &egui::Ui, rect: Rect, words: &str) -> bool {
    let id = Id::unique(("option", "refused"));
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, words));
    if !in_view(ui, rect) {
        return answer.clicked();
    }
    let (ctx, painter) = (ui.ctx(), ui.painter());
    // It grows from the middle.
    let lit = motion::turn(ctx, id.with("lit"), answer.hovered() || answer.has_focus(), motion::QUICK);
    if lit > 0.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.9 + 0.1 * lit, 0.8 + 0.2 * lit));
        painter.rect_filled(grown, CornerRadius::same(10), white(16).gamma_multiply(lit));
    }
    let square = Rect::from_center_size(rect.left_center() + vec2(6.0 + 13.0, 0.0), Vec2::splat(26.0));
    let middle = square.center();
    paint::line(painter, &[middle + vec2(0.0, -5.5), middle + vec2(0.0, 1.0)], false, 2.2, AMBER);
    painter.circle_filled(middle + vec2(0.0, 5.0), 1.4, AMBER);
    let start = square.max.x + 11.0;
    let galley = cut(painter, words, 14.0, rect.right() - 6.0 - start, TEXT);
    painter.galley(pos2(start, motion::near(ctx, rect.center().y - galley.size().y / 2.0)), galley, TEXT);
    answer.clicked()
}

/// For a program without a logo: its first letter on a coloured tile.
fn letter(painter: &Painter, place: Rect, key: &str, name: &str, shine: f32) {
    const COLOURS: [Color32; 5] = [VIOLET, BLUE, ORANGE, GREEN, RED];
    let which = key.bytes().map(usize::from).sum::<usize>() % COLOURS.len();
    painter.rect_filled(place, CornerRadius::same((place.width() * 0.28) as u8), COLOURS[which].gamma_multiply(shine));
    let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
    painter.text(place.center(), Align2::CENTER_CENTER, letter, bold(place.width() * 0.54), Color32::WHITE.gamma_multiply(shine));
}
