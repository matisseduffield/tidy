//! What the computer plays and what the microphone hears, from PulseAudio or PipeWire, whichever there is: both have the same library.
//! It's looked for when it's needed, so that an app starts where there's no sound at all.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr::{null, null_mut},
    sync::OnceLock,
    time::Duration,
};

pub const RATE: u32 = 48_000;

#[repr(C)]
struct Spec { format: c_int, rate: u32, channels: u8 }
#[repr(C)]
struct Room { most: u32, target: u32, before: u32, least: u32, piece: u32 }

type New = unsafe extern "C" fn(*const c_char, *const c_char, c_int, *const c_char, *const c_char, *const Spec, *const c_void, *const Room, *mut c_int) -> *mut c_void;
type Read = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut c_int) -> c_int;
type Late = unsafe extern "C" fn(*mut c_void, *mut c_int) -> u64;
type Free = unsafe extern "C" fn(*mut c_void);

struct Library { new: New, read: Read, late: Late, free: Free }

fn library() -> Option<&'static Library> {
    static FOUND: OnceLock<Option<Library>> = OnceLock::new();
    FOUND.get_or_init(|| unsafe {
        let all = libc::dlopen(c"libpulse-simple.so.0".as_ptr(), libc::RTLD_NOW);
        if all.is_null() {
            return None;
        }
        let find = |name: &CStr| Some(libc::dlsym(all, name.as_ptr())).filter(|it| !it.is_null());
        Some(Library {
            new: std::mem::transmute::<*mut c_void, New>(find(c"pa_simple_new")?),
            read: std::mem::transmute::<*mut c_void, Read>(find(c"pa_simple_read")?),
            late: std::mem::transmute::<*mut c_void, Late>(find(c"pa_simple_get_latency")?),
            free: std::mem::transmute::<*mut c_void, Free>(find(c"pa_simple_free")?),
        })
    }).as_ref()
}

/// One device that's being listened to.
pub struct Ear { line: *mut c_void, library: &'static Library }

unsafe impl Send for Ear {}

impl Ear {
    /// The microphone, or what the computer plays: the usual one of each, and it follows when that's another.
    pub fn open(name: &str, mic: bool) -> Option<Self> {
        let library = library()?;
        let name = CString::new(name).ok()?;
        const FLOAT: c_int = 5;
        const LISTENS: c_int = 2;
        let (spec, room) = (Spec { format: FLOAT, rate: RATE, channels: 2 }, Room { most: u32::MAX, target: u32::MAX, before: u32::MAX, least: u32::MAX, piece: RATE / 50 * 8 });
        let from = if mic { null() } else { c"@DEFAULT_MONITOR@".as_ptr() };
        let line = unsafe { (library.new)(null(), name.as_ptr(), LISTENS, from, c"Recording".as_ptr(), &spec, null(), &room, null_mut()) };
        (!line.is_null()).then_some(Self { line, library })
    }

    /// Waits for the next pairs, left and right, and tells how long ago the last of them was heard. Nothing once the device is gone.
    pub fn next(&mut self, into: &mut [[f32; 2]]) -> Option<Duration> {
        unsafe {
            if (self.library.read)(self.line, into.as_mut_ptr().cast(), size_of_val(into), null_mut()) < 0 {
                return None;
            }
            let mut wrong = 0;
            let late = (self.library.late)(self.line, &mut wrong);
            Some(if wrong == 0 { Duration::from_micros(late) } else { Duration::ZERO })
        }
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        unsafe { (self.library.free)(self.line) };
    }
}
