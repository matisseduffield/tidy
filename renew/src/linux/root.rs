//! The only part of an app that the system runs as its administrator, and only to put a newer version of that one app in place. The package
//! brings it as `/usr/lib/taskbar-apps/renew-<app>`, along with the rule that whoever sits at the computer may start it.
//!
//! It takes nobody's word for anything: it reads the signed text and the package from whoever started it, checks the signature against the
//! keys that are built into it, and turns away all that isn't signed for the package of this app, or is older than what's here. It writes
//! only what passed, to a folder that nobody else can look into, and the system's own `apt-get` installs it from there. So whoever may
//! start it can do nothing with it but that.

use super::{PACKAGED, signed_for};
use crate::{PROGRAM, TEXT, Version, keys, open};
use std::{
    ffi::CString,
    fs,
    io::{BufRead, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

/// Its whole life. What it gives back is how the program ends.
pub fn main() -> i32 {
    unsafe {
        // Closing a terminal shouldn't stop an installation halfway.
        libc::setsid();
        libc::umask(0o022);
    }
    match go(&mut std::io::stdin().lock(), &mut std::io::stdout()) {
        Ok(()) => 0,
        Err(why) => {
            println!("no {why}");
            1
        }
    }
}

/// Which app it's for. Its own file name says so, which only an administrator can change.
fn whose(own: &Path) -> Option<String> {
    let small = own.strip_prefix(PACKAGED).ok()?.to_str()?.strip_prefix("renew-")?;
    let (first, rest) = small.split_at_checked(1)?;
    small.bytes().all(|letter| letter.is_ascii_lowercase()).then(|| first.to_uppercase() + rest)
}

/// What somebody handed over, if it may be installed: the version, and the package itself.
pub(super) fn taken(app: &str, mut from: &mut dyn BufRead, keys: &[[u8; 64]], here: Option<Version>) -> Result<(Version, Vec<u8>), String> {
    const ODD: &str = "That isn’t a release";
    let mut long = String::new();
    (&mut from).take(8).read_line(&mut long).map_err(|_| ODD)?;
    let long = long.trim_end().parse::<u64>().ok().filter(|long| *long <= TEXT).ok_or(ODD)?;
    let mut text = String::new();
    (&mut from).take(long).read_to_string(&mut text).map_err(|_| ODD)?;
    let release = open(&text, &signed_for(app, true), keys)?;
    // The same one again is fine: that's how one is repaired that didn't start.
    if here.is_none_or(|here| release.version < here) {
        return Err("A newer one is here already".into());
    }
    if release.size > PROGRAM {
        return Err(ODD.into());
    }
    let mut package = Vec::new();
    (&mut from).take(release.size).read_to_end(&mut package).map_err(|_| ODD)?;
    release.fits(&package)?;
    Ok((release.version, package))
}

/// One of the system's own programs, with nothing of whoever started this one around it.
fn system(program: &str, words: &[&str]) -> Option<Output> {
    let mut command = Command::new(program);
    command.args(words).current_dir("/").stdin(Stdio::null()).env_clear();
    for (name, value) in [("PATH", "/usr/sbin:/usr/bin:/sbin:/bin"), ("HOME", "/root"), ("LC_ALL", "C.UTF-8"), ("DEBIAN_FRONTEND", "noninteractive"), ("NEEDRESTART_SUSPEND", "1"), ("APT_LISTCHANGES_FRONTEND", "none")] {
        command.env(name, value);
    }
    command.output().ok()
}

/// The version of the package that's installed.
fn installed(package: &str) -> Option<Version> {
    let said = system("/usr/bin/dpkg-query", &["-W", "-f", "${db:Status-Status} ${Version}", package])?;
    Version::read(std::str::from_utf8(&said.stdout).ok()?.strip_prefix("installed ")?)
}

/// A folder that only the administrator can look into, and that goes when this does.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Option<Self> {
        let mut name = CString::new("/var/tmp/taskbar-apps.XXXXXX").ok()?.into_bytes_with_nul();
        let made = unsafe { libc::mkdtemp(name.as_mut_ptr().cast()) };
        name.pop();
        (!made.is_null()).then(|| String::from_utf8(name).ok().map(|name| Self(name.into())))?
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write(path: &Path, bytes: &[u8], mode: u32) -> std::io::Result<()> {
    let mut file = fs::File::options().create_new(true).write(true).mode(mode).open(path)?;
    file.write_all(bytes)?;
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    file.sync_all()
}

fn install(package: &str, version: Version, bytes: &[u8]) -> Result<(), String> {
    let folder = Folder::new().ok_or("There’s no room for it")?;
    let file = folder.0.join("new.deb");
    write(&file, bytes, 0o600).map_err(|_| "There’s no room for it")?;
    let path = file.to_str().ok_or("There’s no room for it")?;
    // Nothing is ever taken away for it. Something else may be installing just now, and that's waited for.
    let done = system("/usr/bin/apt-get", &["install", "-y", "-q", "--reinstall", "--no-remove", "--no-install-recommends", "-o", "DPkg::Lock::Timeout=120", "-o", "Dpkg::Use-Pty=0", path]).ok_or("apt-get is missing on this system")?;
    if done.status.success() && installed(package) == Some(version) {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&done.stderr);
    eprint!("{said}");
    Err(if said.contains("Could not get lock") || said.contains("Unable to acquire") { "Something else is being installed" } else { "The system couldn’t install it" }.into())
}

fn go(from: &mut dyn BufRead, to: &mut dyn Write) -> Result<(), String> {
    let app = std::env::current_exe().ok().and_then(|own| whose(&own)).ok_or("It isn’t installed properly")?;
    if unsafe { libc::geteuid() } != 0 {
        return Err("The system didn’t let it".into());
    }
    let (small, package) = (app.to_lowercase(), format!("taskbar-{}", app.to_lowercase()));
    let (version, bytes) = taken(&app, from, &keys(), installed(&package))?;
    // The program as it is now, for when the new one doesn't start.
    let program = Path::new(PACKAGED).join(&small);
    let old = fs::read(&program).map_err(|_| "It isn’t installed properly")?;
    install(&package, version, &bytes)?;
    drop(bytes);
    let _ = writeln!(to, "put").and_then(|()| to.flush());
    let mut answer = String::new();
    let _ = from.take(8).read_line(&mut answer);
    if answer == "back\n" {
        let beside = Path::new(PACKAGED).join(format!("{small}.back"));
        let _ = fs::remove_file(&beside);
        write(&beside, &old, 0o755).and_then(|()| fs::rename(&beside, &program)).map_err(|_| "The old one couldn’t be put back")?;
        let _ = writeln!(to, "back").and_then(|()| to.flush());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_only_works_for_the_app_that_its_own_name_says() {
        let of = |path: &str| whose(Path::new(path));
        assert_eq!(of("/usr/lib/taskbar-apps/renew-tidy").as_deref(), Some("Tidy"));
        for odd in ["/usr/lib/taskbar-apps/tidy", "/usr/lib/taskbar-apps/renew-", "/usr/lib/taskbar-apps/renew-Tidy", "/usr/lib/taskbar-apps/renew-a b", "/usr/lib/taskbar-apps/x/renew-tidy", "/tmp/renew-tidy", "/home/sam/usr/lib/taskbar-apps/renew-tidy"] {
            assert_eq!(of(odd), None, "{odd}");
        }
    }
}
