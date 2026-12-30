//! Finding files by what someone types: parts of a name, an ending, a size or an age.

use crate::{kinds::{self, Kind}, listing, scan::{Drive, Held}, tiles};
use std::{collections::HashMap, path::{Path, PathBuf}};

const DAY: u64 = 86_400;

/// What was typed, taken apart. Everything in it has to be true.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wish {
    pub words: Vec<String>,
    /// What may not be in it: `-old`.
    pub without: Vec<String>,
    /// Any of these: `.mp4 .mkv`.
    pub endings: Vec<String>,
    pub over: Option<u64>,
    pub under: Option<u64>,
    pub before: Option<u64>,
    pub after: Option<u64>,
}

impl Wish {
    pub fn of(typed: &str, now: u64) -> Self {
        // Signs may be written right against what follows, and a number against its unit.
        let typed = typed.to_lowercase().replace('>', " over ").replace('<', " under ").replace(" than ", " ");
        let parts: Vec<&str> = typed.split_whitespace().collect();
        let mut wish = Self::default();
        let mut at = 0;
        while let Some(part) = parts.get(at) {
            let rest = &parts[at + 1..];
            let size = || amount(rest, |unit| Some(match unit { "kb" | "k" => 1 << 10, "mb" | "m" => 1 << 20, "gb" | "g" => 1 << 30, "tb" | "t" => 1 << 40, _ => return None }));
            let ago = || amount(rest, |unit| Some(DAY * match unit.trim_end_matches('s') { "day" | "d" => 1, "week" | "w" => 7, "month" => 30, "year" | "y" => 365, _ => return None }));
            let year = || rest.first().and_then(|year| year.parse().ok()).filter(|year| (1980..2200).contains(year)).map(|year: i64| (start(year), 1));
            let mut used = 0;
            match *part {
                "over" | "bigger" | "larger" => if let Some((size, many)) = size() { (wish.over, used) = (Some(size), many) },
                "under" | "smaller" => if let Some((size, many)) = size() { (wish.under, used) = (Some(size), many) },
                "older" => if let Some((ago, many)) = ago() { (wish.before, used) = (Some(now.saturating_sub(ago)), many) },
                "newer" => if let Some((ago, many)) = ago() { (wish.after, used) = (Some(now.saturating_sub(ago)), many) },
                "before" => if let Some((at, many)) = year() { (wish.before, used) = (Some(at), many) },
                "after" | "since" => if let Some((_, many)) = year() {
                    // After a year means once it's over, since a year means from its start.
                    let next = rest[0].parse::<i64>().unwrap_or_default() + i64::from(*part == "after");
                    (wish.after, used) = (Some(start(next)), many);
                },
                _ => {}
            }
            if used == 0 {
                match part.strip_prefix('-').filter(|rest| !rest.is_empty()) {
                    Some(not) => wish.without.push(not.into()),
                    None => match part.trim_start_matches('*').strip_prefix('.') {
                        Some(end) if !end.is_empty() && !end.contains('.') => wish.endings.push(end.into()),
                        _ => wish.words.push((*part).into()),
                    },
                }
            }
            at += 1 + used;
        }
        wish
    }

    /// `place` is where it is, in small letters.
    pub fn fits(&self, file: &Held, place: &str) -> bool {
        if self.over.is_some_and(|least| file.size < least) || self.under.is_some_and(|most| file.size > most) { return false }
        if self.before.is_some_and(|at| file.changed >= at) || self.after.is_some_and(|at| file.changed < at) { return false }
        // Without a date nothing is known about its age.
        if file.changed == 0 && (self.before.is_some() || self.after.is_some()) { return false }
        let name = file.name.to_lowercase();
        let has = |word: &String| name.contains(word.as_str()) || place.contains(word.as_str());
        (self.endings.is_empty() || self.endings.contains(&kinds::ending(&file.name))) && self.words.iter().all(has) && !self.without.iter().any(has)
    }
}

/// The number and its unit at the start, written together or not, and how many words that took.
fn amount(parts: &[&str], unit: impl Fn(&str) -> Option<u64>) -> Option<(u64, usize)> {
    let first = parts.first()?;
    let end = first.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(first.len());
    let many: f64 = if *first == "a" { 1.0 } else { first[..end].replace(',', ".").parse().ok()? };
    let (unit, used) = if end < first.len() && *first != "a" { (unit(&first[end..])?, 1) } else { (unit(parts.get(1)?)?, 2) };
    Some(((many * unit as f64) as u64, used))
}

/// When a year begins, in seconds since 1970.
fn start(year: i64) -> u64 {
    let before = year - 1;
    let days = 365 * (year - 1970) + (before / 4 - before / 100 + before / 400) - (1969 / 4 - 1969 / 100 + 1969 / 400);
    days.max(0) as u64 * DAY
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order { #[default] Size, Oldest, Name }

/// Where a file is: its folder, and which one it is in there.
pub type Spot = (usize, usize);

/// What a file counts as, by where it is and what it's called.
pub fn kind(drive: &Drive, (at, file): Spot) -> Kind {
    kinds::of_folder(&drive.parts(at)).unwrap_or_else(|| kinds::of_file(&drive.folders[at].files[file].name))
}

/// Every listed file that fits, in that order.
pub fn files(drive: &Drive, wish: &Wish, keep: impl Fn(Kind, &Held) -> bool, order: Order) -> Vec<Spot> {
    let mut found = vec![];
    for (at, folder) in drive.folders.iter().enumerate().filter(|(_, folder)| !folder.files.is_empty()) {
        let parts = drive.parts(at);
        let (of, place) = (kinds::of_folder(&parts), parts.join("/").to_lowercase());
        for (which, file) in folder.files.iter().enumerate() {
            if !keep(of.unwrap_or_else(|| kinds::of_file(&file.name)), file) || !wish.fits(file, &place) { continue }
            found.push((at, which));
        }
    }
    let file = |(at, which): &Spot| &drive.folders[*at].files[*which];
    match order {
        Order::Size => found.sort_by_key(|spot| std::cmp::Reverse(file(spot).size)),
        // Those without a date come last.
        Order::Oldest => found.sort_by_key(|spot| (file(spot).changed.wrapping_sub(1), std::cmp::Reverse(file(spot).size))),
        Order::Name => found.sort_by_cached_key(|spot| file(spot).name.to_lowercase()),
    }
    found
}

/// Whether this file is someone's own, so that it may go.
pub fn is_own(drive: &Drive, (at, file): Spot) -> bool {
    let mut parts = drive.parts(at);
    parts.push(drive.folders[at].files[file].name.clone());
    tiles::may_remove(&parts)
}

/// Whether this is one of the things people keep, and not a part of a project or a program. Only those are offered to someone: what a
/// project or a program has twice, or didn't change for years, it has on purpose.
pub fn is_personal(drive: &Drive, (at, file): Spot) -> bool {
    let made = |part: &String| matches!(part.to_lowercase().as_str(), "node_modules" | "target" | "build" | "dist" | "out" | "obj" | "bin" | "lib" | "vendor" | "venv" | "env" | "site-packages" | "cache" | "caches" | "temp" | "tmp" | "assets" | "resources" | "profiles" | "user data");
    kinds::is_personal(&drive.folders[at].files[file].name) && is_own(drive, (at, file)) && !drive.parts(at).iter().any(made) && !drive.is_at_work(at)
}

/// Someone's own files that nobody changed since then, biggest first.
pub fn untouched(drive: &Drive, since: u64) -> Vec<Spot> {
    let dated = |(at, file): &Spot| !is_unset(drive.folders[*at].files[*file].changed);
    files(drive, &Wish { before: Some(since), ..Default::default() }, |_, _| true, Order::Size).into_iter().filter(|spot| dated(spot) && is_personal(drive, *spot)).collect()
}

/// Which of these files are still as long as they were and weren't changed since. It's asked the way it was the first time: opening a file
/// can say something else than the folder it's in.
pub fn unchanged(files: &[(PathBuf, u64, u64)]) -> Vec<bool> {
    let mut folders: HashMap<&Path, HashMap<String, (u64, u64)>> = HashMap::new();
    for above in files.iter().filter_map(|(path, ..)| path.parent()) {
        folders.entry(above).or_insert_with(|| {
            let mut inside = HashMap::new();
            let _ = listing::each(above, |entry| if !entry.folder { inside.insert(entry.name, (entry.size, entry.changed)); });
            inside
        });
    }
    files.iter().map(|(path, long, changed)| path.parent().zip(path.file_name()).and_then(|(above, name)| folders[above].get(&*name.to_string_lossy())) == Some(&(*long, *changed))).collect()
}

/// Whether a clock that was never set gave this date. A camera without one begins at 1980, 2000 or so with every battery, and its new
/// photos would look like the oldest.
fn is_unset(changed: u64) -> bool {
    const WEEK: u64 = 7 * 86_400;
    // 1970, 1980 and 2000. One in a place behind Greenwich is still in the year before.
    [0, 315_532_800, 946_684_800].into_iter().any(|start: u64| (start.saturating_sub(86_400)..start + WEEK).contains(&changed))
}
