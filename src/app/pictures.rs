//! Pictures of the popup without a window: the triangles a frame is made of, filled in by hand the way the graphics card does it.
//!
//! `TIDY_PICTURES=<folder> cargo test pictures -- --ignored` puts one of each scene in that folder. Everything in them is made up.

use super::tests::Screen;
use super::*;
use eframe::{
    egui::{ClippedPrimitive, ImageData, Mesh, TextureId, epaint::Primitive, epaint::textures::TexturesDelta},
    epaint::ClippedShape,
};

/// What the last frame drew, and the pictures and letters it was drawn with.
#[derive(Default)]
pub struct Paper {
    pub textures: HashMap<TextureId, ([usize; 2], Vec<Color32>)>,
    pub shapes: Vec<ClippedShape>,
}

impl Paper {
    pub fn take(&mut self, mut delta: TexturesDelta, shapes: Vec<ClippedShape>) {
        for (id, changes) in delta.set.drain() {
            for change in changes {
                let ImageData::Color(image) = change.image;
                let Some([left, top]) = change.pos else {
                    self.textures.insert(id, (image.resolution(), image.pixels().to_vec()));
                    continue;
                };
                let (size, dots) = self.textures.get_mut(&id).expect("a part of a texture that isn't there");
                for (y, line) in image.pixels().chunks_exact(image.resolution()[0]).enumerate() {
                    let start = (top + y) * size[0] + left;
                    dots[start..start + line.len()].copy_from_slice(line);
                }
            }
        }
        for id in delta.free.drain() {
            self.textures.remove(&id);
        }
        self.shapes = shapes;
    }

    /// This many points of the frame from the top left, `scale` dots to a point, on a plain colour.
    pub fn draw(&self, ctx: &egui::Context, size: Vec2, scale: f32, back: Color32) -> image::RgbaImage {
        let wide = (size * scale).round();
        let mut out = Sheet { wide: wide.x as usize, high: wide.y as usize, dots: vec![floats(back); wide.x as usize * wide.y as usize] };
        for ClippedPrimitive { clip_rect, primitive } in ctx.tessellate(self.shapes.clone(), scale) {
            let Primitive::Mesh(mesh) = primitive else { continue };
            let clip = Rect::from_min_max((clip_rect.min.to_vec2() * scale).round().to_pos2(), (clip_rect.max.to_vec2() * scale).round().to_pos2());
            out.fill(&mesh, clip, scale, &self.textures[&mesh.texture_id]);
        }
        image::RgbaImage::from_fn(out.wide as u32, out.high as u32, |x, y| image::Rgba(out.dots[y as usize * out.wide + x as usize].map(|c| (c * 255.0).round().clamp(0.0, 255.0) as u8)))
    }
}

fn floats(colour: Color32) -> [f32; 4] {
    colour.to_array().map(|c| f32::from(c) / 255.0)
}

struct Sheet {
    wide: usize,
    high: usize,
    dots: Vec<[f32; 4]>,
}

impl Sheet {
    fn fill(&mut self, mesh: &Mesh, clip: Rect, scale: f32, texture: &([usize; 2], Vec<Color32>)) {
        let clip = clip.intersect(Rect::from_min_size(Pos2::ZERO, vec2(self.wide as f32, self.high as f32)));
        for three in mesh.indices.chunks_exact(3) {
            let mut corners = [0, 1, 2].map(|i| &mesh.vertices[three[i] as usize]);
            let mut at = corners.map(|corner| corner.pos * scale);
            let cross = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let mut area = cross(at[0], at[1], at[2]);
            if area == 0.0 {
                continue;
            }
            if area < 0.0 {
                corners.swap(1, 2);
                at.swap(1, 2);
                area = -area;
            }
            let colours = corners.map(|corner| floats(corner.color));
            let around = Rect::from_points(&at).intersect(clip);
            if !around.is_positive() {
                continue;
            }
            for y in around.top().floor() as usize..(around.bottom().ceil() as usize).min(self.high) {
                for x in around.left().floor() as usize..(around.right().ceil() as usize).min(self.wide) {
                    let middle = pos2(x as f32 + 0.5, y as f32 + 0.5);
                    if !clip.contains(middle) {
                        continue;
                    }
                    // How much each corner counts. A dot right on the edge of two triangles belongs to only one of them.
                    let part = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
                        let (way, much) = (at[b] - at[a], cross(at[a], at[b], middle));
                        let mine = way.y < 0.0 || (way.y == 0.0 && way.x > 0.0);
                        if much > 0.0 || (much == 0.0 && mine) { much / area } else { -1.0 }
                    });
                    if part.iter().any(|part| *part < 0.0) {
                        continue;
                    }
                    let mix = |of: [f32; 3]| of[0] * part[0] + of[1] * part[1] + of[2] * part[2];
                    let dot = looked_up(texture, mix(corners.map(|c| c.uv.x)), mix(corners.map(|c| c.uv.y)));
                    let ink: [f32; 4] = std::array::from_fn(|i| dot[i] * mix([colours[0][i], colours[1][i], colours[2][i]]));
                    let under = &mut self.dots[y * self.wide + x];
                    *under = std::array::from_fn(|i| ink[i] + under[i] * (1.0 - ink[3]));
                }
            }
        }
    }
}

/// Between the four nearest dots of a texture.
fn looked_up((size, dots): &([usize; 2], Vec<Color32>), u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u * size[0] as f32 - 0.5, v * size[1] as f32 - 0.5);
    let dot = |x: f32, y: f32| floats(dots[(y.max(0.0) as usize).min(size[1] - 1) * size[0] + (x.max(0.0) as usize).min(size[0] - 1)]);
    let (left, top) = (x.floor(), y.floor());
    let (right, down) = (x - left, y - top);
    let four = [(dot(left, top), (1.0 - right) * (1.0 - down)), (dot(left + 1.0, top), right * (1.0 - down)), (dot(left, top + 1.0), (1.0 - right) * down), (dot(left + 1.0, top + 1.0), right * down)];
    std::array::from_fn(|i| four.iter().map(|(dot, part)| dot[i] * part).sum())
}

const WALL: Color32 = Color32::from_rgb(0x3A, 0x55, 0x5E);

/// `TIDY_PICTURES=<folder> cargo test pictures -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn pictures() {
    use window::Section;
    let folder = PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let popup = |menu: bool| {
        let mut screen = Screen::new(2.0);
        screen.open(menu);
        screen
    };
    let window = |section: Section| {
        let mut screen = Screen::new(2.0);
        screen.window(section);
        screen
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            use renew::Stage;
            let mut screen = popup(false);
            for (name, stage) in [("found", Stage::Found), ("getting", Stage::Getting(62)), ("trouble", Stage::Trouble("No internet".into())), ("done", Stage::Done)] {
                super::tests::found(&screen, stage);
                for page in [Page::Main, Page::News] {
                    screen.app.page = page;
                    screen.wait(0.5);
                    save(&format!("update {name} {page:?}"), &screen);
                }
            }
            super::tests::found(&screen, Stage::Quiet);
            screen.app.page = Page::Main;
            screen.wait(0.5);
            save("update later", &screen);
            screen.open(true);
            save("update menu", &screen);
            let mut screen = window(Section::About);
            super::tests::found(&screen, Stage::Found);
            screen.wait(0.5);
            save("update about", &screen);
        });
        s.spawn(|| {
            let mut screen = popup(false);
            screen.keys();
            save("h1 find", &screen);
            screen.write("or");
            save("h2 found", &screen);
            screen.write("bi zzz");
            save("h3 nothing", &screen);
            let mut screen = popup(false);
            screen.keys();
            screen.write("do");
            screen.point(pos2(150.0, 330.0));
            save("h4 rows", &screen);
            let mut screen = popup(false);
            screen.app.prefs.only_apps = true;
            screen.keys();
            screen.key(Key::ArrowDown);
            save("h5 only apps", &screen);
            screen.app.begin_find();
            screen.wait(0.1);
            save("h6 coming in", &screen);
            for (typed, name) in [("", "h7 before files"), ("or", "h8 before files typed"), ("tram", "h9 before files only")] {
                let mut screen = popup(false);
                screen.keys();
                screen.write(typed);
                screen.app.finder.without_files();
                screen.wait(0.7);
                save(name, &screen);
            }
        });
        s.spawn(|| {
            let mut screen = window(Section::Backup);
            save("i1 covers", &screen);
            screen.press("Ridgeline");
            save("i2 copies", &screen);
            screen.press("Go back");
            save("i3 sure", &screen);
            screen.press("Cancel");
            screen.press("Stop copying");
            save("i4 stop", &screen);
            screen.press("Cancel");
            screen.app.leave_view();
            screen.settle();
            screen.press("Documents");
            save("i5 folder", &screen);
            screen.app.leave_view();
            screen.settle();
            screen.app.keeping.kept.items[3].trouble = Some(tidy::backup::Trouble::Missed(2));
            screen.wait(0.3);
            save("i6 trouble", &screen);
            screen.app.panel.as_mut().unwrap().scroll = 9999.0;
            screen.wait(0.5);
            screen.press("Add");
            save("i7 add", &screen);
            let mut screen = window(Section::Backup);
            screen.app.keeping.kept.items.clear();
            screen.settle();
            save("i8 first", &screen);
        });
        s.spawn(|| {
            // With Kit, which says that everything goes to the cloud.
            let with_kit = |mut screen: Screen| {
                let cloud = tidy::backup::To::Folder { name: "Google Drive".into(), path: "/My Drive".into() };
                *screen.pc.kit.lock().unwrap() = Some(cloud.clone());
                screen.app.see_drives();
                screen.app.move_copies(cloud);
                screen.settle();
                screen
            };
            let mut screen = with_kit(window(Section::Backup));
            screen.wait(1.0);
            save("k1 covers", &screen);
            screen.press("Ridgeline");
            screen.press("Stop copying");
            save("k2 stop", &screen);
            screen.press("Cancel");
            screen.app.leave_view();
            screen.settle();
            for item in &mut screen.app.keeping.kept.items {
                item.trouble = Some(tidy::backup::Trouble::Away);
            }
            screen.wait(0.3);
            save("k3 away", &screen);
            let mut screen = with_kit(window(Section::Backup));
            screen.app.keeping.kept.items.clear();
            screen.settle();
            save("k4 first", &screen);
            let mut screen = with_kit(window(Section::Settings));
            screen.app.panel.as_mut().unwrap().scroll = 512.0;
            screen.wait(0.6);
            save("k5 settings", &screen);
        });
        s.spawn(|| {
            let mut screen = popup(false);
            screen.point(screen.place("Clean up"));
            save("a1 popup", &screen);
            screen.press("Clean up");
            save("a2 ask", &screen);
            screen.point(screen.place("Hold to clear"));
            screen.button(screen.place("Hold to clear"), true);
            screen.wait(0.5);
            save("a4 held", &screen);
            let mut screen = popup(true);
            screen.point(screen.place("Settings"));
            save("a3 menu", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Drives);
            save("b1 map", &screen);
            screen.press("Bladewake");
            save("b2 game", &screen);
            screen.point(screen.place("Hold to remove"));
            screen.button(screen.place("Hold to remove"), true);
            screen.wait(0.5);
            save("b3 held", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Drives);
            screen.press("Videos");
            save("c1 inside", &screen);
            screen.press("D:");
            save("c2 other drive", &screen);
            screen.press("More games");
            save("c2b more games", &screen);
            screen.app.panel.as_mut().unwrap().letter = 'C';
            screen.app.looks.clear();
            screen.app.looking = Some(('C', Arc::new(Progress { bytes: (412 << 30).into(), ..Default::default() })));
            screen.wait(0.5);
            save("c3 looking", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Startup);
            save("d1 startup", &screen);
            screen.press("Studio");
            save("d2 sure", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Clean);
            save("e1 clean", &screen);
            screen.app.say("Cleared 14.9 GB");
            screen.app.toast.as_mut().unwrap().since -= Duration::from_millis(500);
            screen.frame(Vec::new());
            save("e4 cleared", &screen);
            screen.app.toast = None;
            screen.press("Old downloads");
            screen.point(screen.place("Hold to clear"));
            screen.button(screen.place("Hold to clear"), true);
            screen.wait(0.5);
            save("e2 held", &screen);
            screen.button(Pos2::ZERO, false);
            screen.press("About");
            save("e3 about", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Clean);
            screen.press("Recycle Bin");
            screen.press("tram.jpg");
            save("e5 bin", &screen);
            screen.app.panel.as_mut().unwrap().scroll = 9999.0;
            screen.wait(0.5);
            save("e6 bin below", &screen);
            screen.press("Temporary");
            screen.point(screen.place("clip-19.mp4"));
            save("e7 temporary", &screen);
            screen.press("Leftovers");
            screen.press("Snowdrift");
            save("e8 leftovers", &screen);
            screen.press_small("Zips");
            save("e8b zips picked", &screen);
            screen.key(Key::Escape);
            save("e9 some of it", &screen);
            let at = screen.place("Crash reports");
            for pressed in [true, false] { screen.button(at, pressed) }
            let at = screen.texts.iter().find(|(words, _)| words == "Crash reports").unwrap().1.center();
            screen.frame(vec![eframe::egui::Event::PointerMoved(at)]);
            for pressed in [true, false] { screen.button(at, pressed) }
            for (frames, name) in [(4, "e10a"), (3, "e10b"), (3, "e10c")] { screen.wait(frames as f32 / 60.0); save(name, &screen) }
            let mut screen = window(Section::Clean);
            screen.hold("Hold to clear");
            screen.app.toast = None;
            screen.wait(0.5);
            save("e11 after", &screen);
            let mut screen = popup(false);
            screen.press("Clean up");
            save("e12 ask", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Settings);
            save("f1 settings", &screen);
            for (at, name) in [(300.0, "f4 settings"), (700.0, "f5 settings")] {
                screen.app.panel.as_mut().unwrap().scroll = at;
                screen.wait(0.6);
                save(name, &screen);
            }
            screen.app.panel.as_mut().unwrap().scroll = 9999.0;
            screen.wait(1.0);
            screen.app.panel.as_mut().unwrap().scroll = 9999.0;
            screen.wait(1.0);
            save("f2 last", &screen);
            screen.press("Reset settings");
            screen.wait(0.6);
            save("f3 reset", &screen);
        });
        s.spawn(|| {
            use closer_page::View;
            for (view, name) in [(View::Folders, "m1 folders"), (View::Kinds, "m2 kinds"), (View::Biggest, "m3 biggest"), (View::Twins, "m4 twice"), (View::Untouched, "m5 untouched"), (View::Grew, "m6 grew")] {
                let mut screen = window(Section::Drives);
                screen.app.see(view);
                screen.settle();
                save(name, &screen);
                match view {
                    View::Folders => {
                        for words in ["Users", "sam", "Videos", "Holidays"] { screen.click(screen.line(words)) }
                        save("m1b opened", &screen);
                        screen.click(screen.line("alps.mkv"));
                        save("m1c file", &screen);
                    }
                    View::Biggest => {
                        for words in ["lisbon.mkv", "pc-old.zip"] { screen.app.closer.typed = words.into(); screen.settle(); screen.press(words) }
                        screen.app.closer.typed = "sam over 5 gb".into();
                        screen.settle();
                        save("m3b typed", &screen);
                        screen.point(screen.place("Hold to remove"));
                        screen.button(screen.place("Hold to remove"), true);
                        screen.wait(0.5);
                        save("m3c held", &screen);
                        screen.app.closer.typed = "zzz".into();
                        screen.settle();
                        save("m3d none", &screen);
                    }
                    View::Twins => {
                        screen.press("Pick the sure ones");
                        save("m4b picked", &screen);
                        screen.app.closer.twins.insert('C', vec![]);
                        screen.wait(0.5);
                        save("m4c none", &screen);
                    }
                    View::Grew => {
                        screen.press("Month");
                        save("m6b month", &screen);
                        screen.app.looks.get_mut(&'C').unwrap().days.clear();
                        screen.settle();
                        save("m6c first", &screen);
                    }
                    _ => {}
                }
            }
        });
        s.spawn(|| {
            // Halfway through what moves.
            let mut screen = window(Section::Drives);
            let begin = |screen: &mut Screen, words: &str| {
                let at = screen.place(words);
                screen.point(at);
                for pressed in [true, false] {
                    screen.frame(vec![egui::Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
                }
            };
            begin(&mut screen, "Videos");
            for (at, name) in ["g1", "g2", "g3"].into_iter().enumerate() {
                screen.wait(0.02 + at as f32 * 0.02);
                save(&format!("{name} zoom"), &screen);
            }
            screen.wait(1.0);
            begin(&mut screen, "Startup");
            screen.wait(0.15);
            save("g4 startup", &screen);
            screen.wait(1.0);
            begin(&mut screen, "Clean up");
            screen.wait(0.12);
            save("g5 clean", &screen);
            screen.wait(1.0);
            motion::begin(&screen.ctx, cleared());
            screen.wait(0.2);
            save("g6 sparks", &screen);
        });
    });
}

/// Only the map, which is a lot quicker: `TIDY_PICTURES=<folder> cargo test only_the_map -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_the_map() {
    use window::Section;
    let folder = PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let window = |section: Section| {
        let mut screen = Screen::new(2.0);
        screen.window(section);
        screen
    };
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut screen = window(Section::Drives);
            save("b1 map", &screen);
            screen.press("Bladewake");
            save("b2 game", &screen);
            screen.point(screen.place("Hold to remove"));
            screen.button(screen.place("Hold to remove"), true);
            screen.wait(0.5);
            save("b3 held", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Drives);
            screen.press("Videos");
            save("c1 inside", &screen);
            screen.press("D:");
            save("c2 other drive", &screen);
            screen.press("More games");
            save("c2b more games", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Drives);
            screen.app.see(closer_page::View::Folders);
            screen.settle();
            save("m1 folders", &screen);
            for words in ["Users", "sam", "Videos", "Holidays"] { screen.click(screen.line(words)) }
            save("m1b opened", &screen);
            screen.click(screen.line("alps.mkv"));
            save("m1c file", &screen);
            screen.click(screen.line("Videos"));
            screen.press("Look inside");
            save("m1d inside", &screen);
            screen.point(screen.place("birthday.mov"));
            screen.wait(0.5);
            save("m1e pointed", &screen);
        });
        s.spawn(|| {
            let mut screen = window(Section::Drives);
            screen.app.see(closer_page::View::Folders);
            screen.settle();
            screen.click(screen.line("Users"));
            screen.press("Look inside");
            save("m1f users", &screen);
            screen.press("Photos");
            save("m1g only photos", &screen);
        });
    });
}

/// Only the page with apps: `TIDY_PICTURES=<folder> cargo test only_the_apps -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_the_apps() {
    use window::Section;
    let folder = PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let window = |section: Section| {
        let mut screen = Screen::new(2.0);
        screen.window(section);
        screen
    };
    let (save, window) = (&save, &window);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut screen = window(Section::Apps);
            save("p1 apps", &screen);
            screen.press("Harbour Chat");
            screen.point(screen.place("Night Recorder"));
            save("p2 chosen", &screen);
            screen.point(screen.place("Hold to uninstall"));
            screen.button(screen.place("Hold to uninstall"), true);
            screen.wait(0.5);
            save("p3 held", &screen);
            screen.wait(0.5);
            screen.button(Pos2::ZERO, false);
            screen.settle();
            save("p4 left", &screen);
            screen.hold("Hold to remove");
            save("p5 done", &screen);
        });
        for app in ["Studio", "Editor", "Paperboat", "Orbiter"] {
            s.spawn(move || {
                let mut screen = window(Section::Apps);
                if !screen.has(app) { return }
                screen.press(app);
                screen.hold("Hold to uninstall");
                save(&format!("p6 {app}"), &screen);
            });
        }
        s.spawn(|| {
            let mut screen = window(Section::Apps);
            screen.press("Search apps");
            screen.write("zzz");
            save("p7 none", &screen);
            screen.key(Key::Escape);
            let going = screen.app.installed.list[3].clone();
            screen.app.installed.chosen = Some(going.id());
            screen.app.installed.going = Some(going);
            screen.wait(0.5);
            save("p8 going", &screen);
            screen.app.installed.going = None;
            screen.app.looks.clear();
            screen.app.looking = Some(('C', Default::default()));
            screen.wait(0.5);
            save("p9 measuring", &screen);
        });
        s.spawn(|| {
            // One with a long version, one that nobody knows much about, one that others need, and one that has to wait.
            let mut screen = window(Section::Apps);
            screen.app.prefs.parts = true;
            screen.press("App");
            let at = |screen: &Screen, name: &str| screen.app.installed.list.iter().position(|app| app.name == name).unwrap();
            let (long, bare) = (at(&screen, "Editor"), at(&screen, "Atlas"));
            screen.app.installed.list[long].raw.version = "26.218.1108.0006".into();
            let app = &mut screen.app.installed.list[bare];
            (app.raw.version, app.boots_known, app.size) = (String::new(), false, 0);
            for (name, picture) in [("Editor", "q1 long"), ("Atlas", "q2 unknown")] {
                screen.press(name);
                save(picture, &screen);
            }
            screen.app.installed.going = Some(screen.app.installed.list[long].clone());
            screen.wait(0.5);
            save("q3 waiting", &screen);
            screen.app.installed.going = None;
            screen.press("Search apps");
            screen.write("runtime");
            screen.press("Sample Runtime");
            save("q4 part", &screen);
        });
    });
}

/// The card that asks about new versions: `TIDY_PICTURES=<folder> cargo test only_the_question -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_the_question() {
    use window::Section;
    let folder = std::path::PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    std::fs::create_dir_all(&folder).unwrap();
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut s = Screen::new(2.0);
    s.app.updates.pretend_new();
    s.open(false);
    save("asks", &s);
    s.app.updates.answer(renew::Answer::Itself);
    s.window(Section::About);
    save("asks about", &s);
}

/// Only what the settings say about cleaning up: `TIDY_PICTURES=<folder> cargo test only_the_cleaning -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_the_cleaning() {
    use window::Section;
    let folder = PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut screen = Screen::new(2.0);
    screen.window(Section::Settings);
    for (at, name) in [(245.0, "s1 clean up"), (600.0, "s2 lists")] {
        screen.app.panel.as_mut().unwrap().scroll = at;
        screen.wait(0.6);
        save(name, &screen);
    }
    screen.press("Every week");
    save("s3 every week", &screen);
}

/// A drive that's as full as a real one: `TIDY_PICTURES=<folder> cargo test only_a_full_drive -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_a_full_drive() {
    use tidy::nest::Root;
    let folder = PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    let mut files: Vec<(String, u64)> = vec![("pagefile.sys".into(), 22 << 30), ("Windows/System32/all.dll".into(), 9 << 30), ("Program Files/Common Files/shared.dll".into(), 3 << 30)];
    let mut next = 7u64;
    let mut size = |most: u64| { next = next.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((next >> 40) % (most << 10)).pow(2) / (most << 10) * (1 << 20) + (2 << 20) };
    for (place, ending, many, most) in [
        ("Users/Sam/Videos/Holidays 2026", "mp4", 14, 14), ("Users/Sam/Videos/Holidays 2025", "mp4", 9, 9), ("Users/Sam/Videos/Captures", "mkv", 30, 6), ("Users/Sam/Videos/Birthday", "mov", 4, 5),
        ("Users/Sam/Pictures/2026", "raw", 160, 1), ("Users/Sam/Pictures/2025", "raw", 90, 1), ("Users/Sam/Pictures/Old phone", "jpg", 60, 1),
        ("Users/Sam/Documents/Studio work/Drafts", "psd", 40, 2), ("Users/Sam/Documents/Studio work/Final", "psd", 12, 2), ("Users/Sam/Documents/School", "pdf", 30, 1), ("Users/Sam/Downloads", "zip", 22, 6),
        ("Users/Sam/AppData/Local/Browser/Cache", "bin", 50, 1), ("Users/Sam/AppData/Local/Packages", "dat", 30, 1), ("Users/Sam/AppData/Roaming/Chat", "dat", 12, 1),
        ("Program Files/Studio", "dll", 25, 3), ("Program Files/Cutter/Effects", "dll", 40, 1), ("Program Files/Cutter/Fonts", "dll", 15, 1), ("Windows/WinSxS", "dll", 80, 1), ("Windows/Installer", "msi", 20, 2),
    ] {
        for nth in 1..=many { files.push((format!("{place}/{} {nth}.{ending}", ["Evening", "Lake", "Garden", "Final cut", "Harbour", "Sketch"][nth % 6]), size(most))) }
    }
    let files: Vec<(&str, u64)> = files.iter().map(|(name, size)| (name.as_str(), *size)).collect();
    let mut screen = Screen::new(2.0);
    screen.window(window::Section::Drives);
    let look = screen.app.looks.get_mut(&'C').unwrap();
    let mut drive = Drive::of(&files);
    drive.root = look.drive.root.clone();
    (look.drive, look.games) = (drive, vec![]);
    let all: Vec<PathBuf> = (0..look.drive.folders.len()).map(|at| look.drive.path(at)).collect();
    screen.app.closer.inside.only_known(all.into_iter());
    screen.app.add_up('C');
    screen.app.see(closer_page::View::Folders);
    screen.settle();
    save("f1 all", &screen);
    let at = |screen: &Screen, parts: &[&str]| Root::Folder(screen.app.looks[&'C'].drive.find(&parts.iter().map(|part| (*part).to_owned()).collect::<Vec<_>>()).unwrap());
    for (name, parts) in [("f2 sam", &["Users", "Sam"][..]), ("f3 pictures", &["Users", "Sam", "Pictures"]), ("f4 deep", &["Users", "Sam", "Documents", "Studio work", "Drafts"])] {
        let root = at(&screen, parts);
        screen.app.go_in(root, None);
        screen.settle();
        save(name, &screen);
    }
    screen.app.see(closer_page::View::Map);
    screen.settle();
    screen.app.go_in(Root::Kind(kinds::Kind::Videos), None);
    screen.settle();
    save("f5 videos", &screen);
    screen.app.see(closer_page::View::Folders);
    screen.settle();
    for words in ["Videos", "Captures"] { screen.click(screen.texts.iter().find(|(t, place)| t == words && place.left() > 524.0 && place.top() > 64.0).unwrap().1.center()) }
    screen.frame(vec![egui::Event::PointerGone]);
    screen.settle();
    save("f6 picked", &screen);
}

/// Folders many levels down, with long names: `TIDY_PICTURES=<folder> cargo test only_deep_folders -- --ignored`
#[test]
#[ignore = "only when pictures are wanted"]
fn only_deep_folders() {
    use tidy::nest::Root;
    let folder = PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    let save = |name: &str, screen: &Screen| screen.paper.draw(&screen.ctx, screen.size(), 2.0, WALL).save(folder.join(format!("{name}.png"))).unwrap();
    const GB: u64 = 1 << 30;
    let work = "Users/Sam/Documents/Studio work/Mountain film 2026/Footage from the second week/Camera B, evening shots";
    let named: Vec<(String, u64)> = [
        (format!("{work}/Ridge at sunset, long take 3.mov"), 21), (format!("{work}/Ridge at sunset, long take 4.mov"), 16), (format!("{work}/Lake.mov"), 9),
        (format!("{work}/Sound recordings, unsorted/Wind on the ridge, third try.wav"), 7), (format!("{work}/Sound recordings, unsorted/Boots on gravel.wav"), 4),
        ("Users/Sam/Documents/Studio work/Mountain film 2026/Footage from the second week/Camera A/Crossing the river.mov".into(), 19),
        ("Users/Sam/Documents/Studio work/Mountain film 2026/Footage from the first week/Arrival.mov".into(), 24),
        ("Users/Sam/Documents/Studio work/Mountain film 2026/Drafts to send/Draft 7 with music.mp4".into(), 8),
        ("Users/Sam/Documents/Studio work/Harbour film 2025/Final version for the festival.mp4".into(), 18),
        ("Users/Sam/Documents/School/Scans of old notebooks.pdf".into(), 5), ("Users/Sam/Pictures/2026/Evening.raw".into(), 30), ("Users/Sam/Downloads/Setup.zip".into(), 14),
        ("Program Files/Studio/studio.dll".into(), 40), ("Windows/System32/all.dll".into(), 28),
    ].into_iter().map(|(name, size)| (name, size * GB)).collect();
    let files: Vec<(&str, u64)> = named.iter().map(|(name, size)| (name.as_str(), *size)).collect();
    let mut screen = Screen::new(2.0);
    screen.window(window::Section::Drives);
    let look = screen.app.looks.get_mut(&'C').unwrap();
    let mut drive = Drive::of(&files);
    drive.root = look.drive.root.clone();
    (look.drive, look.games) = (drive, vec![]);
    let all: Vec<PathBuf> = (0..look.drive.folders.len()).map(|at| look.drive.path(at)).collect();
    screen.app.closer.inside.only_known(all.into_iter());
    screen.app.add_up('C');
    screen.app.see(closer_page::View::Folders);
    screen.settle();
    let parts: Vec<String> = work.split('/').map(str::to_owned).collect();
    let path = |screen: &Screen, many: usize| { let drive = &screen.app.looks[&'C'].drive; drive.path(drive.find(&parts[..many]).unwrap()) };
    // Opened in the list, one within the other.
    let open: Vec<PathBuf> = (1..=parts.len()).map(|many| path(&screen, many)).collect();
    screen.app.closer.inside.open_all(open.into_iter());
    screen.settle();
    save("d1 list", &screen);
    let last = path(&screen, parts.len()).join("Ridge at sunset, long take 3.mov");
    screen.app.closer.inside.select(&screen.ctx, last);
    screen.app.panel.as_mut().unwrap().scroll = 110.0;
    screen.settle();
    save("d2 list below", &screen);
    // And gone into, one after the other.
    for many in [4, 5, 6, 7] {
        let root = Root::Folder(screen.app.looks[&'C'].drive.find(&parts[..many]).unwrap());
        screen.app.go_in(root, None);
        screen.settle();
        save(&format!("d3 inside {many}"), &screen);
    }
}

/// The popup pulled to each of the sizes in TIDY_PULLED, as "304x0 480x500": 0 is as it comes.
/// The buttons below the rings in every state they have.
#[test]
#[ignore = "only when pictures are wanted"]
fn only_the_buttons() {
    let folder = std::path::PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    for scale in [1.0, 2.0] {
        let mut s = Screen::new(scale);
        let save = |s: &Screen, name: &str| clear(&s.paper, &s.ctx, s.size(), scale).save(folder.join(format!("{name} {scale}.png"))).unwrap();
        s.open(false);
        s.wait(1.0);
        save(&s, "1 popup");
        for (name, words) in [("2 clean up", "Clean up"), ("3 startup", "Startup"), ("4 find", "Find anything")] {
            s.point(s.place(words));
            save(&s, name);
        }
        s.point(Pos2::ZERO);
        let all = s.app.spaces.clone();
        for many in [1, 3, 4] {
            s.app.spaces = all.iter().cycle().take(many).cloned().enumerate().map(|(at, space)| Space { letter: (b'C' + at as u8) as char, ..space }).collect();
            s.wait(1.0);
            save(&s, &format!("5 drives {many}"));
        }
        s.app.spaces = all;
        s.app.picked.clear();
        s.app.weigh_up();
        let mut first = s.app.starts[0].clone();
        (first.on, first.weight) = (true, Some(Weight::Heavy));
        s.app.starts = vec![first; 15];
        s.app.prefs.keys = tidy::prefs::Keys::CtrlSpace;
        s.wait(1.0);
        save(&s, "6 clean");
        s.app.known = (false, false);
        s.app.prefs.keys = tidy::prefs::Keys::None;
        s.wait(0.5);
        save(&s, "7 looking");
    }
}

#[test]
#[ignore = "only when pictures are wanted"]
fn pulled_pictures() {
    let folder = std::path::PathBuf::from(std::env::var_os("TIDY_PICTURES").expect("TIDY_PICTURES says where they go"));
    let scale = std::env::var("TIDY_SCALE").ok().and_then(|scale| scale.parse().ok()).unwrap_or(2.0);
    let mut s = Screen::new(scale);
    s.open(false);
    s.wait(1.0);
    for (at, size) in std::env::var("TIDY_PULLED").unwrap().split_whitespace().enumerate() {
        let some = |text: &str| text.parse::<f32>().ok().filter(|size| *size > 0.0);
        let (wide, high) = size.split_once('x').unwrap();
        pull::pull_to(some(wide), some(high));
        for _ in 0..if at == 0 { 1 } else { 3 } {
            s.wait(if at == 0 { 1.0 } else { 0.0 });
            s.frame(vec![]);
        }
        clear(&s.paper, &s.ctx, s.size(), scale).save(folder.join(format!("p{at:03}.png"))).unwrap();
    }
}

/// On black and on white, and what's between them is how solid it is.
fn clear(paper: &Paper, ctx: &egui::Context, size: Vec2, scale: f32) -> image::RgbaImage {
    let (dark, light) = (paper.draw(ctx, size, scale, Color32::BLACK), paper.draw(ctx, size, scale, Color32::WHITE));
    image::RgbaImage::from_fn(dark.width(), dark.height(), |x, y| {
        let (on, off) = (dark.get_pixel(x, y).0, light.get_pixel(x, y).0);
        let solid = 255 - (off[1] - on[1].min(off[1]));
        let part = |at: usize| if solid == 0 { 0 } else { (u32::from(on[at]) * 255 / u32::from(solid)).min(255) as u8 };
        image::Rgba([part(0), part(1), part(2), solid])
    })
}
