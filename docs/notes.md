# Notes on Tidy

What fills the drives, what can go, and what slows startup. Windows, Rust, eframe/egui 0.38.

- `src/*.rs` is everything that can be tested without a window: going through a drive (`scan`), what counts as what (`kinds`, `tiles`), the map (`map`), what can go (`clean`), what starts along (`startup`), Steam's lists (`steam`).
- `machine.rs` is the PC as the app sees it. `win.rs` is the real one, and the only file that changes anything.
- `src/app` is what's seen: `popup_page.rs`, `window.rs`, `find_page.rs`, `backup_page.rs`, `settings.rs`. `popup` is the crate shared in spirit with Swap, Mixer and Charge.

## Find and Backup

`src/find.rs` holds every name that can be found and picks the best for what's typed; nothing goes online. `src/app/find_page.rs` is its popup. The keys are asked for with `platform::listen_for`.

`src/backup.rs` copies, thins out and puts back; `src/saves.rs` knows where games keep their saves. Each copy is an ordinary folder, `<drive>:\Tidy Backup\<name>\<date and time>`, in which files that didn't change are hard links to the copy before. So deleting one copy never harms another, and they can be read without Tidy. What's kept safe is in `backup.json` beside the settings. If one of these files can't be read, it's put beside itself as `….broken` before anything new is written. Nothing is copied until something is picked. Putting something back copies how it is now first.

## Trying it safely
- `TIDY_MADE_UP=1` starts it on a PC that isn't there.
- `TIDY_ONLY_LOOKING=1` starts it on the real one, but nothing can be deleted, moved or switched.
- `TIDY_DIR=<folder>` keeps its settings somewhere else.
- `cargo test --workspace` for the tests. `TIDY_PICTURES=<folder> cargo test --bin tidy pictures -- --ignored` draws every page.

## Windows' own taskbar, and others

`popup/src/taskbar.rs` finds out whose bar is in use. With Windows' own the popup stays 8 px from it, also on a small screen, from under the ^ arrow, and with a bar that hides by itself or sits on another edge. White parts of the icon turn dark on a light bar. If the icon is under the ^ arrow, one message says so, once ever (`tip-shown` beside the settings). With another bar, such as Smooth, none of that counts: the popup stands on the bar and the icon stays as it was.

`popup/src/watch.rs`: a popup that Windows never gave the focus goes when someone clicks beside it or another program comes to the front. It looks only until it has the focus or is closed.

In the moving picture on the page, the app's own code drew its windows, with made-up content. The desktop, pointer and captions were drawn around them, and some waits are shorter than in real life. It isn't a recording of a screen.
