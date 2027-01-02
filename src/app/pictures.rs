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

pub fn made_up(apps: &[(&str, u8)]) -> State {
    let (outputs, mics) = mixer::mix::made_up_devices();
    let apps = apps
        .iter()
        .map(|(name, volume)| Row { key: format!("{}.exe", name.to_lowercase()), name: name.to_string(), path: String::new(), volume: *volume, muted: false, playing: true, elsewhere: None, peak: 0.0, own: None, late: false })
        .collect();
    State { outputs, current: Some("sonar".into()), mics, mic: Some("sonar mic".into()), apps, whole: Whole { volume: 70, muted: false }, talk: Whole { volume: 85, muted: false }, ..Default::default() }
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

    let press = |screen: &mut Screen, input: bool| {
        screen.click(pos2(ROOM + if input { 230.0 } else { 80.0 }, ROOM + MARGIN + SWITCH / 2.0));
        screen.wait(0.5);
    };
    save("1 closed", &start(made_up(DESIGN), false));
    let mut screen = start(made_up(DESIGN), false);
    press(&mut screen, false);
    save("2 output", &screen);
    press(&mut screen, true);
    save("3 input", &screen);
    save("4 nothing playing", &start(made_up(&[]), false));
    save("5 menu", &start(made_up(DESIGN), true));
    let mut state = made_up(THREE);
    state.apps[1].muted = true;
    let mut screen = start(state, false);
    screen.point("Discord");
    save("6 muted and pointed at", &screen);

    // Each with its own output.
    let owns = |apps: &[(&str, u8)]| {
        let mut state = made_up(apps);
        state.apps[1].own = Some("socket".into());
        let mut screen = start(state, false);
        screen.app.prefs.own = true;
        screen.open(false);
        screen
    };
    let mut screen = owns(DESIGN);
    save("o1 closed", &screen);
    screen.right_click(super::tests::at(1, 31.0));
    screen.wait(0.5);
    screen.point("Spotify");
    save("o2 open", &screen);
    screen.key_escape();
    screen.app.reader.state.lock().unwrap().apps[1].late = true;
    screen.point("Spotify");
    save("o3 late", &screen);
    screen.app.prefs.whole = true;
    screen.app.prefs.names = true;
    screen.open(false);
    screen.right_click(super::tests::at(1, 31.0));
    screen.wait(0.5);
    save("o4 names and all sound", &screen);

    // The words are longest here, right over the knobs.
    let mut screen = owns(&[("Discord", 60), ("Spotify", 42), ("Steam", 22), ("Chrome", 8)]);
    let long = |screen: &Screen| {
        let mut state = screen.app.reader.state.lock().unwrap();
        state.apps[0].own = Some("headset".into());
        state.apps[2].late = true;
        (state.apps[3].own, state.apps[3].name) = (Some("socket".into()), "A long name for a game".into());
    };
    long(&screen);
    screen.point("Spotify");
    save("o5 over the knob", &screen);
    screen.app.prefs.names = true;
    screen.open(false);
    screen.wait(0.5);
    save("o6 names over the knobs", &screen);

    // The settings, page by page.
    const MORE: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Steam", 80), ("Chrome", 97), ("Zoom", 12), ("Slack", 40), ("Vlc", 5), ("Starfall", 50)];
    let settings = |section: settings::Section| {
        let mut screen = start(made_up(MORE), true);
        screen.app.open_settings(&screen.ctx.clone(), section);
        screen.wait(0.5);
        screen
    };
    use renew::Stage;
    let mut screen = start(made_up(DESIGN), false);
    for (name, stage) in [("found", Stage::Found), ("getting", Stage::Getting(62)), ("trouble", Stage::Trouble("No internet".into())), ("done", Stage::Done)] {
        super::tests::found(&screen, stage);
        for page in [Page::Main, Page::News] {
            screen.app.page = page;
            screen.wait(0.5);
            save(&format!("update {name} {page:?}"), &screen);
        }
    }
    super::tests::found(&screen, Stage::Quiet);
    screen.app.page = Page::Main;
    screen.wait(0.5);
    save("update later", &screen);
    screen.open(true);
    save("update menu", &screen);
    use settings::Section;
    let mut screen = settings(Section::About);
    super::tests::found(&screen, Stage::Found);
    screen.wait(0.5);
    save("update about", &screen);
    // What they change.
    let mut screen = start(made_up(DESIGN), false);
    (screen.app.prefs.names, screen.app.prefs.whole) = (true, true);
    screen.open(false);
    save("p1 names and all sound", &screen);
    let mut state = made_up(DESIGN);
    state.talk.muted = true;
    let mut screen = start(state, false);
    press(&mut screen, true);
    save("p2 muted microphone", &screen);
    let mut state = made_up(DESIGN);
    (state.talk.muted, state.whole.muted) = (true, true);
    let mut screen = start(state, false);
    save("m1 both muted", &screen);
    screen.frame(vec![egui::Event::PointerMoved(pos2(WIDTH / 2.0 + ROOM + BESIDE / 2.0 + 20.0, ROOM + MARGIN + SWITCH / 2.0))]);
    screen.wait(0.5);
    save("m2 muted and pointed at", &screen);
    let mut screen = start(made_up(DESIGN), false);
    screen.frame(vec![egui::Event::PointerMoved(pos2(WIDTH / 2.0 + ROOM + BESIDE / 2.0 + 20.0, ROOM + MARGIN + SWITCH / 2.0))]);
    screen.wait(0.5);
    save("m3 pointed at", &screen);
    let mut screen = start(made_up(MORE), false);
    (screen.app.prefs.rows, screen.app.prefs.numbers) = (8, false);
    screen.open(false);
    save("p3 eight without numbers", &screen);

    // Not for the owner: what's likely to go wrong.
    let mut state = made_up(&[("Discord", 0), ("Spotify", 3), ("Steam", 100), ("Chrome", 97), ("Unknown", 50), ("Zoom", 12), ("Slack", 40), ("Vlc", 5)]);
    (state.apps[0].peak, state.apps[2].peak, state.apps[4].peak) = (0.5, 0.4, 0.2);
    state.outputs.extend((0..5).map(|i| Output::new(&format!("x{i}"), "A very long name for a television in the living room", if i % 2 == 0 { Kind::Speakers } else { Kind::Earbuds })));
    state.current = Some("x0".into());
    state.refused = true;
    let mut screen = start(state, false);
    screen.point("Unknown");
    save("x1 many", &screen);
    press(&mut screen, false);
    save("x2 many open", &screen);
    let mut state = made_up(THREE);
    state.current = Some("sonar chat".into());
    state.outputs.iter_mut().chain(&mut state.mics).for_each(|o| o.behind = None);
    let mut screen = start(state, false);
    press(&mut screen, false);
    save("x3 sonar says nothing", &screen);
    save("x4 nothing at all", &start(State::default(), false));

    // In between: a list opens, the name comes, and it opens.
    let mut screen = start(made_up(THREE), false);
    screen.click(pos2(ROOM + 80.0, ROOM + 33.0));
    for at in 0..5 {
        save(&format!("y list {at}"), &screen);
        screen.wait(0.04);
    }
    let mut screen = start(made_up(THREE), false);
    motion::begin(&screen.ctx, opening());
    for at in 0..4 {
        screen.frame(Vec::new());
        save(&format!("y open {at}"), &screen);
        screen.wait(0.04);
    }
}

impl Screen {
    /// Presses what a screen reader knows by this name.
    pub fn click_on(&mut self, name: &str) {
        self.frame(Vec::new());
        let told = self.told.as_ref().expect("nothing was told");
        let found = told.nodes.iter().map(|(_, node)| node).filter(|node| node.label().is_some_and(|label| label.starts_with(name)));
        let place = found.filter_map(|node| node.bounds()).next().unwrap_or_else(|| panic!("there's no {name}"));
        let at = pos2(((place.x0 + place.x1) / 2.0) as f32, ((place.y0 + place.y1) / 2.0) as f32);
        self.click(at);
        self.wait(0.5);
    }

    pub fn key_escape(&mut self) {
        self.frame(vec![E::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }]);
        self.wait(0.5);
    }

    /// Puts the pointer on a program's slider.
    fn point(&mut self, name: &str) {
        let row = self.app.rows.iter().position(|row| row.name == name).unwrap();
        self.frame(vec![E::PointerMoved(super::tests::at(row, 150.0))]);
        self.wait(0.5);
    }
}

#[test]
fn a_picture_has_the_colours_that_were_drawn() {
    let mut screen = Screen::scaled(made_up(&[]), 2.0);
    screen.open(false);
    let picture = screen.paper.draw(&screen.ctx, screen.size(), 2.0, GREEN_WALL);
    let dot = |x: f32, y: f32| picture.get_pixel((x * 2.0) as u32, (y * 2.0) as u32).0;
    assert_eq!(dot(1.0, 1.0), GREEN_WALL.to_array());
    // Between the switch and the first row there's only the sheet.
    assert_eq!(dot(ROOM + 152.0, ROOM + 4.0), look::PANEL.to_array());
}

/// A long name on a top button: at rest, while it goes by, and at its end.
#[test]
#[ignore = "only when pictures are wanted"]
fn names_going_by() {
    let folder = std::path::PathBuf::from(std::env::var_os("MIXER_PICTURES").expect("MIXER_PICTURES says where they go"));
    let mut state = made_up(&[("Discord", 64), ("Spotify", 28), ("Steam", 80)]);
    state.outputs.push(Output::new("x", "Arctis Nova Pro Wireless", Kind::Headset));
    state.current = Some("x".into());
    let mut screen = Screen::scaled(state, 2.0);
    screen.open(false);
    let save = |screen: &Screen, at: usize| screen.paper.draw(&screen.ctx, screen.size(), 2.0, GREEN_WALL).save(folder.join(format!("name {at}.png"))).unwrap();
    save(&screen, 0);
    screen.frame(vec![egui::Event::PointerMoved(pos2(ROOM + 80.0, ROOM + 33.0))]);
    for at in 1..4 {
        screen.wait([1.0, 0.6, 4.0][at - 1]);
        save(&screen, at);
    }
}

/// The settings, page by page: `MIXER_PICTURES=<folder> cargo test settings_pictures -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn settings_pictures() {
    use settings::Section;
    let folder = std::path::PathBuf::from(std::env::var_os("MIXER_PICTURES").expect("MIXER_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, GREEN_WALL).save(folder.join(format!("{name}.png"))).unwrap();
    const MORE: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Steam", 80), ("Chrome", 97), ("Zoom", 12), ("Slack", 40), ("Vlc", 5), ("Starfall", 50)];
    let page = |section: Section| {
        let mut screen = Screen::scaled(made_up(MORE), 2.0);
        screen.app.open_settings(&screen.ctx.clone(), section);
        screen.wait(0.5);
        screen
    };
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let mut screen = page(Section::Devices);
            save("s1 devices", &screen);
            screen.click_on("Favourite 2");
            save("s2 favourite", &screen);
            let mut screen = page(Section::Devices);
            screen.click_on("Yeti X Headphone socket");
            save("s3 one device", &screen);
        });
        threads.spawn(|| {
            let mut screen = page(Section::Apps);
            screen.click_on("Slack");
            screen.click_on("Zoom");
            save("s4 apps", &screen);
            screen.click_on("Pick an output per app");
            save("s4 apps, own output", &screen);
            let mut screen = Screen::scaled(made_up(&[]), 2.0);
            screen.app.open_settings(&screen.ctx.clone(), Section::Apps);
            screen.wait(0.5);
            save("s5 no apps", &screen);
        });
        threads.spawn(|| {
            let mut screen = page(Section::Popup);
            save("s6 popup", &screen);
            screen.click_on("Show numbers");
            save("s7 popup changed", &screen);
            save("sA about", &page(Section::About));
        });
        threads.spawn(|| {
            let mut screen = page(Section::General);
            screen.app.prefs.keys = [Some((3, 0x4D)), None, Some((3, 0x58))];
            screen.wait(0.1);
            save("s8 general", &screen);
            screen.app.taken[2] = true;
            screen.app.problem = true;
            screen.click_on("Swap output");
            screen.click_on("Reset settings");
            save("s9 general in trouble", &screen);
        });
    });
}

/// Eight programs and a list open, on the screens of small laptops.
#[test]
#[ignore = "only when pictures are wanted"]
fn low_screens() {
    let folder = std::path::PathBuf::from(std::env::var_os("MIXER_PICTURES").expect("MIXER_PICTURES says where they go"));
    const MORE: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Steam", 80), ("Chrome", 97), ("Zoom", 12), ("Slack", 40), ("Vlc", 5), ("Starfall", 50)];
    for (name, scale, free) in [("1080", 2.0, 952), ("768", 1.5, 672)] {
        let mut screen = Screen::scaled(made_up(MORE), scale);
        (screen.app.prefs.rows, screen.app.prefs.own) = (8, true);
        screen.open(false);
        screen.app.free = free;
        screen.wait(0.5);
        let save = |screen: &Screen, what: &str| screen.paper.draw(&screen.ctx, screen.size(), scale, GREEN_WALL).save(folder.join(format!("low {name} {what}.png"))).unwrap();
        save(&screen, "closed");
        screen.click(pos2(ROOM + 80.0, ROOM + MARGIN + SWITCH / 2.0));
        for step in 0..4 {
            save(&screen, &format!("opening {step}"));
            screen.wait(0.05);
        }
        screen.wait(0.5);
        save(&screen, "output");
        screen.key_escape();
        screen.wait(0.5);
        screen.right_click(super::tests::at(6, 31.0));
        screen.wait(0.5);
        save(&screen, "own");
    }
}

/// The card that asks about new versions: `MIXER_PICTURES=<folder> cargo test only_the_question -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_the_question() {
    let folder = std::path::PathBuf::from(std::env::var_os("MIXER_PICTURES").expect("MIXER_PICTURES says where they go"));
    std::fs::create_dir_all(&folder).unwrap();
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, GREEN_WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut s = Screen::scaled(made_up(&[("Discord", 64), ("Spotify", 28), ("Chrome", 97)]), 2.0);
    s.app.updates.pretend_new();
    s.open(false);
    save("asks", &s);
    s.app.updates.answer(renew::Answer::Itself);
    let ctx = s.ctx.clone(); s.app.open_settings(&ctx, settings::Section::About); s.wait(0.5);
    save("asks about", &s);
}

/// The big window in a few sizes, and the switch that leads there.
#[test]
#[ignore = "only when pictures are wanted"]
fn desk_pictures() {
    let folder = std::path::PathBuf::from(std::env::var_os("MIXER_PICTURES").expect("MIXER_PICTURES says where they go"));
    let scale = std::env::var("MIXER_SCALE").ok().and_then(|scale| scale.parse().ok()).unwrap_or(2.0);
    const MORE: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Chrome", 90), ("Steam", 80), ("Slack", 40), ("Zoom", 12), ("Starfall", 50)];
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), scale, GREEN_WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let desk = |apps: &[(&str, u8)], size: Vec2| {
        let mut state = made_up(apps);
        for (app, peak) in state.apps.iter_mut().zip([0.5, 0.64, 0.12, 0.0, 0.0, 0.0, 0.3]) {
            app.peak = peak;
        }
        if apps.len() > 4 {
            state.apps[4].muted = true;
            state.apps[1].own = Some("socket".into());
        }
        let mut screen = Screen::scaled(state, scale);
        screen.app.prefs.own = true;
        screen.wide = size;
        screen.app.show_desk(&screen.ctx.clone(), How::Front);
        screen.wait(1.0);
        screen
    };
    std::thread::scope(|threads| {
        threads.spawn(|| {
            let mut screen = Screen::scaled(made_up(&MORE[..3]), scale);
            screen.app.open_settings(&screen.ctx.clone(), settings::Section::General);
            screen.app.opens_as(true);
            screen.wait(1.0);
            save("d0 the switch", &screen);
            let screen = desk(MORE, vec2(897.0, 460.0));
            save("d1 the window", &screen);
        });
        threads.spawn(|| {
            let mut screen = desk(MORE, vec2(897.0, 460.0));
            screen.click_on("Output: ");
            save("d2 outputs", &screen);
            screen.key_escape();
            let place = screen.app.rows[3].key.clone();
            screen.app.open_at = Some(place);
            screen.app.reader.state.lock().unwrap().refused = true;
            screen.wait(0.5);
            save("d3 own output and refused", &screen);
        });
        threads.spawn(|| {
            save("d4 smallest", &desk(MORE, vec2(440.0, 300.0)));
            save("d5 nothing playing", &desk(&[], vec2(560.0, 400.0)));
            save("d6 few in a wide one", &desk(&MORE[..2], vec2(1000.0, 520.0)));
        });
    });
}

/// Pulled to other sizes: `MIXER_PULLED="304x0 480x0"`, which it does by itself too, in points without the shadow, where 0 is as it comes. With a clear background.
#[test]
#[ignore = "only when pictures are wanted"]
fn pulled_pictures() {
    let folder = std::path::PathBuf::from(std::env::var_os("MIXER_PICTURES").expect("MIXER_PICTURES says where they go"));
    let scale = std::env::var("MIXER_SCALE").ok().and_then(|scale| scale.parse().ok()).unwrap_or(2.0);
    const MORE: &[(&str, u8)] = &[("Discord", 64), ("Spotify", 28), ("Steam", 80), ("Chrome", 97), ("Zoom", 12), ("Slack", 40), ("Vlc", 5), ("Starfall", 50)];
    let many = std::env::var("MIXER_MANY").ok().and_then(|many| many.parse().ok()).unwrap_or(MORE.len());
    let mut screen = Screen::scaled(made_up(&MORE[..many]), scale);
    screen.open(false);
    for (at, size) in std::env::var("MIXER_PULLED").unwrap_or_else(|_| "304x0 480x0".into()).split_whitespace().enumerate() {
        let some = |text: &str| text.parse::<f32>().ok().filter(|size| *size > 0.0);
        let (wide, high) = size.split_once('x').unwrap();
        pull::pull_to(some(wide), some(high));
        screen.wait(if at == 0 { 0.5 } else { 0.0 });
        screen.frame(vec![]);
        clear(&screen.paper, &screen.ctx, screen.size(), scale).save(folder.join(format!("p{at:03}.png"))).unwrap();
    }
}

/// On black and on white, and what's between them is how solid it is.
fn clear(paper: &Paper, ctx: &egui::Context, size: Vec2, scale: f32) -> image::RgbaImage {
    let (dark, light) = (paper.draw(ctx, size, scale, Color32::BLACK), paper.draw(ctx, size, scale, Color32::WHITE));
    image::RgbaImage::from_fn(dark.width(), dark.height(), |x, y| {
        let (on, off) = (dark.get_pixel(x, y).0, light.get_pixel(x, y).0);
        let solid = 255 - (off[1] - on[1].min(off[1]));
        let part = |at: usize| if solid == 0 { 0 } else { (u32::from(on[at]) * 255 / u32::from(solid)).min(255) as u8 };
        image::Rgba([part(0), part(1), part(2), solid])
    })
}
