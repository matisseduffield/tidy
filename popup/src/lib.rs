//! What the small taskbar apps share. Taken from Stash and cut down to what a popup without secrets needs.

#[cfg(windows)]
pub mod careful;
#[cfg(target_os = "linux")]
#[path = "linux/careful.rs"]
pub mod careful;
pub mod ending;
pub mod links;
pub mod look;
pub mod menu;
pub mod motion;
pub mod notice;
pub mod paint;
pub mod sound;
#[cfg(windows)]
pub mod platform;
#[cfg(target_os = "linux")]
#[path = "linux/platform.rs"]
pub mod platform;
pub mod pull;
#[cfg(windows)]
mod clip;
#[cfg(target_os = "linux")]
#[path = "linux/clip.rs"]
mod clip;
#[cfg(windows)]
pub mod d3d;
#[cfg(windows)]
pub mod run;
#[cfg(target_os = "linux")]
#[path = "linux/run.rs"]
pub mod run;
#[cfg(windows)]
pub mod store;
#[cfg(target_os = "linux")]
#[path = "linux/store.rs"]
pub mod store;
#[cfg(windows)]
mod shade;
#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
mod watch;
#[cfg(target_os = "linux")]
#[path = "linux/desk.rs"]
mod desk;
#[cfg(target_os = "linux")]
#[path = "linux/screen.rs"]
mod screen;
#[cfg(target_os = "linux")]
use screen as taskbar;
#[cfg(target_os = "linux")]
#[path = "linux/around.rs"]
pub mod around;
#[cfg(target_os = "linux")]
#[path = "linux/pulse.rs"]
pub mod pulse;
#[cfg(target_os = "linux")]
#[path = "linux/letters.rs"]
pub mod letters;
#[cfg(target_os = "linux")]
#[path = "linux/hear.rs"]
pub mod hear;
#[cfg(target_os = "linux")]
#[path = "linux/guard.rs"]
pub mod guard;

/// What something is called here: first how Windows calls it, then how Linux does. Tests always see the first.
#[cfg(windows)]
pub fn here<T>(windows: T, _: T) -> T { windows }
#[cfg(target_os = "linux")]
pub fn here<T>(windows: T, linux: T) -> T { if desk::is_real() { linux } else { windows } }
