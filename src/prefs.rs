//! What's remembered between two starts.

use crate::{backup::To, clean::Rules, disk, find::Part, machine::Junk, startup::Weight};
use serde::{Deserialize, Serialize};
use std::{collections::{HashMap, HashSet}, path::{Path, PathBuf}};

/// Which page the window opens on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum First { #[default] Drives, Clean, Apps, Startup, Backup }

/// How a drive is shown at first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shown { #[default] Map, Folders, Kinds }

/// The keys that open Find from anywhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keys { None, AltSpace, CtrlSpace, #[default] WinAltSpace }

impl Keys {
    pub fn name(self) -> &'static str { ["Off", "Alt + Space", "Ctrl + Space", "Win + Alt + Space"][self as usize] }

    /// The way Windows wants them: which are held down, and the one that's pressed.
    pub fn codes(self) -> Option<(u32, u32)> {
        match self { Self::None => None, Self::AltSpace => Some((1, 0x20)), Self::CtrlSpace => Some((2, 0x20)), Self::WinAltSpace => Some((9, 0x20)) }
    }
}

/// How often copies are made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Often { ByHand, #[default] Hourly, Daily }

/// How much of the PC going through a drive may use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Speed { Gentle, #[default] Normal, Fast }

impl Speed {
    pub fn helpers(self, cores: usize) -> usize {
        match self {
            Self::Gentle => 2,
            // Measured with 400,000 folders: 12 are a third of a second faster and take a quarter more of the processor, as they wait for each other inside Windows.
            Self::Normal => (cores / 2).clamp(2, 8),
            Self::Fast => cores.clamp(4, 24),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub anchor: Option<(i32, i32)>,
    /// How much work each app was, measured just after signing in to Windows. Up to 0.7.2 it was also measured hours later, and then all
    /// were heavy. That's why what was kept as `weights` doesn't count any more.
    #[serde(rename = "weighed")]
    pub weights: HashMap<String, Weight>,

    pub first: First,
    /// Whether the popup counts what's used instead of what's free.
    pub used: bool,
    pub usb: bool,
    /// How loud its sounds are, in percent. 0 for none.
    pub sounds: u8,
    /// What isn't picked by itself, of the kinds that nobody misses. The others never are.
    pub unpicked: Vec<Junk>,
    /// For how many days a temporary file is left alone.
    pub rest_days: u32,
    /// After how many days a download is old.
    pub old_days: u32,
    /// What was thrown away less than this many days ago stays in the Recycle Bin. 0 for none of it.
    pub bin_days: u32,
    /// What someone unpicked by hand, of what can go. It stays that way until they pick it again.
    pub stays: HashSet<PathBuf>,

    /// Tells when less than this many percent of a drive is free. 0 for never.
    pub full_at: u32,
    pub tell_starts: bool,
    /// Tells when this many GB can go. 0 for never.
    pub clear_at: u32,

    pub keys: Keys,
    /// What Find leaves out.
    pub unfound: Vec<Part>,
    /// Whether it looks on every drive instead of only in someone's own folder.
    pub everywhere: bool,
    /// Before anything's typed it shows no files, for when someone's looking along.
    pub only_apps: bool,
    /// How often each thing was opened from there, and when last, so that it comes first.
    pub opened: HashMap<String, (u32, u64)>,

    pub often: Often,
    /// The drive that copies go to. None until one was picked, and then it's the one with the most room.
    pub copy_to: Option<char>,
    /// The place that was chosen in Kit, as it was last, if copies go there. They then move along when it changes.
    pub copy_kit: Option<To>,
    /// After how many days an old copy goes. 0 for never.
    pub copy_days: u32,
    /// Tells when something couldn't be copied for days.
    pub tell_copies: bool,
    pub told_copies: bool,

    pub drives_on: Shown,
    /// After how many days without a change a file counts as untouched.
    pub untouched_days: u32,
    /// From how many MB files are compared to find those that are there twice.
    pub twins_from: u32,
    /// Every how many days the sizes of folders are looked at by itself, to know what grew. 0 for only when someone looks.
    pub remember_days: u32,

    pub advanced: bool,
    pub speed: Speed,
    /// Whether the map of a drive is kept when the window closes.
    pub keep_maps: bool,
    pub by_name: bool,
    /// Whether the page with apps also shows what other apps need to run, and drivers.
    pub parts: bool,
    pub still: bool,

    /// What's been told already, so that it's only told once.
    pub told: HashSet<char>,
    pub told_clear: bool,
    /// Everything that starts along, as far as it's been told. None if nobody's looked yet.
    pub seen: Option<HashSet<String>>,
    /// When what can go was last added up for this, in seconds since 1970.
    pub counted: u64,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            anchor: None, weights: HashMap::new(),
            first: First::Drives, used: false, usb: false, sounds: 0, unpicked: vec![], rest_days: 2, old_days: 90, bin_days: 30, stays: HashSet::new(),
            full_at: 0, tell_starts: false, clear_at: 0,
            keys: Keys::default(), unfound: vec![], everywhere: false, only_apps: false, opened: HashMap::new(),
            often: Often::Hourly, copy_to: None, copy_kit: None, copy_days: 90, tell_copies: true, told_copies: false,
            drives_on: Shown::Map, untouched_days: 365, twins_from: 1, remember_days: 0,
            advanced: false, speed: Speed::Normal, keep_maps: true, by_name: false, parts: false, still: false,
            told: HashSet::new(), told_clear: false, seen: None, counted: 0,
        }
    }
}

impl Prefs {
    pub fn load(path: &Path) -> Self {
        disk::load(path).unwrap_or_default()
    }

    /// Whatever the file says, a temporary file always gets its two days and a download its month.
    pub fn rules(&self) -> Rules {
        Rules::days(self.rest_days, self.old_days).bin(self.bin_days)
    }

    pub fn picks(&self, junk: Junk) -> bool {
        junk.safe() && !self.unpicked.contains(&junk)
    }

    /// Whether there's anything to look out for while nobody's looking.
    pub fn watches(&self) -> bool {
        self.full_at > 0 || self.tell_starts || self.clear_at > 0 || self.remember_days > 0
    }

    pub fn finds(&self) -> Vec<Part> {
        [Part::Apps, Part::Files, Part::Settings].into_iter().filter(|part| !self.unfound.contains(part)).collect()
    }

    /// Remembers that something was opened, but only the last few hundred.
    pub fn count_opened(&mut self, id: String, now: u64) {
        let known = self.opened.entry(id).or_default();
        *known = (known.0 + 1, now);
        if self.opened.len() > 300
            && let Some(oldest) = self.opened.iter().min_by_key(|(_, (_, at))| *at).map(|(id, _)| id.clone())
        {
            self.opened.remove(&oldest);
        }
    }

    /// The way it came. What was measured and where the icon is aren't settings.
    pub fn reset(&mut self) {
        // Nor is what was opened, what should stay, or where the copies are already.
        *self = Self { anchor: self.anchor, weights: std::mem::take(&mut self.weights), opened: std::mem::take(&mut self.opened), stays: std::mem::take(&mut self.stays), copy_to: self.copy_to, copy_kit: self.copy_kit.take(), ..Self::default() };
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        disk::write(path, &serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?)
    }
}
