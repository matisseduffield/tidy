//! For apps that keep secrets: nothing strange gets loaded, a crash leaves nothing behind, and what's copied is wiped again.
//! All of it is from Stash.

use crate::platform::{WIPE, later};
use std::{
    path::Path,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{FILETIME, GlobalFree, HWND},
    System::{DataExchange::*, Diagnostics::Debug::*, ErrorReporting::*, LibraryLoader::*, Memory::*, Ole::CF_UNICODETEXT, SystemInformation::GetTickCount64, Threading::*, Time::*},
    UI::{
        Shell::ShellExecuteW,
        WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, SW_SHOWNORMAL},
    },
};
use zeroize::Zeroizing;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Before anything else: nothing gets loaded from next to the program or by old-style hooks, and a crash leaves
/// no picture of the memory behind.
pub fn harden() {
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS);
        // Nothing from the network or from low-trust folders, and System32 first; no hook or AppInit libraries.
        // Graphics drivers don't mind these. They would mind stricter ones, such as no generated code.
        for (policy, flags) in [(ProcessImageLoadPolicy, 0b111u32), (ProcessExtensionPointDisablePolicy, 1)] {
            SetProcessMitigationPolicy(policy, (&raw const flags).cast(), 4);
        }
        WerSetFlags(WER_FAULT_REPORTING_FLAG_NOHEAP);
        SetUnhandledExceptionFilter(Some(crashed));
    }
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        wipe_after_crash();
    }));
}

/// Ends the program there and then, so there's no crash report either.
unsafe extern "system" fn crashed(_: *const EXCEPTION_POINTERS) -> i32 {
    wipe_after_crash();
    1 // EXCEPTION_EXECUTE_HANDLER
}

/// The secret on the clipboard, and when it has to go. Locked for as long as either is being changed.
static COPIED: Mutex<Option<(Zeroizing<Vec<u16>>, u64)>> = Mutex::new(None);
/// Windows counts every change of the clipboard; this is the count after ours.
static COPY_NUMBER: AtomicU32 = AtomicU32::new(0);

/// Opened by a window of its own, for as long as it's open, so that nothing else has it meanwhile.
struct OpenClip(HWND);

impl OpenClip {
    /// Another program may be using it for a moment.
    fn new() -> Option<Self> {
        let window = unsafe { CreateWindowExW(0, wide("STATIC").as_ptr(), ptr::null(), 0, 0, 0, 0, 0, HWND_MESSAGE, ptr::null_mut(), ptr::null_mut(), ptr::null()) };
        let open = (0..10).any(|attempt| {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(10));
            }
            unsafe { OpenClipboard(window) != 0 }
        });
        if !open {
            unsafe { DestroyWindow(window) };
        }
        open.then_some(Self(window))
    }

    fn put(&self, format: u32, data: &[u8]) -> bool {
        unsafe {
            let memory = GlobalAlloc(GMEM_MOVEABLE, data.len());
            let spot = GlobalLock(memory);
            if spot.is_null() {
                return false;
            }
            ptr::copy_nonoverlapping(data.as_ptr(), spot.cast(), data.len());
            GlobalUnlock(memory);
            let taken = format != 0 && !SetClipboardData(format, memory).is_null();
            if !taken {
                GlobalFree(memory);
            }
            taken
        }
    }

    /// Compared where it is, so no copies are left lying around.
    fn holds(&self, text: &[u16]) -> bool {
        unsafe {
            let memory = GetClipboardData(CF_UNICODETEXT.into());
            let spot = GlobalLock(memory).cast::<u16>();
            if spot.is_null() {
                return false;
            }
            let same = GlobalSize(memory) >= size_of_val(text) && std::slice::from_raw_parts(spot, text.len()) == text;
            GlobalUnlock(memory);
            same
        }
    }
}

impl Drop for OpenClip {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
            DestroyWindow(self.0);
        }
    }
}

/// Copies a password or code and wipes it again after a while, unless something else was copied since.
/// It is kept out of clipboard history, cloud sync and programs that watch the clipboard.
pub fn copy_secret(secret: &str, seconds: u64) -> Result<(), String> {
    // Given its room up front: growing would leave pieces behind.
    let mut text = Zeroizing::new(Vec::with_capacity(secret.len() + 1));
    text.extend(secret.encode_utf16().chain([0]));
    let mut copied = COPIED.lock().unwrap();
    let clip = OpenClip::new().ok_or("another program is using the clipboard.")?;
    unsafe { EmptyClipboard() };
    // The requests to keep it private go first. Without them the secret doesn't go on at all.
    let private = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard", "Clipboard Viewer Ignore"]
        .iter()
        .all(|name| clip.put(unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }, &0u32.to_ne_bytes()));
    let bytes = unsafe { std::slice::from_raw_parts(text.as_ptr().cast(), size_of_val(&text[..])) };
    if !private || !clip.put(CF_UNICODETEXT.into(), bytes) {
        unsafe { EmptyClipboard() };
        return Err("Windows didn't take it.".into());
    }
    drop(clip);
    COPY_NUMBER.store(unsafe { GetClipboardSequenceNumber() }, Relaxed);
    *copied = Some((text, unsafe { GetTickCount64() } + seconds * 1000));
    if !later(WIPE, 500) {
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(seconds));
            forget_copied();
        });
    }
    Ok(())
}

/// Clears the clipboard if the last secret is still on it. False if another program kept it busy.
pub fn forget_copied() -> bool {
    let mut copied = COPIED.lock().unwrap();
    let Some((text, _)) = &*copied else { return true };
    let Some(clip) = OpenClip::new() else { return false };
    if clip.holds(text) && unsafe { EmptyClipboard() } == 0 {
        return false;
    }
    *copied = None;
    COPY_NUMBER.store(0, Relaxed);
    true
}

/// Takes no locks and no memory, as either may be what went wrong.
fn wipe_after_crash() {
    unsafe {
        let number = COPY_NUMBER.swap(0, Relaxed);
        if number != 0 && number == GetClipboardSequenceNumber() && OpenClipboard(ptr::null_mut()) != 0 {
            EmptyClipboard();
            CloseClipboard();
        }
    }
}

/// The timer came round. True once there's nothing left to wipe: until then it's not due yet, or the clipboard was busy.
pub(crate) fn wiped() -> bool {
    COPIED.lock().unwrap().as_ref().is_none_or(|(_, at)| *at <= unsafe { GetTickCount64() }) && forget_copied()
}

/// Opens a folder in File Explorer.
pub fn show_folder(folder: &Path) {
    let folder = wide(&crate::store::really(folder).to_string_lossy());
    unsafe { ShellExecuteW(ptr::null_mut(), wide("explore").as_ptr(), folder.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
}

/// How far the clock on the wall was, is or will be ahead of the one in London without summer time, in seconds.
pub fn ahead_of_utc(unix_seconds: u64) -> i64 {
    // Tenths of a microsecond since 1601.
    const EPOCH: u64 = 11_644_473_600;
    let ticks = (unix_seconds + EPOCH) * 10_000_000;
    let there = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    unsafe {
        let (mut utc, mut local, mut here) = (std::mem::zeroed(), std::mem::zeroed(), there);
        if FileTimeToSystemTime(&there, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(ptr::null(), &utc, &mut local) == 0 || SystemTimeToFileTime(&local, &mut here) == 0 {
            return 0;
        }
        let here = (u64::from(here.dwHighDateTime) << 32 | u64::from(here.dwLowDateTime)) / 10_000_000;
        here as i64 - (unix_seconds + EPOCH) as i64
    }
}

