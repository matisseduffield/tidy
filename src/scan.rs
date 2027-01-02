//! Adds up what's on a drive. Only names and sizes are looked at, no file is opened.

use crate::{backup, kinds::{self, Kind, Place}, listing};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}},
};

/// Files from this size are listed by themselves, smaller ones only count in their folder.
pub const LISTED: u64 = 1 << 20;

/// A file that's listed by itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Held {
    pub name: String,
    /// How much room it takes.
    pub size: u64,
    /// How long it is. That's what another one has to have too if it's the same.
    pub long: u64,
    /// When it was made or last changed, in seconds since 1970.
    pub changed: u64,
}

/// How many files there are of something, and their size.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sum { pub many: u64, pub size: u64 }

impl Sum {
    fn add(&mut self, other: Self) { (self.many, self.size) = (self.many + other.many, self.size + other.size) }
}

#[derive(Debug, Default, Clone)]
pub struct Folder {
    pub name: String,
    pub parent: usize,
    /// Everything below, by kind.
    pub sizes: [u64; 6],
    pub inside: Vec<usize>,
    /// Biggest first.
    pub files: Vec<Held>,
    /// How many files there are below, small ones too.
    pub many: u64,
    /// A project, a program or something that belongs to one starts here: everything in it is needed where it is.
    pub works: bool,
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
    /// Every ending there is, in small letters. Empty for files without one.
    pub endings: HashMap<String, Sum>,
}

impl Drive {
    /// One that's made up, from places and their sizes.
    pub fn of(list: &[(&str, u64)]) -> Self { Self::dated(&list.iter().map(|(place, size)| (*place, *size, 0)).collect::<Vec<_>>()) }

    /// The same, with when each was changed.
    pub fn dated(list: &[(&str, u64, u64)]) -> Self {
        let mut drive = Self { folders: vec![Folder::default()], ..Self::default() };
        for (place, size, changed) in list {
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
            drive.folders[at].many += 1;
            drive.folders[at].works |= kinds::is_sign_of_work(name, false);
            drive.endings.entry(kinds::ending(name)).or_default().add(Sum { many: 1, size: *size });
            if *size >= LISTED { drive.folders[at].files.push(Held { name: name.clone(), size: *size, long: *size, changed: *changed }) }
        }
        for folder in &mut drive.folders { folder.files.sort_by_key(|file| std::cmp::Reverse(file.size)) }
        drive.add_up();
        drive
    }

    /// A folder always comes after the one it's in, so going backwards every folder is whole before it's added to its parent.
    fn add_up(&mut self) {
        for at in (1..self.folders.len()).rev() {
            let Folder { sizes, parent, many, .. } = self.folders[at];
            self.folders[parent].many += many;
            for (sum, more) in self.folders[parent].sizes.iter_mut().zip(sizes) { *sum += more }
        }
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

fn is_copies(name: &str) -> bool { name.eq_ignore_ascii_case(backup::PLACE) }

/// Lets a window follow along, and stop it.
#[derive(Default)]
pub struct Progress {
    pub bytes: AtomicU64,
    pub stop: AtomicBool,
}

/// A folder that's still to be looked into.
struct Job { at: usize, path: PathBuf, place: Place, copies: bool }

/// A folder while the rest is still being looked at. There can be hundreds of thousands, and only a few are kept, so their names are
/// after each other in one place. By themselves they'd leave holes all over the memory.
struct Rough { name: (usize, usize), parent: usize, sizes: [u64; 6], many: u64, works: bool }

/// What's found so far, and what's still to do. There's one lock for both, taken once for each folder.
struct Work { all: Vec<Rough>, names: String, files: Vec<(usize, Vec<Held>)>, todo: Vec<Job>, busy: usize, asleep: usize }

impl Work {
    fn add(&mut self, name: &str, parent: usize) -> usize {
        let from = self.names.len();
        self.names.push_str(name);
        self.all.push(Rough { name: (from, self.names.len()), parent, sizes: [0; 6], many: 0, works: false });
        self.all.len() - 1
    }

    /// The folders that matter. The others are too small, and their sizes are in their parents.
    fn end(self) -> Vec<Folder> {
        const SMALL: u64 = 8 << 20;
        let Self { mut all, names, files, .. } = self;
        // A folder always comes after the one it's in, so going backwards every folder is whole before it's added to its parent.
        for at in (1..all.len()).rev() {
            let Rough { sizes, parent, many, .. } = all[at];
            all[parent].many += many;
            for (sum, more) in all[parent].sizes.iter_mut().zip(sizes) { *sum += more }
        }
        let name = |folder: &Rough| &names[folder.name.0..folder.name.1];
        // What has a listed file in it stays, with everything it's in, and so does the folder with copies: what it's in may not go.
        let mut wanted: Vec<bool> = all.iter().map(|folder| folder.sizes.iter().sum::<u64>() >= SMALL || is_copies(name(folder))).collect();
        for (at, _) in &files { wanted[*at] = true }
        wanted[0] = true;
        for at in (1..all.len()).rev() { if wanted[at] { wanted[all[at].parent] = true } }
        let mut kept: Vec<Folder> = Vec::with_capacity(wanted.iter().filter(|wanted| **wanted).count());
        let mut new_place = vec![usize::MAX; all.len()];
        for (at, folder) in all.iter().enumerate().filter(|(at, _)| wanted[*at]) {
            let new = kept.len();
            new_place[at] = new;
            // Its parent was kept too.
            let parent = if at == 0 { 0 } else { new_place[folder.parent] };
            kept.push(Folder { name: name(folder).to_owned(), parent, sizes: folder.sizes, many: folder.many, works: folder.works, ..Default::default() });
            if at != 0 { kept[parent].inside.push(new) }
        }
        for (at, files) in files { kept[new_place[at]].files = files }
        kept
    }
}

/// None if it was stopped, or if the drive isn't there, also when it went on the way.
pub fn drive(root: &Path, helpers: usize, progress: &Progress) -> Option<Drive> {
    let work = Mutex::new(Work { all: vec![], names: String::new(), files: vec![], todo: vec![Job { at: 0, path: root.to_owned(), place: Place::default(), copies: false }], busy: 0, asleep: 0 });
    work.lock().unwrap().add("", 0);
    let own = device(root);
    let (more, shut, twice, endings) = (Condvar::new(), AtomicU64::new(0), Twice::default(), Mutex::new(HashMap::<String, Sum>::new()));
    std::thread::scope(|scope| {
        for _ in 0..helpers.max(1) {
            scope.spawn(|| {
                let mut seen = HashMap::new();
                let mut now = work.lock().unwrap();
                loop {
                    if progress.stop.load(Relaxed) { more.notify_all(); return }
                    let Some(job) = now.todo.pop() else {
                        if now.busy == 0 { more.notify_all(); break }
                        now.asleep += 1;
                        now = more.wait(now).unwrap();
                        now.asleep -= 1;
                        continue;
                    };
                    now.busy += 1;
                    drop(now);
                    let found = if job.at != 0 && device(&job.path) != own { Ok(Found::default()) } else { look(&job, &twice, &mut seen) };
                    if found.is_err() { shut.fetch_add(1, Relaxed); }
                    let Found { own, files, many, names, works } = found.unwrap_or_default();
                    progress.bytes.fetch_add(own.iter().sum(), Relaxed);
                    let below: Vec<(String, Job)> = names.into_iter().map(|name| {
                        let next = Job { at: 0, path: job.path.join(&name), place: job.place.below(&name), copies: job.copies || job.at == 0 && is_copies(&name) };
                        (name, next)
                    }).collect();
                    let new = below.len();
                    now = work.lock().unwrap();
                    let folder = &mut now.all[job.at];
                    (folder.sizes, folder.many, folder.works) = (own, many, works);
                    if !files.is_empty() { now.files.push((job.at, files)) }
                    for (name, next) in below {
                        let at = now.add(&name, job.at);
                        now.todo.push(Job { at, ..next });
                    }
                    now.busy -= 1;
                    // One of them is for this one itself. The last to be done wakes everyone, as there's nothing to wait for any more.
                    for _ in 0..now.asleep.min(new.saturating_sub(1)) { more.notify_one() }
                }
                drop(now);
                let mut endings = endings.lock().unwrap();
                for (ending, sum) in seen { endings.entry(ending).or_default().add(sum) }
            });
        }
    });
    if progress.stop.load(Relaxed) || fs::read_dir(root).is_err() { return None }
    Some(Drive { root: root.to_owned(), folders: work.into_inner().unwrap().end(), shut: shut.into_inner(), endings: endings.into_inner().unwrap() })
}

#[derive(Default)]
struct Found { own: [u64; 6], files: Vec<Held>, many: u64, names: Vec<String>, works: bool }

/// The files with more than one name that were counted already: older copies share what didn't change with newer ones. Finding out takes
/// opening each file, so it's only done in the folder with copies.
#[derive(Default)]
struct Twice(Mutex<HashSet<(u64, u64)>>);

impl Twice {
    fn is_known(&self, path: &Path) -> bool { shared(path).is_some_and(|file| !self.0.lock().unwrap().insert(file)) }
}

/// Which file on which drive it is, if that has other names too.
#[cfg(windows)]
pub(crate) fn shared(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle};
    // Only asks about it, so it doesn't matter who else has it open.
    let file = fs::File::options().access_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
    let mut about: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let known = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut about) } != 0;
    (known && about.nNumberOfLinks > 1).then(|| (about.dwVolumeSerialNumber.into(), u64::from(about.nFileIndexHigh) << 32 | u64::from(about.nFileIndexLow)))
}

#[cfg(unix)]
pub(crate) fn shared(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path).ok().filter(|about| about.nlink() > 1).map(|about| (about.dev(), about.ino()))
}

/// Which drive a folder is on, where others can be somewhere inside.
#[cfg(unix)]
fn device(path: &Path) -> Option<u64> { fs::symlink_metadata(path).ok().map(|about| std::os::unix::fs::MetadataExt::dev(&about)) }
#[cfg(not(unix))]
fn device(_: &Path) -> Option<u64> { None }

fn look(job: &Job, twice: &Twice, endings: &mut HashMap<String, Sum>) -> io::Result<Found> {
    let place = job.place.kind();
    let mut found = Found::default();
    listing::seen(&job.path, |entry| {
        if entry.online { return }
        if entry.folder {
            found.works |= kinds::is_sign_of_work(entry.name, true);
            return found.names.push(entry.name.to_owned());
        }
        kinds::of_name(entry.name, |kind, works, ending| {
            found.works |= works;
            if job.copies && twice.is_known(&job.path.join(entry.name)) { return }
            found.own[place.unwrap_or(kind) as usize] += entry.room;
            found.many += 1;
            let sum = Sum { many: 1, size: entry.room };
            // There are few endings and many files with each.
            match endings.get_mut(ending) { Some(known) => known.add(sum), None => { endings.insert(ending.to_owned(), sum); } }
            if entry.room >= LISTED { found.files.push(Held { name: entry.name.to_owned(), size: entry.room, long: entry.size, changed: entry.changed }) }
        });
    })?;
    found.files.sort_by_key(|file| std::cmp::Reverse(file.size));
    found.files.shrink_to_fit();
    Ok(found)
}

#[cfg(test)]
thread_local! {
    /// For tests: files that can only be read pass for ones that are only online.
    pub(crate) static ONLINE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Links (they'd be counted twice, or lead in circles) and OneDrive files that are only online.
pub(crate) fn elsewhere(about: &fs::Metadata) -> bool {
    if about.file_type().is_symlink() { return true }
    #[cfg(test)]
    if ONLINE.get() && about.is_file() && about.permissions().readonly() { return true }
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
        let (gone, many) = match file {
            None => (self.folders[at].sizes, self.folders[at].many),
            Some(name) => {
                let place = kinds::of_folder(&self.parts(at));
                let folder = &mut self.folders[at];
                let Some(i) = folder.files.iter().position(|known| known.name == name) else { return };
                let mut sizes = [0; 6];
                let file = folder.files.remove(i);
                sizes[place.unwrap_or_else(|| kinds::of_file(name)) as usize] = file.size;
                self.less(&file);
                (sizes, 1)
            }
        };
        if file.is_none() {
            // The endings of the small ones aren't known any more, so those only count again after another look.
            let mut left = vec![at];
            while let Some(at) = left.pop() {
                left.extend(std::mem::take(&mut self.folders[at].inside));
                for file in std::mem::take(&mut self.folders[at].files) { self.less(&file) }
            }
        }
        let mut here = at;
        loop {
            for (sum, less) in self.folders[here].sizes.iter_mut().zip(gone) { *sum = sum.saturating_sub(less) }
            self.folders[here].many = self.folders[here].many.saturating_sub(many);
            if here == 0 { break }
            here = self.folders[here].parent;
        }
    }

    fn less(&mut self, file: &Held) {
        if let Some(sum) = self.endings.get_mut(&kinds::ending(&file.name)) { (sum.many, sum.size) = (sum.many.saturating_sub(1), sum.size.saturating_sub(file.size)) }
    }

    /// Whether a folder is, or is in, a project or a program.
    pub fn is_at_work(&self, mut at: usize) -> bool {
        while at != 0 {
            // Something that landed in Downloads doesn't make a project of all that's in there.
            if self.folders[at].works && !kinds::is_everyones(&self.parts(at)) { return true }
            at = self.folders[at].parent;
        }
        false
    }

    /// Whether the folder that Backup keeps its copies in is somewhere in this one.
    pub fn has_copies(&self, at: usize) -> bool {
        self.folders.iter().enumerate().filter(|(_, folder)| is_copies(&folder.name)).any(|(mut here, _)| {
            while here != at && here != 0 { here = self.folders[here].parent }
            here == at
        })
    }

    /// The folder in this place, if it's big enough to be known.
    pub fn find(&self, parts: &[String]) -> Option<usize> {
        parts.iter().try_fold(0, |at, name| self.folders[at].inside.iter().copied().find(|&i| self.folders[i].name == *name))
    }

    /// Forgets whatever was in this place and is gone now, also if it was too small to be known. `size` is what it had.
    pub fn gone(&mut self, parts: &[String], size: u64) {
        if parts.is_empty() { return }
        if let Some(at) = self.find(parts) { return self.take(at, None) }
        let (name, above) = parts.split_last().expect("just looked");
        if let Some(at) = self.find(above) && self.folders[at].files.iter().any(|file| file.name == *name) { return self.take(at, Some(name)) }
        let kind = kinds::of_folder(above).unwrap_or_else(|| kinds::of_file(name)) as usize;
        let mut here = (0..above.len()).rev().find_map(|end| self.find(&above[..=end])).unwrap_or(0);
        loop {
            let sum = &mut self.folders[here].sizes[kind];
            *sum = sum.saturating_sub(size);
            if here == 0 { break }
            here = self.folders[here].parent;
        }
    }
}
