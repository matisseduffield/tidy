//! How the wide pictures of games are cut: `cargo run --release --example covers -- <Steam's folder> <file.png> <game> <game> …`. Each gets
//! a row, cut to the shapes of a tall, a narrow, a wide and a small tile.

use std::path::Path;
use tidy::{crop::Columns, steam};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let shapes = [(276, 382), (210, 382), (472, 240), (300, 300)];
    let apps: Vec<u32> = args[2..].iter().filter_map(|app| app.parse().ok()).collect();
    let mut sheet = image::RgbaImage::new(1300, 392 * apps.len() as u32);
    for (row, app) in apps.iter().enumerate() {
        let open = |path: &Path| image::load_from_memory(&std::fs::read(path).ok()?).ok().map(image::DynamicImage::into_rgba8);
        let Some((path, art)) = steam::banners(Path::new(&args[0]), *app).into_iter().find_map(|path| open(&path).filter(|art| !Columns::of(art).is_empty()).map(|art| (path, art))) else { println!("{app}: none"); continue };
        let columns = Columns::of(&art).around(steam::middle(*app));
        let (have_x, have_y) = (art.width() as f32, art.height() as f32);
        print!("{app}: {}", path.file_name().unwrap_or_default().to_string_lossy());
        let mut left = 0;
        for (x, y) in shapes {
            let scale = (x as f32 / have_x).max(y as f32 / have_y);
            let (wide, high) = (x as f32 / scale, y as f32 / scale);
            let middle = columns.best(wide / have_x);
            print!(" {middle:.2}");
            let part = image::imageops::crop_imm(&art, (middle * have_x - wide / 2.0).max(0.0) as u32, ((have_y - high) / 2.0) as u32, wide as u32, high as u32).to_image();
            image::imageops::overlay(&mut sheet, &image::imageops::resize(&part, x, y, image::imageops::FilterType::Triangle), left, row as i64 * 392);
            left += i64::from(x) + 10;
        }
        println!();
    }
    sheet.save(&args[1]).unwrap();
}
