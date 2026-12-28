//! Files that are there more than once. Same name and size isn't enough: everything in them is compared.

use crate::scan::{Progress, shared};
use std::{collections::HashMap, fs, hash::{DefaultHasher, Hasher}, io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}, sync::{Mutex, atomic::Ordering::Relaxed}};

const EDGE: u64 = 64 << 10;
const PIECE: usize = 1 << 20;

/// Those with another of the same size. The others can't have a twin.
pub fn worth(files: impl IntoIterator<Item = (PathBuf, u64)>) -> Vec<(u64, Vec<PathBuf>)> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for (path, size) in files { by_size.entry(size).or_default().push(path) }
    let mut all: Vec<_> = by_size.into_iter().filter(|(size, paths)| *size > 0 && paths.len() > 1).collect();
    all.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    all
}

/// Which of them are the same, biggest first. None if it was stopped. `progress` counts what's been dealt with, whether it had to be read or not.
pub fn find(groups: Vec<(u64, Vec<PathBuf>)>, helpers: usize, progress: &Progress) -> Option<Vec<(u64, Vec<PathBuf>)>> {
    let (left, found) = (Mutex::new(groups.into_iter()), Mutex::new(vec![]));
    std::thread::scope(|scope| {
        for _ in 0..helpers.max(1) {
            scope.spawn(|| loop {
                let next = left.lock().unwrap().next();
                let Some((size, paths)) = next else { return };
                let many = paths.len() as u64;
                let mut read = 0;
                for same in apart(paths, size, &mut |more| {
                    let more = more.min((size * many).saturating_sub(read));
                    read += more;
                    progress.bytes.fetch_add(more, Relaxed);
                    !progress.stop.load(Relaxed)
                }) { found.lock().unwrap().push((size, same)) }
                if progress.stop.load(Relaxed) { return }
                progress.bytes.fetch_add((size * many).saturating_sub(read), Relaxed);
            });
        }
    });
    if progress.stop.load(Relaxed) { return None }
    let mut found = found.into_inner().unwrap();
    found.sort_by(|(a, x), (b, y)| (b * (y.len() as u64 - 1)).cmp(&(a * (x.len() as u64 - 1))).then_with(|| x.cmp(y)));
    Some(found)
}

/// Those of one size, put together by what's in them. `go_on` hears how much was read, and says whether to go on.
fn apart(paths: Vec<PathBuf>, size: u64, go_on: &mut dyn FnMut(u64) -> bool) -> Vec<Vec<PathBuf>> {
    let mut seen = std::collections::HashSet::new();
    let mut alike: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for path in paths {
        // One file with two names takes its room only once.
        if shared(&path).is_some_and(|file| !seen.insert(file)) { continue }
        if !go_on(0) { return vec![] }
        if let Ok(edges) = edges(&path, size) { alike.entry(edges).or_default().push(path) }
    }
    let mut groups: Vec<Vec<PathBuf>> = vec![];
    for paths in alike.into_values().filter(|paths| paths.len() > 1) {
        let from = groups.len();
        for path in paths {
            let mut home = None;
            for (at, group) in groups.iter().enumerate().skip(from) {
                match same(&group[0], &path, go_on) {
                    Ok(true) => { home = Some(at); break }
                    Ok(false) => {}
                    Err(_) if !go_on(0) => return vec![],
                    Err(_) => {}
                }
            }
            match home { Some(at) => groups[at].push(path), None => groups.push(vec![path]) }
        }
    }
    groups.retain(|group| group.len() > 1);
    groups.iter_mut().for_each(|group| group.sort());
    groups
}

/// Its start and its end, made short. Most files of one size already differ there.
fn edges(path: &Path, size: u64) -> io::Result<u64> {
    let mut file = fs::File::open(path)?;
    if file.metadata()?.len() != size { return Err(io::ErrorKind::InvalidData.into()) }
    let mut sum = DefaultHasher::new();
    let mut part = vec![];
    (&mut file).take(EDGE).read_to_end(&mut part)?;
    sum.write(&part);
    if size > EDGE {
        part.clear();
        file.seek(SeekFrom::Start(size - EDGE.min(size)))?;
        file.take(EDGE).read_to_end(&mut part)?;
        sum.write(&part);
    }
    Ok(sum.finish())
}

/// Whether everything in both is the same.
fn same(a: &Path, b: &Path, go_on: &mut dyn FnMut(u64) -> bool) -> io::Result<bool> {
    let (mut a, mut b) = (fs::File::open(a)?, fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() { return Ok(false) }
    let (mut one, mut two) = (vec![0; PIECE], vec![0; PIECE]);
    loop {
        let (x, y) = (fill(&mut a, &mut one)?, fill(&mut b, &mut two)?);
        if one[..x] != two[..y] { return Ok(false) }
        if x == 0 { return Ok(true) }
        if !go_on(y as u64) { return Err(io::ErrorKind::Interrupted.into()) }
    }
}

fn fill(file: &mut fs::File, room: &mut [u8]) -> io::Result<usize> {
    let mut have = 0;
    while have < room.len() {
        match file.read(&mut room[have..]) {
            Ok(0) => break,
            Ok(more) => have += more,
            Err(why) if why.kind() == io::ErrorKind::Interrupted => {}
            Err(why) => return Err(why),
        }
    }
    Ok(have)
}

/// Whether `other` is really there and the same, right now, and not just another name of `path`. Asked right before `path` goes.
pub fn still_there(path: &Path, other: &Path) -> bool {
    let whole = |path: &Path| path.canonicalize().ok();
    let apart = whole(path).zip(whole(other)).is_some_and(|(a, b)| a != b);
    let two = match (shared(path), shared(other)) { (Some(a), Some(b)) => a != b, _ => true };
    apart && two && same(path, other, &mut |_| true).unwrap_or(false)
}

/// Which one of the same files is best kept: not one in Downloads or on the desktop, then the one with the plainest name.
pub fn best(paths: &[PathBuf]) -> usize {
    let score = |path: &PathBuf| { let whole = path.to_string_lossy(); (is_passing(path), is_copy(path), whole.len(), whole.into_owned()) };
    (0..paths.len()).min_by_key(|&at| score(&paths[at])).unwrap_or(0)
}

/// It lies where things land, and not where someone put them.
fn is_passing(path: &Path) -> bool {
    let whole = path.to_string_lossy().to_lowercase().replace('\\', "/");
    ["/downloads/", "/desktop/"].iter().any(|place| whole.contains(place))
}

/// Its name says that it's another one of the same.
fn is_copy(path: &Path) -> bool {
    let name = path.file_stem().map(|name| name.to_string_lossy().to_lowercase()).unwrap_or_default();
    let numbered = name.strip_suffix(')').and_then(|rest| rest.rsplit_once(" (")).is_some_and(|(_, number)| (1..=2).contains(&number.len()) && number.chars().all(|c| c.is_ascii_digit()));
    numbered || name.ends_with(" - copy")
}

/// The ones that are surely too many: those that lie where things land while another one was put away, and those beside the other one that
/// are named as its copy. The same file in two folders may well be meant to be in both.
pub fn extra(paths: &[PathBuf]) -> Vec<usize> {
    let stays = best(paths);
    let home = &paths[stays];
    (0..paths.len()).filter(|&at| at != stays && (is_passing(&paths[at]) && !is_passing(home) || is_copy(&paths[at]) && paths[at].parent() == home.parent())).collect()
}

/// Where each of them is, in as few words as tell them apart: the folders where any two part ways, and the last one.
pub fn told_apart(places: &[Vec<String>]) -> Vec<String> {
    places.iter().enumerate().map(|(nth, place)| {
        let mut shown = std::collections::BTreeSet::new();
        for (_, other) in places.iter().enumerate().filter(|(at, _)| *at != nth) {
            let part = place.iter().zip(other).take_while(|(a, b)| a == b).count();
            // One inside the other: then it's told by where that one ends.
            if !place.is_empty() { shown.insert(part.min(place.len() - 1)); }
        }
        if !place.is_empty() { shown.insert(place.len() - 1); if place.len() <= 3 { shown.extend(0..place.len()) } }
        let (mut words, mut next) = (vec![], 0);
        for at in shown {
            if at > next { words.push("…") }
            words.push(place[at].as_str());
            next = at + 1;
        }
        words.join(" / ")
    }).collect()
}
