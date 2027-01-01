//! What the pages of the settings are made of. Taken from Swap, so that they look alike.

use super::*;
use crate::icons::Icon;
use egui::{Response, Stroke, StrokeKind, text::LayoutJob};
use std::sync::Arc;

pub const PINK: Color32 = Color32::from_rgb(0xE8, 0x57, 0x8E);
pub const GREY: Color32 = Color32::from_rgb(0x6B, 0x72, 0x80);
pub const WARM: Color32 = Color32::from_rgb(0xFF, 0xB0, 0xA4);
pub const RAISED: Color32 = Color32::from_rgb(0x30, 0x34, 0x37);

/// What's drawn on a tile.
#[derive(Clone, Copy)]
pub enum Pic {
    Icon(Icon),
    Kind(Kind),
}

/// What stands in front of a row of the settings: a drawing without a tile.
pub type Sign = Pic;

/// The one colour of every icon. Only logos have their own, and what says how something is.
pub const ICON: Color32 = QUIET;

pub fn sign(painter: &Painter, middle: Pos2, pic: Pic, size: f32, ink: Color32) {
    match pic {
        Pic::Icon(icon) => draw(painter, middle, icon, size, 1.5, ink),
        Pic::Kind(kind) => sketch(painter, middle, kind, size * 0.94, size * 0.094, ink),
    }
}

pub fn round(radius: f32) -> CornerRadius {
    CornerRadius::same(radius.round() as u8)
}

/// One of the drawings, `size` high.
pub fn draw(painter: &Painter, at: Pos2, icon: Icon, size: f32, width: f32, ink: Color32) {
    let corner = at - Vec2::splat(size / 2.0);
    let width = width * size / 16.0;
    for line in icon.lines() {
        let points: Vec<Pos2> = line.points.iter().map(|(x, y)| corner + vec2(*x, *y) * (size / 16.0)).collect();
        if line.filled {
            // All of these bulge outwards but the star, which does from its middle.
            let middle = points.iter().fold(Vec2::ZERO, |sum, p| sum + p.to_vec2()) / points.len() as f32;
            let mut mesh = egui::Mesh::default();
            mesh.colored_vertex(middle.to_pos2(), ink);
            for point in &points {
                mesh.colored_vertex(*point, ink);
            }
            for i in 0..points.len() as u32 {
                mesh.add_triangle(0, i + 1, (i + 1) % points.len() as u32 + 1);
            }
            painter.add(mesh);
            // Softens its edge.
            paint::line(painter, &points, true, 0.6, ink);
            continue;
        }
        // A sharp turn is where one stroke ends and the next begins.
        let many = points.len();
        let sharp = |i: usize| {
            let (a, b, c) = (points[(i + many - 1) % many], points[i], points[(i + 1) % many]);
            (b - a).normalized().dot((c - b).normalized()) < 0.75
        };
        let turns: Vec<usize> = if line.closed { (0..many).filter(|i| sharp(*i)).collect() } else { (1..many.saturating_sub(1)).filter(|i| sharp(*i)).collect() };
        if turns.is_empty() {
            paint::line(painter, &points, line.closed, width, ink);
        } else if line.closed {
            for (n, from) in turns.iter().enumerate() {
                let to = turns.get(n + 1).copied().unwrap_or(turns[0] + many);
                let part: Vec<Pos2> = (*from..=to).map(|i| points[i % many]).collect();
                paint::line(painter, &part, false, width, ink);
            }
        } else {
            let mut from = 0;
            for to in turns.into_iter().chain([many - 1]) {
                paint::line(painter, &points[from..=to], false, width, ink);
                from = to;
            }
        }
    }
}

pub fn layout(painter: &Painter, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Arc<egui::Galley> {
    let mut job = LayoutJob::simple_singleline(words.to_owned(), font, ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width(wide.max(1.0));
    painter.layout_job(job)
}

/// On one line, starting at `at` and centred on its height. Gives back where it is.
pub fn write(painter: &Painter, at: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(at.x, motion::near(painter.ctx(), at.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

/// The same, ending there.
pub fn write_to(painter: &Painter, end: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(motion::near(painter.ctx(), end.x - galley.size().x), motion::near(painter.ctx(), end.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

pub fn write_mid(painter: &Painter, middle: Pos2, words: &str, font: egui::FontId, wide: f32, ink: Color32) -> Rect {
    let galley = layout(painter, words, font, wide, ink);
    let start = pos2(motion::near(painter.ctx(), middle.x - galley.size().x / 2.0), motion::near(painter.ctx(), middle.y - galley.size().y / 2.0));
    let rect = Rect::from_min_size(start, galley.size());
    painter.galley(start, galley, ink);
    rect
}

/// Whether it's pointed at or has the keyboard, from 0 to 1.
pub fn near(ctx: &egui::Context, answer: &Response) -> f32 {
    motion::turn(ctx, answer.id.with("near"), answer.hovered() || answer.has_focus(), motion::QUICK)
}

/// The highlight behind something, growing from its middle.
pub fn glow(painter: &Painter, rect: Rect, radius: f32, strong: u8, at: f32) {
    if at > 0.0 {
        let grown = Rect::from_center_size(rect.center(), rect.size() * vec2(0.94 + 0.06 * at, 0.84 + 0.16 * at));
        painter.rect_filled(grown, round(radius), white(strong).gamma_multiply(at));
    }
}

/// For whoever uses the keyboard.
pub fn focused(painter: &Painter, rect: Rect, radius: f32, answer: &Response) {
    if answer.has_focus() {
        painter.rect_stroke(rect, round(radius), Stroke::new(1.5, BLUE), StrokeKind::Inside);
    }
}

pub fn press(ui: &egui::Ui, rect: Rect, id: Id, says: &str) -> Response {
    let answer = ui.interact(rect, id, Sense::click());
    answer.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, says));
    answer
}

/// A small button that's only a drawing.
pub fn icon_button(ui: &egui::Ui, middle: Pos2, size: f32, icon: Icon, says: &str) -> Response {
    let rect = Rect::from_center_size(middle, Vec2::splat(size));
    let answer = press(ui, rect, Id::unique(("icon button", says)), says);
    let lit = near(ui.ctx(), &answer);
    glow(ui.painter(), rect, 8.0, 20, lit);
    focused(ui.painter(), rect, 8.0, &answer);
    draw(ui.painter(), middle, icon, 16.0, 1.5, QUIET.lerp_to_gamma(TEXT, lit));
    answer
}

pub fn toggle(ui: &egui::Ui, middle: Pos2, id: Id, on: bool) {
    let at = motion::turn(ui.ctx(), id.with("on"), on, motion::QUICK);
    let track = Rect::from_center_size(middle, vec2(34.0, 20.0));
    ui.painter().rect_filled(track, round(10.0), white(38).lerp_to_gamma(BLUE, at));
    ui.painter().circle_filled(pos2(egui::lerp(track.min.x + 10.0..=track.max.x - 10.0, at), middle.y), 8.0, Color32::WHITE);
}

/// The same place, for something that's cut off at its edge or shows through.
pub fn part(ui: &egui::Ui, area: Rect) -> egui::Ui {
    let mut part = egui::Ui::new(ui.ctx().clone(), ui.scope_id().with(("part", area.min.x as i32, area.min.y as i32)), egui::UiBuilder::new().layer_id(ui.layer_id()).max_rect(area));
    part.set_clip_rect(area.intersect(ui.clip_rect()));
    if !ui.is_enabled() {
        part.disable();
    }
    // Last, as what's disabled is dimmed otherwise.
    part.set_opacity(ui.opacity());
    part
}

pub fn fade(ui: &egui::Ui, there: f32) -> egui::Ui {
    let mut part = part(ui, ui.clip_rect());
    part.multiply_opacity(there);
    part
}

/// What's at the right of a line on a card.
pub enum Tail {
    Switch(bool),
    More,
}

pub struct Item<'a> {
    pub pic: Pic,
    pub words: &'a str,
    pub tail: Tail,
    /// Whether there's one above it on the same card.
    pub below: bool,
}

/// One line of a card, with a drawing in front.
pub fn item(ui: &egui::Ui, rect: Rect, item: &Item<'_>) -> Response {
    let answer = ui.interact(rect, Id::unique(("item", item.words)), Sense::click());
    answer.widget_info(|| match item.tail {
        Tail::Switch(on) => egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, item.words),
        Tail::More => egui::WidgetInfo::labeled(egui::Role::Button, true, item.words),
    });
    let (ctx, painter) = (ui.ctx(), ui.painter());
    if item.below {
        painter.hline(rect.left() + 14.0..=rect.right(), rect.top(), Stroke::new(1.0, white(14)));
    }
    let lit = near(ctx, &answer);
    glow(painter, rect.shrink(4.0), 9.0, 12, lit);
    focused(painter, rect.shrink(4.0), 9.0, &answer);
    // On About it's below rows of the popup's own, and in line with them.
    let (icon, size, words) = if matches!(item.tail, Tail::More) { (23.0, 16.0, 41.0) } else { (25.0, 18.0, 50.0) };
    sign(painter, rect.left_center() + vec2(icon, 0.0), item.pic, size, ICON);
    write(painter, rect.left_center() + vec2(words, 0.0), item.words, medium(14.0), rect.width() * 0.6, TEXT);
    let end = rect.right_center() - vec2(13.0, 0.0);
    match item.tail {
        Tail::Switch(on) => toggle(ui, end - vec2(17.0, 0.0), answer.id, on),
        Tail::More => draw(painter, end - vec2(5.0, 0.0), Icon::Right, 14.0, 1.6, QUIET.lerp_to_gamma(TEXT, lit)),
    }
    answer
}

pub fn card(painter: &Painter, rect: Rect) {
    painter.rect_filled(rect, round(13.0), CARD);
}

pub fn caption(ui: &egui::Ui, left: f32, y: f32, words: &str) {
    write(ui.painter(), pos2(left + 2.0, y + 8.0), words, bold(12.5), 280.0, QUIET);
}
