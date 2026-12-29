//! Stands in for `platform` where there's no Windows, so that the tests can run there. Nothing in here does anything.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event { Opened { menu: bool }, Shown, Closed, Keys, Beside, Middle, Locked, Due }

#[derive(Clone)]
pub struct Picture { pub size: usize, pub dots: Vec<u8> }

#[derive(Clone, Copy)]
pub struct Window;

impl Window {
    pub fn of(_: &eframe::CreationContext<'_>) -> Self { Self }
    pub fn hide(self) {}
    pub fn hide_once_drawn(self) {}
    pub fn spread(self) {}
    pub fn gather(self) {}
    pub fn centre(self, _: (i32, i32)) {}
    pub fn room(self) -> Option<(i32, i32)> { None }
    pub fn place(self, _: Option<(i32, i32)>) {}
}

pub fn call_it(_: &'static str) {}
pub fn data_folder() -> PathBuf { std::env::temp_dir().join("tidy-elsewhere") }
pub fn wake_in(_: u32) {}
pub fn watch() {}
pub fn has_focus() {}
pub fn alert(_: &str) {}
pub fn anchor() -> Option<(i32, i32)> { None }
pub fn set_anchor(_: Option<(i32, i32)>) {}
pub fn first_instance(_: bool) -> bool { true }
pub fn quit_other() {}
pub fn icon_size() -> usize { 32 }
pub fn set_icon(_: Picture, _: String) {}
pub fn check_icon() {}
pub fn listen_for(_: Option<(u32, u32)>) {}
pub fn keys_taken() -> bool { false }
pub fn notify(_: Picture, _: String, _: String) {}
pub fn wants_calm() -> bool { false }
pub fn start_shell(_: Window, _: impl Fn(Event) + Send + Sync + 'static) {}
pub fn leave() -> ! {
    crate::ending::last_words();
    std::process::exit(0)
}
pub fn starts_with_windows() -> bool { false }
pub fn set_starts_with_windows(_: bool) -> Result<(), String> { Ok(()) }
pub fn left_menu() {}
pub fn follow_move() {}
pub fn is_open() -> bool { false }
pub fn set_dot(_: bool) {}
pub fn step_aside() {}
pub fn come_back(_: bool) {}
pub fn is_aside() -> bool { false }
