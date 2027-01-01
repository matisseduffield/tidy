//! Someone who presses anything, in any order, while the PC changes under their hands. Nothing may fall over, nothing may go that wasn't
//! held for, what's shown has to be what's there, and everything has to come to rest again.
//! `MONKEYS=500 cargo test --bin tidy a_monkey -- --nocapture` for a long one, and `MONKEY=<start> MONKEYS=1` for that very one again.

use super::tests::Screen;
use super::*;
use eframe::egui::Event as E;
use std::sync::{Mutex, atomic::{AtomicBool, AtomicU64}};
use tidy::{apps::{self, Ended, Left, Trace}, backup::{Copy, Done, Item, Kept, Offer, To, Trouble}, clean::{Item as Junked, Rules}, find::{Files, Target, Thing}, machine::MadeUp, startup::Place};
use window::Section;

/// Quit is pressed as well, and would end the test itself.
pub static STAYS: AtomicBool = AtomicBool::new(false);

/// Small, and the same for the same start.
struct Dice(u64);

impl Dice {
    fn of(start: u64) -> Self { Self(start.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1) }

    fn roll(&mut self, below: usize) -> usize {
        (self.0 ^= self.0 << 13, self.0 ^= self.0 >> 7, self.0 ^= self.0 << 17);
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % below.max(1)
    }

    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T { &of[self.roll(of.len())] }
}

/// Says what was done if it ends badly.
struct Diary(u64, Vec<String>);

impl Drop for Diary {
    fn drop(&mut self) {
        if std::thread::panicking() { println!("start {}: {}", self.0, self.1.join(" | ")) }
    }
}

// ---------------------------------------------------------------- a PC that changes

/// What was really done to the PC.
#[derive(Clone, Debug, PartialEq)]
enum Did { Cleared(Junk, Vec<PathBuf>), Binned(PathBuf), Steam(u32), Uninstalled(String), Left(Vec<apps::Kind>), Switched(String, bool), Back(i64) }

const GB: u64 = 1 << 30;
const ODD: [&str; 12] = [
    "A name that goes on and on and on, as if whoever thought of it was paid for every letter that is in it, and then some more of them",
    "夜のゲーム 夜のゲーム 夜のゲーム", "מחשבון", "برنامج النسخ الاحتياطي للصور والملفات", "Zoë’s e\u{301}ditör", "👩‍👩‍👧‍👦 Family 🔧", "...", "ẞTRAßE İstanbul ŉ", "a\tb\nc", "-", "กำลังค้นหาไฟล์ทั้งหมด", "\u{200b}",
];

fn paths(heap: &Heap) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = heap.items().map(|(item, _)| item.path.clone()).collect();
    all.sort();
    all
}

impl World {
    fn heaps(&self, rules: Rules) -> Vec<Heap> {
        let now = std::time::UNIX_EPOCH + Duration::from_secs(self.now);
        Junk::ALL.map(|junk| {
            let (fresh, old): (Vec<_>, Vec<_>) = self.heaps[junk as usize].iter().cloned().partition(|item| junk == Junk::Bin && rules.is_fresh(item.at, now));
            Heap::of(junk, [(old, false), (fresh, true)].map(|(files, fresh)| tidy::clean::Pile { files, rules, fresh, ..Default::default() }).into())
        }).into()
    }
}

struct World {
    spaces: Vec<Space>,
    /// Place, size and when it was changed.
    files: HashMap<char, Vec<(String, u64, u64)>>,
    /// Drives that can't be read just now.
    shut: HashSet<char>,
    heaps: Vec<Vec<Junked>>,
    starts: Vec<Start>,
    apps: Vec<apps::App>,
    copies: HashMap<(String, String), Vec<Copy>>,
    kit: Option<To>,
    /// How long each thing takes, in milliseconds.
    slow: u64,
    /// Nothing that would change something works.
    refuses: bool,
    trouble: Option<Trouble>,
    /// How the next uninstaller ends.
    ends: usize,
    picks: Option<PathBuf>,
    now: u64,
    did: Vec<Did>,
}

struct Wild { base: MadeUp, w: Mutex<World>, days: AtomicBool }

impl Wild {
    fn new(dice: &mut Dice) -> Self {
        let base = MadeUp::default();
        let mut files = HashMap::new();
        for letter in ['C', 'D'] {
            let drive = base.look(letter, Speed::Normal, &Progress::default()).unwrap();
            let all = drive.folders.iter().enumerate().flat_map(|(at, folder)| folder.files.iter().map(move |file| (at, file)));
            files.insert(letter, all.map(|(at, file)| ([drive.parts(at), vec![file.name.clone()]].concat().join("/"), file.size, file.changed)).collect::<Vec<_>>());
        }
        files.insert('E', vec![("Films/a.mkv".into(), 9 * GB, base.now - 99), ("b.jpg".into(), 3 << 20, base.now)]);
        files.insert('F', vec![("Old/PC/photo.jpg".into(), 30 << 20, 5)]);
        let (mut starts, mut apps) = (base.starts(&HashMap::new()), base.apps());
        if dice.roll(3) == 0 {
            for (at, name) in ODD.iter().enumerate() {
                let own = files.get_mut(&'C').unwrap();
                let safe = name.replace(['\t', '\n'], " ");
                own.push((format!("Users/sam/Documents/{safe}/{safe}.mkv"), (at as u64 + 1) * GB, base.now - at as u64 * 9_999_999));
                own.push((format!("Users/sam/{safe}.zip"), 2 * GB, base.now));
                if at < starts.len() { starts[at].name = (*name).into() }
                if at < apps.len() { (apps[at].name, apps[at].maker) = ((*name).into(), (*name).into()) }
            }
        }
        let odd = dice.roll(4);
        let w = World {
            spaces: base.drives(false), files, shut: HashSet::new(), heaps: base.heaps(Rules::default()).iter().map(|heap| heap.items().map(|(item, _)| item.clone()).collect()).collect(), starts, apps, copies: HashMap::new(), kit: None,
            slow: 0, refuses: false, trouble: None, ends: 0, picks: Some("C:/Users/sam/Projects".into()), now: base.now, did: vec![],
        };
        let wild = Self { base, w: Mutex::new(w), days: (odd > 0).into() };
        if odd == 1 { wild.w.lock().unwrap().spaces.truncate(1) }
        wild
    }

    fn w(&self) -> std::sync::MutexGuard<'_, World> { self.w.lock().unwrap_or_else(|broken| broken.into_inner()) }

    fn slowly(&self) {
        let slow = self.w().slow;
        if slow > 0 { std::thread::sleep(Duration::from_millis(slow)) }
    }

    /// Writes down that this was asked for, and says whether it's done.
    fn did(&self, what: Did) -> Result<(), String> {
        let mut w = self.w();
        w.did.push(what);
        if w.refuses { Err("Windows refused that".into()) } else { Ok(()) }
    }
}

fn text(path: &Path) -> String { path.to_string_lossy().replace('\\', "/") }

impl Machine for Wild {
    fn drives(&self, usb: bool) -> Vec<Space> { self.w().spaces.iter().filter(|space| usb || !space.loose).cloned().collect() }

    fn look(&self, letter: char, _: Speed, progress: &Progress) -> Option<Drive> {
        let files = { let w = self.w(); (!w.shut.contains(&letter) && w.spaces.iter().any(|space| space.letter == letter)).then(|| w.files[&letter].clone()) };
        self.slowly();
        if progress.stop.load(Ordering::Relaxed) { return None }
        let files: Vec<(&str, u64, u64)> = files.as_ref()?.iter().map(|(place, size, at)| (place.as_str(), *size, *at)).collect();
        progress.bytes.store(files.iter().map(|(_, size, _)| size).sum(), Ordering::Relaxed);
        let mut drive = Drive::dated(&files);
        drive.root = format!("{letter}:/").into();
        Some(drive)
    }

    fn list(&self, path: &Path, _: &HashSet<String>) -> Vec<tidy::listing::Entry> {
        self.slowly();
        let whole = text(path);
        let Some(drive) = whole.chars().next().and_then(|letter| self.look(letter, Speed::Normal, &Progress::default())) else { return vec![] };
        let parts: Vec<String> = whole.split('/').skip(1).filter(|part| !part.is_empty()).map(str::to_owned).collect();
        let Some(folder) = drive.find(&parts).map(|at| &drive.folders[at]) else { return vec![] };
        let entry = |name: &str, folder, size, changed| tidy::listing::Entry { name: name.into(), folder, size, room: size, changed };
        folder.inside.iter().map(|&at| entry(&drive.folders[at].name, true, 0, 0)).chain(folder.files.iter().map(|file| entry(&file.name, false, file.size, file.changed))).collect()
    }

    fn twins(&self, groups: Vec<(u64, Vec<PathBuf>)>, progress: &Progress) -> Option<Vec<(u64, Vec<PathBuf>)>> {
        self.slowly();
        if progress.stop.load(Ordering::Relaxed) { None } else { self.base.twins(groups, progress) }
    }

    fn days(&self, drive: &Drive, used: u64) -> Option<Vec<tidy::grew::Day>> { if self.days.load(Ordering::Relaxed) { self.base.days(drive, used) } else { None } }
    fn games(&self) -> Vec<Game> { self.base.games() }

    fn art(&self, app: u32) -> Option<image::RgbaImage> {
        match app % 3 { 0 => None, 1 => Some(image::RgbaImage::from_pixel(96, 31, image::Rgba([90, 40, 160, 255]))), _ => Some(image::RgbaImage::from_pixel(92, 43, image::Rgba([20, 140, 160, 255]))) }
    }

    fn heaps(&self, rules: Rules) -> Vec<Heap> {
        let all = self.w().heaps(rules);
        self.slowly();
        all
    }

    fn starts(&self, _: &HashMap<String, Weight>) -> Vec<Start> {
        let starts = self.w().starts.clone();
        self.slowly();
        starts
    }

    fn apps(&self) -> Vec<apps::App> {
        let apps = self.w().apps.clone();
        self.slowly();
        apps
    }

    fn weigh(&self) -> HashMap<String, Weight> { [("Mine/Studio".to_owned(), Weight::Light)].into() }
    fn show(&self, _: &Path) {}
    fn pretends(&self) -> bool { true }

    fn things(&self) -> Vec<Thing> {
        self.slowly();
        let mut things = self.base.things();
        things.extend(ODD.iter().map(|name| Thing::new(*name, "App", Target::Store((*name).into()))));
        things
    }

    fn files(&self, everywhere: bool, stop: &AtomicBool) -> Files {
        self.slowly();
        self.base.files(everywhere, stop)
    }

    fn face(&self, target: &Target) -> Option<image::RgbaImage> { if let Target::Game(app) = target { self.art(*app) } else { None } }

    fn open(&self, _: &Target) -> Result<(), String> {
        self.slowly();
        if self.w().refuses { Err("It isn’t there any more".into()) } else { Ok(()) }
    }

    fn kept(&self) -> Option<Kept> { if self.days.load(Ordering::Relaxed) { self.base.kept() } else { None } }
    fn offers(&self) -> Vec<Offer> { self.slowly(); self.base.offers() }
    fn pick_folder(&self) -> Option<PathBuf> { self.w().picks.clone() }
    fn kit_place(&self) -> Option<To> { self.w().kit.clone() }

    fn room(&self, to: &To) -> Option<u64> {
        match to { To::Drive(letter) => self.w().spaces.iter().find(|space| space.letter == *letter).map(|space| space.free), To::Folder { .. } => Some(u64::MAX) }
    }

    fn copies(&self, item: &Item, to: &To) -> Vec<Copy> {
        let mut w = self.w();
        w.copies.entry((item.folder.clone(), to.name())).or_insert_with(|| self.base.copies(item, to)).clone()
    }

    fn has_anothers(&self, folder: &str, _: &To, _: &[PathBuf]) -> bool { folder == "Desktop" }

    fn copy(&self, item: &Item, to: &To, _: u32, _: bool, progress: &Progress) -> Result<Done, Trouble> {
        self.slowly();
        if progress.stop.load(Ordering::Relaxed) { return Err(Trouble::Failed("Stopped".into())) }
        let mut copies = self.copies(item, to);
        let mut w = self.w();
        if let To::Drive(letter) = to && !w.spaces.iter().any(|space| space.letter == *letter) { return Err(Trouble::Away) }
        if let Some(trouble) = &w.trouble { return if let Trouble::Missed(missed) = trouble { Ok(Done { new: false, missed: *missed, size: item.size, copies: copies.len() }) } else { Err(trouble.clone()) } }
        let at = (w.now as i64).max(copies.first().map_or(0, |copy| copy.at + 1));
        copies.insert(0, Copy { at, path: format!("D:/{at}").into(), size: item.size });
        let many = copies.len();
        w.copies.insert((item.folder.clone(), to.name()), copies);
        Ok(Done { new: true, missed: 0, size: item.size, copies: many })
    }

    fn clear(&self, heap: &Heap) -> Result<u64, String> {
        self.slowly();
        self.did(Did::Cleared(heap.junk, paths(heap)))?;
        let mut w = self.w();
        let (mut size, now) = (0, w.now);
        for (agreed, _) in heap.items() {
            let Some(at) = w.heaps[heap.junk as usize].iter().position(|item| item == agreed) else { continue };
            let item = w.heaps[heap.junk as usize].remove(at);
            size += item.size;
            if !heap.junk.safe() { w.heaps[0].push(Junked { path: Path::new("C:/$Recycle.Bin").join(item.path.file_name().unwrap()), at: now, was: Some(item.path), ..item }) }
        }
        Ok(size)
    }

    fn recycle(&self, path: &Path) -> Result<(), String> {
        self.slowly();
        self.did(Did::Binned(path.into()))?;
        let (whole, mut w) = (text(path), self.w());
        let Some((letter, place)) = whole.split_once(":/") else { return Err("That isn’t a place".into()) };
        let files = w.files.get_mut(&letter.chars().next().unwrap()).unwrap();
        let before = files.len();
        files.retain(|(file, ..)| file != place && !file.starts_with(&format!("{place}/")));
        if files.len() < before { Ok(()) } else { Err("It isn’t there any more".into()) }
    }

    fn recycle_twin(&self, path: &Path, stays: &Path) -> Result<(), String> {
        let (path, stays) = (path.to_owned(), text(stays));
        let there = { let w = self.w(); w.files[&stays.chars().next().unwrap()].iter().any(|(file, ..)| stays.ends_with(&format!(":/{file}"))) };
        assert!(text(&path) != stays, "the one that stays went");
        if there { self.recycle(&path) } else { Err("They aren’t the same any more".into()) }
    }

    fn uninstall(&self, app: Option<u32>) { if let Some(app) = app { let _ = self.did(Did::Steam(app)); } }

    fn remove_app(&self, app: &apps::App) -> Ended {
        let _ = self.did(Did::Uninstalled(app.id()));
        self.slowly();
        let trace = Box::new(Trace::made_up(app));
        let mut w = self.w();
        match w.ends {
            0 => {}
            1 => return Ended::Still(trace),
            2 => {
                // It goes on by itself, and is gone a little later.
                w.apps.retain(|other| other.id() != app.id());
                return Ended::Still(trace);
            }
            _ => return Ended::Failed("Its uninstaller is missing".into()),
        }
        w.apps.retain(|other| other.id() != app.id());
        drop(w);
        let left = self.left_of(&trace);
        Ended::Gone(trace, left)
    }

    fn whole_of(&self, app: &apps::App) -> Vec<Left> { self.slowly(); self.base.whole_of(app) }
    fn left_of(&self, trace: &Trace) -> Vec<Left> { self.base.left_of(trace) }

    fn clear_left(&self, _: &Trace, agreed: &[Left]) -> Vec<(apps::Kind, u64, Result<(), String>)> {
        let end = self.did(Did::Left(agreed.iter().map(|left| left.kind).collect()));
        self.slowly();
        // The first can't go sometimes.
        agreed.iter().enumerate().map(|(nth, left)| (left.kind, left.size, if nth == 0 { end.clone() } else { Ok(()) })).collect()
    }

    fn set_start(&self, start: &Start, on: bool) -> Result<(), String> {
        self.did(Did::Switched(start.id(), on))?;
        self.w().starts.iter_mut().filter(|other| other.id() == start.id()).for_each(|other| other.on = on);
        Ok(())
    }

    fn go_back(&self, _: &Item, copy: &Copy, _: &To) -> Result<(), String> { self.slowly(); self.did(Did::Back(copy.at)) }
}

// ---------------------------------------------------------------- someone who does anything

struct Run {
    screen: Screen,
    pc: Arc<Wild>,
    dice: Dice,
    diary: Diary,
    /// What was held for long enough or answered with yes, and at which step.
    agreed: Vec<(usize, Did)>,
    /// How much of what was done has been looked at.
    seen: usize,
    /// The PC changed by itself since it was last looked at.
    outside: bool,
}

fn button(at: Pos2, pressed: bool) -> E { E::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() } }

impl Run {
    fn new(start: u64) -> Self {
        let mut dice = Dice::of(start);
        let scale = *dice.one(&[1.0, 1.0, 1.25, 1.5, 2.0]);
        let mut screen = Screen::new(scale);
        let pc = Arc::new(Wild::new(&mut dice));
        let (tell, events) = mpsc::channel();
        screen.app = App::with(screen.ctx.clone(), screen.app.window, screen.folder.clone(), pc.clone(), events);
        screen.tell = tell;
        screen.app.frozen = Some(pc.base.now);
        if scale > 1.4 && dice.roll(2) == 0 { screen.app.room = |_| (1366, 728) }
        screen.app.prefs.still = dice.roll(8) == 0;
        Self { screen, pc, dice, diary: Diary(start, vec![]), agreed: vec![], seen: 0, outside: false }
    }

    fn tell(&mut self, event: Event) { self.screen.tell.send(event).unwrap(); }

    fn anywhere(&mut self) -> Pos2 {
        let size = self.screen.size();
        pos2(self.dice.roll(size.x as usize) as f32, self.dice.roll(size.y as usize) as f32)
    }

    fn word(&mut self) -> Option<(String, Pos2)> {
        if self.screen.texts.is_empty() { return None }
        let (word, place) = self.dice.one(&self.screen.texts).clone();
        Some((word, place.center()))
    }

    /// Everything that a whole hold would do right now, read off what's shown.
    fn asked(&self) -> Vec<Did> {
        let app = &self.screen.app;
        let cleared = || app.going().iter().map(|heap| Did::Cleared(heap.junk, paths(heap))).collect::<Vec<_>>();
        let Some(panel) = &app.panel else { return if app.page == Page::Ask { cleared() } else { vec![] } };
        match panel.section {
            Section::Clean => cleared(),
            Section::Drives => {
                let mut all: Vec<Did> = app.closer.picked.keys().cloned().map(Did::Binned).collect();
                if !self.screen.has(window::REMOVE) || !all.is_empty() { return all }
                // What's selected has its name in the strip.
                let strip = WINDOW.y - window::EDGE - 62.0;
                let named: Vec<&String> = self.screen.texts.iter().filter(|(_, place)| place.top() > strip && place.left() > 200.0).map(|(words, _)| words).collect();
                let w = self.pc.w();
                for (place, ..) in w.files.get(&panel.letter).into_iter().flatten() {
                    let whole = format!("{}:/{place}", panel.letter);
                    for path in Path::new(&whole).ancestors() {
                        if path.file_name().is_some_and(|name| named.iter().any(|words| **words == name.to_string_lossy())) { all.push(Did::Binned(path.into())) }
                    }
                }
                all.extend(self.pc.games().into_iter().filter(|game| named.contains(&&game.name)).map(|game| Did::Steam(game.app)));
                all
            }
            Section::Apps => match &app.installed.gone {
                Some(gone) => { let mut kinds: Vec<_> = gone.picked.iter().copied().collect(); kinds.sort_by_key(|kind| *kind as usize); vec![Did::Left(kinds)] }
                None => app.installed.chosen.iter().cloned().map(Did::Uninstalled).collect(),
            },
            _ => vec![],
        }
    }

    /// Everything that one press could do right now, as it's been asked about.
    fn answers(&self) -> Vec<Did> {
        let app = &self.screen.app;
        let Some(panel) = &app.panel else { return vec![] };
        let switched = |id: &String| app.starts.iter().filter(|start| start.id() == *id).map(|start| Did::Switched(id.clone(), !start.on)).collect::<Vec<_>>();
        match panel.section {
            Section::Startup => panel.switching.iter().flat_map(switched).collect(),
            Section::Apps => app.installed.list.iter().filter(|one| Some(one.id()) == app.installed.chosen).flat_map(|one| one.boots.iter().flat_map(switched)).collect(),
            Section::Backup if panel.sure => app.keeping.copies.iter().filter_map(|(_, copies)| copies.get(app.keeping.chosen)).map(|copy| Did::Back(copy.at)).collect(),
            _ => vec![],
        }
    }

    /// Holds the mouse or a key down, and maybe something comes in between. Only what was asked about for the whole time counts.
    fn hold(&mut self) -> String {
        let button_of_it = self.screen.texts.iter().find(|(words, _)| words.starts_with("Hold to")).map(|(_, place)| place.center());
        let at = match button_of_it { Some(at) if self.dice.roll(8) > 0 => at, _ => self.anywhere() };
        let by_key = self.dice.roll(4) == 0;
        let long = *self.dice.one(&[0.1, 0.5, 0.8, 1.0, 1.0, 1.0, 1.3, 2.1]);
        let between = self.dice.roll(12);
        let when = self.dice.roll(60);
        let key = *self.dice.one(&[Key::Space, Key::Enter]);
        let tell = |key, pressed, repeat| E::Key { key, physical_key: None, pressed, repeat, modifiers: Default::default() };
        self.screen.frame(vec![E::PointerMoved(at)]);
        if by_key {
            // With the pointer elsewhere, and the button having the keyboard.
            let ids = [Id::unique("clear"), Id::unique("yes"), Id::unique("remove"), Id::unique("to bin"), Id::unique("remove left")];
            let id = match &self.screen.app.installed.chosen { Some(app) if self.dice.roll(2) == 0 => Id::unique(("uninstall", app.clone())), _ => *self.dice.one(&ids) };
            self.screen.ctx.memory_mut(|m| m.request_focus(id));
            self.screen.frame(vec![E::PointerMoved(pos2(1.0, 1.0))]);
        }
        let (mut same, mut asked) = (0.0, self.asked());
        self.screen.frame(vec![if by_key { tell(key, true, false) } else { button(at, true) }]);
        let mut did = String::new();
        for step in 0..(long * 60.0) as usize {
            let mut events = vec![];
            if step == when {
                match between {
                    0 => { events.push(E::PointerMoved(at + vec2(0.0, 80.0))); did = ", slips off".into() }
                    1 => { events.extend([tell(Key::Escape, true, false), tell(Key::Escape, false, false)]); did = ", Escape".into() }
                    2 => { events.extend([tell(Key::Tab, true, false), tell(Key::Tab, false, false)]); did = ", Tab".into() }
                    3 => { did = format!(", {}", self.change()) }
                    4 if self.screen.app.panel.is_none() => { self.tell(Event::Closed); did = ", closed".into() }
                    5 => { self.tell(Event::Keys); did = ", the keys".into() }
                    6 if !by_key => { events.extend([tell(Key::Enter, true, false), tell(Key::Enter, false, false)]); did = ", Enter".into() }
                    _ => {}
                }
            }
            if step == when + 9 && between == 0 { events.push(E::PointerMoved(at)) }
            if by_key && step % 4 == 3 { events.push(tell(key, true, true)) }
            self.screen.frame(events);
            let now = self.asked();
            // What's being done takes away what was asked about in the same frame.
            if same >= HOLD - 0.1 { self.agree(asked.clone()) }
            if now == asked { same += 1.0 / 60.0 } else { (same, asked) = (0.0, now) }
        }
        if self.dice.roll(9) > 0 {
            self.screen.frame(vec![if by_key { tell(key, false, false) } else { button(at, false) }]);
        } else {
            // It closes under the finger, so nobody hears it being let go.
            self.screen.app.close();
            // Of the keys Windows says so.
            self.screen.frame(vec![E::WindowFocused(false)]);
            did += ", and it closes";
        }
        if self.screen.app.unseen { self.shown() }
        format!("hold {} {long} at {at:?}{did}", if by_key { "a key" } else { "the mouse" })
    }

    fn agree(&mut self, what: Vec<Did>) {
        let step = self.diary.1.len();
        for one in what { if !self.agreed.contains(&(step, one.clone())) { self.agreed.push((step, one)) } }
    }

    fn change(&mut self) -> String {
        self.outside = true;
        let (what, which) = (self.dice.roll(17), self.dice.roll(1000));
        let mut w = self.pc.w();
        match what {
            0 => if let Some(at) = w.spaces.iter().position(|space| space.letter == 'D') { w.spaces.remove(at); } else { w.spaces.insert(1, Space { letter: 'D', name: "Games".into(), free: 809 * GB, total: 1863 * GB, loose: false }) },
            1 => if let Some(at) = w.spaces.iter().position(|space| space.letter == 'E') { w.spaces.remove(at); } else { w.spaces.push(Space { letter: 'E', name: "Stick".into(), free: 21 * GB, total: 58 * GB, loose: true }) },
            2 => if let Some(at) = w.spaces.iter().position(|space| space.letter == 'F') { w.spaces.remove(at); } else { w.spaces.push(Space { letter: 'F', name: ODD[which % ODD.len()].into(), free: 0, total: if which % 2 == 0 { 0 } else { 8 * GB }, loose: false }) },
            3 => { let letter = ['C', 'D', 'E'][which % 3]; if !w.shut.remove(&letter) { w.shut.insert(letter); } }
            4 => { let many = w.starts.len(); if many > 0 { w.starts.remove(which % many); } }
            5 => w.starts.push(Start { place: Place::Everyone, key: format!("new {which}"), name: ODD[which % ODD.len()].into(), on: which % 2 == 0, weight: None, picture: None }),
            6 => { let many = w.apps.len(); if many > 0 { w.apps.remove(which % many); } }
            7 => w.slow = [0, 0, 3, 15, 60][which % 5],
            8 => w.refuses ^= true,
            9 => w.trouble = [None, None, Some(Trouble::Full), Some(Trouble::Missed(3)), Some(Trouble::Gone), Some(Trouble::Failed(ODD[which % ODD.len()].into()))][which % 6].clone(),
            10 => w.ends = which % 4,
            11 => w.picks = [None, Some("D:/"), Some("C:/Users/sam/Projects"), Some("D:/Tidy Backup"), Some("C:/Users/sam/夜 夜 夜 夜 夜 夜 夜 夜 夜 夜 夜"), Some("C:/Users/sam/Documents")][which % 6].map(PathBuf::from),
            12 => w.kit = [None, Some(To::Drive('D')), Some(To::Folder { name: "Google Drive".into(), path: "/My Drive".into() }), Some(To::Folder { name: ODD[0].into(), path: "/x".into() })][which % 4].clone(),
            13 => {
                let (junk, now) = (which % 6, w.now);
                let name = ["new.tmp", "夜のゲーム", "a b.zip"][which % 3];
                let was = (junk == 0).then(|| PathBuf::from(format!("C:/Users/sam/{}/{name}", ODD[which % ODD.len()].replace(['\t', '\n'], " "))));
                let new = Junked { path: format!("C:/there/{junk}/{which}/{name}").into(), size: [0, 1, 700 << 20, 40 * GB, 1 << 50][which / 6 % 5], at: now.saturating_sub([0, 86_400 * 5, 86_400 * 45][which % 3]), folder: which % 2 == 0, was };
                match which % 4 { 0 => w.heaps[junk].clear(), 1 => { w.heaps[junk].pop(); } _ => { w.heaps[junk].retain(|item| item.path != new.path); w.heaps[junk].push(new) } }
            }
            14 => { let files = w.files.get_mut(&['C', 'D', 'E'][which % 3]).unwrap(); if !files.is_empty() { let at = which % files.len(); files.remove(at); } }
            15 => w.files.get_mut(&['C', 'D', 'E'][which % 3]).unwrap().push((format!("Users/sam/Videos/new {which}/film.mkv"), (which as u64 % 40) * GB / 3, 1_798_300_012)),
            _ => {
                let by = [3600, 86_400 * 4, 86_400 * 400][which % 3];
                w.now = if which % 2 == 0 { w.now + by } else { w.now.saturating_sub(by) };
                self.screen.app.frozen = Some(w.now);
            }
        }
        format!("the PC {what} {which}")
    }

    /// One of many things someone may do.
    fn act(&mut self) -> String {
        if !self.screen.app.open {
            // Nobody can press anything then.
            return match self.dice.roll(8) {
                0 => { self.screen.app.take_events(); self.change() }
                1 => { self.tell(Event::Due); self.screen.app.take_events(); "an hour later".into() }
                2 => { self.tell(Event::Keys); self.shown(); "the keys".into() }
                nth => { self.tell(Event::Opened { menu: nth == 3 }); self.shown(); format!("open, menu {}", nth == 3) }
            };
        }
        // With something to hold in sight it's mostly that.
        if self.screen.words().iter().any(|words| words.starts_with("Hold to")) && self.dice.roll(3) == 0 { return self.hold() }
        match self.dice.roll(40) {
            32..=39 => self.mean_it(),
            0..=10 => {
                let Some((word, at)) = self.word() else { return "nothing to press".into() };
                self.press(at);
                format!("press {word:?} at {at:?}")
            }
            11..=13 => { let at = self.anywhere(); self.press(at); format!("press {at:?}") }
            14..=18 => self.hold(),
            19 => {
                let (from, to) = (self.anywhere(), self.anywhere());
                self.screen.frame(vec![E::PointerMoved(from)]);
                self.screen.frame(vec![button(from, true)]);
                for step in 1..=6 { self.screen.frame(vec![E::PointerMoved(from + (to - from) * step as f32 / 6.0)]) }
                self.screen.frame(vec![button(to, false)]);
                format!("drag {from:?} to {to:?}")
            }
            20..=21 => {
                let (at, lines) = (self.anywhere(), self.dice.roll(61) as f32 - 30.0);
                self.screen.frame(vec![E::PointerMoved(at)]);
                self.screen.frame(vec![E::MouseWheel { source: egui::MouseWheelSource::Wheel, unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, lines), phase: egui::TouchPhase::Move, modifiers: Default::default() }]);
                format!("wheel {lines} at {at:?}")
            }
            22..=23 => {
                let key = *self.dice.one(&[Key::Tab, Key::Tab, Key::Tab, Key::Enter, Key::Space, Key::Escape, Key::ArrowDown, Key::ArrowUp, Key::ArrowLeft, Key::ArrowRight, Key::Backspace, Key::Delete]);
                let modifiers = *self.dice.one(&[egui::Modifiers::NONE, egui::Modifiers::NONE, egui::Modifiers::NONE, egui::Modifiers::COMMAND, egui::Modifiers::SHIFT]);
                for pressed in [true, false] { self.screen.frame(vec![E::Key { key, physical_key: None, pressed, repeat: false, modifiers }]) }
                format!("key {key:?} {modifiers:?}")
            }
            24 => {
                let words = *self.dice.one(&["orb", "over 2 gb", ".mkv", "夜", " ", "-old .zip under 99999999999999999999 tb", "older than 99999999999999 years", "before 2024", "é", "a very long name that goes on and on and on and on and on and on and on and on and on and on and on and on and on"]);
                self.screen.frame(vec![E::Text(words.into())]);
                format!("type {words:?}")
            }
            25 => {
                let event = match self.dice.roll(6) {
                    0 | 1 if self.screen.app.panel.is_none() => Event::Closed,
                    2 => Event::Beside,
                    3 => Event::Keys,
                    4 => Event::Locked,
                    _ => Event::Due,
                };
                self.tell(event);
                if event == Event::Keys { self.shown() }
                format!("{event:?}")
            }
            26 => {
                self.screen.app.close();
                "close".into()
            }
            27..=28 => {
                let section = *self.dice.one(&[Section::Drives, Section::Clean, Section::Apps, Section::Startup, Section::Backup, Section::Settings, Section::About]);
                if self.screen.app.panel.is_none() {
                    self.screen.app.open_window(section, None);
                } else {
                    let name = match section { Section::Drives => "Drives", Section::Clean => "Clean up", Section::Apps => "Apps", Section::Startup => "Startup", Section::Backup => "Backup", Section::Settings => "Settings", Section::About => "About" };
                    let at = self.screen.texts.iter().find(|(words, place)| words == name && place.left() < 190.0).map(|(_, place)| place.center());
                    if let Some(at) = at { self.press(at) }
                }
                format!("go to {section:?}")
            }
            29 if self.screen.app.panel.is_some() => {
                // Minimised, it goes on without being drawn.
                let mut did = "minimised".to_owned();
                for _ in 0..self.dice.roll(4) {
                    match self.dice.roll(4) { 0 => { did += ", "; did += &self.change() } 1 => self.tell(Event::Due), _ => {} }
                    std::thread::sleep(Duration::from_millis(10));
                    self.screen.app.take_events();
                }
                did
            }
            _ => self.change(),
        }
    }

    /// Something that leads somewhere, or a place in the page beside the sidebar.
    fn mean_it(&mut self) -> String {
        const LEADS: [&str; 37] = [
            "Look inside", "Go back", "Stop copying", "Stop", "Add", "Start", "Copy now", "Another folder", "Turn off", "Turn on", "Biggest", "Saved twice", "Untouched", "Grew", "Pick the sure ones", "Keep all", "All apps", "Reset", "Month", "2 years",
            "Size", "Reset settings", "Keep maps ready", "Forget", "Look again", "Old downloads", "Recycle Bin", "Temporary files", "Back", "D:", "E:", "Cancel", "USB drives", "100 MB", "Every day", "By hand", "Name",
        ];
        if self.dice.roll(6) == 0 && self.screen.app.panel.as_ref().is_some_and(|panel| panel.section == Section::Drives && self.screen.app.looks.contains_key(&panel.letter)) {
            use closer_page::View;
            let view = *self.dice.one(&[View::Map, View::Folders, View::Kinds, View::Biggest, View::Twins, View::Untouched, View::Grew]);
            self.screen.app.see(view);
            return format!("see {view:?}");
        }
        let leads: Vec<(String, Pos2)> = self.screen.texts.iter().filter(|(words, _)| LEADS.contains(&words.as_str())).map(|(words, place)| (words.clone(), place.center())).collect();
        if leads.is_empty() || self.dice.roll(2) == 0 {
            let at = pos2(220.0 + self.dice.roll(560) as f32, 120.0 + self.dice.roll(380) as f32);
            self.press(at);
            return format!("press {at:?}");
        }
        let (words, at) = self.dice.one(&leads).clone();
        self.press(at);
        format!("mean {words:?} at {at:?}")
    }

    fn shown(&mut self) {
        for _ in 0..self.dice.roll(3) + 1 { self.screen.frame(Vec::new()) }
        self.tell(Event::Shown);
        self.screen.frame(Vec::new());
    }

    fn press(&mut self, at: Pos2) {
        self.screen.frame(vec![E::PointerMoved(at)]);
        self.screen.frame(vec![E::PointerMoved(at), button(at, true)]);
        self.screen.frame(vec![button(at, false)]);
    }

    fn step(&mut self) {
        let answers = self.answers();
        let (kept, stopping) = (self.screen.app.keeping.kept.items.len(), self.screen.app.panel.as_ref().is_some_and(|panel| panel.section == Section::Backup && panel.switching.is_some()));
        let did = self.act();
        self.agree(answers);
        self.diary.1.push(did);
        assert!(stopping || self.screen.app.keeping.kept.items.len() >= kept, "something isn't kept safe any more, and nobody was asked");
        // Sometimes the next one comes before the last has settled.
        if self.dice.roll(3) == 0 { self.screen.settle() } else { let long = self.dice.roll(20) as f32 / 60.0; self.screen.wait(long) }
        self.whole();
    }

    /// What has to be true at any time.
    fn whole(&mut self) {
        let step = self.diary.1.len();
        let did: Vec<Did> = self.pc.w().did[self.seen..].to_vec();
        self.seen += did.len();
        for one in did {
            let same = |agreed: &Did| match (agreed, &one) {
                (Did::Left(agreed), Did::Left(done)) => { let mut done = done.clone(); done.sort_by_key(|kind| *kind as usize); *agreed == done }
                (Did::Binned(agreed), Did::Binned(done)) => text(agreed) == text(done),
                (agreed, done) => agreed == done,
            };
            assert!(self.agreed.iter().any(|(at, agreed)| at + 30 > step && same(agreed)), "nobody agreed to {one:?}, only to {:?}", self.agreed);
        }
        self.agreed.retain(|(at, _)| at + 30 > step);
        let app = &self.screen.app;
        for group in app.closer.twins.values().flatten() {
            let twice = app.panel.as_ref().is_some_and(|panel| panel.close == closer_page::View::Twins);
            assert!(!twice || group.paths.iter().any(|path| !app.closer.picked.contains_key(path)), "none of the same files would stay");
        }
        assert!(app.finder.at == 0 || app.finder.at < app.finder.hits.0.len() + app.finder.hits.1.len());
    }

    /// Nobody does anything for a while.
    fn rest(&mut self) {
        self.screen.frame(vec![E::PointerGone]);
        self.screen.settle();
        self.screen.settle();
        self.screen.app.toast = None;
        self.screen.wait(2.0);
        self.diary.1.push(format!("rest on {:?} {:?}, shows {:?}", self.screen.app.page, self.screen.app.panel.as_ref().map(|panel| (panel.section, panel.close)), self.screen.words()));
        self.whole();
        assert!(self.screen.delay >= Duration::from_secs(1), "it never rests, because of {:?}", self.screen.ctx.repaint_causes());
        if !self.screen.app.open { return }
        // Nobody answers there about new versions.
        let asks = self.screen.app.panel.as_ref().is_some_and(|panel| panel.section == Section::About);
        for busy in ["Looking", "Looking for saves", "Clearing", "Moving", "Comparing", "Putting it back", "Removing", "Measuring", "Look for its own window", "Copying"] {
            assert!(asks || !self.screen.has(busy), "it's still {busy}, though nothing's going on");
        }
        assert!(!self.screen.words().iter().any(|words| words.starts_with("Comparing,") || words.starts_with("Copying ")), "it's still at something, though nothing's going on");
        let least = if self.screen.app.panel.is_some() { self.screen.texts.iter().filter(|(_, place)| place.left() > 192.0).count() } else { self.screen.texts.len() };
        assert!(least > 1, "an empty page");
        let app = &self.screen.app;
        assert!(app.known == (true, true) && app.asked == 0 && !app.clearing && !app.closer.going && app.keeping.copying.is_none() && !app.keeping.going_back && app.installed.going.is_none());
        self.saved();
        if !self.outside { self.agrees() }
    }

    /// What's written down is what counts.
    fn saved(&self) {
        let app = &self.screen.app;
        let (prefs, kept) = (self.screen.folder.join("settings.json"), self.screen.folder.join("backup.json"));
        if prefs.exists() && !app.elsewhere {
            let plain = |prefs: &Prefs| Prefs { counted: 0, still: false, anchor: None, ..prefs.clone() };
            assert_eq!(plain(&Prefs::load(&prefs)), plain(&app.prefs), "what's written down isn't what's shown");
        }
        if kept.exists() {
            let plain = |kept: &Kept| kept.items.iter().map(|item| (item.folder.clone(), item.copies, item.trouble.clone())).collect::<Vec<_>>();
            match Kept::load(&kept) {
                Some(kept) => assert_eq!(plain(&kept), plain(&app.keeping.kept)),
                None => assert!(kept.with_file_name("backup.json.broken").exists(), "what's written down can't be read"),
            }
        }
    }

    /// What's shown is what's there.
    fn agrees(&self) {
        let (app, w) = (&self.screen.app, self.pc.w());
        let spaces: Vec<Space> = w.spaces.iter().filter(|space| app.prefs.usb || !space.loose).cloned().collect();
        assert_eq!(app.spaces, spaces);
        let lists = app.lists();
        for junk in Junk::ALL { assert_eq!(lists[junk as usize].items().collect::<Vec<_>>(), w.heaps(app.prefs.rules())[junk as usize].items().collect::<Vec<_>>(), "{junk:?}") }
        let on = |starts: &[Start]| { let mut all: Vec<(String, bool)> = starts.iter().map(|start| (start.id(), start.on)).collect(); all.sort(); all };
        assert_eq!(on(&app.starts), on(&w.starts));
        if app.installed.known {
            let ids = |apps: &[apps::App]| { let mut all: Vec<String> = apps.iter().map(apps::App::id).collect(); all.sort(); all };
            assert_eq!(ids(&app.installed.list), ids(&w.apps));
        }
        for (letter, look) in app.looks.iter().filter(|(letter, _)| spaces.iter().any(|space| space.letter == **letter)) {
            for (at, folder) in look.drive.folders.iter().enumerate() {
                for file in &folder.files {
                    let place = [look.drive.parts(at), vec![file.name.clone()]].concat().join("/");
                    assert!(w.files[letter].iter().any(|(known, ..)| *known == place), "{letter}:/{place} went, and is still shown");
                }
            }
        }
        if let Some((folder, copies)) = &app.keeping.copies && let Some(to) = app.copies_to() && let Some(known) = w.copies.get(&(folder.clone(), to.name())) && app.panel.as_ref().is_some_and(|panel| panel.view == backup_page::View::One(folder.clone())) {
            assert_eq!(copies, known);
        }
    }

    /// Opens it again and has it all looked up once more.
    fn again(&mut self) {
        { let mut w = self.pc.w(); (w.slow, w.refuses, w.trouble) = (0, false, None); w.shut.clear(); }
        for pressed in [false] { self.screen.frame(vec![button(pos2(2.0, 2.0), pressed)]) }
        self.screen.settle();
        if self.screen.app.open { self.screen.app.close() }
        self.screen.app.toast = None;
        (self.screen.app.fresh, self.outside) = (None, false);
        self.screen.app.looked.clear();
        self.screen.app.see_apps();
        self.screen.open(false);
        self.screen.settle();
        self.diary.1.push("open again".into());
        self.rest();
    }
}

fn run(start: u64, long: usize) {
    let mut run = Run::new(start);
    run.screen.open(false);
    for step in 0..long {
        run.step();
        if step % 12 == 11 { run.rest() }
        if step % 40 == 39 { run.again() }
    }
    run.rest();
    run.again();
}

/// Each of these starts on its own, and says which ones fell.
fn all(usual: u64, one: impl Fn(u64) + Sync + std::panic::RefUnwindSafe) {
    STAYS.store(true, Ordering::Relaxed);
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse().ok());
    let (first, many) = (number("MONKEY").unwrap_or(1u64), number("MONKEYS").unwrap_or(usual));
    let (next, fell) = (AtomicU64::new(first), Mutex::new(vec![]));
    std::thread::scope(|all| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().min(4)) {
            all.spawn(|| loop {
                let start = next.fetch_add(1, Ordering::Relaxed);
                if start >= first + many { return }
                if std::panic::catch_unwind(|| one(start)).is_err() { fell.lock().unwrap().push(start) }
            });
        }
    });
    assert!(fell.lock().unwrap().is_empty(), "these fell, try each with MONKEY=<start> MONKEYS=1: {fell:?}");
}

#[test]
fn a_monkey_breaks_nothing() { all(3, |start| run(start, 30)) }

// ---------------------------------------------------------------- files with nonsense in them

/// Any place in it, somewhere deep.
fn spoil(value: &mut serde_json::Value, dice: &mut Dice) {
    use serde_json::{Value, json};
    let deeper = dice.roll(6) > 0;
    match value {
        Value::Array(all) if deeper && !all.is_empty() => {
            let at = dice.roll(all.len());
            if dice.roll(6) == 0 { let twice = all[at].clone(); all.push(twice) } else { spoil(&mut all[at], dice) }
        }
        Value::Object(all) if deeper && !all.is_empty() => {
            let at = dice.roll(all.len());
            let name = all.keys().nth(at).unwrap().clone();
            if dice.roll(10) == 0 { all.remove(&name); } else { spoil(&mut all[&name], dice) }
        }
        // Mostly something of the right kind, as the whole file counts for nothing otherwise.
        Value::Number(_) if dice.roll(6) > 0 => *value = dice.one(&[json!(0), json!(1), json!(255), json!(65535), json!(u32::MAX), json!(i32::MIN), json!(i64::MAX), json!(u64::MAX), json!(u64::MAX - 1), json!(-1)]).clone(),
        Value::String(_) if dice.roll(6) > 0 => *value = dice.one(&[json!(""), json!("x"), json!("é"), json!("?"), json!(ODD[0]), json!(ODD[1]), json!("\u{0}/..\\:*"), json!("..\\.."), json!("C:/"), json!("Files"), json!("c")]).clone(),
        _ => *value = dice.one(&[json!(null), json!(-1), json!(1e300), json!(65535), json!("x"), json!(""), json!([]), json!({}), json!(true), json!([1, 2]), json!(i64::MAX), json!("D")]).clone(),
    }
}

/// Someone wrote in the files, half of one is missing, or it's from another version.
fn nonsense(start: u64) {
    let mut run = Run::new(start);
    let (now, folder) = (run.pc.base.now, run.screen.folder.clone());
    // What's remembered comes from the files then.
    run.pc.days.store(false, Ordering::Relaxed);
    // Everything in it has something to be spoiled.
    let prefs = Prefs {
        anchor: Some((100, 100)), weights: [("Mine/Studio".to_owned(), Weight::Light)].into(), full_at: 10, tell_starts: true, clear_at: 5, unfound: vec![tidy::find::Part::Settings], unpicked: vec![Junk::ALL[1]],
        opened: [("App/Orbiter".to_owned(), (3, now))].into(), copy_to: Some('D'), copy_kit: Some(To::Folder { name: "Google Drive".into(), path: "/My Drive".into() }), remember_days: 1, told: ['C'].into(), seen: Some(["Mine/Studio".to_owned()].into()),
        counted: now, ..Prefs::default()
    };
    let mut kept = run.pc.base.kept().unwrap();
    kept.items[0].trouble = Some(Trouble::Missed(3));
    let sizes: HashMap<Arc<str>, u64> = [("Users/sam/Videos".into(), 90 * GB), ("Users".into(), 200 * GB), ("Old".into(), 5 * GB)].into();
    let days: Vec<tidy::grew::Day> = [40, 8, 2].into_iter().map(|ago| tidy::grew::Day { at: now - ago * 86_400, used: 600 * GB, sizes: sizes.clone() }).collect();
    std::fs::create_dir_all(&folder).unwrap();
    let mut written = vec![];
    for (name, mut value) in [("settings.json", serde_json::to_value(&prefs).unwrap()), ("backup.json", serde_json::to_value(&kept).unwrap()), ("sizes-C.json", serde_json::to_value(&days).unwrap())] {
        let dice = &mut run.dice;
        for _ in 0..dice.roll(4) { spoil(&mut value, dice) }
        let mut bytes = value.to_string().into_bytes();
        match dice.roll(12) {
            0 => bytes.truncate(dice.roll(bytes.len())),
            1 => bytes = vec![0; 4096],
            2 => { let at = dice.roll(bytes.len()); bytes[at] = 0xFF }
            3 => bytes.splice(0..0, [0xEF, 0xBB, 0xBF]).for_each(drop),
            4 => bytes = "[".repeat(100_000).into_bytes(),
            _ => {}
        }
        std::fs::write(folder.join(name), &bytes).unwrap();
        run.diary.1.push(format!("{name}: {}", String::from_utf8_lossy(&bytes).chars().take(6000).collect::<String>()));
        written.push((name, bytes));
    }
    let (tell, events) = mpsc::channel();
    let since = Instant::now();
    run.screen.app = App::with(run.screen.ctx.clone(), run.screen.app.window, folder.clone(), run.pc.clone(), events);
    run.screen.tell = tell;
    run.screen.app.frozen = Some(now);
    run.tell(Event::Due);
    run.screen.open(false);
    for section in [Section::Drives, Section::Clean, Section::Apps, Section::Startup, Section::Backup, Section::Settings] {
        if section == Section::Drives {
            run.screen.window(section);
            for view in [closer_page::View::Grew, closer_page::View::Folders, closer_page::View::Untouched, closer_page::View::Twins, closer_page::View::Map] { run.screen.app.see(view); run.screen.settle() }
        } else {
            run.screen.app.open_window(section, None);
            run.screen.settle();
            if section == Section::Backup {
                // Down the list, one after the other.
                for y in [190.0, 240.0, 290.0] { run.press(pos2(400.0, y)); run.screen.settle(); run.press(pos2(222.0, 58.0)); run.screen.settle() }
            }
        }
        run.diary.1.push(format!("{section:?}"));
        assert!(run.screen.texts.iter().filter(|(_, place)| place.left() > 192.0).count() > 1, "an empty page");
    }
    for _ in 0..6 { run.step() }
    run.rest();
    run.screen.app.keep_prefs();
    run.screen.app.keeping.kept.save(&folder.join("backup.json")).unwrap();
    let _ = closer_page::remember(&folder, 'C', &run.pc.base.look('C', Speed::Normal, &Progress::default()).unwrap(), now + 86_400 * 9, GB);
    assert!(since.elapsed() < Duration::from_secs(60), "it took {:?}", since.elapsed());
    for (name, bytes) in written {
        let fine = match name { "settings.json" => serde_json::from_slice::<Prefs>(&bytes).is_ok(), "backup.json" => serde_json::from_slice::<Kept>(&bytes).is_ok(), _ => serde_json::from_slice::<Vec<tidy::grew::Day>>(&bytes).is_ok() };
        let aside = std::fs::read(folder.join(format!("{name}.broken"))).ok();
        assert!(fine || aside.as_ref() == Some(&bytes), "{name} was written over, and what was in it is gone");
        assert!(serde_json::from_slice::<serde_json::Value>(&std::fs::read(folder.join(name)).unwrap()).is_ok(), "{name} can't be read");
    }
    run.saved();
}

#[test]
fn files_with_nonsense_in_them_never_stop_it() { all(2, nonsense) }

// ---------------------------------------------------------------- a full PC

/// Thousands of everything, with names that are hard on whoever has to draw them, twice as big on a low screen.
#[test]
fn a_very_full_pc_stays_quick() {
    let mut run = Run::new(7);
    let mut screen = Screen::new(2.0);
    {
        let mut w = run.pc.w();
        let app = w.apps[0].clone();
        w.apps = (0..2000).map(|nth| apps::App { name: format!("{} {nth}", ODD[nth % ODD.len()].trim()), maker: ODD[(nth + 3) % ODD.len()].into(), key: format!("app {nth}"), boots: vec![format!("Mine/start {nth}")], ..app.clone() }).collect();
        w.starts = (0..1000).map(|nth| Start { place: Place::Mine, key: format!("start {nth}"), name: format!("{} {nth}", ODD[nth % ODD.len()]), on: nth % 3 > 0, weight: None, picture: None }).collect();
        let files = w.files.get_mut(&'C').unwrap();
        for nth in 0..40_000usize {
            let (odd, more) = (ODD[nth % ODD.len()].replace(['\t', '\n', '/'], " "), ODD[(nth / 7) % ODD.len()].replace(['\t', '\n', '/'], " "));
            files.push((format!("Users/sam/Videos/{odd}/{}/{more} {nth}.{}", nth % 900, ["mkv", "zip", "夜", "a very long ending"][nth % 4]), (nth as u64 % 4000) << 20, 1_600_000_000 + nth as u64 * 977));
        }
    }
    let (tell, events) = mpsc::channel();
    screen.app = App::with(screen.ctx.clone(), screen.app.window, screen.folder.clone(), run.pc.clone(), events);
    (screen.tell, screen.app.frozen, screen.app.room) = (tell, Some(run.pc.base.now), |_| (1366, 728));
    for nth in 0..400 { screen.app.keeping.kept.items.push(Item { name: format!("{} {nth}", ODD[nth % ODD.len()]), folder: format!("item {nth}"), ..run.pc.base.kept().unwrap().items[0].clone() }) }
    screen.open(false);
    run.screen = screen;
    let look = |run: &mut Run, what: String, most: u64| {
        run.screen.settle();
        // The quickest of many, as something else may be using the PC as well.
        let each = (0..30).map(|scroll| {
            if let Some(panel) = &mut run.screen.app.panel { panel.scroll = scroll as f32 * 40.0 }
            let since = Instant::now();
            run.screen.frame(vec![E::PointerMoved(pos2(500.0, 200.0 + scroll as f32 * 5.0))]);
            since.elapsed()
        }).min().unwrap();
        // Far more than it takes, for machines that are slow and busy. The faults this found took 800 and more.
        assert!(each < Duration::from_millis(most), "{what} takes {each:?} to draw");
        // However long a name is, it ends before the edge.
        let size = run.screen.size();
        let over: Vec<_> = run.screen.texts.iter().filter(|(_, place)| place.left() < 0.0 || place.right() > size.x).collect();
        assert!(over.is_empty(), "{what} goes over the edge: {over:?}");
    };
    look(&mut run, "The popup".into(), 300);
    run.screen.app.close();
    run.tell(Event::Keys);
    run.shown();
    run.screen.frame(vec![E::Text("a".into())]);
    look(&mut run, "Find".into(), 300);
    assert!(run.screen.app.page == Page::Find && run.screen.has("a"), "{:?}", run.screen.words());
    for section in [Section::Clean, Section::Apps, Section::Startup, Section::Backup, Section::Settings, Section::Drives] {
        run.screen.app.open_window(section, None);
        look(&mut run, format!("{section:?}"), 300);
    }
    for view in [closer_page::View::Folders, closer_page::View::Kinds, closer_page::View::Biggest, closer_page::View::Twins, closer_page::View::Untouched, closer_page::View::Grew] {
        run.screen.app.see(view);
        look(&mut run, format!("{view:?}"), 300);
    }
    // Hundreds of folders, all of them open, and one that's looked into.
    run.screen.app.see(closer_page::View::Folders);
    let all = &run.screen.app.looks[&'C'].drive;
    let videos = all.find(&["Users", "sam", "Videos"].map(String::from)).unwrap();
    let folders: Vec<PathBuf> = (0..all.folders.len().min(500)).map(|at| all.path(at)).collect();
    run.screen.app.closer.inside.open_all(folders.into_iter());
    look(&mut run, "Everything open".into(), 300);
    for root in [tidy::nest::Root::Folder(videos), tidy::nest::Root::Kind(kinds::Kind::Videos)] {
        run.screen.app.go_in(root, None);
        look(&mut run, format!("Inside {root:?}"), 300);
    }
}

/// Adding up everything on a drive takes minutes.
#[test]
fn a_whole_drive_is_refused_at_once() {
    let mut run = Run::new(1);
    run.pc.w().picks = std::env::current_dir().unwrap().ancestors().last().map(Path::to_owned);
    run.screen.window(Section::Backup);
    run.screen.press("Add");
    run.screen.settle();
    let since = Instant::now();
    run.screen.press("Another folder");
    while !run.screen.has("A whole drive is too much") {
        assert!(since.elapsed() < Duration::from_secs(30), "nothing's said: {:?}", run.screen.words());
        run.screen.wait(0.05);
        std::thread::sleep(Duration::from_millis(20));
    }
}
