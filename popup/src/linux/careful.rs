//! What an app with secrets is careful about, on Linux.

use std::{
    alloc::{GlobalAlloc, Layout},
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};
use arboard::SetExtLinux;
use zeroize::Zeroizing;

/// No other program of this person may look into this one's memory, and if it falls over nothing of it is written down.
pub fn harden() {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    unsafe {
        libc::setrlimit(libc::RLIMIT_CORE, &none);
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        // Whoever fell over may hold on to it, and then it goes along with the program anyway.
        if let Ok(mut copied) = COPIED.try_lock() {
            copied.take();
        }
    }));
}

/// Wipes every piece of memory before it's given back, as most of what has been typed or shown goes through pieces nobody else would wipe.
pub struct Wiping<A = std::alloc::System>(pub A);

unsafe impl<A: GlobalAlloc> GlobalAlloc for Wiping<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { self.0.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { self.0.alloc_zeroed(layout) }
    }
    // Growing isn't one of its own here, so it goes through both of the others and what was too small is wiped as well.
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe {
            at.write_bytes(0, layout.size());
            std::hint::black_box(at);
            self.0.dealloc(at, layout);
        }
    }
}

static COPIED: Mutex<Option<(Zeroizing<String>, Instant)>> = Mutex::new(None);

/// Copies a password or code and wipes it again after a while, unless something else was copied since. Programs that keep a history are
/// asked to leave it out.
pub fn copy_secret(secret: &str, seconds: u64) -> Result<(), String> {
    let when = Instant::now();
    crate::desk::with_board(|board| board.set().exclude_from_history().text(secret))?;
    *COPIED.lock().unwrap() = Some((Zeroizing::new(secret.to_owned()), when));
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        let latest = || COPIED.lock().unwrap().as_ref().is_some_and(|(_, at)| *at == when);
        while latest() && !forget_copied() {
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    Ok(())
}

/// Clears the clipboard if the last secret is still on it. False if that didn't work.
pub fn forget_copied() -> bool {
    let mut copied = COPIED.lock().unwrap();
    let Some((secret, _)) = copied.as_ref() else { return true };
    let gone = crate::desk::with_board(|board| match board.get_text().map(Zeroizing::new) {
        Ok(text) if text.as_str() != secret.as_str() => Ok(()),
        Ok(_) | Err(arboard::Error::ClipboardOccupied) => board.clear(),
        Err(_) => Ok(()),
    });
    if gone.is_ok() {
        *copied = None;
    }
    gone.is_ok()
}

pub fn forget_at_last() {
    forget_copied();
}

pub fn show_folder(folder: &Path) {
    crate::desk::show_folder(folder);
}

pub fn ahead_of_utc(unix_seconds: u64) -> i64 {
    let mut there: libc::tm = unsafe { std::mem::zeroed() };
    let when = unix_seconds as libc::time_t;
    if unsafe { libc::localtime_r(&when, &mut there) }.is_null() { 0 } else { there.tm_gmtoff }
}
