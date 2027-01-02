//! What's around an app on Linux: whose folders are where, which apps there are and their logos, the trash, the drives, and what runs.

use std::{
    collections::{HashMap, HashSet},
    ffi::CString,
    fs, io,
    os::unix::{ffi::OsStrExt, fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::OnceLock,
};

fn folder(name: &str) -> Option<PathBuf> { std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute()) }

pub fn home() -> PathBuf { folder("HOME").unwrap_or_else(|| "/".into()) }
pub fn config() -> PathBuf { folder("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config")) }
pub fn data() -> PathBuf { folder("XDG_DATA_HOME").unwrap_or_else(|| home().join(".local/share")) }
pub fn cache() -> PathBuf { folder("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache")) }

/// Where everyone's things are, this person's own first.
pub fn shares() -> Vec<PathBuf> {
    let listed = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let mut all = vec![data(), data().join("flatpak/exports/share")];
    all.extend(listed.split(':').filter(|place| place.starts_with('/')).map(PathBuf::from));
    all.extend(["/usr/local/share", "/usr/share", "/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"].map(PathBuf::from));
    let mut seen = HashSet::new();
    all.retain(|place| seen.insert(place.clone()) && place.is_dir());
    all
}

/// One of someone's own folders, in whichever language it's named: DOCUMENTS, DOWNLOAD, PICTURES, VIDEOS, MUSIC or DESKTOP.
pub fn own_folder(name: &str) -> Option<PathBuf> {
    let usual = match name { "DOCUMENTS" => "Documents", "DOWNLOAD" => "Downloads", "PICTURES" => "Pictures", "VIDEOS" => "Videos", "MUSIC" => "Music", _ => "Desktop" };
    let list = fs::read_to_string(config().join("user-dirs.dirs")).unwrap_or_default();
    let written = list.lines().find_map(|line| line.trim().strip_prefix(&format!("XDG_{name}_DIR="))).map(|place| place.trim_matches('"').to_owned());
    let place = match written {
        Some(place) => place.strip_prefix("$HOME").map(|below| home().join(below.trim_start_matches('/'))).unwrap_or_else(|| place.into()),
        None => home().join(usual),
    };
    // One that isn't wanted is written down as the home folder itself.
    (place.is_dir() && place != home()).then_some(place)
}

// ------------------------------------------------------------ apps

/// An app as the menus of Linux have it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launcher {
    /// The name of its file, without the ending.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub exec: String,
    pub icon: String,
    pub class: String,
    pub kinds: String,
    /// Not in the menus.
    pub hidden: bool,
    /// Turned off, or meant for other desktops.
    pub off: bool,
    pub terminal: bool,
    pub folder: String,
}

/// Reads one. None for what isn't an app.
pub fn launcher(path: &Path) -> Option<Launcher> {
    let text = fs::read_to_string(path).ok()?;
    let mut all: HashMap<&str, &str> = HashMap::new();
    for line in text.lines().skip_while(|line| line.trim() != "[Desktop Entry]").skip(1).take_while(|line| !line.starts_with('[')) {
        if let Some((key, value)) = line.split_once('=') && !key.starts_with('#') { all.entry(key.trim()).or_insert(value.trim()); }
    }
    if all.get("Type").is_some_and(|kind| *kind != "Application") { return None }
    let yes = |key: &str| all.get(key).is_some_and(|value| value.eq_ignore_ascii_case("true"));
    let get = |key: &str| all.get(key).copied().unwrap_or_default().to_owned();
    let desktops = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let mine = |list: &str| list.split(';').any(|one| !one.is_empty() && desktops.split(':').any(|own| own.eq_ignore_ascii_case(one)));
    let elsewhere = all.get("OnlyShowIn").is_some_and(|list| !mine(list)) || all.get("NotShowIn").is_some_and(|list| mine(list));
    let missing = all.get("TryExec").is_some_and(|program| !program.is_empty() && find_program(program).is_none());
    // Its name in the language that's in use, if it has one.
    let language = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty())).unwrap_or_default();
    let whole = language.split(['.', '@']).next().unwrap_or_default().to_owned();
    let short = whole.split('_').next().unwrap_or_default().to_owned();
    let name = [&whole, &short].iter().find_map(|one| all.get(format!("Name[{one}]").as_str())).or_else(|| all.get("Name")).copied().unwrap_or_default().to_owned();
    if name.is_empty() { return None }
    Some(Launcher {
        id: path.file_stem()?.to_string_lossy().into_owned(), path: path.to_owned(), name, exec: get("Exec"), icon: get("Icon"), class: get("StartupWMClass"), kinds: get("Categories"),
        hidden: yes("NoDisplay") || elsewhere || missing, off: yes("Hidden") || all.get("X-GNOME-Autostart-enabled").is_some_and(|value| value.eq_ignore_ascii_case("false")),
        terminal: yes("Terminal"), folder: get("Path"),
    })
}

/// Every app there is, also those that don't show in the menus. Someone's own comes before everyone's with the same name.
pub fn launchers() -> Vec<Launcher> {
    let (mut all, mut seen) = (vec![], HashSet::new());
    for share in shares() {
        let root = share.join("applications");
        let mut left = vec![root.clone()];
        while let Some(at) = left.pop() {
            for entry in fs::read_dir(&at).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() { left.push(path); continue }
                if path.extension().is_none_or(|end| end != "desktop") { continue }
                let id = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('/', "-");
                if !seen.insert(id.clone()) { continue }
                if let Some(mut one) = launcher(&path) && !one.off {
                    one.id = id.trim_end_matches(".desktop").to_owned();
                    all.push(one);
                }
            }
        }
    }
    all.sort_by_key(|one| one.name.to_lowercase());
    all
}

/// The launcher of the program at this path, or the one that goes by this name, such as `org.mozilla.firefox`. It knows the program's real
/// name and its logo.
pub fn launcher_of(path: &str, id: Option<&str>) -> Option<Launcher> {
    static ALL: std::sync::Mutex<Option<(std::time::Instant, Vec<Launcher>)>> = std::sync::Mutex::new(None);
    let mut all = ALL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if all.as_ref().is_none_or(|(then, _)| then.elapsed() > std::time::Duration::from_secs(60)) {
        *all = Some((std::time::Instant::now(), launchers()));
    }
    let all = &all.as_ref()?.1;
    let bare = |id: &str| id.trim_end_matches(".desktop").to_lowercase();
    if let Some(one) = id.filter(|id| !id.is_empty()).and_then(|id| all.iter().find(|one| bare(&one.id) == bare(id))) {
        return Some(one.clone());
    }
    let file = Path::new(path).file_name()?;
    let really = |one: &&Launcher| program(&one.exec).and_then(|found| found.canonicalize().ok()).is_some_and(|found| found == Path::new(path));
    all.iter().find(really).or_else(|| all.iter().find(|one| program(&one.exec).is_some_and(|found| found.file_name() == Some(file)))).cloned()
}

pub fn find_program(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') { return Some(PathBuf::from(name)).filter(|path| path.is_file()) }
    std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".into()).split(':').map(|place| Path::new(place).join(name)).find(|path| path.is_file())
}

/// A line that starts a program, in its parts, with the files it would be given left out.
pub fn words(line: &str) -> Vec<String> {
    let (mut all, mut now, mut quoted, mut some, mut letters) = (vec![], String::new(), false, false, line.chars().peekable());
    while let Some(letter) = letters.next() {
        match letter {
            '"' => (quoted, some) = (!quoted, true),
            '\\' => now.extend(letters.next()),
            '%' => if letters.next() == Some('%') { now.push('%') },
            ' ' | '\t' if !quoted => if some || !now.is_empty() { all.push(std::mem::take(&mut now)); some = false },
            letter => now.push(letter),
        }
    }
    if some || !now.is_empty() { all.push(now) }
    all.retain(|word| !word.starts_with("@@"));
    all
}

/// The program that a line is really about, past `env` and what's set before it.
pub fn program(line: &str) -> Option<PathBuf> {
    let words = words(line);
    let first = words.iter().find(|word| *word != "env" && !word.ends_with("/env") && !word.contains('=') && !word.starts_with('-'))?;
    find_program(first).map(|path| path.canonicalize().unwrap_or(path))
}

/// Starts it by itself, so it stays when this one goes.
pub fn start(words: &[String], folder: Option<&Path>) -> io::Result<u32> {
    let (first, rest) = words.split_first().ok_or(io::ErrorKind::NotFound)?;
    let mut order = Command::new(first);
    order.env_remove(crate::desk::SIZED);
    order.args(rest).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(folder) = folder.filter(|folder| folder.is_dir()) { order.current_dir(folder); }
    unsafe { order.pre_exec(|| { libc::setsid(); Ok(()) }) };
    let mut child = order.spawn()?;
    let number = child.id();
    std::thread::spawn(move || child.wait());
    Ok(number)
}

pub fn launch(one: &Launcher) -> io::Result<u32> {
    let mut words = words(&one.exec);
    if one.terminal {
        let own = ["x-terminal-emulator", "xfce4-terminal", "konsole", "gnome-terminal", "kgx", "xterm"].iter().find(|name| find_program(name).is_some()).ok_or(io::ErrorKind::NotFound)?;
        words.splice(0..0, [own.to_string(), if *own == "gnome-terminal" || *own == "kgx" { "--" } else { "-e" }.to_owned()]);
    }
    start(&words, Some(Path::new(&one.folder)).filter(|_| !one.folder.is_empty()))
}

// ------------------------------------------------------------ logos

fn themes() -> &'static Vec<PathBuf> {
    static ALL: OnceLock<Vec<PathBuf>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut names: Vec<String> = vec![];
        let ask = |program: &str, words: &[&str]| Command::new(program).args(words).output().ok().filter(|end| end.status.success()).map(|end| String::from_utf8_lossy(&end.stdout).trim().trim_matches('\'').to_owned()).filter(|name| !name.is_empty() && !name.contains('/'));
        names.extend(ask("gsettings", &["get", "org.gnome.desktop.interface", "icon-theme"]));
        names.extend(ask("xfconf-query", &["-c", "xsettings", "-p", "/Net/IconThemeName"]));
        let kde = fs::read_to_string(config().join("kdeglobals")).unwrap_or_default();
        names.extend(kde.lines().skip_while(|line| *line != "[Icons]").find_map(|line| line.strip_prefix("Theme=")).map(str::to_owned));
        let roots: Vec<PathBuf> = [home().join(".icons")].into_iter().chain(shares().into_iter().map(|share| share.join("icons"))).collect();
        // Each says which ones come after it.
        let mut at = 0;
        while at < names.len() && at < 12 {
            let more = roots.iter().find_map(|root| fs::read_to_string(root.join(&names[at]).join("index.theme")).ok());
            let more: Vec<String> = more.as_deref().unwrap_or_default().lines().find_map(|line| line.strip_prefix("Inherits=")).unwrap_or_default().split(',').map(|name| name.trim().to_owned()).collect();
            for name in more { if !name.is_empty() && !names.contains(&name) { names.push(name) } }
            at += 1;
        }
        for usual in ["hicolor", "breeze", "Adwaita"] { if !names.iter().any(|name| name == usual) { names.push(usual.into()) } }
        names.iter().flat_map(|name| roots.iter().map(move |root| root.join(name))).filter(|place| place.is_dir()).collect()
    })
}

/// Every folder of a theme with logos in it, the best sizes first.
fn sizes(theme: &Path) -> Vec<PathBuf> {
    static KNOWN: OnceLock<std::sync::Mutex<HashMap<PathBuf, Vec<PathBuf>>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    if let Some(all) = known.lock().unwrap().get(theme) { return all.clone() }
    let mut all: Vec<(u32, PathBuf)> = vec![];
    for one in fs::read_dir(theme).into_iter().flatten().flatten().filter(|one| one.path().is_dir()) {
        for two in fs::read_dir(one.path()).into_iter().flatten().flatten().filter(|two| two.path().is_dir()) {
            let place = two.path();
            let words = format!("{}/{}", one.file_name().to_string_lossy(), two.file_name().to_string_lossy());
            let size = words.split(['/', 'x', '@']).find_map(|word| word.parse::<u32>().ok());
            // 64 is about what's drawn. Smaller ones get blurred, and much bigger ones only take longer.
            let worth = match size { None if words.contains("scalable") => 1, Some(64) => 0, Some(128) => 2, Some(96) => 2, Some(48) => 3, Some(256) => 4, Some(size) if size > 64 => 5, Some(size) => 100 - size.min(90), None => 200 };
            all.push((worth, place));
        }
    }
    all.sort();
    let all: Vec<PathBuf> = all.into_iter().map(|(_, place)| place).collect();
    known.lock().unwrap().insert(theme.to_owned(), all.clone());
    all
}

/// Where a logo's picture is: a PNG or an SVG.
pub fn logo(name: &str) -> Option<PathBuf> {
    if name.is_empty() { return None }
    if name.starts_with('/') { return Some(PathBuf::from(name)).filter(|path| path.is_file()) }
    let name = name.trim_end_matches(".png").trim_end_matches(".svg").trim_end_matches(".xpm");
    let at = |place: &Path| ["png", "svg"].iter().map(|end| place.join(format!("{name}.{end}"))).find(|path| path.is_file());
    themes().iter().flat_map(|theme| sizes(theme)).find_map(|place| at(&place)).or_else(|| shares().iter().find_map(|share| at(&share.join("pixmaps")).or_else(|| at(&share.join("icons")))))
}

/// Draws it, at most `most` wide: how wide and high it is, and its dots.
pub fn picture(name: &str, most: u32) -> Option<(u32, u32, Vec<u8>)> {
    let path = logo(name)?;
    let bytes = fs::read(&path).ok()?;
    if path.extension().is_some_and(|end| end.eq_ignore_ascii_case("svg")) {
        let tree = resvg::usvg::Tree::from_data(&bytes, &resvg::usvg::Options::default()).ok()?;
        let whole = tree.size();
        let by = most as f32 / whole.width().max(whole.height());
        let (w, h) = ((whole.width() * by).round().max(1.0) as u32, (whole.height() * by).round().max(1.0) as u32);
        let mut map = resvg::tiny_skia::Pixmap::new(w, h)?;
        resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(by, by), &mut map.as_mut());
        // Some only hold things that can't be drawn here, such as letters: then it's as good as not there.
        if map.pixels().iter().all(|dot| dot.alpha() == 0) { return None }
        let dots = map.pixels().iter().flat_map(|dot| { let dot = dot.demultiply(); [dot.red(), dot.green(), dot.blue(), dot.alpha()] }).collect();
        return Some((w, h, dots));
    }
    let map = resvg::tiny_skia::Pixmap::decode_png(&bytes).ok()?;
    let dots = map.pixels().iter().flat_map(|dot| { let dot = dot.demultiply(); [dot.red(), dot.green(), dot.blue(), dot.alpha()] }).collect();
    Some((map.width(), map.height(), dots))
}

// ------------------------------------------------------------ the trash

fn device(path: &Path) -> Option<u64> { fs::symlink_metadata(path).ok().map(|about| about.dev()) }

fn number() -> u32 { unsafe { libc::getuid() } }

/// The top of the drive that something is on.
fn top(path: &Path) -> Option<PathBuf> {
    let own = device(path)?;
    path.ancestors().take_while(|at| device(at) == Some(own)).last().map(Path::to_owned)
}

/// A folder that's really one, belongs to this person, and isn't a link to somewhere else.
fn is_mine(path: &Path) -> bool { fs::symlink_metadata(path).is_ok_and(|about| about.is_dir() && about.uid() == number()) }

/// Every trash of this person: the one at home, and one on each other drive that has one.
pub fn trashes() -> Vec<PathBuf> {
    let mut all = vec![data().join("Trash")];
    for disk in disks() {
        all.push(disk.at.join(format!(".Trash-{}", number())));
        all.push(disk.at.join(".Trash").join(number().to_string()));
    }
    let mut seen = HashSet::new();
    all.retain(|place| is_mine(place) && place.canonicalize().is_ok_and(|real| seen.insert(real)));
    all
}

fn escaped(path: &Path) -> String {
    path.as_os_str().as_bytes().iter().map(|byte| if byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte) { (*byte as char).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn plain(words: &str) -> PathBuf {
    let (bytes, mut all, mut at) = (words.as_bytes(), vec![], 0);
    while at < bytes.len() {
        let code = (bytes[at] == b'%').then(|| words.get(at + 1..at + 3).and_then(|two| u8::from_str_radix(two, 16).ok())).flatten();
        all.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    PathBuf::from(std::ffi::OsStr::from_bytes(&all))
}

/// Moves it to the trash, the way every file manager on Linux does, so any of them can put it back. It's never copied or deleted: if it
/// can't be moved there as it is, it stays.
pub fn throw_away(path: &Path) -> io::Result<()> {
    let about = fs::symlink_metadata(path)?;
    let (Some(name), Some(parent)) = (path.file_name(), path.parent()) else { return Err(io::ErrorKind::InvalidInput.into()) };
    // Where it really is, but a link itself goes, not what it leads to.
    let real = parent.canonicalize()?.join(name);
    if real == home() || home().starts_with(&real) { return Err(io::ErrorKind::InvalidInput.into()) }
    fs::create_dir_all(data())?;
    let (trash, known) = if device(&data()) == Some(about.dev()) { (data().join("Trash"), real.clone()) } else {
        let top = top(&real).filter(|top| *top != real).ok_or(io::ErrorKind::InvalidInput)?;
        let below = real.strip_prefix(&top).map_err(|_| io::ErrorKind::InvalidInput)?.to_owned();
        let shared = top.join(".Trash");
        // A shared one only counts if nobody can take what others put there.
        let fits = fs::symlink_metadata(&shared).is_ok_and(|about| about.is_dir() && about.mode() & 0o1000 != 0);
        (if fits { shared.join(number().to_string()) } else { top.join(format!(".Trash-{}", number())) }, below)
    };
    for place in [trash.clone(), trash.join("files"), trash.join("info")] {
        if !place.is_dir() { fs::create_dir_all(&place)?; fs::set_permissions(&place, std::os::unix::fs::PermissionsExt::from_mode(0o700))?; }
        if !is_mine(&place) { return Err(io::ErrorKind::PermissionDenied.into()) }
    }
    let plain_name = name.to_string_lossy().into_owned();
    let (stem, end) = match plain_name.rfind('.').filter(|at| *at > 0) { Some(at) => plain_name.split_at(at), None => (plain_name.as_str(), "") };
    for nth in 1..10_000 {
        let free = if nth == 1 { plain_name.clone() } else { format!("{stem}.{nth}{end}") };
        let (to, note) = (trash.join("files").join(&free), trash.join("info").join(format!("{free}.trashinfo")));
        // Whoever makes the note has the name. Nobody else can take it then.
        let mut file = match fs::File::options().write(true).create_new(true).open(&note) { Ok(file) => file, Err(why) if why.kind() == io::ErrorKind::AlreadyExists => continue, Err(why) => return Err(why) };
        let written = io::Write::write_all(&mut file, format!("[Trash Info]\nPath={}\nDeletionDate={}\n", escaped(&known), now_there()).as_bytes()).and_then(|()| file.sync_all());
        let done = written.and_then(|()| if fs::symlink_metadata(&to).is_ok() { Err(io::ErrorKind::AlreadyExists.into()) } else { fs::rename(&real, &to) });
        match done {
            Ok(()) => return Ok(()),
            Err(why) => { let _ = fs::remove_file(&note); if why.kind() != io::ErrorKind::AlreadyExists { return Err(why) } }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

fn now_there() -> String {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut there: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut there);
        format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", there.tm_year + 1900, there.tm_mon + 1, there.tm_mday, there.tm_hour, there.tm_min, there.tm_sec)
    }
}

/// Something in a trash: where it is now, where it was, and when it was thrown away, in seconds since 1970.
#[derive(Clone, Debug, PartialEq)]
pub struct Thrown { pub path: PathBuf, pub was: PathBuf, pub at: u64 }

fn note_of(trash: &Path, thing: &Path) -> Option<PathBuf> {
    let mut name = thing.file_name()?.to_owned();
    name.push(".trashinfo");
    Some(trash.join("info").join(name))
}

fn read_note(trash: &Path, thing: &Path) -> Option<Thrown> {
    let text = fs::read_to_string(note_of(trash, thing)?).ok()?;
    let value = |key: &str| text.lines().find_map(|line| line.strip_prefix(key)).map(str::to_owned);
    let was = plain(&value("Path=")?);
    let was = if was.is_absolute() { was } else { trash.ancestors().find(|at| at.file_name().is_some_and(|name| name.to_string_lossy().starts_with(".Trash")))?.parent()?.join(was) };
    let number = |words: &str| words.parse::<i32>().ok();
    let date = value("DeletionDate=")?;
    let parts: Vec<i32> = date.split(['-', 'T', ':']).filter_map(number).collect();
    let [year, month, day, hour, minute, second] = parts[..] else { return None };
    let mut there: libc::tm = unsafe { std::mem::zeroed() };
    (there.tm_year, there.tm_mon, there.tm_mday, there.tm_hour, there.tm_min, there.tm_sec, there.tm_isdst) = (year - 1900, month - 1, day, hour, minute, second, -1);
    let at = unsafe { libc::mktime(&mut there) };
    Some(Thrown { path: thing.to_owned(), was, at: u64::try_from(at).ok()? })
}

/// Everything in one trash. What has no note isn't told about, so it stays.
pub fn thrown(trash: &Path) -> Vec<Thrown> {
    fs::read_dir(trash.join("files")).into_iter().flatten().flatten().filter_map(|entry| read_note(trash, &entry.path())).collect()
}

/// Removes one for good, if it's still the same one.
pub fn remove_thrown(trash: &Path, agreed: &Thrown) -> bool {
    if agreed.path.parent() != Some(&trash.join("files")) || read_note(trash, &agreed.path).as_ref() != Some(agreed) { return false }
    let Ok(about) = fs::symlink_metadata(&agreed.path) else { return false };
    let _ = if about.is_dir() { fs::remove_dir_all(&agreed.path) } else { fs::remove_file(&agreed.path) };
    if fs::symlink_metadata(&agreed.path).is_ok() { return false }
    if let Some(note) = note_of(trash, &agreed.path) { let _ = fs::remove_file(note); }
    true
}

// ------------------------------------------------------------ drives

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub at: PathBuf,
    /// Which one it is, also when it's somewhere else the next time.
    pub id: String,
    pub name: String,
    pub free: u64,
    pub total: u64,
    /// A stick, a card or a drive on a cable.
    pub loose: bool,
}

/// Free and whole size of the drive that a folder is on.
pub fn space(at: &Path) -> Option<(u64, u64)> {
    let path = CString::new(at.as_os_str().as_bytes()).ok()?;
    unsafe {
        let mut about: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(path.as_ptr(), &mut about) == 0).then(|| {
            // Some of it is kept for the system itself. Nobody can fill that, so it doesn't count, as in every file manager.
            let (free, used) = (about.f_bavail as u64, about.f_blocks.saturating_sub(about.f_bfree) as u64);
            (free * about.f_frsize as u64, (used + free) * about.f_frsize as u64)
        })
    }
}

pub fn may_write(path: &std::ffi::CStr) -> bool { unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) == 0 } }

fn linked(place: &str, device: &Path) -> Option<String> {
    let real = device.canonicalize().ok()?;
    fs::read_dir(place).ok()?.flatten().find(|entry| entry.path().canonicalize().is_ok_and(|path| path == real)).map(|entry| plain(&entry.file_name().to_string_lossy().replace("\\x", "%")).to_string_lossy().into_owned())
}

/// The drives inside the computer and those that are plugged in, not the network, and nothing that only looks like a drive.
pub fn disks() -> Vec<Disk> {
    let list = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let (mut all, mut seen): (Vec<Disk>, HashSet<String>) = (vec![], HashSet::new());
    for line in list.lines() {
        let parts: Vec<&str> = line.split(' ').collect();
        let [device, at, kind, options, ..] = parts[..] else { continue };
        let at = PathBuf::from(at.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\"));
        let real = ["ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "zfs", "bcachefs", "ntfs", "ntfs3", "fuseblk", "exfat", "vfat", "hfsplus", "jfs", "reiserfs"].contains(&kind);
        // In a container the whole of it may be laid over another.
        let whole = at == Path::new("/") && (real || ["overlay", "9p", "virtiofs"].contains(&kind));
        if !(real || whole) || ["/boot", "/efi", "/snap", "/var/snap", "/var/lib/docker", "/nix/store"].iter().any(|own| at.starts_with(own)) { continue }
        // What can only be read isn't a drive of someone's: nothing in there could go.
        if options.split(',').any(|word| word == "ro") { continue }
        let Some((free, total)) = space(&at).filter(|(_, total)| *total >= 64 << 20) else { continue };
        // One drive may be there several times, as with btrfs: the first is enough.
        if !seen.insert(device.to_owned()) { continue }
        let path = Path::new(device);
        let short = path.canonicalize().ok().and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
        // The folder of the drive itself is one above that of its part.
        let home = Path::new("/sys/class/block").join(&short).canonicalize().unwrap_or_default();
        let says = |place: &Path| fs::read_to_string(place.join("removable")).ok().map(|word| word.trim() == "1");
        let loose = says(&home).or_else(|| says(home.parent()?)).unwrap_or(false) || home.to_string_lossy().contains("/usb") || at.starts_with("/media") || at.starts_with("/run/media");
        let label = linked("/dev/disk/by-label", path).filter(|name| !name.is_empty());
        let name = match &label {
            _ if at == Path::new("/") => "System".into(),
            _ if at == Path::new("/home") => "Home".into(),
            Some(label) => label.clone(),
            None => at.file_name().map_or_else(|| "Drive".into(), |name| name.to_string_lossy().into_owned()),
        };
        all.push(Disk { id: linked("/dev/disk/by-uuid", path).unwrap_or_else(|| at.to_string_lossy().into_owned()), at, name, free, total, loose });
    }
    all
}

// ------------------------------------------------------------ what runs

#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub number: u32,
    pub by: u32,
    pub name: String,
    pub program: PathBuf,
    /// What it was started with.
    pub words: Vec<String>,
    /// How long it kept the processor busy, and since when it runs, in milliseconds.
    pub busy: u64,
    pub since: u64,
    pub memory: u64,
}

/// Every program of this person that runs.
pub fn running() -> Vec<Running> {
    let (tick, page) = unsafe { (libc::sysconf(libc::_SC_CLK_TCK).max(1) as u64, libc::sysconf(libc::_SC_PAGESIZE).max(1) as u64) };
    let up = fs::read_to_string("/proc/uptime").ok().and_then(|text| text.split(' ').next()?.parse::<f64>().ok()).unwrap_or(0.0);
    let mut all = vec![];
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Some(number) = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok()) else { continue };
        let place = entry.path();
        if fs::metadata(&place).map_or(true, |about| about.uid() != self::number()) { continue }
        let (Ok(program), Ok(stat)) = (fs::read_link(place.join("exe")), fs::read_to_string(place.join("stat"))) else { continue };
        let (Some(from), Some(to)) = (stat.find('('), stat.rfind(')')) else { continue };
        let rest: Vec<&str> = stat[to + 1..].split_whitespace().collect();
        let get = |at: usize| rest.get(at).and_then(|word| word.parse::<u64>().ok()).unwrap_or(0);
        let words = fs::read(place.join("cmdline")).unwrap_or_default().split(|byte| *byte == 0).filter(|word| !word.is_empty()).map(|word| String::from_utf8_lossy(word).into_owned()).collect();
        let program = program.to_string_lossy().trim_end_matches(" (deleted)").into();
        all.push(Running {
            number, by: get(1) as u32, name: stat[from + 1..to].to_owned(), program, words, busy: (get(11) + get(12)) * 1000 / tick,
            since: ((up * 1000.0) as u64).saturating_sub(get(19) * 1000 / tick), memory: get(21) * page,
        });
    }
    all
}

// ------------------------------------------------------------ asking for a file or a folder

/// The window for picking a folder or files that belongs to the desktop. None if nobody picked anything.
pub fn pick(title: &str, folder: bool, kinds: &[(&str, &[&str])]) -> Option<PathBuf> {
    match by_portal(title, folder, false, kinds, None) { Ok(picked) => picked, Err(_) => by_program(title, folder, false, kinds, None) }.into_iter().next()
}
/// The same for as many files as they like.
pub fn pick_many(title: &str, kinds: &[(&str, &[&str])]) -> Vec<PathBuf> {
    match by_portal(title, false, true, kinds, None) { Ok(picked) => picked, Err(_) => by_program(title, false, true, kinds, None) }
}

/// The same for a file that isn't there yet, with the place and name it would usually get.
pub fn save_as(title: &str, usual: &Path) -> Option<PathBuf> {
    match by_portal(title, false, false, &[], Some(usual)) { Ok(picked) => picked, Err(_) => by_program(title, false, false, &[], Some(usual)) }.into_iter().next()
}

/// Asks the desktop's own helper for something, and waits for the answer. The places it gives, or nothing if it was called off.
fn ask_desktop(what: &str, way: &str, title: Option<&str>, mut options: HashMap<&str, zbus::zvariant::Value>) -> zbus::Result<Vec<PathBuf>> {
    const AT: (&str, &str) = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
    let bus = zbus::blocking::Connection::session()?;
    let own = bus.unique_name().map(|name| name.trim_start_matches(':').replace('.', "_")).unwrap_or_default();
    let token = format!("ask{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
    let at = format!("/org/freedesktop/portal/desktop/request/{own}/{token}");
    // Listening begins first, as the answer could come at once.
    let answer = zbus::blocking::Proxy::new(&bus, AT.0, at, "org.freedesktop.portal.Request")?;
    let mut answers = answer.receive_signal("Response")?;
    options.insert("handle_token", token.into());
    options.insert("modal", true.into());
    let whom = format!("org.freedesktop.portal.{what}");
    match title {
        Some(title) => bus.call_method(Some(AT.0), AT.1, Some(whom.as_str()), way, &("", title, options))?,
        None => bus.call_method(Some(AT.0), AT.1, Some(whom.as_str()), way, &("", options))?,
    };
    let Some(message) = answers.next() else { return Ok(Vec::new()) };
    let body = message.body();
    let (end, results): (u32, HashMap<String, zbus::zvariant::OwnedValue>) = body.deserialize()?;
    if end != 0 {
        return Ok(Vec::new());
    }
    let one = results.get("uri").and_then(|one| String::try_from(one.try_clone().ok()?).ok());
    let list: Vec<String> = results.get("uris").and_then(|list| list.try_clone().ok()?.try_into().ok()).unwrap_or_default();
    Ok(one.into_iter().chain(list).filter_map(|one| one.strip_prefix("file://").map(plain)).collect())
}

/// A path the way desktops hand it on, and back again. None if it's an address of something else.
pub fn address(path: &Path) -> String {
    format!("file://{}", path.as_os_str().as_bytes().iter().map(|byte| if byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte) { (*byte as char).to_string() } else { format!("%{byte:02X}") }).collect::<String>())
}
pub fn from_address(words: &str) -> Option<PathBuf> {
    let rest = words.strip_prefix("file://")?;
    // Some say which computer it's on: this one.
    Some(plain(&rest[rest.find('/')?..])).filter(|path| path.is_absolute())
}

/// A picture of all screens, where only the desktop itself can take one. It's a file of its own, which is ours now.
pub fn shot() -> Option<PathBuf> {
    ask_desktop("Screenshot", "Screenshot", None, HashMap::from([("interactive", false.into())])).ok()?.into_iter().next()
}

fn by_portal(title: &str, folder: bool, many: bool, kinds: &[(&str, &[&str])], new: Option<&Path>) -> zbus::Result<Vec<PathBuf>> {
    let mut options = HashMap::new();
    let filters: Vec<(String, Vec<(u32, String)>)> = kinds.iter().map(|(name, ends)| (name.to_string(), ends.iter().map(|end| (0, format!("*.{end}"))).collect())).collect();
    if !filters.is_empty() {
        options.insert("filters", filters.into());
    }
    match new {
        Some(usual) => {
            options.insert("current_name", usual.file_name().unwrap_or_default().to_string_lossy().into_owned().into());
            if let Some(near) = usual.ancestors().skip(1).find(|near| near.is_dir()) {
                options.insert("current_folder", near.as_os_str().as_bytes().iter().copied().chain([0]).collect::<Vec<u8>>().into());
            }
        }
        None => {
            options.insert("directory", folder.into());
            options.insert("multiple", many.into());
        }
    }
    ask_desktop("FileChooser", if new.is_some() { "SaveFile" } else { "OpenFile" }, Some(title), options)
}

fn by_program(title: &str, folder: bool, many: bool, kinds: &[(&str, &[&str])], new: Option<&Path>) -> Vec<PathBuf> {
    let ends: Vec<String> = kinds.iter().flat_map(|(_, ends)| ends.iter().map(|end| format!("*.{end}"))).collect();
    let mut order = if find_program("zenity").is_some() {
        let mut order = Command::new("zenity");
        order.args(["--file-selection", "--title", title]);
        if folder { order.arg("--directory"); }
        if many { order.args(["--multiple", "--separator", "\n"]); }
        if let Some(usual) = new { order.arg("--save").arg(format!("--filename={}", usual.display())); }
        if !ends.is_empty() { order.arg(format!("--file-filter={}", ends.join(" "))); }
        order
    } else {
        let mut order = Command::new("kdialog");
        order.args(["--title", title, if new.is_some() { "--getsavefilename" } else if folder { "--getexistingdirectory" } else { "--getopenfilename" }]).arg(new.map_or_else(home, Path::to_owned));
        if !ends.is_empty() && !folder { order.arg(ends.join(" ")); }
        if many { order.args(["--multiple", "--separate-output"]); }
        order
    };
    let Some(end) = order.stderr(Stdio::null()).output().ok().filter(|end| end.status.success()) else { return vec![] };
    String::from_utf8_lossy(&end.stdout).lines().map(PathBuf::from).filter(|path| path.is_absolute()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_comes_apart_the_way_the_desktop_does_it() {
        assert_eq!(words(r#"env A=1 "/opt/My App/run" --open %U 100%%"#), ["env", "A=1", "/opt/My App/run", "--open", "100%"]);
        assert_eq!(words("/usr/bin/flatpak run --file-forwarding org.a.B @@u %U @@"), ["/usr/bin/flatpak", "run", "--file-forwarding", "org.a.B"]);
        assert_eq!(program("env A=1 sh -c x").unwrap().file_name(), Path::new("/bin/sh").canonicalize().unwrap().file_name());
    }

    #[test]
    fn a_name_goes_through_a_note_unharmed() {
        let path = Path::new("/home/sam/Ünter 100% a+b.txt");
        assert_eq!(plain(&escaped(path)), path);
        assert_eq!(plain("50%"), PathBuf::from("50%"));
    }

    #[test]
    fn what_is_removed_is_only_what_was_agreed_to() {
        let trash = std::env::temp_dir().join(format!("around-{}", std::process::id()));
        let _ = fs::remove_dir_all(&trash);
        for place in ["files", "info"] { fs::create_dir_all(trash.join(place)).unwrap() }
        fs::write(trash.join("files/a.txt"), "x").unwrap();
        fs::write(trash.join("files/no note"), "x").unwrap();
        fs::write(trash.join("info/a.txt.trashinfo"), "[Trash Info]\nPath=/home/sam/a%20b.txt\nDeletionDate=2026-12-24T10:00:00\n").unwrap();
        let all = thrown(&trash);
        assert_eq!(all.len(), 1, "what has no note stays");
        assert_eq!(all[0].was, Path::new("/home/sam/a b.txt"));
        let other = Thrown { at: all[0].at + 1, ..all[0].clone() };
        assert!(!remove_thrown(&trash, &other) && trash.join("files/a.txt").exists());
        assert!(!remove_thrown(&trash, &Thrown { path: trash.join("info/a.txt.trashinfo"), ..all[0].clone() }));
        assert!(remove_thrown(&trash, &all[0]) && !trash.join("files/a.txt").exists() && !trash.join("info/a.txt.trashinfo").exists());
        fs::remove_dir_all(&trash).unwrap();
    }
}
