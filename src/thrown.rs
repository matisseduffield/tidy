//! What's in the Recycle Bin, one by one. For each thing Windows keeps two files in a folder of its own: `$R` and some letters is the thing
//! itself, a file or a whole folder, and `$I` with the same letters says where it was, how big it is and when it was thrown away.

use crate::clean::Item;
use std::{fs, io, path::{Path, PathBuf}};

/// From 1601, where Windows starts counting, to 1970. In seconds.
const EARLIER: u64 = 11_644_473_600;

/// How big it is, when it was thrown away, and where it was. None for one that isn't written the way Windows does it.
fn read(note: &[u8]) -> Option<(u64, u64, PathBuf)> {
    let number = |at: usize| Some(u64::from_le_bytes(note.get(at..at + 8)?.try_into().ok()?));
    // Before Windows 10 there was always room for 260 letters. Since then it says how many there are.
    let name = match number(0)? {
        1 => note.get(24..)?,
        2 => {
            let long = u32::from_le_bytes(note.get(24..28)?.try_into().ok()?) as usize;
            note.get(28..28usize.checked_add(long.checked_mul(2)?)?)?
        }
        _ => return None,
    };
    let letters: Vec<u16> = name.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).take_while(|letter| *letter != 0).collect();
    if letters.is_empty() { return None }
    Some((number(8)?, (number(16)? / 10_000_000).checked_sub(EARLIER)?, String::from_utf16_lossy(&letters).into()))
}

/// The note that goes with what's thrown away.
fn note(path: &Path) -> Option<PathBuf> {
    let letters = path.file_name()?.to_str()?.strip_prefix("$R").filter(|letters| !letters.is_empty())?;
    Some(path.with_file_name(format!("$I{letters}")))
}

fn item(path: PathBuf) -> Option<Item> {
    let (size, at, was) = read(&fs::read(note(&path)?).ok()?)?;
    let folder = fs::symlink_metadata(&path).ok()?.is_dir();
    Some(Item { path, size, at, folder, was: Some(was) })
}

/// Everything in one drive's part of the Recycle Bin. What has no note, or one that can't be read, isn't told about, so it stays.
pub fn list(folder: &Path) -> Vec<Item> {
    let names = fs::read_dir(folder).into_iter().flatten().flatten().filter(|entry| entry.file_name().to_str().is_some_and(|name| name.starts_with("$R")));
    names.filter_map(|entry| item(entry.path())).collect()
}

/// Removes one of them for good, if it's still the very thing that was agreed to, and says how much that freed.
pub fn remove(folder: &Path, agreed: &Item) -> u64 {
    if agreed.path.parent() != Some(folder) || item(agreed.path.clone()).as_ref() != Some(agreed) { return 0 }
    let Some(note) = note(&agreed.path) else { return 0 };
    let _ = take(&agreed.path);
    // As long as some of it is there, so is its note: without one nobody could find it any more.
    if !fs::symlink_metadata(&agreed.path).is_err_and(|why| why.kind() == io::ErrorKind::NotFound) { return 0 }
    let _ = unlocked(&note, |note| fs::remove_file(note));
    agreed.size
}

/// A link goes by itself, and what it leads to stays.
fn take(path: &Path) -> io::Result<()> {
    let about = fs::symlink_metadata(path)?;
    if about.is_dir() { return unlocked(path, |path| fs::remove_dir_all(path)) }
    unlocked(path, |path| fs::remove_file(path).or_else(|why| if about.is_symlink() { fs::remove_dir(path) } else { Err(why) }))
}

/// Not every drive lets go of what can only be read.
fn unlocked(path: &Path, act: impl Fn(&Path) -> io::Result<()>) -> io::Result<()> {
    let Err(why) = act(path) else { return Ok(()) };
    #[cfg(windows)]
    if let Ok(about) = fs::symlink_metadata(path) && !about.is_symlink() && about.permissions().readonly() {
        let mut may = about.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        may.set_readonly(false);
        fs::set_permissions(path, may)?;
        return act(path);
    }
    Err(why)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: u64 = 1_798_300_000;

    fn written(new: bool, size: u64, was: &str) -> Vec<u8> {
        let mut letters: Vec<u16> = was.encode_utf16().chain([0]).collect();
        let mut note: Vec<u8> = [if new { 2 } else { 1 }, size, (AT + EARLIER) * 10_000_000].iter().flat_map(|n: &u64| n.to_le_bytes()).collect();
        if new { note.extend((letters.len() as u32).to_le_bytes()) } else { letters.resize(260, 0) }
        note.extend(letters.iter().flat_map(|letter| letter.to_le_bytes()));
        note
    }

    struct Made(PathBuf);
    impl Made {
        fn new(name: &str) -> Self {
            let at = std::env::temp_dir().join(format!("tidy-thrown-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&at);
            fs::create_dir_all(&at).unwrap();
            Self(at)
        }
        fn throw(&self, letters: &str, size: u64, was: &str) -> PathBuf {
            fs::write(self.0.join(format!("$I{letters}")), written(true, size, was)).unwrap();
            self.0.join(format!("$R{letters}"))
        }
        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }
    impl Drop for Made {
        fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn both_ways_windows_writes_it_are_read_and_nothing_else() {
        let was = r"C:\Users\sam\Vidéos\best of 日本.mkv";
        for new in [true, false] { assert_eq!(read(&written(new, 5000, was)), Some((5000, AT, was.into()))) }
        let whole = written(true, 5000, was);
        for long in 0..whole.len() { assert_eq!(read(&whole[..long]), None, "{long} bytes of it") }
        let mut other = whole.clone();
        other[0] = 3;
        assert_eq!(read(&other), None);
        let mut long = whole;
        long[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(read(&long), None);
    }

    #[test]
    fn only_what_was_agreed_to_goes_and_its_note_with_it() {
        let made = Made::new("goes");
        fs::write(made.throw("AAAAAA.txt", 4, r"C:\Users\sam\a.txt"), "abcd").unwrap();
        fs::write(made.throw("BBBBBB.txt", 4, r"C:\Users\sam\b.txt"), "abcd").unwrap();
        let folder = made.throw("CCCCCC", 9, r"C:\Users\sam\Old project");
        fs::create_dir_all(folder.join("in/side")).unwrap();
        fs::write(folder.join("in/side/x"), "123456789").unwrap();
        // One without a note, a note without its thing, and what isn't Windows' at all.
        fs::write(made.0.join("$RDDDDDD.txt"), "alone").unwrap();
        made.throw("EEEEEE.txt", 4, r"C:\gone.txt");
        fs::write(made.0.join("desktop.ini"), "x").unwrap();
        let mut all = list(&made.0);
        all.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(all.iter().map(|item| (item.known().to_str().unwrap(), item.size, item.at, item.folder)).collect::<Vec<_>>(), [
            (r"C:\Users\sam\a.txt", 4, AT, false), (r"C:\Users\sam\b.txt", 4, AT, false), (r"C:\Users\sam\Old project", 9, AT, true)]);
        assert_eq!([&all[0], &all[2]].map(|item| remove(&made.0, item)), [4, 9]);
        assert_eq!(made.names(), ["$IBBBBBB.txt", "$IEEEEEE.txt", "$RBBBBBB.txt", "$RDDDDDD.txt", "desktop.ini"]);
        assert_eq!(remove(&made.0, &all[0]), 0, "it's gone already");
    }

    #[test]
    fn what_became_something_else_or_is_somewhere_else_stays() {
        let made = Made::new("else");
        let path = made.throw("AAAAAA.txt", 4, r"C:\a.txt");
        fs::write(&path, "abcd").unwrap();
        let agreed = list(&made.0).remove(0);
        // The same letters again, for something that was thrown away since.
        made.throw("AAAAAA.txt", 4, r"C:\other.txt");
        assert_eq!(remove(&made.0, &agreed), 0);
        assert_eq!(remove(&made.0.join("x"), &list(&made.0)[0]), 0);
        let outside = Item { path: made.0.join("mine.txt"), ..agreed };
        fs::write(&outside.path, "mine").unwrap();
        assert_eq!(remove(&made.0, &outside), 0);
        assert!(path.exists() && outside.path.exists());
    }

    #[cfg(windows)]
    #[test]
    fn what_can_only_be_read_goes_and_what_is_in_use_keeps_its_note() {
        use std::os::windows::fs::OpenOptionsExt;
        let made = Made::new("states");
        let (locked, busy) = (made.throw("AAAAAA.txt", 4, r"C:\a.txt"), made.throw("BBBBBB.txt", 4, r"C:\b.txt"));
        for path in [&locked, &busy] { fs::write(path, "abcd").unwrap() }
        let mut only_read = fs::metadata(&locked).unwrap().permissions();
        only_read.set_readonly(true);
        fs::set_permissions(&locked, only_read).unwrap();
        let held = fs::File::options().read(true).share_mode(1).open(&busy).unwrap();
        let freed: u64 = list(&made.0).iter().map(|item| remove(&made.0, item)).sum();
        assert_eq!((freed, made.names()), (4, vec!["$IBBBBBB.txt".into(), "$RBBBBBB.txt".into()]));
        drop(held);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_goes_and_what_it_leads_to_stays() {
        let (made, other) = (Made::new("link"), Made::new("led-to"));
        fs::write(other.0.join("mine"), "mine").unwrap();
        std::os::unix::fs::symlink(&other.0, made.throw("AAAAAA", 0, r"C:\link")).unwrap();
        let inside = made.throw("BBBBBB", 0, r"C:\folder");
        fs::create_dir(&inside).unwrap();
        std::os::unix::fs::symlink(&other.0, inside.join("way out")).unwrap();
        for item in list(&made.0) { remove(&made.0, &item); }
        assert!(made.names().is_empty() && other.0.join("mine").exists());
    }
}
