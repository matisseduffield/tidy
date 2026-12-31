//! What grew: how big the folders were on other days, and what's different now. Only names of folders and their sizes are kept.

use crate::{disk, scan::Drive};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, path::Path, sync::Arc};

const DAY: u64 = 86_400;
const HOUR: u64 = 3600;
/// Smaller folders aren't remembered.
const SMALL: u64 = 50 << 20;
const MOST: usize = 3000;
/// What's less than this isn't worth telling.
const WORTH: u64 = 100 << 20;

/// How big the folders were at one time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Day {
    pub at: u64,
    /// Of the whole drive.
    pub used: u64,
    pub sizes: HashMap<Arc<str>, u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grown {
    /// The names below the drive.
    pub parts: Vec<String>,
    /// None if it's gone, or too small to be known.
    pub at: Option<usize>,
    /// Less than nothing if it shrank.
    pub by: i64,
    /// It wasn't there, or was too small to be remembered.
    pub new: bool,
}

pub fn today(drive: &Drive, now: u64, used: u64) -> Day {
    let mut big: Vec<(usize, u64)> = drive.folders.iter().enumerate().skip(1).map(|(at, folder)| (at, folder.total())).filter(|(_, size)| *size >= SMALL).collect();
    big.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    big.truncate(MOST);
    Day { at: now, used, sizes: big.into_iter().map(|(at, size)| (drive.parts(at).join("/").into(), size)).collect() }
}

/// Adds one, unless there's one from the same day, and lets go of what's too old or too close together.
pub fn add(days: &mut Vec<Day>, new: Day) {
    let now = new.at;
    days.sort_by_key(|day| day.at);
    let past: Vec<i64> = [now].into_iter().chain(days.iter().rev().map(|day| day.at).filter(|at| *at <= now)).map(|at| at as i64).collect();
    // As with copies, one wrong date takes nothing away: a clock that jumped is only believed after a week.
    let believed = crate::backup::believed(&past, now as i64) as u64;
    let sure = past.last().is_some_and(|first| now as i64 - first >= 7 * DAY as i64);
    // One from the future is from a clock that was wrong.
    days.retain(|day| if day.at > now { !sure } else { believed.saturating_sub(day.at) < 100 * DAY });
    if past.get(1).is_some_and(|last| now as i64 - last < 20 * HOUR as i64) { return }
    days.push(new);
    days.sort_by_key(|day| day.at);
    let mut last = 0;
    days.retain(|day| {
        let stays = believed.saturating_sub(day.at) < 10 * DAY || day.at - last >= 5 * DAY;
        if stays { last = day.at }
        stays
    });
}

/// The one to compare with: from this many days ago, or the oldest there is if it doesn't go back that far.
pub fn since(days: &[Day], many: u64, now: u64) -> Option<&Day> {
    let old = days.iter().filter(|day| now.saturating_sub(day.at) + 12 * HOUR >= many * DAY).max_by_key(|day| day.at);
    old.or_else(|| days.iter().min_by_key(|day| day.at)).filter(|day| now.saturating_sub(day.at) >= HOUR)
}

/// What grew or shrank since then, what grew most first. Of folders in each other it's the one that says most about where it is.
pub fn compare(drive: &Drive, then: &Day) -> Vec<Grown> {
    // The least that's remembered of that day. Something that isn't in there was smaller, but nobody knows how much.
    let least = if then.sizes.len() >= MOST { then.sizes.values().copied().min().unwrap_or(0) } else { 0 };
    // Folders that aren't there any more are only known from that day.
    let mut before: HashMap<&str, Vec<&str>> = HashMap::new();
    for place in then.sizes.keys() {
        let (above, name) = place.rsplit_once('/').unwrap_or(("", place));
        before.entry(above).or_default().push(name);
    }
    let below = |place: &str, at: Option<usize>| -> Vec<(String, Option<usize>)> {
        let inside = at.map(|at| &drive.folders[at].inside[..]).unwrap_or_default();
        let mut names: Vec<(String, Option<usize>)> = inside.iter().map(|&at| (drive.folders[at].name.clone(), Some(at))).collect();
        let known: HashSet<String> = names.iter().map(|(name, _)| name.clone()).collect();
        names.extend(before.get(place).into_iter().flatten().filter(|name| !known.contains(**name)).map(|name| ((*name).to_owned(), None)));
        names.into_iter().map(|(name, at)| (if place.is_empty() { name } else { format!("{place}/{name}") }, at)).collect()
    };
    let mut found = vec![];
    for way in [1, -1] {
        let by = |place: &str, at: Option<usize>| {
            let then = then.sizes.get(place).copied();
            // A folder that's in neither says nothing.
            let now = at.map_or(0, |at| drive.folders[at].total());
            way * (now as i64 - then.unwrap_or(least.min(now)) as i64)
        };
        // Goes on down even where there's no difference: one folder may have grown by what another one lost.
        fn explain(place: String, at: Option<usize>, below: &dyn Fn(&str, Option<usize>) -> Vec<(String, Option<usize>)>, by: &dyn Fn(&str, Option<usize>) -> i64, then: &Day, drive: &Drive) -> Vec<Grown> {
            let big = |place: &str, at: Option<usize>| at.map_or(0, |at| drive.folders[at].total()).max(then.sizes.get(place).copied().unwrap_or(0)) >= WORTH;
            let parts: Vec<String> = place.split('/').map(str::to_owned).collect();
            let (much, new) = (by(&place, at), !then.sizes.contains_key(&*place));
            let mut deeper = vec![];
            // What's new or gone is told as a whole, and so is a game.
            if !new && at.is_some() && !crate::kinds::is_one_game(&parts) {
                for (place, at) in below(&place, at).into_iter().filter(|(place, at)| big(place, *at)) { deeper.extend(explain(place, at, below, by, then, drive)) }
            }
            let known: i64 = deeper.iter().fold(0, |sum: i64, grown: &Grown| sum.saturating_add(grown.by.saturating_abs()));
            if much >= WORTH as i64 && known.saturating_mul(10) < much.saturating_mul(8) { vec![Grown { parts, at, by: much, new }] } else { deeper }
        }
        for (place, at) in below("", Some(0)) {
            found.extend(explain(place, at, &below, &by, then, drive).into_iter().map(|grown| Grown { by: way * grown.by, ..grown }));
        }
    }
    found.sort_by(|a, b| b.by.cmp(&a.by).then_with(|| a.parts.cmp(&b.parts)));
    found
}

fn file(folder: &Path, letter: char) -> std::path::PathBuf { folder.join(format!("sizes-{letter}.json")) }

pub fn load(folder: &Path, letter: char) -> Vec<Day> {
    let mut days: Vec<Day> = disk::load(&file(folder, letter)).unwrap_or_default();
    // It's mostly the same folders every day, so each name is only kept once.
    let mut names: HashSet<Arc<str>> = HashSet::new();
    for day in &mut days {
        day.sizes = std::mem::take(&mut day.sizes).into_iter().map(|(name, size)| {
            let name = names.get(&name).cloned().unwrap_or_else(|| { names.insert(name.clone()); name });
            (name, size)
        }).collect();
    }
    days
}

pub fn save(folder: &Path, letter: char, days: &[Day]) -> Result<(), String> {
    disk::write(&file(folder, letter), &serde_json::to_vec(days).map_err(|e| e.to_string())?)
}

/// Everything that's remembered, of every drive.
pub fn forget(folder: &Path) {
    for letter in 'A'..='Z' { let _ = std::fs::remove_file(file(folder, letter)); }
}
