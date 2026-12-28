//! The PC, as far as the app needs it. There's the real one, one that's made up for tests and pictures, and the real one with its
//! hands tied, for trying the app without changing a thing.

use crate::{backup::{self, Copy, Done, Item, Kept, Offer, Trouble}, clean::{Pile, Rules}, find::{self, Files, Index, Target, Thing}, prefs::Speed, scan::{Drive, Progress}, startup::{self, Place, Start, Weight}, steam::Game};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}};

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
    pub fn used(&self) -> u64 { self.total.saturating_sub(self.free) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub enum Junk { Bin, Temporary, Reports, Leftovers, Downloads, Zips }

impl Junk {
    pub const ALL: [Self; 6] = [Self::Bin, Self::Temporary, Self::Reports, Self::Leftovers, Self::Downloads, Self::Zips];

    pub fn name(self) -> &'static str {
        ["Recycle Bin", "Temporary files", "Crash reports", "Game leftovers", "Old downloads", "Opened zips"][self as usize]
    }

    /// Nobody misses these. The others may be someone's own, so they're never picked for them, and go to the Recycle Bin.
    pub fn safe(self) -> bool { (self as usize) < 3 }
}

/// How much there is of one kind, and what exactly.
#[derive(Clone, Debug)]
pub struct Heap { pub junk: Junk, pub size: u64, pub piles: Vec<Pile> }

const LOOKING: &str = "Only looking";

pub trait Machine: Send + Sync {
    fn drives(&self, usb: bool) -> Vec<Space>;
    /// Everything on a drive. None if it was stopped.
    fn look(&self, letter: char, speed: Speed, progress: &Progress) -> Option<Drive>;
    fn games(&self) -> Vec<Game>;
    fn art(&self, app: u32) -> Option<image::RgbaImage>;
    fn heaps(&self, rules: Rules) -> Vec<Heap>;
    fn starts(&self, weights: &HashMap<String, Weight>) -> Vec<Start>;
    /// How heavy starting was for each, just after signing in.
    fn weigh(&self) -> HashMap<String, Weight>;
    fn show(&self, path: &Path);
    /// One of Windows' own pages, such as `ms-settings:storagesense`.
    fn windows_page(&self, _address: &str) {}
    /// Whether this app itself may be set to start with Windows. Not while it's only looking or on a made-up PC.
    fn may_start_along(&self) -> bool { false }
    /// Whether nothing here is real, so that switches can be shown moving.
    fn pretends(&self) -> bool { false }
    /// Gives back memory that isn't needed any more.
    fn rest(&self) {}

    /// The names of all that can be found: in someone's own folder, or on every drive.
    fn index(&self, everywhere: bool, stop: &AtomicBool) -> Index;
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
    fn copies(&self, item: &Item, to: char) -> Vec<Copy>;
    fn copies_folder(&self, item: &Item, to: char) -> PathBuf { Path::new(&format!("{to}:/")).join(backup::PLACE).join(&item.folder) }
    /// Whether that folder on this drive has copies of something else in it.
    fn has_anothers(&self, _folder: &str, _to: char, _from: &[PathBuf]) -> bool { false }
    /// This only adds to the folder with copies, and thins those out. `sure` if someone asked for it by hand just now.
    fn copy(&self, item: &Item, to: char, days: u32, sure: bool, progress: &Progress) -> Result<Done, Trouble>;

    // These change something, and are only asked for after a yes.

    /// How much that freed.
    fn clear(&self, heap: &Heap) -> Result<u64, String>;
    fn recycle(&self, path: &Path) -> Result<(), String>;
    /// Steam asks for itself before it removes anything.
    fn uninstall(&self, app: Option<u32>);
    fn set_start(&self, start: &Start, on: bool) -> Result<(), String>;
    /// Puts back what was copied, after making a copy of how it is now.
    fn go_back(&self, item: &Item, copy: &Copy, to: char) -> Result<(), String>;
}

/// Looks at the real thing, and refuses to touch it.
pub struct OnlyLooking<M>(pub M);

impl<M: Machine> Machine for OnlyLooking<M> {
    fn drives(&self, usb: bool) -> Vec<Space> { self.0.drives(usb) }
    fn look(&self, letter: char, speed: Speed, progress: &Progress) -> Option<Drive> { self.0.look(letter, speed, progress) }
    fn games(&self) -> Vec<Game> { self.0.games() }
    fn art(&self, app: u32) -> Option<image::RgbaImage> { self.0.art(app) }
    fn heaps(&self, rules: Rules) -> Vec<Heap> { self.0.heaps(rules) }
    fn starts(&self, weights: &HashMap<String, Weight>) -> Vec<Start> { self.0.starts(weights) }
    fn weigh(&self) -> HashMap<String, Weight> { self.0.weigh() }
    fn show(&self, path: &Path) { self.0.show(path) }
    fn rest(&self) { self.0.rest() }
    fn windows_page(&self, address: &str) { self.0.windows_page(address) }
    fn index(&self, everywhere: bool, stop: &AtomicBool) -> Index { self.0.index(everywhere, stop) }
    fn face(&self, target: &Target) -> Option<image::RgbaImage> { self.0.face(target) }
    fn open(&self, _: &Target) -> Result<(), String> { Err(LOOKING.into()) }
    fn own_drive(&self) -> char { self.0.own_drive() }
    fn ahead(&self, now: u64) -> i64 { self.0.ahead(now) }
    fn offers(&self) -> Vec<Offer> { self.0.offers() }
    fn pick_folder(&self) -> Option<PathBuf> { self.0.pick_folder() }
    fn copies(&self, item: &Item, to: char) -> Vec<Copy> { self.0.copies(item, to) }
    fn has_anothers(&self, folder: &str, to: char, from: &[PathBuf]) -> bool { self.0.has_anothers(folder, to, from) }
    fn copy(&self, _: &Item, _: char, _: u32, _: bool, _: &Progress) -> Result<Done, Trouble> { Err(Trouble::Failed(LOOKING.into())) }
    fn go_back(&self, _: &Item, _: &Copy, _: char) -> Result<(), String> { Err(LOOKING.into()) }
    fn clear(&self, _: &Heap) -> Result<u64, String> { Err(LOOKING.into()) }
    fn recycle(&self, _: &Path) -> Result<(), String> { Err(LOOKING.into()) }
    fn uninstall(&self, _: Option<u32>) {}
    fn set_start(&self, _: &Start, _: bool) -> Result<(), String> { Err(LOOKING.into()) }
}

const GB: u64 = 1 << 30;

/// A PC that isn't there. Nothing in here goes near a disk.
pub struct MadeUp { cleared: Mutex<Vec<Junk>>, off: Mutex<Vec<String>>, pub removed: Mutex<Vec<PathBuf>>, pub opened: Mutex<Vec<Target>>, pub went_back: Mutex<Vec<i64>>, more: Mutex<Vec<(String, i64)>>, pub now: u64 }

impl Default for MadeUp {
    fn default() -> Self {
        Self { cleared: Mutex::default(), off: Mutex::new(vec!["Mine/Spotify".into()]), removed: Mutex::default(), opened: Mutex::default(), went_back: Mutex::default(), more: Mutex::default(), now: 1_798_300_012 }
    }
}

const STEAM: &str = "Program Files (x86)/Steam/steamapps/common";

impl MadeUp {
    fn heap(junk: Junk) -> u64 {
        let tenths = [92, 48, 9, 27, 44, 31][junk as usize];
        tenths * GB / 10
    }
}

impl Machine for MadeUp {
    fn drives(&self, usb: bool) -> Vec<Space> {
        let gone: u64 = self.cleared.lock().unwrap().iter().map(|junk| Self::heap(*junk)).sum();
        let mut all = vec![
            Space { letter: 'C', name: "Windows".into(), free: 189 * GB + gone, total: 931 * GB, loose: false },
            Space { letter: 'D', name: "Games".into(), free: 809 * GB, total: 1863 * GB, loose: false },
        ];
        if usb { all.push(Space { letter: 'E', name: "Stick".into(), free: 21 * GB, total: 58 * GB, loose: true }) }
        all
    }

    fn look(&self, letter: char, _: Speed, progress: &Progress) -> Option<Drive> {
        let game = |name: &str| format!("{STEAM}/{name}/world.pak");
        let list: Vec<(String, u64)> = if letter == 'C' {
            [(game("Ridgeline"), 142), (game("Orbiter"), 118), (game("Bladewake"), 87), (game("Kart Club"), 41),
                ("Users/sam/Videos/Holidays/lisbon.mkv".into(), 38), ("Users/sam/Videos/Holidays/alps.mkv".into(), 24), ("Users/sam/Videos/Holidays/beach.mp4".into(), 8),
                ("Users/sam/Videos/Clips/best of.mp4".into(), 21), ("Users/sam/Videos/Clips/finals.mp4".into(), 13), ("Users/sam/Videos/birthday.mov".into(), 20),
                ("Program Files/Studio/studio.bin".into(), 40), ("Program Files/Editor/editor.bin".into(), 30), ("Users/sam/AppData/Local/Chat/cache.bin".into(), 26),
                ("Windows/System32/all.dll".into(), 62), ("Users/sam/Pictures/2026/a.jpg".into(), 26), ("Users/sam/Pictures/2025/b.jpg".into(), 15), ("Users/sam/Documents/Projects/big.dat".into(), 31)].into()
        } else {
            [("Bigger", 0)].iter().map(|_| ("SteamLibrary/steamapps/common/Mossgrove/world.pak".to_owned(), 610)).chain([("SteamLibrary/steamapps/common/Farorbit/world.pak".into(), 320), ("Backups/2025/pc.dat".into(), 124)]).collect()
        };
        let removed = self.removed.lock().unwrap();
        let gone = |place: &str| removed.iter().any(|path| Path::new(&format!("{letter}:/{place}")).starts_with(path));
        let list: Vec<(&str, u64)> = list.iter().filter(|(place, _)| !gone(place)).map(|(place, size)| (place.as_str(), size * GB)).collect();
        progress.bytes.store(list.iter().map(|(_, size)| size).sum(), Relaxed);
        let mut drive = Drive::of(&list);
        drive.root = format!("{letter}:/").into();
        Some(drive)
    }

    fn games(&self) -> Vec<Game> {
        let day = 86_400;
        [(101, "Ridgeline", 'C', 0), (102, "Orbiter", 'C', 3), (103, "Bladewake", 'C', 190), (104, "Kart Club", 'C', 40), (105, "Mossgrove", 'D', 9), (106, "Farorbit", 'D', 400)]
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
            _ => return None,
        };
        image::load_from_memory(bytes).ok().map(image::DynamicImage::into_rgba8)
    }

    fn heaps(&self, _: Rules) -> Vec<Heap> {
        let cleared = self.cleared.lock().unwrap();
        Junk::ALL.map(|junk| Heap { junk, size: if cleared.contains(&junk) { 0 } else { Self::heap(junk) }, piles: vec![] }).into()
    }

    fn starts(&self, _: &HashMap<String, Weight>) -> Vec<Start> {
        let off = self.off.lock().unwrap();
        let mut all = [("Harbour Chat", Weight::Heavy), ("Orbiter Launcher", Weight::Heavy), ("Studio", Weight::Heavy), ("Night Recorder", Weight::Medium), ("Spotify", Weight::Medium), ("Mouse Tools", Weight::Light), ("Kart Club Helper", Weight::Light)]
            .map(|(name, weight)| Start { place: Place::Mine, key: name.into(), name: name.into(), on: !off.contains(&format!("Mine/{name}")), weight: Some(weight), picture: None });
        startup::sort(&mut all);
        all.into()
    }

    fn index(&self, _: bool, _: &AtomicBool) -> Index {
        let mut things: Vec<Thing> = self.games().into_iter().map(|game| Thing::new(game.name, "Game", Target::Game(game.app))).collect();
        things.extend(["Orb Editor", "Studio", "Harbour Chat", "Night Recorder", "Notepad", "Calculator"].map(|name| Thing::new(name, "App", Target::Store(name.into()))));
        things.extend(find::settings());
        let ago = |days: u64| self.now - days * 86_400;
        let files = Files::of("C:/Users/sam", &[
            ("Documents/Orbit notes.pdf", ago(1)), ("Pictures/orb-wallpaper.png", ago(170)), ("Downloads/Orbiter mods/readme.txt", ago(200)), ("Videos/Orbiter finals.mp4", ago(60)),
            ("Videos/Beach day.mp4", ago(0)), ("Documents/Holiday plan.docx", ago(1) + 9), ("Pictures/Lisbon/tram.jpg", ago(2)), ("Documents/Budget.xlsx", ago(3)), ("Music/Evening mix.mp3", ago(5)),
        ]);
        Index { things, files }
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
        for item in &mut kept.items { (item.sure, item.copies) = (self.now - 1200, self.copies(item, 'D').len()) }
        Some(kept)
    }

    fn offers(&self) -> Vec<Offer> {
        let game = |app: u32, name: &str, mb: u64| Offer { name: name.into(), app: Some(app), game: true, from: vec![format!("C:/Users/sam/Saved Games/{name}").into()], size: mb << 20 };
        let folder = |name: &str, size: u64| Offer { name: name.into(), app: None, game: false, from: vec![format!("C:/Users/sam/{name}").into()], size };
        vec![game(101, "Ridgeline", 14), game(102, "Orbiter", 32), game(104, "Kart Club", 3), game(103, "Bladewake", 58), folder("Documents", 21 * GB / 10), folder("Pictures", 41 * GB), folder("Desktop", 3 * GB / 10), folder("Videos", 124 * GB)]
    }

    fn pick_folder(&self) -> Option<PathBuf> { Some("C:/Users/sam/Projects".into()) }

    fn copies(&self, item: &Item, _: char) -> Vec<Copy> {
        let now = self.now as i64;
        let many = match item.app { Some(101) => 12, Some(102) => 8, Some(103) => 5, None => 9, _ => 0 };
        let more = self.more.lock().unwrap();
        let own = more.iter().rev().filter(|(folder, _)| *folder == item.folder).map(|(_, at)| *at);
        let old = (0..many).map(|n: i64| now - 1200 - [0, 12_300, 85_000][n.min(2) as usize] - (n - 2).max(0) * 93_700);
        own.chain(old).enumerate().map(|(n, at)| Copy { at, path: format!("D:/{}", backup::stamp(at)).into(), size: item.size.saturating_sub((n as u64 / 2) << 20).max(1 << 20) }).collect()
    }

    fn copy(&self, item: &Item, to: char, _: u32, _: bool, _: &Progress) -> Result<Done, Trouble> {
        if item.copies == 0 { self.more.lock().unwrap().push((item.folder.clone(), self.now as i64)) }
        Ok(Done { new: item.copies == 0, missed: 0, size: item.size, copies: self.copies(item, to).len() })
    }

    fn go_back(&self, _: &Item, copy: &Copy, _: char) -> Result<(), String> {
        self.went_back.lock().unwrap().push(copy.at);
        Ok(())
    }

    fn weigh(&self) -> HashMap<String, Weight> { HashMap::new() }
    fn pretends(&self) -> bool { true }
    fn show(&self, _: &Path) {}

    fn clear(&self, heap: &Heap) -> Result<u64, String> {
        self.cleared.lock().unwrap().push(heap.junk);
        Ok(heap.size)
    }

    fn recycle(&self, path: &Path) -> Result<(), String> {
        self.removed.lock().unwrap().push(path.to_owned());
        Ok(())
    }

    fn uninstall(&self, app: Option<u32>) {
        if let Some(game) = self.games().into_iter().find(|game| Some(game.app) == app) { self.removed.lock().unwrap().push(game.folder) }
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
    {
        if std::env::var_os("TIDY_MADE_UP").is_none() {
            return if std::env::var_os("TIDY_ONLY_LOOKING").is_some() { Arc::new(OnlyLooking(crate::win::Real)) } else { Arc::new(crate::win::Real) };
        }
    }
    Arc::new(MadeUp::default())
}
