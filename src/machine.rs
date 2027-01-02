//! The PC, as far as the app needs it. There's the real one, one that's made up for tests and pictures, and the real one with its
//! hands tied, for trying the app without changing a thing.

use crate::{apps::{self, App, Ended, Kind, Left, Trace}, backup::{self, Copy, Done, Item, Kept, Offer, To, Trouble}, clean::{self, Pile, Rules}, find::{self, Files, Target, Thing}, grew::{self, Day}, listing::Entry, prefs::Speed, scan::{Drive, Progress}, sift, startup::{self, Place, Start, Weight}, steam::Game, twins};
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}};

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub letter: char,
    pub name: String,
    pub free: u64,
    pub total: u64,
    /// A stick or a card. Those have no Recycle Bin.
    pub loose: bool,
}

impl Space {
    /// `C:` on Windows, and on Linux the name that it has.
    pub fn called(&self) -> String { called(self.letter) }

    pub fn used(&self) -> u64 { self.total.saturating_sub(self.free) }
}

/// What a drive is called where it's mentioned.
pub fn called(letter: char) -> String {
    #[cfg(target_os = "linux")]
    if let Some(name) = crate::linux::called(letter) { return name }
    format!("{letter}:")
}

/// The folder that everything on it is in.
pub fn root(letter: char) -> PathBuf {
    #[cfg(target_os = "linux")]
    if crate::linux::called(letter).is_some() { return crate::linux::root(letter) }
    format!("{letter}:/").into()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub enum Junk { Bin, Temporary, Reports, Leftovers, Downloads, Zips }

impl Junk {
    pub const ALL: [Self; 6] = [Self::Bin, Self::Temporary, Self::Reports, Self::Leftovers, Self::Downloads, Self::Zips];

    pub fn name(self) -> &'static str {
        [popup::here("Recycle Bin", "Trash"), "Temporary files", "Crash reports", "Game leftovers", "Old downloads", "Opened zips"][self as usize]
    }

    /// Nobody misses these. The others may be someone's own, so they're never picked for them, and go to the Recycle Bin.
    pub fn safe(self) -> bool { (self as usize) < 3 }
}

/// How much there is of one kind, and what exactly. What's too new to go by itself isn't in the size.
#[derive(Clone, Debug)]
pub struct Heap { pub junk: Junk, pub size: u64, pub piles: Vec<Pile> }

impl Heap {
    pub fn of(junk: Junk, piles: Vec<Pile>) -> Self {
        Self { junk, size: piles.iter().filter(|pile| !pile.fresh).map(Pile::total).sum(), piles }
    }

    /// Everything in it, and whether that's too new to go by itself.
    pub fn items(&self) -> impl Iterator<Item = (&clean::Item, bool)> { self.piles.iter().flat_map(|pile| pile.files.iter().map(|item| (item, pile.fresh))) }
}

const LOOKING: &str = "Only looking";

pub trait Machine: Send + Sync {
    fn drives(&self, usb: bool) -> Vec<Space>;
    /// Everything on a drive. None if it was stopped, or if the drive went.
    fn look(&self, letter: char, speed: Speed, progress: &Progress) -> Option<Drive>;
    /// What's in one folder. Those in `known` are only named, the sizes of the others are added up here: they're small.
    fn list(&self, path: &Path, known: &HashSet<String>) -> Vec<Entry> { crate::listing::list(path, known) }
    /// Which of these files are the same, reading as many at a time as there are helpers.
    fn twins(&self, groups: Vec<(u64, Vec<PathBuf>)>, progress: &Progress) -> Option<Vec<(u64, Vec<PathBuf>)>> { twins::find(groups, 4, progress) }
    /// How big folders were on other days, on a made-up PC.
    fn days(&self, _drive: &Drive, _used: u64) -> Option<Vec<Day>> { None }
    fn games(&self) -> Vec<Game>;
    /// A game's picture: a very wide one without any words in it, or else one with its title.
    fn art(&self, app: u32) -> Option<image::RgbaImage>;
    /// What can go, by these rules. What's too new to go by itself may be told about too, as such.
    fn heaps(&self, rules: Rules) -> Vec<Heap>;
    fn starts(&self, weights: &HashMap<String, Weight>) -> Vec<Start>;
    /// Every app that can be uninstalled, in the order of their names.
    fn apps(&self) -> Vec<App>;
    /// How heavy starting was for each, just after signing in.
    fn weigh(&self) -> HashMap<String, Weight>;
    /// This app is up. What it does from here on, such as looking through the drives, isn't part of starting. Only the first time counts.
    fn is_up(&self) {}
    fn show(&self, path: &Path);
    /// One of Windows' own pages, such as `ms-settings:storagesense`.
    fn windows_page(&self, _address: &str) {}
    /// Whether this app itself may be set to start with Windows. Not while it's only looking or on a made-up PC.
    fn may_start_along(&self) -> bool { false }
    /// Whether nothing here is real, so that switches can be shown moving.
    fn pretends(&self) -> bool { false }
    /// Gives back memory that isn't needed any more.
    fn rest(&self) {}

    /// The apps, games and settings that can be found.
    fn things(&self) -> Vec<Thing>;
    /// The names of the files that can be found: in someone's own folder, or on every drive. Takes much longer.
    fn files(&self, everywhere: bool, stop: &AtomicBool) -> Files;
    /// The logo of an app or a game.
    fn face(&self, target: &Target) -> Option<image::RgbaImage>;
    fn open(&self, target: &Target) -> Result<(), String>;

    /// The drive that Windows is on.
    fn own_drive(&self) -> char { 'C' }
    /// How far the clock on the wall is ahead of UTC, in seconds.
    fn ahead(&self, _now: u64) -> i64 { 0 }
    /// What's kept safe on a made-up PC from the start.
    fn kept(&self) -> Option<Kept> { None }
    fn offers(&self) -> Vec<Offer>;
    /// Lets someone pick a folder of their own.
    fn pick_folder(&self) -> Option<PathBuf>;
    /// What this PC is called.
    fn pc(&self) -> String { "DESKTOP".into() }
    /// The place for copies that was chosen in Kit, if it's here. Only read, never changed.
    fn kit_place(&self) -> Option<To> { None }
    /// How much can still go there. None if it's not there now.
    fn room(&self, to: &To) -> Option<u64>;
    fn copies(&self, item: &Item, to: &To) -> Vec<Copy>;
    fn copies_folder(&self, item: &Item, to: &To) -> PathBuf { to.all(&self.pc()).join(&item.folder) }
    /// Whether that folder in this place has copies of something else in it.
    fn has_anothers(&self, _folder: &str, _to: &To, _from: &[PathBuf]) -> bool { false }
    /// This only adds to the folder with copies, and thins those out. `sure` if someone asked for it by hand just now.
    fn copy(&self, item: &Item, to: &To, days: u32, sure: bool, progress: &Progress) -> Result<Done, Trouble>;

    // These change something, and are only asked for after a yes.

    /// Clears exactly what's in there and nothing else, and says how much that freed.
    fn clear(&self, heap: &Heap) -> Result<u64, String>;
    fn recycle(&self, path: &Path) -> Result<(), String>;
    /// Several, and what came of each. Windows does many together a lot faster than one by one.
    fn recycle_all(&self, paths: &[PathBuf]) -> Vec<Result<(), String>> { paths.iter().map(|path| self.recycle(path)).collect() }
    /// The same for files from a list, by how long they were and when they were changed. One that isn't that any more stays.
    fn recycle_seen(&self, files: &[(PathBuf, u64, u64)]) -> Vec<Result<(), String>> {
        let same = sift::unchanged(files);
        let going: Vec<PathBuf> = files.iter().zip(&same).filter(|(_, same)| **same).map(|((path, ..), _)| path.clone()).collect();
        let mut ends = self.recycle_all(&going).into_iter();
        same.into_iter().map(|same| if same { ends.next().unwrap_or_else(|| Err(popup::here("Windows wouldn’t move that", "It wouldn’t go to the trash").into())) } else { Err("That’s not there any more".into()) }).collect()
    }
    /// One file, but only if that other file is there and the same, looked at again right now.
    fn recycle_twin(&self, path: &Path, stays: &Path) -> Result<(), String> {
        if twins::still_there(path, stays) { self.recycle(path) } else { Err("They aren’t the same any more".into()) }
    }
    /// Steam asks for itself before it removes anything.
    fn uninstall(&self, app: Option<u32>);
    /// Runs the app's own uninstaller, waits for it, and looks at what it left.
    fn remove_app(&self, app: &App) -> Ended;
    /// What an app that's installed takes up, and where.
    fn whole_of(&self, app: &App) -> Vec<Left>;
    /// What's there of an app that went by itself.
    fn left_of(&self, trace: &Trace) -> Vec<Left>;
    /// Moves what's left to the Recycle Bin, as far as it's still that app's own.
    fn clear_left(&self, trace: &Trace, agreed: &[Left]) -> Vec<(Kind, u64, Result<(), String>)>;
    fn set_start(&self, start: &Start, on: bool) -> Result<(), String>;
    /// Puts back what was copied, after making a copy of how it is now.
    fn go_back(&self, item: &Item, copy: &Copy, to: &To) -> Result<(), String>;
}

/// Looks at the real thing, and refuses to touch it.
pub struct OnlyLooking<M>(pub M);

impl<M: Machine> Machine for OnlyLooking<M> {
    fn drives(&self, usb: bool) -> Vec<Space> { self.0.drives(usb) }
    fn look(&self, letter: char, speed: Speed, progress: &Progress) -> Option<Drive> { self.0.look(letter, speed, progress) }
    fn list(&self, path: &Path, known: &HashSet<String>) -> Vec<Entry> { self.0.list(path, known) }
    fn twins(&self, groups: Vec<(u64, Vec<PathBuf>)>, progress: &Progress) -> Option<Vec<(u64, Vec<PathBuf>)>> { self.0.twins(groups, progress) }
    fn days(&self, drive: &Drive, used: u64) -> Option<Vec<Day>> { self.0.days(drive, used) }
    fn games(&self) -> Vec<Game> { self.0.games() }
    fn art(&self, app: u32) -> Option<image::RgbaImage> { self.0.art(app) }
    fn heaps(&self, rules: Rules) -> Vec<Heap> { self.0.heaps(rules) }
    fn starts(&self, weights: &HashMap<String, Weight>) -> Vec<Start> { self.0.starts(weights) }
    fn weigh(&self) -> HashMap<String, Weight> { self.0.weigh() }
    fn apps(&self) -> Vec<App> { self.0.apps() }
    fn remove_app(&self, _: &App) -> Ended { Ended::Failed(LOOKING.into()) }
    fn left_of(&self, trace: &Trace) -> Vec<Left> { self.0.left_of(trace) }
    fn whole_of(&self, app: &App) -> Vec<Left> { self.0.whole_of(app) }
    fn clear_left(&self, _: &Trace, agreed: &[Left]) -> Vec<(Kind, u64, Result<(), String>)> { agreed.iter().map(|left| (left.kind, left.size, Err(LOOKING.into()))).collect() }
    fn is_up(&self) { self.0.is_up() }
    fn show(&self, path: &Path) { self.0.show(path) }
    fn rest(&self) { self.0.rest() }
    fn windows_page(&self, address: &str) { self.0.windows_page(address) }
    fn things(&self) -> Vec<Thing> { self.0.things() }
    fn files(&self, everywhere: bool, stop: &AtomicBool) -> Files { self.0.files(everywhere, stop) }
    fn face(&self, target: &Target) -> Option<image::RgbaImage> { self.0.face(target) }
    fn open(&self, _: &Target) -> Result<(), String> { Err(LOOKING.into()) }
    fn own_drive(&self) -> char { self.0.own_drive() }
    fn ahead(&self, now: u64) -> i64 { self.0.ahead(now) }
    fn offers(&self) -> Vec<Offer> { self.0.offers() }
    fn pick_folder(&self) -> Option<PathBuf> { self.0.pick_folder() }
    fn pc(&self) -> String { self.0.pc() }
    fn kit_place(&self) -> Option<To> { self.0.kit_place() }
    fn room(&self, to: &To) -> Option<u64> { self.0.room(to) }
    fn copies(&self, item: &Item, to: &To) -> Vec<Copy> { self.0.copies(item, to) }
    fn has_anothers(&self, folder: &str, to: &To, from: &[PathBuf]) -> bool { self.0.has_anothers(folder, to, from) }
    fn copy(&self, _: &Item, _: &To, _: u32, _: bool, _: &Progress) -> Result<Done, Trouble> { Err(Trouble::Failed(LOOKING.into())) }
    fn go_back(&self, _: &Item, _: &Copy, _: &To) -> Result<(), String> { Err(LOOKING.into()) }
    fn clear(&self, _: &Heap) -> Result<u64, String> { Err(LOOKING.into()) }
    fn recycle(&self, _: &Path) -> Result<(), String> { Err(LOOKING.into()) }
    fn uninstall(&self, _: Option<u32>) {}
    fn set_start(&self, _: &Start, _: bool) -> Result<(), String> { Err(LOOKING.into()) }
}

const GB: u64 = 1 << 30;

/// A PC that isn't there. Nothing in here goes near a disk.
pub struct MadeUp { pub cleared: Mutex<HashMap<PathBuf, u64>>, off: Mutex<Vec<String>>, pub removed: Mutex<Vec<PathBuf>>, pub opened: Mutex<Vec<Target>>, pub went_back: Mutex<Vec<i64>>, more: Mutex<Vec<(String, i64)>>, pub kit: Mutex<Option<To>>, pub went: AtomicBool, pub now: u64, pub gone: Mutex<Vec<String>>, pub cleared_left: Mutex<Vec<(String, Kind)>>, pub refuses: AtomicBool, pub copied: Mutex<Vec<String>>, pub gate: Mutex<()>, slow: bool }

impl Default for MadeUp {
    fn default() -> Self {
        Self { cleared: Mutex::default(), off: Mutex::new(vec!["Mine/Spotify".into()]), removed: Mutex::default(), opened: Mutex::default(), went_back: Mutex::default(), more: Mutex::default(), kit: Mutex::default(), went: AtomicBool::new(false), now: 1_798_300_012, gone: Mutex::default(), cleared_left: Mutex::default(), refuses: AtomicBool::new(false), copied: Mutex::default(), gate: Mutex::default(), slow: false }
    }
}

const STEAM: &str = "Program Files (x86)/Steam/steamapps/common";

impl MadeUp {
    /// What can go: where it is, how many MB, and how many days ago it was changed or thrown away. The first one takes what's left of the
    /// whole, so that it adds up.
    fn heap(&self, junk: Junk, rules: Rules) -> Heap {
        let (tenths, list): (u64, &[(&str, u64, u64)]) = match junk {
            Junk::Bin => (92, &[("Videos/Holidays/lisbon raw.mkv", 0, 64), ("Documents/Old project", 1640, 95), ("Downloads/setup-4.2.exe", 310, 38), ("Pictures/Lisbon/tram.jpg", 12, 44), ("Music/demo take 3.wav", 88, 51),
                ("Videos/birthday raw.mov", 5940, 1), ("Documents/Budget 2025.xlsx", 1, 4), ("Desktop/shopping.txt", 1, 9)]),
            Junk::Temporary => (48, &[("AppData/Local/Temp/studio-render/preview.tmp", 0, 12), ("AppData/Local/Temp/orbiter-update.pak", 1310, 33), ("AppData/Local/Temp/editor/undo-7731.tmp", 420, 5), ("AppData/Local/Temp/chat-media/clip-19.mp4", 96, 19),
                ("AppData/Local/Temp/setup_8841.log", 9, 60), ("AppData/Local/Temp/thumbs/a81f.png", 3, 8), ("AppData/Local/Temp/kart-install.exe", 214, 71)]),
            Junk::Reports => (9, &[("AppData/Local/CrashDumps/Ridgeline.exe.4120.dmp", 0, 23), ("AppData/Local/CrashDumps/studio.exe.9032.dmp", 214, 90), ("AppData/Local/Microsoft/Windows/WER/ReportArchive/Report.wer", 1, 90)]),
            Junk::Leftovers => (27, &[("Snowdrift", 0, 210), ("Tin Friend Demo", 412, 330)]),
            Junk::Downloads => (44, &[("Downloads/photos-2019.7z", 0, 580), ("Downloads/Orbiter soundtrack.flac", 640, 410), ("Downloads/printer-driver.exe", 182, 700), ("Downloads/ticket Lisbon.pdf", 2, 300)]),
            Junk::Zips => (31, &[("Downloads/mods.zip", 0, 299), ("Downloads/fonts.zip", 38, 120)]),
        };
        let cleared = self.cleared.lock().unwrap();
        let old: u64 = list.iter().filter(|(.., days)| junk != Junk::Bin || *days >= 30).map(|(_, mb, _)| mb << 20).sum();
        let all = list.iter().enumerate().map(|(nth, (name, mb, days))| {
            let known = PathBuf::from(if junk == Junk::Leftovers { format!("C:/{STEAM}/{name}") } else { format!("C:/Users/sam/{name}") });
            let (path, was) = if junk == Junk::Bin { (format!("C:/$Recycle.Bin/sam/$R{nth}").into(), Some(known)) } else { (known, None) };
            let folder = junk == Junk::Leftovers || !name.rsplit('/').next().is_some_and(|name| name.contains('.'));
            clean::Item { path, size: if nth == 0 { tenths * GB / 10 - old } else { mb << 20 }, at: self.now - days * 86_400 - 60, folder, was }
        });
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(self.now);
        let (fresh, old): (Vec<_>, Vec<_>) = all.filter(|item| !cleared.contains_key(&item.path)).partition(|item| junk == Junk::Bin && rules.is_fresh(item.at, now));
        Heap::of(junk, [(old, false), (fresh, true)].map(|(files, fresh)| Pile { place: "C:/".into(), files, rules, fresh }).into())
    }
}

impl Machine for MadeUp {
    fn drives(&self, usb: bool) -> Vec<Space> {
        let gone: u64 = self.cleared.lock().unwrap().values().sum();
        let mut all = vec![
            Space { letter: 'C', name: "Windows".into(), free: 189 * GB + gone, total: 931 * GB, loose: false },
            Space { letter: 'D', name: "Games".into(), free: 809 * GB, total: 1863 * GB, loose: false },
        ];
        if usb { all.push(Space { letter: 'E', name: "Stick".into(), free: 21 * GB, total: 58 * GB, loose: true }) }
        all
    }

    fn look(&self, letter: char, _: Speed, progress: &Progress) -> Option<Drive> {
        if self.went.load(Relaxed) { return None }
        let game = |name: &str| format!("{STEAM}/{name}/world.pak");
        // Where it is, how many GB, and how many days ago it was changed.
        let list: Vec<(String, u64, u64)> = if letter == 'C' {
            [(game("Ridgeline"), 142, 9), (game("Orbiter"), 118, 3), (game("Bladewake"), 87, 190), (game("Kart Club"), 41, 4),
                ("Users/sam/Videos/Holidays/lisbon.mkv".into(), 14, 730), ("Users/sam/Videos/Holidays/alps.mkv".into(), 24, 540), ("Users/sam/Videos/Holidays/beach.mp4".into(), 8, 400),
                ("Users/sam/Videos/Clips/best of.mp4".into(), 21, 5), ("Users/sam/Videos/Clips/finals.mp4".into(), 13, 45), ("Users/sam/Videos/birthday.mov".into(), 20, 8), ("Users/sam/Downloads/alps (1).mkv".into(), 24, 539),
                ("Program Files/Studio/studio.bin".into(), 40, 100), ("Program Files/Editor/editor.dll".into(), 30, 60), ("Users/sam/AppData/Local/Chat/cache.bin".into(), 26, 0),
                ("Windows/System32/all.dll".into(), 62, 20), ("Users/sam/Pictures/2026/a.jpg".into(), 26, 70), ("Users/sam/Pictures/2025/b.jpg".into(), 15, 420),
                ("Users/sam/Documents/pc-old.zip".into(), 14, 1100), ("Users/sam/Documents/Orbiter/mods.zip".into(), 2, 300), ("Users/sam/Downloads/mods.zip".into(), 2, 299), ("Users/sam/Desktop/Old/mods.zip".into(), 2, 310),
                ("Users/sam/Downloads/photos-2019.7z".into(), 6, 580), ("Users/sam/Documents/Machines/disk.vhdx".into(), 5, 0)].into()
        } else {
            [("SteamLibrary/steamapps/common/Mossgrove/world.pak".into(), 610, 9), ("SteamLibrary/steamapps/common/Farorbit/world.pak".into(), 114, 400), ("SteamLibrary/steamapps/common/Neon Mile/world.pak".into(), 55, 12),
                ("SteamLibrary/steamapps/common/Deepwater/world.pak".into(), 48, 80), ("SteamLibrary/steamapps/common/Moonkeep/world.pak".into(), 26, 30), ("SteamLibrary/steamapps/common/Redsand/world.pak".into(), 26, 200),
                ("SteamLibrary/steamapps/common/Icefall/world.pak".into(), 26, 300), ("SteamLibrary/steamapps/common/Tin Friend/world.pak".into(), 25, 21), ("Backups/2025/pc.dat".into(), 124, 380)].into()
        };
        let removed = self.removed.lock().unwrap();
        let gone = |place: &str| removed.iter().any(|path| Path::new(&format!("{letter}:/{place}")).starts_with(path));
        let list: Vec<(&str, u64, u64)> = list.iter().filter(|(place, ..)| !gone(place)).map(|(place, size, days)| (place.as_str(), size * GB, self.now - days * 86_400 - 60)).collect();
        progress.bytes.store(list.iter().map(|(_, size, _)| size).sum(), Relaxed);
        let mut drive = Drive::dated(&list);
        for (ending, sum) in &mut drive.endings { sum.many *= match ending.as_str() { "pak" => 301, "dll" => 9210, "jpg" => 4655, "bin" => 640, "mp4" | "mkv" => 20, _ => 4 } }
        drive.root = format!("{letter}:/").into();
        Some(drive)
    }

    fn list(&self, path: &Path, _: &HashSet<String>) -> Vec<Entry> {
        let whole = path.to_string_lossy().replace('\\', "/");
        let Some(drive) = whole.chars().next().and_then(|letter| self.look(letter, Speed::Normal, &Progress::default())) else { return vec![] };
        let parts: Vec<String> = whole.split('/').skip(1).filter(|part| !part.is_empty()).map(str::to_owned).collect();
        let Some(at) = drive.find(&parts) else { return vec![] };
        let folder = &drive.folders[at];
        let inside = folder.inside.iter().map(|&at| Entry { name: drive.folders[at].name.clone(), folder: true, size: 0, room: 0, changed: 0 });
        inside.chain(folder.files.iter().map(|file| Entry { name: file.name.clone(), folder: false, size: file.long, room: file.size, changed: file.changed })).collect()
    }

    /// The same are those with the same size and nearly the same name.
    fn twins(&self, groups: Vec<(u64, Vec<PathBuf>)>, _: &Progress) -> Option<Vec<(u64, Vec<PathBuf>)>> {
        let name = |path: &PathBuf| path.file_stem().map(|name| name.to_string_lossy().split(' ').next().unwrap_or_default().to_owned());
        let mut all = vec![];
        for (size, mut paths) in groups {
            while let Some(first) = paths.first().and_then(name) {
                let (same, rest): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| name(path).as_ref() == Some(&first));
                if same.len() > 1 { all.push((size, same)) }
                paths = rest;
            }
        }
        Some(all)
    }

    fn recycle_twin(&self, path: &Path, _: &Path) -> Result<(), String> { self.recycle(path) }

    fn recycle_seen(&self, files: &[(PathBuf, u64, u64)]) -> Vec<Result<(), String>> { files.iter().map(|(path, ..)| self.recycle(path)).collect() }

    fn days(&self, drive: &Drive, used: u64) -> Option<Vec<Day>> {
        let mut days = vec![];
        for (ago, less) in [(30, 61), (21, 55), (14, 44), (8, 38), (7, 38), (6, 36), (5, 34), (4, 30), (3, 12), (2, 7), (1, 3)] {
            let mut day = grew::today(drive, self.now - ago * 86_400, used.saturating_sub(less * GB));
            // What came since: a game, some videos and a bit of another game. And something that went.
            if ago > 3 {
                day.sizes.retain(|place, _| !place.ends_with("/Kart Club"));
                for (end, by) in [("common", 41), ("steamapps", 41), ("Steam", 41), ("Program Files (x86)", 41)] {
                    if let Some(size) = day.sizes.iter_mut().find(|(place, _)| place.rsplit('/').next() == Some(end)).map(|(_, size)| size) { *size = size.saturating_sub(by * GB) }
                }
            }
            for (place, size) in &mut day.sizes {
                let less = [("C/Users/sam/Videos/Clips", 9), ("common/Orbiter", 2)].iter().filter(|(end, _)| format!("C/{place}").ends_with(end) || end.starts_with(&format!("C/{place}/")) || (*end == "common/Orbiter" && (STEAM == &**place || STEAM.starts_with(&format!("{place}/"))))).map(|(_, by)| by).sum::<u64>();
                *size = size.saturating_sub(less * GB);
                if ["Users/sam/AppData/Local/Chat", "Users/sam/AppData/Local", "Users/sam/AppData", "Users/sam", "Users"].contains(&&**place) { *size += 16 * GB }
            }
            days.push(day);
        }
        Some(days)
    }

    fn games(&self) -> Vec<Game> {
        let day = 86_400;
        [(101, "Ridgeline", 'C', 0), (102, "Orbiter", 'C', 3), (103, "Bladewake", 'C', 190), (104, "Kart Club", 'C', 40), (105, "Mossgrove", 'D', 9), (106, "Farorbit", 'D', 400),
            (107, "Neon Mile", 'D', 12), (108, "Deepwater", 'D', 80), (109, "Moonkeep", 'D', 30), (110, "Redsand", 'D', 200), (111, "Icefall", 'D', 300), (112, "Tin Friend", 'D', 21)]
            .map(|(app, name, letter, days)| {
                let folder = if letter == 'C' { format!("C:/{STEAM}/{name}") } else { format!("D:/SteamLibrary/steamapps/common/{name}") };
                Game { app, name: name.into(), folder: folder.into(), last: self.now - days * day }
            })
            .into()
    }

    fn art(&self, app: u32) -> Option<image::RgbaImage> {
        let bytes: &[u8] = match app {
            101 => include_bytes!("../assets/made-up/101.jpg"),
            102 => include_bytes!("../assets/made-up/102.jpg"),
            103 => include_bytes!("../assets/made-up/103.jpg"),
            104 => include_bytes!("../assets/made-up/104.jpg"),
            105 => include_bytes!("../assets/made-up/105.jpg"),
            107 => include_bytes!("../assets/made-up/107.jpg"),
            108 => include_bytes!("../assets/made-up/108.jpg"),
            109 => include_bytes!("../assets/made-up/109.jpg"),
            110 => include_bytes!("../assets/made-up/110.jpg"),
            111 => include_bytes!("../assets/made-up/111.jpg"),
            112 => include_bytes!("../assets/made-up/112.jpg"),
            _ => return None,
        };
        image::load_from_memory(bytes).ok().map(image::DynamicImage::into_rgba8)
    }

    fn heaps(&self, rules: Rules) -> Vec<Heap> { Junk::ALL.map(|junk| self.heap(junk, rules)).into() }

    fn starts(&self, _: &HashMap<String, Weight>) -> Vec<Start> {
        let off = self.off.lock().unwrap();
        let cleared = self.cleared_left.lock().unwrap();
        let mut all = [("Harbour Chat", Weight::Heavy), ("Orbiter Launcher", Weight::Heavy), ("Studio", Weight::Heavy), ("Night Recorder", Weight::Medium), ("Spotify", Weight::Medium), ("Mouse Tools", Weight::Light), ("Kart Club Helper", Weight::Light)]
            .map(|(name, weight)| Start { place: Place::Mine, key: name.into(), name: name.into(), on: !off.contains(&format!("Mine/{name}")), weight: Some(weight), picture: None });
        startup::sort(&mut all);
        all.into_iter().filter(|start| !cleared.contains(&(start.key.clone(), Kind::Startup))).collect()
    }

    fn things(&self) -> Vec<Thing> {
        let mut things: Vec<Thing> = self.games().into_iter().map(|game| Thing::new(game.name, "Game", Target::Game(game.app))).collect();
        things.extend(["Orb Editor", "Studio", "Harbour Chat", "Night Recorder", "Notepad", "Calculator"].map(|name| Thing::new(name, "App", Target::Store(name.into()))));
        things.extend(find::settings());
        things
    }

    fn files(&self, _: bool, _: &AtomicBool) -> Files {
        let ago = |days: u64| self.now - days * 86_400;
        Files::of("C:/Users/sam", &[
            ("Documents/Orbit notes.pdf", ago(1)), ("Pictures/orb-wallpaper.png", ago(170)), ("Downloads/Orbiter mods/readme.txt", ago(200)), ("Videos/Orbiter finals.mp4", ago(60)),
            ("Videos/Beach day.mp4", ago(0)), ("Documents/Holiday plan.docx", ago(1) + 9), ("Pictures/Lisbon/tram.jpg", ago(2)), ("Documents/Budget.xlsx", ago(3)), ("Music/Evening mix.mp3", ago(5)),
        ])
    }

    fn face(&self, target: &Target) -> Option<image::RgbaImage> {
        if let Target::Game(app) = target { self.art(*app) } else { None }
    }

    fn open(&self, target: &Target) -> Result<(), String> {
        self.opened.lock().unwrap().push(target.clone());
        Ok(())
    }

    fn kept(&self) -> Option<Kept> {
        let mut kept = Kept::default();
        let offers = self.offers();
        ["Ridgeline", "Orbiter", "Bladewake", "Documents", "Pictures"].iter().filter_map(|name| offers.iter().find(|offer| offer.name == *name)).for_each(|offer| kept.add(offer));
        for item in &mut kept.items { (item.sure, item.copies) = (self.now - 1200, self.copies(item, &To::Drive('D')).len()) }
        Some(kept)
    }

    fn offers(&self) -> Vec<Offer> {
        let game = |app: u32, name: &str, mb: u64| Offer { name: name.into(), app: Some(app), game: true, from: vec![format!("C:/Users/sam/Saved Games/{name}").into()], size: mb << 20 };
        let folder = |name: &str, size: u64| Offer { name: name.into(), app: None, game: false, from: vec![format!("C:/Users/sam/{name}").into()], size };
        vec![game(101, "Ridgeline", 14), game(102, "Orbiter", 32), game(104, "Kart Club", 3), game(103, "Bladewake", 58), folder("Documents", 21 * GB / 10), folder("Pictures", 41 * GB), folder("Desktop", 3 * GB / 10), folder("Videos", 124 * GB)]
    }

    fn pick_folder(&self) -> Option<PathBuf> { Some("C:/Users/sam/Projects".into()) }

    fn kit_place(&self) -> Option<To> { self.kit.lock().unwrap().clone() }

    fn room(&self, to: &To) -> Option<u64> {
        match to { To::Drive(letter) => self.drives(true).iter().find(|space| space.letter == *letter).map(|space| space.free), To::Folder { .. } => Some(88 * GB) }
    }

    fn copies(&self, item: &Item, _: &To) -> Vec<Copy> {
        let now = self.now as i64;
        let many = match item.app { Some(101) => 12, Some(102) => 8, Some(103) => 5, None => 9, _ => 0 };
        let more = self.more.lock().unwrap();
        let own = more.iter().rev().filter(|(folder, _)| *folder == item.folder).map(|(_, at)| *at);
        let old = (0..many).map(|n: i64| now - 1200 - [0, 12_300, 85_000][n.min(2) as usize] - (n - 2).max(0) * 93_700);
        own.chain(old).enumerate().map(|(n, at)| Copy { at, path: format!("D:/{}", backup::stamp(at)).into(), size: item.size.saturating_sub((n as u64 / 2) << 20).max(1 << 20) }).collect()
    }

    fn copy(&self, item: &Item, to: &To, _: u32, _: bool, progress: &Progress) -> Result<Done, Trouble> {
        self.copied.lock().unwrap().push(item.folder.clone());
        // A test can hold on to this for as long as it should take.
        drop(self.gate.lock());
        if progress.stop.load(Relaxed) { return Err(Trouble::Failed("Stopped".into())) }
        if item.copies == 0 { self.more.lock().unwrap().push((item.folder.clone(), self.now as i64)) }
        Ok(Done { new: item.copies == 0, missed: 0, size: item.size, copies: self.copies(item, to).len() })
    }

    fn go_back(&self, _: &Item, copy: &Copy, _: &To) -> Result<(), String> {
        self.went_back.lock().unwrap().push(copy.at);
        Ok(())
    }

    fn weigh(&self) -> HashMap<String, Weight> { HashMap::new() }
    fn pretends(&self) -> bool { true }
    fn show(&self, _: &Path) {}

    fn clear(&self, heap: &Heap) -> Result<u64, String> {
        let mut cleared = self.cleared.lock().unwrap();
        Ok(heap.items().map(|(item, _)| if cleared.insert(item.path.clone(), item.size).is_none() { item.size } else { 0 }).sum())
    }

    fn recycle(&self, path: &Path) -> Result<(), String> {
        self.removed.lock().unwrap().push(path.to_owned());
        Ok(())
    }

    fn uninstall(&self, app: Option<u32>) {
        if let Some(game) = self.games().into_iter().find(|game| Some(game.app) == app) { self.removed.lock().unwrap().push(game.folder) }
    }

    fn apps(&self) -> Vec<App> {
        macro_rules! logo { ($name:literal) => { include_bytes!(concat!("../assets/made-up/apps/", $name, ".png")) as &[u8] } }
        let day = 86_400;
        let all: [(&str, &[u8], &str, u64, u64); 16] = [
            ("Studio", logo!("studio"), "C:/Program Files/Studio", 40 * GB, 290), ("Editor", logo!("editor"), "C:/Program Files/Editor", 30 * GB, 200), ("Harbour Chat", logo!("harbour-chat"), "C:/Users/sam/AppData/Local/Chat", 26 * GB, 410),
            ("Orbiter Launcher", logo!("orbiter-launcher"), "", 24 * GB / 10, 230), ("Night Recorder", logo!("night-recorder"), "", 11 * GB / 10, 170), ("Paperboat", logo!("paperboat"), "", 840 << 20, 255), ("Loop", logo!("loop"), "", 620 << 20, 5),
            ("Fern Notes", logo!("fern-notes"), "", 410 << 20, 140), ("Mouse Tools", logo!("mouse-tools"), "", 290 << 20, 500), ("Atlas", logo!("atlas"), "", 260 << 20, 235), ("Lantern", logo!("lantern"), "", 180 << 20, 199), ("Postbox", logo!("postbox"), "", 150 << 20, 160),
            ("Kart Club Helper", logo!("kart-club-helper"), "", 96 << 20, 40), ("Tide", logo!("tide"), "", 74 << 20, 262), ("Pocket Calc", logo!("pocket-calc"), "", 31 << 20, 390), ("Quill", logo!("quill"), "", 22 << 20, 280)];
        let maker = |name: &str| match name {
            "Studio" => "Northlight", "Editor" | "Harbour Chat" => "Harbour Ltd", "Orbiter Launcher" => "Orbiter", "Night Recorder" => "Nightjar", "Paperboat" => "Paperboat", "Loop" => "Loop Audio", "Fern Notes" => "Fernworks",
            "Mouse Tools" => "Mouseworks", "Atlas" => "Atlas Maps", "Lantern" => "Lantern", "Postbox" => "Postbox", "Kart Club Helper" => "Kart Club", "Tide" => "Tidewater", "Pocket Calc" => "Pocket", _ => "Quillworks",
        };
        let gone = self.gone.lock().unwrap();
        let mut all: Vec<App> = all.into_iter().map(|(name, logo, home, size, days)| App {
            place: apps::Place::Mine, key: name.into(), name: name.into(), maker: maker(name).into(), raw: apps::Raw { name: name.into(), home: home.into(), version: format!("{}.{}.{}", 1 + days % 5, days % 10, days % 3), ..Default::default() }, size, since: self.now - days * day, part: false, home: Some(home).filter(|home| !home.is_empty()).map(PathBuf::from),
            within: None, boots: vec![format!("Mine/{name}")], boots_known: name != "Tide", picture: image::load_from_memory(logo).ok().map(|logo| Arc::new(logo.into_rgba8())),
        }).chain([App { place: apps::Place::Everyone, key: "Runtime".into(), name: "Sample Runtime".into(), maker: String::new(), raw: Default::default(), size: 28 << 20, since: self.now - 600 * day, part: true, home: None, within: None, boots: vec![], boots_known: false, picture: None }]).filter(|app| !gone.contains(&app.id())).collect();
        all.sort_by_key(|app| app.name.to_lowercase());
        all
    }

    fn remove_app(&self, app: &App) -> Ended {
        if self.slow { std::thread::sleep(std::time::Duration::from_millis(1500)) }
        if self.refuses.load(Relaxed) { return Ended::Still(Box::new(Trace::made_up(app))) }
        self.gone.lock().unwrap().push(app.id());
        Ended::Gone(Box::new(Trace::made_up(app)), self.left_of(&Trace::made_up(app)))
    }

    fn whole_of(&self, app: &App) -> Vec<Left> {
        if self.slow { std::thread::sleep(std::time::Duration::from_millis(400)) }
        let program = Left { kind: Kind::Program, size: app.size, places: app.home.clone().into_iter().collect() };
        [program].into_iter().chain(self.left_of(&Trace::made_up(app)).into_iter().filter(|left| matches!(left.kind, Kind::Updater | Kind::Data))).collect()
    }

    fn left_of(&self, trace: &Trace) -> Vec<Left> {
        let left = |kind: Kind, mb: u64, places: &[&str]| Left { kind, size: mb << 20, places: places.iter().map(PathBuf::from).collect() };
        match trace.app.name.as_str() {
            "Harbour Chat" => vec![left(Kind::Program, 410, &["C:/Program Files/Harbour Chat"]), left(Kind::Updater, 96, &["C:/Users/sam/AppData/Local/harbour-chat-updater"]),
                left(Kind::Shortcuts, 0, &["C:/Users/sam/Desktop/Harbour Chat.lnk", "C:/Users/sam/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Harbour Chat"]), left(Kind::Startup, 0, &["Harbour Chat"]), left(Kind::Data, 1330, &["C:/Users/sam/AppData/Roaming/Harbour Chat"])],
            "Studio" => vec![left(Kind::Program, 220, &["C:/Program Files/Studio"]), left(Kind::Data, 2870, &["C:/Users/sam/AppData/Roaming/Studio", "C:/Users/sam/AppData/Local/Studio"])],
            "Editor" => vec![left(Kind::Data, 64, &["C:/Users/sam/AppData/Roaming/Editor"])],
            "Paperboat" => vec![left(Kind::Program, 12, &["C:/Program Files/Paperboat"]), left(Kind::Shortcuts, 0, &["C:/Users/sam/Desktop/Paperboat.lnk"]), left(Kind::Data, 130, &["C:/Users/sam/AppData/Roaming/Paperboat"])],
            _ => vec![],
        }
    }

    fn clear_left(&self, trace: &Trace, agreed: &[Left]) -> Vec<(Kind, u64, Result<(), String>)> {
        if self.slow { std::thread::sleep(std::time::Duration::from_millis(500)) }
        self.cleared_left.lock().unwrap().extend(agreed.iter().map(|left| (trace.app.name.clone(), left.kind)));
        agreed.iter().map(|left| (left.kind, left.size, Ok(()))).collect()
    }

    fn set_start(&self, start: &Start, on: bool) -> Result<(), String> {
        let mut off = self.off.lock().unwrap();
        off.retain(|id| *id != start.id());
        if !on { off.push(start.id()) }
        Ok(())
    }
}

/// What Windows knows this copy as. One for trying out has a name and settings of its own, so it can run beside the real one.
pub fn known_as() -> &'static str {
    if std::env::var_os("TIDY_MADE_UP").is_some() {
        "Tidy made up"
    } else if std::env::var_os("TIDY_ONLY_LOOKING").is_some() {
        "Tidy looking"
    } else {
        crate::NAME
    }
}

/// `TIDY_MADE_UP=1` for the made-up PC, `TIDY_ONLY_LOOKING=1` for the real one with its hands tied.
pub fn find() -> Arc<dyn Machine> {
    #[cfg(windows)]
    use crate::win::Real;
    #[cfg(target_os = "linux")]
    use crate::linux::Real;
    // On Linux the tests have a made-up PC too.
    #[cfg(windows)]
    let real = true;
    #[cfg(target_os = "linux")]
    let real = popup::platform::is_real();
    if std::env::var_os("TIDY_MADE_UP").is_none() && real {
        return if std::env::var_os("TIDY_ONLY_LOOKING").is_some() { Arc::new(OnlyLooking(Real)) } else { Arc::new(Real) };
    }
    Arc::new(MadeUp { slow: true, ..Default::default() })
}
