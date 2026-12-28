//! Which part of a game's wide picture is shown, and which picture is taken.

use image::{Rgba, RgbaImage};
use std::fs;
use tidy::{crop::Columns, steam};

/// A dark picture with something in it at this place.
fn with_something(at: f32) -> RgbaImage {
    RgbaImage::from_fn(960, 310, |x, y| {
        let (dx, dy) = (x as f32 - at * 960.0, y as f32 - 155.0);
        if dx.hypot(dy) < 90.0 { if (x / 20 + y / 20) % 2 == 0 { Rgba([230, 150, 60, 255]) } else { Rgba([120, 60, 30, 255]) } } else { Rgba([12, 14, 22, 255]) }
    })
}

#[test]
fn what_there_is_to_see_is_in_the_picture() {
    for at in [0.15, 0.3, 0.5, 0.8] {
        let columns = Columns::of(&with_something(at));
        for wide in [0.18, 0.23, 0.32] {
            let middle = columns.best(wide);
            assert!((middle - at.max(wide / 2.0)).abs() < 0.05, "at {at} with {wide} wide it's {middle}");
        }
    }
}

#[test]
fn it_never_leaves_the_picture() {
    let columns = Columns::of(&with_something(0.02));
    for wide in [0.01, 0.2, 0.5, 0.97, 1.0, 1.4] {
        let middle = columns.best(wide);
        let half = wide.min(1.0) / 2.0;
        assert!(middle - half >= -0.001 && middle + half <= 1.001, "{wide}: {middle}");
    }
    assert!((columns.best(1.0) - 0.5).abs() < 0.001);
}

#[test]
fn without_anything_to_see_it_is_the_middle() {
    let grey = Columns::of(&RgbaImage::from_pixel(960, 310, Rgba([90, 90, 90, 255])));
    assert!((grey.best(0.25) - 0.5).abs() < 0.02);
    assert!(Columns::of(&RgbaImage::from_pixel(1920, 620, Rgba([0, 0, 0, 255]))).is_empty());
    assert!(!Columns::of(&with_something(0.5)).is_empty());
}

#[test]
fn the_picture_without_a_title_comes_first() {
    let steam = std::env::temp_dir().join(format!("tidy-banners-{}", std::process::id()));
    let put = |place: &str| { let path = steam.join("appcache/librarycache").join(place); fs::create_dir_all(path.parent().unwrap()).unwrap(); fs::write(path, b"x").unwrap() };
    for place in ["7/header.jpg", "7/abc/library_hero.jpg", "8/abc/library_header.jpg", "493490/library_hero.jpg", "493490/header.jpg"] { put(place) }
    let names = |app: u32| steam::banners(&steam, app).iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
    assert_eq!(names(7), ["library_hero.jpg", "header.jpg"]);
    assert_eq!(names(8), ["library_header.jpg"]);
    assert_eq!(names(493490), ["header.jpg"]);
    assert!(names(9).is_empty());
    let _ = fs::remove_dir_all(steam);
}

#[test]
fn a_known_place_wins_and_stays_inside() {
    let columns = Columns::of(&with_something(0.2)).around(Some(0.68));
    assert_eq!(columns.best(0.2), 0.68);
    assert!((columns.best(0.8) - 0.6).abs() < 0.001);
    assert_eq!(steam::middle(730), Some(0.68));
}
