//! What a file counts as. Where it is comes first, then its ending: a video inside a game is part of the game.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Games, Videos, Apps, Windows, Photos, Other }

pub const ALL: [Kind; 6] = [Kind::Games, Kind::Videos, Kind::Apps, Kind::Windows, Kind::Photos, Kind::Other];

impl Kind {
    pub fn name(self) -> &'static str {
        ["Games", "Videos", "Apps", popup::here("Windows", "System"), "Photos", "Other"][self as usize]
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
        first if of_linux(first).is_some() => of_linux(first),
        "home" if is_kept_by_apps(low.get(2).map_or("", String::as_str)) => Some(Kind::Apps),
        "users" if low.get(2).is_some_and(|p| p == "appdata") => Some(Kind::Apps),
        _ => None,
    }
}

/// The folders right on the drive that belong to Linux itself, and the one that's for apps.
fn of_linux(first: &str) -> Option<Kind> {
    if !cfg!(target_os = "linux") { return None }
    match first {
        "usr" | "bin" | "sbin" | "lib" | "lib32" | "lib64" | "etc" | "var" | "boot" | "root" | "srv" | "tmp" | "lost+found" => Some(Kind::Windows),
        "opt" | "snap" | "nix" => Some(Kind::Apps),
        _ => None,
    }
}

/// In someone's own folder: what apps keep there and nobody sees.
fn is_kept_by_apps(name: &str) -> bool { cfg!(target_os = "linux") && matches!(name, ".cache" | ".config" | ".local" | ".var" | ".mozilla" | ".cargo" | ".rustup" | ".npm" | "snap") }

/// The same as `of_folder`, worked out while going down: what a folder is only depends on what's above it and its own name. Going through
/// a drive asks this for every folder there is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place { kind: Option<Kind>, deep: u8, users: bool, before: Before }

/// Which of the folders that games are in this one is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Before { #[default] Nothing, Steamapps, Common, Epic, Games }

impl Place {
    pub fn kind(self) -> Option<Kind> { self.kind }

    /// The folder with this name in it.
    pub fn below(self, name: &str) -> Self {
        with_low(name, |low| {
            let game = self.kind == Some(Kind::Games) || match self.before {
                Before::Common | Before::Games => true,
                Before::Epic => !matches!(low, "launcher" | "directxredist"),
                Before::Nothing | Before::Steamapps => false,
            };
            let kind = match self.deep {
                _ if game => Some(Kind::Games),
                0 => match low {
                    "windows" | "windows.old" | "$windows.~bt" | "recovery" | "system volume information" => Some(Kind::Windows),
                    "program files" | "program files (x86)" | "programdata" => Some(Kind::Apps),
                    first => of_linux(first),
                },
                2 if self.users && (low == "appdata" || is_kept_by_apps(low)) => Some(Kind::Apps),
                _ => self.kind,
            };
            let before = match low {
                "common" if self.before == Before::Steamapps => Before::Common,
                "steamapps" => Before::Steamapps,
                "epic games" => Before::Epic,
                "xboxgames" | "gog games" => Before::Games,
                _ => Before::Nothing,
            };
            Self { kind, deep: self.deep.saturating_add(1), users: if self.deep == 0 { low == "users" || cfg!(target_os = "linux") && low == "home" } else { self.users }, before }
        })
    }
}

/// Gives a name in small letters to `use_it`. Nearly all of them are short and plain, and those need no memory of their own.
fn with_low<T>(name: &str, use_it: impl FnOnce(&str) -> T) -> T {
    let mut room = [0u8; 64];
    match room.get_mut(..name.len()) {
        Some(low) if name.is_ascii() => {
            low.copy_from_slice(name.as_bytes());
            low.make_ascii_lowercase();
            use_it(std::str::from_utf8(low).expect("plain letters"))
        }
        _ => use_it(&name.to_lowercase()),
    }
}

/// What a name says about its file: its kind, whether it's a sign of work, and its ending. Asked of every file on a drive.
pub fn of_name<T>(name: &str, use_it: impl FnOnce(Kind, bool, &str) -> T) -> T {
    let end = raw_ending(name);
    with_low(end, |end| with_low(name, |low| use_it(kind_of(low, end), is_work(low, end), end)))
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

/// What a name ends with, in small letters. Nothing if it has no ending, or one that's too odd to be meant as one.
pub fn ending(name: &str) -> String { raw_ending(name).to_lowercase() }

fn raw_ending(name: &str) -> &str {
    name.rsplit_once('.').filter(|(before, end)| !before.is_empty() && (1..=8).contains(&end.len()) && end.chars().all(|c| c.is_alphanumeric())).map_or("", |(_, end)| end)
}

pub fn of_file(name: &str) -> Kind { of_name(name, |kind, _, _| kind) }

fn kind_of(low: &str, ending: &str) -> Kind {
    match ending {
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" | "mts" => Kind::Videos,
        "jpg" | "jpeg" | "png" | "heic" | "webp" | "gif" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" | "tif" | "tiff" | "psd" => Kind::Photos,
        "sys" if matches!(low, "pagefile.sys" | "hiberfil.sys" | "swapfile.sys") => Kind::Windows,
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

/// Whether this name says that the folder it's in belongs to a project, a program, or what a program keeps for itself.
pub fn is_sign_of_work(name: &str, folder: bool) -> bool {
    if !folder { return of_name(name, |_, work, _| work) }
    with_low(name, |low| matches!(low, ".git" | ".svn" | ".hg" | ".vs" | ".vscode" | ".idea" | "node_modules" | "__pycache__" | "site-packages" | "projectsettings" | "leveldb" | "indexeddb"))
}

fn is_work(low: &str, ending: &str) -> bool {
    matches!(low, "package.json" | "cargo.toml" | "pyproject.toml" | "setup.py" | "requirements.txt" | "pyvenv.cfg" | "go.mod" | "cmakelists.txt" | "makefile" | "build.gradle" | "build.gradle.kts" | "pom.xml"
        | "composer.json" | "gemfile" | "pubspec.yaml" | "project.godot" | ".gitignore" | "local state" | "profiles.ini" | "prefs.js")
        || matches!(ending, "dll" | "pyd" | "so" | "node" | "sln" | "csproj" | "fsproj" | "vbproj" | "vcxproj" | "uproject" | "rlib" | "asar" | "als" | "flp" | "prproj" | "aep" | "drp" | "veg" | "blend")
}

/// The drive itself, someone's own folder, and the ones in there that everyone has.
pub fn is_everyones(parts: &[String]) -> bool {
    let low: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
    let known = |name: &str| matches!(name, "desktop" | "documents" | "downloads" | "music" | "pictures" | "videos");
    match low.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] | ["users"] | ["users", _] => true,
        ["users", _, name] => known(name) || name.starts_with("onedrive"),
        ["users", _, cloud, name] => cloud.starts_with("onedrive") && known(name),
        [name] => known(name),
        _ => false,
    }
}

/// Files that people make or get for themselves: pictures, films, music, documents, zips. Of others nobody can tell what needs them.
pub fn is_personal(name: &str) -> bool {
    matches!(of_file(name), Kind::Videos | Kind::Photos) || matches!(ending(name).as_str(),
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "aac" | "opus" | "wma" | "aiff"
        | "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "epub" | "rtf"
        | "zip" | "7z" | "rar" | "iso" | "vhd" | "vhdx")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_the_same_whichever_way_its_asked() {
        const NAMES: [&str; 22] = ["Users", "sam", "AppData", "Windows", "windows.old", "$WINDOWS.~BT", "Program Files", "Program Files (x86)", "ProgramData", "Steam", "steamapps", "SteamApps", "common", "Common", "Epic Games",
            "Launcher", "DirectXRedist", "XboxGames", "GOG Games", "Orbiter", "KELVIN \u{212A}", "a folder with a name that is a good deal longer than what there is room for at once"];
        // Every way to put up to four of them in each other.
        let mut left: Vec<(Vec<String>, Place)> = vec![(vec![], Place::default())];
        while let Some((parts, place)) = left.pop() {
            assert_eq!(place.kind(), of_folder(&parts), "{parts:?}");
            if parts.len() == 4 { continue }
            left.extend(NAMES.iter().map(|name| ([&parts[..], &[(*name).to_owned()]].concat(), place.below(name))));
        }
    }

    #[test]
    fn a_name_says_the_same_in_any_letters() {
        for (name, kind, work, end) in [("Clip.MP4", Kind::Videos, false, "mp4"), ("PageFile.sys", Kind::Windows, false, "sys"), ("other.sys", Kind::Other, false, "sys"), ("Cargo.TOML", Kind::Other, true, "toml"), ("x.DLL", Kind::Other, true, "dll"),
            (".gitignore", Kind::Other, true, ""), ("no ending", Kind::Other, false, ""), ("odd.a b", Kind::Other, false, ""), ("\u{c4}rger.\u{c4}\u{d6}", Kind::Other, false, "\u{e4}\u{f6}"), ("too.longanending", Kind::Other, false, "")] {
            assert_eq!(of_name(name, |kind, work, end| (kind, work, end.to_owned())), (kind, work, end.to_owned()), "{name}");
            assert_eq!((of_file(name), is_sign_of_work(name, false), ending(name)), (kind, work, end.to_owned()), "{name}");
        }
    }
}
