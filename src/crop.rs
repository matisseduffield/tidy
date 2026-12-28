//! Which part of a wide picture to show in a box that's narrower than it is.

/// How much there is to see in each of its columns, from left to right.
#[derive(Clone, Debug, PartialEq)]
pub struct Columns(Vec<f32>, Option<f32>);

const WIDE: u32 = 96;
const HIGH: u32 = 32;

impl Columns {
    pub fn of(picture: &image::RgbaImage) -> Self {
        let small = image::imageops::resize(picture, WIDE, HIGH, image::imageops::FilterType::Triangle);
        let dot = |x: u32, y: u32| small.get_pixel(x.min(WIDE - 1), y.min(HIGH - 1)).0.map(f32::from);
        let apart = |a: [f32; 4], b: [f32; 4]| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f32>() / 3.0;
        let columns = (0..WIDE).map(|x| {
            let seen: f32 = (0..HIGH).map(|y| {
                let here = dot(x, y);
                let most = here[0].max(here[1]).max(here[2]);
                let least = here[0].min(here[1]).min(here[2]);
                // One hard edge counts for little more than a soft one. Something lit up or in colour counts a bit by itself.
                (apart(here, dot(x + 1, y)) + apart(here, dot(x, y + 1))).min(60.0) + (most - least) * 0.05 + if most < 235.0 { most * 0.02 } else { 0.0 }
            }).sum();
            seen / HIGH as f32
        });
        Self(columns.collect(), None)
    }

    /// For a picture of which it's known where to look.
    pub fn around(self, middle: Option<f32>) -> Self { Self(self.0, middle) }

    /// Whether it's all one colour, or as good as.
    pub fn is_empty(&self) -> bool { self.0.iter().sum::<f32>() / (self.0.len() as f32) < 0.6 }

    /// The middle of the best part that's this wide, both as a share of the whole width. Rather the middle of the picture, if that's
    /// about as good: that's where whoever made it expects it to be cut.
    pub fn best(&self, wide: f32) -> f32 {
        let inside = |middle: f32| middle.clamp(wide.min(1.0) / 2.0, 1.0 - wide.min(1.0) / 2.0);
        if let Some(middle) = self.1 { return inside(middle) }
        let many = self.0.len();
        let window = ((wide * many as f32).round() as usize).clamp(1, many);
        let score = |from: usize| {
            // What's in the middle of the part counts for more than what's cut at its edges.
            let seen: f32 = (0..window).map(|i| self.0[from + i] * (1.0 - 0.6 * ((i as f32 + 0.5) / window as f32 - 0.5).abs() * 2.0)).sum();
            let middle = (from as f32 + window as f32 / 2.0) / many as f32;
            (middle, seen * (1.0 - 0.5 * (middle - 0.5).abs()))
        };
        let (middle, _) = (0..=many - window).map(score).max_by(|a, b| a.1.total_cmp(&b.1).then((b.0 - 0.5).abs().total_cmp(&(a.0 - 0.5).abs()))).unwrap_or((0.5, 0.0));
        inside(middle)
    }
}
