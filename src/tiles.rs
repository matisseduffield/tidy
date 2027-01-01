//! What the map of a whole drive shows, and where things of one kind are.

use crate::{kinds::{self, Kind}, scan::Drive};

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Everything of this kind.
    Kind,
    /// One of the drive's games, by its folder.
    Game(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile { pub name: String, pub size: u64, pub kind: Kind, pub what: What }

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

/// Where most of this kind is: the outermost folders that hold hardly anything else, the big files in between (by their folder, and which
/// one there), and how much is left beside those.
pub fn places(drive: &Drive, kind: Kind) -> (Vec<usize>, Vec<(usize, usize)>, u64) {
    const SMALL: u64 = 10 << 20;
    let all = drive.folders[0].sizes[kind as usize];
    let mut found = if kind == Kind::Games { drive.games() } else { vec![] };
    let mut files = vec![];
    let mut single = |at: usize, place: Option<Kind>| {
        let big = drive.folders[at].files.iter().enumerate().take_while(|(_, file)| file.size >= SMALL);
        files.extend(big.filter(|(_, file)| place.unwrap_or_else(|| kinds::of_file(&file.name)) == kind).map(|(nth, _)| (at, nth)));
    };
    let mut left = if kind == Kind::Games { vec![] } else { single(0, None); drive.folders[0].inside.clone() };
    while let Some(at) = left.pop() {
        let folder = &drive.folders[at];
        let size = folder.sizes[kind as usize];
        if size < SMALL { continue }
        let parts = drive.parts(at);
        // Someone's whole folder says nothing, however much there is of one kind.
        let vague = parts[0].eq_ignore_ascii_case("users") && parts.len() < 3;
        if !vague && size * 10 >= folder.total() * 9 { found.push(at) } else { single(at, kinds::of_folder(&parts)); left.extend(&folder.inside) }
    }
    found.sort_by_key(|&at| std::cmp::Reverse(drive.folders[at].total()));
    let shown: u64 = found.iter().map(|&at| drive.folders[at].sizes[kind as usize]).sum();
    let beside: u64 = files.iter().map(|&(at, nth)| drive.folders[at].files[nth].size).sum();
    (found, files, all.saturating_sub(shown + beside))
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
