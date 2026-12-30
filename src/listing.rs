//! What's in a folder, with everything Windows tells along with the names, so that no file has to be opened for it.

use std::{fs, io, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub size: u64,
    /// How much room it takes. Less than its size if it's compressed or has holes.
    pub room: u64,
    /// When it was made or last changed, whichever is later, in seconds since 1970. A copy keeps its old date but was made just now.
    pub changed: u64,
}

/// The same while it's only looked at, with a name that isn't kept. A drive has a million of these.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    pub name: &'a str,
    pub folder: bool,
    pub size: u64,
    pub room: u64,
    pub changed: u64,
    /// When what's in it was last changed, also if it got here later.
    pub written: u64,
    /// Windows doesn't show it by itself.
    pub hidden: bool,
    /// It's in the cloud, and only its name is here.
    pub online: bool,
}

/// Links (they'd be counted twice, or lead in circles) and OneDrive files that are only online are left out.
pub fn each(path: &Path, mut tell: impl FnMut(Entry)) -> io::Result<()> { seen(path, |entry| if !entry.online { tell(kept(entry)) }) }

/// Everything but links, with a name that's gone again once `tell` is done.
pub fn seen(path: &Path, tell: impl FnMut(Seen)) -> io::Result<()> {
    #[cfg(windows)]
    return quick::seen(path, tell);
    #[cfg(not(windows))]
    slowly(path, tell)
}

fn kept(entry: Seen) -> Entry { Entry { name: entry.name.to_owned(), folder: entry.folder, size: entry.size, room: entry.room, changed: entry.changed } }

/// What's in a folder, biggest first where that's known. Those in `known` are only named, the sizes of other folders are added up.
pub fn list(path: &Path, known: &std::collections::HashSet<String>) -> Vec<Entry> {
    let mut all = vec![];
    let _ = each(path, |entry| all.push(entry));
    for entry in all.iter_mut().filter(|entry| entry.folder && !known.contains(&entry.name)) {
        let mut left = vec![path.join(&entry.name)];
        while let Some(folder) = left.pop() {
            let _ = each(&folder, |inside| if inside.folder { left.push(folder.join(inside.name)) } else { (entry.size, entry.room) = (entry.size + inside.size, entry.room + inside.room) });
        }
    }
    all.sort_by(|a, b| b.room.cmp(&a.room).then_with(|| a.name.cmp(&b.name)));
    all
}

/// The way that works everywhere.
pub fn plainly(path: &Path, mut tell: impl FnMut(Entry)) -> io::Result<()> { slowly(path, |entry| if !entry.online { tell(kept(entry)) }) }

fn slowly(path: &Path, mut tell: impl FnMut(Seen)) -> io::Result<()> {
    for entry in fs::read_dir(path)?.flatten() {
        // On Windows this comes with the listing, so it costs nothing, and it's about a link itself, not where it leads.
        let Ok(about) = entry.metadata() else { continue };
        if about.file_type().is_symlink() { continue }
        let since = |at: io::Result<std::time::SystemTime>| at.ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_secs());
        let size = if about.is_dir() { 0 } else { about.len() };
        let written = since(about.modified());
        tell(Seen { name: &entry.file_name().to_string_lossy(), folder: about.is_dir(), size, room: size, changed: written.max(since(about.created())), written, hidden: is_hidden(&about), online: crate::scan::elsewhere(&about) });
    }
    Ok(())
}

fn is_hidden(about: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        return about.file_attributes() & 0x6 != 0;
    }
    #[cfg(not(windows))]
    {
        let _ = about;
        false
    }
}

/// Many names at a time, where the usual way asks for them a few at a time.
#[cfg(windows)]
mod quick {
    use super::*;
    use std::{borrow::Cow, cell::RefCell, ffi::OsString, mem::offset_of, path::{Component, PathBuf}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY, FileFullDirectoryInfo, FileFullDirectoryRestartInfo, GetFileInformationByHandleEx,
    };

    /// In eights, as the entries have to begin on one.
    const ROOM: usize = 256 * 1024 / 8;
    const NO_MORE: i32 = 18;
    const DENIED: i32 = 5;
    const OFFLINE: u32 = 0x1000;
    const ONLINE_ONLY: u32 = 0x40_0000;

    const HIDDEN: u32 = 0x6;

    // Where Windows puts what it tells, and the letters of one name.
    thread_local!(static BUFFER: RefCell<(Vec<u64>, String)> = RefCell::new((vec![0; ROOM], String::new())));

    pub fn seen(path: &Path, mut tell: impl FnMut(Seen)) -> io::Result<()> {
        let folder = fs::File::options().access_mode(FILE_LIST_DIRECTORY).custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(exactly(path));
        let Ok(folder) = folder else { return slowly(path, tell) };
        BUFFER.with_borrow_mut(|(buffer, name)| {
            let mut first = true;
            loop {
                let which = if first { FileFullDirectoryRestartInfo } else { FileFullDirectoryInfo };
                let done = unsafe { GetFileInformationByHandleEx(folder.as_raw_handle(), which, buffer.as_mut_ptr().cast(), (ROOM * 8) as u32) };
                if done == 0 {
                    let why = io::Error::last_os_error();
                    return match why.raw_os_error() {
                        Some(NO_MORE) => Ok(()),
                        // Not every kind of drive knows this way.
                        Some(code) if first && code != DENIED => slowly(path, tell),
                        _ => Err(why),
                    };
                }
                first = false;
                read(buffer, name, &mut tell);
            }
        })
    }

    /// Windows leaves out a dot or a space at the end of a name, and that would be another folder. Written like this it takes them as they are.
    fn exactly(path: &Path) -> Cow<'_, Path> {
        let letters = path.as_os_str().as_encoded_bytes();
        let is_odd = letters.split(|letter| matches!(letter, b'\\' | b'/')).any(|name| matches!(name, [.., b'.' | b' ']));
        if !is_odd || !matches!(letters, [_, b':', b'\\' | b'/', ..]) || path.components().any(|part| part == Component::ParentDir) { return path.into() }
        let mut whole = OsString::from(r"\\?\");
        whole.push(path.components().collect::<PathBuf>());
        Cow::Owned(whole.into())
    }

    fn read(buffer: &[u64], plain: &mut String, tell: &mut impl FnMut(Seen)) {
        let (start, long) = (buffer.as_ptr().cast::<u8>(), buffer.len() * 8);
        let mut at = 0;
        loop {
            const NAME: usize = offset_of!(FILE_FULL_DIR_INFO, FileName);
            if at + size_of::<FILE_FULL_DIR_INFO>() > long { return }
            // Safe to read: Windows filled it, every entry begins on an eight, and its end was just checked.
            let about = unsafe { &*start.add(at).cast::<FILE_FULL_DIR_INFO>() };
            let letters = (about.FileNameLength as usize / 2).min((long - at - NAME) / 2);
            let name = unsafe { std::slice::from_raw_parts(start.add(at + NAME).cast::<u16>(), letters) };
            let next = about.NextEntryOffset as usize;
            let marks = about.FileAttributes;
            let folder = marks & FILE_ATTRIBUTE_DIRECTORY != 0;
            // For these, that field says what kind of link it is, and this bit that it leads to another place.
            let link = marks & FILE_ATTRIBUTE_REPARSE_POINT != 0 && about.EaSize & 0x2000_0000 != 0;
            let online = !folder && marks & (OFFLINE | ONLINE_ONLY) != 0;
            let dots = matches!(name, [46] | [46, 46]);
            if !link && !dots {
                let size = if folder { 0 } else { about.EndOfFile.max(0) as u64 };
                let given = about.AllocationSize.max(0) as u64;
                // The smallest ones are kept with their names, and what Windows itself made smaller is kept elsewhere. It then says they
                // take nothing, which isn't so.
                let room = if size > 4096 && given > 0 { size.min(given) } else { size };
                plain.clear();
                plain.extend(char::decode_utf16(name.iter().copied()).map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER)));
                tell(Seen { name: plain, folder, size, room, changed: seconds(about.LastWriteTime.max(about.CreationTime)), written: seconds(about.LastWriteTime), hidden: marks & HIDDEN != 0, online });
            }
            if next == 0 { return }
            at += next;
        }
    }

    /// Windows counts tenths of a millionth of a second since 1601.
    fn seconds(ticks: i64) -> u64 {
        (ticks / 10_000_000 - 11_644_473_600).max(0) as u64
    }
}
