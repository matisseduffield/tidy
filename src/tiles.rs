//! What the map shows: a drive, or what's inside one part of it.

use crate::{kinds::{self, Kind}, scan::Drive};

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Everything of this kind.
    Kind,
    /// One of the drive's games, by its folder.
    Game(usize),
    Folder(usize),
    /// A big file in this folder.
    File(usize),
    /// Everything that's too small for a tile.
    Rest,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile { pub name: String, pub size: u64, pub kind: Kind, pub what: What }

const MOST: usize = 12;

/// The whole drive: its biggest games by themselves, and everything else by kind.
pub fn whole(drive: &Drive, games: &[(usize, String)]) -> Vec<Tile> {
    let all = drive.folders[0].total().max(1);
    let mut tiles: Vec<Tile> = games.iter().map(|(at, name)| Tile { name: name.clone(), size: drive.folders[*at].total(), kind: Kind::Games, what: What::Game(*at) }).collect();
    tiles.sort_by_key(|tile| std::cmp::Reverse(tile.size));
    tiles.truncate(8);
    tiles.retain(|tile| tile.size * 40 >= all);
    let shown: u64 = tiles.iter().map(|tile| tile.size).sum();
    for kind in kinds::ALL {
        let mut size = drive.folders[0].sizes[kind as usize];
        let mut name = kind.name();
        if kind == Kind::Games && shown > 0 { (size, name) = (size.saturating_sub(shown), "More games") }
        if size >= 100 << 20 { tiles.push(Tile { name: name.into(), size, kind, what: What::Kind }) }
    }
    tiles.sort_by_key(|tile| std::cmp::Reverse(tile.size));
    tiles
}

/// All games that didn't get a tile of their own on the map, by their names and wherever they are. None if none are known.
pub fn more_games(drive: &Drive, games: &[(usize, String)]) -> Vec<Tile> {
    const MANY: usize = 24;
    let shown: Vec<usize> = whole(drive, games).iter().filter_map(|tile| if let What::Game(at) = tile.what { Some(at) } else { None }).collect();
    let mut tiles: Vec<Tile> = games.iter().filter(|(at, _)| !shown.contains(at)).map(|(at, name)| Tile { name: name.clone(), size: drive.folders[*at].total(), kind: Kind::Games, what: What::Game(*at) }).collect();
    let all = drive.folders[0].sizes[Kind::Games as usize].saturating_sub(shown.iter().map(|&at| drive.folders[at].sizes[Kind::Games as usize]).sum());
    tiles.sort_by_key(|tile| std::cmp::Reverse(tile.size));
    tiles.truncate(MANY);
    tiles.retain(|tile| tile.size > 0 && tile.size * 100 >= all);
    if tiles.is_empty() { return tiles }
    let rest = all.saturating_sub(tiles.iter().map(|tile| tile.size).sum());
    if rest * 100 >= all && rest > 0 { tiles.push(Tile { name: "Smaller things".into(), size: rest, kind: Kind::Games, what: What::Rest }) }
    tiles
}

/// What of this kind is in a folder. Goes on down while there's only one thing to see, and says where it ended up.
pub fn inside(drive: &Drive, kind: Kind, mut at: usize) -> (usize, Vec<Tile>) {
    loop {
        let folder = &drive.folders[at];
        let all = folder.sizes[kind as usize];
        let below = folder.inside.iter().map(|&i| Tile { name: drive.folders[i].name.clone(), size: drive.folders[i].sizes[kind as usize], kind, what: What::Folder(i) });
        // Anything smaller wouldn't get a tile.
        let files = folder.files.iter().take_while(|file| file.size * 100 >= all).map(|file| Tile { name: file.name.clone(), size: file.size, kind, what: What::File(at) });
        let place = kinds::of_folder(&drive.parts(at));
        let files = files.filter(|tile| place.unwrap_or_else(|| kinds::of_file(&tile.name)) == kind);
        let mut tiles: Vec<Tile> = below.chain(files).filter(|tile| tile.size > 0).collect();
        tiles.sort_by_key(|tile| std::cmp::Reverse(tile.size));
        // A few bytes beside it don't make it worth a page of its own.
        if let Some(Tile { what: What::Folder(only), size, .. }) = tiles.first()
            && all.saturating_sub(*size) * 50 < all
        {
            at = *only;
            continue;
        }
        tiles.truncate(MOST);
        tiles.retain(|tile| tile.size * 100 >= all);
        let rest = all.saturating_sub(tiles.iter().map(|tile| tile.size).sum());
        if rest * 100 >= all && rest > 0 { tiles.push(Tile { name: "Smaller things".into(), size: rest, kind, what: What::Rest }) }
        return (at, tiles);
    }
}

/// Where most of this kind is: the outermost folders that hold hardly anything else, and how much is left beside those.
pub fn places(drive: &Drive, kind: Kind) -> (Vec<usize>, u64) {
    const SMALL: u64 = 10 << 20;
    let all = drive.folders[0].sizes[kind as usize];
    let mut found = if kind == Kind::Games { drive.games() } else { vec![] };
    let mut left = if kind == Kind::Games { vec![] } else { drive.folders[0].inside.clone() };
    while let Some(at) = left.pop() {
        let folder = &drive.folders[at];
        let size = folder.sizes[kind as usize];
        if size < SMALL { continue }
        let parts = drive.parts(at);
        // Someone's whole folder says nothing, however much there is of one kind.
        let vague = parts[0].eq_ignore_ascii_case("users") && parts.len() < 3;
        if !vague && size * 10 >= folder.total() * 9 { found.push(at) } else { left.extend(&folder.inside) }
    }
    found.sort_by_key(|&at| std::cmp::Reverse(drive.folders[at].total()));
    let shown: u64 = found.iter().map(|&at| drive.folders[at].sizes[kind as usize]).sum();
    (found, all.saturating_sub(shown))
}

/// Whether something can go to the Recycle Bin from here: a person's own things, and never what Windows or an app needs. `parts` are
/// the names below the drive.
pub fn may_remove(parts: &[String]) -> bool {
    let low: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    let Some(first) = low.first() else { return false };
    // Backup looks after its own copies, wherever the place for them is.
    if low.iter().any(|p| p.starts_with(['.', '$']) || p == "steamapps" || p.eq_ignore_ascii_case(crate::backup::PLACE)) || kinds::of_folder(parts).is_some() { return false }
    match first.as_str() {
        "users" => low.len() >= 4 && !low[2].starts_with("appdata") && !(low.len() == 4 && low[2].starts_with("onedrive")
            && matches!(low[3].as_str(), "documents" | "desktop" | "pictures" | "videos" | "music")),
        "perflogs" | "boot" | "efi" | "msocache" | "intel" | "amd" | "config.msi" | "documents and settings" => false,
        // A file of one's own may be right on the drive, but a whole folder there is more than anyone means to remove.
        _ if low.len() == 1 => !matches!(kinds::of_file(first), Kind::Windows | Kind::Other),
        _ => true,
    }
}
