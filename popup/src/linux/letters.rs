//! Letters that Inter lacks, from whatever fonts this desktop has. Fontconfig knows which one has a letter.

use eframe::egui::{
    self, FontData, FontFamily,
    epaint::text::{FontPriority, InsertFontFamily},
};
use std::{
    collections::HashMap,
    fs::File,
    os::fd::AsRawFd,
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

/// A file as if it were in memory. Only the parts that are looked at really are, and they're shared with everyone who uses the same font.
struct Mapped { start: *const u8, long: usize }

// It's only ever read.
unsafe impl Send for Mapped {}
unsafe impl Sync for Mapped {}

impl Mapped {
    fn open(path: &str) -> Option<Self> {
        let file = File::open(path).ok()?;
        let long = usize::try_from(file.metadata().ok()?.len()).ok().filter(|long| *long > 0)?;
        let start = unsafe { libc::mmap(std::ptr::null_mut(), long, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), 0) };
        (start != libc::MAP_FAILED).then_some(Self { start: start.cast(), long })
    }
}

impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.start, self.long) }
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.start.cast_mut().cast(), self.long) };
    }
}

#[derive(Default)]
struct Known {
    /// Letters next to each other are nearly always in the same font, so it's asked once for each 256. Emoji are asked for one by one.
    files: HashMap<u32, Option<(String, u32)>>,
    fonts: HashMap<(String, u32), Option<FontData>>,
}

fn ask(letter: u32) -> Option<(String, u32)> {
    let wanted = if (0x1F000..0x1FC00).contains(&letter) { format!("emoji:charset={letter:x}") } else { format!("sans:charset={letter:x}") };
    let said = Command::new("fc-match").args(["-f", "%{file}\n%{index}", &wanted]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let said = String::from_utf8(said.stdout).ok()?;
    let (file, index) = said.split_once('\n')?;
    // The rest of that number is which kind of a font that can change.
    Some((file.to_owned(), index.trim().parse::<u32>().ok()? & 0xFFFF))
}

/// Names in other scripts, which would be a row of boxes. The fonts are big, so each is only opened once there's a letter for it.
pub fn lend(ctx: &egui::Context) {
    let known = Mutex::new(Known::default());
    ctx.add_font_provider(Arc::new(move |asked: &egui::FallbackRequest<'_>| {
        let letter = asked.cluster.chars().next()? as u32;
        let mut known = known.lock().unwrap();
        let Known { files, fonts } = &mut *known;
        let place = files.entry(if letter >= 0x1F000 { letter } else { letter >> 8 }).or_insert_with(|| ask(letter)).clone()?;
        let data = fonts.entry(place.clone()).or_insert_with(|| Mapped::open(&place.0).map(|font| FontData::from_blob(Arc::new(font), place.1))).clone()?;
        Some(egui::FontInsert::new(&format!("{}:{}", place.0, place.1), data, vec![InsertFontFamily { family: FontFamily::clone(&asked.family), priority: FontPriority::Lowest }]))
    }));
}
