//! Copies in a place where a file can't have two names, as in the cloud. There every copy in full would take its room again, and would
//! have to be sent again. So the newest one is whole, in `Newest`, for anyone to open from anywhere. What changes or goes after that
//! moves to `Older`, below the time of the last copy that it was in. `Lists` says what was in each copy.
//!
//! How a file was in a copy: as it's in `Older` below the time of that copy, or else of the next one after it that has it there, or
//! else as it's in `Newest`. That holds by the way it's written, whatever the place makes of the times of files. A copy only counts
//! once it has its list, which comes last.

use crate::{
    backup::{self, About, Copy, Done, Found, Part, SPARE, Trouble, about, believed, beside, copy_file, failed, is_full, is_same, labels, read_stamp, really, redate, stamp, too_many, walk_all},
    disk,
    scan::Progress,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
    time::{Duration, SystemTime},
};

const NEWEST: &str = "Newest";
const OLDER: &str = "Older";
const LISTS: &str = "Lists";
/// What a copy that's being made puts into `Newest`. It goes once that has its list.
const UNFINISHED: &str = "Unfinished.json";

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    /// Which place it's from, by the name of its folder in here.
    label: String,
    /// Below that, with `/` between the folders.
    below: String,
    size: u64,
    /// When it was changed, in milliseconds since 1970.
    changed: u64,
}

impl Entry {
    fn of(label: &str, file: &Found) -> Option<Self> {
        let below: Option<Vec<&str>> = file.below.iter().map(|part| part.to_str()).collect();
        let changed = file.changed.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        Some(Self { label: label.into(), below: below?.join("/"), size: file.size, changed })
    }

    fn at(&self) -> PathBuf { Path::new(&self.label).join(&self.below) }

    /// Windows doesn't tell big letters in a name from small ones.
    fn key(&self) -> String { format!("{}/{}", self.label, self.below).to_lowercase() }

    fn time(&self) -> SystemTime { SystemTime::UNIX_EPOCH + Duration::from_millis(self.changed) }

    fn is_as(&self, other: &Self) -> bool { self.size == other.size && self.changed == other.changed }

    /// Nothing in a list may lead anywhere else.
    fn is_fine(&self) -> bool {
        self.at().components().all(|part| matches!(part, std::path::Component::Normal(_)))
    }
}

fn list_of(home: &Path, at: i64) -> PathBuf { home.join(LISTS).join(format!("{}.json", stamp(at))) }

fn list(home: &Path, at: i64) -> Option<Vec<Entry>> {
    let bytes = disk::patiently(|| fs::read(list_of(home, at))).ok()?;
    serde_json::from_slice(&bytes).ok().filter(|all: &Vec<Entry>| all.iter().all(Entry::is_fine))
}

/// The times of what's in a folder, the newest first.
fn times(folder: &Path, end: &str) -> Vec<i64> {
    let mut all: Vec<i64> = fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| read_stamp(entry.file_name().to_str()?.strip_suffix(end)?)).collect();
    all.sort_by_key(|at| std::cmp::Reverse(*at));
    all
}

/// The copies in a folder, newest first.
pub fn copies(home: &Path) -> Vec<Copy> {
    let sizes = about(home).sizes;
    times(&home.join(LISTS), ".json").into_iter().enumerate().map(|(n, at)| {
        let name = stamp(at);
        Copy { at, size: sizes.get(&name).copied().unwrap_or(0), path: if n == 0 { home.join(NEWEST) } else { home.join(OLDER).join(name) } }
    }).collect()
}

/// A file moves, with the folders it needs. What it leaves empty goes, as far up as `root`.
fn shift(from: &Path, to: &Path, root: &Path) -> std::io::Result<()> {
    if let Some(folder) = to.parent() { fs::create_dir_all(folder)? }
    disk::patiently(|| fs::rename(from, to))?;
    leave(from, root);
    Ok(())
}

fn leave(from: &Path, root: &Path) {
    // Only empty ones can be taken away like this.
    for folder in from.ancestors().skip(1).take_while(|folder| *folder != root) { if fs::remove_dir(folder).is_err() { break } }
}

/// Every file below a folder, also those that are only online by now. All of them or none: what's not in here may be thrown away with the
/// folder, and a cloud can fail to answer for a moment.
fn every(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let (mut all, mut left) = (vec![], vec![PathBuf::new()]);
    while let Some(below) = left.pop() {
        for entry in fs::read_dir(root.join(&below))? {
            let entry = entry?;
            let below = below.join(entry.file_name());
            if entry.file_type()?.is_dir() { left.push(below) } else { all.push(below) }
        }
    }
    Ok(all)
}

/// A folder may have come where a file was, or the other way round. What's in the way isn't in any copy by then.
fn make_way(to: &Path, newest: &Path) -> std::io::Result<()> {
    if to.is_dir() { fs::remove_dir_all(to)? }
    if let Some(file) = to.ancestors().skip(1).take_while(|up| *up != newest).find(|up| up.is_file()) { fs::remove_file(file)? }
    Ok(())
}

/// A copy that never got its list, as the power went: what it had put into `Newest` goes, what it had moved out comes back, and that's the
/// last copy again.
fn undo(home: &Path, last: Option<i64>, known: &HashMap<String, Entry>) -> std::io::Result<()> {
    let newest = home.join(NEWEST);
    let put: Option<Vec<Entry>> = fs::read(home.join(UNFINISHED)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    for entry in put.iter().flatten().filter(|entry| entry.is_fine() && !known.contains_key(&entry.key())) {
        let at = newest.join(entry.at());
        for file in [beside(&at), at] { if file.is_file() { fs::remove_file(&file)?; leave(&file, &newest) } }
    }
    let aside = last.map(|last| home.join(OLDER).join(stamp(last))).filter(|aside| aside.is_dir());
    if let Some(aside) = aside {
        for below in every(&aside)? {
            let to = newest.join(&below);
            make_way(&to, &newest)?;
            shift(&aside.join(&below), &to, &aside)?;
        }
        fs::remove_dir_all(&aside)?;
    }
    let _ = fs::remove_file(home.join(UNFINISHED));
    Ok(())
}

/// What's noted about the copies. Without notes everything that's there counts as known, so nothing goes for the lack of them.
fn notes(home: &Path) -> About {
    let mut notes = about(home);
    if notes.sizes.is_empty() { notes.sizes = times(&home.join(LISTS), ".json").into_iter().chain(times(&home.join(OLDER), "")).map(|at| (stamp(at), 0)).collect() }
    notes
}

fn note(home: &Path, notes: &About) -> bool { serde_json::to_vec_pretty(notes).is_ok_and(|bytes| disk::write(&home.join("about.json"), &bytes).is_ok()) }

/// Whether there were copies that don't show now, as a cloud that's being set up again brings its folders one after the other. The newest
/// one is always in the notes, so without its list the place isn't whole yet.
fn is_half_there(home: &Path) -> bool {
    let newest = times(&home.join(LISTS), ".json").first().copied();
    about(home).sizes.keys().filter_map(|name| read_stamp(name)).any(|at| newest.is_none_or(|newest| at > newest)) || newest.is_none() && !times(&home.join(OLDER), "").is_empty()
}

/// Takes away the copies that can go. What an older one still needs of them moves on to that one.
fn thin(home: &Path, now: i64, days: u32) -> Vec<String> {
    let all: Vec<i64> = times(&home.join(LISTS), ".json");
    let old = too_many(&all, believed(&all, now), days);
    // They leave the notes first. One that's in there but has no list isn't gone: the place just doesn't show its list yet.
    let mut notes = notes(home);
    let known = old.iter().filter_map(|at| Some((stamp(*at), notes.sizes.remove(&stamp(*at))?))).collect::<Vec<_>>();
    if !note(home, &notes) { return vec![] }
    let gone: Vec<i64> = old.into_iter().filter(|at| fs::remove_file(list_of(home, *at)).is_ok()).collect();
    if gone.len() < known.len() {
        notes.sizes.extend(known.into_iter().filter(|(name, _)| !gone.iter().any(|at| stamp(*at) == *name)));
        note(home, &notes);
    }
    let mut left = times(&home.join(LISTS), ".json");
    left.extend(times(&home.join(OLDER), "").into_iter().filter(|at| !left.contains(at) && notes.sizes.contains_key(&stamp(*at))).collect::<Vec<_>>());
    left.sort_by_key(|at| std::cmp::Reverse(*at));
    // Also what's left of one that was going when the power went.
    // The older one of two comes first: when both have a file, that's the one an even older copy means.
    for at in times(&home.join(OLDER), "").into_iter().rev().filter(|at| !left.contains(at)) {
        let folder = home.join(OLDER).join(stamp(at));
        if let Some(older) = left.iter().find(|other| **other < at) {
            // Without its list nobody knows what it needs, so then everything stays.
            let Some(needs) = list(home, *older) else { continue };
            let needs: HashSet<String> = needs.iter().map(Entry::key).collect();
            let to = home.join(OLDER).join(stamp(*older));
            let Ok(all) = every(&folder) else { continue };
            let whole = all.into_iter().all(|below| {
                let key = below.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/").to_lowercase();
                !needs.contains(&key) || to.join(&below).exists() || shift(&folder.join(&below), &to.join(&below), &folder).is_ok()
            });
            if !whole { continue }
        }
        let _ = fs::remove_dir_all(&folder);
    }
    gone.into_iter().map(stamp).collect()
}

/// When there's no room for a new copy, as old ones otherwise only go along with one. False if there was nothing to take away.
pub fn make_room(home: &Path, now: i64, days: u32) -> bool { !thin(home, now, days).is_empty() }

/// A copy gets another time. Its list first: what's in `Older` then still counts for it, as the next one after it.
fn give(home: &Path, old: i64, new: i64) -> std::io::Result<()> {
    disk::patiently(|| fs::rename(list_of(home, old), list_of(home, new)))?;
    let older = home.join(OLDER).join(stamp(old));
    if older.is_dir() { disk::patiently(|| fs::rename(&older, home.join(OLDER).join(stamp(new))))? }
    Ok(())
}

/// Brings the copies of something up to date, as `backup::copy` does.
pub fn copy(from: &[PathBuf], home: &Path, now: i64, days: Option<u32>, free: Option<u64>, progress: &Progress) -> Result<Done, Trouble> {
    if is_same(from, home) { return Err(Trouble::Same) }
    let home = &really(home);
    let unread = || Trouble::Failed("The older copies can’t be read".into());
    if is_half_there(home) { return Err(unread()) }
    // Not when someone's about to go back to one of them.
    if days.is_some() { redate(home, &copies(home), now, |old, new| give(home, old, new)) }
    let before = copies(home);
    let last = before.first().map(|copy| copy.at);
    let known = match last {
        // The place may not be there for a moment. A new copy without this would leave the older ones with holes.
        Some(at) => list(home, at).ok_or_else(unread)?,
        None => vec![],
    };
    let known: HashMap<String, Entry> = known.into_iter().map(|entry| (entry.key(), entry)).collect();
    undo(home, last, &known).map_err(failed)?;
    let mut missed = 0;
    // What the new copy has, and where that is if it isn't just what the last one has.
    let mut all: HashMap<String, (Entry, Option<PathBuf>)> = HashMap::new();
    let mut any = false;
    for (label, path) in labels(from) {
        let path = really(&path);
        let (mut shut, mut online) = (vec![], vec![]);
        let files = if path.is_dir() { walk_all(&path, &mut shut, &mut online, progress) } else { vec![] };
        missed += shut.len() as u32;
        // What OneDrive took off this PC to make room is in the last copy just as it is, and stays in the next.
        let online: Vec<&Entry> = online.iter().filter_map(|file| { let entry = Entry::of(&label, file)?; known.get(&entry.key()).filter(|old| old.is_as(&entry)) }).collect();
        let none = files.is_empty() && online.is_empty();
        any |= !none;
        all.extend(online.into_iter().map(|entry| (entry.key(), (entry.clone(), None))));
        // What nobody could look into just now, or what's gone as a whole, is still in the last copy and stays in the next.
        for (key, entry) in known.iter().filter(|(_, entry)| entry.label == label) {
            if none || shut.iter().any(|at| Path::new(&entry.below).starts_with(at)) { all.insert(key.clone(), (entry.clone(), None)); }
        }
        for file in &files {
            let Some(entry) = Entry::of(&label, file) else { missed += 1; continue };
            all.insert(entry.key(), (entry, Some(path.join(&file.below))));
        }
    }
    if progress.stop.load(Relaxed) { return Err(Trouble::Failed("Stopped".into())) }
    if !any { return Err(if missed > 0 { Trouble::Missed(missed) } else { Trouble::Gone }) }

    let newest = home.join(NEWEST);
    let aside = last.map(|at| home.join(OLDER).join(stamp(at)));
    let holds = |key: &str, entry: &Entry| known.get(key).is_some_and(|old| old.is_as(entry))
        && fs::symlink_metadata(newest.join(entry.at())).is_ok_and(|about| about.is_file() && about.len() == entry.size);
    let mut new: Vec<(String, Entry, PathBuf)> = all.iter().filter_map(|(key, (entry, from))| Some((key.clone(), entry.clone(), from.clone()?))).filter(|(key, entry, _)| !holds(key, entry)).collect();
    new.sort_by(|a, b| a.0.cmp(&b.0));
    let gone: Vec<Entry> = known.iter().filter(|(key, _)| !all.contains_key(*key)).map(|(_, entry)| entry.clone()).collect();
    let size = |all: &HashMap<String, (Entry, Option<PathBuf>)>| all.values().map(|(entry, _)| entry.size).sum();
    if new.is_empty() && gone.is_empty() { return Ok(Done { new: false, missed, size: size(&all), copies: before.len() }) }
    if free.is_some_and(|free| free < new.iter().map(|(_, entry, _)| entry.size).sum::<u64>().saturating_add(SPARE)) { return Err(Trouble::Full) }

    fs::create_dir_all(&newest).map_err(failed)?;
    let put: Vec<&Entry> = new.iter().map(|(_, entry, _)| entry).collect();
    disk::write(&home.join(UNFINISHED), &serde_json::to_vec(&put).map_err(|why| Trouble::Failed(why.to_string()))?).map_err(Trouble::Failed)?;
    // What the last copy has stays with it. Anything else in there isn't in any copy.
    let put_aside = |entry: &Entry| -> std::io::Result<()> {
        let here = newest.join(entry.at());
        if !here.is_file() { return Ok(()) }
        match aside.as_ref().map(|aside| aside.join(entry.at())).filter(|to| known.contains_key(&entry.key()) && !to.exists()) {
            Some(to) => shift(&here, &to, &newest),
            None => disk::patiently(|| fs::remove_file(&here)).map(|()| leave(&here, &newest)),
        }
    };
    // Those first, as a folder may be called now what a file was called before.
    for entry in &gone { put_aside(entry).map_err(failed)?; }
    let mut fresh = 0;
    let mut late = 0;
    for (key, entry, source) in new {
        if progress.stop.load(Relaxed) { return Err(Trouble::Failed("Stopped".into())) }
        let to = newest.join(entry.at());
        let half = beside(&to);
        make_way(&to, &newest).map_err(failed)?;
        if let Some(folder) = to.parent() { fs::create_dir_all(folder).map_err(failed)? }
        // If it changes after this then it's copied again next time.
        let changed = fs::metadata(&source).and_then(|about| about.modified()).map_or(entry.changed, |at| at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64);
        // A game may be saving right now.
        let copied = copy_file(&source, &half).or_else(|why| if is_full(&why) || fs::symlink_metadata(&source).is_err() { Err(why) } else { std::thread::sleep(Duration::from_millis(150)); copy_file(&source, &half) });
        progress.bytes.fetch_add(entry.size, Relaxed);
        match copied {
            Ok(size) => {
                let placed = put_aside(&entry).and_then(|()| {
                    if let Some(folder) = to.parent() { fs::create_dir_all(folder)? }
                    disk::patiently(|| fs::rename(&half, &to))
                });
                if let Err(why) = placed { let _ = fs::remove_file(&half); return Err(failed(why)) }
                if let Some((own, _)) = all.get_mut(&key) { (own.size, own.changed) = (size, changed); }
                fresh += 1;
            }
            Err(why) if is_full(&why) => return Err(Trouble::Full),
            Err(_) => {
                missed += 1;
                late += 1;
                leave(&half, &newest);
                // Better the one from before than none.
                match known.get(&key) { Some(old) => { all.insert(key, (old.clone(), None)); } None => { all.remove(&key); } }
            }
        }
    }
    let finished = || { let _ = fs::remove_file(home.join(UNFINISHED)); };
    if fresh == 0 && late > 0 && gone.is_empty() {
        finished();
        return if before.is_empty() { Err(Trouble::Missed(missed)) } else { Ok(Done { new: false, missed, size: size(&all), copies: before.len() }) };
    }
    // When the clocks go back, this one still has to come after the last one.
    let at = now.max(last.map_or(i64::MIN, |last| last + 1));
    let mut list: Vec<&Entry> = all.values().map(|(entry, _)| entry).collect();
    list.sort_by(|a, b| (&a.label, &a.below).cmp(&(&b.label, &b.below)));
    disk::write(&list_of(home, at), &serde_json::to_vec(&list).map_err(|why| Trouble::Failed(why.to_string()))?).map_err(Trouble::Failed)?;
    finished();

    let mut notes = notes(home);
    (notes.from, _) = (labels(from), notes.sizes.insert(stamp(at), size(&all)));
    if note(home, &notes) && let Some(days) = days { thin(home, at, days); }
    Ok(Done { new: true, missed, size: size(&all), copies: copies(home).len() })
}

/// Puts everything back the way it was in the copy of that time, as `backup::restore` does. If any of it is missing nothing changes.
pub fn restore(home: &Path, at: i64, from: &[PathBuf], away: Option<&mut dyn FnMut(&Path) -> Result<(), String>>) -> Result<u32, String> {
    let home = &really(home);
    let list = list(home, at).ok_or("That copy can’t be read")?;
    let mut later: Vec<PathBuf> = times(&home.join(OLDER), "").into_iter().filter(|other| *other >= at).map(|at| home.join(OLDER).join(stamp(at))).collect();
    later.reverse();
    later.push(home.join(NEWEST));
    let mut parts = vec![];
    for (label, target) in labels(from) {
        let files = list.iter().filter(|entry| entry.label == label).map(|entry| {
            let kept = later.iter().map(|folder| folder.join(entry.at())).find(|path| path.is_file()).filter(|path| fs::metadata(path).is_ok_and(|about| about.len() == entry.size));
            let kept = kept.ok_or_else(|| format!("{} is missing from that copy", entry.at().file_name().unwrap_or_default().to_string_lossy()))?;
            Ok((Found { below: entry.below.split('/').collect(), size: entry.size, changed: entry.time() }, kept))
        }).collect::<Result<Vec<_>, String>>()?;
        parts.push(Part { target, files });
    }
    backup::put_back(&parts, away)
}
