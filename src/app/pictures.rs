//! Pictures of the popup without a window: the triangles a frame is made of, filled in by hand the way the graphics card does it.
//!
//! `MIXER_PICTURES=<folder> cargo test pictures -- --ignored` puts one of each scene in that folder. Everything in them is made up.

use super::tests::Screen;
use super::*;
use eframe::{
    egui::{ClippedPrimitive, Event as E, ImageData, Mesh, TextureId, epaint::Primitive, epaint::textures::TexturesDelta},
    epaint::ClippedShape,
};
use mixer::mix::Whole;

/// What the last frame drew, and the pictures and letters it was drawn with.
#[derive(Default)]
pub struct Paper {
    textures: HashMap<TextureId, ([usize; 2], Vec<Color32>)>,
    pub shapes: Vec<ClippedShape>,
}

impl Paper {
    pub fn take(&mut self, mut delta: TexturesDelta, shapes: Vec<ClippedShape>) {
        for (id, changes) in delta.set.drain() {
            for change in changes {
                let ImageData::Color(image) = change.image;
                let Some([left, top]) = change.pos else {
                    self.textures.insert(id, (image.resolution(), image.pixels().to_vec()));
                    continue;
                };
                let (size, dots) = self.textures.get_mut(&id).expect("a part of a texture that isn't there");
                for (y, line) in image.pixels().chunks_exact(image.resolution()[0]).enumerate() {
                    let start = (top + y) * size[0] + left;
                    dots[start..start + line.len()].copy_from_slice(line);
                }
            }
        }
        for id in delta.free.drain() {
            self.textures.remove(&id);
        }
        self.shapes = shapes;
    }

    /// This many points of the frame from the top left, `scale` dots to a point, on a plain colour.
    pub fn draw(&self, ctx: &egui::Context, size: Vec2, scale: f32, back: Color32) -> image::RgbaImage {
        let wide = (size * scale).round();
        let mut out = Sheet { wide: wide.x as usize, high: wide.y as usize, dots: vec![floats(back); wide.x as usize * wide.y as usize] };
        for ClippedPrimitive { clip_rect, primitive } in ctx.tessellate(self.shapes.clone(), scale) {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let clip = Rect::from_min_max((clip_rect.min.to_vec2() * scale).round().to_pos2(), (clip_rect.max.to_vec2() * scale).round().to_pos2());
            out.fill(&mesh, clip, scale, &self.textures[&mesh.texture_id]);
        }
        image::RgbaImage::from_fn(out.wide as u32, out.high as u32, |x, y| image::Rgba(out.dots[y as usize * out.wide + x as usize].map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)))
    }
}

fn floats(colour: Color32) -> [f32; 4] {
    colour.to_array().map(|c| f32::from(c) / 255.0)
}

struct Sheet {
    wide: usize,
    high: usize,
    dots: Vec<[f32; 4]>,
}

impl Sheet {
    fn fill(&mut self, mesh: &Mesh, clip: Rect, scale: f32, texture: &([usize; 2], Vec<Color32>)) {
        let clip = clip.intersect(Rect::from_min_size(Pos2::ZERO, vec2(self.wide as f32, self.high as f32)));
        for three in mesh.indices.chunks_exact(3) {
            let mut corners = [0, 1, 2].map(|i| &mesh.vertices[three[i] as usize]);
            let mut at = corners.map(|corner| corner.pos * scale);
            let cross = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let mut area = cross(at[0], at[1], at[2]);
            if area == 0.0 {
                continue;
            }
            if area < 0.0 {
                corners.swap(1, 2);
                at.swap(1, 2);
                area = -area;
            }
            let colours = corners.map(|corner| floats(corner.color));
            let around = Rect::from_points(&at).intersect(clip);
            if !around.is_positive() {
                continue;
            }
            for y in around.top().floor() as usize..(around.bottom().ceil() as usize).min(self.high) {
                for x in around.left().floor() as usize..(around.right().ceil() as usize).min(self.wide) {
                    let middle = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if !clip.contains(middle) {
                        continue;
                    }
                    // How much each corner counts. A dot right on the edge of two triangles belongs to only one of them.
                    let part = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
                        let (way, much) = (at[b] - at[a], cross(at[a], at[b], middle));
                        let mine = way.y < 0.0 || (way.y == 0.0 && way.x > 0.0);
                        if much > 0.0 || (much == 0.0 && mine) { much / area } else { -1.0 }
                    });
                    if part.iter().any(|part| *part < 0.0) {
                        continue;
                    }
                    let mix = |of: [f32; 3]| of[0] * part[0] + of[1] * part[1] + of[2] * part[2];
                    let dot = looked_up(texture, mix(corners.map(|c| c.uv.x)), mix(corners.map(|c| c.uv.y)));
                    let ink: [f32; 4] = std::array::from_fn(|i| dot[i] * mix([colours[0][i], colours[1][i], colours[2][i]]));
                    let under = &mut self.dots[y * self.wide + x];
                    *under = std::array::from_fn(|i| ink[i] + under[i] * (1.0 - ink[3]));
                }
            }
        }
    }
}

/// Between the four nearest dots of a texture.
fn looked_up((size, dots): &([usize; 2], Vec<Color32>), u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u * size[0] as f32 - 0.5, v * size[1] as f32 - 0.5);
    let dot = |x: f32, y: f32| floats(dots[(y.max(0.0) as usize).min(size[1] - 1) * size[0] + (x.max(0.0) as usize).min(size[0] - 1)]);
    let (left, top) = (x.floor(), y.floor());
    let (right, down) = (x - left, y - top);
    let four = [(dot(left, top), (1.0 - right) * (1.0 - down)), (dot(left + 1.0, top), right * (1.0 - down)), (dot(left, top + 1.0), (1.0 - right) * down), (dot(left + 1.0, top + 1.0), right * down)];
    std::array::from_fn(|i| four.iter().map(|(dot, part)| dot[i] * part).sum())
}

const GREEN_WALL: Color32 = Color32::from_rgb(0x49, 0x69, 0x5F);

fn made_up(apps: &[(&str, u8)], current: &str) -> State {
    let output = |id: &str, name: &str, kind, made_up| Output { id: id.into(), name: name.into(), kind, made_up };
    let outputs = vec![
        output("a", "Studio Headphones", Kind::Headset, false),
        output("b", "Desk Speakers", Kind::Speakers, false),
        output("c", "Living Room TV", Kind::Screen, false),
        output("d", "Travel Buds", Kind::Earbuds, false),
        output("e", "SteelMaker Mixdeck - Gaming", Kind::Speakers, true),
    ];
    let apps = apps
        .iter()
        .map(|(name, volume)| Row { key: format!("{}.exe", name.to_lowercase()), name: name.to_string(), path: String::new(), volume: *volume, muted: false, playing: true, elsewhere: None, peak: 0.0 })
        .collect();
    State { outputs, current: Some(current.into()), apps, whole: Whole { volume: 70, muted: false }, refused: false }
}

/// Four outputs, as there's nothing made up by another program in these.
fn plain(apps: &[(&str, u8)]) -> State {
    let mut state = made_up(apps, "a");
    state.outputs.pop();
    state
}

#[test]
#[ignore = "only when pictures are wanted"]
fn pictures() {
    let folder = std::path::PathBuf::from(std::env::var_os("MIXER_PICTURES").expect("MIXER_PICTURES says where they go"));
    let scale = std::env::var("MIXER_SCALE").ok().and_then(|scale| scale.parse().ok()).unwrap_or(2.0);
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), scale, GREEN_WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let start = |state: State, menu: bool| {
        let mut screen = Screen::scaled(state, scale);
        screen.open(menu);
        screen
    };
    const DESIGN: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Steam", 80)];
    const THREE: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Steam", 100)];

    save("0 design", &start(plain(DESIGN), false));
    save("1 playing", &start(plain(THREE), false));

    let mut state = plain(THREE);
    state.apps[1].muted = true;
    let mut screen = start(state, false);
    screen.point("Discord");
    save("2 muted and pointed at", &screen);

    save("3 somewhere else", &start(made_up(THREE, "e"), false));
    save("4 nothing playing", &start(plain(&[]), false));
    save("5 menu", &start(plain(THREE), true));

    let mut screen = start(plain(THREE), true);
    screen.app.page = Page::Choose(0);
    screen.wait(0.5);
    save("6 choose outputs", &screen);

    // Not for the owner: what's likely to go wrong.
    let mut screen = start(made_up(THREE, "e"), true);
    save("x1 menu somewhere else", &screen);
    screen.app.page = Page::Choose(1);
    screen.wait(0.5);
    save("x2 choose somewhere else", &screen);
    save("x3 nothing somewhere else", &start(made_up(&[], "e"), false));
    let mut state = made_up(&[("Discord", 0), ("Spotify", 3), ("Steam", 100), ("Chrome", 97), ("Unknown", 50), ("Zoom", 12), ("Slack", 40), ("Vlc", 5)], "e");
    (state.apps[0].peak, state.apps[2].peak, state.apps[4].peak) = (0.5, 0.4, 0.2);
    state.outputs[4].name = "A very long name for a television in the living room".into();
    state.refused = true;
    let mut screen = start(state, false);
    screen.point("Unknown");
    save("x4 many", &screen);

    let mut screen = start(made_up(THREE, "e"), false);
    screen.click(pos2(ROOM + 80.0, ROOM + 28.0));
    screen.app.reader.state.lock().unwrap().current = Some("a".into());
    screen.wait(0.5);
    save("x5 and back", &screen);
    screen.frame(vec![E::PointerMoved(pos2(ROOM + 150.0, ROOM + MARGIN + SWITCH + 10.0))]);
    screen.wait(0.5);
    save("x6 and back pointed at", &screen);

    // In between: another output lights up, the name comes, and it opens.
    let mut screen = start(plain(THREE), false);
    screen.click(pos2(ROOM + 220.0, ROOM + 40.0));
    for at in 0..4 {
        save(&format!("y switch {at}"), &screen);
        screen.wait(0.04);
    }
    let mut screen = start(plain(THREE), false);
    let row = pos2(ROOM + 150.0, ROOM + MARGIN + SWITCH + ABOVE + ROW / 2.0);
    screen.frame(vec![E::PointerMoved(row)]);
    for at in 0..4 {
        save(&format!("y name {at}"), &screen);
        screen.wait(0.04);
    }
    let mut screen = start(plain(THREE), false);
    motion::begin(&screen.ctx, opening());
    for at in 0..4 {
        screen.frame(Vec::new());
        save(&format!("y open {at}"), &screen);
        screen.wait(0.04);
    }
}

impl Screen {
    /// Puts the pointer on a program's slider.
    fn point(&mut self, name: &str) {
        let row = self.app.rows.iter().position(|row| row.name == name).unwrap();
        self.frame(vec![E::PointerMoved(super::tests::at(row, 150.0) + vec2(0.0, if self.app.aside.is_some() { PLACE } else { 0.0 }))]);
        self.wait(0.5);
    }
}

#[test]
fn a_picture_has_the_colours_that_were_drawn() {
    let mut screen = Screen::scaled(plain(&[]), 2.0);
    screen.open(false);
    let picture = screen.paper.draw(&screen.ctx, screen.size(), 2.0, GREEN_WALL);
    let dot = |x: f32, y: f32| picture.get_pixel((x * 2.0) as u32, (y * 2.0) as u32).0;
    assert_eq!(dot(1.0, 1.0), GREEN_WALL.to_array());
    // Between the switch and the first row there's only the sheet.
    assert_eq!(dot(ROOM + 152.0, ROOM + 4.0), look::PANEL.to_array());
}
