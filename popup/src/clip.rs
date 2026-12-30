//! What was copied, here or in any other program. Egui would otherwise only know what was copied in this one.

use std::ptr;
use windows_sys::Win32::{
    Foundation::GlobalFree,
    System::{DataExchange::*, Memory::*},
};

/// Words, as Windows calls them.
const WORDS: u32 = 13;

/// Another program may have it open just now, never for long.
fn open() -> bool {
    (0..10).any(|_| {
        let opened = unsafe { OpenClipboard(crate::run::window() as _) } != 0;
        if !opened {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        opened
    })
}

/// None if it's something else than words, such as a picture.
pub fn read() -> Option<String> {
    if !open() {
        return None;
    }
    unsafe {
        let there = GetClipboardData(WORDS);
        let from = if there.is_null() { ptr::null_mut() } else { GlobalLock(there) }.cast::<u16>();
        let text = (!from.is_null()).then(|| {
            let all = std::slice::from_raw_parts(from, GlobalSize(there) / 2);
            String::from_utf16_lossy(all.split(|letter| *letter == 0).next().unwrap_or_default())
        });
        if text.is_some() {
            GlobalUnlock(there);
        }
        CloseClipboard();
        text
    }
}

pub fn write(text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let new = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
        let to = if new.is_null() { ptr::null_mut() } else { GlobalLock(new) }.cast::<u16>();
        if to.is_null() {
            return;
        }
        ptr::copy_nonoverlapping(text.as_ptr(), to, text.len());
        GlobalUnlock(new);
        let taken = open() && {
            EmptyClipboard();
            let taken = !SetClipboardData(WORDS, new).is_null();
            CloseClipboard();
            taken
        };
        // Otherwise it's Windows' own from then on.
        if !taken {
            GlobalFree(new);
        }
    }
}

#[cfg(test)]
mod tests {
    /// Not by itself: it takes the place of what was copied on the PC it runs on.
    #[test]
    #[ignore]
    fn what_was_copied_comes_back_as_it_was() {
        for text in ["Studio Kopfhörer 🎧", "", "two\r\nlines"] {
            super::write(text);
            assert_eq!(super::read().as_deref(), Some(text));
        }
    }
}
