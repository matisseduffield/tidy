//! Everything about drives and startup that can be tested without a window. Looking never changes anything: what changes something
//! goes through `machine::Machine`, and only after a yes.

pub mod crop;
pub mod apart;
pub mod apps;
pub mod backup;
pub mod clean;
pub mod disk;
pub mod find;
pub mod icons;
pub mod kinds;
pub mod grew;
pub mod listing;
pub mod machine;
pub mod map;
pub mod nest;
pub mod prefs;
pub mod saves;
pub mod scan;
pub mod sift;
pub mod startup;
pub mod steam;
pub mod thrown;
pub mod tiles;
pub mod twins;
pub mod vdf;
#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod win;

pub const NAME: &str = "Tidy";
