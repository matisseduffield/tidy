//! On Linux an app that came as our own package or was unpacked somewhere gets its new versions like on Windows. Whoever brought it in any
//! other way brings new versions too, as the Store does on Windows, and then the same switches aren't there.

pub fn from_store() -> bool {
    static ANSWER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    crate::desk::is_real() && *ANSWER.get_or_init(|| crate::desk::own_program().is_none_or(|own| renew::brought(crate::desk::name(), own) == renew::Brought::Theirs))
}
pub fn came_along() -> bool { false }
pub fn keep_folder(_: &std::path::Path) {}
