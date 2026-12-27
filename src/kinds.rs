//! What a file counts as. Where it is comes first, then its ending: a video inside a game is part of the game.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Games, Videos, Apps, Windows, Photos, Other }

pub const ALL: [Kind; 6] = [Kind::Games, Kind::Videos, Kind::Apps, Kind::Windows, Kind::Photos, Kind::Other];

impl Kind {
    pub fn name(self) -> &'static str {
        ["Games", "Videos", "Apps", "Windows", "Photos", "Other"][self as usize]
    }
}

/// What everything in this folder is, if its place says so. `parts` are the folder names below the drive's root.
pub fn of_folder(parts: &[String]) -> Option<Kind> {
    let low: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    if is_game(&low) {
        return Some(Kind::Games);
    }
    match low.first()?.as_str() {
        "windows" | "windows.old" | "$windows.~bt" | "recovery" | "system volume information" => Some(Kind::Windows),
        "program files" | "program files (x86)" | "programdata" => Some(Kind::Apps),
        "users" if low.get(2).is_some_and(|p| p == "appdata") => Some(Kind::Apps),
        _ => None,
    }
}

/// One game's own folder: the name is the last part.
pub fn is_one_game(parts: &[String]) -> bool {
    let low: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    is_game(&low) && !is_game(&low[..low.len() - 1])
}

fn is_game(low: &[String]) -> bool {
    let after = |at: usize| low.len() > at + 1;
    low.iter().enumerate().any(|(at, part)| match part.as_str() {
        "common" => at > 0 && low[at - 1] == "steamapps" && after(at),
        "epic games" => after(at) && !matches!(low[at + 1].as_str(), "launcher" | "directxredist"),
        "xboxgames" | "gog games" => after(at),
        _ => false,
    })
}

pub fn of_file(name: &str) -> Kind {
    let ending = name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mts" => Kind::Videos,
        "jpg" | "jpeg" | "png" | "heic" | "webp" | "gif" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "tif" | "tiff" | "psd" => Kind::Photos,
        "sys" if matches!(name.to_lowercase().as_str(), "pagefile.sys" | "hiberfil.sys" | "swapfile.sys") => Kind::Windows,
        _ => Kind::Other,
    }
}

pub fn size(bytes: u64) -> String {
    const GB: f64 = 1_073_741_824.0;
    let gb = bytes as f64 / GB;
    match gb {
        g if g >= 1000.0 => format!("{:.2} TB", g / 1024.0),
        g if g >= 99.95 => format!("{g:.0} GB"),
        g if g >= 0.95 => format!("{} GB", format!("{g:.1}").trim_end_matches(".0")),
        _ => format!("{:.0} MB", bytes as f64 / 1_048_576.0),
    }
}
