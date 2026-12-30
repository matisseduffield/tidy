//! Stands in for `run` where there's no Windows, so that everything can be built there. There's no window.

pub fn window_of(_: eframe::egui::ViewportBuilder, _: impl FnOnce(&eframe::CreationContext<'_>) -> Box<dyn eframe::App> + 'static) -> Result<(), String> {
    Err("Only on Windows".into())
}

pub fn soon() {}

pub fn share_clipboard() {}
