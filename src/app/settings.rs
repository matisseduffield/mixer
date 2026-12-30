//! The settings: an ordinary window with a sidebar.

use super::{parts::*, *};
use crate::{icons::Icon, keys};
use egui::{Stroke, StrokeKind};
use mixer::{keep::Keys, mix::{STAYS, is_silent}};

pub const SETTINGS: Vec2 = vec2(860.0, 580.0);
const SIDE: f32 = 192.0;
const EDGE: f32 = 24.0;
const BAR: Color32 = Color32::from_rgb(0x1B, 0x1D, 0x1F);
/// A line of a card, and one of the devices.
const LINE_HIGH: f32 = 46.0;
const DEVICE: f32 = 44.0;
const DEVICES: usize = 4;
/// A program's tile, and how far it is to the next.
const TILE: Vec2 = vec2(116.0, 100.0);
const STEP: f32 = 110.0;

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
    advanced: bool,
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
        Self { section, advanced: false, over: None, fresh: false, opener: None, listening: None, wrong: false, sure: false }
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

/// The lines of a card from here down.
fn lines(room: Rect, y: f32) -> impl Fn(usize) -> Rect {
    move |at| Rect::from_min_size(pos2(room.left(), y + at as f32 * LINE_HIGH), vec2(room.width(), LINE_HIGH))
}

impl App {
    pub(super) fn open_settings(&mut self, ctx: &egui::Context, section: Section) {
        self.settings = Some(Settings::at(section));
        self.along = platform::starts_with_windows();
        self.problem = false;
        self.list = None;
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
            self.sidebar(&behind, all.with_max_x(SIDE));
            let Some(section) = self.settings.as_ref().map(|s| s.section) else { return };
            let gone = motion::run(&ctx, turned(), motion::SMOOTH).map_or(1.0, |at| motion::ease(at / motion::SMOOTH));
            let room = Rect::from_min_max(pos2(SIDE, 0.0), all.max);
            let mut page = part(&behind, room);
            page.multiply_opacity(gone);
            let inner = room.shrink2(vec2(EDGE, 18.0));
            // How things really are, without what's hidden left out.
            let mut state = self.reader.state.lock().unwrap().clone();
            self.prefs.dress(&mut state);
            match section {
                Section::Devices => self.devices(&mut page, inner, &state),
                Section::Apps => self.apps(&mut page, inner, &state),
                Section::Popup => self.popup(&page, inner),
                Section::General => self.general(&page, inner),
                Section::About => self.about(&page, inner, &state),
            }
            let escape = ctx.input(|i| i.key_pressed(Key::Escape));
            let back = escape && self.step_back(&ctx);
            if icon_button(&behind, pos2(all.right() - 28.0, 28.0), 30.0, Icon::Cross, "Close").clicked() || escape && !back {
                self.close();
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

    fn sidebar(&mut self, ui: &egui::Ui, side: Rect) {
        let ctx = ui.ctx().clone();
        let painter = ui.painter();
        painter.rect_filled(side, 0.0, BAR);
        painter.vline(side.right() - 0.5, side.y_range(), Stroke::new(1.0, white(14)));
        write(painter, pos2(18.0, 28.0), NAME, bold(16.0), 100.0, TEXT);
        let place = |top: f32| Rect::from_min_size(pos2(10.0, top), vec2(SIDE - 21.0, 34.0));
        let now = self.settings.as_ref().map(|s| s.section);
        let rows = [
            (Section::Devices, 55.0, Pic::Kind(Kind::Headset), VIOLET, "Devices"),
            (Section::Apps, 91.0, Pic::Icon(Icon::Bars), BLUE, "Apps"),
            (Section::Popup, 127.0, Pic::Icon(Icon::Phone), ORANGE, "Popup"),
            (Section::General, 163.0, Pic::Icon(Icon::Sliders), GREY, "General"),
            (Section::About, 500.0, Pic::Icon(Icon::Info), GREY, "About"),
        ];
        for (section, top, pic, colour, words) in rows {
            let rect = place(top);
            let answer = press(ui, rect, Id::unique(("section", section)), words);
            let on = motion::turn(&ctx, answer.id.with("on"), now == Some(section), motion::QUICK);
            glow(painter, rect, 9.0, 26, on.max(0.45 * near(&ctx, &answer)));
            focused(painter, rect, 9.0, &answer);
            badge(painter, rect.left_center() + vec2(20.0, 0.0), pic, colour, 22.0);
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
        let rect = place(536.0);
        let answer = press(ui, rect, Id::unique("quit"), "Quit Mixer");
        let lit = near(&ctx, &answer);
        glow(painter, rect, 9.0, 12, lit);
        focused(painter, rect, 9.0, &answer);
        let ink = QUIET.lerp_to_gamma(TEXT, lit);
        draw(painter, rect.left_center() + vec2(20.0, 0.0), Icon::Power, 15.0, 1.5, ink);
        write(painter, rect.left_center() + vec2(41.0, 0.0), "Quit", medium(14.0), 90.0, ink);
        if answer.clicked() {
            self.window.hide();
            platform::leave();
        }
    }

    /// A line with a switch. True if it was pressed.
    fn flip(ui: &egui::Ui, rect: Rect, icon: Icon, colour: Color32, words: &str, on: &mut bool, below: bool) -> bool {
        let pressed = item(ui, rect, &Item { pic: Pic::Icon(icon), colour, words, tail: Tail::Switch(*on), below }).clicked();
        *on ^= pressed;
        pressed
    }

    /// The card with the switch for what's rarely needed, and room for that many lines under it. How far it's open.
    fn advanced(&mut self, ui: &egui::Ui, room: Rect, y: f32, many: usize) -> f32 {
        let Some(settings) = &mut self.settings else { return 0.0 };
        let open = motion::turn(ui.ctx(), Id::unique(("advanced", settings.section)), settings.advanced, motion::SMOOTH);
        card(ui.painter(), Rect::from_min_size(pos2(room.left(), y), vec2(room.width(), LINE_HIGH * (1.0 + many as f32 * open))));
        Self::flip(ui, lines(room, y)(0), Icon::Sliders, GREY, "Advanced options", &mut settings.advanced, false);
        if settings.advanced { open } else { 0.0 }
    }

    // ------------------------------------------------------------ devices

    fn devices(&mut self, ui: &mut egui::Ui, room: Rect, state: &State) {
        title(ui, room, "Devices");
        let wide = (room.width() - 10.0) / 2.0;
        let column = |right: bool, top: f32, high: f32| Rect::from_min_size(pos2(room.left() + if right { wide + 10.0 } else { 0.0 }, top), vec2(wide, high));
        let mut y = room.top() + 45.0;
        caption(ui, room.left(), y, "Double-click swaps");
        y += 23.0;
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
        y += 76.0 + 16.0;

        let lists = [state.known(false), state.known(true)];
        let most = lists.iter().map(Vec::len).max().unwrap_or(0).clamp(1, DEVICES);
        for (input, list) in lists.into_iter().enumerate() {
            let input = input == 1;
            let area = column(input, y + 23.0, DEVICE * most as f32);
            caption(ui, area.left(), y, if input { "Microphones" } else { "Outputs" });
            card(ui.painter(), area);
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
        y += 23.0 + DEVICE * most as f32 + 12.0;

        let row = lines(room, y);
        card(ui.painter(), row(0));
        if item(ui, row(0), &Item { pic: Pic::Kind(Kind::Speakers), colour: BLUE, words: "Windows sound settings", tail: Tail::More, below: false }).clicked() {
            platform::open_page("ms-settings:sound");
        }
        if state.outputs.iter().chain(&state.mics).any(|o| o.sonar().is_some()) {
            y += LINE_HIGH + 10.0;
            let more = self.advanced(ui, room, y, 1);
            if more > 0.0 && Self::flip(&fade(ui, more), lines(room, y)(1), Icon::Tag, VIOLET, "Show every Sonar device", &mut self.prefs.every, true) {
                self.keep_prefs();
            }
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
        badge(painter, pos2(left + 22.0, rect.center().y), Pic::Kind(face.kind), tone(face.kind).gamma_multiply(there), 44.0);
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
        let wide = (room.width() - 10.0) / 2.0;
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
                let top = room.top() + 45.0 + 23.0 + 76.0 + 6.0;
                let rows = all.len().clamp(1, ((room.bottom() - top) / OPTION) as usize);
                let left = room.left() + if *side == 1 { wide + 10.0 } else { 0.0 };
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
        if Self::flip(ui, last, Icon::Offline, GREY, "In the list", &mut there, false) {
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
        title(ui, room, "Apps");
        let mut y = room.top() + 45.0;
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
            badge(ui.painter(), area.center() - vec2(0.0, 15.0), Pic::Icon(Icon::Bars), BLUE, 36.0);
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
        y = area.bottom() + 16.0;
        let row = lines(room, y);
        card(ui.painter(), row(0).union(row(2)));
        if item(ui, row(0), &Item { pic: Pic::Kind(Kind::Headset), colour: VIOLET, words: "An output for each app", tail: Tail::Switch(self.prefs.own), below: false }).clicked() {
            self.prefs.own ^= true;
            self.keep_prefs();
        }
        let told = motion::turn(ui.ctx(), Id::unique("own told"), self.prefs.own, motion::QUICK);
        if told > 0.0 {
            write_to(ui.painter(), row(0).right_center() - vec2(62.0, 0.0), "Right-click an app in the popup", medium(12.5), 260.0, QUIET.gamma_multiply(told));
        }
        let on = QUIET_FOR.iter().position(|s| *s == self.prefs.stays);
        if let Some(at) = choice_item(ui, row(1), (Pic::Icon(Icon::Clock), ORANGE), "Keep quiet apps for", &["1 min", "5 min", "30 min", "2 hours"], on, true) {
            self.prefs.stays = QUIET_FOR[at];
            self.keep_prefs();
        }
        if item(ui, row(2), &Item { pic: Pic::Icon(Icon::Windows), colour: BLUE, words: "Windows volume mixer", tail: Tail::More, below: true }).clicked() {
            platform::open_page("ms-settings:apps-volume");
        }
    }

    // ------------------------------------------------------------ the popup

    fn popup(&mut self, ui: &egui::Ui, room: Rect) {
        title(ui, room, "Popup");
        let mut y = room.top() + 45.0;
        let tile_at = |at: usize| Rect::from_min_size(pos2(room.left() + at as f32 * (TILE.x + 10.0), y + 23.0), vec2(TILE.x, 112.0));
        caption(ui, tile_at(0).left(), y, "App names");
        caption(ui, tile_at(2).left(), y, "Apps in view");
        let mut changed = false;
        for (at, always) in [false, true].into_iter().enumerate() {
            let (pressed, on) = tile(ui, tile_at(at), if always { "Always" } else { "On hover" }, self.prefs.names == always);
            small_popup(ui.painter(), tile_at(at), 3, always, on);
            if pressed {
                (self.prefs.names, changed) = (always, true);
            }
        }
        for (at, rows) in ROWS.into_iter().enumerate() {
            let (pressed, on) = tile(ui, tile_at(at + 2), &rows.to_string(), self.prefs.rows == rows);
            small_popup(ui.painter(), tile_at(at + 2), rows, false, on);
            if pressed {
                (self.prefs.rows, changed) = (rows, true);
            }
        }
        y += 23.0 + 112.0 + 16.0;
        let row = lines(room, y);
        card(ui.painter(), row(0).union(row(3)));
        changed |= Self::flip(ui, row(0), Icon::Sort, VIOLET, "All sound on top", &mut self.prefs.whole, false);
        changed |= Self::flip(ui, row(1), Icon::Bars, LEAF, "Show loudness", &mut self.prefs.loud, true);
        changed |= Self::flip(ui, row(2), Icon::Name, PINK, "Show numbers", &mut self.prefs.numbers, true);
        let on = STEPS.iter().position(|s| *s == self.prefs.step);
        if let Some(at) = choice_item(ui, row(3), (Pic::Icon(Icon::Again), ORANGE), "Scroll wheel step", &["1", "2", "5", "10"], on, true) {
            (self.prefs.step, changed) = (STEPS[at], true);
        }
        y = row(3).bottom() + 10.0;
        let more = self.advanced(ui, room, y, 2);
        if more > 0.0 {
            let (part, row) = (&fade(ui, more), lines(room, y));
            changed |= Self::flip(part, row(1), Icon::Cross, BLUE, "Close after choosing", &mut self.prefs.close_after, true);
            changed |= Self::flip(part, row(2), Icon::Right, VIOLET, "Animations", &mut self.prefs.moving, true);
        }
        if changed {
            self.keep_prefs();
        }
    }

    // ------------------------------------------------------------ general

    fn general(&mut self, ui: &egui::Ui, room: Rect) {
        title(ui, room, "General");
        let mut y = room.top() + 45.0;
        let row = lines(room, y);
        card(ui.painter(), row(0).union(row(2)));
        let words = if self.problem { "Windows refused that" } else { "Start with Windows" };
        if item(ui, row(0), &Item { pic: Pic::Icon(Icon::Windows), colour: BLUE, words, tail: Tail::Switch(self.along), below: false }).clicked() {
            if cfg!(feature = "pretend") {
                self.along = !self.along;
            } else {
                self.problem = platform::set_starts_with_windows(!self.along).is_err();
                self.along = platform::starts_with_windows();
            }
        }
        if Self::flip(ui, row(1), Icon::Swap, ORANGE, "Double-click the icon to swap", &mut self.prefs.swap, true) {
            self.keep_prefs();
        }
        if let Some(at) = choice_item(ui, row(2), (Pic::Kind(Kind::Speakers), PINK), "Sounds", &["Off", "Quiet", "Normal"], Some(self.prefs.sounds.into()), true) {
            self.prefs.sounds = at as u8;
            self.keep_prefs();
            // To hear what was chosen.
            self.ring(Chime::Swap, Duration::ZERO);
        }
        y = row(2).bottom() + 16.0;
        caption(ui, room.left(), y, "Shortcuts");
        y += 23.0;
        let row = lines(room, y);
        card(ui.painter(), row(0).union(row(2)));
        self.shortcut(ui, row(0), 0, Pic::Icon(Icon::Grid), VIOLET, "Open Mixer");
        self.shortcut(ui, row(1), 1, Pic::Icon(Icon::Swap), ORANGE, "Swap output");
        self.shortcut(ui, row(2), 2, Pic::Kind(Kind::Mic), LEAF, "Mute microphone");
        y = row(2).bottom() + 10.0;
        let more = self.advanced(ui, room, y, 2);
        if more > 0.0 {
            let (part, row) = (&fade(ui, more), lines(room, y));
            if Self::flip(part, row(1), Icon::Phone, LEAF, "Move calls along with the output", &mut self.prefs.calls_along, true) {
                self.keep_prefs();
            }
            let sure = self.settings.as_ref().is_some_and(|s| s.sure);
            let tail = if sure { Tail::Value("Press again") } else { Tail::Nothing };
            let pressed = item(part, row(2), &Item { pic: Pic::Icon(Icon::Again), colour: RED, words: "Reset settings", tail, below: true }).clicked();
            if pressed && sure {
                self.reset();
            } else if pressed && let Some(settings) = &mut self.settings {
                settings.sure = true;
            }
        }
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
        self.updates.turn(false);
        self.keep_prefs();
        if let Some(settings) = &mut self.settings {
            settings.sure = false;
        }
    }

    /// Keys that do something from anywhere. Pressing it listens for others.
    fn shortcut(&mut self, ui: &egui::Ui, rect: Rect, which: usize, pic: Pic, colour: Color32, words: &str) {
        let ctx = ui.ctx();
        let Some((listening, wrong)) = self.settings.as_ref().map(|s| (s.listening == Some(which), s.wrong)) else { return };
        let set = self.prefs.keys[which];
        let (says, ink) = match set {
            _ if listening && wrong => ("Hold two of Ctrl, Alt and Shift".into(), WARM),
            _ if listening => ("Press the keys".into(), TEXT),
            Some((held, key)) if self.taken[which] => (format!("{} is taken", keys::says(held, key)), WARM),
            Some((held, key)) => (keys::says(held, key), TEXT),
            None => ("Off".into(), QUIET),
        };
        let tail = if listening || set.is_some() { Tail::Own(&says) } else { Tail::Value(&says) };
        let pressed = item(ui, rect, &Item { pic, colour, words, tail, below: which > 0 }).clicked();
        let right = rect.right_center() - vec2(13.0, 0.0);
        if listening {
            let wide = layout(ui.painter(), &says, bold(12.5), 300.0, ink).size().x + 22.0;
            let pill = Rect::from_min_max(right - vec2(wide, 14.0), right + vec2(0.0, 14.0));
            ui.painter().rect(pill, round(8.0), BLUE.gamma_multiply(0.22), Stroke::new(1.0, BLUE), StrokeKind::Inside);
            write_mid(ui.painter(), pill.center(), &says, bold(12.5), wide, ink);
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
            write_to(ui.painter(), right - vec2(28.0, 0.0), &says, medium(13.5), 260.0, ink);
            if icon_button(ui, right - vec2(9.0, 0.0), 26.0, Icon::Cross, &format!("No shortcut: {words}")).clicked() {
                self.prefs.keys[which] = None;
                return self.keep_prefs();
            }
        }
        if pressed {
            self.listen(ctx, if listening { None } else { Some(which) });
        }
    }

    fn listen(&mut self, ctx: &egui::Context, which: Option<usize>) {
        if let Some(settings) = &mut self.settings {
            (settings.listening, settings.wrong) = (which, false);
        }
        self.ask_for_keys();
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ about

    fn about(&mut self, ui: &egui::Ui, room: Rect, state: &State) {
        let painter = ui.painter();
        let middle = pos2(room.center().x, room.top() + 118.0);
        let mark = self.mark(ui.ctx(), 88.0);
        painter.image(mark.id(), Rect::from_center_size(middle, Vec2::splat(88.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        // Its lower half is as dark as the page.
        painter.rect_stroke(Rect::from_center_size(middle, Vec2::splat(88.0)), round(20.0), Stroke::new(1.0, white(24)), StrokeKind::Inside);
        write_mid(painter, middle + vec2(0.0, 72.0), NAME, bold(22.0), 200.0, TEXT);
        write_mid(painter, middle + vec2(0.0, 96.0), &format!("Version {VERSION}"), medium(13.0), 200.0, QUIET);
        let there = |all: Vec<&Output>| all.iter().filter(|o| !o.off).count();
        let tiles = [
            (Pic::Kind(Kind::Headset), VIOLET, there(state.known(false)), "Outputs"),
            (Pic::Kind(Kind::Mic), LEAF, there(state.known(true)), "Microphones"),
            (Pic::Icon(Icon::Bars), BLUE, state.apps.iter().filter(|app| app.playing).count(), "Playing now"),
        ];
        let (top, wide) = (middle.y + 130.0, 132.0);
        let left = room.center().x - (3.0 * wide + 20.0) / 2.0;
        if notice::has_card(&self.updates) {
            notice::card(ui, Rect::from_min_size(pos2(left, top), vec2(3.0 * wide + 20.0, 104.0)), &self.updates, NAME);
        } else {
            for (at, (pic, colour, number, words)) in tiles.into_iter().enumerate() {
                let rect = Rect::from_min_size(pos2(left + at as f32 * (wide + 10.0), top), vec2(wide, 104.0));
                card(painter, rect);
                badge(painter, rect.min + vec2(27.0, 27.0), pic, colour, 26.0);
                write(painter, rect.min + vec2(14.0, 62.0), &number.to_string(), bold(17.0), wide - 28.0, TEXT);
                write(painter, rect.min + vec2(14.0, 83.0), words, medium(12.5), wide - 28.0, QUIET);
            }
        }
        let rect = Rect::from_min_size(pos2(left, top + 114.0), vec2(3.0 * wide + 20.0, LINE_HIGH));
        card(painter, rect);
        if item(ui, rect, &Item { pic: Pic::Icon(Icon::Folder), colour: BLUE, words: "Files", tail: Tail::More, below: false }).clicked()
            && let Some(folder) = self.reader.file.parent()
        {
            platform::show_folder(folder);
        }
        notice::switch(ui, Rect::from_min_size(pos2(left, top + 114.0 + LINE_HIGH + 10.0), vec2(3.0 * wide + 20.0, notice::SWITCH)), &self.updates);
    }
}

/// Which keys were pressed just now, if they're any that can be used.
fn heard(ctx: &egui::Context) -> Keys {
    ctx.input(|i| {
        i.events.iter().find_map(|event| match event {
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                let held = if modifiers.ctrl { keys::CTRL } else { 0 } | if modifiers.alt { keys::ALT } else { 0 } | if modifiers.shift { keys::SHIFT } else { 0 };
                keys::named(key.name()).map(|key| (held, key))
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
    badge(painter, rect.left_center() + vec2(25.0, 0.0), Pic::Kind(kind), tone(face.kind).gamma_multiply(there), 26.0);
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
    let sheet = Rect::from_center_size(pos2(tile.center().x, tile.top() + 43.0), size);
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
