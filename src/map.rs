//! Fills a box with one tile for each size, as square as they'll go.

/// Left, top, width and height of each. Sizes go from big to small. Small ones get a little more than their share, or nobody could
/// point at them.
pub fn squares(sizes: &[u64], wide: f32, high: f32) -> Vec<[f32; 4]> {
    let all = sizes.iter().sum::<u64>().max(1) as f32;
    let shares: Vec<f32> = sizes.iter().map(|size| (*size as f32 / all).max(0.028)).collect();
    exactly(&shares, wide, high)
}

/// The same, with each getting its share and no more. These go from big to small too.
pub fn exactly(shares: &[f32], wide: f32, high: f32) -> Vec<[f32; 4]> {
    let scale = wide * high / shares.iter().sum::<f32>().max(f32::MIN_POSITIVE);
    let areas: Vec<f32> = shares.iter().map(|share| share * scale).collect();
    let (mut x, mut y, mut w, mut h) = (0.0, 0.0, wide, high);
    let mut out = Vec::with_capacity(areas.len());
    let mut left = &areas[..];
    while !left.is_empty() {
        let side = w.min(h).max(f32::MIN_POSITIVE);
        // How far from square the worst of these would be, next to each other along the short side.
        let worst = |row: &[f32]| {
            let deep = row.iter().sum::<f32>() / side;
            row.iter().map(|area| (deep * deep / area).max(area / (deep * deep))).fold(0.0, f32::max)
        };
        let mut many = 1;
        while many < left.len() && worst(&left[..=many]) <= worst(&left[..many]) {
            many += 1;
        }
        let (row, rest) = left.split_at(many);
        let deep = row.iter().sum::<f32>() / side;
        let mut along = 0.0;
        for area in row {
            let long = area / deep;
            out.push(if w >= h { [x, y + along, deep, long] } else { [x + along, y, long, deep] });
            along += long;
        }
        if w >= h { (x, w) = (x + deep, w - deep) } else { (y, h) = (y + deep, h - deep) }
        left = rest;
    }
    out
}
