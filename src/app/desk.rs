//! The big window: an upright slider for each program, side by side like on a mixing desk. It can be pulled to any size, and stays on the
//! bar and in Alt + Tab until it's closed. The popup stays as it is beside it.

use super::{parts::*, *};
use crate::icons::Icon;
use egui::{Stroke, StrokeKind};
use popup::platform::Place;

/// How small it can get, before scaling: both buttons at the top can still be read, and the sliders are long enough to be of use.
const LEAST: Vec2 = vec2(440.0, 300.0);
/// How high it is the first time.
const HIGH: f32 = 460.0;
/// Around everything, and between two strips.
const SIDE: f32 = 12.0;
const GAP: f32 = 8.0;
/// Where the strips begin.
const TOP: f32 = SIDE + SWITCH + SIDE;
/// How wide a strip is at least and at most, and the first time.
const THIN: f32 = 78.0;
const WIDE: f32 = 320.0;
const FIRST: f32 = 88.0;
/// Between what's for everything and the programs, with the line in the middle.
const APART: f32 = 17.0;
/// The logo and the words under a slider: from the strip's lower end to the slider's.
const FOOT: f32 = 92.0;
const PICTURE: f32 = 30.0;
/// The button to press and pull at.
const HANDLE: Vec2 = vec2(30.0, 16.0);
/// A list over the strips.
const LIST: f32 = 264.0;

#[derive(Default)]
pub struct Desk {
    /// Whether it has the window now. If not, the settings or the menu do for a while.
    pub shown: bool,
    /// It was asked for in the settings and comes up once they're closed.
    fresh: bool,
    /// Since when it's somewhere else than what's written down.
    moved: Option<Instant>,
    /// What's open over the strips, until that has gone: where it belongs to.
    from: Option<Rect>,
}

fn over() -> Id {
    Id::unique("over the desk")
}

/// What a strip shows.
struct Strip<'a> {
    key: &'a str,
    /// What a screen reader says, and what's written there.
    name: &'a str,
    short: &'a str,
    /// Where it plays, if that's somewhere of its own.
    place: &'a str,
    volume: u8,
    muted: bool,
    peak: f32,
    /// Darker, with an edge: for what isn't a program.
    main: bool,
    own: Option<Kind>,
    late: bool,
    open: bool,
}

/// What can be chosen from a list over the strips.
struct One {
    key: String,
    face: Face,
    on: bool,
    off: bool,
}

impl App {
    /// The window becomes the big one, however it was before.
    pub(super) fn show_desk(&mut self, ctx: &egui::Context, how: How) {
        self.starts = None;
        self.settings = None;
        (self.waiting, self.unseen, self.problem, self.page) = (false, false, false, Page::Main);
        (self.list, self.open_at, self.shown_at) = (None, None, None);
        (self.drawer, self.under, self.tuck) = (0.0, 0.0, 0.0);
        let first = self.desk.as_ref().is_none_or(|desk| desk.fresh);
        self.desk = Some(Desk { shown: true, ..Default::default() });
        let last = {
            let mut kept = self.reader.kept.lock().unwrap();
            kept.up = true;
            kept.desk
        };
        platform::opens_big(true);
        platform::has_focus();
        if first {
            self.scroll[0] = 0.0;
            motion::jump(ctx, scrolled(0), 0.0);
            if self.rows.is_empty() {
                self.take_rows();
            }
            self.save();
        }
        let strips = self.rows.len().clamp(3, 8) as f32 + 2.0;
        let size = vec2(2.0 * SIDE + strips * (FIRST + GAP) - GAP + APART - GAP, HIGH);
        self.window.unfold(last, (size.x, size.y), (LEAST.x, LEAST.y), how);
        self.size = Vec2::ZERO;
        // Whatever was held down or had the keyboard belongs to what was there before.
        ctx.input_mut(|i| i.pointer = Default::default());
        ctx.memory_mut(|m| m.stop_text_input());
        self.watch(!self.window.minimised());
        if how == How::Front {
            motion::begin(ctx, opening());
        }
        ctx.request_repaint();
    }

    pub(super) fn close_desk(&mut self) {
        self.desk = None;
        (self.list, self.open_at) = (None, None);
        self.window.gather();
        platform::opens_big(self.prefs.big);
        self.reader.kept.lock().unwrap().up = false;
        self.save();
    }

    /// What the icon opens from now on. Once the settings are closed the window is there, or gone.
    pub(super) fn opens_as(&mut self, big: bool) {
        self.prefs.big = big;
        if !big {
            self.desk = None;
            self.reader.kept.lock().unwrap().up = false;
        } else if self.desk.is_none() {
            self.desk = Some(Desk { fresh: true, ..Default::default() });
        }
    }

    /// With every look at what's new, also while it's minimised and nothing is drawn.
    pub(super) fn tend_desk(&mut self, ctx: &egui::Context) {
        if let Some(how) = self.starts {
            if self.window.is_there() {
                self.show_desk(ctx, how);
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        if !self.desk.as_ref().is_some_and(|desk| desk.shown) {
            return;
        }
        if self.window.is_lost() {
            self.show_desk(ctx, How::Minimised);
        }
        let minimised = self.window.minimised();
        // Nobody sees how loud it is then.
        self.watch(!minimised);
        self.lively.store(!minimised && self.prefs.loud, Relaxed);
        if let Some(place) = self.window.at() {
            self.was_moved(ctx, place);
        }
    }

    /// Written down once it has stayed there for a moment.
    fn was_moved(&mut self, ctx: &egui::Context, place: Place) {
        let Some(desk) = &mut self.desk else { return };
        let mut kept = self.reader.kept.lock().unwrap();
        if kept.desk != Some(place) {
            kept.desk = Some(place);
            desk.moved = Some(Instant::now());
        }
        drop(kept);
        const SETTLED: Duration = Duration::from_secs(1);
        match desk.moved.map(|since| since.elapsed()) {
            Some(gone) if gone >= SETTLED => {
                desk.moved = None;
                self.save();
            }
            Some(gone) => ctx.request_repaint_after(SETTLED - gone),
            None => {}
        }
    }

    /// It stays open for long, so programs come and go here. None does while a button is held down, and what's there keeps its place.
    fn follow_rows(&mut self, ctx: &egui::Context, state: &State) {
        if !ctx.input(|i| i.pointer.any_down()) {
            self.rows.retain(|row| state.apps.iter().any(|app| app.key == row.key));
            let new: Vec<Row> = state.apps.iter().filter(|app| self.rows.iter().all(|row| row.key != app.key)).cloned().collect();
            self.rows.extend(new);
        }
        for row in &mut self.rows {
            match state.apps.iter().find(|app| app.key == row.key) {
                Some(now) => *row = now.clone(),
                None => row.peak = 0.0,
            }
        }
        if self.open_at.as_ref().is_some_and(|open| self.rows.iter().all(|row| row.key != *open)) {
            self.open_at = None;
        }
    }

    pub(super) fn draw_desk(&mut self, ui: &mut egui::Ui, state: &State) {
        let ctx = ui.ctx().clone();
        self.follow_rows(&ctx, state);
        let open = motion::run(&ctx, opening(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH));
        let again = self.second_click(&ctx);
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let all = ctx.content_rect();
            ui.painter().rect_filled(all, 0.0, look::PANEL);
            if ui.interact(all, Id::unique("window"), Sense::DRAG).drag_started_by(PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            let covered = self.list.is_some() || self.open_at.is_some();
            let mut area = Rect::from_min_max(pos2(all.left() + SIDE, all.top() + TOP), all.max - Vec2::splat(SIDE));
            if state.refused {
                let row = area.with_min_y(area.bottom() - OPTION);
                area.max.y -= OPTION + GAP;
                if refused(ui, row.with_max_x(row.left() + 264.0), popup::here("Windows wouldn’t switch", "That didn’t work")) {
                    platform::open_page("ms-settings:sound");
                }
            }
            // The bar under them is in what's left free below.
            let mut strips = part(ui, area.expand2(vec2(0.0, SIDE)));
            if covered || again {
                // They look the same, but neither the pointer nor the keyboard gets there.
                let solid = strips.opacity();
                strips.disable();
                strips.set_opacity(solid);
            }
            let anchor = self.strips(&mut strips, area, state, open);
            if covered && ui.interact(all, Id::unique("beside"), Sense::CLICK | Sense::DRAG).clicked() {
                (self.list, self.open_at) = (None, None);
            }
            self.header(ui, all, state);
            self.lists(ui, all, area, state, anchor);
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            (self.list, self.open_at) = (None, None);
        }
    }

    /// Where sound comes out and where it goes in, and what an ordinary window has at its top.
    fn header(&mut self, ui: &mut egui::Ui, all: Rect, state: &State) {
        let ctx = ui.ctx().clone();
        let mut right = all.right() - 27.0;
        let mut pressed = [false; 3];
        for (at, (icon, says)) in [(Icon::Cross, "Close"), (Icon::Down, "Minimise"), (Icon::Sliders, "Settings")].into_iter().enumerate() {
            let middle = pos2(right, all.top() + 27.0);
            pressed[at] = icon_button(ui, middle, 30.0, icon, says).clicked();
            if at == 2 {
                notice::spot(ui.painter(), middle + vec2(8.5, -8.5), motion::turn(&ctx, Id::unique("desk spot"), self.updates.dot(), motion::QUICK));
            }
            right -= 32.0;
        }
        let room = right + 32.0 - 15.0 - 10.0 - (all.left() + SIDE);
        let wide = ((room - GAP) / 2.0).min(210.0);
        for input in [false, true] {
            let left = all.left() + SIDE + if input { wide + GAP } else { 0.0 };
            let rect = Rect::from_min_size(pos2(left, all.top() + SIDE), vec2(wide, SWITCH));
            let face = state.using(input).map(|one| state.face(one));
            let muted = if input { state.talk.muted } else { state.whole.muted };
            let can = if input { state.mic.is_some() } else { state.current.is_some() };
            let (opened, hush) = top_button(ui, rect, input, face, can.then_some(muted), self.list == Some(input));
            if hush {
                if input { self.hush(None) } else { self.silence(!muted) }
            }
            if opened {
                self.list = if self.list == Some(input) { None } else { Some(input) };
                self.open_at = None;
                self.opened_list(&ctx, state, rect);
            }
        }
        let [close, down, settings] = pressed;
        if close {
            self.close(&ctx);
        } else if down {
            self.window.minimise();
        } else if settings {
            self.open_settings(&ctx, settings::Section::Devices);
        }
    }

    /// A list has just opened: the one that's in use is in view.
    fn opened_list(&mut self, ctx: &egui::Context, state: &State, from: Rect) {
        let at = self.to_choose(state).iter().position(|one| one.on).unwrap_or(0);
        self.scroll[1] = OPTION * at.saturating_sub(CHOICES / 2) as f32;
        motion::jump(ctx, scrolled(1), self.scroll[1]);
        motion::begin(ctx, over());
        if let Some(desk) = &mut self.desk {
            desk.from = Some(from);
        }
    }

    /// Those for everything, and one for each program. Gives back where the one is whose list is open.
    fn strips(&mut self, ui: &mut egui::Ui, area: Rect, state: &State, open: f32) -> Option<Rect> {
        let ctx = ui.ctx().clone();
        let (sound, mic) = (state.current.is_some(), state.mic.is_some());
        let fixed = usize::from(sound) + usize::from(mic);
        let apart = if fixed > 0 { APART - GAP } else { 0.0 };
        let many = fixed + self.rows.len().max(1);
        let gaps = GAP * (many - 1) as f32 + apart;
        let wide = ((area.width() - gaps) / many as f32).clamp(THIN, if self.rows.is_empty() { FIRST } else { WIDE });
        // With only a few in a wide window they stay together in the middle.
        let spare = if self.rows.is_empty() { 0.0 } else { (area.width() - gaps - wide * many as f32).max(0.0) };
        let mut left = area.left() + (spare / 2.0).floor();
        let strip_at = |left: f32| Rect::from_min_size(pos2(motion::near(&ctx, left), area.top()), vec2(wide, area.height()));

        let peak = self.rows.iter().filter(|row| !row.muted).map(|row| row.peak * f32::from(row.volume) / 100.0).fold(0.0, f32::max);
        for input in [false, true] {
            if !(if input { mic } else { sound }) {
                continue;
            }
            let now = if input { state.talk } else { state.whole };
            let kind = if input { Kind::Mic } else { state.chosen().map_or(Kind::Speakers, |one| state.face(one).kind) };
            let (key, name, short) = if input { ("/mic", "Microphone", "Mic") } else { ("/all", "All sound", "All sound") };
            let shown = Strip { key, name, short, place: "", volume: now.volume, muted: now.muted, peak: if input { 0.0 } else { peak }, main: true, own: None, late: false, open: false };
            let change = strip(ui, strip_at(left), &shown, Mark::Drawing(kind), self.feel(open), false);
            self.turned(change, None, input);
            left += wide + GAP;
        }
        if fixed > 0 {
            ui.painter().vline(motion::near(&ctx, left + apart / 2.0 - GAP / 2.0), area.top() + 10.0..=area.bottom() - 10.0, Stroke::new(1.0, white(20)));
            left += apart;
        }
        let list = Rect::from_min_max(pos2(left, area.top()), pos2(area.right() - spare / 2.0, area.bottom()));
        if self.rows.is_empty() {
            ui.painter().rect_filled(list, round(13.0), CARD);
            sign(ui.painter(), list.center() - vec2(0.0, 15.0), Pic::Icon(Icon::Bars), 26.0, ICON);
            write_mid(ui.painter(), list.center() + vec2(0.0, 23.0), "Apps appear here once they play", medium(13.5), list.width() - 20.0, QUIET);
            return None;
        }

        let each = wide + GAP;
        let more = (each * self.rows.len() as f32 - GAP - list.width()).max(0.0);
        // The wheel changes volumes, but over the logos it goes through the programs. Turned sideways it does so anywhere.
        let names = list.with_min_y(list.bottom() - FOOT);
        if more > 0.0 && ui.is_enabled() {
            let over_names = ui.rect_contains_pointer(names);
            let turned = sideways(&ctx) + if over_names { notches(&ctx) } else { 0.0 };
            if ui.rect_contains_pointer(list) {
                self.scroll[0] -= turned * each;
            }
        }
        self.scroll[0] = self.scroll[0].clamp(0.0, more);
        let scroll = motion::follow(&ctx, scrolled(0), self.scroll[0], motion::QUICK).min(more);
        let mut anchor = None;
        let mut inside = part(ui, list.expand2(vec2(0.0, 2.0)));
        for (at, row) in self.rows.clone().into_iter().enumerate() {
            let id = Id::unique(("row", row.key.as_str()));
            // When one goes, the others close the gap.
            let from = motion::follow(&ctx, id.with("across"), at as f32, motion::SMOOTH) * each;
            let rect = strip_at(list.left() + from - scroll);
            let far = |scroll: f32| at as f32 * each + 2.0 * each < scroll || at as f32 * each - each > scroll + list.width();
            if far(scroll) && far(self.scroll[0]) {
                continue;
            }
            let logo = self.logo_at(&ctx, &row, PICTURE);
            let own = row.own.as_ref().filter(|_| self.prefs.own).and_then(|id| state.output(id)).map(|one| state.face(one));
            let place = if row.late { Some("restart to move") } else { row.elsewhere.as_deref().or(own.as_ref().map(|own| own.name.as_str())) };
            let is_open = self.open_at.as_ref() == Some(&row.key);
            let shown = Strip { key: &row.key, name: &row.name, short: &row.name, place: place.unwrap_or(""), volume: row.volume, muted: row.muted, peak: row.peak, main: false, own: own.as_ref().map(|own| own.kind), late: row.late, open: is_open };
            let change = strip(&mut inside, rect, &shown, logo.as_ref().map_or(Mark::Letter, Mark::Logo), self.feel(cascade(open, at)), more > 0.0);
            self.turned(change, Some(&row.key), false);
            if is_open {
                anchor = Some(rect);
            }
            if inside.is_enabled() && self.prefs.own && asks_for_more(&inside, rect, id) {
                self.open_at = Some(row.key.clone());
                self.list = None;
                self.opened_list(&ctx, state, rect);
                anchor = Some(rect);
                ctx.request_repaint();
            }
            self.reveal_across(&ctx, list.width(), at as f32 * each, wide, &[id.with("logo"), id.with("slider")]);
        }
        if more > 0.0 {
            self.bar(ui, list, more);
        }
        anchor
    }

    /// When the keyboard gets to a strip that's out of view, the others go along.
    fn reveal_across(&mut self, ctx: &egui::Context, room: f32, left: f32, wide: f32, parts: &[Id]) {
        let focus = ctx.memory(|m| m.focused());
        if focus != self.focus && focus.is_some_and(|id| parts.contains(&id)) {
            self.scroll[0] = self.scroll[0].min(left).max(left + wide - room).max(0.0);
            ctx.request_repaint();
        }
    }

    /// Under the strips, if there are more than fit. It can be pulled as well.
    fn bar(&mut self, ui: &egui::Ui, list: Rect, more: f32) {
        let track = Rect::from_min_max(pos2(list.left() + 8.0, list.bottom() + 4.0), pos2(list.right() - 8.0, list.bottom() + 7.0));
        let long = (track.width() * list.width() / (list.width() + more)).max(24.0);
        let free = (track.width() - long).max(1.0);
        let answer = ui.interact(track.expand2(vec2(0.0, 3.0)), Id::unique("desk bar"), Sense::DRAG);
        if answer.dragged() {
            self.scroll[0] = (self.scroll[0] + answer.drag_delta().x * more / free).clamp(0.0, more);
            motion::jump(ui.ctx(), scrolled(0), self.scroll[0]);
        }
        let lit = motion::turn(ui.ctx(), answer.id.with("near"), answer.hovered() || answer.dragged(), motion::QUICK);
        let at = motion::follow(ui.ctx(), scrolled(0), self.scroll[0], motion::QUICK).min(more) / more;
        let bar = Rect::from_min_size(track.min + vec2(free * at, 0.0), vec2(long, 3.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), white(50 + (50.0 * lit) as u8));
    }

    /// Does what was done with a slider: a program's, or the one for everything or the microphone.
    fn turned(&mut self, change: Option<Change>, key: Option<&str>, input: bool) {
        let Some(change) = change else { return };
        match (change, key) {
            (Change::Volume(to), Some(key)) => {
                self.change(key, |app| app.volume = to);
                self.reader.ask(Ask::Volume(key.to_owned(), to));
            }
            (Change::Mute(on), Some(key)) => {
                self.change(key, |app| app.muted = on);
                self.reader.ask(Ask::Mute(key.to_owned(), on));
                self.ring(if on { Chime::Mute } else { Chime::Unmute }, Duration::ZERO);
            }
            (Change::Rest, Some(_)) => {}
            (change, None) => self.turned_all(change, input),
        }
    }

    /// The outputs, the microphones or what one program can play on, whichever list is open.
    fn to_choose(&self, state: &State) -> Vec<One> {
        if let Some(input) = self.list {
            let used = state.using(input).map(|one| &one.id);
            return state.choices(input).into_iter().map(|one| One { key: one.id.clone(), face: state.face(one), on: used == Some(&one.id), off: one.off }).collect();
        }
        let Some(app) = self.open_at.as_ref().and_then(|open| self.rows.iter().find(|row| row.key == *open)) else { return Vec::new() };
        let rest = state.chosen().map(|one| state.face(one));
        let same = Face { kind: rest.as_ref().map_or(Kind::Speakers, |rest| rest.kind), name: "Same as the rest".into(), under: rest.map_or(String::new(), |rest| rest.name) };
        let others = state.choices_for(app.own.as_deref());
        let others = others.into_iter().map(|one| One { key: one.id.clone(), face: state.face(one), on: app.own.as_ref() == Some(&one.id), off: one.off });
        [One { key: String::new(), face: same, on: app.own.is_none(), off: false }].into_iter().chain(others).collect()
    }

    /// The list that's open, over the strips.
    fn lists(&mut self, ui: &mut egui::Ui, all: Rect, area: Rect, state: &State, anchor: Option<Rect>) {
        if self.list.is_none() && self.open_at.is_none() {
            return;
        }
        let ctx = ui.ctx().clone();
        let choices = self.to_choose(state);
        let Some(from) = anchor.or(self.desk.as_ref().and_then(|desk| desk.from)) else { return };
        let there = motion::run(&ctx, over(), motion::QUICK).map_or(1.0, |gone| motion::ease(gone / motion::QUICK));
        // Under its button, or over the slider it's for, whose logo stays in view.
        let (top, bottom) = if self.list.is_some() { (from.bottom() + 6.0, all.bottom() - SIDE) } else { (all.top() + SIDE, area.bottom() - FOOT + 4.0) };
        let rows = choices.len().clamp(1, CHOICES).min((((bottom - top) - 2.0 * AROUND) / OPTION).max(1.0) as usize);
        let size = vec2(LIST.max(if self.list.is_some() { from.width() } else { 0.0 }).min(all.width() - 2.0 * SIDE), 2.0 * AROUND + OPTION * rows as f32);
        let left = if self.list.is_some() { from.left() } else { from.center().x - size.x / 2.0 };
        let left = motion::near(&ctx, left.min(all.right() - SIDE - size.x).max(all.left() + SIDE));
        let (top, slide) = if self.list.is_some() { (top, -6.0) } else { (bottom - size.y, 6.0) };
        let sheet = Rect::from_min_size(pos2(left, motion::near(&ctx, top + slide * (1.0 - there))), size);
        // Whatever is between its parts is still on it.
        ui.interact(sheet, Id::unique("on it"), Sense::CLICK | Sense::DRAG);
        let mut ui = fade(ui, there);
        ui.painter().add(look::SHADOW.as_shape(sheet, round(13.0)));
        ui.painter().rect(sheet, round(13.0), Color32::from_rgb(0x26, 0x29, 0x2C), Stroke::new(1.0, white(28)), StrokeKind::Inside);
        if choices.is_empty() {
            write_mid(ui.painter(), sheet.center(), if self.list == Some(true) { "No microphone" } else { "No output" }, medium(13.0), size.x, QUIET);
            return;
        }
        let list = sheet.shrink(AROUND);
        let scroll = self.roll(&ui, 1, sheet.expand2(vec2(2.0, 0.0)), list, OPTION * choices.len() as f32, OPTION, list);
        ui.set_clip_rect(list.intersect(ui.clip_rect()));
        let mut chosen = None;
        for (at, one) in choices.iter().enumerate() {
            if self.far(1, at, OPTION, scroll, list) {
                continue;
            }
            let rect = Rect::from_min_size(list.min + vec2(0.0, motion::near(&ctx, at as f32 * OPTION - scroll)), vec2(list.width(), OPTION));
            let key = if self.list.is_some() { one.key.clone() } else { format!("own {}", one.key) };
            if choice(&ui, rect, &key, &one.face, self.list == Some(true), one.on, one.off) {
                chosen = Some(at);
            }
            self.reveal(&ctx, 1, list, at, OPTION, &[Id::unique(("choice", key.as_str()))]);
        }
        let Some(one) = chosen.map(|at| &choices[at]) else { return };
        self.chose = pressed_at(&ctx);
        match (self.list.take(), self.open_at.take()) {
            // Only Windows can switch it on.
            (Some(_), _) if one.off => platform::open_page("ms-settings:sound-devices"),
            (Some(true), _) => self.choose_mic(one.key.clone()),
            (Some(false), _) => self.choose(one.key.clone()),
            (None, Some(app)) => self.give(&app, (!one.key.is_empty()).then(|| one.key.clone())),
            (None, None) => {}
        }
        ctx.request_repaint();
    }
}

/// How far the wheel was turned sideways in this frame, left being more.
fn sideways(ctx: &egui::Context) -> f32 {
    ctx.input(|i| {
        let turned = i.events.iter().filter_map(|event| match event {
            egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                egui::MouseWheelUnit::Point => delta.x / 50.0,
                egui::MouseWheelUnit::Line => delta.x,
                egui::MouseWheelUnit::Page => delta.x * 5.0,
            }),
            _ => None,
        });
        turned.sum()
    })
}

/// A number, an upright slider, a logo and a name. Clicking the logo mutes, and the wheel changes the volume, but over the logo it may be
/// for going through the strips (`goes_on`).
fn strip(ui: &mut egui::Ui, rect: Rect, row: &Strip, face: Mark, feel: Feel, goes_on: bool) -> Option<Change> {
    let id = Id::unique(("row", row.key));
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let mut change = None;
    let x = motion::near(ctx, rect.center().x);
    let pointed = ui.rect_contains_pointer(rect);

    let logo = Rect::from_center_size(pos2(x, motion::near(ctx, rect.bottom() - 64.0)), Vec2::splat(PICTURE));
    let button = ui.interact(Rect::from_center_size(logo.center(), vec2((rect.width() - 8.0).min(64.0), 42.0)), id.with("logo"), Sense::click());
    let says = if row.muted { "Unmute" } else { "Mute" };
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{says} {}", row.name)));
    if button.clicked() {
        change = Some(Change::Mute(!row.muted));
    }
    let top = rect.top() + if feel.numbers { 40.0 } else { 16.0 };
    let track = Rect::from_min_max(pos2(x - 3.0, top), pos2(x + 3.0, rect.bottom() - FOOT));
    // The handle stays inside at both ends.
    let (first, last) = (track.bottom() - HANDLE.y / 2.0, track.top() + HANDLE.y / 2.0);
    let slider = ui.interact(Rect::from_center_size(track.center(), vec2(44.0, track.height() + 8.0)), id.with("slider"), Sense::click_and_drag());
    slider.widget_info(|| egui::WidgetInfo::slider(true, f64::from(row.volume), row.name));
    ctx.accesskit_node_builder(slider.id, |node| {
        node.set_min_numeric_value(0.0);
        node.set_max_numeric_value(100.0);
        node.set_numeric_value_step(2.0);
    });
    if !in_view(ui, rect) {
        return change;
    }
    if row.main {
        painter.rect(rect, round(13.0), Color32::from_rgb(0x1B, 0x1D, 0x1F), Stroke::new(1.0, white(18)), StrokeKind::Inside);
    } else {
        painter.rect_filled(rect, round(13.0), CARD);
    }
    let lit = motion::turn(ctx, id.with("lit"), row.open || button.hovered() || button.has_focus(), motion::QUICK);
    if lit > 0.0 {
        painter.rect_filled(Rect::from_center_size(logo.center(), Vec2::splat(36.0 + 6.0 * lit)), round(12.0), white(18).gamma_multiply(lit));
    }
    if button.has_focus() {
        painter.rect_stroke(Rect::from_center_size(logo.center(), Vec2::splat(42.0)), round(12.0), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    let quiet = motion::turn(ctx, id.with("quiet"), row.muted, motion::QUICK);
    let shine = 1.0 - 0.68 * quiet;
    let pressed = motion::turn(ctx, id.with("pressed"), button.is_pointer_button_down_on(), motion::QUICK);
    let logo = Rect::from_center_size(logo.center(), logo.size() * (1.0 - 0.1 * pressed));
    match face {
        Mark::Logo(picture) => {
            painter.image(picture.id(), logo, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(shine));
        }
        Mark::Letter => letter(painter, logo, row.key, row.name, shine),
        Mark::Drawing(kind) if row.muted => strokes(painter, logo.center(), &drawing::muted(kind), 22.0 * if kind == Kind::Speakers { 1.12 } else { 1.0 }, 1.7, RED),
        Mark::Drawing(kind) => sketch(painter, logo.center(), kind, 22.0 * (1.0 - 0.1 * pressed), 1.7, ICON),
    }
    let marked = Line { key: row.key, name: row.name, volume: row.volume, muted: row.muted, peak: 0.0, named: true, foot: false, own: row.own, late: row.late, open: row.open };
    own_mark(ui, id, logo.right_bottom() - Vec2::splat(3.5), &marked, shine);

    let mut to = f32::from(row.volume);
    let held = ui.is_enabled() && slider.is_pointer_button_down_on() && ctx.input(|i| i.pointer.button_down(PointerButton::Primary));
    if held && let Some(at) = slider.interact_pointer_pos() {
        to = (first - at.y) / (first - last) * 100.0;
    }
    if slider.double_clicked() {
        to = 100.0;
    }
    let turned = feel.step * notches(ctx);
    let wheel = if goes_on { rect.with_max_y(rect.bottom() - FOOT) } else { rect };
    if turned != 0.0 && ui.is_enabled() && ui.rect_contains_pointer(wheel) {
        let id = id.with("turned");
        let turned = turned + ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        ctx.data_mut(|d| d.insert_temp(id, turned.fract()));
        to += turned.trunc();
    }
    if slider.has_focus() {
        ctx.memory_mut(|m| m.set_focus_lock_filter(slider.id, egui::EventFilter { vertical_arrows: true, ..Default::default() }));
        to += 2.0 * ctx.input(|i| i.num_presses(Key::ArrowUp) as f32 - i.num_presses(Key::ArrowDown) as f32);
    }
    let to = to.round().clamp(0.0, 100.0) as u8;
    if to != row.volume {
        change = Some(Change::Volume(to));
    } else if change.is_none() && (slider.drag_stopped() || slider.clicked()) {
        change = Some(Change::Rest);
    }

    let glides = id.with("glides up");
    if held || feel.open < 1.0 {
        motion::jump(ctx, glides, f32::from(to));
    }
    let full = motion::follow(ctx, glides, f32::from(to), motion::QUICK) / 100.0 * feel.open;
    let knob = pos2(x, egui::lerp(first..=last, full));
    painter.rect_filled(track, round(3.0), white(30));
    painter.rect_filled(track.with_min_y(knob.y), round(3.0), LINE.lerp_to_gamma(Color32::from_rgb(0x55, 0x5A, 0x60), quiet));
    let peak = motion::drift(ctx, id.with("peak"), if row.muted || !feel.loud { 0.0 } else { row.peak.clamp(0.0, 1.0).sqrt() }, motion::QUICK);
    if peak * full > 0.01 {
        painter.rect_filled(track.with_min_y(track.bottom() - (track.bottom() - knob.y) * peak), round(3.0), white(84));
    }
    let grown = motion::turn(ctx, id.with("held"), held, motion::QUICK);
    let near = motion::turn(ctx, id.with("near"), slider.hovered() || slider.has_focus(), motion::QUICK);
    let handle = Rect::from_center_size(knob, HANDLE + Vec2::splat(1.0 * near + 2.0 * grown));
    painter.add(egui::Shadow { offset: [0, 1], blur: 5, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(handle, round(8.0)));
    painter.rect_filled(handle, round(handle.height() / 2.0), Color32::WHITE.lerp_to_gamma(Color32::from_rgb(0xA6, 0xAA, 0xAF), quiet));
    painter.rect_filled(Rect::from_center_size(knob, vec2(10.0, 2.0)), round(1.0), Color32::from_black_alpha(60));
    if slider.has_focus() {
        painter.rect_stroke(handle.expand(2.5), round(10.0), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
    if feel.numbers {
        let number = if row.muted { "–".to_owned() } else { to.to_string() };
        write_mid(painter, pos2(x, rect.top() + 22.0), &number, medium(14.0), rect.width(), QUIET.lerp_to_gamma(TEXT, 1.0 - quiet));
    }

    // One that's too long goes by while it's pointed at.
    let words = |down: f32, high: f32| Rect::from_center_size(pos2(x, rect.bottom() - down), vec2(rect.width() - 14.0, high));
    centred(ui, id.with("name by"), words(32.0, 17.0), (row.short, 12.5, TEXT.gamma_multiply(1.0 - 0.4 * quiet)), pointed);
    centred(ui, id.with("place by"), words(16.0, 15.0), (row.place, 11.0, if row.late { AMBER } else { QUIET }), pointed);
    change
}

/// In the middle, or from the left if it doesn't fit, and then it goes by.
fn centred(ui: &egui::Ui, id: Id, line: Rect, (words, size, ink): (&str, f32, Color32), pointed: bool) {
    if words.is_empty() {
        return;
    }
    let wide = ui.painter().layout_no_wrap(words.to_owned(), medium(size), ink).size().x;
    let line = if wide < line.width() { Rect::from_center_size(line.center(), vec2(wide + 1.0, line.height())) } else { line };
    passing(ui, id, line, (words, size, ink), pointed);
}
