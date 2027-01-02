//! Copies of what someone wouldn't want to lose, on another drive, with older ones beside them. Each copy is an ordinary folder that
//! holds everything as it was. A file that hasn't changed since the copy before is there twice under two names but takes its room
//! only once, so an older copy can go without taking anything from the others.
//!
//! Nothing here ever changes or removes what's being kept safe, except `restore`, and only after a copy was made of how it is now.

use crate::scan::Progress;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    time::{Duration, SystemTime},
};

/// Where copies go.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum To {
    /// Another drive, where a file can have two names.
    Drive(char),
    /// The place that was chosen in Kit: a folder in the cloud, or any other. See `apart`.
    Folder { name: String, path: PathBuf },
}

impl To {
    /// `D:` or `Google Drive`.
    pub fn name(&self) -> String {
        match self { Self::Drive(letter) => crate::machine::called(*letter), Self::Folder { name, .. } => name.clone() }
    }

    /// Where something in it is: `on D:` or `in Google Drive`.
    pub fn at(&self) -> String {
        match self { Self::Drive(_) => format!("on {}", self.name()), Self::Folder { .. } => format!("in {}", self.name()) }
    }

    /// When it's not there.
    pub fn away(&self) -> String {
        match self { Self::Drive(_) => format!("{} isn’t connected", self.name()), Self::Folder { .. } => format!("{} can’t be reached", self.name()) }
    }

    /// Whether that's in the place itself. A copy beside it would be of no use.
    pub fn has(&self, path: &Path) -> bool {
        match self {
            #[cfg(target_os = "linux")]
            Self::Drive(letter) if popup::platform::is_real() => crate::linux::letter_of(path) == Some(*letter),
            Self::Drive(letter) => path.to_string_lossy().to_uppercase().starts_with(&format!("{letter}:")),
            Self::Folder { path: place, .. } => really(path).starts_with(really(place)),
        }
    }

    /// When something that should be copied there is in it already.
    pub fn same(&self) -> String {
        match self { Self::Drive(_) => format!("on {} itself", self.name()), Self::Folder { .. } => format!("in {} already", self.name()) }
    }

    /// The place that the settings of Kit speak of.
    pub fn of_kit(settings: &serde_json::Value) -> Option<Self> {
        let place = settings.get("place")?;
        let (kind, path) = (place.get("kind")?, PathBuf::from(place.get("path")?.as_str()?));
        if let Some(letter) = kind.get("Drive") { return letter.as_str()?.chars().next().filter(char::is_ascii_alphabetic).map(|letter| Self::Drive(letter.to_ascii_uppercase())) }
        let name = match kind.as_str()? {
            "Google" => "Google Drive".into(),
            "OneDrive" => "OneDrive".into(),
            _ => path.file_name()?.to_string_lossy().into_owned(),
        };
        path.is_absolute().then_some(Self::Folder { name, path })
    }

    /// The folder that all copies are in. In the cloud there may be another PC's beside this one's.
    pub fn all(&self, pc: &str) -> PathBuf {
        match self { Self::Drive(letter) => crate::machine::root(*letter).join(PLACE), Self::Folder { path, .. } => path.join(PLACE).join(folder_name(pc)) }
    }
}

/// The folder on the drive that all copies are in.
pub const PLACE: &str = "Tidy Backup";
const HALF: &str = ".partial";
/// What a file is called until it's whole.
pub(crate) const FRESH: &str = ".tidy-new";
const DAY: i64 = 86_400;
/// Always left free on the drive.
pub(crate) const SPARE: u64 = 512 << 20;

/// Why something couldn't be copied.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Trouble {
    /// The drive for the copies isn't there.
    Away,
    /// What should be copied isn't there any more, or it's empty. The copies stay.
    Gone,
    /// It's on the drive that the copies go to.
    Same,
    Full,
    /// So many files couldn't be read, mostly as something else had them open. The rest was copied.
    Missed(u32),
    Failed(String),
}

/// Something that's kept safe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    /// For a Steam game.
    pub app: Option<u32>,
    /// Whether these are a game's saves. Going back then also takes away what wasn't there at the time.
    pub game: bool,
    pub from: Vec<PathBuf>,
    /// What its folder with copies is called.
    pub folder: String,
    /// When it was last made sure that the newest copy is up to date, in seconds since 1970.
    #[serde(default)]
    pub sure: u64,
    /// When copying it failed first, if there's no copy yet.
    #[serde(default)]
    pub waits: u64,
    #[serde(default)]
    pub trouble: Option<Trouble>,
    #[serde(default)]
    pub copies: usize,
    /// How big the newest copy is.
    #[serde(default)]
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    /// In seconds since 1970 as the clock on the wall goes.
    pub at: i64,
    pub path: PathBuf,
    pub size: u64,
}

/// What can be kept safe, for someone to pick from.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer { pub name: String, pub app: Option<u32>, pub game: bool, pub from: Vec<PathBuf>, pub size: u64 }

/// A name that Windows takes for a folder.
pub fn folder_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.trim_matches(['.', ' ']).chars().take(60).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    let first = clean.split('.').next().unwrap_or("").to_uppercase();
    let taken = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str()) || first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT"));
    if clean.is_empty() { "Copies".into() } else if taken { format!("{clean} copies") } else { clean.into() }
}

/// Whether Windows takes two names for the same one: big letters or small ones, of any alphabet.
fn same_letters(a: &str, b: &str) -> bool { a.to_lowercase() == b.to_lowercase() }

/// The year, month and day, the last two from 1, of a day counted from 1970.
pub fn date(day: i64) -> (i64, u32, u32) {
    // Counted from March in the year 0, so that the day too many comes at the end.
    let days = day + 719_468;
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let rest = day - (365 * year + year / 4 - year / 100);
    let march = (5 * rest + 2) / 153;
    let month = (march + 2) % 12 + 1;
    (year + era * 400 + i64::from(month < 3), month as u32, (rest - (153 * march + 2) / 5 + 1) as u32)
}

fn day_of(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month < 3);
    let (era, of) = (year.div_euclid(400), year.rem_euclid(400));
    era * 146_097 + of * 365 + of / 4 - of / 100 + (153 * ((month + 9) % 12) + 2) / 5 + day - 1 - 719_468
}

/// `2026-12-28 09.40.05`: sorts by itself, and someone can read it.
pub fn stamp(at: i64) -> String {
    let ((year, month, day), rest) = (date(at.div_euclid(DAY)), at.rem_euclid(DAY));
    format!("{year:04}-{month:02}-{day:02} {:02}.{:02}.{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

pub fn read_stamp(name: &str) -> Option<i64> {
    if name.len() != 19 || !name.is_ascii() { return None }
    let part = |from: usize, to: usize| name[from..to].bytes().all(|b| b.is_ascii_digit()).then(|| name[from..to].parse::<i64>().ok()).flatten();
    let at = day_of(part(0, 4)?, part(5, 7)?, part(8, 10)?) * DAY + part(11, 13)? * 3600 + part(14, 16)? * 60 + part(17, 19)?;
    // Written back it has to be the same, so there's no 31st of February.
    (stamp(at) == name).then_some(at)
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct About {
    /// What each folder in a copy is a copy of.
    pub from: Vec<(String, PathBuf)>,
    pub sizes: HashMap<String, u64>,
}

/// A source without its drive, or without whose folder it's in: after Windows was set up anew it's still the same one.
fn plain(source: &Path) -> Vec<String> {
    let parts: Vec<String> = source.to_string_lossy().to_lowercase().split(['/', '\\']).filter(|part| !part.is_empty()).map(str::to_owned).collect();
    let above = if parts.get(1).is_some_and(|part| part == "users") { 3 } else { 1 };
    parts.into_iter().skip(above).collect()
}

/// Whether a folder has copies of something else in it. New ones there would push those out.
pub fn is_anothers(home: &Path, from: &[PathBuf]) -> bool {
    let known = about(home).from;
    // A name that was given to another place back then would bring that one's files here.
    let mixed = labels(from).iter().any(|(label, new)| known.iter().any(|(own, old)| same_letters(own, label) && plain(old) != plain(new)));
    !known.is_empty() && (mixed || !known.iter().any(|(_, old)| from.iter().any(|new| plain(old) == plain(new))))
}

/// Where something really is, also if a link leads there or a part of it isn't there yet. Written this way Windows takes every name below
/// it as it is, also with a dot at its end.
pub(crate) fn really(path: &Path) -> PathBuf {
    path.ancestors().find_map(|up| Some(up.canonicalize().ok()?.join(path.strip_prefix(up).ok()?))).unwrap_or_else(|| path.to_owned())
}

/// Whether copying this there would go round in circles.
pub(crate) fn is_same(from: &[PathBuf], home: &Path) -> bool {
    let place_of_all = really(home);
    from.iter().map(|from| really(from)).any(|from| place_of_all.starts_with(&from) || from.starts_with(&place_of_all))
}

pub(crate) fn about(home: &Path) -> About {
    fs::read(home.join("about.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The copies in a folder, newest first.
pub fn copies(home: &Path) -> Vec<Copy> {
    let sizes = about(home).sizes;
    let mut all: Vec<Copy> = fs::read_dir(home).into_iter().flatten().flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            Some(Copy { at: read_stamp(&name)?, path: entry.path(), size: sizes.get(&name).copied().unwrap_or(0) })
        })
        .collect();
    all.sort_by_key(|copy| std::cmp::Reverse(copy.at));
    all
}

/// Which of these can go, newest first and none older than it has to be: all of the last two days stay, then one a day for a month,
/// then one a week. After `days` they go, but the newest three never do. 0 days for keeping them for ever.
pub fn too_many(all: &[i64], now: i64, days: u32) -> Vec<i64> {
    let mut kept = HashSet::new();
    all.iter().enumerate().filter(|(at, copy)| {
        let old = (now - **copy).max(0);
        let day = copy.div_euclid(DAY);
        let slot = match old / DAY { 0..=1 => return false, 2..=30 => (0, day), _ => (1, day.div_euclid(7)) };
        // All that are newer count for their day too, or the first of the thinned ones would be one too many.
        let first = kept.insert(slot);
        *at >= 3 && (!first || days > 0 && old > i64::from(days) * DAY)
    }).map(|(_, copy)| *copy).collect()
}

/// More than this without a copy may just as well be a clock that was set wrong.
const JUMP: i64 = 30 * DAY;

/// The time by which old copies are thinned out. After a jump the clock is only believed once there were copies for a week. Until then it's
/// the time of the last copy before that, or one wrong date would take away nearly all of them.
pub(crate) fn believed(all: &[i64], now: i64) -> i64 {
    all.windows(2).take_while(|two| now - two[0] < 7 * DAY).find(|two| two[0] - two[1] > JUMP).map_or(now, |two| two[1])
}

/// Copies made while the clock was ahead, and the times they get now that it's right again, the oldest first: the last one ends up right
/// before now. Without this every new copy would have to come after them, with a wrong date, and none would ever get old.
pub(crate) fn ahead(all: &[i64], now: i64) -> Vec<(i64, i64)> {
    // Somewhere else on earth it may already be tomorrow.
    let many = all.iter().take_while(|at| **at > now + 2 * DAY).count();
    let (Some(newest), Some(last)) = (all[..many].first(), all.get(many)) else { return vec![] };
    let by = newest - now + 1;
    let first = all[many - 1];
    // If they follow right after the others, it's the clock of now that's wrong.
    if first - last <= JUMP || first - by <= *last { return vec![] }
    all[..many].iter().rev().map(|at| (*at, at - by)).collect()
}

/// Puts those right. `give` gives a copy another time.
pub(crate) fn redate(home: &Path, all: &[Copy], now: i64, give: impl Fn(i64, i64) -> io::Result<()>) {
    let all: Vec<i64> = all.iter().map(|copy| copy.at).collect();
    let ahead = ahead(&all, now);
    if ahead.is_empty() { return }
    // The notes come first: what's in them but isn't there has to be older than the newest one, or that seems to be missing.
    let mut notes = about(home);
    for (old, new) in &ahead { if let Some(size) = notes.sizes.remove(&stamp(*old)) { notes.sizes.insert(stamp(*new), size); } }
    let noted = serde_json::to_vec_pretty(&notes).is_ok_and(|bytes| crate::disk::write(&home.join("about.json"), &bytes).is_ok());
    if noted { ahead.into_iter().all(|(old, new)| give(old, new).is_ok()); }
}

/// Takes away the copies that `too_many` says can go, and gives back which. One that's half gone never passes for a whole one.
fn thin(home: &Path, now: i64, days: u32) -> Vec<String> {
    let all: Vec<i64> = copies(home).iter().map(|copy| copy.at).collect();
    too_many(&all, believed(&all, now), days).into_iter().map(stamp).filter(|name| {
        let going = home.join(format!("{name}{HALF}"));
        fs::rename(home.join(name), &going).map(|()| { let _ = fs::remove_dir_all(&going); }).is_ok()
    }).collect()
}

/// The same when there's no room for a new copy, as old ones otherwise only go along with one. False if there was nothing to take away.
pub fn make_room(home: &Path, now: i64, days: u32) -> bool {
    clear_halves(home);
    !thin(home, now, days).is_empty()
}

/// What a crash or a shutdown left half done.
fn clear_halves(home: &Path) {
    for entry in fs::read_dir(home).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.strip_suffix(HALF).is_some_and(|name| read_stamp(name).is_some()) && entry.file_type().is_ok_and(|kind| kind.is_dir()) { let _ = fs::remove_dir_all(entry.path()); }
    }
}

#[derive(Clone)]
pub(crate) struct Found { pub below: PathBuf, pub size: u64, pub changed: SystemTime }

/// Every file below a folder. Links are left out, and so is what's only online and what can be made again. `shut` gets the folders that
/// Windows didn't show, or not all of.
pub(crate) fn walk(root: &Path, shut: &mut Vec<PathBuf>, stop: &Progress) -> Vec<Found> { walk_all(root, shut, &mut vec![], stop) }

/// The same, and `online` gets the files that are only online.
pub(crate) fn walk_all(root: &Path, shut: &mut Vec<PathBuf>, online: &mut Vec<Found>, stop: &Progress) -> Vec<Found> {
    let mut all = vec![];
    let mut left = vec![PathBuf::new()];
    while let Some(below) = left.pop() {
        if stop.stop.load(Relaxed) { break }
        let Ok(all_inside) = fs::read_dir(root.join(&below)) else { shut.push(below); continue };
        let mut whole = true;
        let inside: Vec<_> = all_inside.filter_map(|entry| { whole &= entry.is_ok(); entry.ok() }).collect();
        if !whole { shut.push(below.clone()) }
        if !below.as_os_str().is_empty() && inside.iter().any(|entry| entry.file_name() == "CACHEDIR.TAG") { continue }
        for entry in inside {
            let Ok(about) = entry.metadata() else { shut.push(below.clone()); continue };
            let below = below.join(entry.file_name());
            if crate::scan::elsewhere(&about) {
                if about.is_file() { online.push(Found { below, size: about.len(), changed: about.modified().unwrap_or(SystemTime::UNIX_EPOCH) }) }
                continue;
            }
            if about.is_dir() { if entry.file_name() != "node_modules" { left.push(below) } }
            // Half a file that a crash left while something went back isn't anyone's.
            else if entry.file_name() != "desktop.ini" && !entry.file_name().to_string_lossy().ends_with(FRESH) { all.push(Found { below, size: about.len(), changed: about.modified().unwrap_or(SystemTime::UNIX_EPOCH) }) }
        }
    }
    all.sort_by(|a, b| a.below.cmp(&b.below));
    all
}

/// Whether any of it is a link or only online. No copy has that, and from the cloud it would go everywhere.
fn has_elsewhere(path: &Path) -> bool {
    let Ok(about) = fs::symlink_metadata(path) else { return true };
    if crate::scan::elsewhere(&about) { return true }
    about.is_dir() && fs::read_dir(path).map_or(true, |mut all| all.any(|entry| entry.map_or(true, |entry| has_elsewhere(&entry.path()))))
}

/// How much is in there.
pub fn size(root: &Path) -> u64 { walk(root, &mut vec![], &Progress::default()).iter().map(|file| file.size).sum() }

/// Some drives only remember times to two seconds, a second or less. Which it is shows in the times from there: they're all whole ones.
/// Any more leeway than that, and a game that saves twice in a row has its second save taken for the first.
pub fn same_time(a: SystemTime, b: SystemTime) -> bool {
    let apart = a.duration_since(b).unwrap_or_else(|other| other.duration()).as_nanos();
    let whole = |at: SystemTime, step: u128| at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos().is_multiple_of(step);
    apart == 0 || [2_000_000_000, 1_000_000_000, 10_000_000, 1_000_000, 1000, 100].into_iter().any(|step| apart < step && (whole(a, step) || whole(b, step)))
}

fn is_copy_of(copy: &Path, file: &Found) -> bool {
    fs::symlink_metadata(copy).is_ok_and(|about| about.is_file() && about.len() == file.size && about.modified().is_ok_and(|at| same_time(at, file.changed)))
}

/// Where a file is until it's whole: beside where it goes. A name can't be longer than Windows allows because of that.
pub(crate) fn beside(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name.len() + FRESH.len() <= 255 {
        let mut whole = path.file_name().unwrap_or_default().to_owned();
        whole.push(FRESH);
        return path.with_file_name(whole);
    }
    // What's cut off counts in a number, so that two long names that begin the same don't meet.
    let mut sum = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&name, &mut sum);
    let short: String = name.chars().take(50).collect();
    path.with_file_name(format!("{short}{:016x}{FRESH}", std::hash::Hasher::finish(&sum)))
}

/// Copies one file, and makes sure that all of it arrived and that it didn't change on the way.
pub(crate) fn copy_file(from: &Path, to: &Path) -> io::Result<u64> {
    let before = fs::metadata(from)?;
    let done = fs::copy(from, to).and_then(|_| {
        // The file itself knows best how much of it there is.
        let written = fs::metadata(to)?.len();
        let after = fs::metadata(from)?;
        if written != before.len() || after.len() != before.len() || after.modified()? != before.modified()? {
            return Err(io::Error::other("it changed while it was copied"));
        }
        let mut free = fs::metadata(to)?.permissions();
        if free.readonly() {
            // Or its time couldn't be set, and nobody could clear it away later.
            #[allow(clippy::permissions_set_readonly_false)]
            free.set_readonly(false);
            fs::set_permissions(to, free)?;
        }
        let made = fs::File::options().write(true).open(to)?;
        made.set_modified(before.modified()?)?;
        // Later on only its size and time are looked at. So when the power goes, what's in it has to be there too.
        made.sync_all()?;
        Ok(written)
    });
    if done.is_err() { let _ = fs::remove_file(to); }
    done
}

pub(crate) fn is_full(why: &io::Error) -> bool { matches!(why.kind(), io::ErrorKind::StorageFull) || matches!(why.raw_os_error(), Some(39 | 112)) }

/// Each place in an item with the name of its folder in a copy.
pub(crate) fn labels(from: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut all: Vec<(String, PathBuf)> = vec![];
    for path in from {
        let name = folder_name(&path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
        let own = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") }).find(|own| !all.iter().any(|(other, _)| same_letters(other, own))).expect("there's always another number");
        all.push((own, path.clone()));
    }
    all
}

#[derive(Debug, Default, PartialEq)]
pub struct Done {
    /// Whether there's a new copy. There's none if nothing changed.
    pub new: bool,
    /// How many files couldn't be read.
    pub missed: u32,
    pub size: u64,
    pub copies: usize,
}

pub(crate) fn failed(why: io::Error) -> Trouble { if is_full(&why) { Trouble::Full } else { Trouble::Failed(why.to_string()) } }

/// Brings the copies of something up to date. `now` is by the clock on the wall, and `free` is the room on the drive. With `days` old
/// copies are thinned out, see `too_many`.
pub fn copy(from: &[PathBuf], home: &Path, now: i64, days: Option<u32>, free: Option<u64>, progress: &Progress) -> Result<Done, Trouble> {
    if is_same(from, home) { return Err(Trouble::Same) }
    let home = &really(home);
    // Not when someone's about to go back to one of them.
    if days.is_some() { redate(home, &copies(home), now, |old, new| fs::rename(home.join(stamp(old)), home.join(stamp(new)))) }
    let before = copies(home);
    let last = before.first().map(|copy| copy.path.clone());
    let mut missed = 0;
    let mut sources = vec![];
    let mut any = false;
    for (label, path) in labels(from) {
        let path = really(&path);
        let (mut shut, mut online) = (vec![], vec![]);
        let mut files = if path.is_dir() { walk_all(&path, &mut shut, &mut online, progress) } else { vec![] };
        missed += shut.len() as u32;
        // What nobody could look into just now is still in the last copy, and stays in the next.
        if !shut.is_empty() && let Some(last) = &last {
            let seen: HashSet<PathBuf> = files.iter().map(|file| file.below.clone()).collect();
            files.extend(walk(&last.join(&label), &mut vec![], progress).into_iter().filter(|file| !seen.contains(&file.below) && shut.iter().any(|at| file.below.starts_with(at))));
        }
        // What OneDrive took off this PC to make room is in the last copy just as it is, and stays in the next.
        if let Some(last) = &last {
            files.extend(online.into_iter().filter(|file| is_copy_of(&last.join(&label).join(&file.below), file)));
            files.sort_by(|a, b| a.below.cmp(&b.below));
        }
        any |= !files.is_empty();
        // What's gone from one of its places is still in the last copy, and stays in the next.
        let kept = last.as_ref().map(|last| last.join(&label)).filter(|kept| files.is_empty() && kept.is_dir());
        match kept {
            Some(kept) => sources.push((label, walk(&kept, &mut vec![], progress), kept)),
            None => sources.push((label, files, path)),
        }
    }
    if progress.stop.load(Relaxed) { return Err(Trouble::Failed("Stopped".into())) }
    if !any { return Err(if missed > 0 { Trouble::Missed(missed) } else { Trouble::Gone }) }
    let place = |copy: &Path, label: &str, file: &Found| copy.join(label).join(&file.below);
    let is_new = |label: &str, file: &Found| !last.as_ref().is_some_and(|last| is_copy_of(&place(last, label, file), file));
    let new: u64 = sources.iter().flat_map(|(label, files, _)| files.iter().filter(|file| is_new(label, file))).map(|file| file.size).sum();
    let size = sources.iter().flat_map(|(_, files, _)| files).map(|file| file.size).sum();
    let many: usize = sources.iter().map(|(_, files, _)| files.len()).sum();
    let changed = sources.iter().any(|(label, files, _)| files.iter().any(|file| is_new(label, file)));
    // Each place on its own, as they were gone through too: what's left out below a place isn't when it's the place itself.
    let places = |last: &PathBuf| fs::read_dir(last).into_iter().flatten().flatten().map(|entry| walk(&entry.path(), &mut vec![], progress).len()).sum::<usize>();
    let same_many = last.as_ref().is_some_and(|last| places(last) == many);
    if !changed && same_many { return Ok(Done { new: false, missed, size, copies: before.len() }) }
    if free.is_some_and(|free| free < new.saturating_add(SPARE)) { return Err(Trouble::Full) }

    fs::create_dir_all(home).map_err(failed)?;
    clear_halves(home);
    // When the clocks go back, this one still has to come after the last one.
    let at = now.max(before.first().map_or(i64::MIN, |last| last.at + 1));
    let name = stamp(at);
    let (half, whole) = (home.join(format!("{name}{HALF}")), home.join(&name));
    let mut fresh = 0;
    // Drives that can't give a file two names take each copy in full.
    let mut room = free.map(|free| free.saturating_sub(SPARE));
    let mut fill = || -> Result<(), Trouble> {
        for (label, files, root) in &sources {
            fs::create_dir_all(half.join(label)).map_err(failed)?;
            for file in files {
                if progress.stop.load(Relaxed) { return Err(Trouble::Failed("Stopped".into())) }
                let (from, to) = (root.join(&file.below), place(&half, label, file));
                if let Some(folder) = to.parent() { fs::create_dir_all(folder).map_err(failed)? }
                let old = last.as_ref().map(|last| place(last, label, file));
                let linked = old.as_ref().is_some_and(|old| is_copy_of(old, file) && fs::hard_link(old, &to).is_ok());
                progress.bytes.fetch_add(file.size, Relaxed);
                if linked { continue }
                // Nothing's brought back from the cloud for this.
                let from = match &old {
                    Some(old) if is_copy_of(old, file) && fs::symlink_metadata(&from).is_ok_and(|about| crate::scan::elsewhere(&about)) => old.clone(),
                    _ => from,
                };
                if room.is_some_and(|room| room < file.size) { return Err(Trouble::Full) }
                // A game may be saving right now.
                let copied = copy_file(&from, &to).or_else(|why| if is_full(&why) || fs::symlink_metadata(&from).is_err() { Err(why) } else { std::thread::sleep(Duration::from_millis(150)); copy_file(&from, &to) });
                match copied {
                    Ok(size) => {
                        room = room.map(|room| room.saturating_sub(size));
                        fresh += u64::from(is_new(label, file));
                    }
                    Err(why) if is_full(&why) => return Err(Trouble::Full),
                    Err(_) => {
                        missed += 1;
                        // Better the one from before than none.
                        if let Some(old) = old.filter(|old| old.is_file()) { let _ = fs::hard_link(&old, &to).or_else(|_| copy_file(&old, &to).map(|_| ())); }
                    }
                }
            }
        }
        Ok(())
    };
    let end = fill();
    if end.is_err() || fresh == 0 && (missed > 0 || many == 0) {
        let _ = fs::remove_dir_all(&half);
        end?;
        return if before.is_empty() { Err(Trouble::Missed(missed)) } else { Ok(Done { new: false, missed, size, copies: before.len() }) };
    }
    crate::disk::patiently(|| fs::rename(&half, &whole)).map_err(|why| { let _ = fs::remove_dir_all(&half); failed(why) })?;

    let mut notes = about(home);
    notes.from = labels(from);
    notes.sizes.insert(name, size);
    for gone in days.map(|days| thin(home, at, days)).unwrap_or_default() { notes.sizes.remove(&gone); }
    let _ = serde_json::to_vec_pretty(&notes).map(|bytes| crate::disk::write(&home.join("about.json"), &bytes));
    Ok(Done { new: true, missed, size, copies: copies(home).len() })
}

/// One of the places of something, and what was in it: each file below there, and where that is now.
pub(crate) struct Part { pub target: PathBuf, pub files: Vec<(Found, PathBuf)> }

/// Puts everything back the way it was in a copy. For a game, `away` gets what wasn't there yet: that has to go, but not for good.
/// A copy of how it is now has to be made before this.
pub fn restore(copy: &Path, from: &[PathBuf], away: Option<&mut dyn FnMut(&Path) -> Result<(), String>>) -> Result<u32, String> {
    // Thinned out meanwhile, or the drive is gone.
    if !copy.is_dir() { return Err("That copy can’t be read".into()) }
    let mut parts = vec![];
    for (label, target) in labels(from) {
        let root = really(copy).join(&label);
        if !root.is_dir() { continue }
        let mut shut = vec![];
        let files = walk(&root, &mut shut, &Progress::default());
        if !shut.is_empty() { return Err("That copy can’t be read".into()) }
        parts.push(Part { target, files: files.into_iter().map(|file| { let at = root.join(&file.below); (file, at) }).collect() });
    }
    put_back(&parts, away)
}

pub(crate) fn put_back(parts: &[Part], mut away: Option<&mut dyn FnMut(&Path) -> Result<(), String>>) -> Result<u32, String> {
    let mut back = 0;
    let real: Vec<PathBuf> = parts.iter().map(|part| really(&part.target)).collect();
    // How it is now was only copied as far as it's on this PC. So nothing's written over what's only online, and that's known before
    // anything changes.
    for (file, to) in parts.iter().zip(&real).flat_map(|(part, real)| part.files.iter().map(|(file, _)| (file, real.join(&file.below)))) {
        let online = fs::symlink_metadata(&to).is_ok_and(|about| !about.file_type().is_symlink() && crate::scan::elsewhere(&about));
        if online && !is_copy_of(&to, file) { return Err(format!("{} is only online", file.below.file_name().unwrap_or_default().to_string_lossy())) }
    }
    // Neither is a folder put back over a file, or a file over a folder. For a game what's in the way goes first, as it wasn't there then.
    // A folder that's a link by now is in the way too: what's behind it isn't in any copy.
    let mut blocks: Vec<PathBuf> = vec![];
    for (below, target, real) in parts.iter().zip(&real).flat_map(|(part, real)| part.files.iter().map(move |(file, _)| (&file.below, &part.target, real))) {
        let file = below.ancestors().skip(1).filter(|up| !up.as_os_str().is_empty()).find(|up| fs::symlink_metadata(real.join(up)).is_ok_and(|about| !about.is_dir()));
        if let Some(block) = file.or_else(|| real.join(below).is_dir().then_some(below)).map(|block| target.join(block)).filter(|block| !blocks.contains(block)) { blocks.push(block) }
    }
    for block in &blocks {
        let way = || format!("{} is in the way", block.file_name().unwrap_or_default().to_string_lossy());
        let is_link = fs::symlink_metadata(block).is_ok_and(|about| about.file_type().is_symlink());
        if away.is_none() || is_link || has_elsewhere(block) { return Err(way()) }
    }
    for block in &blocks { if let Some(away) = &mut away { away(block)?; back += 1 } }
    // Windows doesn't tell big letters in a name from small ones, and a game may write them another way now.
    let same_name = |path: &Path| path.to_string_lossy().to_lowercase();
    for (Part { target, files }, real) in parts.iter().zip(&real) {
        if files.is_empty() { continue }
        for (file, kept) in files {
            let to = real.join(&file.below);
            if is_copy_of(&to, file) { continue }
            let wrong = |why: io::Error| if is_full(&why) { "There isn’t enough room".to_owned() } else { format!("{} is in use", file.below.file_name().unwrap_or_default().to_string_lossy()) };
            if let Some(folder) = to.parent() { fs::create_dir_all(folder).map_err(wrong)? }
            // Beside it first, so there's never half a file.
            let fresh = beside(&to);
            copy_file(kept, &fresh).map_err(wrong)?;
            // The place it comes from may not have kept its time.
            let _ = fs::File::options().write(true).open(&fresh).and_then(|made| made.set_modified(file.changed));
            // Windows never replaces a file that's marked as read-only.
            if let Ok(about) = fs::metadata(&to) && about.permissions().readonly() {
                let mut free = about.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                free.set_readonly(false);
                let _ = fs::set_permissions(&to, free);
            }
            crate::disk::patiently(|| fs::rename(&fresh, &to)).map_err(|why| { let _ = fs::remove_file(&fresh); wrong(why) })?;
            back += 1;
        }
        if let Some(away) = &mut away {
            let then: HashSet<String> = files.iter().map(|(file, _)| same_name(&file.below)).collect();
            for file in walk(real, &mut vec![], &Progress::default()) {
                if !then.contains(&same_name(&file.below)) { away(&target.join(&file.below))?; back += 1 }
            }
        }
    }
    Ok(back)
}

/// Everything that's kept safe, and where.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept { pub items: Vec<Item> }

impl Kept {
    pub fn load(path: &Path) -> Option<Self> { crate::disk::load(path) }

    pub fn save(&self, path: &Path) -> Result<(), String> { crate::disk::write(path, &serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?) }

    pub fn add(&mut self, offer: &Offer) { self.add_beside(offer, |_| false) }

    /// The same, but not into a folder that's `taken` by the copies of something that isn't kept safe any more.
    pub fn add_beside(&mut self, offer: &Offer, taken: impl Fn(&str) -> bool) {
        if self.has(offer) { return }
        let name = folder_name(&offer.name);
        let folder = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") }).find(|own| !self.items.iter().any(|item| same_letters(&item.folder, own)) && !taken(own)).expect("there's always another number");
        self.items.push(Item { name: offer.name.clone(), app: offer.app, game: offer.game, from: offer.from.clone(), folder, sure: 0, waits: 0, trouble: None, copies: 0, size: offer.size });
    }

    pub fn has(&self, offer: &Offer) -> bool {
        self.items.iter().any(|item| offer.from.iter().all(|from| item.from.iter().any(|own| crate::steam::same(own, from))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{apart, scan::ONLINE};

    /// OneDrive makes room by taking files off the PC. They're no reason for a new copy, and aren't missing in the next one.
    #[test]
    fn what_is_only_online_by_now_stays_in_the_newest_copy() {
        type Way = fn(&[PathBuf], &Path, i64, Option<u32>, Option<u64>, &Progress) -> Result<Done, Trouble>;
        for (name, way) in [("whole", copy as Way), ("apart", apart::copy as Way)] {
            let home = std::env::temp_dir().join(format!("tidy-online-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&home);
            let (own, to) = (home.join("Photos"), home.join("copies"));
            fs::create_dir_all(&own).unwrap();
            let write = |file: &str, words: &str| fs::write(own.join(file), words).unwrap();
            let only_online = |file: &str, on: bool| {
                let mut may = fs::metadata(own.join(file)).unwrap().permissions();
                may.set_readonly(on);
                fs::set_permissions(own.join(file), may).unwrap();
            };
            let copy = |at: i64| way(std::slice::from_ref(&own), &to, at, Some(90), None, &Progress::default());
            let newest = |file: &str| {
                let folder = if name == "whole" { copies(&to).remove(0).path } else { to.join("Newest") };
                fs::read_to_string(folder.join("Photos").join(file)).ok()
            };
            write("a", "first");
            write("b", "second");
            assert!(copy(1_000_000).unwrap().new);
            ONLINE.set(true);
            only_online("a", true);
            assert!(!copy(1_000_100).unwrap().new, "{name}: nothing changed");
            write("b", "second, and longer");
            assert!(copy(1_000_200).unwrap().new);
            assert_eq!([newest("a"), newest("b")], [Some("first".into()), Some("second, and longer".into())], "{name}");
            // All of it, too.
            only_online("b", true);
            assert!(!copy(1_000_300).unwrap().new);
            // One that nobody ever had here isn't fetched, and one that's really gone goes.
            write("c", "never copied");
            only_online("c", true);
            only_online("a", false);
            fs::remove_file(own.join("a")).unwrap();
            assert!(copy(1_000_400).unwrap().new);
            assert_eq!([newest("a"), newest("b"), newest("c")], [None, Some("second, and longer".into()), None], "{name}");
            ONLINE.set(false);
            for file in ["b", "c"] { only_online(file, false) }
            fs::remove_dir_all(&home).unwrap();
        }
    }
}
