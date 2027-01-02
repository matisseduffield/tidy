//! Small sounds, made up from a few soft tones. Nothing is loaded, and nothing plays unless the app was told to.

use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    /// The popup comes up.
    Open,
    /// Another page.
    Page,
    /// Something is switched or picked.
    Tick,
    /// It's done.
    Done,
    /// That didn't work.
    No,
}

const RATE: u32 = 44_100;

/// When it starts and how long it rings in seconds, how high it is in hertz, and how loud.
type Tone = (f32, f32, f32, f32);

impl Sound {
    fn tones(self) -> &'static [Tone] {
        match self {
            Self::Open => &[(0.0, 0.10, 523.3, 0.5), (0.045, 0.16, 784.0, 0.5)],
            Self::Page => &[(0.0, 0.07, 659.3, 0.4)],
            Self::Tick => &[(0.0, 0.035, 1046.5, 0.45), (0.0, 0.02, 2093.0, 0.12)],
            Self::Done => &[(0.0, 0.16, 659.3, 0.4), (0.075, 0.18, 784.0, 0.4), (0.15, 0.34, 1046.5, 0.45)],
            Self::No => &[(0.0, 0.12, 311.1, 0.5), (0.09, 0.2, 233.1, 0.5)],
        }
    }

    /// As a whole WAV file. `loud` goes from 0 to 1.
    pub fn wave(self, loud: f32) -> Vec<u8> {
        let long = self.tones().iter().map(|(from, rings, ..)| from + rings).fold(0.0, f32::max) + 0.03;
        let many = (long * RATE as f32) as u32;
        let mut file = Vec::with_capacity(44 + many as usize * 2);
        file.extend(b"RIFF");
        file.extend((36 + many * 2).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        // Plain numbers, one channel.
        file.extend([1, 0, 1, 0]);
        file.extend(RATE.to_le_bytes());
        file.extend((RATE * 2).to_le_bytes());
        file.extend([2, 0, 16, 0]);
        file.extend(b"data");
        file.extend((many * 2).to_le_bytes());
        for at in 0..many {
            let now = at as f32 / RATE as f32;
            let sum: f32 = self.tones().iter().map(|&(from, rings, high, much)| {
                let gone = now - from;
                if gone < 0.0 { return 0.0 }
                // It swells in a few thousandths, so that it doesn't click, and dies away.
                let swell = (gone / 0.004).min(1.0);
                let fade = (-gone / rings * 4.5).exp();
                much * swell * fade * ((TAU * high * gone).sin() + 0.18 * (TAU * high * 2.0 * gone).sin())
            }).sum();
            // Quiet by the very end, whatever still rings.
            let end = ((many - at) as f32 / (0.02 * RATE as f32)).min(1.0);
            let whole = (sum * end * loud.clamp(0.0, 1.0) * 0.6).clamp(-1.0, 1.0);
            file.extend(((whole * f32::from(i16::MAX)) as i16).to_le_bytes());
        }
        file
    }

    /// Starts it and goes on at once. `percent` is how loud.
    #[cfg(windows)]
    pub fn play(self, percent: u8) {
        use std::{collections::HashMap, sync::{LazyLock, Mutex}};
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        // Windows reads them while they play, so they're kept for good. There are only a few.
        static MADE: LazyLock<Mutex<HashMap<(Sound, u8), &'static [u8]>>> = LazyLock::new(Mutex::default);
        let wave = *MADE.lock().unwrap().entry((self, percent)).or_insert_with(|| self.wave(f32::from(percent) / 100.0).leak());
        unsafe { PlaySoundW(wave.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
    }

    #[cfg(target_os = "linux")]
    pub fn play(self, percent: u8) {
        crate::desk::play(self.wave(f32::from(percent) / 100.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_whole_files_that_start_and_end_in_silence() {
        for sound in [Sound::Open, Sound::Page, Sound::Tick, Sound::Done, Sound::No] {
            let file = sound.wave(1.0);
            let says = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
            assert_eq!((says(4) + 8, says(40) + 44), (file.len(), file.len()));
            let dots: Vec<i32> = file[44..].chunks_exact(2).map(|two| i32::from(i16::from_le_bytes([two[0], two[1]]))).collect();
            let most = dots.iter().map(|dot| dot.abs()).max().unwrap();
            assert!((3000..30_000).contains(&most), "{sound:?} {most}");
            assert!(dots[0].abs() < 50 && dots.last().unwrap().abs() < 50);
            // No jump that would be heard as a click.
            assert!(dots.windows(2).all(|two| (two[1] - two[0]).abs() < 4000), "{sound:?}");
            assert!(sound.wave(0.0)[44..].iter().all(|byte| *byte == 0));
        }
    }
}
