//! What can go, and clearing it. A place is only ever emptied, never removed itself, and links are left alone.

use crate::scan::elsewhere;
use std::{collections::HashSet, fs, path::{Path, PathBuf}, time::{Duration, SystemTime}};

const DAY: Duration = Duration::from_secs(24 * 3600);

/// How long things are left alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules { rest: Duration, forgotten: Duration }

impl Rules {
    /// Something being installed right now may still need what it just put there, so it's never less than two days.
    pub fn days(rest: u32, forgotten: u32) -> Self {
        Self { rest: DAY * rest.clamp(2, 3650), forgotten: DAY * forgotten.clamp(30, 3650) }
    }
}

impl Default for Rules {
    fn default() -> Self { Self::days(2, 90) }
}

/// The files in a place that nothing touched for a while. This is the list a person says yes to.
#[derive(Debug, Default, Clone)]
pub struct Pile { pub place: PathBuf, pub files: Vec<(PathBuf, u64)>, pub rules: Rules }

impl Pile {
    pub fn total(&self) -> u64 { self.files.iter().map(|(_, size)| size).sum() }
}

pub fn pile(place: &Path, now: SystemTime, rules: Rules) -> Pile {
    let mut found = Pile { place: place.to_owned(), files: vec![], rules };
    let mut left = vec![place.to_owned()];
    while let Some(folder) = left.pop() {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let Ok(about) = entry.metadata() else { continue };
            if elsewhere(&about) { continue }
            if about.is_dir() { left.push(entry.path()); continue }
            if is_old(&about, now, rules) { found.files.push((entry.path(), about.len())) }
        }
    }
    found
}

fn is_old(about: &fs::Metadata, now: SystemTime, rules: Rules) -> bool {
    age(about, now).is_some_and(|age| age >= rules.rest)
}

fn age(about: &fs::Metadata, now: SystemTime) -> Option<Duration> {
    // Newest of the two: a copied file keeps its old change date but was made just now.
    let newest = [about.modified().ok(), about.created().ok()].into_iter().flatten().max();
    now.duration_since(newest?).ok()
}

/// Clears exactly what was agreed to, and returns what that freed. Files in use stay; so does anything touched since.
pub fn clear(pile: &Pile, now: SystemTime) -> u64 {
    let Ok(place) = pile.place.canonicalize() else { return 0 };
    let mut freed = 0;
    for (file, size) in &pile.files {
        let inside = file.parent().and_then(|p| p.canonicalize().ok()).is_some_and(|p| p.starts_with(&place));
        let same = fs::symlink_metadata(file).is_ok_and(|about| about.is_file() && about.len() == *size && is_old(&about, now, pile.rules));
        if inside && same && fs::remove_file(file).is_ok() { freed += size }
    }
    freed
}

/// What was agreed to and would be offered again right now, for what goes to the Recycle Bin. An old download may have been used since, and
/// a game may be back in its folder.
pub fn still(agreed: &[Pile], now: &[Pile]) -> Vec<(PathBuf, u64)> {
    let now: HashSet<&(PathBuf, u64)> = now.iter().flat_map(|pile| &pile.files).collect();
    agreed.iter().flat_map(|pile| &pile.files).filter(|file| now.contains(file)).cloned().collect()
}

/// Whether Windows' own functions mean this very file. They leave out dots and spaces at the end of a name, and would take the one without.
pub fn is_meant(path: &Path) -> bool { !path.iter().any(|part| part.to_string_lossy().ends_with(['.', ' '])) }

/// In the Downloads folder itself: files nobody touched for a long time, and zips that have been opened already.
pub fn downloads(folder: &Path, now: SystemTime, rules: Rules) -> (Pile, Pile) {
    let empty = Pile { place: folder.to_owned(), files: vec![], rules };
    let (mut old, mut zips) = (empty.clone(), empty);
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (Ok(about), path) = (entry.metadata(), entry.path()) else { continue };
        // One that's only online takes no room here, and would go from everywhere.
        if !about.is_file() || elsewhere(&about) || path.extension().is_some_and(|e| e == "ini") { continue }
        let packed = path.extension().is_some_and(|e| ["zip", "rar", "7z"].iter().any(|z| e.eq_ignore_ascii_case(z)));
        if packed && path.with_extension("").is_dir() {
            zips.files.push((path, about.len()));
        } else if age(&about, now).is_some_and(|age| age >= rules.forgotten) {
            old.files.push((path, about.len()));
        }
    }
    (old, zips)
}

/// Everything in a folder, for one that goes as a whole.
pub fn size(folder: &Path) -> u64 {
    let mut left = vec![folder.to_owned()];
    let mut sum = 0;
    while let Some(at) = left.pop() {
        for entry in fs::read_dir(at).into_iter().flatten().flatten() {
            match entry.metadata() {
                Ok(about) if about.is_dir() => left.push(entry.path()),
                Ok(about) if about.is_file() => sum += about.len(),
                _ => {}
            }
        }
    }
    sum
}
