//! Whether a picture that's drawn while its window can't be seen is there once it can. Opens small red windows in the middle of the
//! screen for a moment. Windows only.
#[cfg(windows)]
mod only {
    use eframe::egui::TexturesDelta;
    use popup::d3d::{Album, Card, Drawer};
    use std::{thread::sleep, time::Duration};
    use windows_sys::{Win32::{Foundation::HWND, Graphics::{Dwm::*, Gdi::*}, UI::WindowsAndMessaging::*}, w};

    const SIZE: [u32; 2] = [200, 120];

    fn wait(ms: u64) {
        let end = std::time::Instant::now() + Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
            sleep(Duration::from_millis(2));
        }
    }

    fn cloak(window: HWND, on: bool) {
        let on = i32::from(on);
        unsafe { DwmSetWindowAttribute(window, DWMWA_CLOAK as u32, (&raw const on).cast(), 4) };
    }

    fn there(x: i32, y: i32) -> bool {
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            let dot = GetPixel(screen, x + 100, y + 60);
            ReleaseDC(std::ptr::null_mut(), screen);
            dot == 0x0000FF
        }
    }

    pub fn main() {
        let (x, y) = unsafe { (GetSystemMetrics(SM_CXSCREEN) / 2 - 100, GetSystemMetrics(SM_CYSCREEN) / 2 - 60) };
        for (name, cloaked, aside, hidden) in [("in plain sight", false, false, false), ("cloaked", true, false, false), ("off to the side", false, true, false), ("hidden", false, false, true), ("cloaked and off to the side", true, true, false)] {
            for round in 1..=3 {
                unsafe {
                    let window = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("Static"), w!("Unseen"), WS_POPUP, if aside { -30_000 } else { x }, y, SIZE[0] as i32, SIZE[1] as i32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
                    cloak(window, cloaked);
                    if !hidden {
                        ShowWindow(window, SW_SHOWNOACTIVATE);
                    }
                    wait(60);
                    let mut drawer = Card::find().and_then(|card| Drawer::with(card, Some(window as isize), SIZE)).expect("a graphics card");
                    let mut said = Vec::new();
                    // Twice, as the first one after it was made may be another matter.
                    for _ in 0..2 {
                        drawer.draw(SIZE, 1.0, [1.0, 0.0, 0.0, 1.0], &[], &mut Album::default(), &mut TexturesDelta::default()).unwrap();
                        said.push(drawer.present().unwrap());
                        wait(20);
                    }
                    let before = drawer.shows();
                    cloak(window, false);
                    SetWindowPos(window, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    wait(150);
                    println!("{name}, {round}: shown, says Windows {said:?}, would show {before}; seen afterwards: really there {}, would show {}", there(x, y), drawer.shows());
                    drop(drawer);
                    DestroyWindow(window);
                    wait(30);
                }
            }
        }
    }
}

fn main() {
    #[cfg(windows)]
    only::main();
}
