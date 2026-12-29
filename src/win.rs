//! The real PC.

use crate::{
    apart,
    backup::{self, Copy, Done, Item, Offer, To, Trouble},
    find::{self, Files, Index, Target, Thing},
    saves::{self, Places},
    clean::{self, Pile, Rules},
    machine::{Heap, Junk, Machine, Space},
    prefs::Speed,
    scan::{self, Drive, Progress},
    startup::{self, Place, Start, Weight},
    steam::{self, Game},
};
use std::{
    collections::HashMap,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{Arc, OnceLock, atomic::AtomicBool},
    time::SystemTime,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
    Graphics::Gdi::*,
    Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, GetDiskFreeSpaceExW, GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, GetLogicalDrives, GetVolumeInformationW, VerQueryValueW},
    System::{
        Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize},
        Diagnostics::{Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode}, ToolHelp::*},
        Environment::ExpandEnvironmentStringsW,
        Memory::{GetProcessHeap, HeapOptimizeResources, HeapSetInformation},
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Registry::*,
        Threading::{GetCurrentProcess, GetCurrentThread, GetProcessTimes, OpenProcess, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
    UI::{Controls::{ILD_NORMAL, ImageList_GetIcon}, Shell::*, WindowsAndMessaging::{DestroyIcon, GetForegroundWindow, GetIconInfo, ICONINFO, SW_SHOWNORMAL}},
};

pub struct Real;

const LOOSE: u32 = 2;
const FIXED: u32 = 3;
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_OLD: &str = "Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Run";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn text(letters: &[u16]) -> String {
    String::from_utf16_lossy(&letters[..letters.iter().position(|l| *l == 0).unwrap_or(letters.len())])
}

fn folder(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).filter(|path| path.is_absolute())
}

/// The shell's functions want this on whichever thread uses them.
struct Com(bool);
impl Com {
    fn new() -> Self { Self(unsafe { CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) } >= 0) }
}
impl Drop for Com {
    fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() } } }
}

fn open(what: &str, with: Option<&str>) -> bool { open_in(what, with, None) }

/// A program or a script looks for what it needs in the folder it's started in.
fn open_in(what: &str, with: Option<&str>, folder: Option<&Path>) -> bool {
    let (with, folder) = (with.map(wide), folder.map(|folder| wide(&folder.to_string_lossy())));
    // More than 32 means that it worked.
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(what).as_ptr(), with.as_ref().map_or(null(), |w| w.as_ptr()), folder.as_ref().map_or(null(), |f| f.as_ptr()), SW_SHOWNORMAL) as usize > 32 }
}

fn steam_folder() -> Option<PathBuf> {
    let (mut room, mut size) = ([0u16; 1024], 2048);
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide("Software\\Valve\\Steam").as_ptr(), wide("SteamPath").as_ptr(), RRF_RT_REG_SZ, null_mut(), room.as_mut_ptr().cast(), &mut size) };
    (result == 0).then(|| PathBuf::from(text(&room).replace('/', "\\"))).filter(|path| path.is_dir())
}

/// Where one of someone's own folders is, also when it was moved, for instance into OneDrive.
fn own_folder(name: &str, usual: &str) -> Option<PathBuf> {
    let (mut room, mut size) = ([0u16; 1024], 2048);
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders");
    let name = wide(name);
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, null_mut(), room.as_mut_ptr().cast(), &mut size) };
    let moved = (result == 0).then(|| PathBuf::from(text(&room))).filter(|path| path.is_absolute());
    moved.or_else(|| folder("USERPROFILE").map(|home| home.join(usual))).filter(|path| path.is_dir())
}

fn downloads() -> Option<PathBuf> {
    own_folder("{374DE290-123F-4565-9164-39C4925E467B}", "Downloads")
}

/// Lets everything else go first, on the disks too, for as long as it's there.
struct Quietly;
impl Quietly {
    fn new() -> Self {
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        Self
    }
}
impl Drop for Quietly {
    fn drop(&mut self) { unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) }; }
}

fn heap(junk: Junk, rules: Rules) -> Heap {
    let now = SystemTime::now();
    let old = |places: Vec<PathBuf>| places.iter().map(|place| clean::pile(place, now, rules)).collect::<Vec<Pile>>();
    let local = folder("LOCALAPPDATA");
    let piles = match junk {
        Junk::Bin => vec![],
        Junk::Temporary => old(local.iter().map(|at| at.join("Temp")).collect()),
        Junk::Reports => old(local.iter().flat_map(|at| [at.join("CrashDumps"), at.join("Microsoft\\Windows\\WER")]).collect()),
        Junk::Leftovers => {
            let steam = steam_folder();
            let found = steam.iter().flat_map(|steam| steam::libraries(steam)).flat_map(|library| {
                let files = steam::leftovers(&library).into_iter().map(|at| (clean::size(&at), at)).filter(|(size, _)| *size > 0).map(|(size, at)| (at, size)).collect();
                Some(Pile { place: library, files, rules })
            });
            found.collect()
        }
        Junk::Downloads => downloads().map(|at| clean::downloads(&at, now, rules).0).into_iter().collect(),
        Junk::Zips => downloads().map(|at| clean::downloads(&at, now, rules).1).into_iter().collect(),
    };
    let size = if junk == Junk::Bin { recycle_bin() } else { piles.iter().map(Pile::total).sum() };
    Heap { junk, size, piles }
}

fn recycle_bin() -> u64 {
    let mut about: SHQUERYRBINFO = unsafe { std::mem::zeroed() };
    about.cbSize = size_of::<SHQUERYRBINFO>() as u32;
    if unsafe { SHQueryRecycleBinW(null(), &mut about) } == 0 { about.i64Size.max(0) as u64 } else { 0 }
}

/// Whether it can go to the Recycle Bin at all.
fn may_go(path: &Path) -> bool { path.is_absolute() && path.parent().is_some() && clean::is_meant(path) }

/// Moves it to the Recycle Bin. If it doesn't fit there, Windows asks before deleting it for good.
fn to_recycle_bin(path: &Path) -> Result<(), String> {
    if !may_go(path) { return Err("That can’t be removed".into()) }
    let _com = Com::new();
    move_to_bin(&[path])
}

/// Several, and what came of each. Small files go many at a time, as most of the time is lost on beginning and ending. What stayed is
/// tried once more by itself, so one that's in use doesn't hold up the others. Folders and big files, which Windows may ask about, always
/// go by themselves.
fn all_to_recycle_bin(paths: &[PathBuf]) -> Vec<Result<(), String>> {
    const MANY: usize = 100;
    const BIG: u64 = 256 << 20;
    let _com = Com::new();
    let small: Vec<&Path> = paths.iter().map(PathBuf::as_path).filter(|path| may_go(path) && std::fs::symlink_metadata(path).is_ok_and(|about| about.is_file() && about.len() < BIG)).collect();
    let mut gone: std::collections::HashSet<&Path> = Default::default();
    for some in small.chunks(MANY).filter(|some| some.len() > 1) {
        let _ = move_to_bin(some);
        gone.extend(some.iter().copied().filter(|path| std::fs::symlink_metadata(path).is_err_and(|why| why.kind() == std::io::ErrorKind::NotFound)));
    }
    let is_missing = |path: &Path| std::fs::symlink_metadata(path).is_err_and(|why| why.kind() == std::io::ErrorKind::NotFound);
    paths.iter().map(|path| match path.as_path() {
        path if gone.contains(path) => Ok(()),
        path if is_missing(path) => Err("That’s not there any more".into()),
        path => to_recycle_bin(path),
    }).collect()
}

fn move_to_bin(paths: &[&Path]) -> Result<(), String> {
    // Backslashes only, a nought after each and one more at the end: it's a list.
    let from: Vec<u16> = paths.iter().flat_map(|path| path.as_os_str().encode_wide().map(|l| if l == u16::from(b'/') { u16::from(b'\\') } else { l }).chain([0])).chain([0]).collect();
    let mut order: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    order.wFunc = FO_DELETE;
    order.pFrom = from.as_ptr();
    order.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING) as u16;
    let answer = unsafe { SHFileOperationW(&mut order) };
    if answer == 0 && order.fAnyOperationsAborted == 0 { Ok(()) } else { Err("Windows wouldn’t move that".into()) }
}

// ------------------------------------------------------------ what starts with Windows

/// Every name in a key, and the line that belongs to it.
fn lines(hive: HKEY, key: &str) -> Vec<(String, String)> {
    let mut opened = null_mut();
    if unsafe { RegOpenKeyExW(hive, wide(key).as_ptr(), 0, KEY_READ, &mut opened) } != 0 { return vec![] }
    let mut all = vec![];
    for at in 0.. {
        let (mut name, mut data) = ([0u16; 512], [0u16; 4096]);
        let (mut long, mut size, mut kind) = (512, 8192, 0);
        let result = unsafe { RegEnumValueW(opened, at, name.as_mut_ptr(), &mut long, null(), &mut kind, data.as_mut_ptr().cast(), &mut size) };
        // Too long for its room: there may still be others after it.
        if result == 234 { continue }
        if result != 0 { break }
        if kind != REG_SZ && kind != REG_EXPAND_SZ { continue }
        let mut full = [0u16; 4096];
        let filled = unsafe { ExpandEnvironmentStringsW(data.as_ptr(), full.as_mut_ptr(), 4096) };
        all.push((text(&name), if filled > 0 && filled <= 4096 { text(&full) } else { text(&data) }));
    }
    unsafe { RegCloseKey(opened) };
    all.retain(|(name, line)| !name.is_empty() && !line.trim().is_empty());
    all
}

fn approved(place: Place) -> (HKEY, String) {
    let hive = if matches!(place, Place::Mine | Place::Folder | Place::Store) { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE };
    let part = match place {
        Place::Mine | Place::Everyone => "Run",
        Place::Old => "Run32",
        Place::Folder | Place::Shared => "StartupFolder",
        // These have a place of their own, see below.
        Place::Store => "",
    };
    (hive, format!("{APPROVED}\\{part}"))
}

fn is_on(place: Place, name: &str) -> bool {
    let (hive, key) = approved(place);
    let (mut state, mut size) = ([0u8; 64], 64);
    let result = unsafe { RegGetValueW(hive, wide(&key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_BINARY, null_mut(), state.as_mut_ptr().cast(), &mut size) };
    startup::is_on((result == 0).then(|| &state[..size as usize]))
}

/// One that's written down, and the program it starts or its shortcut.
struct Entry {
    place: Place,
    key: String,
    program: PathBuf,
    /// What it's really about, when the program only starts another one.
    face: PathBuf,
}

/// The program that another one starts, in its folder or in the newest one for a version.
fn behind(program: &Path, line: &str) -> Option<PathBuf> {
    let name = startup::started_by(line)?;
    let home = program.parent()?;
    let versions = std::fs::read_dir(home).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("app-"));
    let mut found: Vec<PathBuf> = versions.map(|f| f.path().join(name)).chain([home.join(name)]).filter(|path| path.is_file()).collect();
    found.sort_by_key(|path| path.metadata().and_then(|about| about.modified()).ok());
    found.pop()
}

/// Every one of them, except the ones from the Microsoft Store.
fn entries() -> Vec<Entry> {
    let mut all = vec![];
    for (place, hive, key) in [(Place::Mine, HKEY_CURRENT_USER, RUN), (Place::Everyone, HKEY_LOCAL_MACHINE, RUN), (Place::Old, HKEY_LOCAL_MACHINE, RUN_OLD)] {
        all.extend(lines(hive, key).into_iter().map(|(key, line)| {
            let program = PathBuf::from(startup::program(&line));
            Entry { place, key, face: behind(&program, &line).unwrap_or_else(|| program.clone()), program }
        }));
    }
    for (place, root) in [(Place::Folder, folder("APPDATA")), (Place::Shared, folder("PROGRAMDATA"))] {
        let Some(root) = root else { continue };
        let files = std::fs::read_dir(root.join("Microsoft\\Windows\\Start Menu\\Programs\\Startup")).into_iter().flatten().flatten();
        let files = files.map(|f| Entry { place, key: f.file_name().to_string_lossy().into_owned(), program: f.path(), face: f.path() });
        all.extend(files.filter(|entry| !entry.key.eq_ignore_ascii_case("desktop.ini")));
    }
    all
}

/// What a program calls itself.
fn own_name(program: &Path) -> Option<String> {
    let path = wide(&program.to_string_lossy());
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), null_mut());
        if size == 0 { return None }
        let mut about = vec![0u8; size as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, about.as_mut_ptr().cast()) == 0 { return None }
        let (mut spot, mut long) = (null_mut(), 0);
        if VerQueryValueW(about.as_ptr().cast(), wide("\\VarFileInfo\\Translation").as_ptr(), &mut spot, &mut long) == 0 || long < 4 { return None }
        let [language, letters] = *spot.cast::<[u16; 2]>();
        let read = |what: &str| {
            let (mut spot, mut long) = (null_mut(), 0);
            let asked = wide(&format!("\\StringFileInfo\\{language:04x}{letters:04x}\\{what}"));
            (VerQueryValueW(about.as_ptr().cast(), asked.as_ptr(), &mut spot, &mut long) != 0 && long > 1).then(|| text(std::slice::from_raw_parts(spot.cast::<u16>(), long as usize)))
        };
        [read("ProductName"), read("FileDescription")].into_iter().flatten().map(|name| name.trim().to_owned()).find(|name| (2..=32).contains(&name.chars().count()) && !name.contains("Operating System"))
    }
}

/// The same icon as `picture` gives, from the list that Windows has bigger ones in.
fn big_picture(path: *const u16, flags: u32) -> Option<image::RgbaImage> {
    const IMAGE_LIST: windows_sys::core::GUID = windows_sys::core::GUID::from_u128(0x46EB5926_582E_4017_9FDF_E8998DAA0950);
    unsafe {
        let mut about: SHFILEINFOW = std::mem::zeroed();
        if SHGetFileInfoW(path, 0, &mut about, size_of::<SHFILEINFOW>() as u32, flags | SHGFI_SYSICONINDEX) == 0 { return None }
        let mut list = null_mut();
        if SHGetImageList(SHIL_EXTRALARGE as i32, &IMAGE_LIST, &mut list) < 0 || list.is_null() { return None }
        drawn(list as isize, about.iIcon)
    }
}

fn picture(path: &Path) -> Option<image::RgbaImage> {
    let size = size_of::<SHFILEINFOW>() as u32;
    unsafe {
        let mut about: SHFILEINFOW = std::mem::zeroed();
        let list = SHGetFileInfoW(wide(&path.to_string_lossy()).as_ptr(), 0, &mut about, size, SHGFI_SYSICONINDEX | SHGFI_LARGEICON);
        // The one Windows gives a program that has none says nothing. Its first letter is better.
        let mut plain: SHFILEINFOW = std::mem::zeroed();
        SHGetFileInfoW(wide("x.exe").as_ptr(), FILE_ATTRIBUTE_NORMAL, &mut plain, size, SHGFI_SYSICONINDEX | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES);
        if list == 0 || about.iIcon == plain.iIcon { return None }
        drawn(list as isize, about.iIcon)
    }
}

/// One from Windows' own list of icons. Taken from there it has no arrow on it when it's a shortcut's.
unsafe fn drawn(list: isize, at: i32) -> Option<image::RgbaImage> {
    unsafe {
        let icon = ImageList_GetIcon(list, at, ILD_NORMAL);
        if icon.is_null() { return None }
        let mut parts: ICONINFO = std::mem::zeroed();
        let got = GetIconInfo(icon, &mut parts) != 0;
        DestroyIcon(icon);
        if !got { return None }
        let mut map: BITMAP = std::mem::zeroed();
        GetObjectW(parts.hbmColor, size_of::<BITMAP>() as i32, (&raw mut map).cast());
        let (w, h) = (map.bmWidth, map.bmHeight);
        let mut dots = vec![0u8; (w.max(0) * h.max(0) * 4) as usize];
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let screen = GetDC(null_mut());
        let lines = if dots.is_empty() { 0 } else { GetDIBits(screen, parts.hbmColor, 0, h as u32, dots.as_mut_ptr().cast(), &mut info, DIB_RGB_COLORS) };
        ReleaseDC(null_mut(), screen);
        DeleteObject(parts.hbmColor);
        DeleteObject(parts.hbmMask);
        // Very old icons don't say what's see-through.
        if lines == 0 || dots.chunks_exact(4).all(|dot| dot[3] == 0) { return None }
        dots.chunks_exact_mut(4).for_each(|dot| dot.swap(0, 2));
        image::RgbaImage::from_raw(w as u32, h as u32, dots)
    }
}

// ------------------------------------------------------------ the ones from the Microsoft Store

const PACKAGES: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";
const TASKS: &str = "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\SystemAppData";

/// A start-up task of a Store app. Its key is `family\\task`, the way Windows has it.
struct Task { key: String, on: bool, home: PathBuf, app: String }

fn keys(at: &str) -> Vec<String> {
    let mut opened = null_mut();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(at).as_ptr(), 0, KEY_READ, &mut opened) } != 0 { return vec![] }
    let mut all = vec![];
    for at in 0.. {
        let (mut name, mut long) = ([0u16; 256], 256);
        if unsafe { RegEnumKeyExW(opened, at, name.as_mut_ptr(), &mut long, null(), null_mut(), null_mut(), null_mut()) } != 0 { break }
        all.push(text(&name));
    }
    unsafe { RegCloseKey(opened) };
    all
}

fn state(key: &str) -> Option<u32> {
    let (mut state, mut size) = (0u32, 4);
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(&format!("{TASKS}\\{key}")).as_ptr(), wide("State").as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&raw mut state).cast(), &mut size) };
    (result == 0).then_some(state)
}

fn tasks() -> Vec<Task> {
    // Where each package is. An app that was removed can leave its tasks behind, and those aren't here any more.
    let homes: HashMap<String, (PathBuf, String)> = keys(PACKAGES).into_iter().filter_map(|full| {
        let (mut room, mut size) = ([0u16; 1024], 2048);
        let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(&format!("{PACKAGES}\\{full}")).as_ptr(), wide("PackageRootFolder").as_ptr(), RRF_RT_REG_SZ, null_mut(), room.as_mut_ptr().cast(), &mut size) };
        (result == 0).then_some((startup::family(&full)?, (PathBuf::from(text(&room)), full)))
    }).collect();
    let mut all = vec![];
    for (family, (home, full)) in homes {
        let found: Vec<(String, bool)> = keys(&format!("{TASKS}\\{family}")).into_iter()
            .filter_map(|task| Some((task.clone(), startup::store_is_on(state(&format!("{family}\\{task}"))?)?))).collect();
        if found.is_empty() { continue }
        // Some apps, such as Copilot, live elsewhere and only have their list where the others are.
        let usual = folder("ProgramFiles").map(|at| at.join("WindowsApps").join(&full));
        let Some(manifest) = [Some(home.clone()), usual].into_iter().flatten().find_map(|at| std::fs::read_to_string(at.join("AppxManifest.xml")).ok()) else { continue };
        all.extend(found.into_iter().filter_map(|(task, on)| {
            let app = startup::store_app(&manifest, &task)?;
            Some(Task { key: format!("{family}\\{task}"), on, home: home.clone(), app: format!("shell:AppsFolder\\{family}!{app}") })
        }));
    }
    all
}

/// What a Store app is called in the Start menu, and its logo there.
fn store_face(app: &str) -> (Option<String>, Option<image::RgbaImage>) {
    unsafe {
        let mut place = null_mut();
        if SHParseDisplayName(wide(app).as_ptr(), null_mut(), &mut place, 0, null_mut()) < 0 || place.is_null() { return (None, None) }
        let mut about: SHFILEINFOW = std::mem::zeroed();
        let list = SHGetFileInfoW(place.cast(), 0, &mut about, size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_DISPLAYNAME | SHGFI_SYSICONINDEX | SHGFI_LARGEICON);
        CoTaskMemFree(place.cast());
        if list == 0 { return (None, None) }
        (Some(text(&about.szDisplayName)).filter(|name| !name.trim().is_empty()), drawn(list as isize, about.iIcon))
    }
}

fn with_store_app<T>(app: &str, use_it: impl FnOnce(*const u16) -> Option<T>) -> Option<T> {
    unsafe {
        let mut place = null_mut();
        if SHParseDisplayName(wide(app).as_ptr(), null_mut(), &mut place, 0, null_mut()) < 0 || place.is_null() { return None }
        let end = use_it(place.cast());
        CoTaskMemFree(place.cast());
        end
    }
}

/// Every app from the Microsoft Store that's in the Start menu.
fn store_things() -> Vec<Thing> {
    let usual = folder("ProgramFiles").map(|at| at.join("WindowsApps"));
    let mut all = vec![];
    for full in keys(PACKAGES) {
        let Some(family) = startup::family(&full) else { continue };
        let (mut room, mut size) = ([0u16; 1024], 2048);
        let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(&format!("{PACKAGES}\\{full}")).as_ptr(), wide("PackageRootFolder").as_ptr(), RRF_RT_REG_SZ, null_mut(), room.as_mut_ptr().cast(), &mut size) };
        let homes = [(result == 0).then(|| PathBuf::from(text(&room))), usual.as_ref().map(|at| at.join(&full))];
        let Some(manifest) = homes.into_iter().flatten().find_map(|at| std::fs::read_to_string(at.join("AppxManifest.xml")).ok()) else { continue };
        for app in find::store_apps(&manifest) {
            let app = format!("shell:AppsFolder\\{family}!{app}");
            let name = with_store_app(&app, |place| unsafe {
                let mut about: SHFILEINFOW = std::mem::zeroed();
                (SHGetFileInfoW(place, 0, &mut about, size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_DISPLAYNAME) != 0).then(|| text(&about.szDisplayName))
            });
            // One without a name of its own isn't meant to be seen.
            if let Some(name) = name.filter(|name| !name.trim().is_empty() && !name.starts_with("ms-resource") && !name.contains('!')) { all.push(Thing::new(name, "App", Target::Store(app))) }
        }
    }
    all
}

/// Every shortcut in the Start menu, this person's own and everyone's.
fn shortcuts() -> Vec<Thing> {
    let mut left: Vec<PathBuf> = [folder("APPDATA"), folder("PROGRAMDATA")].into_iter().flatten().map(|at| at.join("Microsoft\\Windows\\Start Menu\\Programs")).collect();
    let mut all = vec![];
    while let Some(at) = left.pop() {
        for entry in std::fs::read_dir(at).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) { left.push(path); continue }
            let ending = path.extension().unwrap_or_default().to_ascii_lowercase();
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if (ending == "lnk" || ending == "appref-ms") && !find::is_extra(&name) { all.push(Thing::new(name, "App", Target::Shortcut(path))) }
        }
    }
    all
}

/// Windows' own window for picking a folder. It's only there as a list of functions, in this order.
fn pick_folder() -> Option<PathBuf> {
    use std::ffi::c_void;
    use windows_sys::core::{GUID, HRESULT};
    const DIALOG: GUID = GUID::from_u128(0xDC1C5A9C_E88A_4DDE_A5A1_60F82A20AEF7);
    const OPENS: GUID = GUID::from_u128(0xD57C7288_D4AD_4768_BE02_9D969532D960);
    const RELEASE: usize = 2;
    const SHOW: usize = 3;
    const SET_OPTIONS: usize = 9;
    const GET_RESULT: usize = 20;
    const GET_NAME: usize = 5;
    /// Folders, and only ones that are really on a disk.
    const FOLDERS: u32 = 0x20 | 0x40 | 0x800;
    const AS_PATH: u32 = 0x8005_8000;
    type One = *mut c_void;
    /// The function at this place in the object's own list.
    unsafe fn at<F: std::marker::Copy>(one: One, place: usize) -> F { unsafe { *(*one.cast::<*const One>()).add(place).cast::<F>() } }
    let _com = Com::new();
    unsafe {
        let mut dialog: One = null_mut();
        if CoCreateInstance(&DIALOG, null_mut(), CLSCTX_INPROC_SERVER, &OPENS, &mut dialog) < 0 || dialog.is_null() { return None }
        let release = |one: One| at::<unsafe extern "system" fn(One) -> u32>(one, RELEASE)(one);
        at::<unsafe extern "system" fn(One, u32) -> HRESULT>(dialog, SET_OPTIONS)(dialog, FOLDERS);
        let mut picked = None;
        // In front of the window it was asked from. It says no when it's cancelled.
        if at::<unsafe extern "system" fn(One, *mut c_void) -> HRESULT>(dialog, SHOW)(dialog, GetForegroundWindow()) >= 0 {
            let mut one: One = null_mut();
            if at::<unsafe extern "system" fn(One, *mut One) -> HRESULT>(dialog, GET_RESULT)(dialog, &mut one) >= 0 && !one.is_null() {
                let mut name: *mut u16 = null_mut();
                if at::<unsafe extern "system" fn(One, u32, *mut *mut u16) -> HRESULT>(one, GET_NAME)(one, AS_PATH, &mut name) >= 0 && !name.is_null() {
                    let long = (0..).take_while(|n| *name.add(*n) != 0).count();
                    picked = Some(PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(name, long))));
                    CoTaskMemFree(name.cast());
                }
                release(one);
            }
        }
        release(dialog);
        picked.filter(|path| path.is_absolute())
    }
}

fn letter_of(path: &Path) -> Option<char> {
    let words = path.to_string_lossy();
    let mut letters = words.trim_start_matches(r"\\?\").chars();
    let letter = letters.next().filter(char::is_ascii_alphabetic)?;
    (letters.next() == Some(':')).then(|| letter.to_ascii_uppercase())
}

/// The same as Task Manager writes.
fn set_task(key: &str, on: bool) -> u32 {
    // Set by whoever looks after the PC.
    if matches!(state(key), Some(3 | 4)) { return 5 }
    let at = wide(&format!("{TASKS}\\{key}"));
    let write = |name: &str, number: u64, kind: u32, size: u32| unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, at.as_ptr(), wide(name).as_ptr(), kind, (&raw const number).cast(), size) };
    let result = write("State", if on { 2 } else { 1 }, REG_DWORD, 4);
    if result == 0 && !on { write("LastDisabledTime", (now() / 10_000_000).saturating_sub(EPOCH), REG_DWORD, 4); }
    if result == 0 && on { write("UserEnabledStartupOnce", 1, REG_DWORD, 4); }
    result
}

/// What an app has used so far: milliseconds of the processor and bytes of memory. And for how many milliseconds it's been running.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Used { time: u64, memory: u64, since: u64 }

/// Every program that's running: where it is, how long it kept the processor busy in milliseconds, and its memory.
fn running() -> Vec<(String, Used)> {
    let (mut all, now) = (vec![], SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64 + EPOCH * 1000);
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE { return all }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
            if !process.is_null() {
                let (mut path, mut long) = ([0u16; 1024], 1024);
                let none = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
                let (mut made, mut ended, mut kernel, mut user) = (none, none, none, none);
                let mut memory: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                memory.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                if QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut long) != 0 {
                    GetProcessTimes(process, &mut made, &mut ended, &mut kernel, &mut user);
                    GetProcessMemoryInfo(process, &mut memory, memory.cb);
                    let ms = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) / 10_000;
                    all.push((text(&path).to_lowercase(), Used { time: ms(kernel) + ms(user), memory: memory.WorkingSetSize as u64, since: now.saturating_sub(ms(made)) }));
                }
                CloseHandle(process);
            }
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
    }
    all
}

/// How long this program kept the processor busy until it was up. After that it looks through the drives, and that's no weight at startup.
static OWN_START: OnceLock<u64> = OnceLock::new();

fn busy() -> u64 {
    let none = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut made, mut ended, mut kernel, mut user) = (none, none, none, none);
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut kernel, &mut user) };
    [kernel, user].map(|t| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) / 10_000).iter().sum()
}

/// For this program itself, which is known better than what can be seen from outside.
fn own_weight(program: &Path) -> Option<Weight> {
    let this = std::env::current_exe().ok()?;
    let same = |path: &Path| path.to_string_lossy().to_lowercase().replace('/', "\\");
    (same(program) == same(&this)).then(|| startup::weight(*OWN_START.get_or_init(busy)))
}

/// Adds up what an app's processes use. They're often in folders beside or below the one that's started.
fn used(program: &Path, running: &[(String, Used)]) -> Option<Used> {
    let whole = program.to_string_lossy().to_lowercase().replace('/', "\\");
    let home = program.parent()?.to_string_lossy().to_lowercase().replace('/', "\\") + "\\";
    // Windows' own folder, and a drive's, hold programs that have nothing to do with each other.
    let shared = home.contains("\\windows\\") || home.matches('\\').count() < 3;
    let mine: Vec<_> = running.iter().filter(|(path, _)| if shared { *path == whole } else { path.starts_with(&home) }).collect();
    (!mine.is_empty()).then(|| mine.iter().fold(Used::default(), |sum, (_, one)| Used { time: sum.time + one.time, memory: sum.memory + one.memory, since: sum.since.max(one.since) }))
}

/// Seconds from 1601, where Windows starts counting, to 1970.
const EPOCH: u64 = 11_644_473_600;

fn now() -> u64 {
    (SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() + EPOCH) * 10_000_000
}

fn copy(pc: &Real, item: &Item, to: &To, days: Option<u32>, sure: bool, progress: &Progress) -> Result<Done, Trouble> {
    let Some(free) = pc.room(to) else { return Err(Trouble::Away) };
    // It may also only seem to be somewhere else, by way of a link.
    let is_there = |from: &PathBuf| match to {
        To::Drive(letter) => letter_of(from) == Some(*letter) || from.canonicalize().is_ok_and(|real| letter_of(&real) == Some(*letter)),
        To::Folder { .. } => to.has(from),
    };
    if item.from.iter().any(is_there) { return Err(Trouble::Same) }
    let home = pc.copies_folder(item, to);
    // Another drive may have got its letter. Someone who asks for it by hand knows which one is there.
    if !sure && item.copies > 0 && !home.parent().is_some_and(Path::is_dir) { return Err(Trouble::Away) }
    let now = now() / 10_000_000 - EPOCH;
    let at = now as i64 + pc.ahead(now);
    // A file in the cloud can't have two names, as those on a drive have.
    let (make, make_room): (Make, MakeRoom) = match to { To::Drive(_) => (backup::copy, backup::make_room), To::Folder { .. } => (apart::copy, apart::make_room) };
    let end = make(&item.from, &home, at, days, Some(free), progress);
    if end == Err(Trouble::Full) && days.is_some_and(|days| make_room(&home, at, days)) {
        return make(&item.from, &home, at, days, pc.room(to), progress);
    }
    end
}

type Make = fn(&[PathBuf], &Path, i64, Option<u32>, Option<u64>, &Progress) -> Result<Done, Trouble>;
type MakeRoom = fn(&Path, i64, u32) -> bool;

/// How much can still be written there, also in a folder that's really somewhere else.
fn free_in(folder: &Path) -> Option<u64> {
    let mut free = 0;
    (unsafe { GetDiskFreeSpaceExW(wide(&format!("{}\\", folder.to_string_lossy().trim_end_matches(['/', '\\']))).as_ptr(), &mut free, null_mut(), null_mut()) } != 0).then_some(free)
}

impl Machine for Real {
    /// The drives inside the PC, and sticks and cards if they're wanted. Not the network.
    fn drives(&self, usb: bool) -> Vec<Space> {
        // A card reader without a card is no reason for Windows to put up a message.
        unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, null_mut()) };
        let there = unsafe { GetLogicalDrives() };
        let inside = (0..26u8).filter(|at| there >> at & 1 == 1).filter_map(|at| {
            let letter = (b'A' + at) as char;
            let root = wide(&format!("{letter}:\\"));
            let (mut free, mut total, mut name) = (0, 0, [0u16; 256]);
            let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
            if kind != FIXED && !(usb && kind == LOOSE) { return None }
            unsafe {
                if GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, null_mut()) == 0 { return None }
                GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), 256, null_mut(), null_mut(), null_mut(), null_mut(), 0);
            }
            let name = text(&name);
            // The one that Google's program makes up for what's in the cloud. It isn't in the PC, and nothing can be written beside its folders.
            if name == "Google Drive" { return None }
            Some(Space { letter, name: if name.is_empty() { "Local Disk".into() } else { name }, free, total, loose: kind == LOOSE })
        });
        inside.collect()
    }

    fn look(&self, letter: char, speed: Speed, progress: &Progress) -> Option<Drive> {
        let helpers = speed.helpers(std::thread::available_parallelism().map_or(4, |n| n.get()));
        let mut drive = scan::drive(Path::new(&format!("{letter}:\\")), helpers, progress)?;
        if let Some(space) = self.drives(true).into_iter().find(|space| space.letter == letter) { drive.settle(space.used()) }
        Some(drive)
    }

    fn games(&self) -> Vec<Game> {
        steam_folder().iter().flat_map(|steam| steam::libraries(steam)).flat_map(|library| steam::games(&library)).collect()
    }

    fn art(&self, app: u32) -> Option<image::RgbaImage> {
        let open = |path: PathBuf| image::load_from_memory(&std::fs::read(path).ok()?).ok().map(image::DynamicImage::into_rgba8);
        // Some are only there so that something is.
        steam::banners(&steam_folder()?, app).into_iter().filter_map(open).find(|art| !crate::crop::Columns::of(art).is_empty())
    }

    fn heaps(&self, rules: Rules) -> Vec<Heap> {
        // All at once, as each waits for something else: the Recycle Bin, or a folder of its own.
        std::thread::scope(|scope| Junk::ALL.map(|junk| scope.spawn(move || heap(junk, rules))).into_iter().map(|one| one.join().expect("only looks")).collect())
    }

    fn starts(&self, weights: &HashMap<String, Weight>) -> Vec<Start> {
        let _com = Com::new();
        let running = running();
        let mut all: Vec<Start> = entries().into_iter().map(|Entry { place, key, program, face }| {
            // A shortcut has the name someone gave it.
            let name = match key.strip_suffix(".lnk") {
                Some(plain) => plain.to_owned(),
                None => startup::name(own_name(&face).as_deref(), &key),
            };
            let mut start = Start { on: is_on(place, &key), place, key, name, weight: None, picture: picture(&face).map(Arc::new) };
            start.weight = own_weight(&program).or_else(|| weights.get(&start.id()).copied()).or_else(|| used(&program, &running).map(|used| startup::guess(used.memory)));
            start
        }).collect();
        all.extend(tasks().into_iter().map(|Task { key, on, home, app }| {
            let (name, picture) = store_face(&app);
            let plain = key.split('_').next().and_then(|name| name.rsplit('.').next()).unwrap_or(&key);
            let mut start = Start { place: Place::Store, on, name: name.unwrap_or_else(|| startup::name(None, plain)), key, weight: None, picture: picture.map(Arc::new) };
            start.weight = weights.get(&start.id()).copied().or_else(|| used(&home.join("app"), &running).map(|used| startup::guess(used.memory)));
            start
        }));
        startup::tell_apart(&mut all);
        startup::sort(&mut all);
        all
    }

    fn weigh(&self) -> HashMap<String, Weight> {
        let running = running();
        let all = entries().into_iter().map(|entry| (entry.place, entry.key, entry.program));
        all.chain(tasks().into_iter().map(|task| (Place::Store, task.key, task.home.join("app")))).filter_map(|(place, key, program)| {
            let weight = own_weight(&program).or_else(|| used(&program, &running).and_then(|used| startup::measured(used.time, used.since)))?;
            Some((format!("{place:?}/{key}"), weight))
        }).collect()
    }

    fn is_up(&self) {
        OWN_START.get_or_init(busy);
    }

    fn show(&self, path: &Path) {
        let path = path.to_string_lossy().replace('/', "\\");
        open("explorer.exe", Some(&format!("/select,\"{path}\"")));
    }

    fn windows_page(&self, address: &str) {
        open(address, None);
    }

    fn may_start_along(&self) -> bool { true }

    fn index(&self, everywhere: bool, stop: &AtomicBool) -> Index {
        let _com = Com::new();
        let mut things: Vec<Thing> = self.games().into_iter().map(|game| Thing::new(game.name, "Game", Target::Game(game.app))).collect();
        for more in shortcuts().into_iter().chain(store_things()) {
            if !things.iter().any(|known| known.name.eq_ignore_ascii_case(&more.name)) { things.push(more) }
        }
        things.extend(find::settings());
        let mut roots: Vec<PathBuf> = folder("USERPROFILE").into_iter().collect();
        // Folders that were moved somewhere else.
        for (name, usual) in [("Personal", "Documents"), ("Desktop", "Desktop"), ("My Pictures", "Pictures"), ("My Video", "Videos"), ("My Music", "Music")] {
            if let Some(path) = own_folder(name, usual).filter(|path| !roots.iter().any(|root| path.starts_with(root))) { roots.push(path) }
        }
        roots.extend(downloads().filter(|path| !roots.iter().any(|root| path.starts_with(root))));
        if everywhere { roots.extend(self.drives(false).iter().map(|space| PathBuf::from(format!("{}:\\", space.letter)))) }
        let files: Files = find::files(&roots, if everywhere { 2_000_000 } else { 1_000_000 }, stop);
        Index { things, files }
    }

    fn face(&self, target: &Target) -> Option<image::RgbaImage> {
        let _com = Com::new();
        match target {
            Target::Game(app) => self.art(*app),
            Target::Shortcut(path) => big_picture(wide(&path.to_string_lossy()).as_ptr(), 0),
            Target::Store(app) => with_store_app(app, |place| big_picture(place, SHGFI_PIDL)),
            _ => None,
        }
    }

    fn open(&self, target: &Target) -> Result<(), String> {
        let _com = Com::new();
        if target.path().is_some_and(|path| !path.exists()) { return Err("That’s not there any more".into()) }
        let done = match target {
            // The same as File Explorer does it.
            Target::File(path) => open_in(&path.to_string_lossy(), None, path.parent()),
            Target::Shortcut(path) | Target::Folder(path) => open(&path.to_string_lossy(), None),
            Target::Store(app) => open(app, None),
            Target::Game(app) => open(&format!("steam://rungameid/{app}"), None),
            Target::Page(page) => open(page, None),
        };
        done.then_some(()).ok_or_else(|| "Windows couldn’t open that".into())
    }

    fn own_drive(&self) -> char {
        folder("SystemRoot").as_deref().and_then(letter_of).unwrap_or('C')
    }

    fn ahead(&self, now: u64) -> i64 { popup::careful::ahead_of_utc(now) }

    fn offers(&self) -> Vec<Offer> {
        let _quietly = Quietly::new();
        let documents = own_folder("Personal", "Documents");
        let home = folder("USERPROFILE");
        let places = Places {
            documents: documents.clone(),
            saved_games: own_folder("{4C5C32FF-BB9D-43B0-B5B4-2D72E54EAAA4}", "Saved Games"),
            roaming: folder("APPDATA"),
            local: folder("LOCALAPPDATA"),
            local_low: home.map(|home| home.join("AppData\\LocalLow")),
            steam: steam_folder(),
        };
        let mut all = saves::find(&places, &self.games());
        for (name, path) in [("Documents", documents), ("Pictures", own_folder("My Pictures", "Pictures")), ("Desktop", own_folder("Desktop", "Desktop")), ("Videos", own_folder("My Video", "Videos")), ("Music", own_folder("My Music", "Music"))] {
            let Some(path) = path else { continue };
            let size = backup::size(&path);
            if size > 0 { all.push(Offer { name: name.into(), app: None, game: false, from: vec![path], size }) }
        }
        all
    }

    fn pick_folder(&self) -> Option<PathBuf> { pick_folder() }

    fn pc(&self) -> String { std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".into()) }

    fn kit_place(&self) -> Option<To> {
        let settings = std::fs::read(folder("APPDATA")?.join("Kit\\settings.json")).ok()?;
        To::of_kit(&serde_json::from_slice(&settings).ok()?)
    }

    fn room(&self, to: &To) -> Option<u64> {
        match to {
            To::Drive(letter) => self.drives(true).into_iter().find(|space| space.letter == *letter).map(|space| space.free),
            // Not every place knows how much it has left.
            To::Folder { path, .. } => path.is_dir().then(|| free_in(path).unwrap_or(u64::MAX)),
        }
    }

    fn copies(&self, item: &Item, to: &To) -> Vec<Copy> {
        let home = self.copies_folder(item, to);
        match to { To::Drive(_) => backup::copies(&home), To::Folder { .. } => apart::copies(&home) }
    }

    fn has_anothers(&self, folder: &str, to: &To, from: &[PathBuf]) -> bool { backup::is_anothers(&to.all(&self.pc()).join(folder), from) }

    fn copy(&self, item: &Item, to: &To, days: u32, sure: bool, progress: &Progress) -> Result<Done, Trouble> {
        let _quietly = Quietly::new();
        copy(self, item, to, Some(days), sure, progress)
    }

    fn go_back(&self, item: &Item, chosen: &Copy, to: &To) -> Result<(), String> {
        // Without thinning out, or the very one that's wanted could go.
        match copy(self, item, to, None, true, &Progress::default()) {
            // There's nothing left that could be lost.
            Err(Trouble::Gone) => {}
            Ok(done) if done.missed == 0 => {}
            Ok(_) | Err(Trouble::Missed(_)) => return Err(format!("Close {} first", item.name)),
            Err(Trouble::Full) => return Err(format!("{} is full", to.name())),
            Err(Trouble::Away) => return Err(to.away()),
            Err(Trouble::Same) => return Err(format!("It’s {}", to.same())),
            Err(Trouble::Failed(why)) => return Err(why),
        }
        let mut away = |path: &Path| to_recycle_bin(path);
        let away: Option<&mut dyn FnMut(&Path) -> Result<(), String>> = if item.game { Some(&mut away) } else { None };
        match to {
            To::Drive(_) => backup::restore(&chosen.path, &item.from, away),
            To::Folder { .. } => apart::restore(&self.copies_folder(item, to), chosen.at, &item.from, away),
        }.map(|_| ())
    }

    /// Going through a drive takes a lot for a moment, and Windows keeps that set aside unless it's told not to.
    fn rest(&self) {
        // The version of the question, and no flags.
        let about = [1u32, 0];
        unsafe { HeapSetInformation(GetProcessHeap(), HeapOptimizeResources, (&raw const about).cast(), size_of_val(&about)) };
    }

    fn clear(&self, heap: &Heap) -> Result<u64, String> {
        match heap.junk {
            Junk::Bin => {
                let _com = Com::new();
                // How much there was is known already, and adding it up again takes long with a lot in there. It says no if it was empty.
                let done = unsafe { SHEmptyRecycleBinW(null_mut(), null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) } >= 0;
                let left = recycle_bin();
                Ok(if done || left > 0 { heap.size.saturating_sub(left) } else { 0 })
            }
            junk if junk.safe() => Ok(heap.piles.iter().map(|pile| clean::clear(pile, SystemTime::now())).sum()),
            junk => {
                let rules = heap.piles.first().map(|pile| pile.rules).unwrap_or_default();
                let (paths, sizes): (Vec<_>, Vec<_>) = clean::still(&heap.piles, &self::heap(junk, rules).piles).into_iter().unzip();
                Ok(all_to_recycle_bin(&paths).iter().zip(sizes).filter(|(end, _)| end.is_ok()).map(|(_, size)| size).sum())
            }
        }
    }

    fn recycle(&self, path: &Path) -> Result<(), String> {
        to_recycle_bin(path)
    }

    fn recycle_all(&self, paths: &[PathBuf]) -> Vec<Result<(), String>> { all_to_recycle_bin(paths) }

    fn uninstall(&self, app: Option<u32>) {
        match app {
            Some(app) => open(&format!("steam://uninstall/{app}"), None),
            None => open("ms-settings:appsfeatures", None),
        };
    }

    fn set_start(&self, start: &Start, on: bool) -> Result<(), String> {
        let result = if start.place == Place::Store {
            set_task(&start.key, on)
        } else {
            let (hive, key) = approved(start.place);
            let state = startup::remember(on, now());
            unsafe { RegSetKeyValueW(hive, wide(&key).as_ptr(), wide(&start.key).as_ptr(), REG_BINARY, state.as_ptr().cast(), 12) }
        };
        match result {
            0 => Ok(()),
            5 => Err("Only an administrator can change that one".into()),
            _ => Err("Windows refused that".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_this_app_does_later_is_no_weight_at_startup() {
        let this = std::env::current_exe().unwrap();
        OWN_START.get_or_init(|| 120);
        let since = std::time::Instant::now();
        // By what it did, as other tests or programs may be busy too.
        while busy() <= 1000 {
            assert!(since.elapsed().as_secs() < 60, "it can't be told how busy it is");
        }
        assert_eq!(own_weight(&this), Some(Weight::Light));
        assert_eq!(own_weight(Path::new(&this.to_string_lossy().to_uppercase())), Some(Weight::Light), "however it's written down");
        assert_eq!(own_weight(Path::new("C:\\Apps\\Other\\other.exe")), None);
    }

    #[test]
    fn what_runs_is_measured_with_how_long_it_has() {
        let own = std::env::current_exe().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        let mine = used(&own, &running()).unwrap();
        assert!(mine.memory > 0 && (20..600_000).contains(&mine.since), "{mine:?}");
        // The oldest of an app's processes says how long it's been there.
        let of = |name: &str, time, since| (format!("c:\\apps\\thing\\{name}.exe"), Used { time, memory: 5, since });
        let all = [of("thing", 400, 7_200_000), of("helper", 900, 60_000), ("c:\\apps\\other\\other.exe".into(), Used { time: 9, memory: 9, since: 9 })];
        assert_eq!(used(Path::new("C:\\Apps\\Thing\\thing.exe"), &all), Some(Used { time: 1300, memory: 10, since: 7_200_000 }));
    }

    #[test]
    fn copies_go_to_a_folder_and_come_back() {
        let home = std::env::temp_dir().join(format!("tidy-folder-{}", std::process::id()));
        let (own, place) = (home.join("own"), home.join("My Drive"));
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("a.sav"), "old").unwrap();
        let to = To::Folder { name: "Google Drive".into(), path: place.clone() };
        let item = Item { name: "Game".into(), app: None, game: false, from: vec![own.clone()], folder: "Game".into(), sure: 0, waits: 0, trouble: None, copies: 0, size: 0 };
        let copy = || Real.copy(&item, &to, 90, false, &Progress::default());
        // Not there, so nothing's made either.
        assert_eq!(copy(), Err(Trouble::Away));
        assert!(!place.exists());
        std::fs::create_dir_all(&place).unwrap();
        assert!(copy().unwrap().new && !copy().unwrap().new);
        let newest = place.join("Tidy Backup").join(Real.pc()).join("Game").join("Newest").join("own").join("a.sav");
        assert_eq!(std::fs::read_to_string(&newest).unwrap(), "old");
        std::fs::write(own.join("a.sav"), "newer").unwrap();
        let first = Real.copies(&item, &to).remove(0);
        Real.go_back(&item, &first, &to).unwrap();
        // How it was before that was copied too.
        assert_eq!((std::fs::read_to_string(own.join("a.sav")).unwrap(), std::fs::read_to_string(&newest).unwrap()), ("old".into(), "newer".into()));
        assert_eq!(Real.copies(&item, &to).len(), 2);
        // Something that's in the place already.
        let inside = Item { from: vec![place.join("Tidy Backup")], ..item.clone() };
        assert_eq!(Real.copy(&inside, &to, 90, true, &Progress::default()), Err(Trouble::Same));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_name_with_a_dot_at_its_end_never_takes_the_one_without() {
        let home = std::env::temp_dir().join(format!("tidy-dot-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("note"), "keep").unwrap();
        assert!(to_recycle_bin(&home.join("note.")).is_err());
        let there = home.join("note").exists();
        let _ = std::fs::remove_dir_all(&home);
        assert!(there);
    }

    /// Puts made-up files in the real Recycle Bin, so it's only run when that's all right.
    #[test]
    #[ignore = "fills the Recycle Bin a little"]
    fn one_in_use_holds_up_none_of_the_others() {
        use std::os::windows::fs::OpenOptionsExt;
        let home = std::env::temp_dir().join(format!("tidy-many-{}", std::process::id()));
        std::fs::create_dir_all(home.join("folder")).unwrap();
        std::fs::write(home.join("folder").join("in.txt"), "in").unwrap();
        let mut paths: Vec<PathBuf> = (0..230).map(|n| home.join(format!("old {n}.txt"))).collect();
        for path in &paths { std::fs::write(path, "made up").unwrap() }
        paths.extend([home.join("folder"), home.join("was never there.txt"), home.join("old 1.")]);
        // Wine asks about one in use, and nobody's there to answer.
        let held = std::env::var_os("WINEPREFIX").is_none().then(|| std::fs::File::options().read(true).share_mode(1).open(&paths[150]).unwrap());
        let since = std::time::Instant::now();
        let ends = all_to_recycle_bin(&paths);
        println!("{} went in {:?}", ends.iter().filter(|end| end.is_ok()).count(), since.elapsed());
        let there: Vec<bool> = paths.iter().map(|path| path.exists()).collect();
        let in_use = held.map(|_| 150);
        let _ = std::fs::remove_dir_all(&home);
        for (at, end) in ends.iter().enumerate() { assert_eq!((end.is_ok(), there[at]), if Some(at) == in_use { (false, true) } else { (at < 231, false) }, "{:?}", paths[at]) }
    }

    #[test]
    fn drives_are_known_from_their_letter() {
        for (path, letter) in [(r"d:\x", Some('D')), (r"\\?\D:\x", Some('D')), (r"\\server\share", None), ("", None)] { assert_eq!(letter_of(Path::new(path)), letter) }
    }
}
