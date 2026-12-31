//! Stands in for `store` where there's no Windows, and so no Store.

pub fn from_store() -> bool { false }
pub fn came_along() -> bool { false }
