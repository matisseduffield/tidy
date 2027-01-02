//! What's different on Linux: how the app got here decides how a new version does. Everything else is the same as on Windows, above all
//! what's trusted.
//!
//! - **Unpacked**, somewhere this person may write: the new archive is got, and its program takes the old one's place, as on Windows.
//! - **A package** (.deb) of ours: the system has to put that in place. `root.rs` is the small program beside the app that does it.
//! - **Anything else**, such as a package that somebody else made: whoever brought it brings new versions too, and nothing is asked.

mod package;
pub mod root;
mod way;

pub use package::put_package;
pub use way::get;

use crate::{App, Start};
use std::{
    fs, io,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

/// Where the packages put the apps, and the small program beside each.
pub(crate) const PACKAGED: &str = "/usr/lib/taskbar-apps";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Brought {
    Package,
    Unpacked,
    Theirs,
}

/// How the program at this place got there.
pub fn brought(name: &str, exe: &Path) -> Brought {
    let small = name.to_lowercase();
    if exe == Path::new(PACKAGED).join(&small) {
        return if helper(name).is_file() { Brought::Package } else { Brought::Theirs };
    }
    if exe.parent().is_some_and(may_write) && may_write(exe) { Brought::Unpacked } else { Brought::Theirs }
}

fn may_write(path: &Path) -> bool {
    std::ffi::CString::new(path.as_os_str().as_bytes()).is_ok_and(|path| unsafe { libc::access(path.as_ptr(), libc::W_OK) } == 0)
}

pub(crate) fn helper(name: &str) -> PathBuf {
    Path::new(PACKAGED).join(format!("renew-{}", name.to_lowercase()))
}

impl App {
    pub(crate) fn is_package(&self) -> bool {
        brought(&self.name, &self.exe) == Brought::Package
    }

    /// The name that a release is signed for. None of these goes for another, nor for the program for Windows.
    pub(crate) fn signed_for(&self) -> String {
        signed_for(&self.name, self.is_package())
    }

    /// Where the signed text is. Linux versions are never the latest release, as that's where the apps on Windows look.
    pub(crate) fn text_at(&self, from: &str) -> String {
        // GitHub has an address of its own for files as they are, and would only send whoever asks at the usual one on to it.
        let from = if from == "https://github.com" { "https://raw.githubusercontent.com" } else { from };
        format!("{from}/{}/main/linux/new/{}.txt", self.repo, if self.is_package() { "deb" } else { "tar" })
    }

    /// What a version is called in the waiting room, and where it's got from.
    pub(crate) fn file_of(&self, version: crate::Version) -> (String, String) {
        let end = if self.is_package() { ".deb" } else { "-linux.tar.gz" };
        (format!("{} {version}{end}", self.name), format!("{}/releases/download/linux-v{version}/{}-{version}{end}", self.repo, self.name))
    }

    pub(crate) fn room(&self) -> PathBuf {
        let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|path| path.is_absolute());
        cache.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache"))).unwrap_or_else(|| self.data.join("cache")).join("taskbar-apps").join(&self.name)
    }

    /// Whether a new version can be put in place without the system asking anyone for a password.
    pub(crate) fn goes_unasked(&self) -> bool {
        !self.is_package() || package::is_allowed(&self.name)
    }
}

pub(crate) fn signed_for(name: &str, package: bool) -> String {
    format!("{name} for Linux{}", if package { ", deb" } else { "" })
}

// ------------------------------------------------------------ signatures

pub fn sum(bytes: &[u8]) -> Result<[u8; 32], String> {
    aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, bytes).as_ref().try_into().map_err(|_| "It couldn’t be added up".into())
}

/// Whether this key made this signature for these words. Anything out of the ordinary is a no.
pub fn is_signed(key: &[u8; 64], words: &[u8], signature: &[u8; 64]) -> bool {
    // 4 says that both numbers of the key follow.
    let whole = [&[4][..], key].concat();
    aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ECDSA_P256_SHA256_FIXED, whole).verify(words, signature).is_ok()
}

// ------------------------------------------------------------ what was unpacked

/// The program in an archive that turned out to be what was signed. The system's own `tar` opens it, and nothing of it is written anywhere.
pub(crate) fn program_in(app: &App, archive: &[u8]) -> Result<Vec<u8>, String> {
    const ODD: &str = "The archive couldn’t be opened";
    let mut tar = Command::new("tar").args(["-xzOf", "-", &format!("{}/{}", app.name, app.name.to_lowercase())]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| ODD)?;
    let mut to = tar.stdin.take().ok_or(ODD)?;
    let program = std::thread::scope(|both| {
        both.spawn(move || io::Write::write_all(&mut to, archive));
        tar.wait_with_output()
    }).map_err(|_| ODD)?;
    if program.status.success() && program.stdout.starts_with(b"\x7fELF") { Ok(program.stdout) } else { Err(ODD.into()) }
}

/// What may be started before stays so, and for the same people.
pub(crate) fn may_run(new: &Path, like: &Path) -> io::Result<()> {
    let before = fs::metadata(like).map_or(0o755, |about| about.permissions().mode() & 0o777);
    fs::set_permissions(new, fs::Permissions::from_mode(before | 0o700))
}

// ------------------------------------------------------------ other programs

/// One at a time for each app.
pub fn lock(app: &App) -> Result<fs::File, String> {
    let folder = app.waiting_room();
    let file = fs::create_dir_all(&folder).and_then(|()| fs::File::options().create(true).truncate(false).write(true).open(folder.join("lock"))).map_err(|e| format!("Couldn’t save it: {e}"))?;
    file.try_lock().map_err(|_| format!("{} is being updated already", app.name))?;
    Ok(file)
}

/// The new version is told with this where to say that it has started.
const TOLD: &str = "RENEW_TOLD";

/// For the app itself, once it has drawn: it says so to whoever put it there, and otherwise nothing happens.
pub fn started(_: &str) {
    if let Some(told) = std::env::var_os(TOLD).map(PathBuf::from).filter(|told| told.file_name().is_some_and(|name| name == "has-started")) {
        let _ = fs::write(told, "");
    }
}

/// How long a new version may take.
const PATIENCE: Duration = Duration::from_secs(if cfg!(any(feature = "trial", debug_assertions)) { 8 } else { 60 });

/// Starts it, and waits until it says that it has.
pub fn run(app: &App, start: Start) -> Result<(), String> {
    if start == Start::Not {
        return Ok(());
    }
    let told = app.waiting_room().join("has-started");
    fs::create_dir_all(app.waiting_room()).map_err(|e| format!("Couldn’t save it: {e}"))?;
    let _ = fs::remove_file(&told);
    let mut child = begin(app, start, &told)?;
    let since = Instant::now();
    while since.elapsed() < PATIENCE {
        if told.exists() {
            let _ = fs::remove_file(&told);
            return Ok(());
        }
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    // It's ours and hasn't got anywhere, so there's nothing it could lose.
    let _ = child.kill();
    let _ = child.wait();
    Err("It didn’t start".into())
}

fn begin(app: &App, start: Start, told: &Path) -> Result<Child, String> {
    let mut command = if leaves_with_us(&fs::read_to_string("/proc/self/cgroup").unwrap_or_default()) && apart(&["true"]).status().is_ok_and(|done| done.success()) {
        let mut command = apart(&[]);
        command.arg(&app.exe);
        command
    } else {
        Command::new(&app.exe)
    };
    if start == Start::Quietly {
        command.arg("--minimized");
    }
    command.arg("--renewed").env(TOLD, told).stdin(Stdio::null());
    command.current_dir(app.exe.parent().unwrap_or(&app.exe)).spawn().map_err(|e| format!("The new version didn’t start: {e}"))
}

/// Some desktops start what comes along with them as a service, and older ones then end everything that came out of it as soon as its first
/// program goes, which is this one.
fn leaves_with_us(groups: &str) -> bool {
    groups.lines().filter_map(|line| line.rsplit('/').next()).any(|own| own.ends_with(".service") && !own.starts_with("user@"))
}

/// Something in a group of its own. It's still the same process, so it can be waited for.
fn apart(what: &[&str]) -> Command {
    let mut command = Command::new("systemd-run");
    command.args(["--user", "--scope", "--collect", "--quiet", "--"]).args(what).stdin(Stdio::null()).stderr(Stdio::null());
    command
}

#[cfg(test)]
mod tests;
