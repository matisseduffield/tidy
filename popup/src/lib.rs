//! What the small taskbar apps share. Taken from Stash and cut down to what a popup without secrets needs.

#[cfg(windows)]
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
pub mod pull;
#[cfg(windows)]
mod clip;
#[cfg(windows)]
pub mod d3d;
#[cfg(windows)]
pub mod run;
#[cfg(windows)]
pub mod store;
#[cfg(not(windows))]
#[path = "nowhere_store.rs"]
pub mod store;
#[cfg(not(windows))]
#[path = "nowhere.rs"]
pub mod run;
#[cfg(not(windows))]
#[path = "elsewhere.rs"]
pub mod platform;
#[cfg(windows)]
mod shade;
#[cfg(windows)]
mod taskbar;
#[cfg(windows)]
mod watch;
