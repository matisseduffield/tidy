# Notes on Tidy

What fills the drives, what can go, and what slows startup. Windows, Rust, eframe/egui 0.38.

- `src/*.rs` is everything that can be tested without a window: going through a drive (`scan`), what counts as what (`kinds`, `tiles`), the map (`map`, and `nest` for folders inside folders), what can go (`clean`), what starts along (`startup`), Steam's lists (`steam`).
- How heavy an app is at startup is measured a minute and a half after signing in, from the processor time of apps that were started in the last five minutes. Older ones aren't measured, as they've been busy with other things. Until there's a measurement it's a guess from their memory. Tidy itself is counted only until it's up: looking through the drives comes after that.
- A file that OneDrive took off the PC to make room stays in the newest copy, as long as it's the same one. Nothing is fetched from the cloud for a copy.
- Clearing opens each file once and removes that very one, after seeing that it's inside the place and still what was agreed to; several go at a time. What goes to the Recycle Bin goes a hundred at a time, but big files and folders by themselves, as Windows may ask about those. The Recycle Bin is gone through one thing at a time (`thrown`), as Windows itself can only empty all of it: for each thing there's the thing itself and a note of where it was and when it was deleted, and both go only if they're still what was agreed to. What's newer than the setting says is listed, but never picked by itself. What someone unticks stays unticked, also after a new start (`stays` in the settings). `cargo run --release --example clearing` measures it with files of its own.
- Drives are gone through before anyone opens them: once after signing in, and when Tidy opens and the last look is over ten minutes old or a lot changed. The older map is shown until the newer one is there. In between nothing runs, but for one look a day or a week if "Check what grew" is set to that. "Keep maps ready" in the settings switches it off.
- What's only seen in the window is only held while it's open: the pictures of the games and the drawings on the map. In between the games' pictures wait as small JPEGs, and a page opens them in the blink before it appears.
- The window is drawn with Direct3D 11 (`popup/src/run.rs`, `popup/src/d3d.rs`), not with eframe's OpenGL. Twenty seconds after the window went away the graphics card is let go, and most of the memory with it. What a page shows comes back by itself.
- There can be millions of files, so `scan` and `find` keep their names after each other in one long text, and what a folder counts as is worked out on the way down (`kinds::Place`). `cargo run --release --example timing -- whole C:\` says what one look costs; `index .` does the same for Find.
- `machine.rs` is the PC as the app sees it. `win.rs` is the real one, and the only file that changes anything.
- `src/app` is what's seen: `popup_page.rs`, `window.rs`, `find_page.rs`, `backup_page.rs`, `settings.rs`. `popup` is the crate shared in spirit with Swap, Mixer and Charge.

## Find and Backup

`src/find.rs` holds every name that can be found and picks the best for what's typed; nothing goes online. `src/app/find_page.rs` is its popup. The keys are asked for with `platform::listen_for`.

`src/backup.rs` copies, thins out and puts back; `src/saves.rs` knows where games keep their saves. Each copy is an ordinary folder, `<drive>:\Tidy Backup\<name>\<date and time>`, in which files that didn't change are hard links to the copy before. So deleting one copy never harms another, and they can be read without Tidy. What's kept safe is in `backup.json` beside the settings. If one of these files can't be read, it's put beside itself as `….broken` before anything new is written. Nothing is copied until something is picked. Putting something back copies how it is now first.

Copies can also follow the place chosen in Kit, the app for all of these. Tidy only reads that from Kit's `settings.json`, and offers it beside the drives. If it changes there, copies move along; a drive picked in Tidy itself stays. Kit's place may be in the cloud, where a file can't have two names. There `src/apart.rs` does it: `<place>\Tidy Backup\<PC>\<name>\Newest` is the last copy as a whole, `Older\<date and time>` has what changed or went after that copy, and `Lists` says what was in each. An older copy is put together from those, so nothing in there should be moved by hand.

## Apps

- The list is the one Windows keeps for its own Installed apps page, without Steam games (Steam removes those, from the drive map) and without Microsoft Store apps (Windows removes those cleanly itself; the button on the page opens its list). Runtimes and drivers only show with "Show drivers and runtimes" in the settings. So do parts that an app writes down as apps of their own, such as Photos of OneDrive: they claim the size of the whole.
- A size comes from the drive map if the app's folder is known. While that drive is still being gone through no size is shown, since Windows' own number is often wrong.
- The page is one table. A column's name sorts by it, once more turns it round. Big is 1 GB and up, New is the last 30 days. At startup comes from the startup page: an entry that starts something in the app's folder or beside its uninstaller, or has its exact name. Where that can't be told it's left empty.
- Quit is only in the menu of the icon by the clock, not in the window.
- An opened line has a switch for starting with Windows, the same one as on the startup page. It doesn't ask, as it's right there to turn back.
- A pressed line opens and says what the app takes up, by the same rules as for leftovers below. That's only looked up when it opens, off the main thread.
- Hold to uninstall starts the app's own uninstaller and waits for it, also when it goes on under another name. If the app is still on the list afterwards, nothing is offered. The browser, the app itself and the taskbar don't count as the uninstaller's work, as they stay open. If anything else stays open for a quarter of an hour and the app is still listed, it says so and offers nothing, also not later.
- Leftovers are only offered when they surely were that app's: its own folder, its updater, shortcuts that led into it, and folders in AppData with its exact name. Folders that another installed app uses, its maker's shared folder, Windows' own folders, those with someone's own things, the one of Java or whatever runs its uninstaller, and links are never offered. A folder on the desktop stays, only the app's shortcut in it goes. Better too little than something another app needs.
- Settings and data are never ticked by themselves. Everything that's picked goes to the Recycle Bin, after one more look at whether the app is really gone.
- Its line in this person's own startup list goes too, if the program it starts isn't there any more. That one can't go to the Recycle Bin. The list for everyone needs an admin, so lines in that one stay.
- `src/apps.rs` decides what belongs to whom and touches nothing; `src/win.rs` reads the list, starts the uninstaller and moves to the bin.
- `cargo test --test apps -- --ignored` installs and removes a small made-up app. Only on a machine for tests.

## Trying it safely
- `TIDY_MADE_UP=1` starts it on a PC that isn't there.
- `TIDY_ONLY_LOOKING=1` starts it on the real one, but nothing can be deleted, moved or switched.
- `TIDY_DIR=<folder>` keeps its settings somewhere else.
- `cargo test --workspace` for the tests. `TIDY_PICTURES=<folder> cargo test --bin tidy pictures -- --ignored` draws every page.

## Windows' own taskbar, and others

`popup/src/taskbar.rs` finds out whose bar is in use. With Windows' own the popup stays 8 px from it, also on a small screen, from under the ^ arrow, and with a bar that hides by itself or sits on another edge. White parts of the icon turn dark on a light bar. If the icon is under the ^ arrow, one message says so, once ever (`tip-shown` beside the settings). With another bar, such as Smooth, none of that counts: the popup stands on the bar and the icon stays as it was.

`popup/src/watch.rs`: a popup that Windows never gave the focus goes when someone clicks beside it or another program comes to the front. It looks only until it has the focus or is closed.

In the moving picture on the page, the app's own code drew its windows, with made-up content. The desktop, pointer and captions were drawn around them, and some waits are shorter than in real life. It isn't a recording of a screen.

## What's new

`CHANGELOG.md` has every version, newest first. It's written once and used three times: About shows the line below the newest heading,
GitHub's release has the whole entry, and `update.txt` gets its short lines from it.

- The heading is `## 0.0.0 · 1 January 2027`, and the line below it says the main thing in at most 60 characters, without markdown.
- Then what someone notices, a line each, about five at most. New things first.
- Small faults aren't listed one by one: "Bug fixes and improvements" covers them. One gets its own line only if people ran into it, or have to do something.

## New versions

A card above the popup asks once how someone wants them: automatically, only to be told, or not at all. Until there's an answer, and after a
no, GitHub is never asked for anything. The About page has a switch for each, and resetting the settings brings the card back. Someone who
answered in Kit isn't asked again here, and a copy from the Microsoft Store has neither card nor switches. With either switch on it asks
GitHub right away and then once a day, for one small text beside the newest release, `update.txt`. GitHub sees the name Tidy and an
address, as with any download, and nothing else.

- `renew/` does the work and has no window code: looking, getting, checking, putting in place. `popup/src/notice.rs` is what's seen: a
  dot on the icon, a badge on the popup's corner, the page it opens, a line in the menu, and the card and switch on the About page.
  Both are the same in every app.
- With "Update automatically" on, a new version is got and put in place by itself, but only while nothing of it can be seen, and not over a
  game or a film. Without internet it tries again later without a word. A version that didn't start isn't tried a second time by itself.
  Kit leaves an app that's running and does this alone, so the two never do it at once.
- Leaving the badge alone changes nothing. **Later** hides it for that version; the menu and the About page still have the update. The
  badge comes back with the next version.
- `update.txt` says the version, the size and the SHA-256 of the program, and is signed (ECDSA, P-256, by Windows' own code). The public
  half of the key is `KEYS` in `renew/src/lib.rs`. The other half is only on the PC that makes the releases, where Windows doesn't give
  it out. Another app's text, an older version, or a text or program with one bit changed is refused before anything is run. Windows'
  virus scanner sees it too.
- The new program is put beside the old one, the settings are copied to `previous`, and the two change names. If the new one doesn't say
  within a minute that it has started, the old one and its files come back. Otherwise the old one stays as `Tidy (previous).exe`.

A release, on the PC with the key:

1. The tag `v0.5.0` makes GitHub test, build and put up a draft, which nobody else sees. The build's log has the SHA-256 of `Tidy.exe`.
2. Download `Tidy.exe` from the draft and compare: `Get-FileHash Tidy.exe` has to say the same as the log.
3. Sign it with the tool there, which writes `update.txt`, and upload that to the draft.
4. Only then publish the draft as the latest release. Apps look at the latest one only, and one without `update.txt` tells nobody anything.

`cargo test -p renew --features renew/trial` runs the whole of it with programs that take each other's place. With that feature
`RENEW_FROM` and `RENEW_KEY` say whom to ask and which key counts; the real program doesn't have it.

## The links in About

Below the version are the app's page on taskbar.cc, its source code and an address to write to (`popup/src/links.rs`, the same file in every app).
The app itself doesn't go online for them: a press hands the address to the browser, or to whatever someone writes mail with. As not every
PC has that, the button then shows the address for a few seconds.

The row below them says what the newest version brought: the first line of `CHANGELOG.md`, which is built into the program. A press
opens the whole list on GitHub. A test holds that the list starts with the version in `Cargo.toml`. While a new version waits, its card
has that place.

## Linux

- `popup/src/linux` is the part all the apps share (the icon, the window, keys, the clipboard, the keyring), and `src/linux.rs` is this app's own. Windows' code is as it was: everything else sits behind `cfg`. Words that differ go through `here(windows, linux)`, and the tests see those of Windows.
- The window goes through X11, also on Wayland: only there may a program put its popup beside the bar. Started once more, the app opens its popup, so any desktop can put it on a key.
- Keys are locked with the desktop's keyring (Secret Service). Without one nothing secret is written.
- `linux/pack.py` makes the `.deb` and the `.tar.gz`, `linux/try.sh` installs one and starts it, and `linux/THIRD-PARTY.txt` lists what's built into the program there.
- A release has a tag of its own, `linux-v` and the version, and is never marked as the latest: that's where the apps on Windows look for theirs. GitHub makes a draft with the text in `linux/news.md`. The link in the README goes to that release, so it changes along.

### New versions on Linux

The card, the switches and the code are the same as on Windows, and so is the key. What's different is in `renew/src/linux`:

- The signed text is in this repository: `linux/new/deb.txt` for the package and `linux/new/tar.txt` for the archive. It's only put there
  once the release is public. Without it nobody is told anything.
- Each text names what it's for, "Tidy for Linux" or "Tidy for Linux, deb", so none of them goes for the other, for another app or for Windows.
- Unpacked somewhere you may write, Tidy swaps its own program, as on Windows. The old one stays beside it as `tidy (previous)`.
- The `.deb` is the system's. It brings a small program, `renew-tidy`, which the system runs as its administrator through `pkexec`. That
  one trusts nothing it's handed: it checks the signature and the sum once more, takes only this app's package and nothing older than
  what's there, and lets `apt-get` install it. As it can do nothing else, whoever sits at the computer isn't asked for a password
  (`allow_active` in the rule that `linux/pack.py` writes). Anyone else is.
- A copy that came some other way, such as a package somebody else made, has neither card nor switches.
- By itself it only happens while nothing of Tidy can be seen, nothing fills the screen, and what was copied here last isn't needed anymore.

A release for Linux: the draft's two files are compared with the build's log and signed, each for its own name:
`sign "Tidy for Linux" 0.14.1 Tidy-0.14.1-linux.tar.gz` and `sign "Tidy for Linux, deb" 0.14.1 Tidy-0.14.1.deb`. Publish the release, never as the
latest, and only then commit the two texts to `linux/new`.
