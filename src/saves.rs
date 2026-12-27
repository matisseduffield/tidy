//! Where games put what someone reached in them. There's no list of that anywhere, so it's looked for in the usual places by the name
//! of the game. This only reads.

use crate::{backup::{self, Offer}, find::fold, steam::Game};
use std::{fs, path::{Path, PathBuf}};

/// The usual places, as far as this PC has them.
#[derive(Clone, Debug, Default)]
pub struct Places {
    pub documents: Option<PathBuf>,
    pub saved_games: Option<PathBuf>,
    pub roaming: Option<PathBuf>,
    pub local: Option<PathBuf>,
    pub local_low: Option<PathBuf>,
    pub steam: Option<PathBuf>,
}

/// More than this is never only saves.
const MOST: u64 = 4 << 30;

fn folders(of: &Path) -> Vec<(String, PathBuf)> {
    fs::read_dir(of).into_iter().flatten().flatten().filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path())).collect()
}

fn letters(name: &str) -> String { fold(name).chars().filter(|c| c.is_alphanumeric()).collect() }

/// `Orbiter`, `Orbiter2` and `Orbiter: Deluxe Edition` may be the same game's, `Orb` isn't.
fn alike(folder: &str, game: &str) -> bool {
    let (folder, game) = (letters(folder), letters(game));
    // A number at the end is another game in the series.
    let differs = |long: &str, short: &str| long[short.len()..].starts_with(|c: char| c.is_ascii_digit()) || long[short.len()..].chars().last().is_some_and(|c| c.is_ascii_digit());
    if folder == game { return !folder.is_empty() }
    let (long, short) = if folder.len() > game.len() { (&folder, &game) } else { (&game, &folder) };
    short.chars().count() >= 6 && long.starts_with(short.as_str()) && !differs(long, short)
}

/// The folder with saves in a game's own folder, if it's called that.
fn inner(folder: &Path) -> Option<PathBuf> {
    let named = |of: &Path| folders(of).into_iter().find(|(name, _)| ["saves", "save", "savegames", "savedgames", "savegame", "savedata"].contains(&letters(name).as_str())).map(|(_, path)| path);
    named(folder).or_else(|| folders(folder).into_iter().find(|(name, _)| name.eq_ignore_ascii_case("Saved")).and_then(|(_, path)| named(&path)))
}

pub fn find(places: &Places, games: &[Game]) -> Vec<Offer> {
    let own = |folder: &Option<PathBuf>, below: &str| folder.as_ref().map(|at| folders(&at.join(below))).unwrap_or_default();
    let documents = own(&places.documents, "My Games");
    let saved = own(&places.saved_games, "");
    // These two hold everything that any app keeps, so there only a folder with saves in it counts.
    let mut data = own(&places.local, "");
    data.extend(own(&places.roaming, ""));
    // Here it's by who made the game first.
    let low: Vec<(String, PathBuf)> = own(&places.local_low, "").into_iter().flat_map(|(_, maker)| folders(&maker)).collect();
    let people = own(&places.steam, "userdata");
    let mut taken: Vec<PathBuf> = vec![];
    let mut all = vec![];
    let mut games: Vec<&Game> = games.iter().collect();
    games.sort_by_key(|game| std::cmp::Reverse(game.last));
    for game in games {
        let mut from: Vec<PathBuf> = people.iter().map(|(_, person)| person.join(game.app.to_string()).join("remote")).filter(|path| path.is_dir()).collect();
        from.extend(documents.iter().chain(&saved).chain(&low).filter(|(name, _)| alike(name, &game.name)).map(|(_, path)| path.clone()));
        from.extend(data.iter().filter(|(name, _)| alike(name, &game.name)).filter_map(|(_, path)| inner(path)));
        from.extend(inner(&game.folder));
        from.retain(|path| !taken.contains(path) && (1..=MOST).contains(&backup::size(path)));
        if from.is_empty() { continue }
        taken.extend(from.iter().cloned());
        let size = from.iter().map(|path| backup::size(path)).sum();
        all.push(Offer { name: game.name.clone(), app: Some(game.app), game: true, from, size });
    }
    let mut others: Vec<_> = documents.into_iter().chain(saved).chain(places.roaming.iter().map(|at| ("Minecraft".to_owned(), at.join(".minecraft").join("saves")))).collect();
    others.sort_by_key(|(name, _)| fold(name));
    for (name, path) in others {
        if taken.contains(&path) { continue }
        let size = backup::size(&path);
        if (1..=MOST).contains(&size) { all.push(Offer { name, app: None, game: true, from: vec![path], size }) }
    }
    all
}
