//! The popup and the window: what they know, and what happens when something is pressed. How it looks is in the files below.

use eframe::egui::{self, Color32, Id, Key, Painter, PointerButton, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2, pos2, vec2};
use popup::{
    look::{self, BLUE, QUIET, ROOM, TEXT, WIDTH, bold, medium, white},
    motion, notice, paint,
    platform::{self, Event, Window},
    sound::Sound,
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
use tidy::{
    NAME, disk,
    icons::Icon,
    kinds,
    machine::{self, Heap, Junk, Machine, Space},
    prefs::{First, Prefs, Speed},
    scan::{Drive, Progress},
    startup::{Start, Weight},
    steam::{self, Game},
};

mod apps_page;
mod backup_page;
mod clean_page;
mod closer_page;
mod find_page;
mod map_art;
mod panes;
#[cfg(test)]
mod monkey_tests;
mod parts;
#[cfg(test)]
mod pictures;
mod popup_page;
mod settings;
#[cfg(test)]
mod tests;
mod window;

use parts::*;
use settings::Viewed;

const MARGIN: f32 = 8.0;
pub const WINDOW: Vec2 = vec2(860.0, 580.0);
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// What each version brought. The newest is on the About page.
const CHANGELOG: &str = include_str!("../CHANGELOG.md");
/// After signing in, when what started along has had time to finish starting. In milliseconds.
const STARTED: u32 = 90_000;
/// How often it looks out for what it was asked to tell. In milliseconds.
const HOUR: u32 = 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Main,
    Menu,
    Find,
    /// What would be cleared, and whether that's right.
    Ask,
    /// What the new version brings.
    News,
}

/// What other threads found out.
enum News {
    Heaps(Vec<Heap>),
    Starts(Vec<Start>),
    /// Also which look it was, as another one may have begun since.
    Looked(char, Arc<Progress>, Option<Box<Look>>),
    Cleared(Result<u64, String>),
    Removed(PathBuf, Taken, Result<(), String>),
    Weighed(HashMap<String, Weight>),
    Checked(settings::Found),
    /// The apps and settings that can be found, and when each game was last played. Also whether it was stopped.
    Things(Arc<std::sync::atomic::AtomicBool>, (Vec<tidy::find::Thing>, HashMap<u32, u64>)),
    /// The names of the files that can be found.
    Files(Arc<std::sync::atomic::AtomicBool>, Box<tidy::find::Files>),
    /// The same names, for while nobody looks for any.
    Packed(Arc<tidy::find::Files>, tidy::find::Packed),
    PackedHeaps(Arc<Vec<Heap>>, Option<tidy::clean::Packed>),
    Face(String, Option<u32>, Option<image::RgbaImage>),
    Opened(String, Result<(), String>),
    Offers(Vec<tidy::backup::Offer>),
    /// A folder that someone picked, and its size.
    Picked(Option<(PathBuf, u64)>),
    Copying(String),
    /// Also to which drive.
    Copied(String, tidy::backup::To, Result<tidy::backup::Done, tidy::backup::Trouble>),
    CopiedAll(bool),
    Copies(String, Vec<tidy::backup::Copy>),
    WentBack(Result<(), String>),
    /// Files that are the same. None if it was stopped.
    Twins(char, Option<Vec<(u64, Vec<PathBuf>)>>, Arc<Progress>),
    /// What was moved to the Recycle Bin, how big each was, and what came of it.
    Gone(char, Vec<(PathBuf, u64, Result<(), String>)>),
    Listed(PathBuf, Vec<tidy::listing::Entry>),
    Apps(Vec<tidy::apps::App>),
    /// What one of them takes up.
    Whole(String, Vec<tidy::apps::Left>),
    /// What came of uninstalling one.
    Ended(tidy::apps::App, tidy::apps::Ended),
    ClearedLeft(Vec<(tidy::apps::Kind, u64, Result<(), String>)>),
    Remembered,
}

/// What went to the Recycle Bin.
#[derive(Clone, Hash)]
struct Taken {
    letter: char,
    at: usize,
    /// None for the folder as a whole.
    file: Option<String>,
}

/// Of how many games there's a picture. Anything smaller would hardly be seen.
const COVERS: usize = 32;

struct Played {
    /// Its folder on the drive.
    at: usize,
    game: Option<Game>,
    name: String,
    art: Option<Arc<Packed>>,
    /// Only while the window is open.
    texture: Option<Face>,
}

/// What's on a drive.
struct Look {
    /// How big its folders were on other days.
    days: Vec<tidy::grew::Day>,
    drive: Drive,
    games: Vec<Played>,
}

impl Look {
    fn named(&self) -> Vec<(usize, String)> { self.games.iter().map(|game| (game.at, game.name.clone())).collect() }
}

struct Toast {
    words: String,
    bad: bool,
    since: Instant,
}

impl Toast {
    fn long(&self) -> f32 { if self.bad { 5.0 } else { 2.2 } }
}

pub struct App {
    ctx: egui::Context,
    window: Window,
    folder: PathBuf,
    machine: Arc<dyn Machine>,
    events: mpsc::Receiver<Event>,
    tell: mpsc::Sender<News>,
    news: mpsc::Receiver<News>,
    prefs: Prefs,

    spaces: Vec<Space>,
    heaps: Arc<Vec<Heap>>,
    starts: Vec<Start>,
    /// Whether these have been found out at least once.
    known: (bool, bool),
    /// How many answers are still on their way.
    asked: usize,
    fresh: Option<Instant>,
    picked: HashSet<Junk>,
    sweep: clean_page::Sweep,
    clearing: bool,
    looks: HashMap<char, Look>,
    looking: Option<(char, Arc<Progress>)>,
    /// The drive that's gone through while nobody waits for it, so that it's there when someone wants to see it.
    /// The last says whether it goes as fast as for someone who's waiting.
    readying: Option<(char, Arc<Progress>, bool)>,
    /// When each drive was last gone through, and how much was used then.
    looked: HashMap<char, (Instant, u64)>,
    /// Newer looks at a drive, for as long as someone's in the middle of the older one.
    newer: HashMap<char, Box<Look>>,
    faces: HashMap<String, TextureHandle>,
    /// The same for what's found and kept safe. None for those without one, or while it's looked for.
    logos: HashMap<String, Option<Face>>,
    finder: find_page::Finder,
    keeping: backup_page::Keeping,
    closer: closer_page::Closer,
    installed: apps_page::Installed,
    /// How many things are being done on the side.
    busy: Arc<std::sync::atomic::AtomicUsize>,
    /// Whether the icon was pressed somewhere else than what's written down.
    elsewhere: bool,

    page: Page,
    /// The page that was drawn last, to see it turn.
    drawn: Page,
    /// How long ago the window turned to its page, in seconds. None once everything on it is in place.
    entering: Option<f32>,
    panel: Option<window::Panel>,
    toast: Option<Toast>,
    along: bool,
    /// Whether what started along is still to be measured.
    to_weigh: bool,

    unseen: bool,
    hushed: bool,
    open: bool,
    opened: Instant,
    had_focus: bool,
    size: Vec2,
    /// How much smaller everything is than it should be, as the window wouldn't fit otherwise. Usually 1.
    fitted: f32,
    /// Tests have a screen of their own.
    room: fn(Window) -> (i32, i32),
    /// When files that another program had open were last asked for.
    tried: Option<Instant>,
    updates: renew::Updates,
    /// For tests and pictures: the time it is.
    frozen: Option<u64>,
    #[cfg(test)]
    heard: std::cell::RefCell<Vec<Sound>>,
}

/// The blocks on their own, for the bar.
fn tray_picture() -> platform::Picture {
    let size = platform::icon_size();
    let dots = (0..size * size).flat_map(|i| {
        let mut sum = [0u32; 4];
        for part in 0..64 {
            let at = |whole: usize, part: usize| (whole as f32 + (part as f32 + 0.5) / 8.0) / size as f32 * 44.0 + 10.0;
            let (x, y) = (at(i % size, part % 8), at(i / size, part / 8));
            let hit = BLOCKS.iter().find(|([left, top, wide, high], _)| {
                const ROUND: f32 = 3.6;
                let far = |at: f32, from: f32, long: f32| (from + ROUND - at).max(at - (from + long - ROUND)).max(0.0);
                far(x, *left, *wide).hypot(far(y, *top, *high)) <= ROUND
            });
            if let Some((_, colour)) = hit {
                (0..3).for_each(|c| sum[c] += u32::from(colour[c]));
                sum[3] += 1;
            }
        }
        let whole = |c: usize| (sum[c] / sum[3].max(1)) as u8;
        [whole(0), whole(1), whole(2), (sum[3] * 255 / 64) as u8]
    });
    platform::Picture { size, dots: dots.collect() }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, quietly: bool) -> Self {
        look::style(&cc.egui_ctx);
        let window = Window::of(cc);
        let (tell, events) = mpsc::channel();
        let mut app = Self::with(cc.egui_ctx.clone(), window, std::env::var_os("TIDY_DIR").map_or_else(platform::data_folder, PathBuf::from), machine::find(), events);
        app.room = |window| window.room().unwrap_or((i32::MAX, i32::MAX));
        // One that only looks, or that's made up, replaces nothing.
        if !app.machine.pretends() {
            app.updates = notice::begin(&cc.egui_ctx, NAME, VERSION, &["settings.json", "backup.json"]);
        }
        platform::set_anchor(app.prefs.anchor);
        platform::set_icon(tray_picture(), NAME.into());
        let waker = cc.egui_ctx.clone();
        platform::start_shell(window, move |event| {
            let _ = tell.send(event);
            waker.request_repaint();
        });
        platform::listen_for(app.prefs.keys.codes());
        if quietly {
            app.hushed = true;
            window.hide_once_drawn();
            app.to_weigh = true;
            platform::wake_in(STARTED);
        } else {
            app.machine.is_up();
            app.see_along();
            app.watch();
            motion::settle(app.prefs.still);
            (app.unseen, app.open) = (false, true);
            app.refresh(true);
            app.get_ready();
            app.asks_again();
            motion::begin(&cc.egui_ctx, opening());
            // Windows may have given the focus to nobody.
            platform::watch();
        }
        app
    }

    fn with(ctx: egui::Context, window: Window, folder: PathBuf, machine: Arc<dyn Machine>, events: mpsc::Receiver<Event>) -> Self {
        let (tell, news) = mpsc::channel();
        let prefs = Prefs::load(&folder.join("settings.json"));
        let kept = tidy::backup::Kept::load(&folder.join("backup.json")).or_else(|| machine.kept()).unwrap_or_default();
        Self {
            updates: notice::asleep(NAME, VERSION, &folder),
            ctx,
            window,
            picked: Junk::ALL.into_iter().filter(|junk| prefs.picks(*junk)).collect(),
            prefs,
            folder,
            machine,
            events,
            tell,
            news,
            spaces: Vec::new(),
            heaps: Default::default(),
            starts: Vec::new(),
            known: (false, false),
            asked: 0,
            fresh: None,
            sweep: Default::default(),
            clearing: false,
            looks: HashMap::new(),
            looking: None,
            readying: None,
            looked: HashMap::new(),
            newer: HashMap::new(),
            faces: HashMap::new(),
            logos: HashMap::new(),
            finder: Default::default(),
            keeping: backup_page::Keeping { kept, ..Default::default() },
            closer: Default::default(),
            installed: Default::default(),
            busy: Default::default(),
            elsewhere: false,
            page: Page::Main,
            drawn: Page::Main,
            entering: None,
            panel: None,
            toast: None,
            along: false,
            to_weigh: false,
            unseen: true,
            hushed: false,
            open: false,
            opened: Instant::now(),
            had_focus: false,
            size: Vec2::ZERO,
            fitted: 1.0,
            room: |_| (i32::MAX, i32::MAX),
            tried: None,
            frozen: None,
            #[cfg(test)]
            heard: Default::default(),
        }
    }

    fn now(&self) -> u64 {
        self.frozen.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs())
    }

    // ------------------------------------------------------------ finding out

    /// Does something on the side and sends back what came of it.
    fn aside(&self, work: impl FnOnce(&dyn Machine) -> News + Send + 'static) {
        let (machine, tell, ctx, busy) = (self.machine.clone(), self.tell.clone(), self.ctx.clone(), self.busy.clone());
        busy.fetch_add(1, Ordering::Relaxed);
        std::thread::spawn(move || {
            let _ = tell.send(work(&*machine));
            busy.fetch_sub(1, Ordering::Relaxed);
            ctx.request_repaint();
        });
    }

    /// Which drives there are now, and where copies can go.
    fn see_drives(&mut self) {
        let before = std::mem::replace(&mut self.spaces, self.machine.drives(self.prefs.usb));
        // A stick that isn't the same any more may be another one, and what's known is about the one before.
        for gone in before.iter().filter(|space| space.loose && !self.spaces.contains(space)) {
            self.looks.remove(&gone.letter);
            self.newer.remove(&gone.letter);
            self.closer.twins.remove(&gone.letter);
        }
        self.doubt();
        self.see_kit();
    }

    /// Brings the numbers of the popup up to date, unless that was done just now.
    fn refresh(&mut self, sure: bool) {
        self.see_drives();
        if self.asked > 0 && sure {
            // What's on its way may be from before whatever changed. It's asked again once it's here.
            self.fresh = None;
        }
        if self.asked > 0 || !sure && self.fresh.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        (self.asked, self.fresh) = (2, Some(Instant::now()));
        let rules = self.prefs.rules();
        self.aside(move |machine| News::Heaps(machine.heaps(rules)));
        let weights = self.prefs.weights.clone();
        self.aside(move |machine| News::Starts(machine.starts(&weights)));
    }

    /// If the rules changed while the answers were on their way.
    fn ask_again(&mut self) {
        if self.asked == 0 && self.fresh.is_none() {
            self.refresh(true);
        }
    }

    /// Goes through a whole drive for someone who's waiting for it, unless that's being done.
    fn look_at(&mut self, letter: char) {
        if self.looking.as_ref().is_some_and(|(which, _)| *which == letter) {
            return;
        }
        self.stop_looking();
        if !self.looks.contains_key(&letter) && self.readying.as_ref().is_some_and(|(which, _, fast)| *which == letter && *fast) {
            // It's on its way already.
            self.looking = self.readying.take().map(|(letter, progress, _)| (letter, progress));
            return;
        }
        self.stop_readying();
        self.looks.remove(&letter);
        self.newer.remove(&letter);
        let progress = self.begin_look(letter, self.prefs.speed);
        self.looking = Some((letter, progress));
    }

    /// Goes through the drives that nobody has seen yet, or that may have changed, one after the other. This is only asked when Tidy opens
    /// or something was done, and once after signing in: in between nothing runs.
    fn get_ready(&mut self) {
        const OLD: Duration = Duration::from_secs(600);
        const JUST_NOW: Duration = Duration::from_secs(60);
        const MUCH: u64 = 256 << 20;
        if !self.prefs.keep_maps || self.looking.is_some() || self.readying.is_some() {
            return;
        }
        let is_due = |space: &&Space| match self.looked.get(&space.letter) {
            // A stick may be another one each time.
            _ if space.loose => false,
            None => true,
            Some((at, used)) => at.elapsed() > OLD || at.elapsed() > JUST_NOW && used.abs_diff(space.used()) > MUCH,
        };
        let Some(letter) = self.spaces.iter().find(is_due).map(|space| space.letter) else { return };
        // With something to show already, or nobody there, it takes its time.
        let fast = self.open && !self.looks.contains_key(&letter);
        let progress = self.begin_look(letter, if fast { self.prefs.speed } else { Speed::Gentle });
        self.readying = Some((letter, progress, fast));
    }

    fn begin_look(&mut self, letter: char, speed: Speed) -> Arc<Progress> {
        let progress = Arc::new(Progress::default());
        let looked = progress.clone();
        let (folder, now) = (self.folder.clone(), self.now());
        let (used, loose) = self.spaces.iter().find(|space| space.letter == letter).map_or((0, true), |space| (space.used(), space.loose));
        self.looked.insert(letter, (Instant::now(), used));
        // Pictures that are there already needn't be read again.
        let read: HashMap<u32, Arc<Packed>> = self.looks.get(&letter).into_iter().flat_map(|look| &look.games).filter_map(|game| Some((game.game.as_ref()?.app, game.art.clone()?))).collect();
        self.aside(move |machine| {
            let found = machine.look(letter, speed, &progress);
            if found.is_none() && !progress.stop.load(Ordering::Relaxed) {
                // It went. There's nothing to see then, and nothing to remember.
                return News::Looked(letter, progress, Some(Box::new(Look { days: vec![], drive: Drive::of(&[]), games: vec![] })));
            }
            let look = found.map(|drive| {
                // A stick may be another one each time.
                let days = if loose { vec![] } else { machine.days(&drive, used).unwrap_or_else(|| closer_page::remember(&folder, letter, &drive, now, used)) };
                let known = machine.games();
                let mut left = COVERS;
                let games = drive.games().into_iter().map(|at| {
                    let folder = drive.path(at);
                    let game = known.iter().find(|game| steam::same(&game.folder, &folder)).cloned();
                    let name = game.as_ref().map_or_else(|| drive.folders[at].name.clone(), |game| game.name.clone());
                    // The biggest get a tile of their own, and more of them are inside.
                    let art = game.as_ref().filter(|_| left > 0).and_then(|game| read.get(&game.app).cloned().or_else(|| {
                        // The smaller ones never get a big tile.
                        let art = fitting(machine.art(game.app)?, if left + 9 > COVERS { 1000 } else { 620 });
                        Packed::of(&art, Some(game.app)).map(Arc::new)
                    }));
                    if art.is_some() { left -= 1 }
                    Played { at, game, name, art, texture: None }
                }).collect();
                Box::new(Look { games, drive, days })
            });
            News::Looked(letter, progress, look)
        });
        looked
    }

    /// Shows a newer look at a drive that's shown already, once that takes nothing away from under someone's hand.
    fn turn_to_newer(&mut self) {
        if self.newer.is_empty() { return }
        let held = self.ctx.input(|i| i.pointer.any_down());
        let here = self.panel.as_ref().filter(|panel| panel.section == window::Section::Drives).map(|panel| (panel.letter, panel.is_calm()));
        let ready: Vec<char> = self.newer.keys().copied().filter(|letter| here.is_none_or(|(shown, calm)| shown != *letter || calm && !held)).collect();
        for letter in ready {
            if let Some(look) = self.newer.remove(&letter) { self.take_look(letter, look) }
        }
    }

    fn take_look(&mut self, letter: char, mut look: Box<Look>) {
        let mut known: HashMap<u32, Face> = self.looks.remove(&letter).into_iter().flat_map(|look| look.games).filter_map(|game| Some((game.game?.app, game.texture?))).collect();
        for game in &mut look.games {
            game.texture = game.game.as_ref().and_then(|game| known.remove(&game.app));
        }
        self.looks.insert(letter, *look);
        self.add_up(letter);
        self.size_apps();
        self.machine.rest();
    }

    /// Gets the pictures of the games on this drive ready to be seen, unless they are.
    fn dress(&mut self, letter: char) {
        let Some(look) = self.looks.get_mut(&letter) else { return };
        let (mut bare, art): (Vec<_>, Vec<_>) = look.games.iter_mut().filter(|game| game.texture.is_none()).filter_map(|game| Some((&mut game.texture, game.art.clone()?))).unzip();
        if bare.is_empty() { return }
        let art: Vec<&Packed> = art.iter().map(|art| &**art).collect();
        for (texture, face) in bare.iter_mut().zip(Packed::show(&self.ctx, &art)) { **texture = face }
    }

    /// What went may have been on any of them.
    fn look_everywhere_later(&mut self) {
        self.looked.clear();
        self.stop_readying();
        self.newer.clear();
        self.get_ready();
    }

    /// Something in it went, so what's being found out about it now may be from before that.
    fn look_later(&mut self, letter: char) {
        self.newer.remove(&letter);
        self.looked.remove(&letter);
        if self.readying.as_ref().is_some_and(|(which, ..)| *which == letter) {
            self.stop_readying();
        }
        self.get_ready();
    }

    /// Counted from its end: a big slow drive can take longer than after how long it's looked at again, and that would never stop.
    fn has_looked(&mut self, letter: char) {
        if let Some((at, _)) = self.looked.get_mut(&letter) { *at = Instant::now() }
    }

    fn stop_readying(&mut self) {
        if let Some((letter, progress, _)) = self.readying.take() {
            progress.stop.store(true, Ordering::Relaxed);
            self.looked.remove(&letter);
        }
    }

    fn stop_looking(&mut self) {
        if let Some((letter, progress)) = self.looking.take() {
            progress.stop.store(true, Ordering::Relaxed);
            self.looked.remove(&letter);
        }
    }

    fn take_news(&mut self) {
        while let Ok(news) = self.news.try_recv() {
            match news {
                News::Heaps(heaps) => {
                    self.asked = self.asked.saturating_sub(1);
                    // Without this it's asked again anyway, as these are for other rules or from before something went.
                    if self.fresh.is_some() {
                        self.take_heaps(heaps);
                        self.known.0 = true;
                    }
                    self.ask_again();
                }
                News::Starts(starts) => {
                    self.asked = self.asked.saturating_sub(1);
                    // The same here: one of them may have been switched since.
                    if self.fresh.is_some() {
                        (self.starts, self.known.1) = (starts, true);
                        self.faces.clear();
                        self.sort_starts();
                    }
                    self.ask_again();
                }
                News::Looked(letter, progress, Some(look)) if self.looking.as_ref().is_some_and(|(_, now)| Arc::ptr_eq(now, &progress)) => {
                    self.take_look(letter, look);
                    self.looking = None;
                    self.has_looked(letter);
                    // Someone may have gone on to another page or drive meanwhile.
                    if let Some(panel) = self.panel.as_mut().filter(|panel| panel.section == window::Section::Drives && panel.letter == letter) {
                        panel.start_over(&self.ctx);
                    }
                    self.get_ready();
                }
                News::Looked(letter, progress, Some(look)) if self.readying.as_ref().is_some_and(|(_, now, _)| Arc::ptr_eq(now, &progress)) => {
                    self.readying = None;
                    self.has_looked(letter);
                    // One that went, or that couldn't be read just then, takes nothing away.
                    if !look.drive.root.as_os_str().is_empty() {
                        self.newer.insert(letter, look);
                    }
                    self.get_ready();
                }
                // Stopped, and by now something else may be going on.
                News::Looked(..) => {}
                News::Cleared(end) => {
                    self.clearing = false;
                    match end {
                        Ok(0) => self.say("Everything’s still in use"),
                        Ok(size) => {
                            self.say(format!("Cleared {}", kinds::size(size)));
                            // Someone's own things were only picked for this once.
                            self.picked.retain(|junk| junk.safe());
                            self.sweep.also.clear();
                            self.weigh_up();
                            self.sound(Sound::Done);
                            if self.open {
                                motion::begin(&self.ctx, cleared());
                            }
                        }
                        Err(why) => self.say_bad(why),
                    }
                    self.refresh(true);
                    self.look_everywhere_later();
                }
                News::Removed(path, taken, Ok(())) => {
                    // The drive may have been gone through again since, and then that place is another folder's.
                    let same = |look: &mut Look| taken.at < look.drive.folders.len() && taken.file.iter().fold(look.drive.path(taken.at), |at, file| at.join(file)) == path;
                    if self.looks.get_mut(&taken.letter).is_some_and(|look| !same(look)) {
                        self.looks.remove(&taken.letter);
                    }
                    if let Some(look) = self.looks.get_mut(&taken.letter) {
                        look.drive.take(taken.at, taken.file.as_deref());
                        look.games.retain(|game| look.drive.folders[game.at].total() > 0);
                    }
                    self.closer.gone(taken.letter, &path);
                    self.add_up(taken.letter);
                    if let Some(panel) = self.panel.as_mut().filter(|panel| panel.section == window::Section::Drives) {
                        (panel.selected, panel.sure) = (None, false);
                    }
                    self.say("In the Recycle Bin");
                    self.sound(Sound::Done);
                    self.refresh(true);
                    self.look_later(taken.letter);
                }
                News::Removed(_, _, Err(why)) => self.say_bad(why),
                News::Weighed(weights) => {
                    self.prefs.weights.extend(weights);
                    self.keep_prefs();
                    self.fresh = None;
                }
                News::Things(stop, found) => self.found_things(&stop, found),
                News::Files(stop, files) => self.found_files(&stop, *files),
                News::Packed(files, packed) => self.packed_files(files, packed),
                News::PackedHeaps(heaps, packed) => self.packed_heaps(heaps, packed),
                News::Face(id, app, face) => {
                    let texture = face.map(|face| Face::new(&self.ctx, &face, app));
                    self.logos.insert(id, texture);
                }
                News::Opened(id, end) => self.opened_hit(id, end),
                News::Offers(offers) => self.offered(offers),
                News::Picked(picked) => self.picked_folder(picked),
                News::Copying(name) => {
                    if let Some(copying) = &mut self.keeping.copying {
                        copying.0 = name;
                    }
                }
                // What went to a drive that isn't the one any more says nothing about this one.
                News::Copied(folder, to, end) => {
                    if self.copies_to() == Some(to) {
                        self.copied(&folder, end);
                    }
                }
                News::CopiedAll(sure) => self.copied_all(sure),
                News::Copies(folder, copies) => self.seen_copies(folder, copies),
                News::WentBack(end) => self.went_back(end),
                News::Twins(letter, found, progress) => self.found_twins(letter, found, &progress),
                News::Gone(letter, ends) => self.went(letter, ends),
                News::Listed(path, list) => self.listed(path, list),
                News::Apps(apps) => self.seen_apps(apps),
                News::Whole(id, whole) => { self.installed.wholes.insert(id, whole); }
                News::Ended(app, end) => self.app_ended(app, end),
                News::ClearedLeft(ends) => self.cleared_left(ends),
                News::Remembered => {}
                News::Checked(found) => {
                    for (title, words) in self.judge(found) {
                        platform::notify(tray_picture(), title, words);
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------ what comes in from outside

    /// Whether the card that asks about new versions is there this time.
    fn asks_again(&self) {
        notice::opened(&self.ctx, &self.updates, (!cfg!(test)).then(platform::room));
    }

    /// How much higher the window is for it.
    fn extra(&self) -> f32 {
        if self.page == Page::Main { notice::extra(&self.ctx, self.whole().y - 2.0 * ROOM) } else { 0.0 }
    }

    fn take_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Opened { .. } | Event::Keys => {
                    self.machine.is_up();
                    motion::settle(self.prefs.still);
                    self.page = if event == (Event::Opened { menu: true }) { Page::Menu } else { Page::Main };
                    // The window may be open. It makes room for this.
                    if self.panel.take().is_some() {
                        self.put_away();
                    }
                    if event == Event::Keys {
                        self.size = Vec2::ZERO;
                        self.begin_find();
                    }
                    // If it closed with a button held down, nobody heard it being let go.
                    self.ctx.input_mut(|i| i.pointer = Default::default());
                    (self.hushed, self.unseen, self.open, self.toast) = (false, true, true, None);
                    (self.opened, self.had_focus) = (Instant::now(), false);
                    self.see_along();
                    self.asks_again();
                    self.refresh(false);
                    self.get_ready();
                    // Written down once it closes: saving takes a moment, and the popup would come that much later.
                    let here = platform::anchor();
                    self.elsewhere |= self.prefs.anchor != here;
                    self.prefs.anchor = here;
                }
                Event::Shown => {
                    self.unseen = false;
                    self.drawn = self.page;
                    motion::begin(&self.ctx, opening());
                    self.sound(Sound::Open);
                }
                Event::Beside if self.panel.is_some() => {}
                Event::Beside => self.close(),
                Event::Closed => {
                    self.put_away();
                    if self.elsewhere { self.keep_prefs() }
                }
                Event::Due => {
                    self.machine.is_up();
                    // It's awake now anyway, so a lost icon never stays away for long.
                    platform::check_icon();
                    // Before anything else begins, as it waits for a moment when nothing else is going on.
                    self.remember_if_due();
                    let first = std::mem::take(&mut self.to_weigh);
                    if first {
                        self.aside(|machine| News::Weighed(machine.weigh()));
                    }
                    self.check();
                    self.copy_if_due();
                    if self.prefs.keys != tidy::prefs::Keys::None {
                        // So that everything's there at the first press.
                        self.gather();
                    }
                    if first {
                        self.see_drives();
                        self.get_ready();
                    }
                    self.watch();
                }
                Event::Middle | Event::Locked => {}
            }
        }
        self.take_news();
        self.turn_to_newer();
    }

    /// Settings and choices that couldn't be opened, as another program had them, are tried again until they can be.
    fn read_late(&mut self) {
        let (prefs, kept) = (self.folder.join("settings.json"), self.folder.join("backup.json"));
        let (no_prefs, no_kept) = (disk::is_shut(&prefs), disk::is_shut(&kept));
        if !no_prefs && !no_kept {
            return;
        }
        const AGAIN: Duration = Duration::from_secs(3);
        if self.tried.is_none_or(|at| at.elapsed() > AGAIN) {
            self.tried = Some(Instant::now());
            // Reading one waits a second for it, and that would hold up everything that's seen.
            let opens = |path: &Path| !matches!(std::fs::File::open(path), Err(why) if why.kind() != std::io::ErrorKind::NotFound);
            if no_prefs && opens(&prefs) {
                let found = Prefs::load(&prefs);
                if !disk::is_shut(&prefs) {
                    self.prefs = found;
                    self.picked = Junk::ALL.into_iter().filter(|junk| self.prefs.picks(*junk)).collect();
                    self.weigh_up();
                    motion::settle(self.prefs.still);
                    platform::set_anchor(self.prefs.anchor);
                    platform::listen_for(self.prefs.keys.codes());
                    self.refresh(true);
                    self.watch();
                }
            }
            if no_kept && opens(&kept) {
                let found = tidy::backup::Kept::load(&kept);
                if !disk::is_shut(&kept) {
                    self.keeping.kept = found.unwrap_or_default();
                    self.watch();
                }
            }
        }
        self.ctx.request_repaint_after(AGAIN);
    }

    fn keep_prefs(&mut self) {
        // A new version that's starting has the files to itself.
        if platform::is_aside() {
            return;
        }
        self.elsewhere = false;
        if let Err(why) = self.prefs.save(&self.folder.join("settings.json")) {
            self.say_bad(format!("Not saved. {why}"));
        }
    }

    fn say(&mut self, words: impl Into<String>) {
        self.toast = Some(Toast { words: words.into(), bad: false, since: Instant::now() });
    }

    fn sound(&self, sound: Sound) {
        if self.prefs.sounds > 0 {
            sound.play(self.prefs.sounds.min(100));
            #[cfg(test)]
            self.heard.borrow_mut().push(sound);
        }
    }

    fn say_bad(&mut self, words: impl Into<String>) {
        self.sound(Sound::No);
        self.toast = Some(Toast { words: words.into(), bad: true, since: Instant::now() });
    }

    // ------------------------------------------------------------ clearing

    /// How much of it is old enough to go by itself.
    fn heap(&self, junk: Junk) -> u64 {
        self.heaps.iter().find(|heap| heap.junk == junk).map_or(0, |heap| heap.size)
    }

    /// Whether any of it goes.
    fn is_picked(&self, junk: Junk) -> bool {
        self.share(junk).going > 0
    }

    fn picked_size(&self) -> u64 {
        Junk::ALL.into_iter().map(|junk| self.share(junk).going).sum()
    }

    /// Only after the button was held. The Recycle Bin is emptied before anything's moved there, so that stays there. What just goes, goes
    /// at the same time.
    fn clear(&mut self) {
        let heaps = self.going();
        if self.clearing || heaps.is_empty() {
            return;
        }
        self.clearing = true;
        self.aside(move |machine| {
            let (safe, own): (Vec<_>, Vec<_>) = heaps.iter().partition(|heap| heap.junk.safe());
            let mut ends: Vec<_> = std::thread::scope(|scope| {
                let going: Vec<_> = safe.into_iter().map(|heap| scope.spawn(move || machine.clear(heap))).collect();
                going.into_iter().map(|one| one.join().unwrap_or_else(|_| Err("That didn’t work".into()))).collect()
            });
            ends.extend(own.into_iter().map(|heap| machine.clear(heap)));
            let sum = ends.iter().flatten().sum();
            News::Cleared(if sum == 0 { ends.into_iter().collect::<Result<Vec<_>, _>>().map(|_| 0) } else { Ok(sum) })
        });
    }

    // ------------------------------------------------------------ a frame

    /// Whether a new version can take over: not while it's copying, clearing or looking through a drive.
    fn is_free(&self) -> bool {
        !self.clearing && self.keeping.copying.is_none() && self.busy.load(Ordering::Relaxed) == 0
    }

    /// The bar and Alt + F4 can ask any window to close. That's for the window: Tidy goes on.
    fn asked_to_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close();
        }
    }

    /// On a low screen everything in the window is drawn smaller, or its lower part would be out of reach. False if this frame is still
    /// the size it was.
    fn fit(&mut self, ctx: &egui::Context) -> bool {
        let dots = WINDOW * ctx.pixels_per_point() / self.fitted;
        let fitted = if self.panel.is_some() { let (wide, high) = (self.room)(self.window); (wide as f32 / dots.x).min(high as f32 / dots.y).min(1.0) } else { 1.0 };
        if fitted <= 0.0 || (fitted - self.fitted).abs() < 0.001 {
            return true;
        }
        ctx.set_zoom_factor(ctx.zoom_factor() / self.fitted * fitted);
        self.fitted = fitted;
        false
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        notice::drawn(&ctx);
        let fits = self.fit(&ctx);
        if self.panel.is_some() {
            self.draw_window(ui);
            if self.panel.is_some() && fits {
                let size = (WINDOW * ctx.pixels_per_point()).round();
                self.window.centre((size.x as i32, size.y as i32));
            }
            return;
        }
        let whole = self.whole();
        let extra = self.extra();
        let all = Rect::from_min_size(Pos2::ZERO, whole + vec2(0.0, extra)).shrink(ROOM);
        let sheet = notice::beside(&ctx, all, extra);
        let asks = notice::card_at(&ctx, all);
        let (focused, escape, beside) = ctx.input(|i| {
            let beside = i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !sheet.contains(at) && !(self.page == Page::Main && notice::on_badge(&self.updates, sheet, at)) && !asks.is_some_and(|card| card.contains(at)));
            (i.viewport().focused == Some(true), i.key_pressed(Key::Escape), beside)
        });
        let left = !focused && self.had_focus && self.opened.elapsed() > Duration::from_millis(250);
        if focused && !self.had_focus {
            self.had_focus = true;
            platform::has_focus();
        }
        let back = escape && (matches!(self.page, Page::Ask | Page::News) || self.page == Page::Find && !self.finder.typed.is_empty());
        if back {
            if self.page == Page::Find { self.finder.typed.clear() } else { self.page = Page::Main }
        }
        let gone = escape && !back || beside || left;
        if gone {
            self.close();
        } else if !focused && self.had_focus {
            ctx.request_repaint_after(Duration::from_millis(260).saturating_sub(self.opened.elapsed()));
        }
        let open = if self.unseen { 0.0 } else { motion::run(&ctx, opening(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH)) };
        if std::mem::replace(&mut self.drawn, self.page) != self.page {
            motion::begin(&ctx, flipped());
            self.sound(Sound::Page);
        }
        let flip = motion::run(&ctx, flipped(), motion::SMOOTH).map_or(1.0, |gone| motion::ease(gone / motion::SMOOTH));
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let up = vec2(0.0, motion::near(ui.ctx(), 8.0 * (1.0 - open)));
            let (sheet, all) = (sheet.translate(up), all.translate(up));
            ui.multiply_opacity(open);
            look::sheet(ui.painter(), sheet);
            // Another page of the popup comes in while its box is already there.
            let mut page = part(ui, ui.max_rect());
            page.multiply_opacity(flip);
            let whole = std::mem::replace(ui, page);
            let sheet = sheet.translate(vec2(motion::near(ui.ctx(), 10.0 * (1.0 - flip) * if self.page == Page::Main { -1.0 } else { 1.0 }), 0.0));
            let page = self.page;
            match page {
                Page::Menu => self.menu(ui, sheet),
                Page::Main => {
                    self.main(ui, sheet);
                    if notice::badge(ui, sheet, &self.updates) {
                        self.page = Page::News;
                    }
                }
                Page::News => {
                    if !notice::page(ui, sheet, &self.updates, NAME, mark) {
                        self.page = Page::Main;
                    }
                }
                Page::Ask => self.ask(ui, sheet),
                Page::Find => self.find(ui, sheet),
            }
            *ui = whole;
            self.draw_toast(ui, sheet, false);
            if page == Page::Main && self.page == Page::Main && self.panel.is_none()
                && let Some(answer) = notice::ask(ui, all, NAME, mark)
            {
                self.updates.answer(answer);
            }
        });
        if self.panel.is_some() {
            // It becomes another window from the next frame on.
            return;
        }
        let size = (if gone { whole } else { self.whole() }) + vec2(0.0, self.extra());
        let size = (size * ctx.pixels_per_point()).round();
        if size != self.size {
            self.size = size;
            ctx.request_repaint();
        }
        if !self.hushed && fits {
            self.window.place(Some((size.x as i32, size.y as i32)));
        }
    }

    /// At the bottom of the popup, and beside the title of the big window: the tiles there reach down to its edge.
    fn draw_toast(&mut self, ui: &egui::Ui, area: Rect, up: bool) {
        let Some(toast) = &self.toast else { return };
        let long = toast.long();
        let gone = toast.since.elapsed().as_secs_f32();
        if gone > long {
            self.toast = None;
            return;
        }
        // It moves while it comes and while it goes.
        ui.ctx().request_repaint_after(Duration::from_secs_f32(if gone < 0.14 && !motion::calm() { 0.0 } else { (long - 0.2 - gone).max(0.016) }));
        let there = if motion::calm() { 1.0 } else { motion::ease(gone / 0.14).min((long - gone) / 0.2).clamp(0.0, 1.0) };
        let mut painter = ui.painter().clone();
        painter.multiply_opacity(there);
        let ink = if toast.bad { WARM } else { TEXT };
        let mut job = egui::text::LayoutJob::simple(toast.words.clone(), bold(13.0), ink, if up { 340.0 } else { area.width() - 56.0 });
        job.halign = egui::Align::Center;
        let galley = painter.layout_job(job);
        let size = galley.size() + vec2(30.0, 17.0);
        let away = 4.0 * (1.0 - there);
        let y = if up { area.top() + 33.0 - away } else { area.bottom() - 14.0 - size.y / 2.0 + away };
        let rect = Rect::from_center_size(pos2(area.center().x, y), size);
        painter.add(look::SHADOW.as_shape(rect, round(12.0)));
        painter.rect(rect, round(12.0), RAISED, Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
        painter.galley(pos2(rect.center().x, rect.center().y - galley.size().y / 2.0), galley, ink);
    }

    fn close(&mut self) {
        self.put_away();
        if self.panel.take().is_some() {
            self.window.gather();
            self.page = Page::Main;
        } else {
            self.window.hide();
        }
        if self.elsewhere { self.keep_prefs() }
    }

    fn put_away(&mut self) {
        (self.had_focus, self.open) = (false, false);
        // It goes on by itself while it's hidden. What was being held must not, as nobody hears it being let go now.
        self.ctx.input_mut(|i| i.pointer = Default::default());
        self.updates.seen();
        // Nobody's waiting for it any more. It still ends what it's at, so that it's there next time.
        if self.prefs.keep_maps {
            if let Some((letter, progress)) = self.looking.take() {
                self.stop_readying();
                self.readying = Some((letter, progress, true));
            }
        } else {
            self.stop_looking();
            self.stop_readying();
        }
        self.closer.stop();
        self.closer.leave();
        self.closer.typed.clear();
        self.installed.put_away();
        self.looks.values_mut().flat_map(|look| &mut look.games).for_each(|game| game.texture = None);
        map_art::let_go(&self.ctx);
        self.installed.faces.clear();
        // The ones that were found lately are kept, so that they're there at once, but not all that were ever seen.
        if self.logos.values().flatten().map(Face::takes).sum::<usize>() > 8 << 20 { self.logos.clear() }
        if !self.prefs.keep_maps {
            self.looks.clear();
            self.newer.clear();
            self.looked.clear();
            self.closer.twins.clear();
        }
        self.pack_files();
        self.pack_heaps();
        self.machine.rest();
    }

    fn open_window(&mut self, section: window::Section, letter: Option<char>) {
        let letter = letter.or(self.spaces.first().map(|space| space.letter)).unwrap_or('C');
        let mut panel = window::Panel::at(section, letter);
        panel.close = self.prefs.drives_on.view();
        self.panel = Some(panel);
        (self.page, self.open, self.toast) = (Page::Main, true, None);
        self.window.spread();
        if section == window::Section::Apps || !self.installed.known { self.see_apps() }
        self.size = Vec2::ZERO;
        self.ctx.request_repaint();
    }

    /// Whether it starts with Windows. That can be changed in Windows too, so it's asked each time it opens.
    fn see_along(&mut self) {
        if !self.machine.pretends() {
            self.along = platform::starts_with_windows();
        }
    }

    fn flip_along(&mut self) {
        if self.machine.pretends() {
            self.along = !self.along;
            return;
        }
        if !self.machine.may_start_along() {
            return self.say_bad("Only looking");
        }
        if let Err(why) = platform::set_starts_with_windows(!self.along) {
            self.say_bad(if popup::store::from_store() { &why } else { "Windows refused that" });
        }
        self.along = platform::starts_with_windows();
    }

    fn quit(&mut self) {
        self.window.hide();
        // That would end the tests themselves.
        #[cfg(test)]
        if monkey_tests::STAYS.load(Ordering::Relaxed) { return }
        // Not while something's being put back.
        popup::ending::leave()
    }

    /// An app's own logo, or its first letter.
    fn logo(&mut self, painter: &Painter, rect: Rect, start: &Start, ink: f32) {
        let mut painter = painter.clone();
        painter.multiply_opacity(ink);
        let Some(picture) = &start.picture else { return letter(&painter, rect, rect.width() * 0.27, &start.name, own_colour(&start.name)) };
        let texture = self.faces.entry(start.id()).or_insert_with(|| {
            let dots = egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw());
            painter.ctx().load_texture("logo", dots, egui::TextureOptions::LINEAR)
        });
        cover(&painter, rect, egui::CornerRadius::ZERO, texture, Color32::WHITE);
    }
}

impl eframe::App for App {
    /// Also runs while the popup is hidden.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.asked_to_close(ctx);
        // A new version is taking over, and whatever comes in is for that one.
        if platform::is_aside() {
            return;
        }
        self.read_late();
        self.take_events();
        notice::tend(&self.updates, NAME, self.is_free(), true);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

/// How far something on a page is in its place, from 0 to 1. The first is there before the next.
fn enter(entering: Option<f32>, at: usize) -> f32 {
    entering.map_or(1.0, |gone| motion::ease((gone - at.min(12) as f32 * 0.022) / motion::SMOOTH))
}

/// A size that counts on to what it is now, instead of jumping there.
fn counting(ctx: &egui::Context, name: &str, size: u64) -> u64 {
    let here = motion::follow(ctx, Id::unique(("counting", name)), size as f32, 0.35);
    if here == size as f32 { size } else { here as u64 }
}

/// The popup's other page.
fn flipped() -> Id {
    Id::unique("flipped")
}

/// Something was just cleared.
fn cleared() -> Id {
    Id::unique("cleared")
}

fn opening() -> Id {
    Id::unique("opening")
}

/// How far the wheel turned in this frame, up being more.
fn notches(ctx: &egui::Context) -> f32 {
    ctx.input(|i| {
        let turned = i.events.iter().filter_map(|event| match event {
            egui::Event::MouseWheel { unit, delta, .. } => Some(match unit {
                egui::MouseWheelUnit::Point => delta.y / 50.0,
                egui::MouseWheelUnit::Line => delta.y,
                egui::MouseWheelUnit::Page => delta.y * 5.0,
            }),
            _ => None,
        });
        turned.sum()
    })
}

/// A list that may be longer than its room. The wheel moves it over `area`. Gives back how far down it is.
fn roll(ui: &egui::Ui, id: Id, scroll: &mut f32, area: Rect, all: f32, step: f32) -> f32 {
    let more = (all - area.height()).max(0.0);
    if more > 0.0 && ui.rect_contains_pointer(area) {
        *scroll -= notches(ui.ctx()) * step;
    }
    *scroll = scroll.clamp(0.0, more);
    motion::follow(ui.ctx(), id, *scroll, motion::QUICK).min(more)
}

fn scroll_bar(painter: &Painter, area: Rect, all: f32, at: f32) {
    let more = all - area.height();
    if more > 0.5 {
        let track = Rect::from_min_max(pos2(area.right() - 6.0, area.top() + 6.0), pos2(area.right() - 3.0, area.bottom() - 6.0));
        // Of a very long list it would be too short to see.
        let long = (track.height() * area.height() / all).max(24.0).min(track.height());
        painter.rect_filled(Rect::from_min_size(track.min + vec2(0.0, (track.height() - long) * at / more), vec2(3.0, long)), round(2.0), white(46));
    }
}

fn junk_look(junk: Junk) -> (Icon, Color32) {
    match junk {
        Junk::Bin => (Icon::Trash, GREY),
        Junk::Temporary => (Icon::Clock, BLUE),
        Junk::Reports => (Icon::Bug, TEAL),
        Junk::Leftovers => (Icon::Game, VIOLET),
        Junk::Downloads => (Icon::Down, PINK),
        Junk::Zips => (Icon::Zip, ORANGE),
    }
}
