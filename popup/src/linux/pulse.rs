//! The sound of this computer: which outputs and microphones there are, which programs play, and how loud. PulseAudio and PipeWire both
//! answer to the same library, which is only looked for when it's needed, so that an app starts where there's no sound at all.

use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
};

type Ptr = *mut c_void;
type Text = *const c_char;

/// As loud as it gets without making it louder than it is.
const FULL: u32 = 0x10000;
const NONE: u32 = u32::MAX;

#[repr(C)]
#[derive(Clone, Copy)]
struct Spec { format: c_int, rate: u32, channels: u8 }
#[repr(C)]
#[derive(Clone, Copy)]
struct Map { channels: u8, map: [c_int; 32] }
#[repr(C)]
#[derive(Clone, Copy)]
struct Loud { channels: u8, values: [u32; 32] }
#[repr(C)]
struct Port { name: Text, about: Text, rank: u32, available: c_int }
/// An output and a microphone have the same parts in the same places.
#[repr(C)]
struct DeviceInfo {
    name: Text, index: u32, about: Text, spec: Spec, map: Map, module: u32, loud: Loud, mute: c_int, monitor: u32, monitor_name: Text, latency: u64, driver: Text, flags: c_int, says: Ptr,
    latency_set: u64, base: u32, state: c_int, steps: u32, card: u32, ports_many: u32, ports: *mut *mut Port, port: *mut Port, formats_many: u8, formats: Ptr,
}
#[repr(C)]
struct InputInfo {
    index: u32, name: Text, module: u32, client: u32, sink: u32, spec: Spec, map: Map, loud: Loud, buffer: u64, sink_late: u64, resample: Text, driver: Text, mute: c_int, says: Ptr, corked: c_int,
    has_volume: c_int, volume_writable: c_int, format: Ptr,
}
#[repr(C)]
struct ServerInfo { user: Text, host: Text, version: Text, name: Text, spec: Spec, sink: Text, source: Text, cookie: u32, map: Map }
#[repr(C)]
struct Room { most: u32, target: u32, before: u32, least: u32, piece: u32 }

macro_rules! library {
    ($($name:ident: fn($($kind:ty),*) $(-> $back:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Library { $($name: unsafe extern "C" fn($($kind),*) $(-> $back)?),* }
        impl Library {
            fn find(all: Ptr) -> Option<Self> {
                // SAFETY: each has the shape that the library's own headers give it.
                unsafe {
                    Some(Self { $($name: {
                        let at = libc::dlsym(all, concat!("pa_", stringify!($name), "\0").as_ptr().cast());
                        if at.is_null() { return None; }
                        std::mem::transmute::<Ptr, unsafe extern "C" fn($($kind),*) $(-> $back)?>(at)
                    }),* })
                }
            }
        }
    };
}
type Ready = unsafe extern "C" fn(Ptr, Ptr);
type Done = unsafe extern "C" fn(Ptr, c_int, Ptr);
type Each<T> = unsafe extern "C" fn(Ptr, *const T, c_int, Ptr);
type One<T> = unsafe extern "C" fn(Ptr, *const T, Ptr);
type Heard = unsafe extern "C" fn(Ptr, c_int, u32, Ptr);
type Came = unsafe extern "C" fn(Ptr, usize, Ptr);
library! {
    threaded_mainloop_new: fn() -> Ptr;
    threaded_mainloop_free: fn(Ptr);
    threaded_mainloop_start: fn(Ptr) -> c_int;
    threaded_mainloop_stop: fn(Ptr);
    threaded_mainloop_lock: fn(Ptr);
    threaded_mainloop_unlock: fn(Ptr);
    threaded_mainloop_wait: fn(Ptr);
    threaded_mainloop_signal: fn(Ptr, c_int);
    threaded_mainloop_get_api: fn(Ptr) -> Ptr;
    context_new: fn(Ptr, Text) -> Ptr;
    context_connect: fn(Ptr, Text, c_int, Ptr) -> c_int;
    context_disconnect: fn(Ptr);
    context_unref: fn(Ptr);
    context_get_state: fn(Ptr) -> c_int;
    context_set_state_callback: fn(Ptr, Option<Ready>, Ptr);
    context_set_subscribe_callback: fn(Ptr, Option<Heard>, Ptr);
    context_subscribe: fn(Ptr, c_int, Option<Done>, Ptr) -> Ptr;
    context_get_server_info: fn(Ptr, One<ServerInfo>, Ptr) -> Ptr;
    context_get_sink_info_list: fn(Ptr, Each<DeviceInfo>, Ptr) -> Ptr;
    context_get_source_info_list: fn(Ptr, Each<DeviceInfo>, Ptr) -> Ptr;
    context_get_sink_input_info_list: fn(Ptr, Each<InputInfo>, Ptr) -> Ptr;
    context_set_default_sink: fn(Ptr, Text, Done, Ptr) -> Ptr;
    context_set_default_source: fn(Ptr, Text, Done, Ptr) -> Ptr;
    context_set_sink_volume_by_name: fn(Ptr, Text, *const Loud, Done, Ptr) -> Ptr;
    context_set_source_volume_by_name: fn(Ptr, Text, *const Loud, Done, Ptr) -> Ptr;
    context_set_sink_input_volume: fn(Ptr, u32, *const Loud, Done, Ptr) -> Ptr;
    context_set_sink_mute_by_name: fn(Ptr, Text, c_int, Done, Ptr) -> Ptr;
    context_set_source_mute_by_name: fn(Ptr, Text, c_int, Done, Ptr) -> Ptr;
    context_set_sink_input_mute: fn(Ptr, u32, c_int, Done, Ptr) -> Ptr;
    context_move_sink_input_by_name: fn(Ptr, u32, Text, Done, Ptr) -> Ptr;
    cvolume_scale: fn(*mut Loud, u32) -> *mut Loud;
    cvolume_max: fn(*const Loud) -> u32;
    operation_get_state: fn(Ptr) -> c_int;
    operation_unref: fn(Ptr);
    proplist_gets: fn(Ptr, Text) -> Text;
    stream_new: fn(Ptr, Text, *const Spec, Ptr) -> Ptr;
    stream_set_monitor_stream: fn(Ptr, u32) -> c_int;
    stream_connect_record: fn(Ptr, Text, *const Room, c_int) -> c_int;
    stream_set_read_callback: fn(Ptr, Option<Came>, Ptr);
    stream_peek: fn(Ptr, *mut *const c_void, *mut usize) -> c_int;
    stream_drop: fn(Ptr) -> c_int;
    stream_disconnect: fn(Ptr) -> c_int;
    stream_unref: fn(Ptr);
}

fn library() -> Option<&'static Library> {
    static FOUND: OnceLock<Option<Library>> = OnceLock::new();
    FOUND.get_or_init(|| {
        // SAFETY: it's never let go of again.
        let all = unsafe { libc::dlopen(c"libpulse.so.0".as_ptr(), libc::RTLD_NOW) };
        if all.is_null() { None } else { Library::find(all) }
    }).as_ref()
}

fn text(from: Text) -> String {
    if from.is_null() { String::new() } else { unsafe { CStr::from_ptr(from) }.to_string_lossy().into_owned() }
}

/// An output or a microphone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub index: u32,
    /// What the sound server knows it by.
    pub name: String,
    /// What people know it by.
    pub about: String,
    /// From 0 to 1, and more if it was made louder than it is.
    pub loud: f32,
    pub muted: bool,
    pub plays: bool,
    /// Nothing is plugged in there.
    pub empty: bool,
    /// Where its sound leaves: "analog-output-headphones", "hdmi-output-0".
    pub port: String,
    /// The microphone is only what an output plays.
    pub echo: bool,
    pub monitor: String,
    pub says: HashMap<&'static str, String>,
}

/// One program's sound.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playing {
    pub index: u32,
    pub sink: u32,
    pub name: String,
    pub loud: f32,
    pub muted: bool,
    /// It's paused.
    pub still: bool,
    pub fixed: bool,
    pub says: HashMap<&'static str, String>,
}

/// What's asked of a device and of a program.
const SAYS: [&CStr; 21] = [
    c"device.form_factor", c"device.icon_name", c"device.product.name", c"device.profile.description", c"device.vendor.id", c"device.product.id", c"device.bus", c"device.class", c"api.bluez5.address", c"alsa.card", c"device.string", c"node.virtual",
    c"application.name", c"application.process.id", c"application.process.binary", c"application.id", c"application.icon_name", c"media.role", c"media.name", c"pipewire.access.portal.app_id", c"device.description",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    /// A device came, went or became the usual one.
    Devices,
    /// Something about a program, or how loud something is.
    Programs,
    /// The sound server is gone.
    Gone,
}

struct Shared { lib: &'static Library, line: Ptr, tell: Box<dyn Fn(News) + Send + Sync>, /// It was there once. Whoever asked for a line that never came to be knows that from the answer: told as well, they'd ask again at
    /// once, and so on without end.
    up: AtomicBool, over: AtomicBool }

/// The line to the sound server.
pub struct Pulse { shared: Box<Shared>, context: Ptr }

// The library locks it for whoever uses it, see `locked`.
unsafe impl Send for Pulse {}
unsafe impl Sync for Pulse {}

unsafe extern "C" fn changed(context: Ptr, shared: Ptr) {
    // SAFETY: it's kept for as long as the line is.
    let shared = unsafe { &*shared.cast::<Shared>() };
    unsafe {
        if matches!((shared.lib.context_get_state)(context), 5 | 6) && !shared.over.swap(true, Relaxed) && shared.up.load(Relaxed) {
            (shared.tell)(News::Gone);
        }
        (shared.lib.threaded_mainloop_signal)(shared.line, 0);
    }
}

unsafe extern "C" fn heard(_: Ptr, what: c_int, _: u32, shared: Ptr) {
    let shared = unsafe { &*shared.cast::<Shared>() };
    (shared.tell)(match (what & 0xF, what & 0x30) {
        // How loud a device is says the same as a program would.
        (0 | 1, 0x10) | (2, _) => News::Programs,
        _ => News::Devices,
    });
}

/// What an answer is put into, and who waits for it.
struct Into<T> { all: Vec<T>, done: bool, good: bool, shared: *const Shared, make: fn(&Library, *const c_void) -> T }

impl<T> Into<T> {
    unsafe fn end(&mut self, good: bool) {
        (self.done, self.good) = (true, good);
        unsafe { ((*self.shared).lib.threaded_mainloop_signal)((*self.shared).line, 0) };
    }
}

unsafe extern "C" fn each<I, T>(_: Ptr, one: *const I, last: c_int, into: Ptr) {
    let into = unsafe { &mut *into.cast::<Into<T>>() };
    if last != 0 || one.is_null() {
        return unsafe { into.end(last >= 0) };
    }
    let new = (into.make)(unsafe { (*into.shared).lib }, one.cast());
    into.all.push(new);
}

unsafe extern "C" fn only<I, T>(_: Ptr, one: *const I, into: Ptr) {
    let into = unsafe { &mut *into.cast::<Into<T>>() };
    if !one.is_null() {
        let new = (into.make)(unsafe { (*into.shared).lib }, one.cast());
        into.all.push(new);
    }
    unsafe { into.end(!one.is_null()) };
}

unsafe extern "C" fn done(_: Ptr, good: c_int, into: Ptr) {
    unsafe { (*into.cast::<Into<()>>()).end(good != 0) };
}

fn says(lib: &Library, all: Ptr) -> HashMap<&'static str, String> {
    SAYS.iter().filter_map(|name| {
        let found = text(unsafe { (lib.proplist_gets)(all, name.as_ptr()) });
        (!found.is_empty()).then(|| (name.to_str().unwrap_or_default(), found))
    }).collect()
}

fn device(lib: &Library, from: *const c_void) -> Device {
    let it = unsafe { &*from.cast::<DeviceInfo>() };
    let port = unsafe { it.port.as_ref() };
    Device {
        index: it.index,
        name: text(it.name),
        about: text(it.about),
        loud: unsafe { (lib.cvolume_max)(&it.loud) } as f32 / FULL as f32,
        muted: it.mute != 0,
        plays: it.state == 0,
        empty: port.is_some_and(|port| port.available == 1),
        port: port.map(|port| text(port.name)).unwrap_or_default(),
        echo: it.monitor != NONE,
        monitor: text(it.monitor_name),
        says: says(lib, it.says),
    }
}

fn playing(lib: &Library, from: *const c_void) -> Playing {
    let it = unsafe { &*from.cast::<InputInfo>() };
    Playing {
        index: it.index,
        sink: it.sink,
        name: text(it.name),
        loud: if it.has_volume != 0 { unsafe { (lib.cvolume_max)(&it.loud) as f32 / FULL as f32 } } else { 1.0 },
        muted: it.mute != 0,
        still: it.corked != 0,
        fixed: it.has_volume == 0 || it.volume_writable == 0,
        says: says(lib, it.says),
    }
}

fn usual(_: &Library, from: *const c_void) -> (String, String) {
    let it = unsafe { &*from.cast::<ServerInfo>() };
    (text(it.sink), text(it.source))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side { Out, In }

impl Pulse {
    /// `tell` hears of everything that changes, on a thread that it mustn't keep or ask anything on.
    pub fn open(name: &str, tell: impl Fn(News) + Send + Sync + 'static) -> Option<Self> {
        let lib = library()?;
        let name = CString::new(name).ok()?;
        // SAFETY: as the library's own pages say: made, started, and only touched while it's locked from then on.
        unsafe {
            let line = (lib.threaded_mainloop_new)();
            if line.is_null() {
                return None;
            }
            let context = (lib.context_new)((lib.threaded_mainloop_get_api)(line), name.as_ptr());
            let pulse = Self { shared: Box::new(Shared { lib, line, tell: Box::new(tell), up: AtomicBool::new(false), over: AtomicBool::new(false) }), context };
            let shared: Ptr = (&raw const *pulse.shared).cast_mut().cast();
            (lib.context_set_state_callback)(context, Some(changed), shared);
            // Without starting a sound server that isn't there.
            if (lib.context_connect)(context, null(), 1, null_mut()) < 0 || (lib.threaded_mainloop_start)(line) < 0 {
                return None;
            }
            let _held = pulse.locked();
            loop {
                match (lib.context_get_state)(context) {
                    4 => break,
                    5 | 6 => {
                        drop(_held);
                        return None;
                    }
                    _ => (lib.threaded_mainloop_wait)(line),
                }
            }
            pulse.shared.up.store(true, Relaxed);
            (lib.context_set_subscribe_callback)(context, Some(heard), shared);
            // Outputs, microphones, programs, the usual ones, and cards.
            let asked = (lib.context_subscribe)(context, 1 | 2 | 4 | 0x80 | 0x200, None, null_mut());
            if !asked.is_null() {
                (lib.operation_unref)(asked);
            }
            drop(_held);
            Some(pulse)
        }
    }

    fn locked(&self) -> Locked<'_> {
        unsafe { (self.shared.lib.threaded_mainloop_lock)(self.shared.line) };
        Locked(&self.shared)
    }

    pub fn is_over(&self) -> bool {
        self.shared.over.load(Relaxed)
    }

    /// Asks something and waits for the answer.
    fn ask<T>(&self, make: fn(&Library, *const c_void) -> T, ask: impl FnOnce(&Library, Ptr, Ptr) -> Ptr) -> Option<Vec<T>> {
        let lib = self.shared.lib;
        let _held = self.locked();
        if self.is_over() {
            return None;
        }
        let mut into = Into { all: Vec::new(), done: false, good: false, shared: &raw const *self.shared, make };
        let asked = ask(lib, self.context, (&raw mut into).cast());
        if asked.is_null() {
            return None;
        }
        // SAFETY: `into` stays until the answer is there or can't come any more.
        unsafe {
            while !(&raw const into.done).read_volatile() && (lib.operation_get_state)(asked) == 0 {
                (lib.threaded_mainloop_wait)(self.shared.line);
            }
            (lib.operation_unref)(asked);
        }
        into.good.then_some(into.all)
    }

    fn tell(&self, ask: impl FnOnce(&Library, Ptr, Ptr) -> Ptr) -> bool {
        self.ask(|_, _| (), ask).is_some()
    }

    pub fn devices(&self, side: Side) -> Option<Vec<Device>> {
        let mut all = self.ask(device, |lib, context, into| unsafe {
            match side {
                Side::Out => (lib.context_get_sink_info_list)(context, each::<DeviceInfo, Device>, into),
                Side::In => (lib.context_get_source_info_list)(context, each::<DeviceInfo, Device>, into),
            }
        })?;
        // For an output that same number is what it can be heard through, which each of them has.
        if side == Side::Out {
            all.iter_mut().for_each(|one| one.echo = false);
        }
        Some(all)
    }

    pub fn playing(&self) -> Option<Vec<Playing>> {
        self.ask(playing, |lib, context, into| unsafe { (lib.context_get_sink_input_info_list)(context, each::<InputInfo, Playing>, into) })
    }

    /// The names of the output and the microphone that programs use unless they were told otherwise.
    pub fn usual(&self) -> Option<(String, String)> {
        self.ask(usual, |lib, context, into| unsafe { (lib.context_get_server_info)(context, only::<ServerInfo, (String, String)>, into) })?.pop()
    }

    pub fn make_usual(&self, side: Side, name: &str) -> bool {
        let Ok(name) = CString::new(name) else { return false };
        self.tell(|lib, context, into| unsafe {
            match side {
                Side::Out => (lib.context_set_default_sink)(context, name.as_ptr(), done, into),
                Side::In => (lib.context_set_default_source)(context, name.as_ptr(), done, into),
            }
        })
    }

    pub fn mute(&self, side: Side, name: &str, on: bool) -> bool {
        let Ok(name) = CString::new(name) else { return false };
        self.tell(|lib, context, into| unsafe {
            match side {
                Side::Out => (lib.context_set_sink_mute_by_name)(context, name.as_ptr(), on.into(), done, into),
                Side::In => (lib.context_set_source_mute_by_name)(context, name.as_ptr(), on.into(), done, into),
            }
        })
    }

    /// Left and right stay as far apart as they are.
    pub fn set_loud(&self, side: Side, name: &str, loud: f32) -> bool {
        let Some(mut now) = self.ask(|_, from| { let it = unsafe { &*from.cast::<DeviceInfo>() }; (text(it.name), it.loud) }, |lib, context, into| unsafe {
            match side {
                Side::Out => (lib.context_get_sink_info_list)(context, each::<DeviceInfo, (String, Loud)>, into),
                Side::In => (lib.context_get_source_info_list)(context, each::<DeviceInfo, (String, Loud)>, into),
            }
        }).and_then(|all| all.into_iter().find(|one| one.0 == name)).map(|one| one.1) else { return false };
        let Ok(name) = CString::new(name) else { return false };
        self.tell(|lib, context, into| unsafe {
            scale(lib, &mut now, loud);
            match side {
                Side::Out => (lib.context_set_sink_volume_by_name)(context, name.as_ptr(), &now, done, into),
                Side::In => (lib.context_set_source_volume_by_name)(context, name.as_ptr(), &now, done, into),
            }
        })
    }

    pub fn set_loud_of(&self, index: u32, loud: f32) -> bool {
        let all = self.ask(|_, from| { let it = unsafe { &*from.cast::<InputInfo>() }; (it.index, it.loud) }, |lib, context, into| unsafe { (lib.context_get_sink_input_info_list)(context, each::<InputInfo, (u32, Loud)>, into) });
        let Some((_, mut now)) = all.and_then(|all| all.into_iter().find(|one| one.0 == index)) else { return false };
        self.tell(|lib, context, into| unsafe {
            scale(lib, &mut now, loud);
            (lib.context_set_sink_input_volume)(context, index, &now, done, into)
        })
    }

    pub fn mute_of(&self, index: u32, on: bool) -> bool {
        self.tell(|lib, context, into| unsafe { (lib.context_set_sink_input_mute)(context, index, on.into(), done, into) })
    }

    /// A program's sound goes to another output.
    pub fn send(&self, index: u32, to: &str) -> bool {
        let Ok(to) = CString::new(to) else { return false };
        self.tell(|lib, context, into| unsafe { (lib.context_move_sink_input_by_name)(context, index, to.as_ptr(), done, into) })
    }

    /// Hears how loud a program is, about thirty times a second, for as long as it's kept. `monitor` is that of its output.
    pub fn meter(self: &Arc<Self>, index: u32, monitor: &str) -> Option<Meter> {
        let lib = self.shared.lib;
        let monitor = CString::new(monitor).ok()?;
        let _held = self.locked();
        if self.is_over() {
            return None;
        }
        // SAFETY: what it hears goes to `peak`, which is there until the stream is gone.
        unsafe {
            let spec = Spec { format: 5, rate: 30, channels: 1 };
            let stream = (lib.stream_new)(self.context, c"Peak".as_ptr(), &spec, null_mut());
            if stream.is_null() {
                return None;
            }
            let peak = Box::new(Peak { lib, loud: AtomicU32::new(0) });
            (lib.stream_set_monitor_stream)(stream, index);
            (lib.stream_set_read_callback)(stream, Some(came), (&raw const *peak).cast_mut().cast());
            let room = Room { most: NONE, target: NONE, before: NONE, least: NONE, piece: 4 };
            // It can't be moved, only hears the loudest of each bit, and doesn't keep an output awake.
            if (lib.stream_connect_record)(stream, monitor.as_ptr(), &room, 1 << 9 | 1 << 11 | 1 << 13 | 1 << 15) < 0 {
                (lib.stream_unref)(stream);
                return None;
            }
            Some(Meter { pulse: self.clone(), stream, peak })
        }
    }
}

unsafe fn scale(lib: &Library, now: &mut Loud, loud: f32) {
    let to = (loud.clamp(0.0, 1.5) * FULL as f32).round() as u32;
    unsafe {
        // All of it quiet says nothing of how far apart they were.
        if (lib.cvolume_max)(now) == 0 {
            now.values[..usize::from(now.channels)].fill(to);
        } else {
            (lib.cvolume_scale)(now, to);
        }
    }
}

struct Locked<'a>(&'a Shared);
impl Drop for Locked<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.lib.threaded_mainloop_unlock)(self.0.line) };
    }
}

impl Drop for Pulse {
    fn drop(&mut self) {
        let lib = self.shared.lib;
        // SAFETY: the thread is gone before what it uses is.
        unsafe {
            {
                let _held = self.locked();
                (lib.context_set_state_callback)(self.context, None, null_mut());
                (lib.context_set_subscribe_callback)(self.context, None, null_mut());
                (lib.context_disconnect)(self.context);
            }
            (lib.threaded_mainloop_stop)(self.shared.line);
            (lib.context_unref)(self.context);
            (lib.threaded_mainloop_free)(self.shared.line);
        }
    }
}

struct Peak { lib: &'static Library, loud: AtomicU32 }
pub struct Meter { pulse: Arc<Pulse>, stream: Ptr, peak: Box<Peak> }
unsafe impl Send for Meter {}

unsafe extern "C" fn came(stream: Ptr, _: usize, peak: Ptr) {
    // SAFETY: see `meter`.
    unsafe {
        let peak = &*peak.cast::<Peak>();
        let (mut data, mut long) = (null::<c_void>(), 0);
        while (peak.lib.stream_peek)(stream, &mut data, &mut long) == 0 && long > 0 {
            if !data.is_null() {
                let most = std::slice::from_raw_parts(data.cast::<f32>(), long / 4).iter().fold(0.0f32, |most, one| most.max(one.abs()));
                peak.loud.store(most.to_bits(), Relaxed);
            }
            (peak.lib.stream_drop)(stream);
        }
    }
}

impl Meter {
    pub fn loud(&self) -> f32 {
        f32::from_bits(self.peak.loud.load(Relaxed))
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        let lib = self.pulse.shared.lib;
        let _held = self.pulse.locked();
        unsafe {
            (lib.stream_set_read_callback)(self.stream, None, null_mut());
            (lib.stream_disconnect)(self.stream);
            (lib.stream_unref)(self.stream);
        }
    }
}

/// Where sound plays now, the usual one first: what each output says of itself. Asked once in a while, so the line isn't kept.
pub fn outputs_now() -> Vec<Device> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    let Some(pulse) = Pulse::open("Outputs", |_| {}) else { return Vec::new() };
    let (Some(all), Some((usual, _))) = (pulse.devices(Side::Out), pulse.usual()) else { return Vec::new() };
    let (mut first, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|one| one.name == usual);
    first.extend(rest.into_iter().filter(|one| one.plays));
    first
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only where there's a sound server, and nothing is changed.
    #[test]
    fn asking_it_is_harmless() {
        let Some(pulse) = Pulse::open("Test", |_| {}) else { return };
        let (out, usual) = (pulse.devices(Side::Out).unwrap(), pulse.usual().unwrap());
        assert!(out.iter().all(|one| !one.name.is_empty() && !one.echo == one.monitor.is_empty() || !one.monitor.is_empty()));
        assert!(usual.0.is_empty() || out.iter().any(|one| one.name == usual.0) || usual.0.starts_with('@'));
        assert!(pulse.playing().is_some() && !pulse.is_over());
        assert!(!pulse.set_loud(Side::Out, "nobody has this name", 0.5) && !pulse.set_loud_of(u32::MAX - 1, 0.5));
    }
}
