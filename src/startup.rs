//! Apps that start with Windows, and whether they're on.

/// How Windows remembers that someone switched one off: the first byte is odd. Nothing there means on.
pub fn is_on(remembered: Option<&[u8]>) -> bool {
    remembered.and_then(|bytes| bytes.first()).is_none_or(|first| first & 1 == 0)
}

/// What Task Manager writes too, so the two always agree and it can be switched back.
pub fn remember(on: bool, filetime: u64) -> [u8; 12] {
    let mut bytes = [0; 12];
    bytes[0] = if on { 2 } else { 3 };
    if !on { bytes[4..].copy_from_slice(&filetime.to_le_bytes()) }
    bytes
}

/// The program in a start-up line, without what it's told to do.
pub fn program(line: &str) -> &str {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        return rest.split('"').next().unwrap_or(rest);
    }
    // Without quotes a path may have spaces, so it ends where ".exe" does.
    let low = line.to_ascii_lowercase();
    match low.match_indices(".exe").map(|(at, _)| at + 4).find(|&end| low[end..].chars().next().is_none_or(char::is_whitespace)) {
        Some(end) => &line[..end],
        None => line.split_whitespace().next().unwrap_or(""),
    }
}

/// Some programs only start another one, which sits beside them or in a folder for its version: `Update.exe --processStart Chat.exe`.
pub fn started_by(line: &str) -> Option<&str> {
    let (_, rest) = line.split_once("--processStart")?;
    let rest = rest.trim_start_matches(['=', ' ']);
    let name = match rest.strip_prefix('"') {
        Some(rest) => rest.split('"').next(),
        None => rest.split_whitespace().next(),
    }?;
    // Only a name: it's looked for beside the program, never somewhere else.
    (!name.is_empty() && !name.contains(['/', '\\', ':'])).then_some(name)
}

/// The best thing to call it: what the program calls itself, unless that says nothing, or else what Windows has it down as.
pub fn name(own: Option<&str>, key: &str) -> String {
    const NOTHING: [&str; 8] = ["update", "updater", "launcher", "setup", "helper", "app", "application", "electron"];
    if key.eq_ignore_ascii_case("SecurityHealth") { return "Windows Security".into() }
    if let Some(own) = own.map(str::trim) {
        let low = own.to_lowercase();
        let address = low.contains("://") || low.starts_with("www.") || !low.contains(' ') && [".com", ".net", ".org", ".io"].iter().any(|end| low.ends_with(end));
        if !own.is_empty() && !address && !NOTHING.contains(&low.as_str()) { return own.to_owned() }
    }
    // Windows and browsers put a long number behind the name.
    let key = match key.rsplit_once('_') {
        Some((name, number)) if !name.is_empty() && number.len() >= 12 && number.chars().all(|c| c.is_ascii_hexdigit()) => name,
        _ => key,
    };
    apart(key)
}

/// `NightRecorder` as two words. Names that already have spaces are left as they are.
fn apart(name: &str) -> String {
    if name.contains(' ') { return name.to_owned() }
    let letters: Vec<char> = name.chars().map(|c| if c == '_' { ' ' } else { c }).collect();
    let mut words = String::new();
    for (at, c) in letters.iter().enumerate() {
        // Three small letters before it, so that names such as OneDrive, iTunes and McAfee stay whole.
        if c.is_uppercase() && at >= 3 && letters[at - 3..at].iter().all(|c| c.is_lowercase()) && letters.get(at + 1).is_some_and(|c| c.is_lowercase()) { words.push(' ') }
        words.push(*c);
    }
    words.trim().to_owned()
}

/// Whether an app from the Microsoft Store is on, from the number Windows keeps for it. None if it isn't one of those numbers.
pub fn store_is_on(state: u32) -> Option<bool> {
    // Off, off by the person, on, off by the PC's owner, on by the PC's owner.
    [false, false, true, false, true].get(state as usize).copied()
}

/// Which app in a Store package this start-up task belongs to, from the list the package comes with.
pub fn store_app(manifest: &str, task: &str) -> Option<String> {
    let at = [format!("TaskId=\"{task}\""), format!("TaskId='{task}'")].iter().find_map(|words| manifest.find(words))?;
    let above = &manifest[..at];
    let from = above.match_indices("<Application").map(|(at, _)| at).filter(|&at| above[at + 12..].starts_with(char::is_whitespace)).last()?;
    let tag = above[from..].split('>').next()?;
    let id = tag.split_whitespace().find_map(|part| part.strip_prefix("Id="))?;
    let id = id.trim_matches(['"', '\'', '/']);
    (!id.is_empty()).then(|| id.to_owned())
}

/// The part of a package's full name that stays the same when it's updated.
pub fn family(full: &str) -> Option<String> {
    let parts: Vec<&str> = full.split('_').collect();
    // The fourth part is for packages that only hold pictures or a language.
    let [name, _, _, "", publisher] = parts[..] else { return None };
    Some(format!("{name}_{publisher}"))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
pub enum Weight { Light, Medium, Heavy }

impl Weight {
    pub fn name(self) -> &'static str {
        ["Light", "Medium", "Heavy"][self as usize]
    }
}

/// Where Windows has it written down.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Place {
    /// For this person.
    Mine,
    /// For everyone on this PC. Only an administrator can change these.
    Everyone,
    /// The same, for older programs.
    Old,
    /// A shortcut in the Startup folder.
    Folder,
    /// The same, in the folder for everyone.
    Shared,
    /// An app from the Microsoft Store.
    Store,
}

/// Something that starts along with Windows.
#[derive(Clone, Debug)]
pub struct Start {
    pub place: Place,
    /// What Windows calls it there.
    pub key: String,
    pub name: String,
    pub on: bool,
    pub weight: Option<Weight>,
    pub picture: Option<std::sync::Arc<image::RgbaImage>>,
}

impl Start {
    pub fn id(&self) -> String {
        format!("{:?}/{}", self.place, self.key)
    }
}

/// Windows can have the same app down more than once. Then each says what's different about it.
pub fn tell_apart(starts: &mut [Start]) {
    let twice = |starts: &[Start]| -> Vec<bool> { starts.iter().map(|one| starts.iter().filter(|other| other.name.eq_ignore_ascii_case(&one.name)).count() > 1).collect() };
    let plain = |words: &str| words.to_lowercase().replace([' ', '_'], "");
    let same = twice(starts);
    for (start, _) in starts.iter_mut().zip(same).filter(|(_, twice)| *twice) {
        // A part of an app, such as its setup, goes by the name Windows has for it.
        if matches!(start.place, Place::Mine | Place::Everyone | Place::Old) && !plain(&start.name).contains(&plain(&start.key)) { start.name = name(None, &start.key) }
    }
    let same = twice(starts);
    for (start, _) in starts.iter_mut().zip(same).filter(|(_, twice)| *twice) {
        match start.place {
            Place::Mine => {}
            Place::Everyone | Place::Old | Place::Shared => start.name += " (everyone)",
            Place::Folder => start.name += " (shortcut)",
            Place::Store => start.name += " (Store)",
        }
    }
}

/// Those that are on first, and of those the heaviest.
pub fn sort(starts: &mut [Start]) {
    starts.sort_by(|a, b| (b.on, b.weight).cmp(&(a.on, a.weight)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// From how long it kept the processor busy while starting. The same limits as Task Manager's Low, Medium and High.
pub fn weight(processor_ms: u64) -> Weight {
    match processor_ms {
        1000.. => Weight::Heavy,
        300.. => Weight::Medium,
        _ => Weight::Light,
    }
}

/// How long after it was started an app still counts as starting, in milliseconds. It's measured a minute and a half after signing in.
pub const STARTING: u64 = 300_000;

/// How heavy starting was, if that's what's been going on until now. One that's been running for hours was busy with other things too.
pub fn measured(processor_ms: u64, running_ms: u64) -> Option<Weight> {
    (running_ms < STARTING).then(|| weight(processor_ms))
}

/// Until that has been measured: from how much memory it takes, as that's what has to be loaded.
pub fn guess(memory: u64) -> Weight {
    match memory >> 20 {
        250.. => Weight::Heavy,
        80.. => Weight::Medium,
        _ => Weight::Light,
    }
}
