//! On Linux whoever brought the app here brings new versions of it too, as the Store does on Windows, so the same switches aren't there.

pub fn from_store() -> bool { crate::desk::is_real() }
pub fn came_along() -> bool { false }
pub fn keep_folder(_: &std::path::Path) {}
