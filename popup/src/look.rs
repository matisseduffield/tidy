//! Colours and fonts, the same in every app.

use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke,
    epaint::text::{FontPriority, InsertFontFamily},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
#[cfg(windows)]
use std::{os::windows::io::AsRawHandle, ptr};
#[cfg(windows)]
use windows_sys::Win32::{Foundation::CloseHandle, System::Memory::*};

pub const WIDTH: f32 = 304.0;
pub const CORNER: u8 = 14;
/// Room around the popup for its shadow. The window is this much bigger on every side.
pub const ROOM: f32 = 28.0;

pub const PANEL: Color32 = Color32::from_rgb(0x16, 0x18, 0x1A);
pub const TEXT: Color32 = Color32::from_rgb(0xF5, 0xF6, 0xF7);
pub const QUIET: Color32 = Color32::from_rgb(0x9C, 0xA1, 0xA6);
pub const BLUE: Color32 = Color32::from_rgb(0x3F, 0x82, 0xEE);
pub const GREEN: Color32 = Color32::from_rgb(0x3E, 0xCF, 0x8E);
pub const AMBER: Color32 = Color32::from_rgb(0xFF, 0xB8, 0x4D);
pub const RED: Color32 = Color32::from_rgb(0xFF, 0x60, 0x78);

pub const SHADOW: Shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: Color32::from_black_alpha(110) };

pub fn white(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// The popup itself: its shadow, its dark sheet and a hairline around it.
pub fn sheet(painter: &egui::Painter, rect: egui::Rect) {
    let corner = CornerRadius::same(CORNER);
    painter.add(SHADOW.as_shape(rect, corner));
    painter.rect(rect, corner, PANEL, Stroke::new(1.0, white(26)), egui::StrokeKind::Inside);
}

/// Which of Windows' own fonts have a letter that Inter lacks, the best first. Every Windows has them.
fn has(letter: char) -> &'static [&'static str] {
    match letter as u32 {
        0x0900..=0x0DFF => &["Nirmala.ttf", "Nirmala.ttc"],
        0x0E00..=0x0EFF | 0x1780..=0x17FF => &["LeelawUI.ttf"],
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7FF => &["malgun.ttf"],
        0x3040..=0x30FF | 0x31F0..=0x31FF => &["YuGothM.ttc", "msgothic.ttc"],
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => &["msyh.ttc", "YuGothM.ttc", "msgothic.ttc"],
        0x1F000..=0x1FBFF => &["seguiemj.ttf", "seguisym.ttf"],
        _ => &["segoeui.ttf", "seguiemj.ttf", "seguisym.ttf"],
    }
}

/// Names in other scripts, which would be a row of boxes. The fonts are big, so each is only opened once there's a letter for it.
fn lend(ctx: &egui::Context, folder: PathBuf) {
    let read = Arc::new(Mutex::new(HashMap::<&str, Option<egui::FontData>>::new()));
    // Each is asked in turn, until one's font really has the letter.
    for turn in 0..3 {
        let (folder, read) = (folder.clone(), read.clone());
        ctx.add_font_provider(Arc::new(move |asked: &egui::FallbackRequest<'_>| {
            let name = *has(asked.cluster.chars().next()?).get(turn)?;
            let data = read.lock().unwrap().entry(name).or_insert_with(|| Mapped::open(&folder.join(name)).map(|font| egui::FontData::from_blob(Arc::new(font), 0))).clone()?;
            Some(egui::FontInsert::new(name, data, vec![InsertFontFamily { family: asked.family.clone(), priority: FontPriority::Lowest }]))
        }));
    }
}

/// A file as if it were in memory. Only the parts that are looked at really are, and Windows shares those with everyone who uses the same
/// font. The one with emoji alone would take 12 MB otherwise, for as long as the program runs.
#[cfg(windows)]
struct Mapped {
    start: MEMORY_MAPPED_VIEW_ADDRESS,
    long: usize,
}

// It's only ever read, and Windows lets nobody make the file shorter meanwhile.
#[cfg(windows)]
unsafe impl Send for Mapped {}
#[cfg(windows)]
unsafe impl Sync for Mapped {}

#[cfg(windows)]
impl Mapped {
    fn open(path: &Path) -> Option<Self> {
        let file = std::fs::File::open(path).ok()?;
        let long = usize::try_from(file.metadata().ok()?.len()).ok().filter(|long| *long > 0)?;
        unsafe {
            let map = CreateFileMappingW(file.as_raw_handle(), ptr::null(), PAGE_READONLY, 0, 0, ptr::null());
            if map.is_null() {
                return None;
            }
            let start = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
            // What's seen of it stays without this.
            CloseHandle(map);
            (!start.Value.is_null()).then_some(Self { start, long })
        }
    }
}

#[cfg(windows)]
impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.start.Value.cast(), self.long) }
    }
}

#[cfg(windows)]
impl Drop for Mapped {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.start) };
    }
}

/// Only for the tests, where there's no Windows.
#[cfg(not(windows))]
struct Mapped(Vec<u8>);
#[cfg(not(windows))]
impl Mapped {
    fn open(path: &Path) -> Option<Self> {
        std::fs::read(path).ok().map(Self)
    }
}
#[cfg(not(windows))]
impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

pub fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes, families) in [
        ("inter", include_bytes!("../Inter-Medium.otf").as_slice(), &[FontFamily::Proportional, FontFamily::Monospace][..]),
        ("inter-bold", include_bytes!("../Inter-SemiBold.otf").as_slice(), &[FontFamily::Name("bold".into())]),
    ] {
        fonts.font_data.insert(name.into(), egui::FontData::from_static(bytes).into());
        for family in families {
            fonts.families.insert(family.clone(), vec![name.to_owned()]);
        }
    }
    ctx.set_fonts(fonts);
    #[cfg(windows)]
    lend(ctx, std::env::var_os("WINDIR").map(PathBuf::from).unwrap_or_default().join("Fonts"));
    #[cfg(target_os = "linux")]
    crate::letters::lend(ctx);
    ctx.set_theme(egui::Theme::Dark);
    // Ctrl and plus would make everything bigger until the next start.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    ctx.all_styles_mut(|style| {
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.panel_fill = Color32::TRANSPARENT;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_that_inter_lacks_comes_from_windows() {
        let folder = std::env::temp_dir().join(format!("popup-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // It only has the one, and that isn't in the first font that's tried.
        std::fs::write(folder.join("YuGothM.ttc"), include_bytes!("../one-letter.ttf")).unwrap();
        let ctx = egui::Context::default();
        style(&ctx);
        ctx.set_font_providers(Vec::new());
        // How wide it is, which is nothing for one that nobody has.
        let wide = |letter: char| {
            let mut wide = [0.0; 2];
            let mut out = ctx.run_ui(Default::default(), |ui| wide = [medium(100.0), bold(100.0)].map(|font| ui.fonts_mut(|fonts| fonts.glyph_width(&font, letter))));
            out.textures_delta.clear();
            wide
        };
        let (boxed, plain) = (wide('\u{65E5}'), wide('a'));
        lend(&ctx, folder.clone());
        assert_eq!(wide('\u{65E5}'), [100.0; 2]);
        assert_ne!(boxed, [100.0; 2]);
        assert_eq!((wide('\u{65E6}'), wide('a')), (boxed, plain), "nobody has the first, and Inter has the other");
        // Until then the font is in use.
        drop(ctx);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_emoji_keeps_its_own_colours() {
        let folder = std::env::temp_dir().join(format!("popup-emoji-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // It has one red square, as a face and as a star.
        std::fs::write(folder.join("seguiemj.ttf"), include_bytes!("../one-emoji.ttf")).unwrap();
        let ctx = egui::Context::default();
        style(&ctx);
        ctx.set_font_providers(Vec::new());
        lend(&ctx, folder.clone());
        let coloured = |words: &str| {
            let mut all = Vec::new();
            let mut out = ctx.run_ui(Default::default(), |ui| {
                let galley = ui.painter().layout_no_wrap(words.into(), bold(40.0), TEXT);
                all = galley.rows.iter().flat_map(|row| row.glyphs.iter().map(|glyph| glyph.is_color)).collect();
            });
            out.textures_delta.clear();
            all
        };
        assert_eq!(coloured("a\u{1F600}b\u{2B50}"), [false, true, false, true]);
        drop(ctx);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
