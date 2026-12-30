//! Finding what an app left behind, in folders made for it, and never anything of another app.
#![cfg(windows)]

use std::{fs, path::{Path, PathBuf}, sync::atomic::{AtomicUsize, Ordering}};
use tidy::apps::*;

struct Pc { root: PathBuf, places: Places }

impl Drop for Pc { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.root); } }

/// The temporary folder by its whole name, as it may be written the short way.
fn temp() -> PathBuf { PathBuf::from(std::env::temp_dir().canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_owned()) }

impl Pc {
    fn new() -> Self {
        static MANY: AtomicUsize = AtomicUsize::new(0);
        let root = temp().join(format!("tidy-apps-{}-{}", std::process::id(), MANY.fetch_add(1, Ordering::Relaxed)));
        let at = |name: &str| { let path = root.join(name); fs::create_dir_all(&path).unwrap(); path };
        let places = Places {
            programs: vec![at("Program Files"), at("sam\\AppData\\Local\\Programs")],
            own: vec![at("sam\\AppData\\Roaming"), at("sam\\AppData\\Local"), at("sam\\AppData\\LocalLow")],
            all: Some(at("ProgramData")),
            shortcuts: vec![at("sam\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs"), at("sam\\Desktop")],
            never: vec![at("Windows"), at("sam\\Documents"), at("sam\\Desktop"), at("sam\\Downloads")],
            profile: Some(at("sam")),
        };
        Self { root, places }
    }

    fn at(&self, path: &str) -> PathBuf { self.root.join(path) }

    fn file(&self, path: &str, size: usize) -> PathBuf {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![7; size]).unwrap();
        path
    }

    fn shortcut(&self, path: &str, to: &str) -> PathBuf {
        let file = self.file(path, 0);
        fs::write(&file, link(&self.at(to).to_string_lossy())).unwrap();
        file
    }

    fn raw(&self, name: &str, maker: &str, home: &str) -> Raw {
        Raw { name: name.into(), maker: maker.into(), home: if home.is_empty() { String::new() } else { self.at(home).to_string_lossy().into_owned() }, command: "x".into(), ..Default::default() }
    }

    fn trace(&self, raw: &Raw, others: &[Raw]) -> Trace { Trace::of(&app(Place::Mine, "it", raw).unwrap(), others, &self.places) }

    /// What's found, as kinds and short paths.
    fn left(&self, trace: &Trace, others: &[Raw]) -> Vec<(Kind, String)> {
        trace.left(others, &self.places).into_iter().flat_map(|left| left.places.into_iter().map(move |path| (left.kind, path))).map(|(kind, path)| (kind, path.strip_prefix(&self.root).unwrap().to_string_lossy().into_owned())).collect()
    }
}

/// A shortcut the way Windows writes one, with its place in letters of two bytes.
fn link(to: &str) -> Vec<u8> {
    let mut bytes = vec![0u8; 76];
    bytes[0] = 0x4C;
    bytes[20] = 1 | 2;
    // A list of what it's in, that's stepped over.
    bytes.extend([4, 0, 9, 9, 0, 0]);
    let units: Vec<u8> = to.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    let mut info = vec![0u8; 0x24];
    let mut put = |at: usize, number: usize| info[at..at + 4].copy_from_slice(&(number as u32).to_le_bytes());
    put(0, 0x24 + 2 + units.len() + 2);
    put(4, 0x24);
    put(8, 1);
    put(16, 0x24);
    put(24, 0x24);
    put(28, 0x26);
    put(32, 0x26 + units.len());
    info.extend([0, 0]);
    info.extend(units);
    info.extend([0, 0]);
    bytes.extend(info);
    bytes
}

fn kind(kind: Kind, path: &str) -> (Kind, String) { (kind, path.into()) }

#[test]
fn versions_are_no_part_of_a_name() {
    for (whole, short) in [("7-Zip 24.08 (x64)", "7-Zip"), ("Mozilla Firefox (x64 en-US)", "Mozilla Firefox"), ("Blender 4.2.1", "Blender"), ("Half-Life 2", "Half-Life 2"), ("Notepad++ (64-bit x64)", "Notepad++"), ("Python 3.12.4 (64-bit)", "Python"),
        ("Loop version 1.2.3", "Loop"), ("Office 2019", "Office 2019"), ("(x64)", "(x64)"), ("Tool - v2.0-beta", "Tool"), ("Editor", "Editor")] { assert_eq!(plain(whole), short) }
    let pc = Pc::new();
    let mut all: Vec<App> = ["Blender 4.2.1", "Blender 4.1.0", "Atlas 2.0"].iter().map(|name| app(Place::Mine, name, &pc.raw(name, "", "")).unwrap()).collect();
    tidy_names(&mut all);
    assert_eq!(all.iter().map(|app| app.name.as_str()).collect::<Vec<_>>(), ["Atlas", "Blender 4.1.0", "Blender 4.2.1"]);
}

#[test]
fn what_nobody_can_uninstall_is_not_listed() {
    let raw = |change: fn(&mut Raw)| { let mut raw = Raw { name: "Chat".into(), command: "x".into(), ..Default::default() }; change(&mut raw); raw };
    assert!(app(Place::Mine, "Chat", &raw(|_| {})).is_some());
    assert!(app(Place::Mine, "Chat", &raw(|raw| raw.hidden = true)).is_none());
    assert!(app(Place::Mine, "Chat", &raw(|raw| raw.command.clear())).is_none());
    assert!(app(Place::Mine, "Steam App 400", &raw(|_| {})).is_none(), "games are removed on the map");
    let guid = "{0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0}";
    let by_windows = app(Place::Mine, guid, &raw(|raw| { raw.command = "MsiExec.exe /I{0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0}".into(); raw.by_windows = true })).unwrap();
    assert_eq!(tidy::apps::by_windows(&by_windows).unwrap(), format!("/x{guid} /qb /norestart"));
    assert!(tidy::apps::by_windows(&app(Place::Mine, "Chat", &raw(|_| {})).unwrap()).is_none());
    for (name, maker, part) in [("Microsoft Visual C++ 2015-2022 Redistributable (x64)", "Microsoft Corporation", true), ("NVIDIA Graphics Driver 551.86", "NVIDIA Corporation", true), ("AMD Software", "Advanced Micro Devices, Inc.", true), ("Realtek Audio Driver", "Realtek", true), ("Discord", "Discord Inc.", false),
        ("Intel(R) Serial IO", "Intel Corporation", true), ("Intel(R) Management Engine Components", "Intel Corporation", true), ("Intel(R) Wireless Bluetooth(R)", "Intel Corporation", true), ("Harbour Sans Fonts 1.2", "Harbour", true), ("FontBase", "Dominik", false), ("Font Finder", "", false), ("Wireless Notes", "Harbour", false),
        ("vs_CoreEditorFonts", "Microsoft Corporation", true), ("Microsoft System CLR Types for SQL Server 2019", "Microsoft Corporation", true), ("Xbox Service", "Microsoft Corporation", true), ("Microsoft Windows Application Compatibility Fix Database", "", true), ("Xbox", "Microsoft Corporation", false), ("Microsoft OneDrive", "Microsoft Corporation", false), ("Driverless", "", false)] {
        assert_eq!(app(Place::Mine, "x", &Raw { name: name.into(), maker: maker.into(), command: "x".into(), ..Default::default() }).unwrap().part, part, "{name}");
    }
    assert_eq!(app(Place::Mine, "x", &raw(|raw| raw.date = "20261224".into())).unwrap().since, 1_798_070_400);
    assert_eq!(app(Place::Mine, "x", &raw(|raw| { raw.date = "24-12-26".into(); raw.written = 5 })).unwrap().since, 5);
}

#[test]
fn a_line_is_taken_apart() {
    let pc = Pc::new();
    pc.file("Program Files\\My Chat\\unins000.exe", 1);
    let whole = pc.at("Program Files\\My Chat\\unins000.exe").to_string_lossy().into_owned();
    let is_file = Path::is_file;
    assert_eq!(split(&format!("\"{whole}\" /x \"a b\""), is_file), Some((whole.clone(), "/x \"a b\"".into())));
    assert_eq!(split(&format!("{whole} /S"), is_file), Some((whole.clone(), "/S".into())), "no quotes, and spaces in it");
    assert_eq!(split("MsiExec.exe /X{A}", is_file), Some(("MsiExec.exe".into(), "/X{A}".into())));
    assert_eq!(split("  ", is_file), None);
    assert_eq!(icon_file("\"C:\\A, B\\chat.exe\",-101"), PathBuf::from("C:\\A, B\\chat.exe"));
    assert_eq!(icon_file("C:\\A, B\\chat.ico"), PathBuf::from("C:\\A, B\\chat.ico"));
}

#[test]
fn a_shortcut_says_where_it_goes() {
    assert_eq!(target(&link(r"C:\Apps\Zürich\chat.exe")), Some(r"C:\Apps\Zürich\chat.exe".into()));
    let whole = link(r"C:\Apps\chat.exe");
    for end in 0..whole.len() - 4 { let _ = target(&whole[..end]); }
    assert_eq!(target(&whole[..90]), None);
    assert_eq!(target(b"[InternetShortcut]"), None);
}

#[test]
fn everything_of_an_app_is_found() {
    let pc = Pc::new();
    pc.file("Program Files\\Harbour Chat\\chat.exe", 10);
    pc.file("Program Files\\Harbour Chat\\logs\\a.log", 50);
    pc.file("sam\\AppData\\Roaming\\harbour-chat\\settings.json", 30);
    pc.file("sam\\AppData\\Local\\Harbour Ltd\\Harbour Chat\\cache", 40);
    pc.file("sam\\AppData\\Local\\Harbour Ltd\\Other\\cache", 40);
    pc.file("sam\\AppData\\Local\\harbour-chat-updater\\new.exe", 20);
    pc.shortcut("sam\\Desktop\\Harbour Chat.lnk", "Program Files\\Harbour Chat\\chat.exe");
    pc.shortcut("sam\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Harbour\\Harbour Chat.lnk", "Program Files\\Harbour Chat\\chat.exe");
    pc.file("sam\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Harbour\\Help.url", 5);
    pc.shortcut("sam\\Desktop\\Studio.lnk", "Program Files\\Studio\\studio.exe");
    pc.file("sam\\Documents\\Harbour Chat\\mine.txt", 5);
    let raw = pc.raw("Harbour Chat 2.1.0", "Harbour Ltd.", "Program Files\\Harbour Chat");
    let trace = pc.trace(&raw, &[]);
    assert_eq!(trace.home, Some(pc.at("Program Files\\Harbour Chat")));
    assert!(pc.left(&trace, &[]).is_empty(), "it still works, so nothing of it is left behind: {:?}", pc.left(&trace, &[]));
    fs::remove_file(pc.at("Program Files\\Harbour Chat\\chat.exe")).unwrap();
    let left = pc.left(&trace, &[]);
    assert_eq!(left, [
        kind(Kind::Program, "Program Files\\Harbour Chat"),
        kind(Kind::Updater, "sam\\AppData\\Local\\harbour-chat-updater"),
        kind(Kind::Shortcuts, "sam\\Desktop\\Harbour Chat.lnk"),
        kind(Kind::Shortcuts, "sam\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs\\Harbour"),
        kind(Kind::Data, "sam\\AppData\\Roaming\\harbour-chat"),
        kind(Kind::Data, "sam\\AppData\\Local\\Harbour Ltd\\Harbour Chat"),
    ]);
    let sizes: Vec<u64> = trace.left(&[], &pc.places).iter().map(|left| left.size).collect();
    assert_eq!((sizes[0], sizes[1], sizes[3]), (50, 20, 70));
}

#[test]
fn nothing_another_app_uses_is_offered() {
    let pc = Pc::new();
    for path in ["Roaming\\Mozilla\\Firefox", "Local\\Mozilla\\Firefox", "Roaming\\Blender", "Roaming\\Paperboat"] { pc.file(&format!("sam\\AppData\\{path}\\x"), 5); }
    let fox = pc.raw("Mozilla Firefox (x64 en-US)", "Mozilla", "Program Files\\Mozilla Firefox");
    assert_eq!(pc.left(&pc.trace(&fox, &[]), &[]).len(), 2);
    let beta = pc.raw("Firefox Beta", "Mozilla Corporation", "Program Files\\Firefox Beta");
    assert_eq!(pc.left(&pc.trace(&fox, &[]), &[beta]), [], "both keep their things there");
    let long = pc.raw("Mozilla Firefox ESR", "Mozilla", "");
    assert_eq!(pc.left(&pc.trace(&fox, &[]), &[long]), []);
    let blender = pc.raw("Blender 4.1", "Blender Foundation", "");
    assert_eq!(pc.left(&pc.trace(&blender, &[]), &[]).len(), 1);
    assert_eq!(pc.left(&pc.trace(&blender, &[]), &[pc.raw("Blender 4.2", "Blender Foundation", "")]), [], "another version of the same");
    let boat = pc.raw("Paperboat", "", "");
    assert_eq!(pc.left(&pc.trace(&boat, &[]), &[pc.raw("Sail", "", "sam\\AppData\\Roaming\\Paperboat\\sail")]), [], "another one lives in there");
    // The one that's still there says so with a shortcut that works.
    pc.file("sam\\AppData\\Roaming\\Paperboat\\boat.exe", 5);
    pc.shortcut("sam\\Desktop\\Boat.lnk", "sam\\AppData\\Roaming\\Paperboat\\boat.exe");
    assert_eq!(pc.left(&pc.trace(&boat, &[]), &[]), []);
}

#[test]
fn a_makers_folder_and_big_ones_are_left_alone() {
    let pc = Pc::new();
    for path in ["Program Files\\Harbour\\x", "Program Files\\Common Files\\Harbour Chat\\x", "Games\\x", "sam\\Documents\\Harbour Chat\\x", "Apps\\Harbour Chat\\x", "sam\\AppData\\Roaming\\Microsoft\\x", "sam\\AppData\\Roaming\\Harbour\\x", "sam\\AppData\\Local\\Temp\\x", "sam\\AppData\\Local\\Game\\x", "Windows\\Harbour Chat\\x"] { pc.file(path, 1); }
    let home = |home: &str, others: &[Raw]| tidy::apps::home(&pc.raw("Harbour Chat", "Harbour", home), others, &pc.places);
    for not in ["", "Program Files", "Program Files\\Harbour", "Program Files\\Common Files\\Harbour Chat", "Games", "sam", "sam\\Documents", "sam\\Documents\\Harbour Chat", "sam\\AppData\\Local", "sam\\AppData", "Windows\\Harbour Chat", "Program Files\\..\\Apps\\Harbour Chat"] {
        assert_eq!(home(not, &[]), None, "{not}");
    }
    assert_eq!(home("Apps\\Harbour Chat", &[]), Some(pc.at("Apps\\Harbour Chat")));
    assert_eq!(home("Apps\\Harbour Chat\\", &[]).map(|path| path.join("")), Some(pc.at("Apps\\Harbour Chat\\")));
    assert_eq!(home("Program Files\\Harbour\\Anything", &[]), Some(pc.at("Program Files\\Harbour\\Anything")));
    assert_eq!(home("Apps\\Harbour Chat", &[pc.raw("Other", "", "Apps\\Harbour Chat\\plugins\\other")]), None);
    assert_eq!(home("Apps\\Harbour Chat", &[pc.raw("Other", "", "apps\\harbour chat")]), None, "two in the same folder");
    // What names say too little.
    for (name, maker) in [("Microsoft Harbour", "Microsoft Corporation"), ("Temp", ""), ("Game", ""), ("Harbour Tool", "Harbour"), ("AB", "")] {
        assert_eq!(pc.left(&pc.trace(&pc.raw(name, maker, ""), &[]), &[]), [], "{name}");
    }
    let whole = pc.raw("Harbour", "Harbour", "");
    assert_eq!(pc.left(&pc.trace(&whole, &[]), &[]).len(), 1);
    assert_eq!(pc.left(&pc.trace(&whole, &[]), &[pc.raw("Tide", "Harbour", "")]), [], "the maker has another one here");
}

#[test]
fn a_folder_with_shortcuts_only_goes_if_it_was_the_apps() {
    let pc = Pc::new();
    const MENU: &str = "sam\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs";
    let raw = pc.raw("Harbour Chat", "Harbour Ltd", "Program Files\\Harbour Chat");
    // What starts along, what someone put together on the desktop, and the app's own folder. A game of Steam's is a link of this kind too.
    for folder in [&format!("{MENU}\\Startup"), "sam\\Desktop\\Play", &format!("{MENU}\\Harbour")] {
        pc.shortcut(&format!("{folder}\\Harbour Chat.lnk"), "Program Files\\Harbour Chat\\chat.exe");
        pc.file(&format!("{folder}\\desktop.ini"), 5);
    }
    pc.file("sam\\Desktop\\Play\\Orbiter.url", 5);
    let shortcuts: Vec<String> = pc.left(&pc.trace(&raw, &[]), &[]).into_iter().filter(|(kind, _)| *kind == Kind::Shortcuts).map(|(_, path)| path).collect();
    let mut wanted = [format!("{MENU}\\Startup\\Harbour Chat.lnk"), "sam\\Desktop\\Play\\Harbour Chat.lnk".into(), format!("{MENU}\\Harbour")];
    let mut found = shortcuts;
    (found.sort(), wanted.sort());
    assert_eq!(found, wanted);
}

/// What a line of the list says about where its app is may be true of others too, that say nothing.
#[test]
fn a_folder_that_others_may_be_in_is_not_an_apps_own() {
    let pc = Pc::new();
    let home = |name: &str, maker: &str, home: &str| tidy::apps::home(&pc.raw(name, maker, home), &[], &pc.places).map(|path| path.strip_prefix(&pc.root).unwrap().to_string_lossy().into_owned());
    // The maker's folder, by a part of its name or all of it, wherever it is.
    for (name, maker, not) in [("Harbour Magician", "Harbour Electronics Co., Ltd.", "Program Files\\Harbour"), ("Magician", "Harbour Electronics", "Program Files\\Harbour"), ("Harbour Chat", "Harbour Ltd", "Apps\\Harbour")] { assert_eq!(home(name, maker, not), None, "{not}") }
    assert_eq!(home("Harbour 4.2.1", "Harbour Foundation", "Program Files\\Harbour").as_deref(), Some("Program Files\\Harbour"), "it's called that itself");
    // Windows' own, and what a maker's apps share.
    for not in ["Program Files\\Internet Explorer", "Program Files\\Windows Photo Viewer", "Program Files\\dotnet\\sdk", "Program Files\\Harbour\\Shared\\Icons", "Program Files\\Harbour\\Common"] { assert_eq!(home("Chat", "Harbour", not), None, "{not}") }
    // Where someone keeps their own things.
    for (name, not) in [("Music Player", "Music"), ("Backup and Sync", "Backup"), ("Photos", "sam\\Photos")] { assert_eq!(home(name, "", not), None, "{not}") }
    assert_eq!(home("Music Player", "", "Music Player").as_deref(), Some("Music Player"));
    // What only runs its uninstaller is another app.
    let runs = |program: &str, home: &str| Raw { command: format!("\"{}\" -jar \"{}\"", pc.at(program).display(), pc.at("Program Files\\Loop\\uninstaller.jar").display()), ..pc.raw("Loop", "", home) };
    for program in ["Program Files\\Harbour\\jdk-17.0.1\\bin\\javaw.exe", "Program Files\\PowerShell\\7\\pwsh.exe", "sam\\AppData\\Local\\Programs\\Snake\\Python312\\pythonw.exe"] { assert_eq!(tidy::apps::home(&runs(program, ""), &[], &pc.places), None, "{program}") }
    assert_eq!(tidy::apps::home(&runs("Program Files\\Loop\\java.exe", "Program Files\\Loop"), &[], &pc.places), Some(pc.at("Program Files\\Loop")), "it says so itself");
}

#[test]
fn links_are_left_alone() {
    let pc = Pc::new();
    pc.file("sam\\Documents\\mine\\x", 5);
    let link = pc.at("sam\\AppData\\Roaming\\Paperboat");
    // Not everyone may make one.
    if std::os::windows::fs::symlink_dir(pc.at("sam\\Documents\\mine"), &link).is_err() { return }
    if !fs::symlink_metadata(&link).is_ok_and(|about| about.file_type().is_symlink()) { return }
    assert_eq!(pc.left(&pc.trace(&pc.raw("Paperboat", "", ""), &[]), &[]), []);
}

// ------------------------------------------------------------ the whole of it, with an app that's made up

use windows_sys::Win32::System::Registry::*;

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\TidyMadeUpBoat";
fn wide(text: &str) -> Vec<u16> { text.encode_utf16().chain([0]).collect() }

/// What an uninstaller does: it starts a copy of itself and ends, and the copy takes the app away a while later.
#[test]
#[ignore = "only started by the one below"]
fn pretend_uninstaller() {
    let Some(home) = std::env::var_os("TIDY_PRETEND_HOME").map(PathBuf::from) else { return };
    assert!(home.ends_with("Tidy Made Up Boat"));
    let copy = std::env::temp_dir().join("tidy-made-up-uninstaller.exe");
    if std::env::var_os("TIDY_PRETEND_COPY").is_none() {
        fs::copy(std::env::current_exe().unwrap(), &copy).unwrap();
        std::process::Command::new(&copy).args(["pretend_uninstaller", "--exact", "--ignored"]).env("TIDY_PRETEND_COPY", "1").spawn().unwrap();
        return;
    }
    std::thread::sleep(std::time::Duration::from_millis(1500));
    if std::env::var_os("TIDY_PRETEND_NO").is_some() { return }
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(KEY).as_ptr()) };
    std::thread::sleep(std::time::Duration::from_millis(1000));
    fs::remove_file(home.join("boat.exe")).unwrap();
}

/// Writes one line in this person's list of apps and two in the startup list, puts a few tiny files in AppData and one folder in the Recycle Bin.
#[test]
#[ignore = "changes the list of apps for a moment and uses the Recycle Bin"]
fn an_app_goes_and_then_what_it_left() {
    use tidy::machine::Machine;
    let own = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
    let home = own("LOCALAPPDATA").join("Programs\\Tidy Made Up Boat");
    let data = own("APPDATA").join("Tidy Made Up Boat");
    let near = own("APPDATA").join("Tidy Made Up Boathouse");
    for folder in [&home, &data, &near] { fs::create_dir_all(folder).unwrap(); fs::write(folder.join("kept.txt"), "made up").unwrap(); }
    let uninstaller = home.join("boat.exe");
    fs::copy(std::env::current_exe().unwrap(), &uninstaller).unwrap();
    let shortcut = own("APPDATA").join("Microsoft\\Windows\\Start Menu\\Programs\\Tidy Made Up Boat.lnk");
    fs::create_dir_all(shortcut.parent().unwrap()).unwrap();
    fs::write(&shortcut, link(&uninstaller.to_string_lossy())).unwrap();
    let say = |name: &str, words: &str| { let words = wide(words); assert_eq!(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(name).as_ptr(), REG_SZ, words.as_ptr().cast(), words.len() as u32 * 2) }, 0) };
    say("DisplayName", "Tidy Made Up Boat 1.0");
    say("Publisher", "Made Up Ltd");
    say("InstallLocation", &home.to_string_lossy());
    say("UninstallString", &format!("\"{}\" pretend_uninstaller --exact --ignored", uninstaller.display()));
    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    let start = |name: &str, line: String| { let line = wide(&line); assert_eq!(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(name).as_ptr(), REG_SZ, line.as_ptr().cast(), line.len() as u32 * 2) }, 0) };
    start("TidyMadeUpBoat", format!("\"{}\" /tray", uninstaller.display()));
    start("TidyMadeUpShed", format!("\"{}\"", near.join("shed.exe").display()));
    let pc = tidy::win::Real;
    let find = || pc.apps().into_iter().find(|app| app.key == "TidyMadeUpBoat");
    let app = find().expect("it's in the list");
    assert_eq!(app.name, "Tidy Made Up Boat");
    assert_eq!((app.boots.clone(), app.boots_known), (vec!["Mine/TidyMadeUpBoat".to_owned()], true));
    let starts = || pc.starts(&Default::default()).into_iter().map(|start| start.key).filter(|key| key.starts_with("TidyMadeUp")).collect::<Vec<_>>();
    // Someone thinks better of it.
    unsafe { std::env::set_var("TIDY_PRETEND_HOME", &home); std::env::set_var("TIDY_PRETEND_NO", "1") };
    assert!(matches!(pc.remove_app(&app), Ended::Still(_)));
    assert!(uninstaller.exists() && find().is_some());
    unsafe { std::env::remove_var("TIDY_PRETEND_NO") };
    let Ended::Gone(trace, left) = pc.remove_app(&app) else { panic!("it went") };
    assert!(find().is_none() && !uninstaller.exists(), "it waited until its files were gone");
    assert_eq!(left.iter().map(|left| (left.kind, left.places.clone())).collect::<Vec<_>>(), [(Kind::Program, vec![home.clone()]), (Kind::Shortcuts, vec![shortcut.clone()]), (Kind::Startup, vec!["TidyMadeUpBoat".into()]), (Kind::Data, vec![data.clone()])]);
    // Only what was picked goes.
    let ends = pc.clear_left(&trace, &left[..3]);
    assert!(ends.iter().all(|(.., end)| end.is_ok()), "{ends:?}");
    assert!(!home.exists() && !shortcut.exists() && data.exists() && near.exists());
    assert_eq!(starts(), ["TidyMadeUpShed"], "a line that starts something else stays, even if that's gone");
    // It's back, so nothing of it goes any more.
    say("DisplayName", "Tidy Made Up Boat 1.0");
    assert!(pc.clear_left(&trace, &left[3..]).iter().all(|(.., end)| end.is_err()) && data.exists());
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(KEY).as_ptr()); RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide("TidyMadeUpShed").as_ptr()) };
    for folder in [&data, &near] { fs::remove_dir_all(folder).unwrap() }
    let _ = fs::remove_file(std::env::temp_dir().join("tidy-made-up-uninstaller.exe"));
}

#[test]
fn a_part_of_an_app_has_no_size_of_its_own() {
    let pc = Pc::new();
    let one = |key: &str, name: &str, home: &str, kb: u64| { let mut raw = pc.raw(name, "Harbour Ltd", home); raw.kb = kb; app(Place::Mine, key, &raw).unwrap() };
    let mut all = vec![one("p", "Pictures", "Program Files\\Harbour Drive\\24.1", 600), one("d", "Harbour Drive", "Program Files\\Harbour Drive", 600), one("n", "Notes", "Program Files\\Notes", 600), one("s", "Sheets", "Program Files\\Harbour Drive\\Sheets", 50)];
    tidy::apps::share_sizes(&mut all);
    assert_eq!(all.iter().map(|app| app.part).collect::<Vec<_>>(), [true, false, false, false]);
    assert_eq!(all.iter().map(|app| (app.size / 1024, app.within.as_deref())).collect::<Vec<_>>(), [(0, Some("Harbour Drive")), (600, None), (600, None), (50, None)]);
}

/// As it's written down on a real PC, with only an icon and a command.
#[test]
fn photos_is_a_part_of_onedrive() {
    let pc = Pc::new();
    pc.file("Program Files\\Microsoft OneDrive\\26.2\\OneDriveSetup.exe", 1);
    let setup = pc.at("Program Files\\Microsoft OneDrive\\26.2\\OneDriveSetup.exe").to_string_lossy().into_owned();
    let one = |key: &str, name: &str, icon: String, how: &str| {
        let raw = Raw { icon, command: format!("\"{setup}\"  /uninstall  {how}  /allusers"), kb: 615_633, ..pc.raw(name, "Microsoft Corporation", "") };
        app(Place::Everyone, key, &raw).unwrap()
    };
    let start = pc.at("Program Files\\Microsoft OneDrive\\OneDrive.App.exe").to_string_lossy().into_owned();
    let mut all = vec![one("OneDriveSetup.exe", "Microsoft OneDrive", format!("{setup},-101"), "/removeonedrive"), one("ODPhotosOneDriveSetup.exe", "Photos", format!("\"{start}\",1"), "/partialodphotosremoval")];
    tidy::apps::share_sizes(&mut all);
    assert_eq!((all[0].part, all[0].size), (false, 615_633 * 1024));
    assert_eq!((all[1].part, all[1].size, all[1].within.as_deref()), (true, 0, Some("Microsoft OneDrive")));
}

#[test]
fn what_starts_an_app_along_with_windows_is_known() {
    let pc = Pc::new();
    let mut chat = app(Place::Mine, "chat", &pc.raw("Harbour Chat 2.1", "Harbour Ltd", "Program Files\\Harbour Chat")).unwrap();
    let elsewhere = pc.at("Program Files\\Else\\else.exe");
    assert!(!tidy::apps::starts_along(&chat, "update", &pc.at("Program Files\\Harbour Chat\\Update.exe")), "its home isn't known yet");
    chat.home = Some(pc.at("Program Files\\Harbour Chat"));
    assert!(tidy::apps::starts_along(&chat, "update", &pc.at("Program Files\\Harbour Chat\\Update.exe")));
    assert!(tidy::apps::starts_along(&chat, "Harbour Chat.lnk", &elsewhere) && tidy::apps::starts_along(&chat, "x", &pc.at("harbour-chat.exe")));
    assert!(!tidy::apps::starts_along(&chat, "Harbour Chat Beta", &elsewhere) && !tidy::apps::starts_along(&chat, "Harbour", &elsewhere));
}

#[test]
fn an_app_that_is_still_there_says_what_it_takes_up() {
    let pc = Pc::new();
    pc.file("Program Files\\Harbour Chat\\chat.exe", 3000);
    pc.file("sam\\AppData\\Roaming\\Harbour Chat\\a", 500);
    pc.shortcut("sam\\Desktop\\Harbour Chat.lnk", "Program Files\\Harbour Chat\\chat.exe");
    let raw = pc.raw("Harbour Chat", "Harbour Ltd", "Program Files\\Harbour Chat");
    let trace = pc.trace(&raw, &[]);
    assert!(trace.left(&[], &pc.places).is_empty(), "nothing's offered while it works");
    let whole = trace.whole(&[], &pc.places);
    assert_eq!(whole.iter().map(|left| (left.kind, left.size)).collect::<Vec<_>>(), [(Kind::Program, 3000), (Kind::Data, 500)]);
}

/// Which apps start along, and for which ones that isn't known.
fn boots(pc: &Pc, raws: &[(&str, Raw)], along: &[(&str, &str)]) -> Vec<(String, Vec<String>, bool)> {
    let mut all: Vec<_> = raws.iter().map(|(key, raw)| app(Place::Everyone, key, raw).unwrap()).collect();
    let along: Vec<_> = along.iter().map(|(key, program)| tidy::apps::Along { id: format!("Mine/{key}"), key: (*key).into(), programs: vec![pc.at(program)] }).collect();
    tidy::apps::find_boots(&mut all, &along, &pc.places);
    all.into_iter().map(|app| (app.name, app.boots, app.boots_known)).collect()
}

#[test]
fn an_app_starts_along_if_its_uninstaller_is_beside_what_starts() {
    let pc = Pc::new();
    let raw = |name: &str, maker: &str, icon: &str, command: &str| Raw { icon: if icon.is_empty() { String::new() } else { pc.at(icon).display().to_string() }, command: format!("\"{}\" /uninstall", pc.at(command).display()), ..pc.raw(name, maker, "") };
    let found = boots(&pc, &[
        ("OneDriveSetup.exe", raw("Microsoft OneDrive", "Microsoft Corporation", "Program Files\\Microsoft OneDrive\\26.218.1\\OneDriveSetup.exe", "Program Files\\Microsoft OneDrive\\26.218.1\\OneDriveSetup.exe")),
        ("{6BBAE539}", raw("Google Drive", "Google LLC", "Program Files\\Google\\Drive File Stream\\135.0.1.0\\GoogleDriveFS.exe", "Program Files\\Google\\Drive File Stream\\135.0.1.0\\uninstall.exe")),
        ("Google Chrome", raw("Google Chrome", "Google LLC", "Program Files\\Google\\Chrome\\Application\\chrome.exe", "Program Files\\Google\\Chrome\\Application\\140.0.1\\Installer\\setup.exe")),
        // A website kept as an app: the browser removes it.
        ("abcdef", raw("Boat Radio", "Google\\Chrome", "", "Program Files\\Google\\Chrome\\Application\\chrome.exe")),
        ("Editor", raw("Editor", "Harbour Ltd", "", "Program Files\\Editor\\bin\\uninst.exe")),
        // Its installer is kept somewhere else, so nobody knows where the app is.
        ("{99}", raw("Studio", "Northlight", "", "ProgramData\\Package Cache\\{99}\\setup.exe")),
    ], &[("OneDrive", "Program Files\\Microsoft OneDrive\\OneDrive.exe"), ("GoogleDriveFS", "Program Files\\Google\\Drive File Stream\\135.0.1.0\\GoogleDriveFS.exe"),
        ("GoogleChromeAutoLaunch_0A1B2C", "Program Files\\Google\\Chrome\\Application\\chrome.exe"), ("Else", "Program Files\\Else\\else.exe")]);
    let found: Vec<(&str, Vec<&str>, bool)> = found.iter().map(|(name, boots, known)| (name.as_str(), boots.iter().map(String::as_str).collect(), *known)).collect();
    assert_eq!(found, [("Microsoft OneDrive", vec!["Mine/OneDrive"], true), ("Google Drive", vec!["Mine/GoogleDriveFS"], true), ("Google Chrome", vec!["Mine/GoogleChromeAutoLaunch_0A1B2C"], true),
        ("Boat Radio", vec![], true), ("Editor", vec![], true), ("Studio", vec![], false)]);
}

#[test]
fn nobody_is_blamed_for_what_two_apps_share() {
    let pc = Pc::new();
    let raw = |name: &str, command: &str| Raw { command: format!("\"{}\"", pc.at(command).display()), ..pc.raw(name, "Quay Games", "") };
    // Both are removed by the same client, and it's that one that starts along.
    let found = boots(&pc, &[("a", raw("Lighthouse", "Program Files\\Quay Games\\Quay Client\\services.exe")), ("b", raw("Breakwater", "Program Files\\Quay Games\\Quay Client\\services.exe")), ("c", raw("Pier", "Program Files\\Quay Games\\uninstall.exe"))],
        &[("QuayClient", "Program Files\\Quay Games\\Quay Client\\services.exe")]);
    assert_eq!(found.iter().map(|(_, boots, known)| (boots.len(), *known)).collect::<Vec<_>>(), [(0, false), (0, false), (0, false)]);
}

/// How long someone is told that an app is being removed, as what's running and what's in the list goes on.
#[test]
fn removing_ends_when_the_uninstaller_does() {
    use std::time::{Duration, Instant};
    let one = |number: u32, by: u32, name: &str| Running { number, by, name: name.into() };
    let start = Instant::now();
    let at = |seconds: f32| start + Duration::from_secs_f32(seconds);
    let desk = vec![one(4, 0, "System"), one(50, 700, "explorer.exe"), one(51, 700, "tray.exe"), one(60, 50, "notes.exe")];
    let with = |more: &[Running]| [&desk[..], more].concat();
    let new = || Uninstaller::new(700, Path::new(r"C:\Chat\uninst.exe"), &desk, &["Fox.exe".into(), "explorer.exe".into(), "chat.exe".into(), "uninst.exe".into()]);
    // The one that started the desktop long ago had the number that the uninstaller has now. What's on the desktop isn't its work.
    let mut it = new();
    assert_eq!(it.look(Some(&with(&[one(700, 9, "uninst.exe")])), true, false, at(0.0)), Wait::On);
    assert_eq!(it.look(Some(&with(&[one(701, 700, "Un_A.exe")])), true, false, at(1.0)), Wait::On, "its copy goes on");
    assert_eq!(it.look(None, true, false, at(2.0)), Wait::On, "nobody knows");
    // Someone thought better of it. The page it opened and the app stay, and what those start is their own.
    let open = with(&[one(702, 701, "fox.exe"), one(703, 702, "helper.exe"), one(704, 701, "Chat.exe"), one(705, 701, "explorer.exe"), one(706, 705, "game.exe")]);
    let both = [&open[..], &[one(701, 700, "Un_A.exe")]].concat();
    assert_eq!(it.look(Some(&both), true, false, at(800.0)), Wait::On, "it still asks");
    assert_eq!(it.look(Some(&open), true, false, at(801.0)), Wait::On);
    assert_eq!(it.look(Some(&open), true, false, at(805.0)), Wait::Still);
    // Another program that got the number of one that ended has nothing to do with it either.
    let mut it = new();
    it.look(Some(&with(&[one(700, 9, "uninst.exe")])), true, false, at(0.0));
    it.look(Some(&desk), true, false, at(1.0));
    assert_eq!(it.look(Some(&with(&[one(700, 50, "paint.exe"), one(720, 700, "brush.exe")])), true, false, at(5.0)), Wait::Still);
    // It's gone from the list: right away once nothing's at work, also with the page open.
    let mut it = new();
    it.look(Some(&with(&[one(700, 9, "uninst.exe")])), true, false, at(0.0));
    assert_eq!(it.look(Some(&with(&[one(700, 9, "uninst.exe")])), false, false, at(1.0)), Wait::On);
    assert_eq!(it.look(Some(&with(&[one(700, 9, "uninst.exe")])), false, false, at(30.0)), Wait::On, "it removes files");
    assert_eq!(it.look(Some(&open), false, false, at(31.0)), Wait::Gone);
    // Something nobody knows stays open and the app too. That's no removal, and not the end of one either.
    let mut it = new();
    let odd = with(&[one(800, 700, "odd.exe")]);
    it.look(Some(&with(&[one(700, 9, "uninst.exe")])), true, false, at(0.0));
    it.look(Some(&odd), true, false, at(600.0));
    assert_eq!(it.look(Some(&odd), true, false, at(1400.0)), Wait::On);
    assert_eq!(it.look(Some(&odd), true, false, at(1510.0)), Wait::Endless);
}

/// Writes two lines in this person's list of apps for a moment.
#[test]
#[ignore = "changes the list of apps for a moment"]
fn an_app_that_is_written_down_twice_still_has_its_folder() {
    use tidy::machine::Machine;
    let home = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Programs\\Tidy Made Up Raft");
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("raft.exe"), [7; 3000]).unwrap();
    let keys = ["TidyMadeUpRaft", "TidyMadeUpRaft_is1"].map(|name| format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{name}"));
    for key in &keys {
        for (name, words) in [("DisplayName", "Tidy Made Up Raft".to_owned()), ("InstallLocation", home.display().to_string()), ("UninstallString", format!("\"{}\" /x", home.join("raft.exe").display()))] {
            let words = wide(&words);
            assert_eq!(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, words.as_ptr().cast(), words.len() as u32 * 2) }, 0);
        }
    }
    let pc = tidy::win::Real;
    let found: Vec<App> = pc.apps().into_iter().filter(|app| app.name == "Tidy Made Up Raft").collect();
    let whole = found.first().map(|app| pc.whole_of(app)).unwrap_or_default();
    for key in &keys { unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) }; }
    fs::remove_dir_all(&home).unwrap();
    assert_eq!(found.iter().map(|app| app.home.clone()).collect::<Vec<_>>(), [Some(home.clone())]);
    assert_eq!(whole, [Left { kind: Kind::Program, size: 3000, places: vec![home] }]);
}
