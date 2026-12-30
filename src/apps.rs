//! Installed apps, and what one leaves behind once it's uninstalled. Only what surely was that app's own is ever offered: rather too little
//! than something another app still needs. Everything here only looks.

use std::{collections::HashSet, fs, path::{Component, Path, PathBuf}, sync::Arc, time::{Duration, Instant}};

/// Where Windows has it written down.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Place { Mine, Everyone, Old }

/// A line of Windows' own list, as it's written there.
#[derive(Clone, Debug, Default)]
pub struct Raw {
    pub name: String,
    pub maker: String,
    /// The folder it says it's in. Often there's none.
    pub home: String,
    pub icon: String,
    /// What uninstalls it.
    pub command: String,
    pub by_windows: bool,
    pub kb: u64,
    /// As `20261224`, and when the line itself was written, in seconds since 1970.
    pub date: String,
    pub written: u64,
    /// A part of something else, or one that Windows doesn't show either.
    pub hidden: bool,
    pub version: String,
    /// Every folder that the line talks about, once it's been looked at.
    pub about: Option<Vec<PathBuf>>,
}

impl Raw {
    /// Whether that's the same app, written down once more: for both kinds of programs, or for this person and for everyone.
    pub fn is_twin(&self, other: &Self) -> bool {
        !self.command.trim().is_empty() && self.name.to_lowercase() == other.name.to_lowercase() && self.command.to_lowercase() == other.command.to_lowercase()
    }

    /// Finds out which folders it talks about, once and for all.
    pub fn settled(mut self) -> Self {
        self.about = Some(talks_of(&self));
        self
    }
}

#[derive(Clone, Debug)]
pub struct App {
    pub place: Place,
    pub key: String,
    pub name: String,
    pub maker: String,
    pub raw: Raw,
    pub size: u64,
    /// When it was installed, in seconds since 1970. 0 if nobody knows.
    pub since: u64,
    /// Something other apps need to run, or a driver.
    pub part: bool,
    /// The folder that's only this app's, if there surely is one.
    pub home: Option<PathBuf>,
    /// The app that it's a part of, which has its size too.
    pub within: Option<String>,
    /// What starts it along with Windows, by the names of the startup page.
    pub boots: Vec<String>,
    /// Whether that would be known: its folder is, and nothing in there could be another app's.
    pub boots_known: bool,
    pub picture: Option<Arc<image::RgbaImage>>,
}

impl App {
    pub fn id(&self) -> String { format!("{:?}/{}", self.place, self.key) }
}

/// The app in a line of the list. None for what nobody could uninstall, and for games of Steam, which are removed on the map.
pub fn app(place: Place, key: &str, raw: &Raw) -> Option<App> {
    let name = raw.name.trim();
    let command = raw.command.trim();
    let game = key.starts_with("Steam App ") || command.to_ascii_lowercase().contains("steam://");
    if raw.hidden || game || name.is_empty() || command.is_empty() && !(raw.by_windows && is_guid(key)) { return None }
    Some(App {
        place,
        key: key.into(),
        name: name.into(),
        maker: raw.maker.trim().into(),
        size: raw.kb.saturating_mul(1024),
        since: day(&raw.date).unwrap_or(raw.written),
        part: key.to_lowercase().ends_with(".sdb") || is_part(name, &raw.maker),
        home: None,
        within: None,
        boots: vec![],
        boots_known: false,
        picture: None,
        raw: raw.clone(),
    })
}

/// Whether something that starts along with Windows is this app. `key` is what Windows calls it there.
pub fn starts_along(app: &App, key: &str, program: &Path) -> bool {
    if app.part { return false }
    if let Some(home) = &app.home && is_in(program, home) { return true }
    let name = letters(&plain(&app.raw.name));
    let stem = |path: &Path| path.file_stem().map(|name| letters(&name.to_string_lossy())).unwrap_or_default();
    says_something(&name) && (stem(Path::new(key)) == name || letters(key) == name || stem(program) == name)
}

/// Something that starts along with Windows: its name on the startup page, what Windows calls it, and what it starts.
pub struct Along { pub id: String, pub key: String, pub programs: Vec<PathBuf> }

/// Finds out which apps start along with Windows, and for which ones nobody can tell.
pub fn find_boots(apps: &mut [App], all: &[Along], places: &Places) {
    let roots: Vec<Vec<PathBuf>> = apps.iter().map(|app| if app.part { vec![] } else { roots(app, places) }).collect();
    for (app, roots) in apps.iter_mut().zip(&roots) { (app.boots, app.boots_known) = (vec![], !roots.is_empty()) }
    for one in all {
        let sure: Vec<usize> = (0..apps.len()).filter(|&at| one.programs.iter().any(|program| starts_along(&apps[at], &one.key, program))).collect();
        if !sure.is_empty() {
            for at in sure { apps[at].boots.push(one.id.clone()); apps[at].boots_known = true }
            continue;
        }
        // The app whose folder is closest around it.
        let deep = |at: usize| roots[at].iter().filter(|root| one.programs.iter().any(|program| is_in(program, root))).map(|root| root.components().count()).max();
        let Some(most) = (0..apps.len()).filter_map(deep).max() else { continue };
        let mut near: Vec<usize> = (0..apps.len()).filter(|&at| deep(at) == Some(most)).collect();
        if near.len() > 1 {
            // Apps that share a folder: then its name has to be in there.
            let said = |at: usize| { let name = letters(&plain(&apps[at].raw.name)); (says_something(&name) && (letters(&one.key).starts_with(&name) || one.programs.iter().any(|program| letters(&program.to_string_lossy()).contains(&name)))).then(|| name.len()) };
            let best = near.iter().filter_map(|&at| said(at)).max();
            let named: Vec<usize> = near.iter().copied().filter(|&at| best.is_some() && said(at) == best).collect();
            if named.len() == 1 { near = named }
        }
        match near[..] {
            [at] => { apps[at].boots.push(one.id.clone()); apps[at].boots_known = true }
            _ => near.into_iter().for_each(|at| apps[at].boots_known = !apps[at].boots.is_empty()),
        }
    }
}

/// The folders that what an app consists of is surely in, also if nobody may clear them: other apps can be in there too.
fn roots(app: &App, places: &Places) -> Vec<PathBuf> {
    // Installers keep a copy of themselves in these, away from the app.
    const AWAY: [&str; 7] = ["packagecache", "installshieldinstallationinformation", "commonfiles", "temp", "downloads", "installercache", "windowsapps"];
    let own = |path: &Path| -> bool {
        let usual = places.programs.iter().chain(&places.own).chain(&places.all).chain(&places.profile);
        if !is_whole(path) || path.parent().is_none_or(|above| above.as_os_str().is_empty()) || usual.clone().any(|folder| is_in(folder, path)) { return false }
        if places.never.iter().chain(&places.shortcuts).any(|folder| is_in(path, folder) || is_in(folder, path)) || places.all.as_ref().is_some_and(|all| is_in(path, all)) { return false }
        let above = usual.filter(|folder| is_in(path, folder)).map(|folder| folder.components().count()).max().unwrap_or(0);
        if path.components().skip(above).any(|part| AWAY.contains(&letters(&part.as_os_str().to_string_lossy()).as_str())) { return false }
        // Its maker's folder has all that maker's apps in it.
        let name = letters(&name_of(path));
        !name.is_empty() && !EVERYONES.contains(&name.as_str()) && (name != maker(&app.raw.maker) || name == letters(&plain(&app.raw.name)))
    };
    let mut found: Vec<PathBuf> = app.home.iter().cloned().chain(talks_of(&app.raw)).map(|mut path| {
        while path.file_name().is_some_and(|name| is_step(&name.to_string_lossy())) { path.pop(); }
        path
    }).filter(|path| own(path)).collect();
    found.dedup_by(|a, b| same(a, b));
    found
}

/// A folder inside an app's own that changes with its version, or only says what kind of files are in it.
fn is_step(name: &str) -> bool {
    let number = name.strip_prefix("app-").unwrap_or(name);
    number.contains('.') && number.starts_with(|c: char| c.is_ascii_digit()) && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        || matches!(letters(name).as_str(), "bin" | "uninstall" | "uninst" | "x64" | "x86" | "win64")
}

/// Some apps write down their parts as apps too, each with the size of the whole. Only the whole one keeps it, and the
/// others are shown with the runtimes: Photos is one of OneDrive.
pub fn share_sizes(apps: &mut [App]) {
    let about: Vec<Vec<PathBuf>> = apps.iter().map(|app| talks_of(&app.raw)).collect();
    // How well its name fits the folder that both are in.
    let fits = |app: &App, path: &Path| path.components().any(|part| letters(&part.as_os_str().to_string_lossy()).ends_with(&letters(&plain(&app.raw.name))));
    for at in 0..apps.len() {
        if apps[at].size == 0 || apps[at].within.is_some() { continue }
        for other in 0..apps.len() {
            if other == at || apps[other].size != apps[at].size || apps[other].within.is_some() || maker(&apps[other].maker) != maker(&apps[at].maker) { continue }
            let Some(path) = about[at].iter().find(|path| about[other].iter().any(|its| is_in(its, path) || is_in(path, its))) else { continue };
            if fits(&apps[at], path) && !fits(&apps[other], path) {
                apps[other].within = Some(apps[at].name.clone());
                (apps[other].size, apps[other].part) = (0, true);
            }
        }
    }
}

/// Names without versions, unless two would then be the same. In the order of the letters.
pub fn tidy_names(apps: &mut [App]) {
    let short: Vec<String> = apps.iter().map(|app| plain(&app.name)).collect();
    for (at, app) in apps.iter_mut().enumerate() {
        if short.iter().filter(|other| other.eq_ignore_ascii_case(&short[at])).count() == 1 { app.name = short[at].clone() }
    }
    apps.sort_by_key(|app| app.name.to_lowercase());
}

pub fn is_guid(key: &str) -> bool {
    key.len() == 38 && key.starts_with('{') && key.ends_with('}') && key[1..37].chars().enumerate().all(|(at, c)| if [8, 13, 18, 23].contains(&at) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// `20261224` in seconds since 1970.
fn day(date: &str) -> Option<u64> {
    if date.len() != 8 || !date.bytes().all(|c| c.is_ascii_digit()) { return None }
    let (year, month, day): (i64, i64, i64) = (date[..4].parse().ok()?, date[4..6].parse().ok()?, date[6..].parse().ok()?);
    if !(1990..2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) { return None }
    // Counting from March, the odd day comes last.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1 - 719_468;
    u64::try_from(days * 86_400).ok()
}

fn is_part(name: &str, maker: &str) -> bool {
    let (name, maker) = (name.to_lowercase(), maker.to_lowercase());
    const PARTS: [&str; 22] = ["clr types", "xbox service", "compatibility fix database", "microsoft visual c++", "microsoft .net", "microsoft windows desktop runtime", "microsoft asp.net", "microsoft edge", "webview2", "windows software development kit", "windows sdk", "vulkan run time",
        "vulkan runtime", "directx", "openal", "physx", "microsoft xna", "microsoft gameinput", "microsoft update health", "windows driver package", "redistributable", "teams meeting add-in"];
    let hardware = ["nvidia", "advanced micro devices", "amd", "intel", "realtek"].iter().any(|one| maker.starts_with(one));
    // What runs a part of the PC itself, by those who make such parts.
    const RUNS: [&str; 24] = ["software", "runtime", "install manager", "components", "serial io", "bluetooth", "wireless", "wi-fi", "wifi", "ethernet", "network connections", "rapid storage", "management engine", "icls", "trusted connect", "graphics", "audio",
        "thermal", "dynamic tuning", "tuning platform", "hid event", "sensor", "usb 3", "thunderbolt"];
    // Visual Studio writes down its pieces like this.
    let piece = name.starts_with("vs_") && maker.starts_with("microsoft");
    let fonts = matches!(plain(&name).split_whitespace().next_back(), Some("font" | "fonts"));
    piece || fonts || PARTS.iter().any(|part| name.contains(part)) || name.split(|c: char| !c.is_alphanumeric()).any(|word| matches!(word, "driver" | "drivers" | "chipset")) || hardware && RUNS.iter().any(|part| name.contains(part))
}

// ------------------------------------------------------------ names

/// `7-Zip 24.08 (x64)` is 7-Zip.
pub fn plain(name: &str) -> String {
    let mut words = String::new();
    let mut deep = 0;
    for c in name.chars() {
        match c { '(' | '[' => deep += 1, ')' | ']' if deep > 0 => deep -= 1, _ if deep == 0 => words.push(c), _ => {} }
    }
    let mut left: Vec<&str> = words.split_whitespace().collect();
    let is_version = |word: &str| {
        let digits = word.trim_start_matches(['v', 'V']);
        digits.starts_with(|c: char| c.is_ascii_digit()) && digits.contains('.') && digits.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    };
    while left.len() > 1 && left.last().is_some_and(|word| is_version(word) || matches!(word.to_lowercase().as_str(), "version" | "-" | "x64" | "x86" | "64-bit" | "32-bit")) { left.pop(); }
    let short = left.join(" ");
    if letters(&short).chars().count() < 2 { name.trim().into() } else { short }
}

/// Only what counts of a name, so that `obs-studio` and `OBS Studio` are the same.
fn letters(name: &str) -> String { name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '+' | '#')).flat_map(char::to_lowercase).collect() }

fn words(name: &str) -> Vec<String> { name.split(|c: char| c.is_whitespace() || c == '-' || c == '_').map(letters).filter(|word| !word.is_empty()).collect() }

/// Who made it, without what kind of company that is.
fn maker(name: &str) -> String {
    const KINDS: [&str; 17] = ["inc", "llc", "ltd", "limited", "gmbh", "corporation", "corp", "co", "company", "ab", "sa", "sas", "bv", "srl", "sro", "ag", "pty"];
    let mut words: Vec<String> = name.split(|c: char| c.is_whitespace() || c == ',').map(letters).filter(|word| !word.is_empty()).collect();
    while words.len() > 1 && words.last().is_some_and(|word| KINDS.contains(&word.as_str())) { words.pop(); }
    words.concat()
}

/// Names that say nothing about whose folder it is.
const NOBODYS: [&str; 45] = ["app", "apps", "application", "applications", "bin", "binaries", "client", "server", "program", "programs", "software", "tools", "tool", "utilities", "data", "common", "shared", "game", "games", "launcher",
    "player", "studio", "driver", "drivers", "update", "updates", "updater", "setup", "install", "installer", "uninstall", "uninst", "portable", "x64", "x86", "win64", "win32", "current", "latest", "stable", "release", "main", "new", "test", "desktop"];

/// Folders beside those of apps that Windows, many apps or someone's own work use.
const EVERYONES: [&str; 48] = ["microsoft", "windows", "packages", "temp", "tmp", "google", "adobe", "nvidia", "nvidiacorporation", "amd", "ati", "intel", "apple", "applecomputer", "commonfiles", "packagecache", "crashdumps", "publishers",
    "connecteddevicesplatform", "comms", "d3dscache", "virtualstore", "history", "temporaryinternetfiles", "applicationdata", "documents", "startmenu", "templates", "npm", "npmcache", "python", "pip", "cache", "caches", "config", "fonts",
    "java", "sun", "oracle", "node", "nodejs", "nuget", "yarn", "assembly", "elevateddiagnostics", "placeholdertilelogofolder", "peerdistrepub", "windowsapps"];

/// Folders that Windows and its tools have beside those of apps, and that anyone's icon or uninstaller may be in.
const WINDOWS: [&str; 10] = ["commonfiles", "windowsapps", "modifiablewindowsapps", "internetexplorer", "dotnet", "msbuild", "referenceassemblies", "packagemanagement", "uninstallinformation", "microsoftsdks"];

/// What someone calls the folders for their own things. An app that says it's in one of these isn't alone there.
const ONES_OWN: [&str; 14] = ["downloads", "pictures", "photos", "videos", "movies", "music", "backup", "backups", "projects", "work", "files", "library", "archive", "private"];

/// Programs that only run what they're told to. Where these are says nothing about where an app is.
const RUNNERS: [&str; 12] = ["java", "javaw", "javaws", "python", "pythonw", "node", "powershell", "pwsh", "cmd", "wscript", "cscript", "mshta"];

fn says_something(name: &str) -> bool { name.chars().count() >= 3 && !NOBODYS.contains(&name) && !EVERYONES.contains(&name) }

// ------------------------------------------------------------ places

/// The folders on this PC that apps put things in.
#[derive(Clone, Debug, Default)]
pub struct Places {
    /// Program Files, both, and the one in someone's own folder.
    pub programs: Vec<PathBuf>,
    /// AppData's three.
    pub own: Vec<PathBuf>,
    /// ProgramData.
    pub all: Option<PathBuf>,
    /// The Start menu and the desktop, this person's and everyone's.
    pub shortcuts: Vec<PathBuf>,
    /// Never touched, whatever's in the list: Windows itself, and someone's own folders.
    pub never: Vec<PathBuf>,
    pub profile: Option<PathBuf>,
}

fn low(path: &Path) -> String { path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase() }

/// Whether this is that folder or something in it. Windows doesn't care about capitals.
pub fn is_in(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (low(path), low(folder));
    !folder.is_empty() && path.strip_prefix(&folder).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

fn same(a: &Path, b: &Path) -> bool { low(a) == low(b) }

/// Whether it's written out in full, with nothing in it that means another place.
fn is_whole(path: &Path) -> bool {
    let text = low(path);
    let parts: Vec<&str> = text.split('\\').collect();
    let full = if cfg!(windows) { text.as_bytes().get(1) == Some(&b':') && parts.len() > 1 } else { path.is_absolute() };
    full && parts.iter().skip(1).all(|part| !part.is_empty() && !part.ends_with(['.', ' ']) && !part.contains([':', '*', '?', '"', '%', '~']))
}

fn name_of(path: &Path) -> String { path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default() }

/// The program of a line, and what it's told. Without quotes a path may have spaces: it's the first part that's really there.
pub fn split(line: &str, is_file: impl Fn(&Path) -> bool) -> Option<(String, String)> {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (program, told) = rest.split_once('"')?;
        return (!program.trim().is_empty()).then(|| (program.trim().into(), told.trim().into()));
    }
    let ends = line.char_indices().filter(|(_, c)| c.is_whitespace()).map(|(at, _)| at).chain([line.len()]);
    for end in ends {
        let program = &line[..end];
        if [program.to_owned(), format!("{program}.exe")].iter().any(|one| is_file(Path::new(one))) { return Some((program.into(), line[end..].trim().into())) }
    }
    let program = crate::startup::program(line);
    (!program.is_empty()).then(|| (program.into(), line[program.len()..].trim().into()))
}

/// How Windows' own installer is told to remove something. It asks nothing, as the button was held, and never restarts the PC.
pub fn by_windows(app: &App) -> Option<String> {
    let low = app.raw.command.to_ascii_lowercase();
    let known = app.raw.by_windows || low.starts_with("msiexec") || low.contains("\\msiexec.exe");
    // What's in the list may only repair or change it.
    (known && is_guid(&app.key)).then(|| format!("/x{} /qb /norestart", app.key))
}

/// The file an icon comes from: `"C:\Chat\chat.exe",0`.
pub fn icon_file(icon: &str) -> PathBuf {
    let icon = icon.trim();
    let file = match icon.rsplit_once(',') { Some((file, number)) if number.trim().trim_start_matches('-').bytes().all(|c| c.is_ascii_digit()) => file, _ => icon };
    file.trim().trim_matches('"').into()
}

/// Every folder that a line of the list talks about.
fn talks_of(raw: &Raw) -> Vec<PathBuf> {
    if let Some(known) = &raw.about { return known.clone() }
    let command = split(&raw.command, Path::is_file).map(|(program, _)| PathBuf::from(program));
    let beside = [Some(icon_file(&raw.icon)), command].into_iter().flatten().filter_map(|file| file.parent().map(Path::to_owned));
    [PathBuf::from(raw.home.trim().trim_matches('"'))].into_iter().chain(beside).filter(|path| is_whole(path)).collect()
}

/// The folder that's only this app's, if there surely is one.
pub fn home(raw: &Raw, others: &[Raw], places: &Places) -> Option<PathBuf> {
    let command = split(&raw.command, Path::is_file).map(|(program, _)| PathBuf::from(program));
    let runners: Vec<PathBuf> = [Some(icon_file(&raw.icon)), command].into_iter().flatten().filter(|file| file.file_stem().is_some_and(|name| RUNNERS.contains(&letters(&name.to_string_lossy()).as_str()))).filter_map(|file| file.parent().map(Path::to_owned)).collect();
    let said = PathBuf::from(raw.home.trim().trim_matches('"'));
    talks_of(raw).into_iter().filter(|path| same(path, &said) || !runners.iter().any(|runner| same(path, runner))).find_map(|mut path| {
        // Its program may be one step further in.
        if path.file_name().is_some_and(|name| matches!(letters(&name.to_string_lossy()).as_str(), "bin" | "uninstall" | "uninst" | "app" | "x64" | "win64")) { path.pop(); }
        is_own_home(&path, raw, others, places).then_some(path)
    })
}

fn is_own_home(path: &Path, raw: &Raw, others: &[Raw], places: &Places) -> bool {
    let usual: Vec<&PathBuf> = places.programs.iter().chain(&places.own).chain(&places.all).chain(&places.never).chain(&places.profile).chain(&places.shortcuts).collect();
    if !is_whole(path) || path.parent().is_none() || path.parent().is_some_and(|above| above.as_os_str().is_empty()) { return false }
    // One of the big folders, or what they're in.
    if usual.iter().any(|folder| is_in(folder, path)) || places.never.iter().chain(&places.shortcuts).any(|folder| is_in(path, folder)) { return false }
    if others.iter().any(|other| talks_of(other).iter().any(|its| is_in(its, path))) { return false }
    let (own, name, by) = (letters(&name_of(path)), letters(&plain(&raw.name)), maker(&raw.maker));
    if own.is_empty() || EVERYONES.contains(&own.as_str()) || own == by && own != name { return false }
    let alike = is_alike(&own, &raw.name);
    let program = places.programs.iter().find(|root| is_in(path, root));
    match program {
        Some(root) => {
            let inside: Vec<String> = low(path)[low(root).len()..].trim_start_matches('\\').split('\\').map(letters).collect();
            let of_windows = WINDOWS.contains(&inside[0].as_str()) || inside[0].starts_with("windows") && !alike;
            // What its maker's apps use together.
            let shared = inside.iter().any(|part| part.starts_with("shared") || part == "common") && !alike;
            // What's right in there may be its maker's, with more than this app in it. That one may go by a part of the maker's name.
            let direct = path.parent().is_some_and(|above| same(above, root));
            let makers = own != name && is_start(&own, &raw.maker);
            !of_windows && !shared && !(direct && makers) && (alike || !direct || says_something(&own))
        }
        // Anywhere else only its name shows that it's not just a folder someone put it in.
        None => alike && says_something(&own) && !ONES_OWN.contains(&own.as_str()),
    }
}

/// Whether a folder's name is the app's, or the first words of it.
fn is_alike(own: &str, name: &str) -> bool {
    let name = plain(name);
    let whole = letters(&name);
    own == whole || own.strip_prefix(&whole).is_some_and(|rest| whole.chars().count() >= 3 && rest.chars().all(|c| c.is_ascii_digit())) || is_start(own, &name)
}

fn is_start(own: &str, name: &str) -> bool {
    let mut begins = String::new();
    words(name).iter().any(|word| { begins.push_str(word); begins == own })
}

// ------------------------------------------------------------ what's left

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind { Program, Updater, Shortcuts, Startup, Data }

impl Kind {
    pub const ALL: [Self; 5] = [Self::Program, Self::Updater, Self::Shortcuts, Self::Startup, Self::Data];

    pub fn name(self) -> &'static str { ["Program files", "Updater", "Shortcuts", "Startup entry", "Settings and data"][self as usize] }

    /// Someone's own work may be among its data, so that's never picked for them.
    pub fn safe(self) -> bool { self != Self::Data }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Left { pub kind: Kind, pub size: u64, pub places: Vec<PathBuf> }

/// What came of uninstalling an app.
#[derive(Clone, Debug)]
pub enum Ended {
    Gone(Box<Trace>, Vec<Left>),
    /// It's still installed: someone changed their mind, or it couldn't.
    Still(Box<Trace>),
    Failed(String),
}

/// A program that's running, which one started it, and what its file is called.
#[derive(Clone, Debug, PartialEq)]
pub struct Running { pub number: u32, pub by: u32, pub name: String }

/// How far uninstalling is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wait {
    On,
    Gone,
    /// It ended, and the app is still in the list.
    Still,
    /// The app is still in the list, and something that the uninstaller started just stays open. Nobody can tell whether that's at work.
    Endless,
}

/// An uninstaller and all it started. Many start a copy of themselves and end right away, so whatever they start counts too.
pub struct Uninstaller {
    known: HashSet<u32>,
    /// What was running already. Windows gives out numbers again, and one of these may have been started by another program with this number.
    before: HashSet<u32>,
    /// What an uninstaller may open that then stays: a page in the browser, the app itself, the taskbar.
    stays: Vec<String>,
    changed: Option<Instant>,
    gone: Option<Instant>,
    quiet: Option<Instant>,
}

impl Uninstaller {
    /// `first` is its number, or 0 if nobody knows, and `called` its file.
    pub fn new(first: u32, called: &Path, before: &[Running], stays: &[String]) -> Self {
        let stem = |name: &str| Path::new(&name.to_lowercase()).file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let own = stem(&name_of(called));
        Self {
            known: [first].into_iter().filter(|number| *number != 0).collect(),
            before: before.iter().map(|one| one.number).filter(|number| *number != first).collect(),
            stays: stays.iter().map(|name| name.to_lowercase()).filter(|name| stem(name) != own).collect(),
            changed: None, gone: None, quiet: None,
        }
    }

    /// Asked a few times a second. `running` is None if Windows didn't say, `listed` whether the app is still in its list, and `empty`
    /// whether its folder is gone.
    pub fn look(&mut self, running: Option<&[Running]>, listed: bool, empty: bool, now: Instant) -> Wait {
        const LONG: Duration = Duration::from_secs(15 * 60);
        if let Some(running) = running {
            let there: HashSet<u32> = running.iter().map(|one| one.number).collect();
            let before = self.known.clone();
            loop {
                let many = self.known.len();
                let new: Vec<u32> = running.iter().filter(|one| self.known.contains(&one.by) && !self.before.contains(&one.number) && !self.stays.contains(&one.name.to_lowercase())).map(|one| one.number).collect();
                self.known.extend(new);
                if self.known.len() == many { break }
            }
            // One that ended started all it ever will.
            self.known.retain(|number| there.contains(number));
            self.before.retain(|number| there.contains(number));
            if self.known != before { self.changed = None }
        }
        let changed = *self.changed.get_or_insert(now);
        let busy = !self.known.is_empty();
        let since = |at: Instant| now.saturating_duration_since(at);
        self.quiet = if busy { None } else { self.quiet.or(Some(now)) };
        if listed {
            self.gone = None;
            if self.quiet.is_some_and(|at| since(at) > Duration::from_secs(3)) { return Wait::Still }
            return if since(changed) > LONG { Wait::Endless } else { Wait::On };
        }
        // Some still remove files then, and some leave something open that nobody knows.
        let gone = since(*self.gone.get_or_insert(now));
        if !busy && gone > Duration::from_millis(600) || empty && gone > Duration::from_secs(5) || gone > Duration::from_secs(60) { Wait::Gone } else { Wait::On }
    }
}

/// What's known about an app before it goes, as nobody can tell afterwards.
#[derive(Clone, Debug)]
pub struct Trace {
    pub app: App,
    pub home: Option<PathBuf>,
    /// Shortcuts to what's in its folder.
    shortcuts: Vec<PathBuf>,
}

impl Trace {
    /// Of an app that isn't there, on a made-up PC.
    pub fn made_up(app: &App) -> Self { Self { app: app.clone(), home: None, shortcuts: vec![] } }

    pub fn of(app: &App, others: &[Raw], places: &Places) -> Self {
        let home = home(&app.raw, others, places);
        let shortcuts = match &home {
            Some(home) => shortcuts(places).into_iter().filter(|(_, target)| is_in(target, home)).map(|(path, _)| path).collect(),
            None => vec![],
        };
        Self { app: app.clone(), home, shortcuts }
    }

    /// The files that its shortcuts start, by their names, but for those that may be removing it.
    pub fn programs(&self) -> Vec<String> {
        let names = self.shortcuts.iter().filter_map(|path| target(&fs::read(path).ok()?)).map(|target| name_of(&target).to_lowercase());
        names.filter(|name| name.ends_with(".exe") && !["inst", "setup", "remov", "maint", "updat"].iter().any(|word| name.contains(word))).collect()
    }

    /// What's still there of it. `others` are the apps that are installed now.
    pub fn left(&self, others: &[Raw], places: &Places) -> Vec<Left> { self.find(others, places, false) }

    /// What there is of an app that's still installed: its folder, and its data elsewhere.
    pub fn whole(&self, others: &[Raw], places: &Places) -> Vec<Left> { self.find(others, places, true) }

    fn find(&self, others: &[Raw], places: &Places, installed: bool) -> Vec<Left> {
        let raw = &self.app.raw;
        let is_there = |path: &Path| fs::symlink_metadata(path).is_ok_and(|about| about.is_dir() && !is_link(&about));
        let in_use = shortcuts(places);
        // Something that still has a shortcut that works isn't gone.
        let free = |path: &Path| installed || !in_use.iter().any(|(_, target)| is_in(target, path) && target.exists());
        // Its folder is there, and something in it can still be started from the Start menu: it works as before.
        if self.home.as_ref().is_some_and(|home| !free(home)) { return vec![] }
        let (mut program, mut updater, mut data) = (vec![], vec![], vec![]);
        if let Some(home) = self.home.as_ref().filter(|home| is_there(home) && is_own_home(home, raw, others, places)) { program.push(home.clone()) }
        let names = Names::of(raw, self.home.as_deref());
        for (root, alone) in places.own.iter().map(|root| (root, true)).chain(places.all.iter().map(|root| (root, false))) {
            for folder in folders(root) {
                let own = letters(&name_of(&folder));
                let direct = names.whole.contains(&own);
                if names.whole.iter().any(|name| own == format!("{name}updater")) && alone {
                    if !is_shared(&folder, &[own], raw, others) && free(&folder) { updater.push(folder) }
                } else if direct {
                    if !is_shared(&folder, &[own], raw, others) && free(&folder) { data.push(folder) }
                } else if !names.maker.is_empty() && maker(&name_of(&folder)) == names.maker {
                    for inside in folders(&folder) {
                        let name = letters(&name_of(&inside));
                        let both = format!("{}{name}", names.maker);
                        let ours = names.whole.contains(&name) || names.whole.contains(&both) || names.inside.as_ref() == Some(&name);
                        if ours && !is_shared(&inside, &[name, both], raw, others) && free(&inside) { data.push(inside) }
                    }
                }
            }
        }
        // It may live where others only keep their data.
        data.retain(|path| !program.iter().any(|home| is_in(path, home) || is_in(home, path)));
        let dead: Vec<PathBuf> = self.shortcuts.iter().filter(|path| fs::read(path).ok().and_then(|bytes| target(&bytes)).is_some_and(|target| self.home.as_ref().is_some_and(|home| is_in(&target, home)) && !target.exists())).cloned().collect();
        let made = |kind: Kind, places: Vec<PathBuf>| (!places.is_empty()).then(|| Left { kind, size: places.iter().map(|path| if path.is_dir() { crate::clean::size(path) } else { fs::metadata(path).map_or(0, |about| about.len()) }).sum(), places });
        [made(Kind::Program, program), made(Kind::Updater, updater), made(Kind::Shortcuts, with_folders(dead, places)), made(Kind::Data, data)].into_iter().flatten().collect()
    }
}

/// What its folders can be called.
struct Names {
    whole: Vec<String>,
    /// Without its maker in front. That only counts in the maker's folder.
    inside: Option<String>,
    maker: String,
}

impl Names {
    fn of(raw: &Raw, home: Option<&Path>) -> Self {
        let (name, maker) = (letters(&plain(&raw.name)), maker(&raw.maker));
        let short = home.map(|home| letters(&name_of(home))).filter(|own| is_alike(own, &raw.name));
        let mut whole: Vec<String> = [Some(name.clone()), short].into_iter().flatten().filter(|name| says_something(name)).collect();
        whole.dedup();
        let inside = name.strip_prefix(&maker).filter(|rest| !maker.is_empty() && says_something(rest)).map(str::to_owned);
        Self { whole, inside, maker }
    }
}

/// Whether another app may use this folder too. `called` is what the folder can be meant to say.
fn is_shared(folder: &Path, called: &[String], raw: &Raw, others: &[Raw]) -> bool {
    let by = maker(&raw.maker);
    others.iter().any(|other| {
        let (its_maker, name) = (maker(&other.maker), plain(&other.name));
        if talks_of(other).iter().any(|its| is_in(its, folder)) { return true }
        // Another version of it, or one whose name goes on from this one's: `Firefox` and `Firefox Beta`.
        let all = words(&name);
        let begins = |from: usize| { let mut sum = String::new(); all[from..].iter().any(|word| { sum.push_str(word); called.contains(&sum) }) };
        let skip = { let mut sum = String::new(); all.iter().position(|word| { sum.push_str(word); sum == its_maker }).map(|at| at + 1) };
        begins(0) || skip.is_some_and(begins) || !by.is_empty() && its_maker == by && called.first() == Some(&by)
    })
}

fn is_link(about: &fs::Metadata) -> bool {
    #[cfg(windows)]
    { use std::os::windows::fs::MetadataExt; about.file_attributes() & 0x400 != 0 }
    #[cfg(not(windows))]
    { about.file_type().is_symlink() }
}

/// The folders right in this one, without links.
fn folders(root: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(root).into_iter().flatten().flatten();
    all.filter(|entry| fs::symlink_metadata(entry.path()).is_ok_and(|about| about.is_dir() && !is_link(&about))).map(|entry| entry.path()).filter(|path| is_whole(path)).collect()
}

/// Every shortcut in the Start menu and on the desktop, and what it opens.
fn shortcuts(places: &Places) -> Vec<(PathBuf, PathBuf)> {
    let mut all = vec![];
    let mut left: Vec<(PathBuf, usize)> = places.shortcuts.iter().map(|root| (root.clone(), 0)).collect();
    while let Some((at, deep)) = left.pop() {
        for entry in fs::read_dir(&at).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if deep < 4 { left.push((path, deep + 1)) }
            } else if path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("lnk"))
                && let Some(target) = fs::read(&path).ok().and_then(|bytes| target(&bytes))
            {
                all.push((path, target));
            }
        }
    }
    all
}

/// A folder in the Start menu that has nothing else in it goes as a whole. Not one of Windows' own, and not one that someone made on the
/// desktop: the other things in there are theirs.
fn with_folders(dead: Vec<PathBuf>, places: &Places) -> Vec<PathBuf> {
    const WINDOWS: [&str; 7] = ["startup", "accessories", "accessibility", "administrativetools", "maintenance", "systemtools", "windowspowershell"];
    let theirs = |folder: &Path| WINDOWS.contains(&letters(&name_of(folder)).as_str()) || places.never.iter().any(|never| is_in(folder, never));
    let mut all: Vec<PathBuf> = vec![];
    for path in &dead {
        let folder = path.parent().filter(|folder| !theirs(folder) && !places.shortcuts.iter().any(|root| is_in(root, folder)));
        let only = |folder: &Path| fs::read_dir(folder).is_ok_and(|mut inside| inside.all(|entry| entry.is_ok_and(|entry| {
            dead.contains(&entry.path()) || entry.path().extension().is_some_and(|ending| ending.eq_ignore_ascii_case("url")) || entry.file_name().eq_ignore_ascii_case("desktop.ini")
        })));
        let goes = folder.filter(|folder| only(folder)).unwrap_or(path).to_owned();
        if !all.contains(&goes) { all.push(goes) }
    }
    all
}

/// What a shortcut opens, from the file itself: Windows would go looking for something that's gone.
pub fn target(bytes: &[u8]) -> Option<PathBuf> {
    let two = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let four = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    if four(0)? != 0x4C { return None }
    let flags = four(20)?;
    let mut at = 76;
    if flags & 1 != 0 { at += 2 + two(at)? }
    if flags & 2 == 0 { return None }
    let head = four(at + 4)?;
    // Only what's on this PC, not on another one.
    if four(at + 8)? & 1 == 0 { return None }
    let plain = |from: usize| { let rest = bytes.get(from..)?; Some(rest[..rest.iter().position(|b| *b == 0)?].to_vec()) };
    let long = |from: usize| {
        let units: Vec<u16> = bytes.get(from..)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|unit| *unit != 0).collect();
        Some(String::from_utf16_lossy(&units))
    };
    let path = if head >= 0x24 {
        format!("{}{}", long(at + four(at + 28)?)?, long(at + four(at + 32)?)?)
    } else {
        let whole = [plain(at + four(at + 16)?)?, plain(at + four(at + 24)?)?].concat();
        // In the letters of this PC. Which ones those are nobody says, so others don't count.
        if !whole.is_ascii() { return None }
        String::from_utf8(whole).ok()?
    };
    (!path.is_empty()).then(|| path.into()).filter(|path: &PathBuf| !path.components().any(|part| part == Component::ParentDir))
}
