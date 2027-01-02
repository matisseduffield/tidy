//! The real computer, on Linux.

use crate::{
    apart, apps::{self, App, Ended, Kind, Left, Trace}, backup::{self, Copy, Done, Item, Offer, To, Trouble}, clean::{self, Item as Clear, Pile, Rules},
    find::{self, Files, Target, Thing}, machine::{Heap, Junk, Machine, Space}, prefs::Speed, saves::{self, Places}, scan::{self, Drive, Progress},
    startup::{self, Place, Start, Weight}, steam::{self, Game},
};
use popup::around::{self, Launcher, Thrown};
use std::{
    collections::{BTreeMap, HashMap, HashSet}, fs, os::unix::fs::MetadataExt, path::{Path, PathBuf}, process::Command,
    sync::{Arc, Mutex, atomic::AtomicBool}, time::SystemTime,
};

pub struct Real;

// ------------------------------------------------------------ drives

/// The rest of Tidy knows drives by a letter. Here each keeps the one it got the first time it was seen.
static DRIVES: Mutex<BTreeMap<char, (PathBuf, String)>> = Mutex::new(BTreeMap::new());

/// What someone knows a drive by.
pub fn called(letter: char) -> Option<String> { DRIVES.lock().unwrap().get(&letter).map(|(_, name)| name.clone()) }

/// The folder that it's in.
pub fn root(letter: char) -> PathBuf { DRIVES.lock().unwrap().get(&letter).map_or_else(|| PathBuf::from("/nowhere"), |(at, _)| at.clone()) }

fn letters(ids: &[String]) -> HashMap<String, char> {
    let file = popup::platform::data_folder().join("drives.json");
    let mut known: HashMap<String, char> = crate::disk::load(&file).unwrap_or_default();
    let before = known.len();
    for id in ids {
        if known.contains_key(id) { continue }
        // The one Linux itself is on is always C, as everything here begins there.
        let free = ('C'..='Z').find(|letter| !known.values().any(|taken| taken == letter));
        if let Some(letter) = free { known.insert(id.clone(), letter); }
    }
    if known.len() != before && let Ok(text) = serde_json::to_vec_pretty(&known) { let _ = crate::disk::write(&file, &text); }
    known
}

fn spaces(usb: bool) -> Vec<Space> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap();
    let mut disks = around::disks();
    disks.sort_by_key(|disk| (disk.at != Path::new("/"), disk.loose, disk.at.clone()));
    let ids: Vec<String> = disks.iter().map(|disk| if disk.at == Path::new("/") { "/".into() } else { disk.id.clone() }).collect();
    let letters = letters(&ids);
    let mut places = BTreeMap::new();
    let all = disks.into_iter().zip(ids).filter_map(|(disk, id)| {
        let letter = *letters.get(&id)?;
        places.insert(letter, (disk.at, disk.name.clone()));
        Some(Space { letter, name: disk.name, free: disk.free, total: disk.total, loose: disk.loose })
    }).collect::<Vec<_>>();
    *DRIVES.lock().unwrap() = places;
    all.into_iter().filter(|space| usb || !space.loose).collect()
}

/// The drive a path is on, or would be.
pub fn letter_of(path: &Path) -> Option<char> {
    let number = |path: &Path| path.ancestors().find_map(|at| fs::metadata(at).ok()).map(|about| about.dev());
    let own = number(path)?;
    DRIVES.lock().unwrap().iter().find(|(_, (at, _))| number(at) == Some(own)).map(|(letter, _)| *letter)
}

// ------------------------------------------------------------ steam

fn steam_folder() -> Option<PathBuf> {
    let home = around::home();
    ["Steam", "flatpak"].iter().map(|kind| match *kind {
        "Steam" => around::data().join("Steam"),
        _ => home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
    }).chain([home.join(".steam/steam"), home.join("snap/steam/common/.local/share/Steam")]).find(|path| path.join("steamapps").is_dir())
}

// ------------------------------------------------------------ what can go

/// What fills up by itself and is made again when it's needed. Not the whole folder: some programs keep gigabytes of downloads in there.
const MADE_AGAIN: [&str; 16] = ["thumbnails", "mozilla/firefox", "google-chrome", "chromium", "BraveSoftware", "microsoft-edge", "vivaldi", "opera", "mesa_shader_cache", "mesa_shader_cache_db", "nvidia", "radv_builtin_shaders64", "gstreamer-1.0", "pip", "yarn", "spotify"];

fn own_pile(place: &Path, now: SystemTime, rules: Rules) -> Pile {
    let mut pile = clean::pile(place, now, rules);
    let me = fs::metadata("/proc/self").map_or(u32::MAX, |about| about.uid());
    pile.files.retain(|item| fs::symlink_metadata(&item.path).is_ok_and(|about| about.uid() == me));
    pile
}

fn downloads() -> Option<PathBuf> { around::own_folder("DOWNLOAD") }

fn in_trash(place: &Path) -> Vec<Clear> {
    around::thrown(place).into_iter().filter_map(|Thrown { path, was, at }| {
        let about = fs::symlink_metadata(&path).ok()?;
        let folder = about.is_dir();
        Some(Clear { size: if folder { clean::size(&path) } else { about.len() }, path, at, folder, was: Some(was) })
    }).collect()
}

fn heap(junk: Junk, rules: Rules) -> Heap {
    let now = SystemTime::now();
    let old = |places: Vec<PathBuf>| places.iter().filter(|place| place.is_dir()).map(|place| own_pile(place, now, rules)).collect::<Vec<Pile>>();
    let cache = around::cache();
    let piles = match junk {
        Junk::Bin => around::trashes().into_iter().flat_map(|place| {
            let (fresh, old) = in_trash(&place).into_iter().partition(|item| rules.is_fresh(item.at, now));
            [(old, false), (fresh, true)].map(|(files, fresh)| Pile { place: place.clone(), files, rules, fresh })
        }).collect(),
        Junk::Temporary => old(MADE_AGAIN.iter().map(|name| cache.join(name)).collect()),
        Junk::Reports => old(vec![PathBuf::from("/var/crash"), cache.join("drkonqi"), cache.join("kcrash-metadata"), cache.join("abrt")]),
        Junk::Leftovers => steam_folder().iter().flat_map(|steam| steam::libraries(steam)).map(|library| {
            let files = steam::leftovers(&library).into_iter().map(|at| (clean::size(&at), at)).filter(|(size, _)| *size > 0);
            let changed = |at: &Path| fs::metadata(at).ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok();
            let files = files.map(|(size, at)| Clear { at: changed(&at).map_or(0, |at| at.as_secs()), path: at, size, folder: true, was: None }).collect();
            Pile { place: library, files, rules, fresh: false }
        }).collect(),
        Junk::Downloads => downloads().map(|at| clean::downloads(&at, now, rules).0).into_iter().collect(),
        Junk::Zips => downloads().map(|at| clean::downloads(&at, now, rules).1).into_iter().collect(),
    };
    Heap::of(junk, piles)
}

fn throw_away(path: &Path) -> Result<(), String> {
    if !path.is_absolute() || path.parent().is_none() { return Err("That can’t be removed".into()) }
    around::throw_away(path).map_err(|why| match why.kind() {
        std::io::ErrorKind::NotFound => "That’s not there any more".into(),
        std::io::ErrorKind::PermissionDenied => "That one isn’t yours to remove".into(),
        _ => "It wouldn’t go to the trash".into(),
    })
}

// ------------------------------------------------------------ what starts along

fn own_list() -> PathBuf { around::config().join("autostart") }

/// What starts when this person signs in, without what belongs to the desktop itself.
fn starting() -> Vec<(Place, Launcher)> {
    let (own, shared) = (own_list(), PathBuf::from("/etc/xdg/autostart"));
    let read = |at: &Path| fs::read_dir(at).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|end| end == "desktop")).filter_map(|path| around::launcher(&path)).collect::<Vec<_>>();
    let everyones = read(&shared);
    let mut all: Vec<(Place, Launcher)> = vec![];
    for mut one in read(&own) {
        // One of everyone's that was turned off here, or changed.
        let place = match everyones.iter().find(|other| other.id == one.id) {
            Some(other) => { let off = one.off; one = Launcher { off, ..other.clone() }; Place::Everyone }
            None => Place::Mine,
        };
        all.push((place, one));
    }
    for one in everyones { if !all.iter().any(|(_, known)| known.id == one.id) { all.push((Place::Everyone, one)) } }
    all.retain(|(place, one)| *place == Place::Mine || !one.hidden);
    all
}

/// Turns one line on or off and leaves the rest as it is.
fn switched(text: &str, on: bool) -> String {
    let mut all: Vec<&str> = text.lines().collect();
    let Some(head) = all.iter().position(|line| line.trim() == "[Desktop Entry]") else { return text.to_owned() };
    let end = all.iter().skip(head + 1).position(|line| line.starts_with('[')).map_or(all.len(), |at| head + 1 + at);
    let kept: Vec<&str> = all[head + 1..end].iter().copied().filter(|line| !["Hidden", "X-GNOME-Autostart-enabled"].contains(&line.split('=').next().unwrap_or_default().trim())).collect();
    all.splice(head + 1..end, [if on { "Hidden=false" } else { "Hidden=true" }].into_iter().chain(kept));
    all.join("\n") + "\n"
}

fn picture(icon: &str) -> Option<image::RgbaImage> {
    let (w, h, dots) = around::picture(icon, 64)?;
    image::RgbaImage::from_raw(w, h, dots)
}

/// What a program takes, with everything it started.
fn used(program: &str, running: &[around::Running]) -> Option<(u64, u64, u64)> {
    let path = around::program(program)?;
    let words = around::words(program);
    // Flatpaks all start the same program. Their name tells them apart.
    let name = words.iter().find(|word| path.ends_with("flatpak") && word.matches('.').count() >= 2);
    let own = |one: &around::Running| match name { Some(name) => one.words.iter().any(|word| word.contains(name.as_str())), None => one.program == path || one.words.first().is_some_and(|word| Path::new(word) == path) || one.words.get(1).is_some_and(|word| Path::new(word) == path) };
    let mut all: HashSet<u32> = running.iter().filter(|one| own(one)).map(|one| one.number).collect();
    loop {
        let before = all.len();
        all.extend(running.iter().filter(|one| all.contains(&one.by)).map(|one| one.number).collect::<Vec<_>>());
        if all.len() == before { break }
    }
    let mine = || running.iter().filter(|one| all.contains(&one.number));
    (!all.is_empty()).then(|| (mine().map(|one| one.busy).sum(), mine().map(|one| one.memory).sum(), mine().map(|one| one.since).max().unwrap_or(0)))
}

// ------------------------------------------------------------ apps

/// Who put an app here, and with that who can take it away again.
#[derive(Clone, Debug, PartialEq)]
enum From { Flatpak { name: String, mine: bool }, Snap(String), Debian(String), Rpm(String), Pacman(String) }

impl From {
    fn of(one: &Launcher) -> Option<Self> {
        let path = one.path.to_string_lossy();
        if path.contains("/flatpak/exports/") { return Some(Self::Flatpak { name: one.id.clone(), mine: one.path.starts_with(around::data()) }) }
        if path.starts_with("/var/lib/snapd/") { return Some(Self::Snap(one.id.split('_').next()?.to_owned())) }
        None
    }

    /// What removes it, and only it: each of these refuses when something else still needs it.
    fn order(&self) -> Vec<String> {
        let words: &[&str] = match self {
            Self::Flatpak { name, mine } => &["flatpak", "uninstall", if *mine { "--user" } else { "--system" }, "--noninteractive", "-y", name],
            Self::Snap(name) => &["pkexec", "snap", "remove", name],
            Self::Debian(name) => &["pkexec", "dpkg", "--remove", name],
            Self::Rpm(name) => &["pkexec", "rpm", "--erase", name],
            Self::Pacman(name) => &["pkexec", "pacman", "-R", "--noconfirm", name],
        };
        words.iter().map(|word| word.to_string()).collect()
    }
}

fn says(program: &str, words: &[&str]) -> Option<String> {
    around::find_program(program)?;
    let end = Command::new(program).args(words).env("LC_ALL", "C").stderr(std::process::Stdio::null()).stdin(std::process::Stdio::null()).output().ok()?;
    Some(String::from_utf8_lossy(&end.stdout).into_owned())
}

/// Which package each file came with, with its size in bytes, its version, who made it and since when it's here.
fn packages(files: &[&Path]) -> HashMap<PathBuf, (From, u64, String, u64)> {
    let mut all = HashMap::new();
    if files.is_empty() { return all }
    let names: Vec<String> = files.iter().map(|path| path.to_string_lossy().into_owned()).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    if around::find_program("dpkg-query").is_some() {
        let found = says("dpkg-query", &[&["-S"], &names[..]].concat()).unwrap_or_default();
        let owners: Vec<(&str, &str)> = found.lines().filter_map(|line| line.rsplit_once(": ")).filter(|(owner, _)| !owner.contains([',', ' '])).collect();
        let mut wanted: Vec<&str> = owners.iter().map(|(owner, _)| *owner).collect();
        wanted.sort();
        wanted.dedup();
        let about = says("dpkg-query", &[&["-W", "-f=${binary:Package}\t${Package}\t${Installed-Size}\t${Version}\t${Essential}\t${Priority}\n"], &wanted[..]].concat()).unwrap_or_default();
        for line in about.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            let [whole, name, size, version, essential, priority] = parts[..] else { continue };
            // What the system can't do without is never offered.
            if essential == "yes" || priority == "required" { continue }
            let since = [whole, name].iter().find_map(|name| fs::metadata(format!("/var/lib/dpkg/info/{name}.list")).ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |at| at.as_secs());
            for (_, file) in owners.iter().filter(|(owner, _)| *owner == whole || *owner == name) {
                all.insert(PathBuf::from(file), (From::Debian(whole.to_owned()), size.parse::<u64>().unwrap_or(0) * 1024, version.to_owned(), since));
            }
        }
    } else if around::find_program("rpm").is_some() {
        for file in files {
            let about = says("rpm", &["-qf", "--qf", "%{NAME}\t%{SIZE}\t%{VERSION}\t%{INSTALLTIME}\n", &file.to_string_lossy()]).unwrap_or_default();
            let parts: Vec<&str> = about.lines().next().unwrap_or_default().split('\t').collect();
            if let [name, size, version, since] = parts[..] { all.insert(file.to_path_buf(), (From::Rpm(name.into()), size.parse().unwrap_or(0), version.into(), since.parse().unwrap_or(0))); }
        }
    } else if around::find_program("pacman").is_some() {
        for file in files {
            let Some(name) = says("pacman", &["-Qqo", &file.to_string_lossy()]).and_then(|name| name.lines().next().map(str::to_owned)).filter(|name| !name.is_empty()) else { continue };
            // Its own notes have the size in bytes.
            let place = fs::read_dir("/var/lib/pacman/local").into_iter().flatten().flatten().map(|entry| entry.path().join("desc")).find_map(|path| fs::read_to_string(path).ok().filter(|text| text.contains(&format!("%NAME%\n{name}\n"))));
            let value = |key: &str| place.as_deref().and_then(|text| text.split(&format!("%{key}%\n")).nth(1)?.lines().next().map(str::to_owned)).unwrap_or_default();
            all.insert(file.to_path_buf(), (From::Pacman(name), value("SIZE").parse().unwrap_or(0), value("VERSION"), value("INSTALLDATE").parse().unwrap_or(0)));
        }
    }
    all
}

/// Every app in the menus that can be taken away again.
fn apps_here() -> Vec<App> {
    let shown: Vec<Launcher> = around::launchers().into_iter().filter(|one| !one.hidden && !one.kinds.split(';').any(|kind| kind == "Settings" || kind == "X-XFCE-SettingsDialog")).collect();
    let files: Vec<&Path> = shown.iter().filter(|one| From::of(one).is_none()).map(|one| one.path.as_path()).collect();
    let packages = packages(&files);
    let along = starting();
    let mut seen = HashSet::new();
    let mut all: Vec<App> = shown.iter().filter_map(|one| {
        let (from, size, version, since) = match From::of(one) {
            Some(from) => {
                let (size, since, version) = match &from {
                    From::Flatpak { name, mine } => {
                        let root = if *mine { around::data().join("flatpak") } else { "/var/lib/flatpak".into() }.join("app").join(name).join("current/active");
                        let real = root.canonicalize().ok();
                        (real.as_ref().map_or(0, |at| clean::size(at)), when(real.as_deref()), String::new())
                    }
                    From::Snap(name) => (fs::read_link(format!("/snap/{name}/current")).ok().and_then(|now| fs::metadata(format!("/var/lib/snapd/snaps/{name}_{}.snap", now.display())).ok()).map_or(0, |about| about.len()), when(Some(Path::new(&format!("/snap/{name}/current")))), String::new()),
                    _ => (0, 0, String::new()),
                };
                (from, size, version, since)
            }
            None => packages.get(&one.path)?.clone(),
        };
        // A package with several apps in it is there once: they'd all go together.
        if !seen.insert(format!("{from:?}")) { return None }
        let order = from.order();
        let program = around::program(&one.exec);
        let mine = matches!(&from, From::Flatpak { mine: true, .. });
        // The part before Debian's own number is what the app calls itself.
        let version = version.split_once(':').map_or(version.as_str(), |(_, rest)| rest).split(['-', '+', '~']).next().unwrap_or_default().to_owned();
        let boots = along.iter().filter(|(_, other)| other.id == one.id || program.is_some() && !matches!(from, From::Flatpak { .. }) && around::program(&other.exec) == program).map(|(place, other)| format!("{place:?}/{}", other.id)).collect();
        Some(App {
            place: if mine { apps::Place::Mine } else { apps::Place::Everyone }, key: one.id.clone(), name: one.name.clone(), maker: match from { From::Flatpak { .. } => "Flatpak", From::Snap(_) => "Snap", _ => "Package" }.into(),
            raw: apps::Raw { name: one.name.clone(), icon: one.icon.clone(), command: order.join("\n"), version, ..Default::default() },
            size, since, part: false, home: None, within: None, boots, boots_known: true, picture: picture(&one.icon).map(Arc::new),
        })
    }).collect();
    all.sort_by_key(|app| app.name.to_lowercase());
    all
}

fn when(path: Option<&Path>) -> u64 { path.and_then(|path| fs::metadata(path).ok()?.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |at| at.as_secs()) }

/// What an app keeps in this person's folders. Only what has its very name, as anything else could be another's.
fn data_of(app: &App) -> Option<Left> {
    let home = around::home();
    let mut names: Vec<String> = vec![app.key.clone()];
    if let Some(last) = app.raw.command.lines().last() { names.push(last.split(':').next().unwrap_or(last).to_owned()) }
    names.retain(|name| name.len() >= 3 && !name.contains('/') && !["Desktop", "default", "share", "applications", "autostart"].contains(&name.as_str()));
    let mut places: Vec<PathBuf> = vec![home.join(".var/app").join(&app.key)];
    for name in &names { places.extend([around::config().join(name), around::data().join(name), around::cache().join(name)]) }
    let mut seen = HashSet::new();
    places.retain(|place| seen.insert(place.clone()) && fs::symlink_metadata(place).is_ok_and(|about| about.is_dir()));
    (!places.is_empty()).then(|| Left { kind: Kind::Data, size: places.iter().map(|place| clean::size(place)).sum(), places })
}

fn start_entry(app: &App) -> Option<Left> {
    let places: Vec<PathBuf> = app.boots.iter().filter_map(|id| id.strip_prefix("Mine/")).map(|id| own_list().join(format!("{id}.desktop"))).filter(|path| path.is_file()).collect();
    (!places.is_empty()).then_some(Left { kind: Kind::Startup, size: 0, places })
}

fn is_there(app: &App) -> bool { around::launchers().iter().any(|one| one.id == app.key) }

fn all_left(app: &App) -> Vec<Left> { [start_entry(app), data_of(app)].into_iter().flatten().collect() }

fn copy(pc: &Real, item: &Item, to: &To, days: Option<u32>, sure: bool, progress: &Progress) -> Result<Done, Trouble> {
    let Some(free) = pc.room(to) else { return Err(Trouble::Away) };
    let is_there = |from: &PathBuf| match to { To::Drive(letter) => letter_of(from) == Some(*letter), To::Folder { .. } => to.has(from) };
    if item.from.iter().any(is_there) { return Err(Trouble::Same) }
    let home = pc.copies_folder(item, to);
    if !sure && item.copies > 0 && !home.parent().is_some_and(Path::is_dir) { return Err(Trouble::Away) }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs();
    let at = now as i64 + pc.ahead(now);
    let is_drive = matches!(to, To::Drive(_));
    let make = |free| if is_drive { backup::copy(&item.from, &home, at, days, free, progress) } else { apart::copy(&item.from, &home, at, days, free, progress) };
    let end = make(Some(free));
    if end == Err(Trouble::Full) && days.is_some_and(|days| if is_drive { backup::make_room(&home, at, days) } else { apart::make_room(&home, at, days) }) { return make(pc.room(to)) }
    end
}

// ------------------------------------------------------------ settings of the desktop

/// Its own pages with settings, as they're called there. What's found is kept for as long as the program runs, so each is made once.
fn settings() -> Vec<Thing> {
    static KNOWN: Mutex<BTreeMap<PathBuf, &'static str>> = Mutex::new(BTreeMap::new());
    let mut known = KNOWN.lock().unwrap();
    let is_page = |one: &Launcher| one.kinds.split(';').any(|kind| ["Settings", "X-XFCE-SettingsDialog", "X-GNOME-Settings-Panel"].contains(&kind)) || one.exec.contains("gnome-control-center ");
    let found = around::launchers().into_iter().filter(|one| is_page(one) && one.path.to_str().is_some());
    found.map(|one| {
        let page = *known.entry(one.path.clone()).or_insert_with(|| Box::leak(one.path.to_string_lossy().into_owned().into_boxed_str()));
        Thing::new(one.name, "Settings", Target::Page(page))
    }).collect()
}

fn run(path: &Path) -> bool { around::launcher(path).is_some_and(|one| around::launch(&one).is_ok()) }

impl Machine for Real {
    fn apps(&self) -> Vec<App> { apps_here() }

    fn remove_app(&self, app: &App) -> Ended {
        let Some(now) = apps_here().into_iter().find(|one| one.id() == app.id() && one.raw.command == app.raw.command) else { return Ended::Failed("That’s not there any more".into()) };
        let order: Vec<&str> = now.raw.command.lines().collect();
        let Some((program, words)) = order.split_first() else { return Ended::Failed("That can’t be removed".into()) };
        let end = Command::new(program).args(words).env("LC_ALL", "C").stdin(std::process::Stdio::null()).output();
        let trace = Trace::made_up(&now);
        match end {
            Err(_) => Ended::Failed(format!("{program} is missing")),
            Ok(_) if !is_there(&now) => Ended::Gone(Box::new(trace), all_left(&now)),
            // Nobody gave the password, or there's no window to ask for it.
            Ok(end) if *program == "pkexec" && matches!(end.status.code(), Some(126 | 127)) => Ended::Still(Box::new(trace)),
            Ok(end) => {
                let why = String::from_utf8_lossy(&end.stderr).to_lowercase();
                if ["depend", "required by", "needed by"].iter().any(|word| why.contains(word)) { Ended::Failed(format!("Something else needs {}", now.name)) } else { Ended::Still(Box::new(trace)) }
            }
        }
    }

    fn whole_of(&self, app: &App) -> Vec<Left> {
        let program = Left { kind: Kind::Program, size: app.size, places: vec![] };
        [Some(program), data_of(app)].into_iter().flatten().collect()
    }

    fn left_of(&self, trace: &Trace) -> Vec<Left> { all_left(&trace.app) }

    fn clear_left(&self, trace: &Trace, agreed: &[Left]) -> Vec<(Kind, u64, Result<(), String>)> {
        if is_there(&trace.app) { return agreed.iter().map(|left| (left.kind, left.size, Err(format!("{} is back", trace.app.name)))).collect() }
        let now = all_left(&trace.app);
        agreed.iter().map(|left| {
            let still: Vec<&PathBuf> = now.iter().filter(|other| other.kind == left.kind).flat_map(|other| &other.places).filter(|path| left.places.contains(path)).collect();
            (left.kind, left.size, still.into_iter().map(|path| throw_away(path)).fold(Ok(()), |sum: Result<(), String>, end| sum.and(end)))
        }).collect()
    }

    fn drives(&self, usb: bool) -> Vec<Space> { spaces(usb) }

    fn look(&self, letter: char, speed: Speed, progress: &Progress) -> Option<Drive> {
        let helpers = speed.helpers(std::thread::available_parallelism().map_or(4, |n| n.get()));
        let mut drive = scan::drive(&root(letter), helpers, progress)?;
        if let Some(space) = self.drives(true).into_iter().find(|space| space.letter == letter) { drive.settle(space.used()) }
        Some(drive)
    }

    fn games(&self) -> Vec<Game> {
        // What Steam needs for itself is listed there like a game.
        let tool = |game: &Game| game.name.starts_with("Proton ") || game.name.starts_with("Steam Linux Runtime") || game.name.starts_with("Steamworks Common");
        steam_folder().iter().flat_map(|steam| steam::libraries(steam)).flat_map(|library| steam::games(&library)).filter(|game| !tool(game)).collect()
    }

    fn art(&self, app: u32) -> Option<image::RgbaImage> {
        let open = |path: PathBuf| image::load_from_memory(&fs::read(path).ok()?).ok().map(image::DynamicImage::into_rgba8);
        steam::banners(&steam_folder()?, app).into_iter().filter_map(open).find(|art| !crate::crop::Columns::of(art).is_empty())
    }

    fn heaps(&self, rules: Rules) -> Vec<Heap> {
        std::thread::scope(|scope| Junk::ALL.map(|junk| scope.spawn(move || heap(junk, rules))).into_iter().map(|one| one.join().expect("only looks")).collect())
    }

    fn starts(&self, weights: &HashMap<String, Weight>) -> Vec<Start> {
        let running = around::running();
        let mut all: Vec<Start> = starting().into_iter().map(|(place, one)| {
            let mut start = Start { place, on: !one.off, name: one.name.clone(), key: one.id.clone(), weight: None, picture: picture(&one.icon).map(Arc::new) };
            start.weight = weights.get(&start.id()).copied().or_else(|| used(&one.exec, &running).map(|(_, memory, _)| startup::guess(memory)));
            start
        }).collect();
        startup::sort(&mut all);
        all
    }

    fn weigh(&self) -> HashMap<String, Weight> {
        let running = around::running();
        starting().into_iter().filter_map(|(place, one)| {
            let (busy, _, since) = used(&one.exec, &running)?;
            Some((format!("{place:?}/{}", one.id), startup::measured(busy, since)?))
        }).collect()
    }

    fn show(&self, path: &Path) { popup::platform::show_in_folder(path) }

    fn windows_page(&self, address: &str) {
        // The page that's about the same, on the desktop that's here.
        let wanted: &[&str] = if address.contains("startup") { &["xfce-session-settings", "xfce4-session-settings", "kcm_autostart", "org.gnome.tweaks", "gnome-session-properties", "lxqt-config-session", "cinnamon-settings-startup", "mate-session-properties"] } else { &["org.gnome.DiskUtility", "org.gnome.baobab", "org.kde.filelight", "org.kde.partitionmanager", "gnome-disks", "mate-disk-usage-analyzer"] };
        let all = around::launchers();
        let any = ["org.gnome.Settings", "systemsettings", "xfce-settings-manager", "cinnamon-settings", "lxqt-config", "matecc"];
        if let Some(one) = wanted.iter().chain(&any).find_map(|id| all.iter().find(|one| one.id == *id)) { let _ = around::launch(one); }
    }

    fn may_start_along(&self) -> bool { true }

    fn things(&self) -> Vec<Thing> {
        let mut things: Vec<Thing> = self.games().into_iter().map(|game| Thing::new(game.name, "Game", Target::Game(game.app))).collect();
        let pages = settings();
        for one in around::launchers().into_iter().filter(|one| !one.hidden) {
            if things.iter().any(|known| known.name.eq_ignore_ascii_case(&one.name)) || pages.iter().any(|page| page.target.id() == one.path.to_string_lossy()) { continue }
            things.push(Thing::new(one.name, "App", Target::Shortcut(one.path)));
        }
        things.extend(pages);
        things
    }

    fn files(&self, everywhere: bool, stop: &AtomicBool) -> Files {
        let mut roots = vec![around::home()];
        for name in ["DOCUMENTS", "DOWNLOAD", "DESKTOP", "PICTURES", "VIDEOS", "MUSIC"] {
            if let Some(path) = around::own_folder(name).filter(|path| !roots.iter().any(|root| path.starts_with(root))) { roots.push(path) }
        }
        if everywhere { roots.extend(self.drives(false).iter().map(|space| root(space.letter))) }
        find::files(&roots, if everywhere { 2_000_000 } else { 1_000_000 }, stop)
    }

    fn face(&self, target: &Target) -> Option<image::RgbaImage> {
        match target {
            Target::Game(app) => self.art(*app),
            Target::Shortcut(path) => picture(&around::launcher(path)?.icon),
            _ => None,
        }
    }

    fn open(&self, target: &Target) -> Result<(), String> {
        if target.path().is_some_and(|path| !path.exists()) { return Err("That’s not there any more".into()) }
        let done = match target {
            Target::Shortcut(path) => run(path),
            Target::Page(page) => run(Path::new(page)),
            Target::File(path) | Target::Folder(path) => popup::platform::give(path.as_os_str()),
            Target::Game(app) => popup::platform::give(format!("steam://rungameid/{app}").as_ref()),
            Target::Store(_) => false,
        };
        done.then_some(()).ok_or_else(|| "That couldn’t be opened".into())
    }

    fn ahead(&self, now: u64) -> i64 { popup::careful::ahead_of_utc(now) }

    fn offers(&self) -> Vec<Offer> {
        let documents = around::own_folder("DOCUMENTS");
        let places = Places { documents: documents.clone(), saved_games: None, roaming: Some(around::config()), local: Some(around::data()), local_low: Some(around::config().join("unity3d")).filter(|at| at.is_dir()), steam: steam_folder() };
        let mut all = saves::find(&places, &self.games());
        for (name, path) in [("Documents", documents), ("Pictures", around::own_folder("PICTURES")), ("Desktop", around::own_folder("DESKTOP")), ("Videos", around::own_folder("VIDEOS")), ("Music", around::own_folder("MUSIC"))] {
            let Some(path) = path else { continue };
            let size = backup::size(&path);
            if size > 0 { all.push(Offer { name: name.into(), app: None, game: false, from: vec![path], size }) }
        }
        all
    }

    fn pick_folder(&self) -> Option<PathBuf> { around::pick("Pick a folder", true, &[]) }

    fn pc(&self) -> String { fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(|| "PC".into()) }

    fn kit_place(&self) -> Option<To> {
        let settings = fs::read(around::data().join("Kit/settings.json")).ok()?;
        To::of_kit(&serde_json::from_slice(&settings).ok()?)
    }

    fn room(&self, to: &To) -> Option<u64> {
        match to {
            To::Drive(letter) => self.drives(true).into_iter().find(|space| space.letter == *letter).map(|space| space.free),
            To::Folder { path, .. } => path.is_dir().then(|| around::space(path).map_or(u64::MAX, |(free, _)| free)),
        }
    }

    fn copies(&self, item: &Item, to: &To) -> Vec<Copy> {
        let home = self.copies_folder(item, to);
        match to { To::Drive(_) => backup::copies(&home), To::Folder { .. } => apart::copies(&home) }
    }

    fn has_anothers(&self, folder: &str, to: &To, from: &[PathBuf]) -> bool { backup::is_anothers(&to.all(&self.pc()).join(folder), from) }

    fn copy(&self, item: &Item, to: &To, days: u32, sure: bool, progress: &Progress) -> Result<Done, Trouble> { copy(self, item, to, Some(days), sure, progress) }

    fn go_back(&self, item: &Item, chosen: &Copy, to: &To) -> Result<(), String> {
        match copy(self, item, to, None, true, &Progress::default()) {
            Err(Trouble::Gone) => {}
            Ok(done) if done.missed == 0 => {}
            Ok(_) | Err(Trouble::Missed(_)) => return Err(format!("Close {} first", item.name)),
            Err(Trouble::Full) => return Err(format!("{} is full", to.name())),
            Err(Trouble::Away) => return Err(to.away()),
            Err(Trouble::Same) => return Err(format!("It’s {}", to.same())),
            Err(Trouble::Failed(why)) => return Err(why),
        }
        let mut away = |path: &Path| throw_away(path);
        let away: Option<&mut dyn FnMut(&Path) -> Result<(), String>> = if item.game { Some(&mut away) } else { None };
        match to {
            To::Drive(_) => backup::restore(&chosen.path, &item.from, away),
            To::Folder { .. } => apart::restore(&self.copies_folder(item, to), chosen.at, &item.from, away),
        }.map(|_| ())
    }

    fn rest(&self) { popup::platform::give_memory_back() }

    fn clear(&self, heap: &Heap) -> Result<u64, String> {
        match heap.junk {
            Junk::Bin => {
                let places = around::trashes();
                Ok(heap.piles.iter().filter(|pile| places.contains(&pile.place)).flat_map(|pile| pile.files.iter().map(|item| {
                    let agreed = Thrown { path: item.path.clone(), was: item.was.clone().unwrap_or_default(), at: item.at };
                    if around::remove_thrown(&pile.place, &agreed) { item.size } else { 0 }
                })).sum())
            }
            junk if junk.safe() => Ok(heap.piles.iter().map(|pile| clean::clear(pile, SystemTime::now())).sum()),
            junk => {
                let rules = heap.piles.first().map(|pile| pile.rules).unwrap_or_default();
                Ok(clean::still(&heap.piles, &self::heap(junk, rules).piles).into_iter().filter(|item| throw_away(&item.path).is_ok()).map(|item| item.size).sum())
            }
        }
    }

    fn recycle(&self, path: &Path) -> Result<(), String> { throw_away(path) }

    fn uninstall(&self, app: Option<u32>) {
        if let Some(app) = app { popup::platform::give(format!("steam://uninstall/{app}").as_ref()); return }
        let all = around::launchers();
        let shops = ["org.gnome.Software", "org.kde.discover", "snap-store_snap-store", "software-center", "pamac-manager", "mintinstall", "synaptic"];
        if let Some(one) = shops.iter().find_map(|id| all.iter().find(|one| one.id == *id)) { let _ = around::launch(one); }
    }

    fn set_start(&self, start: &Start, on: bool) -> Result<(), String> {
        let one = starting().into_iter().find(|(place, one)| *place == start.place && one.id == start.key).ok_or("That’s not there any more")?.1;
        // Everyone's stays as it is: a copy in this person's own list is what counts for them.
        let own = own_list().join(format!("{}.desktop", start.key));
        let text = fs::read_to_string(if own.is_file() { &own } else { &one.path }).map_err(|_| "That couldn’t be read")?;
        fs::create_dir_all(own_list()).map_err(|_| "That couldn’t be written down")?;
        crate::disk::write(&own, switched(&text, on).as_bytes()).map_err(|_| "That couldn’t be written down".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_one_off_leaves_the_rest_as_it_was() {
        let text = "[Desktop Entry]\nName=A\nHidden=false\nX-GNOME-Autostart-enabled=true\nExec=a\n\n[Desktop Action x]\nHidden=odd\n";
        assert_eq!(switched(text, false), "[Desktop Entry]\nHidden=true\nName=A\nExec=a\n\n[Desktop Action x]\nHidden=odd\n");
        assert_eq!(switched(&switched(text, false), true).lines().nth(1), Some("Hidden=false"));
    }

    #[test]
    fn an_app_is_removed_by_whoever_put_it_here_and_nothing_else_goes_along() {
        let one = |path: &str, id: &str| Launcher { path: path.into(), id: id.into(), ..Default::default() };
        assert_eq!(From::of(&one("/var/lib/flatpak/exports/share/applications/org.a.B.desktop", "org.a.B")).unwrap().order(), ["flatpak", "uninstall", "--system", "--noninteractive", "-y", "org.a.B"]);
        assert_eq!(From::of(&one("/var/lib/snapd/desktop/applications/firefox_firefox.desktop", "firefox_firefox")), Some(From::Snap("firefox".into())));
        assert_eq!(From::Debian("vlc".into()).order(), ["pkexec", "dpkg", "--remove", "vlc"]);
    }
}
