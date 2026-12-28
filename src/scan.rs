//! Adds up what's on a drive. Only names and sizes are looked at, no file is opened.

use crate::{backup, kinds::{self, Kind}};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}},
};

/// Files from this size are listed by themselves, smaller ones only count in their folder.
pub const BIG: u64 = 50 << 20;

#[derive(Debug, Default, Clone)]
pub struct Folder {
    pub name: String,
    pub parent: usize,
    /// Everything below, by kind.
    pub sizes: [u64; 6],
    pub inside: Vec<usize>,
    pub big_files: Vec<(String, u64)>,
}

impl Folder {
    pub fn total(&self) -> u64 { self.sizes.iter().sum() }
}

#[derive(Debug, Default)]
pub struct Drive {
    pub root: PathBuf,
    /// The first is the drive itself.
    pub folders: Vec<Folder>,
    /// Folders Windows wouldn't show.
    pub shut: u64,
}

impl Drive {
    /// One that's made up, from places and their sizes.
    pub fn of(list: &[(&str, u64)]) -> Self {
        let mut drive = Self { folders: vec![Folder::default()], ..Self::default() };
        for (place, size) in list {
            let parts: Vec<String> = place.split('/').map(str::to_owned).collect();
            let (name, above) = parts.split_last().expect("a place has a name");
            let mut at = 0;
            for part in above {
                let there = drive.folders[at].inside.iter().copied().find(|&i| drive.folders[i].name == *part);
                at = there.unwrap_or_else(|| {
                    let new = drive.folders.len();
                    drive.folders.push(Folder { name: part.clone(), parent: at, ..Default::default() });
                    drive.folders[at].inside.push(new);
                    new
                });
            }
            let kind = kinds::of_folder(above).unwrap_or_else(|| kinds::of_file(name));
            drive.folders[at].sizes[kind as usize] += size;
            if *size >= BIG { drive.folders[at].big_files.push((name.clone(), *size)) }
        }
        drive.add_up();
        drive
    }

    /// A folder always comes after the one it's in, so going backwards every folder is whole before it's added to its parent.
    fn add_up(&mut self) {
        for at in (1..self.folders.len()).rev() {
            let (sizes, parent) = (self.folders[at].sizes, self.folders[at].parent);
            for (sum, more) in self.folders[parent].sizes.iter_mut().zip(sizes) { *sum += more }
        }
    }

    /// Forgets folders that are too small to ever be shown. There can be hundreds of thousands, and their sizes are in their parents.
    fn slim(&mut self) {
        const SMALL: u64 = 8 << 20;
        let old = std::mem::take(&mut self.folders);
        let mut new_place = vec![usize::MAX; old.len()];
        for (at, mut folder) in old.into_iter().enumerate() {
            if at != 0 && folder.total() < SMALL { continue }
            new_place[at] = self.folders.len();
            folder.inside.clear();
            if at != 0 {
                // A parent is never smaller, so it was kept.
                folder.parent = new_place[folder.parent];
                let new = self.folders.len();
                self.folders[folder.parent].inside.push(new);
            }
            self.folders.push(folder);
        }
        self.folders.shrink_to_fit();
    }

    /// Some of what's used can't be seen, such as restore points, and some is seen twice, as Windows has files with two names. Both are
    /// Windows' own. (What Backup has under two names is only counted once, see `Twice`.)
    pub fn settle(&mut self, used: u64) {
        let Some(root) = self.folders.first_mut() else { return };
        let rest: u64 = root.sizes.iter().sum::<u64>() - root.sizes[Kind::Windows as usize];
        root.sizes[Kind::Windows as usize] = used.saturating_sub(rest);
    }

    pub fn path(&self, mut at: usize) -> PathBuf {
        let mut names = vec![];
        while at != 0 {
            names.push(&self.folders[at].name);
            at = self.folders[at].parent;
        }
        names.iter().rev().fold(self.root.clone(), |path, name| path.join(name))
    }

    pub fn parts(&self, mut at: usize) -> Vec<String> {
        let mut names = vec![];
        while at != 0 {
            names.push(self.folders[at].name.clone());
            at = self.folders[at].parent;
        }
        names.reverse();
        names
    }

    /// Every game's own folder, biggest first.
    pub fn games(&self) -> Vec<usize> {
        let mut found = vec![];
        let mut left = vec![0];
        while let Some(at) = left.pop() {
            if at != 0 && kinds::is_one_game(&self.parts(at)) { found.push(at) } else { left.extend(&self.folders[at].inside) }
        }
        found.sort_by_key(|&at| std::cmp::Reverse(self.folders[at].total()));
        found
    }
}

/// Lets a window follow along, and stop it.
#[derive(Default)]
pub struct Progress {
    pub bytes: AtomicU64,
    pub stop: AtomicBool,
}

struct Queue { todo: Vec<(usize, PathBuf, Vec<String>)>, busy: usize }

/// None if it was stopped.
pub fn drive(root: &Path, helpers: usize, progress: &Progress) -> Option<Drive> {
    let all = Mutex::new(vec![Folder::default()]);
    let queue = Mutex::new(Queue { todo: vec![(0, root.to_owned(), vec![])], busy: 0 });
    let (more, shut, twice) = (Condvar::new(), AtomicU64::new(0), Twice::default());
    std::thread::scope(|scope| {
        for _ in 0..helpers.max(1) {
            scope.spawn(|| loop {
                let mut waiting = queue.lock().unwrap();
                let job = loop {
                    if progress.stop.load(Relaxed) { more.notify_all(); return }
                    if let Some(job) = waiting.todo.pop() { waiting.busy += 1; break job }
                    if waiting.busy == 0 { more.notify_all(); return }
                    waiting = more.wait(waiting).unwrap();
                };
                drop(waiting);
                let (at, path, parts) = job;
                let found = look(&path, &parts, &twice);
                if found.is_err() { shut.fetch_add(1, Relaxed); }
                let (own, big, names) = found.unwrap_or_default();
                progress.bytes.fetch_add(own.iter().sum(), Relaxed);
                let mut jobs = vec![];
                {
                    let mut all = all.lock().unwrap();
                    all[at].sizes = own;
                    all[at].big_files = big;
                    for name in names {
                        let new = all.len();
                        all.push(Folder { name: name.clone(), parent: at, ..Default::default() });
                        all[at].inside.push(new);
                        let mut below = parts.clone();
                        below.push(name.clone());
                        jobs.push((new, path.join(name), below));
                    }
                }
                let mut waiting = queue.lock().unwrap();
                waiting.todo.extend(jobs);
                waiting.busy -= 1;
                more.notify_all();
            });
        }
    });
    if progress.stop.load(Relaxed) { return None }
    let mut drive = Drive { root: root.to_owned(), folders: all.into_inner().unwrap(), shut: shut.into_inner() };
    drive.add_up();
    drive.slim();
    Some(drive)
}

type Found = ([u64; 6], Vec<(String, u64)>, Vec<String>);

/// The files with more than one name that were counted already: older copies share what didn't change with newer ones. Finding out takes
/// opening each file, so it's only done in the folder with copies.
#[derive(Default)]
struct Twice(Mutex<HashSet<(u64, u64)>>);

impl Twice {
    fn is_known(&self, path: &Path) -> bool { shared(path).is_some_and(|file| !self.0.lock().unwrap().insert(file)) }
}

/// Which file on which drive it is, if that has other names too.
#[cfg(windows)]
fn shared(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle};
    // Only asks about it, so it doesn't matter who else has it open.
    let file = fs::File::options().access_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
    let mut about: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let known = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut about) } != 0;
    (known && about.nNumberOfLinks > 1).then(|| (about.dwVolumeSerialNumber.into(), u64::from(about.nFileIndexHigh) << 32 | u64::from(about.nFileIndexLow)))
}

#[cfg(unix)]
fn shared(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path).ok().filter(|about| about.nlink() > 1).map(|about| (about.dev(), about.ino()))
}

fn look(path: &Path, parts: &[String], twice: &Twice) -> io::Result<Found> {
    let place = kinds::of_folder(parts);
    let copies = parts.first().is_some_and(|first| first.eq_ignore_ascii_case(backup::PLACE));
    let (mut own, mut big, mut names) = Found::default();
    for entry in fs::read_dir(path)?.flatten() {
        // On Windows this comes with the listing, so it costs nothing, and it's about a link itself, not where it leads.
        let Ok(about) = entry.metadata() else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if elsewhere(&about) { continue }
        if about.is_dir() { names.push(name); continue }
        if copies && twice.is_known(&entry.path()) { continue }
        let kind: Kind = place.unwrap_or_else(|| kinds::of_file(&name));
        own[kind as usize] += about.len();
        if about.len() >= BIG { big.push((name, about.len())) }
    }
    big.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    Ok((own, big, names))
}

/// Links (they'd be counted twice, or lead in circles) and OneDrive files that are only online.
pub(crate) fn elsewhere(about: &fs::Metadata) -> bool {
    if about.file_type().is_symlink() { return true }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const ONLINE_ONLY: u32 = 0x40_0000;
        return about.file_attributes() & (OFFLINE | ONLINE_ONLY) != 0 && about.is_file();
    }
    #[cfg(not(windows))]
    false
}

impl Drive {
    /// Forgets a folder, or one file in it, once it's gone.
    pub fn take(&mut self, at: usize, file: Option<&str>) {
        let gone = match file {
            None => self.folders[at].sizes,
            Some(name) => {
                let place = kinds::of_folder(&self.parts(at));
                let folder = &mut self.folders[at];
                let Some(i) = folder.big_files.iter().position(|(known, _)| known == name) else { return };
                let mut sizes = [0; 6];
                sizes[place.unwrap_or_else(|| kinds::of_file(name)) as usize] = folder.big_files.remove(i).1;
                sizes
            }
        };
        if file.is_none() {
            self.folders[at].inside.clear();
            self.folders[at].big_files.clear();
        }
        let mut here = at;
        loop {
            for (sum, less) in self.folders[here].sizes.iter_mut().zip(gone) { *sum = sum.saturating_sub(less) }
            if here == 0 { break }
            here = self.folders[here].parent;
        }
    }
}
