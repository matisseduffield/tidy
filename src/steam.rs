//! What Steam has on this PC. This only reads.

use crate::vdf;
use std::{fs, path::{Path, PathBuf}};

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub app: u32,
    pub name: String,
    pub folder: PathBuf,
    /// When it was last played, in seconds. 0 if never.
    pub last: u64,
}

/// Every folder Steam puts games in.
pub fn libraries(steam: &Path) -> Vec<PathBuf> {
    let mut all = vec![steam.to_path_buf()];
    if let Ok(text) = fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
        let pairs = vdf::read(&text).unwrap_or_default();
        for pair in vdf::block(&pairs, &["libraryfolders"]) {
            if let vdf::Item::Block(inside, _) = &pair.item
                && let Some(path) = vdf::value(&text, inside, &["path"]).map(PathBuf::from)
                && !all.iter().any(|known| known.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
            {
                all.push(path);
            }
        }
    }
    all
}

/// None if one of its lists can't be read: then nobody knows what's missing from it.
fn listed(library: &Path) -> Option<Vec<Game>> {
    let apps = library.join("steamapps");
    let mut games = vec![];
    for file in fs::read_dir(&apps).ok()? {
        let file = file.ok()?;
        let name = file.file_name().to_string_lossy().to_lowercase();
        if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) { continue }
        let text = fs::read_to_string(file.path()).ok()?;
        let pairs = vdf::read(&text)?;
        let value = |name| vdf::value(&text, &pairs, &["AppState", name]);
        games.push(Game {
            app: value("appid")?.parse().ok()?,
            name: value("name")?,
            folder: apps.join("common").join(value("installdir")?),
            last: value("LastPlayed").and_then(|at| at.parse().ok()).filter(|at| *at > 86_400).unwrap_or(0),
        });
    }
    Some(games)
}

pub fn games(library: &Path) -> Vec<Game> {
    listed(library).unwrap_or_default()
}

pub fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().replace('/', "\\").to_lowercase() == b.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Folders of games that Steam doesn't have any more.
pub fn leftovers(library: &Path) -> Vec<PathBuf> {
    // A library without any games may just as well be one Steam lost track of.
    let Some(games) = listed(library).filter(|games| !games.is_empty()) else { return vec![] };
    let folders = fs::read_dir(library.join("steamapps").join("common")).into_iter().flatten().flatten();
    folders
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| !path.ends_with("Steamworks Shared") && !games.iter().any(|game| same(&game.folder, path)))
        .collect()
}

/// A game's wide picture. Newer ones are a folder deeper.
pub fn banner(steam: &Path, app: u32) -> Option<PathBuf> {
    let cache = steam.join("appcache").join("librarycache").join(app.to_string());
    let deeper = fs::read_dir(&cache).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir());
    let folders: Vec<PathBuf> = [cache.clone()].into_iter().chain(deeper).collect();
    ["library_header.jpg", "header.jpg", "library_hero.jpg"].iter().find_map(|name| folders.iter().map(|at| at.join(name)).find(|path| path.is_file()))
}
