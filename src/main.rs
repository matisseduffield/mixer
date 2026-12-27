#![windows_subsystem = "windows"]

mod app;
mod icons;
mod keys;
mod reader;

use mixer::NAME;
use eframe::egui;
use popup::platform;

/// What Windows knows it by. A made-up one is somebody else, so it can run beside the real one and never touches its files.
const SELF: &str = if cfg!(feature = "pretend") { "MixerFilm" } else { NAME };

fn main() -> eframe::Result {
    #[cfg(feature = "pretend")]
    if std::env::var_os("MIXERFILM_DIR").is_none()
        && let Some(folder) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("data")))
    {
        // There's only this one thread yet.
        unsafe { std::env::set_var("MIXERFILM_DIR", folder) };
    }
    platform::call_it(SELF);
    if std::env::args().any(|arg| arg == "--quit") {
        platform::quit_other();
        return Ok(());
    }
    let quietly = std::env::args().any(|arg| arg == "--minimized");
    if !platform::first_instance(quietly) {
        return Ok(());
    }
    platform::follow_move();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(SELF)
            .with_app_id(SELF.to_lowercase())
            .with_icon(icon)
            .with_decorations(false)
            .with_has_shadow(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top()
            // Starting with Windows shouldn't take the focus from anything.
            .with_active(!quietly)
            // Off to the side until it knows where it belongs.
            .with_position([-10_000.0, -10_000.0])
            .with_inner_size(app::window_size(app::Page::Main, 3)),
        ..Default::default()
    };
    let result = eframe::run_native(SELF, options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, quietly)))));
    if let Err(why) = &result {
        platform::alert(&format!("{NAME} couldn't open its window. Updating or reinstalling the graphics driver usually fixes this.\n\n{why}"));
    }
    platform::leave()
}
