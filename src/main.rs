#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;

use eframe::egui;
use popup::{look, platform};
use tidy::NAME;

fn main() {
    platform::call_it(tidy::machine::known_as());
    if std::env::args().any(|arg| arg == "--quit") {
        platform::quit_other();
        return;
    }
    let quietly = std::env::args().any(|arg| arg == "--minimized") || popup::store::came_along();
    if !platform::first_instance(quietly) {
        return;
    }
    platform::follow_move();
    let look = egui::ViewportBuilder::default()
        .with_title(NAME)
        .with_app_id(NAME.to_lowercase())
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
        .with_inner_size([look::WIDTH + 2.0 * look::ROOM, 292.0]);
    // What was copied elsewhere can be pasted into Find.
    popup::run::share_clipboard();
    if let Err(why) = popup::run::window_of(look, move |cc| Box::new(app::App::new(cc, quietly))) {
        platform::alert(&format!("{NAME} couldn't open its window. Updating or reinstalling the graphics driver usually fixes this.\n\n{why}"));
    }
    platform::leave()
}
