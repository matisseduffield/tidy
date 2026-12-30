//! Writing files so that there's always a whole one, the way Stash does it.

use std::{fs, io, io::Write, path::{Path, PathBuf}, sync::Mutex, time::Duration};

const CHANGED: &str = "Couldn’t save: the disk didn’t keep what was written.";

/// Virus scanners hold on to a file for a moment, and Windows then refuses to touch it.
pub fn patiently<T>(mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for wait in [10, 30, 60, 120, 250, 500] {
        match action() {
            // 5 is access denied, 32 and 33 mean another program has it open.
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => std::thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    action()
}

/// Files that are there but couldn't be opened. What counts instead isn't what's in them, so nothing's written over them.
static SHUT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

fn shut() -> std::sync::MutexGuard<'static, Vec<PathBuf>> { SHUT.lock().unwrap_or_else(|broken| broken.into_inner()) }

/// Whether this one couldn't be opened when it was last asked for.
pub fn is_shut(path: &Path) -> bool { shut().iter().any(|known| known == path) }

/// What was written there. None if there's nothing, or nothing that makes sense: that's then put beside it, as the next save takes its place.
pub fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let bytes = patiently(|| fs::read(path));
    shut().retain(|known| known != path);
    if let Err(why) = &bytes && why.kind() != io::ErrorKind::NotFound { shut().push(path.to_owned()) }
    let bytes = bytes.ok()?;
    let read = serde_json::from_slice(&bytes).ok();
    if read.is_none() && let Some(name) = path.file_name() {
        let mut name = name.to_owned();
        name.push(".broken");
        // Nowhere to put it: then it stays where it is, and nothing's written over it.
        if fs::write(path.with_file_name(name), &bytes).is_err() { shut().push(path.to_owned()) }
    }
    read
}

/// Writes beside the target, flushes, checks, then swaps it in: a crash leaves the old file or the new one, never half of one.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let failed = |e: io::Error| format!("Couldn’t save: {e}");
    if is_shut(path) { return Err("Another program has that file open.".into()) }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let mut name = path.file_name().ok_or("Couldn’t save: that isn’t a file name.")?.to_owned();
    name.push(".tmp");
    let fresh = path.with_file_name(name);
    let written = patiently(|| fs::File::create(&fresh))
        .and_then(|mut file| file.write_all(bytes).and_then(|()| file.sync_all()))
        .map_err(failed)
        .and_then(|()| match patiently(|| fs::read(&fresh)) {
            Ok(back) if back == bytes => Ok(()),
            Ok(_) => Err(CHANGED.to_owned()),
            Err(e) => Err(failed(e)),
        })
        .and_then(|()| patiently(|| fs::rename(&fresh, path)).map_err(failed));
    if written.is_err() {
        let _ = fs::remove_file(&fresh);
    }
    written?;
    match patiently(|| fs::read(path)) {
        Ok(back) if back != bytes => Err(CHANGED.to_owned()),
        _ => Ok(()),
    }
}
