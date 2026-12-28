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

/// Every game a library has a list for, and None for a list that can't be read. None at all if nobody knows which lists there are.
fn listed(library: &Path) -> Option<Vec<Option<Game>>> {
    let mut games = vec![];
    for file in fs::read_dir(library.join("steamapps")).ok()? {
        let file = file.ok()?;
        let name = file.file_name().to_string_lossy().to_lowercase();
        if name.starts_with("appmanifest_") && name.ends_with(".acf") { games.push(game(&file.path())) }
    }
    Some(games)
}

fn game(list: &Path) -> Option<Game> {
    let text = fs::read_to_string(list).ok()?;
    let pairs = vdf::read(&text)?;
    let value = |name| vdf::value(&text, &pairs, &["AppState", name]);
    Some(Game {
        app: value("appid")?.parse().ok()?,
        name: value("name")?,
        folder: list.parent()?.join("common").join(value("installdir").filter(|folder| !folder.trim().is_empty())?),
        last: value("LastPlayed").and_then(|at| at.parse().ok()).filter(|at| *at > 86_400).unwrap_or(0),
    })
}

/// One broken list takes away nothing from the others.
pub fn games(library: &Path) -> Vec<Game> {
    listed(library).unwrap_or_default().into_iter().flatten().collect()
}

pub fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().replace('/', "\\").to_lowercase() == b.to_string_lossy().replace('/', "\\").to_lowercase()
}

/// Whether a game's folder is this one or somewhere in it, the way Windows sees it.
fn holds(folder: &Path, game: &Path) -> bool {
    let parts = |path: &Path| -> Vec<String> {
        path.to_string_lossy().to_lowercase().split(['/', '\\']).map(|part| part.trim_end_matches(['.', ' ']).to_owned()).filter(|part| !part.is_empty()).collect()
    };
    parts(game).starts_with(&parts(folder))
}

/// Folders of games that Steam doesn't have any more.
pub fn leftovers(library: &Path) -> Vec<PathBuf> {
    // What games share, and how someone set up their controllers. These have no list.
    const STEAMS: [&str; 2] = ["steamworks shared", "steam controller configs"];
    // With a list that can't be read, nobody knows what's missing. A library without any games may just as well be one Steam lost track of.
    let Some(games) = listed(library).and_then(|all| all.into_iter().collect::<Option<Vec<Game>>>()).filter(|games| !games.is_empty()) else { return vec![] };
    let folders = fs::read_dir(library.join("steamapps").join("common")).into_iter().flatten().flatten();
    folders
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter(|entry| !STEAMS.contains(&entry.file_name().to_string_lossy().to_lowercase().as_str()))
        .map(|entry| entry.path())
        .filter(|path| !games.iter().any(|game| holds(path, &game.folder)))
        .collect()
}

/// A game's pictures, best first. The wide one usually has no title in it and can be cut to any shape. Newer ones are a folder deeper.
pub fn banners(steam: &Path, app: u32) -> Vec<PathBuf> {
    let cache = steam.join("appcache").join("librarycache").join(app.to_string());
    let deeper = fs::read_dir(&cache).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.is_dir());
    let folders: Vec<PathBuf> = [cache.clone()].into_iter().chain(deeper).collect();
    let names: &[&str] = if TITLED.contains(&app) { &["library_header.jpg", "header.jpg"] } else { &["library_hero.jpg", "library_header.jpg", "header.jpg"] };
    names.iter().flat_map(|name| folders.iter().map(move |at| at.join(name))).filter(|path| path.is_file()).collect()
}

/// Where to look in the wide picture of a few games, as a share of its width. By itself the app would cut whoever's in them.
pub fn middle(app: u32) -> Option<f32> {
    Some(match app {
        // Counter-Strike 2
        730 => 0.68,
        // Hell Let Loose: Vietnam, Z1 Battle Royale, Phasmophobia
        3_079_210 | 433_850 | 739_630 => 0.50,
        // Call of Duty: Black Ops II
        202_970 => 0.20,
        // WARDOGS
        1_867_240 => 0.35,
        _ => return None,
    })
}

/// These have their title in the wide one after all: City Car Driving.
const TITLED: [u32; 1] = [493490];
