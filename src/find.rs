//! Finding an app, a file or a setting by a part of its name. Only names are kept, nothing is ever read, and nothing leaves the PC.

use crate::listing;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, atomic::{AtomicBool, Ordering::Relaxed}},
};

/// What opening something does.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A shortcut from the Start menu.
    Shortcut(PathBuf),
    /// An app from the Microsoft Store: `shell:AppsFolder\…`
    Store(String),
    Game(u32),
    /// One of Windows' own pages or tools.
    Page(&'static str),
    Folder(PathBuf),
    File(PathBuf),
}

impl Target {
    /// Apps and games, which get a tile with their own logo.
    pub fn is_app(&self) -> bool { matches!(self, Self::Shortcut(_) | Self::Store(_) | Self::Game(_)) }

    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Shortcut(path) | Self::Folder(path) | Self::File(path) => Some(path),
            _ => None,
        }
    }

    /// How it's remembered that it was opened.
    pub fn id(&self) -> String {
        match self {
            Self::Shortcut(path) | Self::Folder(path) | Self::File(path) => path.to_string_lossy().into_owned(),
            Self::Store(app) => app.clone(),
            Self::Game(app) => format!("steam/{app}"),
            Self::Page(page) => (*page).to_owned(),
        }
    }
}

/// Something that was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit { pub name: String, pub below: String, pub target: Target }

/// An app, a game or a setting.
#[derive(Clone, Debug)]
pub struct Thing { pub name: String, pub below: &'static str, pub target: Target, low: String, more: &'static str }

impl Thing {
    pub fn new(name: impl Into<String>, below: &'static str, target: Target) -> Self {
        let name = name.into();
        Self { low: fold(&name), name, below, target, more: "" }
    }

    fn hit(&self) -> Hit { Hit { name: self.name.clone(), below: self.below.into(), target: self.target.clone() } }
}

/// Small letters without their accents, one for each.
pub fn fold(words: &str) -> String { words.chars().map(plain).collect() }

pub fn plain(c: char) -> char {
    if c.is_ascii() { return c.to_ascii_lowercase() }
    match c.to_lowercase().next().unwrap_or(c) {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ì'..='ï' | 'ī' => 'i',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ç' | 'ć' | 'č' => 'c',
        'ñ' | 'ń' | 'ň' => 'n',
        'š' | 'ś' => 's',
        'ž' | 'ź' | 'ż' => 'z',
        'ý' | 'ÿ' => 'y',
        '’' => '\'',
        c => c,
    }
}

/// One of many files.
#[derive(Clone, Copy, Debug)]
struct One {
    /// Where its name starts.
    from: u32,
    /// The folder it's in, or one of the roots, and whether it's a folder itself.
    inside: u32,
    /// Seconds since 1970.
    changed: u32,
}

/// The names of many files, close together. Folders come before what's in them.
#[derive(Debug, Default)]
pub struct Files {
    /// The names as they're looked for: in small letters, without their accents.
    low: String,
    /// Which letters of those are big ones. With that a plain name needn't be kept twice.
    big: Vec<u64>,
    /// The names that say more than that, and whose they are.
    odd: Arc<Vec<(u32, Box<str>)>>,
    all: Vec<One>,
    roots: Vec<PathBuf>,
    /// Whether there were more than fit.
    pub cut: bool,
}

const ROOT: u32 = 1 << 31;
const FOLDER: u32 = 1 << 30;

impl One {
    fn is_folder(self) -> bool { self.inside & FOLDER != 0 }
    /// The folder it's in. None if it's right in one of the roots.
    fn above(self) -> Option<usize> { (self.inside & ROOT == 0).then_some((self.inside & !FOLDER) as usize) }
}

impl Files {
    fn add(&mut self, name: &str, inside: u32, changed: u32, folder: bool) -> u32 {
        let (from, at) = (self.low.len(), self.all.len() as u32);
        self.all.push(One { from: from as u32, inside: inside | if folder { FOLDER } else { 0 }, changed });
        if name.is_ascii() {
            self.low.push_str(name);
            self.low[from..].make_ascii_lowercase();
            for spot in name.bytes().enumerate().filter(|(_, letter)| letter.is_ascii_uppercase()).map(|(n, _)| from + n) {
                if self.big.len() <= spot / 64 { self.big.resize(spot / 64 + 1, 0) }
                self.big[spot / 64] |= 1 << (spot % 64);
            }
        } else {
            self.low.extend(name.chars().map(plain));
            Arc::make_mut(&mut self.odd).push((at, name.into()));
        }
        at
    }

    /// Lets go of the room that was only there for more to come.
    fn settle(&mut self) {
        self.low.shrink_to_fit();
        self.big.shrink_to_fit();
        Arc::make_mut(&mut self.odd).shrink_to_fit();
        self.all.shrink_to_fit();
    }

    /// Some that are made up, from their places and when they were changed.
    pub fn of(root: &str, list: &[(&str, u64)]) -> Self {
        let mut found = Self { roots: vec![root.into()], ..Self::default() };
        let mut known: HashMap<String, u32> = HashMap::new();
        for (place, changed) in list {
            let (mut inside, mut so_far) = (ROOT, String::new());
            let parts: Vec<&str> = place.split('/').collect();
            for (at, part) in parts.iter().enumerate() {
                so_far = format!("{so_far}/{part}");
                inside = match known.get(&so_far) {
                    Some(there) => *there,
                    None => found.add(part, inside, *changed as u32, at + 1 < parts.len()),
                };
                known.insert(so_far.clone(), inside);
            }
        }
        found
    }

    pub fn len(&self) -> usize { self.all.len() }
    pub fn is_empty(&self) -> bool { self.all.is_empty() }

    fn part(&self, at: usize) -> std::ops::Range<usize> { self.all[at].from as usize..self.all.get(at + 1).map_or(self.low.len(), |next| next.from as usize) }

    fn low(&self, at: usize) -> &str { &self.low[self.part(at)] }

    fn name(&self, at: usize) -> String {
        if let Ok(odd) = self.odd.binary_search_by_key(&(at as u32), |(whose, _)| *whose) { return self.odd[odd].1.to_string() }
        let is_big = |spot: usize| self.big.get(spot / 64).is_some_and(|big| big >> (spot % 64) & 1 == 1);
        self.part(at).zip(self.low(at).chars()).map(|(spot, letter)| if is_big(spot) { letter.to_ascii_uppercase() } else { letter }).collect()
    }

    pub fn path(&self, at: usize) -> PathBuf {
        let one = self.all[at];
        let above = match one.above() { Some(above) => self.path(above), None => self.roots[(one.inside & !(ROOT | FOLDER)) as usize].clone() };
        above.join(self.name(at))
    }

    /// How many folders deep it is.
    fn deep(&self, mut at: usize) -> u32 {
        let mut deep = 0;
        while let Some(above) = self.all[at].above() { (at, deep) = (above, deep + 1) }
        deep
    }

    fn hit(&self, at: usize) -> Hit {
        let path = self.path(at);
        let name = |path: Option<&Path>| path.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned());
        let (one, two) = (path.parent(), path.parent().and_then(Path::parent));
        let below = match (name(one), name(two)) {
            // Which of the many "src" it is only shows from the one above it. The person's own folder says nothing.
            (Some(one), Some(two)) if self.deep(at) > 1 => format!("{two} / {one}"),
            (Some(one), _) => one,
            _ => one.map(|path| path.to_string_lossy().trim_end_matches(['\\', '/']).to_owned()).unwrap_or_default(),
        };
        Hit { name: self.name(at), below, target: if self.all[at].is_folder() { Target::Folder(path) } else { Target::File(path) } }
    }

    /// Those that were changed last.
    pub fn newest(&self, many: usize) -> Vec<Hit> {
        let mut best: Vec<usize> = vec![];
        for (at, one) in self.all.iter().enumerate() {
            if one.is_folder() || best.len() == many && one.changed <= self.all[best[many - 1]].changed { continue }
            let place = best.partition_point(|&other| self.all[other].changed >= one.changed);
            best.insert(place, at);
            best.truncate(many);
        }
        best.into_iter().map(|at| self.hit(at)).collect()
    }
}

/// The names while nobody looks for any: there can be hundreds of thousands, and this takes a quarter of the room.
pub struct Packed { names: Pieces, big: Pieces, all: Pieces, many: usize, odd: Arc<Vec<(u32, Box<str>)>>, roots: Vec<PathBuf>, cut: bool }

/// Bytes in pieces that don't need each other, so that several can be unpacked at once.
pub(crate) struct Pieces(Vec<(usize, Box<[u8]>)>);

impl Pieces {
    const LONG: usize = 1 << 20;

    pub(crate) fn of(bytes: &[u8]) -> Self {
        Self(bytes.chunks(Self::LONG).map(|piece| (piece.len(), miniz_oxide::deflate::compress_to_vec(piece, 4).into_boxed_slice())).collect())
    }

    /// None if it isn't what it was, which would take broken memory.
    pub(crate) fn open(&self) -> Option<Vec<u8>> {
        let mut bytes = vec![0; self.0.iter().map(|(long, _)| long).sum()];
        let whole = std::sync::atomic::AtomicBool::new(true);
        let left = std::sync::Mutex::new(bytes.chunks_mut(Self::LONG).zip(&self.0));
        let work = || while let Some((room, (long, packed))) = { let mut left = left.lock().unwrap(); left.next() } {
            if miniz_oxide::inflate::decompress_slice_iter_to_slice(room, std::iter::once(&**packed), false, true) != Ok(*long) { whole.store(false, Relaxed) }
        };
        // Someone's waiting for it.
        let helpers = std::thread::available_parallelism().map_or(1, |n| n.get().min(8)).min(self.0.len());
        std::thread::scope(|s| {
            for _ in 1..helpers { s.spawn(work); }
            work();
        });
        whole.into_inner().then_some(bytes)
    }

    pub(crate) fn takes(&self) -> usize { self.0.iter().map(|(_, packed)| packed.len()).sum() }
}

impl Packed {
    pub fn of(files: &Files) -> Self {
        // Numbers next to each other are much alike when only what changed is written down, the same byte of each together.
        let (mut before, mut columns) = ([0u32; 3], vec![0u8; files.all.len() * 12]);
        let many = files.all.len();
        for (at, one) in files.all.iter().enumerate() {
            let now = [one.from, one.inside, one.changed];
            for (n, (now, before)) in now.iter().zip(&before).enumerate() {
                for (byte, value) in now.wrapping_sub(*before).to_le_bytes().into_iter().enumerate() { columns[(n * 4 + byte) * many + at] = value }
            }
            before = now;
        }
        let big: Vec<u8> = files.big.iter().flat_map(|big| big.to_le_bytes()).collect();
        Self { names: Pieces::of(files.low.as_bytes()), big: Pieces::of(&big), all: Pieces::of(&columns), many, odd: files.odd.clone(), roots: files.roots.clone(), cut: files.cut }
    }

    pub fn open(&self) -> Option<Files> {
        let (low, big, columns) = (String::from_utf8(self.names.open()?).ok()?, self.big.open()?, self.all.open()?);
        let mut before = [0u32; 3];
        let mut all = Vec::with_capacity(self.many);
        for at in 0..self.many {
            for (n, before) in before.iter_mut().enumerate() {
                *before = before.wrapping_add(u32::from_le_bytes([0, 1, 2, 3].map(|byte| columns[(n * 4 + byte) * self.many + at])));
            }
            all.push(One { from: before[0], inside: before[1], changed: before[2] });
        }
        let big = big.chunks_exact(8).map(|big| u64::from_le_bytes(big.try_into().unwrap())).collect();
        Some(Files { low, big, odd: self.odd.clone(), all, roots: self.roots.clone(), cut: self.cut })
    }

    /// How much room it takes.
    pub fn takes(&self) -> usize { self.names.takes() + self.big.takes() + self.all.takes() }
}

/// Folders that hold what programs need, not what someone made.
fn is_inner(name: &str, on_top: bool) -> bool {
    const INNER: [&str; 6] = ["appdata", "node_modules", "__pycache__", "steamapps", "windowsapps", "tidy backup"];
    const ON_TOP: [&str; 8] = ["windows", "windows.old", "program files", "program files (x86)", "programdata", "system volume information", "recovery", "perflogs"];
    let is_one = |of: &[&str]| of.iter().any(|one| name.eq_ignore_ascii_case(one));
    is_one(&INNER) || on_top && is_one(&ON_TOP)
}

/// Whether they're the same folder. Someone may have written it down in other letters than it has.
fn same(a: &Path, b: &Path) -> bool { if cfg!(windows) { a.as_os_str().len() == b.as_os_str().len() && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase() } else { a == b } }

/// The names of everything in these folders, those closest to them first, and at most this many.
pub fn files(roots: &[PathBuf], most: usize, stop: &AtomicBool) -> Files {
    let mut found = Files { roots: roots.to_vec(), ..Files::default() };
    let mut left: VecDeque<(u32, PathBuf)> = roots.iter().enumerate().map(|(at, root)| (at as u32 | ROOT, root.clone())).collect();
    // What's in one folder: the names after each other, and of each where it starts, when it was changed and whether it's a folder.
    let (mut names, mut inside) = (String::new(), Vec::<(usize, u32, bool)>::new());
    // A date that's still to come is from a clock that was wrong, and would be the newest for years. A day is for clocks of other places.
    let last = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(u64::MAX, |now| now.as_secs() + 86_400).min(u64::from(u32::MAX));
    while let Some((at, folder)) = left.pop_front() {
        if stop.load(Relaxed) { break }
        names.clear();
        inside.clear();
        // What a compiler makes can be made again, and there's a lot of it.
        let mut builds = false;
        let _ = listing::seen(&folder, |entry| {
            builds |= entry.name == "Cargo.toml";
            if entry.hidden || entry.name.starts_with(['.', '$', '~']) { return }
            inside.push((names.len(), if entry.written > last { 0 } else { entry.written as u32 }, entry.folder));
            names.push_str(entry.name);
        });
        for (nth, &(from, changed, is_folder)) in inside.iter().enumerate() {
            let name = &names[from..inside.get(nth + 1).map_or(names.len(), |next| next.0)];
            let path = is_folder.then(|| folder.join(name));
            if is_folder && (is_inner(name, folder.parent().is_none()) || builds && name == "target" || path.as_ref().is_some_and(|path| roots.iter().any(|root| same(root, path)))) { continue }
            if found.all.len() >= most || found.low.len() > 1 << 30 {
                found.cut = true;
                found.settle();
                return found;
            }
            let new = found.add(name, at, changed, is_folder);
            if let Some(path) = path { left.push_back((new, path)) }
        }
    }
    found.settle();
    found
}

/// Which kinds are looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Part { Apps, Files, Settings }

/// Everything that can be found.
#[derive(Debug, Default)]
pub struct Index { pub things: Vec<Thing>, pub files: Arc<Files> }

/// How well a name fits, or None if it doesn't. `name` and `asked` are folded, and `words` are those of `asked`.
fn fits(name: &str, asked: &str, words: &[&str]) -> Option<i32> {
    let starts = |at: usize| at == 0 || !name[..at].chars().next_back().is_some_and(char::is_alphanumeric);
    // A word's own start counts more than the same letters somewhere inside another.
    let at_start = |word: &str| name.match_indices(word).any(|(at, _)| starts(at));
    let points = if let Some(rest) = name.strip_prefix(asked) {
        if rest.is_empty() { 100 } else if rest.starts_with('.') && !rest[1..].contains('.') { 94 } else if !rest.starts_with(char::is_alphanumeric) { 84 } else { 78 }
    } else if at_start(asked) { 66 }
    else if words.len() > 1 && words.iter().all(|word| at_start(word)) { 60 }
    else if (2..=5).contains(&asked.chars().count()) && is_initials(asked, name) { 56 }
    else if name.contains(asked) { 36 }
    else if words.len() > 1 && words.iter().all(|word| name.contains(word)) { 28 }
    else { return None };
    Some(points - (name.chars().count() as i32 / 6).min(10))
}

/// The first letter of each word: "vsc" finds Visual Studio Code.
fn is_initials(asked: &str, name: &str) -> bool {
    let mut firsts = name.split(|c: char| !c.is_alphanumeric()).filter_map(|word| word.chars().next());
    asked.chars().all(|letter| firsts.next() == Some(letter))
}

impl Index {
    /// The best ones for what's been typed: first the apps, then all else, each at most this many. `opened` is how often each was
    /// opened from here before.
    pub fn search(&self, typed: &str, parts: &[Part], opened: &HashMap<String, (u32, u64)>, now: u64, many: (usize, usize)) -> (Vec<Hit>, Vec<Hit>) {
        let asked = fold(typed.trim());
        if asked.is_empty() { return (vec![], vec![]) }
        let words: Vec<&str> = asked.split_whitespace().collect();
        let habit = |target: &Target| opened.get(&target.id()).map_or(0, |(times, _)| (*times as i32 * 5).min(30));
        let (mut apps, mut rest) = (Best::new(many.0), Best::new(many.1));
        for (at, thing) in self.things.iter().enumerate() {
            let is_app = thing.target.is_app();
            if !parts.contains(&if is_app { Part::Apps } else { Part::Settings }) { continue }
            let points = fits(&thing.low, &asked, &words).or_else(|| (!thing.more.is_empty() && words.iter().all(|word| thing.more.split(' ').chain(thing.low.split(' ')).any(|own| own.starts_with(word)))).then_some(48));
            let Some(points) = points else { continue };
            if is_app { apps.offer(points + habit(&thing.target), (at, true)) } else { rest.offer(points + 6 + habit(&thing.target), (at, true)) }
        }
        if parts.contains(&Part::Files) {
            // Few were ever opened from here, and where one of a million is takes long to work out. So that's only done for their names.
            let often: HashSet<String> = opened.keys().map(|id| fold(id.rsplit(['/', '\\']).next().unwrap_or(id))).collect();
            let often = &often;
            // A PC can have a million of them, and the answer has to be there before the next letter.
            let part = self.files.len().div_ceil(std::thread::available_parallelism().map_or(1, |n| n.get().min(8))).max(20_000);
            let look = &|from: usize| {
                let mut best = Best::new(many.1);
                for at in from..(from + part).min(self.files.len()) {
                    let Some(points) = fits(self.files.low(at), &asked, &words) else { continue };
                    let one = self.files.all[at];
                    let new = match now.saturating_sub(u64::from(one.changed)) / 86_400 { 0..=7 => 8, 8..=30 => 4, _ => 0 };
                    let points = points + new + if one.is_folder() { 4 } else { 0 } - self.files.deep(at).min(8) as i32;
                    if best.has_room(points + 30) { best.offer(points + if often.contains(self.files.low(at)) { habit(&self.files.hit(at).target) } else { 0 }, (at, false)) }
                }
                best.all
            };
            let found: Vec<_> = std::thread::scope(|s| {
                let all: Vec<_> = (0..self.files.len()).step_by(part).map(|from| s.spawn(move || look(from))).collect();
                all.into_iter().flat_map(|one| one.join().unwrap_or_default()).collect()
            });
            for (points, one) in found { rest.offer(points, one) }
        }
        (apps.all.iter().map(|(_, (at, _))| self.things[*at].hit()).collect(), rest.all.iter().map(|(_, (at, thing))| if *thing { self.things[*at].hit() } else { self.files.hit(*at) }).collect())
    }

    /// Before anything's typed: the apps that were opened last from here, then the games that were played last.
    pub fn first(&self, parts: &[Part], opened: &HashMap<String, (u32, u64)>, played: &HashMap<u32, u64>, many: (usize, usize)) -> (Vec<Hit>, Vec<Hit>) {
        let when = |thing: &Thing| {
            let here = opened.get(&thing.target.id()).map_or(0, |(_, at)| *at);
            let game = if let Target::Game(app) = thing.target { played.get(&app).copied().unwrap_or(0) } else { 0 };
            here.max(game)
        };
        let mut apps: Vec<(u64, &Thing)> = self.things.iter().filter(|thing| thing.target.is_app()).map(|thing| (when(thing), thing)).collect();
        apps.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.low.cmp(&b.1.low)));
        if !parts.contains(&Part::Apps) { apps.clear() }
        let files = if parts.contains(&Part::Files) && many.1 > 0 { self.files.newest(many.1) } else { vec![] };
        (apps.into_iter().take(many.0).map(|(_, thing)| thing.hit()).collect(), files)
    }
}

/// The few with the most points, the best first. Of equals the first one stays first.
struct Best { many: usize, all: Vec<(i32, (usize, bool))> }

impl Best {
    fn new(many: usize) -> Self { Self { many, all: Vec::with_capacity(many + 1) } }

    fn has_room(&self, points: i32) -> bool { self.all.len() < self.many || self.all.last().is_some_and(|last| points > last.0) }

    fn offer(&mut self, points: i32, one: (usize, bool)) {
        if !self.has_room(points) { return }
        self.all.insert(self.all.partition_point(|other| other.0 >= points), (points, one));
        self.all.truncate(self.many);
    }
}

/// Which letters of a name were asked for, to show them: where each run starts and ends, in letters.
pub fn marks(name: &str, typed: &str) -> Vec<(usize, usize)> {
    let low: Vec<char> = name.chars().map(plain).collect();
    let asked: Vec<char> = typed.trim().chars().map(plain).collect();
    let find = |word: &[char]| {
        if word.is_empty() || word.len() > low.len() { return None }
        let places: Vec<usize> = (0..=low.len() - word.len()).filter(|&at| low[at..at + word.len()] == *word).collect();
        let best = places.iter().copied().find(|&at| at == 0 || !low[at - 1].is_alphanumeric()).or(places.first().copied())?;
        Some((best, best + word.len()))
    };
    if let Some(whole) = find(&asked) { return vec![whole] }
    let mut all: Vec<(usize, usize)> = asked.split(|c| c.is_whitespace()).filter_map(find).collect();
    all.sort_unstable();
    all.dedup_by(|next, last| next.0 < last.1);
    all
}

/// What a file looks like in a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look { Pdf, Text, Sheet, Picture, Video, Music, Zip, Program, Other }

pub fn look(name: &str) -> Look {
    let end = name.rsplit_once('.').map(|(_, end)| end.to_lowercase()).unwrap_or_default();
    match end.as_str() {
        "pdf" => Look::Pdf,
        "txt" | "md" | "doc" | "docx" | "odt" | "rtf" | "ppt" | "pptx" | "epub" | "html" | "json" | "rs" | "py" | "js" | "ts" | "c" | "cpp" | "h" | "cs" | "toml" | "xml" | "log" | "ini" | "cfg" => Look::Text,
        "xls" | "xlsx" | "csv" | "ods" => Look::Sheet,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" | "svg" | "psd" | "tif" | "tiff" | "avif" | "ico" | "raw" | "cr2" | "nef" | "arw" => Look::Picture,
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" => Look::Video,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "aac" | "opus" => Look::Music,
        "zip" | "7z" | "rar" | "gz" | "tar" | "iso" => Look::Zip,
        "exe" | "msi" | "bat" | "cmd" | "ps1" | "lnk" | "url" | "appref-ms" => Look::Program,
        _ => Look::Other,
    }
}

/// Windows' own pages, by the names they have there, and other words someone may look for them with.
pub fn settings() -> Vec<Thing> {
    const PAGES: &[(&str, &str, &str)] = &[
        ("Display", "ms-settings:display", "screen monitor resolution brightness scale hz refresh orientation"),
        ("Night light", "ms-settings:nightlight", "blue warm screen evening"),
        ("HDR", "ms-settings:display-hdr", "screen colour color monitor"),
        ("Graphics", "ms-settings:display-advancedgraphics", "gpu card performance vrr"),
        ("Advanced display", "ms-settings:display-advanced", "refresh rate hz monitor screen"),
        ("Sound", "ms-settings:sound", "audio volume speakers headset microphone output input"),
        ("Volume mixer", "ms-settings:apps-volume", "sound audio apps"),
        ("Notifications", "ms-settings:notifications", "alerts banners do not disturb"),
        ("Focus", "ms-settings:quiethours", "do not disturb quiet"),
        ("Power", "ms-settings:powersleep", "sleep energy battery screen off plan"),
        ("Storage", "ms-settings:storagesense", "disk drive space clean"),
        ("Multitasking", "ms-settings:multitasking", "snap windows desktops alt tab"),
        ("Activation", "ms-settings:activation", "licence license product key"),
        ("Troubleshoot", "ms-settings:troubleshoot", "fix problem"),
        ("Recovery", "ms-settings:recovery", "reset pc restore"),
        ("Remote Desktop", "ms-settings:remotedesktop", "rdp"),
        ("Clipboard", "ms-settings:clipboard", "copy paste history"),
        ("About this PC", "ms-settings:about", "system specs name version processor memory ram"),
        ("Bluetooth and devices", "ms-settings:bluetooth", "pair wireless connect"),
        ("Printers and scanners", "ms-settings:printers", "print"),
        ("Mouse", "ms-settings:mousetouchpad", "pointer speed scroll wheel buttons"),
        ("Mouse pointer", "ms-settings:easeofaccess-mousepointer", "cursor size colour color"),
        ("Typing", "ms-settings:typing", "keyboard autocorrect"),
        ("AutoPlay", "ms-settings:autoplay", "usb card"),
        ("USB", "ms-settings:usb", "stick"),
        ("Cameras", "ms-settings:camera", "webcam"),
        ("Network and internet", "ms-settings:network-status", "wifi ethernet connection"),
        ("Wi-Fi", "ms-settings:network-wifi", "wifi wireless internet network"),
        ("Ethernet", "ms-settings:network-ethernet", "cable internet network ip dns"),
        ("VPN", "ms-settings:network-vpn", "network"),
        ("Mobile hotspot", "ms-settings:network-mobilehotspot", "share internet"),
        ("Aeroplane mode", "ms-settings:network-airplanemode", "airplane flight"),
        ("Proxy", "ms-settings:network-proxy", "internet"),
        ("Data usage", "ms-settings:datausage", "internet"),
        ("Personalisation", "ms-settings:personalization", "personalization look theme"),
        ("Background", "ms-settings:personalization-background", "wallpaper desktop picture"),
        ("Colours", "ms-settings:personalization-colors", "colors dark light mode accent transparency"),
        ("Themes", "ms-settings:themes", "look cursor desktop icons"),
        ("Lock screen", "ms-settings:lockscreen", "picture"),
        ("Start menu", "ms-settings:personalization-start", "pinned recent"),
        ("Taskbar", "ms-settings:taskbar", "tray icons bar"),
        ("Fonts", "ms-settings:fonts", "letters type"),
        ("Installed apps", "ms-settings:appsfeatures", "uninstall remove programs"),
        ("Default apps", "ms-settings:defaultapps", "browser open with"),
        ("Startup apps", "ms-settings:startupapps", "autostart boot"),
        ("Optional features", "ms-settings:optionalfeatures", "add"),
        ("Video playback", "ms-settings:videoplayback", "hdr"),
        ("Your account", "ms-settings:yourinfo", "profile picture user"),
        ("Email and accounts", "ms-settings:emailandaccounts", "mail"),
        ("Sign-in options", "ms-settings:signinoptions", "password pin hello fingerprint login"),
        ("Other users", "ms-settings:otherusers", "family people add account"),
        ("Windows Backup", "ms-settings:backup", "sync onedrive"),
        ("Date and time", "ms-settings:dateandtime", "clock zone"),
        ("Language and region", "ms-settings:regionlanguage", "keyboard country"),
        ("Speech", "ms-settings:speech", "voice"),
        ("Game Bar", "ms-settings:gaming-gamebar", "xbox"),
        ("Game captures", "ms-settings:gaming-gamedvr", "record clips xbox"),
        ("Game Mode", "ms-settings:gaming-gamemode", "performance"),
        ("Text size", "ms-settings:easeofaccess-display", "bigger letters"),
        ("Visual effects", "ms-settings:easeofaccess-visualeffects", "animations transparency scroll bars"),
        ("Colour filters", "ms-settings:easeofaccess-colorfilter", "color blind"),
        ("Magnifier", "ms-settings:easeofaccess-magnifier", "zoom"),
        ("Narrator", "ms-settings:easeofaccess-narrator", "read voice"),
        ("Keyboard", "ms-settings:easeofaccess-keyboard", "sticky keys"),
        ("Privacy and security", "ms-settings:privacy", "permissions"),
        ("Windows Security", "windowsdefender:", "defender virus antivirus firewall protection"),
        ("Location", "ms-settings:privacy-location", "gps privacy"),
        ("Microphone privacy", "ms-settings:privacy-microphone", "permission apps"),
        ("Camera privacy", "ms-settings:privacy-webcam", "permission apps"),
        ("For developers", "ms-settings:developers", "developer mode"),
        ("Windows Update", "ms-settings:windowsupdate", "updates version"),
        ("Update history", "ms-settings:windowsupdate-history", "installed uninstall"),
        ("Task Manager", "taskmgr.exe", "processes performance cpu memory end"),
        ("Control Panel", "control.exe", "old settings"),
        ("Device Manager", "devmgmt.msc", "drivers hardware"),
        ("Disk Management", "diskmgmt.msc", "partition drive format"),
        ("Services", "services.msc", "background"),
        ("Event Viewer", "eventvwr.msc", "errors log crash"),
        ("Sound devices", "mmsys.cpl", "playback recording classic audio"),
        ("Network connections", "ncpa.cpl", "adapter ip dns"),
        ("Environment variables", "SystemPropertiesAdvanced.exe", "path system"),
    ];
    PAGES.iter().map(|(name, page, more)| Thing { more, ..Thing::new(*name, "Windows settings", Target::Page(page)) }).collect()
}

/// Three of those pages are new in Windows 11. Asked for them, Windows 10 does nothing, so there it's the page that has the same switches.
pub fn before_windows_11(page: &str) -> &str {
    match page {
        "ms-settings:display-hdr" => "ms-settings:display",
        "ms-settings:camera" => "ms-settings:privacy-webcam",
        "ms-settings:easeofaccess-visualeffects" => "ms-settings:easeofaccess-display",
        page => page,
    }
}

/// Every app in a Store package that shows in the Start menu, from the list the package comes with.
pub fn store_apps(manifest: &str) -> Vec<String> {
    let mut all = vec![];
    for (at, _) in manifest.match_indices("<Application") {
        let rest = &manifest[at + 12..];
        if !rest.starts_with(char::is_whitespace) { continue }
        let Some((tag, _)) = rest.split_once('>') else { continue };
        let Some(id) = tag.split_whitespace().find_map(|part| part.strip_prefix("Id=")) else { continue };
        let inside = rest.split("</Application>").next().unwrap_or(rest);
        if inside.contains("AppListEntry=\"none\"") || inside.contains("AppListEntry='none'") { continue }
        let id = id.trim_matches(['"', '\'', '/']);
        if !id.is_empty() { all.push(id.to_owned()) }
    }
    all
}

/// Shortcuts in the Start menu that nobody looks for.
pub fn is_extra(name: &str) -> bool {
    let low = fold(name);
    ["uninstall", "deinstall", "read me", "readme", "release notes", "website", "web site", "documentation", "license", "licence", "help file"].iter().any(|word| low.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_comes_back_the_way_it_was() {
        let names = ["Orbit Notes.PDF", "plain.txt", "ALL BIG", "Über Straße.TXT", "日本 Trip.jpg", "x", "Zürich’s Best.png", "a name with 64 letters and more, so that it goes over the edge of ONE", "İstanbul.txt", "Z"];
        let list: Vec<(&str, u64)> = names.iter().enumerate().map(|(at, name)| (*name, at as u64)).collect();
        let files = Files::of("C:/Users/sam", &list);
        for (at, name) in names.iter().enumerate() {
            assert_eq!((files.name(at).as_str(), files.low(at)), (*name, fold(name).as_str()));
            assert_eq!(files.path(at), Path::new("C:/Users/sam").join(name));
        }
        assert_eq!(files.newest(2).into_iter().map(|hit| hit.name).collect::<Vec<_>>(), ["Z", "İstanbul.txt"]);
        let deeper = Files::of("C:/Users/sam", &[("Pictures/Älbum/One.JPG", 5), ("Pictures/two.jpg", 6)]);
        assert_eq!((0..4).map(|at| (deeper.path(at), deeper.deep(at), deeper.all[at].is_folder())).collect::<Vec<_>>(), [("C:/Users/sam/Pictures".into(), 0, true), ("C:/Users/sam/Pictures/Älbum".into(), 1, true), ("C:/Users/sam/Pictures/Älbum/One.JPG".into(), 2, false), ("C:/Users/sam/Pictures/two.jpg".into(), 1, false)]);
    }

    /// Someone may have written down where their Documents are in other letters than the folder has.
    #[cfg(windows)]
    #[test]
    fn a_folder_that_is_looked_through_by_itself_is_not_there_twice() {
        let home = std::env::temp_dir().join(format!("tidy-find-{}", std::process::id()));
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        std::fs::write(home.join("Documents").join("plan.txt"), "x").unwrap();
        let found = files(&[home.join("documents"), home.clone()], 100, &AtomicBool::new(false));
        std::fs::remove_dir_all(&home).unwrap();
        assert_eq!((0..found.len()).filter(|at| found.low(*at) == "plan.txt").count(), 1);
    }
}
