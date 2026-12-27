//! The popup: the switch, a row for each program, and the pages behind the other mouse button.

use crate::reader::Reader;
use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Key, Painter, PointerButton, Pos2, Rect, Sense, TextureHandle, Vec2, pos2, vec2};
use mixer::{
    NAME, drawing, icon, logos,
    keep::Half,
    mix::{App as Row, Kind, Output, State},
    sound::Ask,
};
use popup::{
    look::{self, AMBER, BLUE, GREEN, QUIET, RED, ROOM, TEXT, WIDTH, bold, medium, white},
    motion, paint,
    platform::{self, Event, Window},
};
use std::{
    collections::HashMap,
    sync::mpsc,
    time::{Duration, Instant},
};

#[cfg(test)]
mod pictures;
#[cfg(test)]
mod tests;

const MARGIN: f32 = 8.0;
const ROW: f32 = 42.0;
/// From the switch to the first row and from the last one to the edge: as far as logos are from each other, and from the sides.
const ABOVE: f32 = 8.5;
const BELOW: f32 = 9.5;
/// A row of the menu, as far around its tile on every side.
const OPTION: f32 = 38.0;
/// How high the switch is.
const SWITCH: f32 = 40.0;
/// Rows in view. With more, they scroll.
const MOST: usize = 6;
/// The drawings to choose from, and the outputs under them.
const CHIP: f32 = 40.0;
/// The line under the switch that says where the sound goes, if that's neither side.
const PLACE: f32 = 27.0;
/// Between the outputs and what's under them in the menu.
const BREAK: f32 = 9.0;
const LOGO: f32 = 25.0;
/// Half as wide as the round thing on a slider.
const KNOB: f32 = 7.5;
/// The sliders' own blue is a little lighter than the one on buttons.
const LINE: Color32 = Color32::from_rgb(0x4B, 0x8F, 0xF5);
const VIOLET: Color32 = Color32::from_rgb(0x8B, 0x7B, 0xFF);
const ORANGE: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x5C);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Main,
    Menu,
    /// Which output is on this side of the switch, and what's drawn there.
    Choose(usize),
}

/// With the room for its shadow. `many` is how many rows there are: programs, or outputs.
pub fn window_size(page: Page, many: usize) -> Vec2 {
    let height = match page {
        Page::Main => MARGIN + SWITCH + ABOVE + ROW * many.clamp(1, MOST) as f32 + BELOW,
        Page::Menu => 2.0 * MARGIN + OPTION * (many + 3) as f32 + if many > 0 { BREAK } else { 0.0 },
        Page::Choose(_) => 4.0 * MARGIN + SWITCH + CHIP + OPTION * many as f32,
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
    scroll: f32,
    /// What had the keyboard's focus in the last frame.
    focus: Option<Id>,
    /// How high the popup can be, in the screen's own dots, and in points as of this frame.
    free: i32,
    tall: f32,
    logos: HashMap<String, Logo>,
    along: bool,
    problem: bool,
    /// Where the sound went since it opened, if that was neither side of the switch. A line under it says so until it's closed, as the
    /// way back, and so that the switch doesn't move from under the pointer.
    aside: Option<String>,
    /// Drawn, but nobody has seen it yet: everything's still at its start.
    unseen: bool,
    /// Started with Windows, and not opened since.
    waiting: bool,
    watching: bool,
    opened: Instant,
    had_focus: bool,
    size: Vec2,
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
        let reader = Reader::start(platform::data_folder().join("mixer.json"), move |louder| {
            // Loudness changes all the time, and can wait for the next picture that's due.
            if louder { waker.request_repaint_after(motion::BEAT) } else { waker.request_repaint() }
        });
        platform::set_anchor(reader.kept.lock().unwrap().anchor);
        let (tell, events) = mpsc::channel();
        let waker = cc.egui_ctx.clone();
        platform::start_shell(window, move |event| {
            let _ = tell.send(event);
            waker.request_repaint();
        });
        let mut app = Self::with(window, reader, events);
        if quietly {
            app.waiting = true;
            window.hide_once_drawn();
        } else {
            // Nothing opened it, so nothing will say that it can be seen either.
            motion::settle(false);
            app.unseen = false;
            app.free = platform::free_height();
            app.watch(true);
            motion::begin(&cc.egui_ctx, opening());
        }
        app
    }

    fn with(window: Window, reader: Reader, events: mpsc::Receiver<Event>) -> Self {
        let rows = reader.state.lock().unwrap().apps.clone();
        Self {
            window,
            reader,
            events,
            page: Page::Main,
            rows,
            scroll: 0.0,
            focus: None,
            free: i32::MAX,
            tall: f32::INFINITY,
            logos: HashMap::new(),
            along: false,
            problem: false,
            aside: None,
            unseen: true,
            waiting: false,
            watching: false,
            opened: Instant::now(),
            had_focus: false,
            size: Vec2::ZERO,
        }
    }

    fn watch(&mut self, on: bool) {
        if self.watching != on {
            self.watching = on;
            self.reader.ask(Ask::Watch(on));
        }
    }

    fn take_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Opened { menu } => {
                    motion::settle(false);
                    self.turn_to(ctx, if menu { Page::Menu } else { Page::Main });
                    self.free = platform::free_height();
                    // A file that couldn't be read the last time gets another chance.
                    self.logos.retain(|_, logo| logo.picture.is_some());
                    // If it closed with a button held down, nobody heard it being let go, and a slider would still hang on to the
                    // pointer. Nor should something still have the focus from last time.
                    ctx.input_mut(|i| i.pointer = Default::default());
                    ctx.memory_mut(|m| m.stop_text_input());
                    (self.waiting, self.unseen, self.problem, self.aside) = (false, true, false, None);
                    (self.opened, self.had_focus) = (Instant::now(), false);
                    if menu {
                        self.along = platform::starts_with_windows();
                    }
                    self.watch(true);
                    let moved = {
                        let mut kept = self.reader.kept.lock().unwrap();
                        let here = platform::anchor();
                        std::mem::replace(&mut kept.anchor, here) != here
                    };
                    if moved {
                        self.reader.save();
                    }
                }
                Event::Shown => {
                    self.take_rows();
                    self.unseen = false;
                    motion::begin(ctx, opening());
                }
                Event::Closed => self.put_away(),
                Event::Middle => self.other_side(),
            }
        }
    }

    fn take_rows(&mut self) {
        self.rows = self.reader.state.lock().unwrap().apps.clone();
    }

    /// Another page, from its top. The two sides of the chooser share a list, which stays where it is.
    fn turn_to(&mut self, ctx: &egui::Context, page: Page) {
        if !matches!((self.page, page), (Page::Choose(_), Page::Choose(_))) {
            self.scroll = 0.0;
            motion::jump(ctx, scrolled(), 0.0);
        }
        self.page = page;
    }

    /// To the output on the other side of the switch, without opening anything.
    fn other_side(&mut self) {
        let to = {
            let (state, kept) = (self.reader.state.lock().unwrap(), self.reader.kept.lock().unwrap());
            let sides = [0, 1].map(|side| kept.switch[side].as_ref().and_then(|half| half.find(&state.outputs)).map(|o| o.id.clone()));
            let side = usize::from(sides[0].is_some() && sides[0] == state.current);
            sides[side].clone()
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
    }

    fn state(&self) -> State {
        self.reader.state.lock().unwrap().clone()
    }

    /// Outputs that aren't on the switch.
    fn rest(&self, state: &State) -> Vec<Output> {
        let kept = self.reader.kept.lock().unwrap();
        let on = kept.switch.clone().map(|half| half.and_then(|half| half.find(&state.outputs)).map(|o| o.id.clone()));
        state.outputs.iter().filter(|o| !on.contains(&Some(o.id.clone()))).cloned().collect()
    }

    /// How big the window has to be for what's shown now.
    fn whole(&self, state: &State) -> Vec2 {
        let mut size = window_size(self.page, self.many(state));
        if self.page == Page::Main {
            size.y += if state.refused { OPTION } else { 0.0 } + if self.aside.is_some() { PLACE } else { 0.0 };
        }
        size
    }

    /// How many rows the page has room for: programs, or outputs.
    fn many(&self, state: &State) -> usize {
        // What there's room for on the screen, under or over the rest of the page.
        let fit = |rest: f32, each: f32| ((self.tall - rest) / each).max(1.0) as usize;
        match self.page {
            Page::Main => self.rows.len(),
            Page::Menu => self.rest(state).len().min(fit(2.0 * MARGIN + 3.0 * OPTION + BREAK, OPTION)),
            Page::Choose(_) => state.outputs.len().min(fit(4.0 * MARGIN + SWITCH + CHIP, OPTION)),
        }
    }

    /// Where a list is that may be longer than what's in view of it. The wheel moves it over `zone`.
    fn roll(&mut self, ui: &egui::Ui, sheet: Rect, list: Rect, all: f32, each: f32, zone: Rect) -> f32 {
        let more = (all - list.height()).max(0.0);
        if more > 0.0 && ui.rect_contains_pointer(zone) {
            self.scroll -= notches(ui.ctx()) * each;
        }
        self.scroll = self.scroll.clamp(0.0, more);
        let scroll = motion::follow(ui.ctx(), scrolled(), self.scroll, motion::QUICK);
        if more > 0.0 {
            let track = Rect::from_min_max(pos2(sheet.right() - 6.0, list.top() + 8.0), pos2(sheet.right() - 3.0, list.bottom() - 8.0));
            let long = track.height() * list.height() / (list.height() + more);
            let bar = Rect::from_min_size(track.min + vec2(0.0, (track.height() - long) * scroll.min(more) / more), vec2(3.0, long));
            ui.painter().rect_filled(bar, CornerRadius::same(2), white(46));
        }
        scroll
    }

    /// Whether a row is more than one away from what's in view. The very next one has to be there for the keyboard to get to it, and
    /// that may be quicker than the list, so where the list is going counts as well.
    fn far(&self, at: usize, each: f32, scroll: f32, list: Rect) -> bool {
        let top = at as f32 * each;
        [scroll, self.scroll].iter().all(|scroll| top + each < scroll - 1.0 || top > scroll + list.height() + 1.0)
    }

    /// When the keyboard gets to a row that's out of view, the list goes along.
    fn reveal(&mut self, ctx: &egui::Context, list: Rect, at: usize, each: f32, parts: &[Id]) {
        let focus = ctx.memory(|m| m.focused());
        if focus != self.focus && focus.is_some_and(|id| parts.contains(&id)) {
            let top = at as f32 * each;
            self.scroll = self.scroll.min(top).max(top + each - list.height()).max(0.0);
            ctx.request_repaint();
        }
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let state = self.state();
        self.tall = self.free as f32 / ctx.pixels_per_point();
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
        let aside = state.current.clone().or(self.aside.clone());
        if let Some(chosen) = self.rest(&state).iter().find(|output| Some(&output.id) == aside.as_ref()) {
            self.aside = Some(chosen.id.clone());
        }
        let whole = self.whole(&state);
        let sheet = Rect::from_min_size(Pos2::ZERO, whole).shrink(ROOM);
        let (focused, escape, beside) = ctx.input(|i| {
            let beside = i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !sheet.contains(at));
            (i.viewport().focused == Some(true), i.key_pressed(Key::Escape), beside)
        });
        // Clicking anywhere else closes it, on the shadow too.
        let left = !focused && self.had_focus && self.opened.elapsed() > Duration::from_millis(250);
        self.had_focus |= focused;
        if escape || beside || left {
            self.close();
        } else if !focused && self.had_focus {
            // Lost right after opening. It may come back, but if it doesn't, nothing else would ask again.
            ctx.request_repaint_after(Duration::from_millis(260).saturating_sub(self.opened.elapsed()));
        }
        // How far along opening it is, from 0 to 1.
        let open = if self.unseen {
            0.0
        } else {
            motion::run(&ctx, opening(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH))
        };
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            // It comes up a little from the bar.
            let sheet = sheet.translate(vec2(0.0, motion::near(ui.ctx(), 8.0 * (1.0 - open))));
            ui.multiply_opacity(open);
            look::sheet(ui.painter(), sheet);
            match self.page {
                Page::Main => {
                    self.switch(ui, sheet, &state, None);
                    self.programs(ui, sheet, &state, open);
                    if state.refused {
                        // Its tile is right under the logos.
                        let row = Rect::from_min_max(sheet.left_bottom() + vec2(12.0, -MARGIN - OPTION), sheet.right_bottom() - vec2(12.0, MARGIN));
                        if option(ui, row, "refused", "Windows wouldn’t switch", AMBER, Tile::Alert, End::Nothing) {
                            platform::open_page("ms-settings:sound");
                            self.close();
                        }
                    }
                }
                Page::Menu => self.menu(ui, sheet, &state),
                Page::Choose(side) => self.chooser(ui, sheet, &state, side),
            }
        });
        self.focus = ctx.memory(|m| m.focused());
        // Another page may have been asked for just now.
        let size = if escape || beside || left { whole } else { self.whole(&state) };
        let size = (size * ctx.pixels_per_point()).round();
        if size != self.size {
            self.size = size;
            ctx.request_repaint();
        }
        if !self.waiting {
            self.window.place(Some((size.x as i32, size.y as i32)));
        }
    }

    fn close(&mut self) {
        self.put_away();
        self.window.hide();
    }

    fn put_away(&mut self) {
        self.had_focus = false;
        self.watch(false);
    }

    /// Two halves, one of them lit. While `choosing`, that's the side that's being changed instead of the one in use.
    fn switch(&mut self, ui: &mut egui::Ui, sheet: Rect, state: &State, choosing: Option<usize>) {
        let whole = Rect::from_min_size(sheet.min + Vec2::splat(MARGIN), vec2(WIDTH - 2.0 * MARGIN, SWITCH));
        let said = choosing.is_none() && self.aside.is_some();
        ui.painter().rect_filled(whole.with_max_y(whole.bottom() + if said { PLACE } else { 0.0 }), CornerRadius::same(11), white(13));
        if said && let Some(output) = self.aside.as_ref().and_then(|id| state.output(id)) {
            let rect = Rect::from_min_max(whole.left_bottom(), whole.right_bottom() + vec2(0.0, PLACE));
            if place(ui, rect, output, Some(&output.id) == state.current.as_ref()).clicked() {
                self.choose(output.id.clone());
            }
        }
        let inner = whole.shrink(3.0);
        let halves = self.reader.kept.lock().unwrap().switch.clone();
        for (side, half) in halves.into_iter().enumerate() {
            let rect = Rect::from_min_size(inner.min + vec2(side as f32 * inner.width() / 2.0, 0.0), vec2(inner.width() / 2.0, inner.height()));
            let output = half.as_ref().and_then(|half| half.find(&state.outputs));
            let lit = match choosing {
                Some(chosen) => chosen == side,
                None => output.is_some() && output.map(|o| &o.id) == state.current.as_ref(),
            };
            let there = output.is_some() || choosing.is_some();
            let answer = one_half(ui, rect, side, half.as_ref(), lit, there);
            if answer.clicked() {
                match (choosing, output) {
                    (Some(_), _) => self.turn_to(ui.ctx(), Page::Choose(side)),
                    (None, Some(output)) => self.choose(output.id.clone()),
                    // Nothing's there yet.
                    (None, None) if half.is_none() => self.turn_to(ui.ctx(), Page::Choose(side)),
                    (None, None) => {}
                }
            }
            if answer.secondary_clicked() {
                self.turn_to(ui.ctx(), Page::Choose(side));
            }
        }
    }

    fn programs(&mut self, ui: &mut egui::Ui, sheet: Rect, state: &State, open: f32) {
        let top = sheet.top() + MARGIN + SWITCH + ABOVE + if self.aside.is_some() { PLACE } else { 0.0 };
        let list = Rect::from_min_size(pos2(sheet.left(), top), vec2(WIDTH, ROW * self.rows.len().clamp(1, MOST) as f32));
        if self.rows.is_empty() {
            // Nothing plays, so there's the one volume that always counts.
            let kind = state.chosen().map_or(Kind::Speakers, |o| o.kind);
            let whole = Line { key: "", name: "All sound", volume: state.whole.volume, muted: state.whole.muted, peak: 0.0, named: true };
            match line(ui, list, &whole, Face::Drawing(kind), open) {
                Some(Change::Volume(to)) => {
                    self.reader.state.lock().unwrap().whole.volume = to;
                    self.reader.ask(Ask::WholeVolume(to));
                }
                Some(Change::Mute(on)) => {
                    self.reader.state.lock().unwrap().whole.muted = on;
                    self.reader.ask(Ask::WholeMute(on));
                }
                None => {}
            }
            return;
        }
        // The wheel changes volumes, but over the logos it goes through the rows.
        let scroll = self.roll(ui, sheet, list, ROW * self.rows.len() as f32, ROW, list.with_max_x(list.left() + 50.0));
        ui.scope(|ui| {
            ui.set_clip_rect(list.intersect(ui.clip_rect()));
            for (at, row) in self.rows.clone().into_iter().enumerate() {
                let rect = Rect::from_min_size(list.min + vec2(0.0, motion::near(ui.ctx(), at as f32 * ROW - scroll)), vec2(WIDTH, ROW));
                if self.far(at, ROW, scroll, list) {
                    continue;
                }
                let id = Id::unique(("row", row.key.as_str()));
                let logo = self.logo(ui.ctx(), &row);
                let name = row.elsewhere.as_ref().map_or(row.name.clone(), |place| format!("{} · {place}", row.name));
                let shown = Line { key: &row.key, name: &name, volume: row.volume, muted: row.muted, peak: row.peak, named: false };
                match line(ui, rect, &shown, logo.as_ref().map_or(Face::Letter, Face::Logo), open) {
                    Some(Change::Volume(to)) => {
                        self.change(&row.key, |app| app.volume = to);
                        self.reader.ask(Ask::Volume(row.key, to));
                    }
                    Some(Change::Mute(on)) => {
                        self.change(&row.key, |app| app.muted = on);
                        self.reader.ask(Ask::Mute(row.key, on));
                    }
                    None => {}
                }
                self.reveal(ui.ctx(), list, at, ROW, &[id.with("logo"), id.with("slider")]);
            }
        });
    }

    /// A row for each of these outputs, with a tick at one. Gives back which was clicked.
    fn outputs(&mut self, ui: &mut egui::Ui, sheet: Rect, list: Rect, outputs: &[Output], ticked: Option<&String>) -> Option<usize> {
        let scroll = self.roll(ui, sheet, list, OPTION * outputs.len() as f32, OPTION, list);
        let mut clicked = None;
        ui.scope(|ui| {
            ui.set_clip_rect(list.intersect(ui.clip_rect()));
            for (at, output) in outputs.iter().enumerate() {
                let rect = Rect::from_min_size(list.min + vec2(0.0, motion::near(ui.ctx(), at as f32 * OPTION - scroll)), vec2(list.width(), OPTION));
                if self.far(at, OPTION, scroll, list) {
                    continue;
                }
                if option(ui, rect, &output.id, &output.name, tone(output.kind), Tile::Kind(output.kind), End::Tick(ticked == Some(&output.id))) {
                    clicked = Some(at);
                }
                self.reveal(ui.ctx(), list, at, OPTION, &[Id::unique(("option", output.id.as_str()))]);
            }
        });
        clicked
    }

    fn change(&mut self, key: &str, how: impl Fn(&mut Row)) {
        self.rows.iter_mut().filter(|row| row.key == key).for_each(&how);
        self.reader.state.lock().unwrap().apps.iter_mut().filter(|row| row.key == key).for_each(&how);
    }

    /// Made once for each program, at just the size it's drawn. Made again on a screen with another scale, or when another program's
    /// file is called the same.
    fn logo(&mut self, ctx: &egui::Context, row: &Row) -> Option<TextureHandle> {
        let size = (LOGO * ctx.pixels_per_point()).round() as u32;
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

    fn menu(&mut self, ui: &mut egui::Ui, sheet: Rect, state: &State) {
        let rest = self.rest(state);
        let shown = self.many(state);
        let gap = if rest.is_empty() { 0.0 } else { BREAK };
        let row = |at: usize, gap: f32| Rect::from_min_size(sheet.min + vec2(MARGIN, MARGIN + at as f32 * OPTION + gap), vec2(WIDTH - 2.0 * MARGIN, OPTION));
        let list = Rect::from_min_size(row(0, 0.0).min, vec2(WIDTH - 2.0 * MARGIN, OPTION * shown as f32));
        if let Some(at) = self.outputs(ui, sheet, list, &rest, state.current.as_ref()) {
            self.choose(rest[at].id.clone());
        }
        if gap > 0.0 {
            let y = motion::near(ui.ctx(), row(shown, 0.0).top() + BREAK / 2.0) + 0.5 / ui.ctx().pixels_per_point();
            ui.painter().hline(sheet.left() + 14.0..=sheet.right() - 14.0, y, egui::Stroke::new(1.0, white(20)));
        }
        if option(ui, row(shown, gap), "choose", "Choose outputs", VIOLET, Tile::Sliders, End::Nothing) {
            self.turn_to(ui.ctx(), Page::Choose(0));
        }
        let words = if self.problem { "Windows refused that" } else { "Start with Windows" };
        if option(ui, row(shown + 1, gap), "along", words, BLUE, Tile::Windows, End::Switch(self.along)) {
            self.problem = platform::set_starts_with_windows(!self.along).is_err();
            self.along = platform::starts_with_windows();
        }
        if option(ui, row(shown + 2, gap), "quit", &format!("Quit {NAME}"), RED, Tile::Power, End::Nothing) {
            self.window.hide();
            platform::leave();
        }
    }

    fn chooser(&mut self, ui: &mut egui::Ui, sheet: Rect, state: &State, side: usize) {
        self.switch(ui, sheet, state, Some(side));
        let half = self.reader.kept.lock().unwrap().switch[side].clone();
        let wide = (WIDTH - 5.0 * MARGIN) / 4.0;
        for (at, kind) in Kind::ALL.into_iter().enumerate() {
            let rect = Rect::from_min_size(sheet.min + vec2(MARGIN + at as f32 * (wide + MARGIN), 2.0 * MARGIN + SWITCH), vec2(wide, CHIP));
            if chip(ui, rect, kind, half.as_ref().is_some_and(|half| half.kind == kind), half.is_some()) {
                if let Some(half) = &mut self.reader.kept.lock().unwrap().switch[side] {
                    half.kind = kind;
                }
                self.reader.save();
            }
        }
        let on = half.as_ref().and_then(|half| half.find(&state.outputs)).map(|o| &o.id);
        let list = Rect::from_min_size(sheet.min + vec2(MARGIN, 3.0 * MARGIN + SWITCH + CHIP), vec2(WIDTH - 2.0 * MARGIN, OPTION * self.many(state) as f32));
        if let Some(at) = self.outputs(ui, sheet, list, &state.outputs, on) {
            self.reader.kept.lock().unwrap().put(side, &state.outputs[at]);
            self.reader.save();
        }
    }
}

impl eframe::App for App {
    /// Also runs while the popup is hidden.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.take_events(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

fn opening() -> Id {
    Id::unique("opening")
}

fn scrolled() -> Id {
    Id::unique("scroll")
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

fn tone(kind: Kind) -> Color32 {
    match kind {
        Kind::Headset => VIOLET,
        Kind::Speakers => ORANGE,
        Kind::Screen => BLUE,
        Kind::Earbuds => GREEN,
    }
}

/// One of the line drawings, `size` high.
fn sketch(painter: &Painter, at: Pos2, kind: Kind, size: f32, width: f32, ink: Color32) {
    // The speaker is lower than the others, and looked smaller beside them.
    let size = if kind == Kind::Speakers { size * 1.12 } else { size };
    for line in drawing::of(kind) {
        let points: Vec<Pos2> = line.points.iter().map(|(x, y)| at + vec2(*x, *y) * (size / 20.0)).collect();
        paint::line(painter, &points, line.closed, width, ink);
    }
}

/// An output that's on neither side, in the middle of this line. In colour while the sound goes there.
fn place(ui: &egui::Ui, rect: Rect, output: &Output, lit: bool) -> egui::Response {
    let id = Id::unique("place");
    // As far from the edge as the halves are.
    let inner = Rect::from_min_max(rect.min + vec2(3.0, 0.0), rect.max - vec2(3.0, 3.0));
    let answer = ui.interact(inner, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, lit, &output.name));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let on = motion::turn(ctx, id.with("lit"), lit, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), !lit && (answer.hovered() || answer.has_focus()), motion::QUICK);
    if near > 0.0 {
        let grown = Rect::from_center_size(inner.center(), inner.size() * vec2(0.9 + 0.1 * near, 0.8 + 0.2 * near));
        painter.rect_filled(grown, CornerRadius::same(8), white(14).gamma_multiply(near));
    }
    if answer.has_focus() {
        painter.rect_stroke(inner, CornerRadius::same(8), egui::Stroke::new(1.5, BLUE), egui::StrokeKind::Inside);
    }
    let ink = QUIET.lerp_to_gamma(TEXT, on);
    let galley = cut(painter, &output.name, 12.0, inner.width() - 54.0, ink);
    let (drawn, gap) = (12.0, 7.0);
    let start = motion::near(ctx, inner.center().x - (drawn + gap + galley.size().x) / 2.0);
    let y = inner.center().y;
    sketch(painter, pos2(start + drawn / 2.0, y), output.kind, drawn, 1.5, QUIET.lerp_to_gamma(tone(output.kind), on));
    painter.galley(pos2(start + drawn + gap, motion::near(ctx, y - galley.size().y / 2.0)), galley, ink);
    answer
}

fn one_half(ui: &egui::Ui, rect: Rect, side: usize, half: Option<&Half>, lit: bool, there: bool) -> egui::Response {
    let id = Id::unique(("half", side));
    let answer = ui.interact(rect, id, Sense::click());
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let on = motion::turn(ctx, id.with("lit"), lit, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), !lit && (answer.hovered() || answer.has_focus()), motion::QUICK);
    // Both grow from the middle.
    for (at, strong) in [(near, 14), (on, 46)] {
        if at > 0.0 {
            let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.9 + 0.1 * at, 0.8 + 0.2 * at));
            painter.rect_filled(grown, CornerRadius::same(9), white(strong).gamma_multiply(at));
        }
    }
    if answer.has_focus() {
        painter.rect_stroke(rect, CornerRadius::same(9), egui::Stroke::new(1.5, BLUE), egui::StrokeKind::Inside);
    }
    let gone = half.is_some() && !there && answer.hovered();
    let words = half.map_or("Choose", |half| if gone { "Unplugged" } else { half.kind.name() });
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, there || half.is_none(), lit, words));
    let ink = QUIET.lerp_to_gamma(TEXT, on).gamma_multiply(if there || half.is_none() { 1.0 } else { 0.5 });
    let galley = painter.layout_no_wrap(words.to_owned(), medium(13.5), ink);
    let (drawn, gap) = (15.0, 8.0);
    let start = motion::near(ctx, rect.center().x - (drawn + gap + galley.size().x) / 2.0);
    let middle = pos2(start + drawn / 2.0, rect.center().y);
    match half {
        Some(half) => sketch(painter, middle, half.kind, drawn, 1.6, ink),
        None => {
            paint::line(painter, &[middle - vec2(5.0, 0.0), middle + vec2(5.0, 0.0)], false, 1.6, ink);
            paint::line(painter, &[middle - vec2(0.0, 5.0), middle + vec2(0.0, 5.0)], false, 1.6, ink);
        }
    }
    painter.galley(pos2(start + drawn + gap, motion::near(ctx, rect.center().y - galley.size().y / 2.0)), galley, ink);
    answer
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
}

enum Face<'a> {
    Logo(&'a TextureHandle),
    /// Its first letter on a coloured tile.
    Letter,
    Drawing(Kind),
}

enum Change {
    Volume(u8),
    Mute(bool),
}

/// A logo, a slider and the number. Clicking the logo mutes, and the wheel changes the volume wherever the row is pointed at.
fn line(ui: &egui::Ui, rect: Rect, row: &Line, face: Face, open: f32) -> Option<Change> {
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
    let track = Rect::from_min_max(pos2(left + 56.0, y - 2.5), pos2(left + 250.0, y + 2.5));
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
    let lit = motion::turn(ctx, id.with("lit"), button.hovered() || button.has_focus(), motion::QUICK);
    if lit > 0.0 {
        painter.rect_filled(Rect::from_center_size(logo.center(), Vec2::splat(30.0 + 5.0 * lit)), CornerRadius::same(10), white(18).gamma_multiply(lit));
    }
    let quiet = motion::turn(ctx, id.with("quiet"), row.muted, motion::QUICK);
    let shine = 1.0 - 0.68 * quiet;
    match face {
        Face::Logo(picture) => {
            painter.image(picture.id(), logo, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(shine));
        }
        Face::Letter => {
            const COLOURS: [Color32; 5] = [VIOLET, BLUE, ORANGE, GREEN, RED];
            let which = row.key.bytes().map(usize::from).sum::<usize>() % COLOURS.len();
            painter.rect_filled(logo, CornerRadius::same(7), COLOURS[which].gamma_multiply(shine));
            let letter = row.name.chars().next().unwrap_or('?').to_uppercase().to_string();
            painter.text(logo.center(), Align2::CENTER_CENTER, letter, bold(13.5), Color32::WHITE.gamma_multiply(shine));
        }
        Face::Drawing(kind) => {
            painter.rect_filled(logo, CornerRadius::same(7), tone(kind).gamma_multiply(shine));
            sketch(painter, logo.center(), kind, 14.5, 1.6, Color32::WHITE.gamma_multiply(shine));
        }
    }

    let mut to = f32::from(row.volume);
    let held = slider.is_pointer_button_down_on() && ctx.input(|i| i.pointer.button_down(PointerButton::Primary));
    if held && let Some(at) = slider.interact_pointer_pos() {
        to = (at.x - first) / (last - first) * 100.0;
    }
    if slider.double_clicked() {
        to = 100.0;
    }
    // Over the logos the wheel may be for the list.
    let turned = 2.0 * notches(ctx);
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
    }

    // The logo says enough until it's pointed at. Then the slider makes room for the name.
    let named = if row.named { 1.0 } else { motion::turn(ctx, id.with("named"), pointed || button.has_focus() || slider.has_focus(), motion::QUICK) };
    if named > 0.0 {
        let galley = cut(painter, row.name, 12.0, track.width(), QUIET.gamma_multiply(named));
        painter.galley(pos2(track.left(), motion::near(ctx, y - 9.5 - galley.size().y / 2.0)), galley, QUIET);
    }
    let y = y + motion::near(ctx, 6.0 * named);
    let track = track.translate(vec2(0.0, y - rect.center().y));

    // It fills up when the popup opens.
    let full = f32::from(to) / 100.0 * open;
    let knob = pos2(egui::lerp(first..=last, full), y);
    let round = CornerRadius::same(3);
    painter.rect_filled(track, round, white(30));
    let blue = LINE.lerp_to_gamma(Color32::from_rgb(0x55, 0x5A, 0x60), quiet);
    painter.rect_filled(track.with_max_x(knob.x), round, blue);
    // How loud it is right now, inside the blue.
    let peak = motion::drift(ctx, id.with("peak"), if row.muted { 0.0 } else { row.peak.clamp(0.0, 1.0).sqrt() }, motion::QUICK);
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

    let number = if row.muted { "–".to_owned() } else { to.to_string() };
    painter.text(pos2(left + 286.0, y), Align2::RIGHT_CENTER, number, medium(13.0), QUIET.lerp_to_gamma(TEXT, grown));
    change
}

/// On one line, with dots at the end if it's too long.
fn cut(painter: &Painter, words: &str, size: f32, wide: f32, ink: Color32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(words.to_owned(), medium(size), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
    painter.layout_job(job)
}

/// One of the four drawings to choose from.
fn chip(ui: &egui::Ui, rect: Rect, kind: Kind, on: bool, can: bool) -> bool {
    let id = Id::unique(("chip", kind.name()));
    let answer = ui.interact(rect, id, if can { Sense::click() } else { Sense::hover() });
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, can, on, kind.name()));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let lit = motion::turn(ctx, id.with("on"), on, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), can && (answer.hovered() || answer.has_focus()), motion::QUICK);
    painter.rect_filled(rect, CornerRadius::same(10), white(13));
    if near > 0.0 && lit < 1.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * (0.86 + 0.14 * near));
        painter.rect_filled(grown, CornerRadius::same(10), white(14).gamma_multiply(near));
    }
    if lit > 0.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * (0.86 + 0.14 * lit));
        painter.rect_filled(grown, CornerRadius::same(10), tone(kind).gamma_multiply(lit));
    }
    sketch(painter, rect.center(), kind, 19.0, 1.9, QUIET.lerp_to_gamma(Color32::WHITE, lit).gamma_multiply(if can { 1.0 } else { 0.45 }));
    answer.clicked()
}

/// What's drawn on a row's tile.
enum Tile {
    Kind(Kind),
    Sliders,
    Windows,
    Power,
    Alert,
}

/// What's at the end of a row.
enum End {
    Nothing,
    Switch(bool),
    Tick(bool),
}

/// A row of the menu: a coloured tile with a drawing, words, and a switch or a tick.
fn option(ui: &egui::Ui, rect: Rect, key: &str, words: &str, colour: Color32, tile: Tile, end: End) -> bool {
    let id = Id::unique(("option", key));
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| match end {
        End::Switch(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, words),
        End::Tick(on) => egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, words),
        End::Nothing => egui::WidgetInfo::labeled(egui::Role::Button, true, words),
    });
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
    let (middle, ink) = (square.center(), Color32::WHITE);
    painter.rect_filled(square, CornerRadius::same(7), colour);
    match tile {
        Tile::Kind(kind) => sketch(painter, middle, kind, 15.0, 1.6, ink),
        Tile::Windows => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                painter.rect_filled(Rect::from_center_size(middle + 3.25 * vec2(x, y), Vec2::splat(5.5)), CornerRadius::same(1), ink);
            }
        }
        Tile::Power => {
            let centre = middle + vec2(0.0, 0.5);
            paint::line(painter, &paint::arc(centre, 5.75, 0.12, 0.88), false, 1.75, ink);
            paint::line(painter, &[centre + vec2(0.0, -6.75), centre + vec2(0.0, -1.5)], false, 1.75, ink);
        }
        Tile::Sliders => {
            for (y, x) in [(-3.5, 2.5), (3.5, -2.5)] {
                paint::line(painter, &[middle + vec2(-6.5, y), middle + vec2(6.5, y)], false, 1.6, ink);
                painter.circle_filled(middle + vec2(x, y), 2.9, ink);
            }
        }
        Tile::Alert => {
            paint::line(painter, &[middle + vec2(0.0, -5.5), middle + vec2(0.0, 1.0)], false, 2.2, ink);
            painter.circle_filled(middle + vec2(0.0, 5.0), 1.4, ink);
        }
    }
    let start = square.max.x + 11.0;
    let room = rect.right() - 6.0 - start - match end { End::Nothing => 0.0, End::Switch(_) => 42.0, End::Tick(_) => 22.0 };
    let galley = cut(painter, words, 14.0, room, TEXT);
    painter.galley(pos2(start, motion::near(ctx, rect.center().y - galley.size().y / 2.0)), galley, TEXT);
    match end {
        End::Nothing => {}
        End::Switch(on) => {
            let at = motion::turn(ctx, id.with("on"), on, motion::QUICK);
            let track = Rect::from_center_size(rect.right_center() - vec2(6.0 + 17.0, 0.0), vec2(34.0, 20.0));
            painter.rect_filled(track, CornerRadius::same(10), white(38).lerp_to_gamma(BLUE, at));
            painter.circle_filled(pos2(egui::lerp(track.min.x + 10.0..=track.max.x - 10.0, at), track.center().y), 8.0, Color32::WHITE);
        }
        End::Tick(on) => {
            let at = motion::turn(ctx, id.with("tick"), on, motion::QUICK);
            if at > 0.0 {
                let middle = rect.right_center() - vec2(6.0 + 8.0, 0.0);
                let points = [(-5.0, 0.3), (-1.6, 3.7), (5.0, -3.6)].map(|(x, y)| middle + vec2(x, y) * (0.7 + 0.3 * at));
                paint::line(painter, &points, false, 2.0, LINE.gamma_multiply(at));
            }
        }
    }
    answer.clicked()
}
