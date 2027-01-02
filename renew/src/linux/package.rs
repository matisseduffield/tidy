//! A new version of an app that came as a package, from the app's side. The program that may do it is `root.rs`, and it trusts nothing that
//! it's handed from here.

use super::{PACKAGED, helper, lock, run};
use crate::{App, Place, Release, check, place::Kept};
use std::{io::{BufRead, BufReader, Write}, path::Path, process::{Child, ChildStdin, ChildStdout, Command, Stdio}};

/// Why it didn't work, and whether that's the new version's own fault. Otherwise it may be tried again.
pub struct Didnt {
    pub why: String,
    pub for_good: bool,
}

impl From<String> for Didnt {
    fn from(why: String) -> Self {
        Self { why, for_good: false }
    }
}

/// Whether the system lets this happen without asking for a password, as the package says that it may.
pub(super) fn is_allowed(name: &str) -> bool {
    let (action, this) = (format!("cc.taskbar.{}.renew", name.to_lowercase()), std::process::id().to_string());
    Command::new("pkcheck").args(["--action-id", &action, "--process", &this]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|said| said.success())
}

/// The small program, which waits to hear whether the new version works. If this one ends without a word, the new version stays.
struct Helper {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Helper {
    /// Hands it the signed text and the package, and comes back once that's in place.
    fn put(name: &str, text: &str, package: &[u8]) -> Result<Self, String> {
        let mut child = Command::new("pkexec").arg("--disable-internal-agent").arg(helper(name)).current_dir("/").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|_| "pkexec is missing on this system")?;
        let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else { return Err("The system didn’t let it".into()) };
        // If it was turned away this breaks off, and its end says why.
        let _ = to.write_all(format!("{}\n{text}", text.len()).as_bytes()).and_then(|()| to.write_all(package)).and_then(|()| to.flush());
        let mut helper = Self { child, to, from: BufReader::new(from) };
        let said = helper.hears();
        if said == "put" {
            return Ok(helper);
        }
        let end = helper.child.wait().ok().and_then(|end| end.code());
        Err(match (said.strip_prefix("no "), end) {
            (Some(why), _) => why.to_owned(),
            (None, Some(126)) => "It wasn’t allowed".into(),
            _ => "The system didn’t let it".into(),
        })
    }

    fn hears(&mut self) -> String {
        let mut line = String::new();
        let _ = self.from.read_line(&mut line);
        line.trim_end().to_owned()
    }

    fn keep(mut self) {
        let _ = self.to.write_all(b"keep\n");
        drop(self.to);
        let _ = self.child.wait();
    }

    /// The old program back in its place. True if it is.
    fn back(mut self) -> bool {
        let _ = self.to.write_all(b"back\n").and_then(|()| self.to.flush());
        let is_back = self.hears() == "back";
        let _ = self.child.wait();
        is_back
    }
}

/// Puts the package that `fetch` got in place. This program goes on running all the while, and makes room only once the new one is there.
pub fn put_package(app: &App, release: &Release, text: &str, file: &Path, place: &Place<'_>) -> Result<(), Didnt> {
    debug_assert!(app.exe.starts_with(PACKAGED));
    let _only_one = lock(app)?;
    let package = check(app, release, file)?;
    let helper = Helper::put(&app.name, text, &package)?;
    if let Err(why) = (place.aside)() {
        helper.back();
        return Err(why.into());
    }
    let kept = match Kept::copy(app) {
        Ok(kept) => kept,
        Err(why) => {
            helper.back();
            (place.back)();
            return Err(why.into());
        }
    };
    let Err(mut why) = run(app, place.start) else {
        helper.keep();
        let _ = std::fs::remove_file(file);
        return Ok(());
    };
    why += if helper.back() { ". The old one is back" } else { ". The old one goes on until it’s closed" };
    kept.put_back();
    (place.back)();
    Err(Didnt { why, for_good: true })
}
