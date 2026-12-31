//! What can go, and clearing it. A place is only ever emptied, never removed itself, and links are left alone.

use crate::{find::Pieces, listing::{self, Entry}, scan::elsewhere};
use std::{collections::HashSet, fs, path::{Path, PathBuf}, sync::{Condvar, Mutex, atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed}}, time::{Duration, SystemTime}};

const DAY: Duration = Duration::from_secs(24 * 3600);

/// How long things are left alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules { rest: Duration, forgotten: Duration, bin: Duration }

impl Rules {
    /// Something being installed right now may still need what it just put there, so it's never less than two days.
    pub fn days(rest: u32, forgotten: u32) -> Self {
        Self { rest: DAY * rest.clamp(2, 3650), forgotten: DAY * forgotten.clamp(30, 3650), bin: DAY * 30 }
    }

    /// What was thrown away less than this many days ago stays in the Recycle Bin. 0 for none of it.
    pub fn bin(self, days: u32) -> Self { Self { bin: DAY * days.min(3650), ..self } }

    /// Whether something was thrown away too lately to go by itself. A time that's still to come says nothing, so that stays too.
    pub fn is_fresh(&self, thrown: u64, now: SystemTime) -> bool {
        self.bin > Duration::ZERO && seconds(now).checked_sub(thrown).is_none_or(|age| age < self.bin.as_secs())
    }
}

impl Default for Rules {
    fn default() -> Self { Self::days(2, 90) }
}

/// Something that can go: a file, or a folder that goes as a whole.
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub struct Item {
    pub path: PathBuf,
    pub size: u64,
    /// When it was changed, or thrown away. In seconds since 1970, and 0 if nobody knows.
    pub at: u64,
    pub folder: bool,
    /// Where something in the Recycle Bin was before.
    pub was: Option<PathBuf>,
}

impl Item {
    /// The place someone knows it by.
    pub fn known(&self) -> &Path { self.was.as_ref().unwrap_or(&self.path) }
}

/// What can go in a place. This is the list a person says yes to.
#[derive(Debug, Default, Clone)]
pub struct Pile {
    pub place: PathBuf,
    pub files: Vec<Item>,
    pub rules: Rules,
    /// Whether it's too new to go by itself. It only does if someone picks it by hand.
    pub fresh: bool,
}

impl Pile {
    pub fn total(&self) -> u64 { self.files.iter().map(|item| item.size).sum() }
}

/// The items of several piles while nobody looks at them: there can be tens of thousands, and this takes a small part of the room.
pub struct Packed { names: Pieces, numbers: Pieces, many: Vec<usize> }

impl Packed {
    /// None if a name isn't quite letters. Those stay as they are.
    pub fn of<'a>(piles: impl Iterator<Item = &'a Pile>) -> Option<Self> {
        let (mut names, mut numbers, mut many) = (String::new(), vec![], vec![]);
        for pile in piles {
            many.push(pile.files.len());
            for item in &pile.files {
                // No name has this in it.
                for path in [Some(&item.path), item.was.as_ref()].into_iter().flatten() {
                    names.push_str(path.to_str().filter(|path| !path.contains('\0'))?);
                    names.push('\0');
                }
                numbers.extend(item.size.to_le_bytes());
                numbers.extend(item.at.to_le_bytes());
                numbers.push(u8::from(item.folder) | u8::from(item.was.is_some()) << 1);
            }
        }
        Some(Self { names: Pieces::of(names.as_bytes()), numbers: Pieces::of(&numbers), many })
    }

    /// What was in each of the piles, in the same order. None if it isn't what it was, which would take broken memory.
    pub fn open(&self) -> Option<Vec<Vec<Item>>> {
        let (names, numbers) = (String::from_utf8(self.names.open()?).ok()?, self.numbers.open()?);
        let (mut names, mut numbers) = (names.split('\0').map(PathBuf::from), numbers.chunks_exact(17));
        self.many.iter().map(|many| (0..*many).map(|_| {
            let one = numbers.next()?;
            let number = |from: usize| Some(u64::from_le_bytes(one[from..from + 8].try_into().ok()?));
            Some(Item { path: names.next()?, size: number(0)?, at: number(8)?, folder: one[16] & 1 > 0, was: if one[16] & 2 > 0 { Some(names.next()?) } else { None } })
        }).collect()).collect()
    }

    /// How much room it takes.
    pub fn takes(&self) -> usize { self.names.takes() + self.numbers.takes() }
}

/// A folder and a name in it, without room to spare. There can be tens of thousands of these.
fn exactly(folder: &Path, name: &str) -> PathBuf {
    let mut path = PathBuf::with_capacity(folder.as_os_str().len() + 1 + name.len());
    path.push(folder);
    path.push(name);
    path
}

fn seconds(at: SystemTime) -> u64 { at.duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() }

fn newest(about: &fs::Metadata) -> Option<SystemTime> { [about.modified().ok(), about.created().ok()].into_iter().flatten().max() }

pub fn pile(place: &Path, now: SystemTime, rules: Rules) -> Pile {
    let now = seconds(now);
    // Only whole seconds are known here, so it's a second later rather than one too early. A name that isn't quite letters can't be asked
    // for again, and then it couldn't go either.
    let files = through(place, |folder, entry| {
        let old = now.checked_sub(entry.changed).is_some_and(|age| age > rules.rest.as_secs());
        (old && !entry.name.contains(char::REPLACEMENT_CHARACTER)).then(|| Item { path: exactly(folder, &entry.name), size: entry.size, at: entry.changed, ..Item::default() })
    });
    Pile { place: place.to_owned(), files, rules, fresh: false }
}

/// How many go at it together. Most of the time goes into waiting for Windows, which can do several of these at once.
fn helpers() -> usize { std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(2, 8) }

/// Goes through a folder and all that's in it, several folders at a time, and gives back what `pick` made of the files. Links and files
/// that are only online are left out.
fn through<T: Send>(place: &Path, pick: impl Fn(&Path, &Entry) -> Option<T> + Sync) -> Vec<T> {
    // What's still to be done, and how many are at it.
    let (left, more, all) = (Mutex::new((vec![place.to_owned()], 0)), Condvar::new(), Mutex::new(vec![]));
    std::thread::scope(|scope| {
        for _ in 0..helpers() {
            scope.spawn(|| {
                let mut mine = vec![];
                loop {
                    let mut waiting = left.lock().unwrap();
                    let folder = loop {
                        if let Some(folder) = waiting.0.pop() { waiting.1 += 1; break Some(folder) }
                        if waiting.1 == 0 { break None }
                        waiting = more.wait(waiting).unwrap();
                    };
                    drop(waiting);
                    let Some(folder) = folder else { break };
                    let mut below = vec![];
                    let _ = listing::each(&folder, |entry| if entry.folder { below.push(folder.join(entry.name)) } else { mine.extend(pick(&folder, &entry)) });
                    let mut waiting = left.lock().unwrap();
                    waiting.0.extend(below);
                    waiting.1 -= 1;
                    drop(waiting);
                    more.notify_all();
                }
                all.lock().unwrap().extend(mine);
            });
        }
    });
    let mut all = all.into_inner().unwrap();
    all.shrink_to_fit();
    all
}

fn is_old(about: &fs::Metadata, now: SystemTime, rules: Rules) -> bool {
    age(about, now).is_some_and(|age| age >= rules.rest)
}

fn age(about: &fs::Metadata, now: SystemTime) -> Option<Duration> {
    // Newest of the two: a copied file keeps its old change date but was made just now.
    now.duration_since(newest(about)?).ok()
}

/// Clears exactly what was agreed to, and returns what that freed. Files in use stay; so does anything touched since.
pub fn clear(pile: &Pile, now: SystemTime) -> u64 {
    let Ok(place) = pile.place.canonicalize() else { return 0 };
    let (next, freed) = (AtomicUsize::new(0), AtomicU64::new(0));
    std::thread::scope(|scope| {
        for _ in 0..helpers().min(pile.files.len()) {
            scope.spawn(|| while let Some(Item { path: file, size, .. }) = pile.files.get(next.fetch_add(1, Relaxed)) {
                let agreed = |about: &fs::Metadata| about.is_file() && about.len() == *size && is_old(about, now, pile.rules);
                if remove(&pile.place, &place, file, agreed) { freed.fetch_add(*size, Relaxed); }
            });
        }
    });
    freed.into_inner()
}

/// Removes one file, if it's really inside the place and still what was agreed to. It's opened once, and that very file is looked at and
/// goes: nothing can take its place in between. `real` is where the place really is, without any links.
#[cfg(windows)]
fn remove(place: &Path, real: &Path, file: &Path, agreed: impl Fn(&fs::Metadata) -> bool) -> bool {
    use std::{os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle}, path::Component};
    use windows_sys::Win32::Storage::FileSystem::*;
    let Ok(below) = file.strip_prefix(place) else { return false };
    if below.as_os_str().is_empty() || !below.components().all(|part| matches!(part, Component::Normal(_))) { return false }
    // Written this way Windows takes every name as it is, also with a dot at its end.
    let whole = real.join(below);
    let opened = fs::File::options().access_mode(DELETE | FILE_READ_ATTRIBUTES).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&whole);
    let Ok(opened) = opened else { return false };
    if !opened.metadata().is_ok_and(|about| agreed(&about)) { return false }
    let handle = opened.as_raw_handle();
    // Where it really is. With a link on the way that's another place than the one that was asked for.
    let mut room = vec![0u16; 1024];
    let mut long = unsafe { GetFinalPathNameByHandleW(handle, room.as_mut_ptr(), room.len() as u32, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS) } as usize;
    if long >= room.len() {
        room.resize(long + 1, 0);
        long = unsafe { GetFinalPathNameByHandleW(handle, room.as_mut_ptr(), room.len() as u32, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS) } as usize;
    }
    if long == 0 || long >= room.len() || !Path::new(&std::ffi::OsString::from_wide(&room[..long])).starts_with(real) { return false }
    // Gone at once, also if it can only be read. Drives that don't know this way have an older one.
    let at_once = FILE_DISPOSITION_INFO_EX { Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE };
    let older = FILE_DISPOSITION_INFO { DeleteFile: true };
    unsafe {
        SetFileInformationByHandle(handle, FileDispositionInfoEx, (&raw const at_once).cast(), size_of_val(&at_once) as u32) != 0
            || SetFileInformationByHandle(handle, FileDispositionInfo, (&raw const older).cast(), size_of_val(&older) as u32) != 0
    }
}

#[cfg(not(windows))]
fn remove(_: &Path, real: &Path, file: &Path, agreed: impl Fn(&fs::Metadata) -> bool) -> bool {
    let inside = file.parent().and_then(|p| p.canonicalize().ok()).is_some_and(|p| p.starts_with(real));
    inside && fs::symlink_metadata(file).is_ok_and(|about| agreed(&about)) && fs::remove_file(file).is_ok()
}

/// What was agreed to and would be offered again right now, for what goes to the Recycle Bin. An old download may have been used since, and
/// a game may be back in its folder.
pub fn still(agreed: &[Pile], now: &[Pile]) -> Vec<Item> {
    let now: HashSet<&Item> = now.iter().flat_map(|pile| &pile.files).collect();
    agreed.iter().flat_map(|pile| &pile.files).filter(|file| now.contains(file)).cloned().collect()
}

/// Whether Windows' own functions mean this very file. They leave out dots and spaces at the end of a name, and would take the one without.
pub fn is_meant(path: &Path) -> bool { !path.iter().any(|part| part.to_string_lossy().ends_with(['.', ' '])) }

/// In the Downloads folder itself: files nobody touched for a long time, and zips that have been opened already.
pub fn downloads(folder: &Path, now: SystemTime, rules: Rules) -> (Pile, Pile) {
    let empty = Pile { place: folder.to_owned(), files: vec![], rules, fresh: false };
    let (mut old, mut zips) = (empty.clone(), empty);
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (Ok(about), path) = (entry.metadata(), entry.path()) else { continue };
        // One that's only online takes no room here, and would go from everywhere.
        if !about.is_file() || elsewhere(&about) || path.extension().is_some_and(|e| e == "ini") { continue }
        let packed = path.extension().is_some_and(|e| ["zip", "rar", "7z"].iter().any(|z| e.eq_ignore_ascii_case(z)));
        let item = |path: PathBuf| Item { path, size: about.len(), at: newest(&about).map_or(0, seconds), ..Item::default() };
        if packed && is_opened(&path.with_extension(""), &about) {
            zips.files.push(item(path));
        } else if age(&about, now).is_some_and(|age| age >= rules.forgotten) {
            old.files.push(item(path));
        }
    }
    (old, zips)
}

/// Whether that folder is what was in a zip. An empty one is from when it couldn't be opened, and one that nothing came to since the zip got
/// here was there before.
fn is_opened(folder: &Path, zip: &fs::Metadata) -> bool {
    fs::read_dir(folder).is_ok_and(|mut all| all.next().is_some()) && fs::metadata(folder).is_ok_and(|about| newest(&about) >= newest(zip))
}

/// Everything in a folder, for one that goes as a whole.
pub fn size(folder: &Path) -> u64 { through(folder, |_, entry| Some(entry.size)).iter().sum() }
