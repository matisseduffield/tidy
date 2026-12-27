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
    tiles.truncate(6);
    tiles.retain(|tile| tile.size * 25 >= all);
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

/// What of this kind is in a folder. Goes on down while there's only one thing to see, and says where it ended up.
pub fn inside(drive: &Drive, kind: Kind, mut at: usize) -> (usize, Vec<Tile>) {
    loop {
        let folder = &drive.folders[at];
        let all = folder.sizes[kind as usize];
        let below = folder.inside.iter().map(|&i| Tile { name: drive.folders[i].name.clone(), size: drive.folders[i].sizes[kind as usize], kind, what: What::Folder(i) });
        let files = folder.big_files.iter().map(|(name, size)| Tile { name: name.clone(), size: *size, kind, what: What::File(at) });
        let place = kinds::of_folder(&drive.parts(at));
        let files = files.filter(|tile| place.unwrap_or_else(|| kinds::of_file(&tile.name)) == kind);
        let mut tiles: Vec<Tile> = below.chain(files).filter(|tile| tile.size > 0).collect();
        tiles.sort_by_key(|tile| std::cmp::Reverse(tile.size));
        if let [Tile { what: What::Folder(only), size, .. }, rest @ ..] = &tiles[..]
            && rest.is_empty() && all.saturating_sub(*size) * 50 < all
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

/// Whether something can go to the Recycle Bin from here: a person's own things, and never what Windows or an app needs. `parts` are
/// the names below the drive.
pub fn may_remove(parts: &[String]) -> bool {
    let low: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    let Some(first) = low.first() else { return false };
    if low.iter().any(|p| p.starts_with(['.', '$']) || p == "steamapps") || kinds::of_folder(parts).is_some() { return false }
    match first.as_str() {
        "users" => low.len() >= 4 && !low[2].starts_with("appdata") && !(low.len() == 4 && low[2].starts_with("onedrive")
            && matches!(low[3].as_str(), "documents" | "desktop" | "pictures" | "videos" | "music")),
        "perflogs" | "boot" | "efi" | "msocache" | "intel" | "amd" | "config.msi" | "documents and settings" => false,
        // A file of one's own may be right on the drive, but a whole folder there is more than anyone means to remove.
        _ if low.len() == 1 => !matches!(kinds::of_file(first), Kind::Windows | Kind::Other),
        _ => true,
    }
}
