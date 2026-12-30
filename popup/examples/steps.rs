//! What the window and its drawing cost: memory and time from a quiet start, through opening, to a rest. Nothing is seen of it, as the
//! window is cloaked. Windows only.
#[cfg(windows)]
mod only {
    use eframe::egui;
    use popup::{look, run};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::{Foundation::HWND, Graphics::Dwm::*, UI::WindowsAndMessaging::*};

    #[repr(C)]
    #[derive(Default)]
    struct Counters { size: u32, faults: u32, peak: usize, all: usize, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize, promised: usize, own: usize, shared: u64 }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(process: *mut core::ffi::c_void, to: *mut Counters, size: u32) -> i32;
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
    }

    /// All in memory, what's only this program's, and what's set aside, in MB. The middle one needs Windows 10 22H2.
    fn say(what: &str) {
        let mut now = Counters { size: size_of::<Counters>() as u32, ..Default::default() };
        unsafe {
            if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut now, now.size) == 0 {
                now.size = size_of::<Counters>() as u32 - 16;
                K32GetProcessMemoryInfo(GetCurrentProcess(), &mut now, now.size);
            }
        }
        let mb = |bytes: usize| bytes as f64 / 1048576.0;
        println!("{what:<44} all {:6.1}   own {:6.1}   set aside {:6.1}", mb(now.all), mb(now.own), mb(now.promised));
    }

    struct App { stage: usize, since: Instant, frames: u32, window: HWND }

    impl App {
        fn next(&mut self) {
            (self.stage, self.since, self.frames) = (self.stage + 1, Instant::now(), 0);
        }

        fn open(&mut self) {
            self.next();
            unsafe {
                SetWindowPos(self.window, HWND_TOPMOST, 300, 200, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
                ShowWindow(self.window, SW_SHOWNOACTIVATE);
            }
        }
    }

    impl eframe::App for App {
        fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
            let gone = self.since.elapsed();
            let after = |seconds: f32| gone > Duration::from_secs_f32(seconds);
            match self.stage {
                0 if after(0.5) => { unsafe { ShowWindow(self.window, SW_HIDE) }; self.next(); }
                1 if after(2.0) => { say("quiet start, never opened"); self.open(); }
                2 | 5 | 9 if after(1.5) => { say("open for a while"); unsafe { ShowWindow(self.window, SW_HIDE) }; self.next(); }
                3 if after(1.0) => { say("just closed"); self.next(); }
                4 if after(1.0) => self.open(),
                6 if after(23.0) => { say("at rest again"); self.open(); self.stage = 8; self.next(); }
                10 if after(23.0) => { self.next(); run::soon(); }
                11 if after(1.0) => { say("at rest, and the pointer came to the icon"); self.open(); }
                12 if after(1.0) => std::process::exit(0),
                _ => {}
            }
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
            self.frames += 1;
            if self.frames <= 4 {
                println!("    opening {}: frame {} begins after {:.1} ms", self.stage, self.frames, self.since.elapsed().as_secs_f64() * 1000.0);
                ui.ctx().request_repaint();
            }
            let rect = ui.max_rect().shrink(look::ROOM);
            look::sheet(ui.painter(), rect);
            for (i, words) in ["Area", "Window", "Full screen", "Scrolling", "Recent shots 0123456789", "Settings"].iter().enumerate() {
                ui.painter().text(rect.min + egui::vec2(16.0, 20.0 + i as f32 * 30.0), egui::Align2::LEFT_CENTER, words, if i % 2 == 0 { look::bold(14.0) } else { look::medium(13.0) }, look::TEXT);
            }
        }
    }

    pub fn main() {
        say("start");
        let look = egui::ViewportBuilder::default().with_title("PopupSteps").with_decorations(false).with_transparent(true).with_resizable(false).with_taskbar(false).with_active(false).with_mouse_passthrough(true).with_mouse_passthrough(true)
            .with_position([-10_000.0, -10_000.0]).with_inner_size([look::WIDTH + 2.0 * look::ROOM, 386.0]);
        let went = run::window_of(look, |cc| {
            look::style(&cc.egui_ctx);
            let title: Vec<u16> = "PopupSteps\0".encode_utf16().collect();
            let window = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            let on = 1i32;
            unsafe { DwmSetWindowAttribute(window, DWMWA_CLOAK as u32, (&raw const on).cast(), 4) };
            Box::new(App { stage: 0, since: Instant::now(), frames: 0, window })
        });
        println!("{went:?}");
    }
}

fn main() {
    #[cfg(windows)]
    only::main();
}
