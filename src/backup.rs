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

/// The folder on the drive that all copies are in.
pub const PLACE: &str = "Tidy Backup";
const HALF: &str = ".partial";
const DAY: i64 = 86_400;
/// Always left free on the drive.
const SPARE: u64 = 512 << 20;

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
struct About {
    /// What each folder in a copy is a copy of.
    from: Vec<(String, PathBuf)>,
    sizes: HashMap<String, u64>,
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
    !known.is_empty() && !known.iter().any(|(_, old)| from.iter().any(|new| plain(old) == plain(new)))
}

/// Where something really is, also if a link leads there or a part of it isn't there yet.
fn really(path: &Path) -> PathBuf {
    path.ancestors().find_map(|up| Some(up.canonicalize().ok()?.join(path.strip_prefix(up).ok()?))).unwrap_or_else(|| path.to_owned())
}

fn about(home: &Path) -> About {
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

/// Takes away the copies that `too_many` says can go, and gives back which. One that's half gone never passes for a whole one.
fn thin(home: &Path, now: i64, days: u32) -> Vec<String> {
    let all: Vec<i64> = copies(home).iter().map(|copy| copy.at).collect();
    too_many(&all, now, days).into_iter().map(stamp).filter(|name| {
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

struct Found { below: PathBuf, size: u64, changed: SystemTime }

/// Every file below a folder. Links are left out, and so is what's only online and what can be made again. `shut` gets the folders that
/// Windows didn't show, or not all of.
fn walk(root: &Path, shut: &mut Vec<PathBuf>, stop: &Progress) -> Vec<Found> {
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
            if crate::scan::elsewhere(&about) { continue }
            let below = below.join(entry.file_name());
            if about.is_dir() { if entry.file_name() != "node_modules" { left.push(below) } }
            else if entry.file_name() != "desktop.ini" { all.push(Found { below, size: about.len(), changed: about.modified().unwrap_or(SystemTime::UNIX_EPOCH) }) }
        }
    }
    all.sort_by(|a, b| a.below.cmp(&b.below));
    all
}

/// How much is in there.
pub fn size(root: &Path) -> u64 { walk(root, &mut vec![], &Progress::default()).iter().map(|file| file.size).sum() }

/// Some drives only remember times to two seconds.
fn same_time(a: SystemTime, b: SystemTime) -> bool {
    a.duration_since(b).unwrap_or_else(|other| other.duration()) <= Duration::from_secs(2)
}

fn is_copy_of(copy: &Path, file: &Found) -> bool {
    fs::symlink_metadata(copy).is_ok_and(|about| about.is_file() && about.len() == file.size && about.modified().is_ok_and(|at| same_time(at, file.changed)))
}

/// Copies one file, and makes sure that all of it arrived and that it didn't change on the way.
fn copy_file(from: &Path, to: &Path) -> io::Result<u64> {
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

fn is_full(why: &io::Error) -> bool { matches!(why.kind(), io::ErrorKind::StorageFull) || matches!(why.raw_os_error(), Some(39 | 112)) }

/// Each place in an item with the name of its folder in a copy.
fn labels(from: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut all: Vec<(String, PathBuf)> = vec![];
    for path in from {
        let name = folder_name(&path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default());
        let own = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") }).find(|own| !all.iter().any(|(other, _)| other.eq_ignore_ascii_case(own))).expect("there's always another number");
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

/// Brings the copies of something up to date. `now` is by the clock on the wall, and `free` is the room on the drive. With `days` old
/// copies are thinned out, see `too_many`.
pub fn copy(from: &[PathBuf], home: &Path, now: i64, days: Option<u32>, free: Option<u64>, progress: &Progress) -> Result<Done, Trouble> {
    let failed = |why: io::Error| if is_full(&why) { Trouble::Full } else { Trouble::Failed(why.to_string()) };
    let place_of_all = really(home);
    if from.iter().map(|from| really(from)).any(|from| place_of_all.starts_with(&from) || from.starts_with(&place_of_all)) { return Err(Trouble::Same) }
    let before = copies(home);
    let last = before.first().map(|copy| copy.path.clone());
    let mut missed = 0;
    let mut sources = vec![];
    let mut any = false;
    for (label, path) in labels(from) {
        let mut shut = vec![];
        let mut files = if path.is_dir() { walk(&path, &mut shut, progress) } else { vec![] };
        missed += shut.len() as u32;
        // What nobody could look into just now is still in the last copy, and stays in the next.
        if !shut.is_empty() && let Some(last) = &last {
            let seen: HashSet<PathBuf> = files.iter().map(|file| file.below.clone()).collect();
            files.extend(walk(&last.join(&label), &mut vec![], progress).into_iter().filter(|file| !seen.contains(&file.below) && shut.iter().any(|at| file.below.starts_with(at))));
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
    let same_many = last.as_ref().is_some_and(|last| walk(last, &mut vec![], progress).len() == many);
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
                if room.is_some_and(|room| room < file.size) { return Err(Trouble::Full) }
                // A game may be saving right now.
                let copied = copy_file(&from, &to).or_else(|why| if is_full(&why) { Err(why) } else { std::thread::sleep(Duration::from_millis(150)); copy_file(&from, &to) });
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

/// Puts everything back the way it was in a copy. For a game, `away` gets what wasn't there yet: that has to go, but not for good.
/// A copy of how it is now has to be made before this.
pub fn restore(copy: &Path, from: &[PathBuf], mut away: Option<&mut dyn FnMut(&Path) -> Result<(), String>>) -> Result<u32, String> {
    let mut back = 0;
    // How it is now was only copied as far as it's on this PC. So nothing's written over what's only online, and that's known before
    // anything changes.
    for (label, target) in labels(from) {
        for file in walk(&copy.join(&label), &mut vec![], &Progress::default()) {
            let to = target.join(&file.below);
            let online = fs::symlink_metadata(&to).is_ok_and(|about| !about.file_type().is_symlink() && crate::scan::elsewhere(&about));
            if online && !is_copy_of(&to, &file) { return Err(format!("{} is only online", file.below.file_name().unwrap_or_default().to_string_lossy())) }
        }
    }
    // Windows doesn't tell big letters in a name from small ones, and a game may write them another way now.
    let same_name = |path: &Path| path.to_string_lossy().to_lowercase();
    for (label, target) in labels(from) {
        let root = copy.join(&label);
        if !root.is_dir() { continue }
        let mut shut = vec![];
        let files = walk(&root, &mut shut, &Progress::default());
        if !shut.is_empty() { return Err("That copy can’t be read".into()) }
        if files.is_empty() { continue }
        for file in &files {
            let to = target.join(&file.below);
            if is_copy_of(&to, file) { continue }
            let wrong = |why: io::Error| if is_full(&why) { "There isn’t enough room".to_owned() } else { format!("{} is in use", file.below.file_name().unwrap_or_default().to_string_lossy()) };
            if let Some(folder) = to.parent() { fs::create_dir_all(folder).map_err(wrong)? }
            // Beside it first, so there's never half a file.
            let mut name = to.file_name().unwrap_or_default().to_owned();
            name.push(".tidy-new");
            let fresh = to.with_file_name(name);
            copy_file(&root.join(&file.below), &fresh).map_err(wrong)?;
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
            let then: HashSet<String> = files.iter().map(|file| same_name(&file.below)).collect();
            for file in walk(&target, &mut vec![], &Progress::default()) {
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
        let folder = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} {n}") }).find(|own| !self.items.iter().any(|item| item.folder.eq_ignore_ascii_case(own)) && !taken(own)).expect("there's always another number");
        self.items.push(Item { name: offer.name.clone(), app: offer.app, game: offer.game, from: offer.from.clone(), folder, sure: 0, trouble: None, copies: 0, size: offer.size });
    }

    pub fn has(&self, offer: &Offer) -> bool {
        self.items.iter().any(|item| offer.from.iter().all(|from| item.from.iter().any(|own| crate::steam::same(own, from))))
    }
}
