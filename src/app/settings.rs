//! The settings: an ordinary window with a sidebar.

use super::{panes::*, parts::*, *};
use crate::{icons::Icon, keys};
use egui::{Stroke, StrokeKind};
use mixer::{keep::Keys, mix::{STAYS, is_silent}};

pub const SETTINGS: Vec2 = vec2(860.0, 580.0);
const SIDE: f32 = 192.0;
const EDGE: f32 = 24.0;
const BAR: Color32 = Color32::from_rgb(0x1B, 0x1D, 0x1F);
/// The line below a device's name, and one of the devices.
const LINE_HIGH: f32 = 46.0;
const DEVICE: f32 = 42.0;
const DEVICES: usize = 4;
/// A program's tile, and how far it is to the next.
const TILE: Vec2 = vec2(116.0, 100.0);
const STEP: f32 = 110.0;

/// How high a choice with a drawing is.
const PICTURE: f32 = 96.0;

const ROWS: [usize; 3] = [4, 6, 8];
const STEPS: [u8; 4] = [1, 2, 5, 10];
const QUIET_FOR: [u64; 4] = [60, 5 * 60, STAYS, 2 * 60 * 60];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Devices,
    Apps,
    Popup,
    General,
    About,
}

/// What's open over a page.
enum Over {
    /// Another output for this side of the double-click.
    Favourite(usize),
    /// What an output or a microphone is called, how it's drawn and whether it's in the list. Beside its row.
    Device { id: String, input: bool, text: String, row: Rect },
}

pub struct Settings {
    pub section: Section,
    over: Option<Over>,
    /// It wasn't drawn yet.
    fresh: bool,
    /// What opened it, if that was with the keyboard. That gets back there afterwards.
    opener: Option<Id>,
    /// Which of the shortcuts the next keys are for, and whether the last ones wouldn't do.
    listening: Option<usize>,
    wrong: bool,
    /// Whether going back to how it was has been asked about.
    sure: bool,
}

impl Settings {
    pub fn at(section: Section) -> Self {
        Self { section, over: None, fresh: false, opener: None, listening: None, wrong: false, sure: false }
    }

    pub fn listening(&self) -> bool {
        self.listening.is_some()
    }

    /// The keyboard goes back to what opened the thing that's closing.
    fn give_back(&mut self, ctx: &egui::Context) {
        if let Some(opener) = self.opener.take() {
            ctx.memory_mut(|m| m.request_focus(opener));
        }
    }

    /// Whether something is open over the page.
    pub fn covered(&self) -> bool {
        self.over.is_some()
    }
}

fn turned() -> Id {
    Id::unique("page turned")
}

fn over() -> Id {
    Id::unique("over the page")
}

pub fn name_box() -> Id {
    Id::unique("device name")
}

impl App {
    pub(super) fn open_settings(&mut self, ctx: &egui::Context, section: Section) {
        self.settings = Some(Settings::at(section));
        self.along = platform::starts_with_windows();
        self.problem = false;
        self.list = None;
        self.open_at = None;
        if let Some(desk) = &mut self.desk {
            desk.shown = false;
        }
        self.watch(false);
        self.page = Page::Main;
        self.start_page(ctx);
        self.window.spread();
        self.size = Vec2::ZERO;
        ctx.request_repaint();
    }

    fn start_page(&mut self, ctx: &egui::Context) {
        for which in [0, 2] {
            self.scroll[which] = 0.0;
            motion::jump(ctx, scrolled(which), 0.0);
        }
        motion::begin(ctx, turned());
    }

    pub(super) fn draw_settings(&mut self, ui: &mut egui::Ui) {
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let ctx = ui.ctx().clone();
            let all = Rect::from_min_size(Pos2::ZERO, SETTINGS);
            ui.painter().rect_filled(all, 0.0, look::PANEL);
            if ui.interact(all, Id::unique("window"), Sense::DRAG).drag_started_by(PointerButton::Primary) {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            let mut behind = part(ui, all);
            if self.settings.as_ref().is_some_and(Settings::covered) {
                // The keyboard shouldn't get to what's behind something else, but it looks the same.
                behind.disable();
                behind.set_opacity(ui.opacity());
            }
            let mark = self.mark(&ctx, 28.0);
            self.sidebar(&behind, all.with_max_x(SIDE), &mark);
            let Some(section) = self.settings.as_ref().map(|s| s.section) else { return };
            let gone = motion::run(&ctx, turned(), motion::SMOOTH).map_or(1.0, |at| motion::ease(at / motion::SMOOTH));
            let room = Rect::from_min_max(pos2(SIDE, 0.0), all.max);
            let mut page = part(&behind, room);
            page.multiply_opacity(gone);
            let inner = Rect::from_min_max(pos2(room.left() + EDGE, TOP), pos2(room.right() - EDGE, room.bottom() - 18.0));
            let title = match section {
                Section::Devices => "Devices",
                Section::Apps => "Apps",
                Section::Popup => "Popup",
                Section::General => "General",
                Section::About => "",
            };
            write(page.painter(), pos2(inner.left(), TITLE), title, bold(20.0), 330.0, TEXT);
            // How things really are, without what's hidden left out.
            let mut state = self.reader.state.lock().unwrap().clone();
            self.prefs.dress(&mut state);
            match section {
                Section::Devices => self.devices(&mut page, inner, &state),
                Section::Apps => self.apps(&mut page, inner, &state),
                Section::Popup => self.popup(&page, inner),
                Section::General => self.general(&page, inner),
                Section::About => self.about(&page, inner),
            }
            let escape = ctx.input(|i| i.key_pressed(Key::Escape));
            let back = escape && self.step_back(&ctx);
            if icon_button(&behind, pos2(all.right() - 28.0, TITLE), 30.0, Icon::Cross, "Close").clicked() || escape && !back {
                self.close(&ctx);
            }
            self.over(ui, inner, &state);
        });
    }

    /// Escape closes what's open on a page first. False if there was nothing.
    fn step_back(&mut self, ctx: &egui::Context) -> bool {
        let Some(settings) = &mut self.settings else { return false };
        settings.give_back(ctx);
        let was = settings.over.take().is_some() | settings.listening.take().is_some() | std::mem::take(&mut settings.sure);
        if was {
            self.ask_for_keys();
        }
        was
    }

    fn sidebar(&mut self, ui: &egui::Ui, side: Rect, mark: &TextureHandle) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        painter.rect_filled(side, 0.0, BAR);
        painter.vline(side.right() - 0.5, side.y_range(), Stroke::new(1.0, white(14)));
        painter.image(mark.id(), Rect::from_center_size(pos2(33.0, TITLE), Vec2::splat(28.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        write(painter, pos2(56.0, TITLE), NAME, bold(16.0), 100.0, TEXT);
        let place = |top: f32| Rect::from_min_size(pos2(10.0, top), vec2(SIDE - 21.0, 34.0));
        let now = self.settings.as_ref().map(|s| s.section);
        let rows = [
            (Section::Devices, 61.0, Pic::Kind(Kind::Headset), "Devices"),
            (Section::Apps, 97.0, Pic::Icon(Icon::Bars), "Apps"),
            (Section::Popup, 133.0, Pic::Icon(Icon::Phone), "Popup"),
            (Section::General, 169.0, Pic::Icon(Icon::Sliders), "General"),
            (Section::About, 536.0, Pic::Icon(Icon::Info), "About"),
        ];
        for (section, top, pic, words) in rows {
            let rect = place(top);
            let answer = press(ui, rect, Id::unique(("section", section)), words);
            let on = motion::turn(&ctx, answer.id.with("on"), now == Some(section), motion::QUICK);
            glow(painter, rect, 9.0, 26, on.max(0.45 * near(&ctx, &answer)));
            focused(painter, rect, 9.0, &answer);
            sign(painter, rect.left_center() + vec2(20.0, 0.0), pic, 18.0, ICON.lerp_to_gamma(TEXT, on));
            write(painter, rect.left_center() + vec2(41.0, 0.0), words, medium(14.0), 100.0, TEXT);
            if section == Section::About {
                notice::spot(painter, rect.right_center() - vec2(17.0, 0.0), motion::turn(&ctx, answer.id.with("spot"), self.updates.dot(), motion::QUICK));
            }
            if answer.clicked() && now != Some(section) {
                self.settings = Some(Settings::at(section));
                self.ask_for_keys();
                self.start_page(&ctx);
            }
        }
    }

    /// A line with a switch. True if it was pressed.
    fn flip(ui: &egui::Ui, rect: Rect, icon: Icon, words: &str, on: &mut bool, below: bool) -> bool {
        let pressed = item(ui, rect, &Item { pic: Pic::Icon(icon), words, tail: Tail::Switch(*on), below }).clicked();
        *on ^= pressed;
        pressed
    }

    // ------------------------------------------------------------ devices

    fn devices(&mut self, ui: &mut egui::Ui, room: Rect, state: &State) {
        let wide = (room.width() - GAP) / 2.0;
        let column = |right: bool, top: f32, high: f32| Rect::from_min_size(pos2(room.left() + if right { wide + GAP } else { 0.0 }, top), vec2(wide, high));
        // Without these words nobody knows what the two are for.
        write(ui.painter(), room.min + vec2(2.0, 8.0), "Swap between", bold(13.0), wide, QUIET);
        let mut y = room.top() + 24.0;
        for side in [0, 1] {
            self.favourite(ui, column(side == 1, y, 76.0), side, state);
        }
        // Tries it out.
        let middle = pos2(room.center().x, y + 38.0);
        let answer = press(ui, Rect::from_center_size(middle, Vec2::splat(34.0)), Id::unique("swap now"), "Swap now");
        let lit = near(ui.ctx(), &answer);
        ui.painter().circle(middle, 18.0, RAISED.lerp_to_gamma(BLUE, lit), Stroke::new(4.0, look::PANEL));
        if answer.has_focus() {
            ui.painter().circle_stroke(middle, 16.0, Stroke::new(1.5, BLUE));
        }
        draw(ui.painter(), middle, Icon::Swap, 15.0, 1.7, TEXT);
        if answer.clicked() {
            self.other_side();
        }
        y += 76.0 + GAP;

        let lists = [state.known(false), state.known(true)];
        let most = lists.iter().map(Vec::len).max().unwrap_or(0).clamp(1, DEVICES);
        for (input, list) in lists.into_iter().enumerate() {
            let input = input == 1;
            let area = column(input, y + 34.0, DEVICE * most as f32);
            card(ui.painter(), area.with_min_y(y).with_max_y(area.bottom() + 5.0));
            write(ui.painter(), pos2(area.left() + IN, y + 19.0), if input { "Microphones" } else { "Outputs" }, bold(13.0), wide - 2.0 * IN, QUIET);
            if list.is_empty() {
                write_mid(ui.painter(), area.center(), "None", medium(13.5), wide, QUIET);
            }
            let which = if input { 2 } else { 0 };
            let scroll = self.roll(ui, which, area.expand2(vec2(3.0, 0.0)), area, DEVICE * list.len() as f32, DEVICE, area);
            let rows = part(ui, area);
            for (at, one) in list.iter().enumerate() {
                let rect = Rect::from_min_size(area.min + vec2(0.0, motion::near(ui.ctx(), at as f32 * DEVICE - scroll)), vec2(wide, DEVICE));
                if self.far(which, at, DEVICE, scroll, area) {
                    continue;
                }
                let id = Id::unique(("device", one.id.as_str()));
                let answer = device(&rows, rect, id, &state.face(one), input, one, at > 0);
                if answer.clicked() {
                    let text = one.called.clone().unwrap_or_default();
                    self.show_over(ui.ctx(), Over::Device { id: one.id.clone(), input, text, row: rect }, &answer);
                }
                self.reveal(ui.ctx(), which, area, at, DEVICE, &[id]);
            }
        }
        y += 34.0 + DEVICE * most as f32 + 5.0 + GAP;

        let sonar = state.outputs.iter().chain(&state.mics).any(|o| o.sonar().is_some());
        let mut panes = Panes::new(ui, room, y);
        let windows = |rows: &mut Rows<'_>| {
            if rows.more(Pic::Kind(Kind::Speakers), popup::here("Windows sound settings", "Sound settings"), "") {
                #[cfg(windows)]
                platform::open_page("ms-settings:sound");
                #[cfg(target_os = "linux")]
                mixer::sound::open_settings();
            }
        };
        if sonar {
            panes.left("", windows);
            let mut changed = false;
            panes.right("", |rows| changed = rows.switch(Pic::Icon(Icon::Tag), "Show every Sonar device", &mut self.prefs.every));
            if changed {
                self.keep_prefs();
            }
        } else {
            panes.whole("", windows);
        }
    }

    /// One of the two that a double-click goes between.
    fn favourite(&mut self, ui: &egui::Ui, rect: Rect, side: usize, state: &State) {
        let half = self.reader.kept.lock().unwrap().switch[side].clone();
        let output = half.as_ref().and_then(|half| half.find(&state.outputs));
        let face = match (output, &half) {
            (Some(output), _) => state.face(output),
            (None, Some(half)) => Face { kind: half.kind, name: half.name.clone(), under: "Unplugged".into() },
            (None, None) => Face { kind: if side == 0 { Kind::Headset } else { Kind::Speakers }, name: "Choose".into(), under: "Nothing yet".into() },
        };
        let answer = press(ui, rect, Id::unique(("favourite", side)), &format!("Favourite {}: {}", side + 1, face.name));
        let painter = ui.painter();
        card(painter, rect);
        let lit = near(ui.ctx(), &answer);
        glow(painter, rect, 13.0, 12, lit);
        focused(painter, rect, 13.0, &answer);
        let there = if output.is_some() { 1.0 } else { 0.5 };
        // The button in the middle has its room on both.
        let left = rect.left() + if side == 0 { 16.0 } else { 34.0 };
        sign(painter, pos2(left + 22.0, rect.center().y), Pic::Kind(face.kind), 26.0, ICON.gamma_multiply(there));
        let wide = rect.right() - left - 58.0 - 44.0;
        write(painter, pos2(left + 57.0, rect.center().y - 9.0), &face.name, bold(15.0), wide, TEXT);
        write(painter, pos2(left + 57.0, rect.center().y + 10.5), &face.under, medium(12.5), wide, QUIET);
        let tip = pos2(rect.right() - if side == 0 { 36.0 } else { 20.0 }, rect.center().y);
        paint::line(painter, &[tip + vec2(-4.0, -2.0), tip + vec2(0.0, 2.0), tip + vec2(4.0, -2.0)], false, 1.6, QUIET.lerp_to_gamma(TEXT, lit));
        if answer.clicked() {
            self.show_over(ui.ctx(), Over::Favourite(side), &answer);
        }
    }

    fn show_over(&mut self, ctx: &egui::Context, what: Over, by: &egui::Response) {
        if let Some(settings) = &mut self.settings {
            (settings.over, settings.fresh) = (Some(what), true);
            settings.opener = (!by.clicked_by(PointerButton::Primary)).then_some(by.id);
            ctx.memory_mut(|m| m.stop_text_input());
            motion::begin(ctx, over());
        }
    }

    /// What's open over the page. A click beside it closes it.
    fn over(&mut self, ui: &mut egui::Ui, room: Rect, state: &State) {
        let ctx = ui.ctx().clone();
        let Some(settings) = &mut self.settings else { return };
        let Some(mut what) = settings.over.take() else { return };
        let fresh = std::mem::take(&mut settings.fresh);
        // Whoever uses the keyboard goes on in there. Only once it's drawn, or the key that opened it would count there as well.
        let enter = fresh && settings.opener.is_some();
        let goes_on = |id: Id| if enter { ctx.memory_mut(|m| m.request_focus(id)) };
        let there = motion::run(&ctx, over(), motion::QUICK).map_or(1.0, |at| motion::ease(at / motion::QUICK));
        if ui.interact(Rect::from_min_size(Pos2::ZERO, SETTINGS), Id::unique("beside"), Sense::CLICK | Sense::DRAG).clicked() {
            settings.opener = None;
            return;
        }
        let wide = (room.width() - GAP) / 2.0;
        let sheet = |ui: &egui::Ui, rect: Rect| {
            // Whatever is between its parts is still on it.
            ui.interact(rect, Id::unique("on it"), Sense::CLICK | Sense::DRAG);
            ui.painter().add(look::SHADOW.as_shape(rect, round(13.0)));
            ui.painter().rect(rect, round(13.0), Color32::from_rgb(0x26, 0x29, 0x2C), Stroke::new(1.0, white(28)), StrokeKind::Inside);
        };
        let mut ui = fade(ui, there);
        let done = match &mut what {
            Over::Favourite(side) => {
                let all: Vec<&Output> = state.choices(false).into_iter().filter(|o| !o.off).collect();
                let top = room.top() + 76.0 + 6.0;
                let rows = all.len().clamp(1, ((room.bottom() - top) / OPTION) as usize);
                let left = room.left() + if *side == 1 { wide + GAP } else { 0.0 };
                let rect = Rect::from_min_size(pos2(left, top - 6.0 * (1.0 - there)), vec2(wide, 2.0 * AROUND + OPTION * rows as f32));
                sheet(&ui, rect);
                if all.is_empty() {
                    write_mid(ui.painter(), rect.center(), "No output", medium(13.5), wide, QUIET);
                }
                let on = self.reader.kept.lock().unwrap().switch[*side].as_ref().and_then(|half| half.find(&state.outputs)).map(|o| o.id.clone());
                let at = all.iter().position(|o| on.as_ref() == Some(&o.id)).unwrap_or(0);
                if fresh {
                    // The one it is now is in view, with as many over it as under it.
                    self.scroll[3] = OPTION * at.saturating_sub(rows / 2).min(all.len().saturating_sub(rows)) as f32;
                    motion::jump(&ctx, scrolled(3), self.scroll[3]);
                }
                let list = rect.shrink(AROUND);
                let scroll = self.roll(&ui, 3, rect.expand2(vec2(2.0, 0.0)), list, OPTION * all.len() as f32, OPTION, list);
                ui.set_clip_rect(list.intersect(ui.clip_rect()));
                let mut chosen = None;
                for (at, one) in all.iter().enumerate() {
                    if self.far(3, at, OPTION, scroll, list) {
                        continue;
                    }
                    let row = Rect::from_min_size(list.min + vec2(0.0, motion::near(&ctx, at as f32 * OPTION - scroll)), vec2(list.width(), OPTION));
                    if choice(&ui, row, &one.id, &state.face(one), false, on.as_ref() == Some(&one.id), false) {
                        chosen = Some(*one);
                    }
                    self.reveal(&ctx, 3, list, at, OPTION, &[Id::unique(("choice", one.id.as_str()))]);
                }
                if let Some(one) = all.get(at) {
                    goes_on(Id::unique(("choice", one.id.as_str())));
                }
                if let Some(one) = chosen {
                    self.reader.kept.lock().unwrap().put(*side, one);
                    self.save();
                }
                chosen.is_some()
            }
            Over::Device { id, input, text, row } => {
                let Some(one) = (if *input { &state.mics } else { &state.outputs }).iter().find(|o| o.id == *id) else { return };
                let high = 14.0 + 36.0 + 10.0 + CHIP + 8.0 + LINE_HIGH;
                let below = row.bottom() + 6.0;
                let top = if below + high < SETTINGS.y - 12.0 { below } else { (row.top() - 6.0 - high).max(12.0) };
                let rect = Rect::from_min_size(pos2(row.left(), top), vec2(wide, high));
                sheet(&ui, rect);
                let done = self.edit_device(&mut ui, rect, state, one, *input, text);
                goes_on(name_box());
                done
            }
        };
        match &mut self.settings {
            Some(settings) if done => settings.give_back(&ctx),
            Some(settings) => settings.over = Some(what),
            None => {}
        }
    }

    /// True once it's done.
    fn edit_device(&mut self, ui: &mut egui::Ui, rect: Rect, state: &State, one: &Output, input: bool, text: &mut String) -> bool {
        // What it's called and how it's drawn if nobody says otherwise.
        let own = {
            let mut plain = state.clone();
            plain.outputs.iter_mut().chain(&mut plain.mics).for_each(|o| (o.called, o.drawn) = (None, None));
            plain.face(&Output { called: None, drawn: None, ..one.clone() })
        };
        let now = state.face(one).kind;
        let field = Rect::from_min_size(rect.min + Vec2::splat(14.0), vec2(rect.width() - 28.0, 36.0));
        let on = motion::turn(ui.ctx(), name_box().with("on"), ui.ctx().memory(|m| m.has_focus(name_box())), motion::QUICK);
        ui.painter().rect(field, round(10.0), Color32::from_black_alpha(70), Stroke::new(1.5, BLUE.gamma_multiply(on)), StrokeKind::Inside);
        draw(ui.painter(), field.left_center() + vec2(18.0, 0.0), Icon::Pen, 14.0, 1.6, QUIET);
        let hint = egui::RichText::new(&own.name).font(medium(14.0)).color(QUIET);
        let edit = egui::TextEdit::singleline(text).id(name_box()).frame(egui::Frame::NONE).font(medium(14.0)).hint_text(hint).align(egui::Align2::LEFT_CENTER).char_limit(24);
        let answer = ui.put(Rect::from_min_max(field.min + vec2(36.0, 0.0), field.max - vec2(10.0, 0.0)), edit);
        let mut changed = false;
        if answer.changed() {
            changed = true;
            let name = text.trim();
            if name.is_empty() || name == own.name {
                self.prefs.called.remove(&one.id);
            } else {
                self.prefs.called.insert(one.id.clone(), name.to_owned());
            }
        }
        let kinds: &[Kind] = if input { &[Kind::Mic, Kind::Headset] } else { &Kind::ALL };
        let wide = (field.width() - 8.0 * (kinds.len() - 1) as f32) / kinds.len() as f32;
        for (at, kind) in kinds.iter().enumerate() {
            let place = Rect::from_min_size(pos2(field.left() + at as f32 * (wide + 8.0), field.bottom() + 10.0), vec2(wide, CHIP));
            if chip(ui, place, *kind, now == *kind) {
                changed = true;
                if *kind == own.kind {
                    self.prefs.drawn.remove(&one.id);
                } else {
                    self.prefs.drawn.insert(one.id.clone(), *kind);
                }
            }
        }
        let mut there = !one.hidden;
        let last = Rect::from_min_size(pos2(rect.left() + 2.0, rect.bottom() - LINE_HIGH - 2.0), vec2(rect.width() - 4.0, LINE_HIGH));
        if Self::flip(ui, last, Icon::Offline, "In the list", &mut there, false) {
            changed = true;
            if there {
                self.prefs.away.remove(&one.id);
            } else {
                self.prefs.away.insert(one.id.clone());
            }
        }
        if changed {
            self.keep_prefs();
            ui.ctx().request_repaint();
        }
        answer.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    }

    // ------------------------------------------------------------ apps

    fn apps(&mut self, ui: &mut egui::Ui, room: Rect, state: &State) {
        let mut y = room.top();
        let mut all: Vec<Row> = state.apps.clone();
        for (key, (name, path)) in &self.prefs.hidden {
            if !is_silent(key) && all.iter().all(|row| row.key != *key) {
                all.push(Row { key: key.clone(), name: name.clone(), path: path.clone(), volume: 0, muted: false, playing: false, elsewhere: None, peak: 0.0, own: None, late: false });
            }
        }
        // Not by who played last: they would trade places under the pointer.
        all.sort_by_key(|row| (row.name.to_lowercase(), row.key.clone()));
        caption(ui, room.left(), y, "In the popup");
        y += 23.0;
        const ACROSS: usize = 5;
        let high = all.len().div_ceil(ACROSS).clamp(1, 3);
        let area = Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), STEP * high as f32 - 10.0));
        if all.is_empty() {
            card(ui.painter(), area);
            sign(ui.painter(), area.center() - vec2(0.0, 15.0), Pic::Icon(Icon::Bars), 26.0, ICON);
            write_mid(ui.painter(), area.center() + vec2(0.0, 23.0), "Apps appear here once they play", medium(13.5), 300.0, QUIET);
        }
        let many = all.len().div_ceil(ACROSS) as f32 * STEP - 10.0;
        let scroll = self.roll(ui, 0, area.expand2(vec2(14.0, 0.0)), area, many.max(0.0), STEP, area);
        let tiles = part(ui, area);
        for (at, row) in all.iter().enumerate() {
            let line = at / ACROSS;
            if self.far(0, line, STEP, scroll, area) {
                continue;
            }
            let rect = Rect::from_min_size(area.min + vec2((at % ACROSS) as f32 * (TILE.x + 10.0), motion::near(ui.ctx(), line as f32 * STEP - scroll)), TILE);
            let shown = !self.prefs.hidden.contains_key(&row.key);
            let logo = self.logo_at(ui.ctx(), row, 36.0);
            let id = Id::unique(("app", row.key.as_str()));
            if app_tile(&tiles, rect, id, row, logo.as_ref(), shown) {
                if shown {
                    self.prefs.hidden.insert(row.key.clone(), (row.name.clone(), row.path.clone()));
                } else {
                    self.prefs.hidden.remove(&row.key);
                }
                self.keep_prefs();
            }
            self.reveal(ui.ctx(), 0, area, line, STEP, &[id]);
        }
        let mut panes = Panes::new(ui, room, area.bottom() + GAP);
        let mut changed = false;
        panes.left("Quiet apps", |rows| {
            let on = QUIET_FOR.iter().position(|s| *s == self.prefs.stays);
            if let Some(at) = rows.choose(Pic::Icon(Icon::Clock), "Stay in the popup for", &["1 min", "5 min", "30 min", "2 hours"], on) {
                (self.prefs.stays, changed) = (QUIET_FOR[at], true);
            }
        });
        panes.right("Outputs", |rows| {
            let told = self.prefs.own.then_some(("Right-click an app in the popup", QUIET));
            if rows.line(Pic::Kind(Kind::Headset), "Pick an output per app", told, End::Switch(self.prefs.own)).0.clicked() {
                (self.prefs.own, changed) = (!self.prefs.own, true);
            }
            if rows.more(Pic::Icon(popup::here(Icon::Windows, Icon::Sliders)), popup::here("Windows volume mixer", "The desktop’s own mixer"), "") {
                #[cfg(windows)]
                platform::open_page("ms-settings:apps-volume");
                #[cfg(target_os = "linux")]
                mixer::sound::open_settings();
            }
        });
        panes.level();
        if changed {
            self.keep_prefs();
        }
    }

    // ------------------------------------------------------------ the popup

    fn popup(&mut self, ui: &egui::Ui, room: Rect) {
        let mut changed = false;
        let mut panes = Panes::new(ui, room, room.top());
        panes.left("App names", |rows| {
            let place = across(rows.room(PICTURE + 8.0), 2);
            for (at, always) in [false, true].into_iter().enumerate() {
                let rect = place(at).with_max_y(place(at).top() + PICTURE);
                let (pressed, on) = picture(ui, rect, if always { "Always" } else { "On hover" }, self.prefs.names == always);
                small_popup(ui.painter(), rect, 3, always, on);
                if pressed {
                    (self.prefs.names, changed) = (always, true);
                }
            }
        });
        panes.right("Apps in view", |rows| {
            let place = across(rows.room(PICTURE + 8.0), ROWS.len());
            for (at, many) in ROWS.into_iter().enumerate() {
                let rect = place(at).with_max_y(place(at).top() + PICTURE);
                let (pressed, on) = picture(ui, rect, &many.to_string(), self.prefs.rows == many);
                small_popup(ui.painter(), rect, many, false, on);
                if pressed {
                    (self.prefs.rows, changed) = (many, true);
                }
            }
        });
        panes.level();
        panes.left("Shows", |rows| {
            changed |= rows.switch(Pic::Icon(Icon::Sort), "Volume for all sound", &mut self.prefs.whole);
            changed |= rows.switch(Pic::Icon(Icon::Bars), "Show how loud it is", &mut self.prefs.loud);
            changed |= rows.switch(Pic::Icon(Icon::Name), "Show numbers", &mut self.prefs.numbers);
        });
        panes.right("Feel", |rows| {
            let on = STEPS.iter().position(|s| *s == self.prefs.step);
            if let Some(at) = rows.choose(Pic::Icon(Icon::Again), "Scroll wheel step", &["1", "2", "5", "10"], on) {
                (self.prefs.step, changed) = (STEPS[at], true);
            }
            changed |= rows.switch(Pic::Icon(Icon::Cross), "Close after choosing", &mut self.prefs.close_after);
            changed |= rows.switch(Pic::Icon(Icon::Right), "Animations", &mut self.prefs.moving);
        });
        panes.level();
        if changed {
            self.keep_prefs();
        }
    }

    // ------------------------------------------------------------ general

    fn general(&mut self, ui: &egui::Ui, room: Rect) {
        let mut panes = Panes::new(ui, room, room.top());
        panes.left(NAME, |rows| {
            let refused = self.problem.then_some((popup::here("Windows refused that", "That didn’t work"), WARM));
            if rows.line(Pic::Icon(popup::here(Icon::Windows, Icon::Power)), popup::here("Start with Windows", "Start when I sign in"), refused, End::Switch(self.along)).0.clicked() {
                if cfg!(feature = "pretend") {
                    self.along = !self.along;
                } else {
                    self.problem = platform::set_starts_with_windows(!self.along).is_err();
                    self.along = platform::starts_with_windows();
                }
            }
            if let Some(at) = rows.choose(Pic::Kind(Kind::Speakers), "Sounds", &["Off", "Quiet", "Normal"], Some(self.prefs.sounds.into())) {
                self.prefs.sounds = at as u8;
                self.keep_prefs();
                // To hear what was chosen.
                self.ring(Chime::Swap, Duration::ZERO);
            }
            if let Some(at) = rows.choose(Pic::Icon(Icon::Grow), "Opens as", &["Popup", "Window"], Some(self.prefs.big.into())) {
                self.opens_as(at == 1);
                self.keep_prefs();
            }
        });
        panes.right("Shortcuts", |rows| {
            self.shortcut(rows, 0, Pic::Icon(Icon::Grid), "Open Mixer");
            self.shortcut(rows, 1, Pic::Icon(Icon::Swap), "Swap output");
            self.shortcut(rows, 2, Pic::Kind(Kind::Mic), "Mute microphone");
        });
        panes.left("Swapping", |rows| {
            let mut changed = rows.switch(Pic::Icon(Icon::Swap), "Double-click the icon to swap", &mut self.prefs.swap);
            changed |= rows.switch(Pic::Icon(Icon::Phone), "Switch calls too", &mut self.prefs.calls_along);
            if changed {
                self.keep_prefs();
            }
        });
        panes.right("", |rows| {
            let sure = self.settings.as_ref().is_some_and(|s| s.sure);
            let end = if sure { End::Says("Press again") } else { End::More("") };
            let pressed = rows.line(Pic::Icon(Icon::Again), "Reset settings", None, end).0.clicked();
            if pressed && sure {
                self.reset();
            } else if pressed && let Some(settings) = &mut self.settings {
                settings.sure = true;
            }
        });
    }

    /// Everything as it was at first, but for whether it starts with Windows.
    fn reset(&mut self) {
        {
            let state = self.reader.state.lock().unwrap().clone();
            let mut kept = self.reader.kept.lock().unwrap();
            (kept.switch, kept.picked) = Default::default();
            kept.fill(&state);
        }
        self.prefs = Default::default();
        self.opens_as(self.prefs.big);
        self.updates.reset();
        self.keep_prefs();
        if let Some(settings) = &mut self.settings {
            settings.sure = false;
        }
    }

    /// Keys that do something from anywhere. Pressing it listens for others.
    fn shortcut(&mut self, rows: &mut Rows<'_>, which: usize, pic: Pic, words: &str) {
        let ui = rows.ui();
        let ctx = ui.ctx();
        let Some((listening, wrong)) = self.settings.as_ref().map(|s| (s.listening == Some(which), s.wrong)) else { return };
        let set = self.prefs.keys[which];
        let taken = !listening && set.is_some() && self.taken[which];
        let keys = set.map(|(held, key)| keys::says(held, key)).unwrap_or_default();
        let (says, under) = match set {
            _ if listening && wrong => ("Press the keys".to_owned(), Some("Hold two of Ctrl, Alt and Shift")),
            _ if listening => ("Press the keys".into(), None),
            Some(_) if taken => (format!("{keys} is taken"), Some("Another app has these keys")),
            Some(_) => (keys.clone(), None),
            None => ("Off".into(), None),
        };
        const CROSS: f32 = 24.0;
        let end = if listening {
            End::Own(under.unwrap_or(&says), layout(ui.painter(), &says, bold(12.5), 300.0, TEXT).size().x + 22.0)
        } else if set.is_some() {
            End::Own(&says, keys_width(ui.painter(), &keys) + CROSS)
        } else {
            End::Says(&says)
        };
        let (answer, rect) = rows.line(pic, words, under.map(|under| (under, WARM)), end);
        let right = rect.right_center() - vec2(IN - 1.0, 0.0);
        if listening {
            let wide = layout(ui.painter(), &says, bold(12.5), 300.0, TEXT).size().x + 22.0;
            let pill = Rect::from_min_max(right - vec2(wide, 13.0), right + vec2(0.0, 13.0));
            ui.painter().rect(pill, round(8.0), BLUE.gamma_multiply(0.22), Stroke::new(1.0, BLUE), StrokeKind::Inside);
            write_mid(ui.painter(), pill.center(), &says, bold(12.5), wide, TEXT);
            match heard(ctx) {
                Some((held, key)) if keys::allowed(held, key) => {
                    // No two do the same.
                    self.prefs.keys.iter_mut().filter(|keys| **keys == Some((held, key))).for_each(|keys| *keys = None);
                    self.prefs.keys[which] = Some((held, key));
                    self.listen(ctx, None);
                    return self.keep_prefs();
                }
                Some(_) => {
                    if let Some(settings) = &mut self.settings {
                        settings.wrong = true;
                    }
                    ctx.request_repaint();
                }
                None => {}
            }
        } else if set.is_some() {
            panes::keys(ui.painter(), right - vec2(CROSS, 0.0), &keys, if taken { WARM } else { TEXT });
            if icon_button(ui, right - vec2(8.0, 0.0), 24.0, Icon::Cross, &format!("No shortcut: {words}")).clicked() {
                self.prefs.keys[which] = None;
                return self.keep_prefs();
            }
        }
        if answer.clicked() {
            self.listen(ctx, if listening { None } else { Some(which) });
        }
    }

    pub(super) fn listen(&mut self, ctx: &egui::Context, which: Option<usize>) {
        if let Some(settings) = &mut self.settings {
            (settings.listening, settings.wrong) = (which, false);
        }
        self.ask_for_keys();
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ about

    fn about(&mut self, ui: &egui::Ui, room: Rect) {
        let painter = ui.painter();
        let (buttons, spot, less) = popup::links::places(notice::has_card(&self.updates));
        let middle = pos2(room.center().x, room.top() + 64.0 + less * 0.375);
        let mark = self.mark(ui.ctx(), 72.0);
        painter.image(mark.id(), Rect::from_center_size(middle, Vec2::splat(72.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        // Its lower half is as dark as the page.
        painter.rect_stroke(Rect::from_center_size(middle, Vec2::splat(72.0)), round(16.0), Stroke::new(1.0, white(24)), StrokeKind::Inside);
        write_mid(painter, middle + vec2(0.0, 55.0), NAME, bold(22.0), 200.0, TEXT);
        write_mid(painter, middle + vec2(0.0, 77.0), &format!("Version {VERSION}"), medium(13.0), 200.0, QUIET);
        let mut pressed = popup::links::row(ui, middle + vec2(0.0, buttons), NAME, VERSION);
        let (top, wide) = (middle.y + spot, 132.0);
        let left = room.center().x - (3.0 * wide + 20.0) / 2.0;
        if notice::has_card(&self.updates) {
            notice::card(ui, Rect::from_min_size(pos2(left, top), vec2(3.0 * wide + 20.0, 104.0)), &self.updates, NAME);
        } else {
            pressed = pressed.or(popup::links::news(ui, Rect::from_min_size(pos2(left, top), vec2(3.0 * wide + 20.0, popup::links::NEWS)), NAME, CHANGELOG));
        }
        // The Store brings new versions, so there's no switch for them then.
        let switch = if notice::from_store() { 0.0 } else { notice::SWITCHES + 10.0 };
        if switch > 0.0 {
            notice::switches(ui, Rect::from_min_size(pos2(left, top + 114.0 - less), vec2(3.0 * wide + 20.0, notice::SWITCHES)), &self.updates, "When you’re not using it");
        }
        let rect = Rect::from_min_size(pos2(left, top + 114.0 - less + switch), vec2(3.0 * wide + 20.0, LINE_HIGH));
        card(painter, rect);
        if item(ui, rect, &Item { pic: Pic::Icon(Icon::Folder), words: "Show its files", tail: Tail::More, below: false }).clicked()
            && let Some(folder) = self.reader.file.parent()
        {
            platform::show_folder(folder);
        }
        if let Some(address) = pressed {
            // A test presses them too.
            if !cfg!(test) {
                popup::platform::open_page(&address);
            }
        }
    }
}

/// Which keys were pressed just now, if they're any that can be used.
fn heard(ctx: &egui::Context) -> Keys {
    ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                let held = if modifiers.ctrl { keys::CTRL } else { 0 } | if modifiers.alt { keys::ALT } else { 0 } | if modifiers.shift { keys::SHIFT } else { 0 };
                // With Shift or AltGr held a digit goes by the sign that's on its key as well, such as "!". Windows still counts it as the digit.
                let digit = physical_key.filter(|_| key.symbol_or_name().chars().count() == 1).and_then(|key| keys::named(key.name())).filter(|key| matches!(key, 0x30..=0x39));
                keys::named(key.name()).or(digit).map(|key| (held, key))
            }
            _ => None,
        })
    })
}

/// An output or a microphone in its column.
fn device(ui: &egui::Ui, rect: Rect, id: Id, face: &Face, input: bool, one: &Output, below: bool) -> egui::Response {
    let answer = press(ui, rect, id, &format!("{} {}", face.name, face.under));
    if !in_view(ui, rect) {
        return answer;
    }
    let painter = ui.painter();
    if below {
        painter.hline(rect.left() + 14.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
    }
    let lit = near(ui.ctx(), &answer);
    glow(painter, rect.shrink(4.0), 9.0, 12, lit);
    focused(painter, rect.shrink(4.0), 9.0, &answer);
    let there = if one.hidden || one.off { 0.45 } else { 1.0 };
    let kind = if input && face.kind != Kind::Headset { Kind::Mic } else { face.kind };
    sign(painter, rect.left_center() + vec2(25.0, 0.0), Pic::Kind(kind), 18.0, ICON.gamma_multiply(there));
    let end = rect.right_center() - vec2(13.0, 0.0);
    draw(painter, end - vec2(6.0, 0.0), if one.hidden { Icon::Offline } else { Icon::Pen }, 13.0, 1.6, QUIET.gamma_multiply(0.55 + 0.45 * lit));
    let start = rect.left() + 50.0;
    let name = write(painter, pos2(start, rect.center().y), &face.name, medium(14.0), (end.x - 24.0 - start) * 0.6, TEXT.gamma_multiply(there));
    write_to(painter, end - vec2(24.0, 0.0), &face.under, medium(12.0), end.x - 24.0 - name.right() - 10.0, QUIET.gamma_multiply(there));
    answer
}

/// A program with its logo, dimmed when it's kept out of the popup. True if it was pressed.
fn app_tile(ui: &egui::Ui, rect: Rect, id: Id, row: &Row, logo: Option<&TextureHandle>, shown: bool) -> bool {
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, shown, &row.name));
    if !in_view(ui, rect) {
        return answer.clicked();
    }
    let (ctx, painter) = (ui.ctx(), ui.painter());
    let on = motion::turn(ctx, id.with("on"), shown, motion::QUICK);
    painter.rect_filled(rect, round(13.0), CARD.gamma_multiply(0.45 + 0.55 * on));
    let lit = near(ctx, &answer);
    glow(painter, rect, 13.0, 12, lit);
    focused(painter, rect, 13.0, &answer);
    let ink = 0.3 + 0.7 * on;
    let place = Rect::from_center_size(pos2(rect.center().x, rect.top() + 41.0), Vec2::splat(36.0));
    match logo {
        Some(logo) => drop(painter.image(logo.id(), place, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE.gamma_multiply(ink))),
        None => letter(painter, place, &row.key, &row.name, ink),
    }
    write_mid(painter, pos2(rect.center().x, rect.bottom() - 20.0), &row.name, medium(12.5), rect.width() - 18.0, TEXT.gamma_multiply(0.45 + 0.55 * on));
    if on < 1.0 {
        draw(painter, rect.right_top() + vec2(-16.0, 16.0), Icon::Offline, 14.0, 1.6, QUIET.gamma_multiply(1.0 - on));
    }
    answer.clicked()
}

/// The popup as a drawing, with this many programs.
fn small_popup(painter: &Painter, tile: Rect, rows: usize, names: bool, on: f32) {
    let each = if rows == 3 { 13.0 } else { 6.0 };
    let size = vec2(52.0, 8.0 + each * rows as f32);
    let sheet = Rect::from_center_size(pos2(tile.center().x, tile.top() + 38.0), size);
    painter.rect(sheet, round(6.0), Color32::from_black_alpha(80), Stroke::new(1.0, white(28)), StrokeKind::Inside);
    let blue = white(76).lerp_to_gamma(LINE, on);
    for at in 0..rows {
        let y = sheet.top() + 4.0 + each * (at as f32 + 0.5);
        let dot = if rows == 3 { 7.0 } else { 4.0 };
        let colour = [VIOLET, GREEN, BLUE, ORANGE, LEAF, PINK, RED, AMBER][at];
        painter.rect_filled(Rect::from_center_size(pos2(sheet.left() + 9.0, y), Vec2::splat(dot)), round(dot * 0.3), look::PANEL.lerp_to_gamma(colour, 0.8));
        let left = sheet.left() + 17.0;
        let low = if names { 2.5 } else { 0.0 };
        let thick = if rows == 3 { 3.0 } else { 2.0 };
        painter.rect_filled(Rect::from_min_size(pos2(left, y + low - thick / 2.0), vec2(29.0, thick)), round(1.0), white(30));
        painter.rect_filled(Rect::from_min_size(pos2(left, y + low - thick / 2.0), vec2([20.0, 11.0, 25.0, 15.0][at % 4], thick)), round(1.0), blue);
        if names {
            painter.rect_filled(Rect::from_min_size(pos2(left, y - 4.0), vec2([16.0, 13.0, 18.0][at % 3], 2.5)), round(1.0), white(110));
        }
    }
}
