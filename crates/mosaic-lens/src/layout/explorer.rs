//! Windows Details view. A repeated, aligned date column is a more stable
//! guide to the row centres than either icons or short names.
use super::*;
use std::ops::Range;

fn lattice(im: &RgbImage) -> Option<Grid> {
    let (w, h) = im.dimensions();
    if w < 180 || h < 50 || w > 6000 || h > 5000 {
        return None;
    }
    let mut xs = vec![0.; w as usize];
    let mut ys = vec![0.; h as usize];
    for (y, dy) in ys.iter_mut().enumerate().skip(1) {
        for (x, dx) in xs.iter_mut().enumerate().skip(1) {
            let (x, y) = (x as u32, y as u32);
            let p = im.get_pixel(x, y).0;
            if diff(p, im.get_pixel(x - 1, y).0) > 5 {
                *dx += 1.
            }
            if diff(p, im.get_pixel(x, y - 1).0) > 5 {
                *dy += 1.
            }
        }
    }
    (2..=10)
        .filter_map(|b| {
            let (x, a) = bucket(&xs, b);
            let (y, c) = bucket(&ys, b);
            (a > 0.55 && c > 0.55).then_some(Grid {
                block: b as u32,
                ox: x as u32,
                oy: y as u32,
                strength: a + c * 0.2,
            })
        })
        .max_by(|a, b| a.strength.total_cmp(&b.strength))
}
fn runs(v: impl Iterator<Item = bool>, gap: usize) -> Vec<Range<usize>> {
    let mut spans: Vec<Range<usize>> = vec![];
    for (i, on) in v.enumerate() {
        if !on {
            continue;
        }
        if let Some(last) = spans.last_mut()
            && i - last.end <= gap
        {
            last.end = i + 1
        } else {
            spans.push(i..i + 1)
        }
    }
    spans
}
struct Scan {
    grid: Grid,
    rows: Vec<Vec<u8>>,
}
impl Scan {
    fn new(im: &RgbImage, grid: Grid) -> Self {
        let b = grid.block;
        let rows = (grid.oy..=im.height() - b)
            .step_by(b as usize)
            .map(|y| {
                let pixel = |x, y| im.get_pixel(x, y).0;
                let cols = (grid.ox..=im.width() - b).step_by(b as usize);
                let mut colors: Vec<_> =
                    cols.clone().map(|x| pixel(x + b / 2, y + b / 2)).collect();
                colors.sort_unstable();
                // Estimate the background on each horizontal band separately:
                // an Explorer selection can be blue with darker horizontal borders.
                let bg = colors
                    .chunk_by(|a, b| a == b)
                    .max_by_key(|s| s.len())
                    .unwrap()[0];
                cols.map(|x| {
                    let p = pixel(x + b / 2, y + b / 2);
                    if diff(p, pixel(x, y)) > 3 || diff(p, pixel(x + b - 1, y + b - 1)) > 3 {
                        return 0;
                    }
                    diff(p, bg)
                })
                .collect()
            })
            .collect();
        Self { grid, rows }
    }
    fn names(&self, date: Range<usize>) -> Option<Layout> {
        let b = self.grid.block as usize;
        let w = self.rows[0].len();
        if !(52..=192).contains(&(date.len() * b)) || date.start * b < 70 || date.end + 4 >= w {
            return None;
        }
        let on = self
            .rows
            .iter()
            .map(|row| row[date.clone()].iter().filter(|&&d| d > 4).count() * 5 >= date.len() * 2);
        let bands: Vec<_> = runs(on, 0)
            .into_iter()
            .filter(|r| r.len() * b >= 6 && r.len() * b <= 32)
            .collect();
        if bands.len() < 3 {
            return None;
        }
        let mut gaps: Vec<_> = bands.windows(2).map(|p| p[1].start - p[0].start).collect();
        gaps.sort_unstable();
        let step = gaps[gaps.len() / 2];
        if !(17..=49).contains(&(step * b))
            || !(2.35..=5.3).contains(&(date.len() as f32 / step as f32))
            || gaps.iter().filter(|g| g.abs_diff(step) <= 1).count() * 4 < gaps.len() * 3
        {
            return None;
        }
        let peak =
            |r: &Range<usize>, x: usize| r.clone().map(|y| self.rows[y][x]).max().unwrap_or(0);
        // Require another aligned metadata field beyond the date. This also
        // rejects paragraphs, message bubbles and tile puzzles.
        let matches =
            |x: usize| bands.iter().filter(|r| peak(r, x) > 6).count() * 3 >= 2 * bands.len();
        if (date.end + 3..w.min(date.end + step * 4))
            .filter(|&x| matches(x))
            .count()
            < 3
        {
            return None;
        }
        let mut icons: Vec<_> = bands
            .iter()
            .filter_map(|r| {
                let gap = (r.start + r.end).saturating_sub(step) / 2;
                (0..date.start).find(|&x| peak(r, x) > 14 && self.rows[gap][x] < 9)
            })
            .collect();
        if icons.len() * 4 < bands.len() * 3 {
            return None;
        }
        icons.sort_unstable();
        let left = icons[(icons.len() - 1) / 2];
        if icons.iter().filter(|x| x.abs_diff(left) <= 2).count() * 4 < icons.len() * 3 {
            return None;
        }
        // Scale the icon/gutter and nominal em with the measured row pitch
        // (the standard 28 px layout reserves 20 px and uses 12 px text).
        let start = left + (step * 5 + 3) / 7;
        if start + 2 >= date.start || !(start..start + 3).any(matches) {
            return None;
        }
        let em = (step as f32 * b as f32 * 3. / 7.).round().clamp(9., 24.);
        let mut rows = vec![];
        for band in &bands {
            let yr = band.start.saturating_sub(1)..(band.end + 1).min(self.rows.len());
            let Some(last) = (start..date.start.saturating_sub(2))
                .rev()
                .find(|&x| peak(&yr, x) > 4)
            else {
                continue;
            };
            let span = (last - start + 1) * b;
            if !(4..=960).contains(&span)
                || !(start..=(start + 3).min(last)).any(|x| peak(band, x) > 6)
            {
                continue;
            }
            let count = (span as f32 / (em * 0.61)).round().clamp(1., 64.) as usize;
            let pitch = span as f32 / count as f32;
            let side = (yr.len() * b) as f32;
            let mut row = Row {
                x: (self.grid.ox as usize + start * b) as f32 + (pitch - 1.) * 0.5,
                y: (self.grid.oy as usize + yr.start * b) as f32 + (side - 1.) * 0.5,
                pitch,
                side,
                count,
                sizing: None,
            };
            row.set_size(em);
            if rows.len() == 16
                || rows.iter().map(|r: &Row| r.count).sum::<usize>() + count > MAX_CELLS
            {
                break;
            }
            rows.push(row)
        }
        if rows.len() < 3 || rows.len() * 4 < bands.len().min(16) * 3 {
            return None;
        }
        Some(Layout {
            strip: true,
            explorer: true,
            grid: self.grid,
            size: em,
            rows,
        })
    }
}
pub(super) fn detect(im: &RgbImage) -> Option<Layout> {
    let scan = Scan::new(im, lattice(im)?);
    let active =
        (0..scan.rows[0].len()).map(|x| scan.rows.iter().filter(|r| r[x] > 3).take(3).count() >= 3);
    let gap = (11 / scan.grid.block as usize).max(1);
    runs(active, gap)
        .into_iter()
        .find_map(|date| scan.names(date))
}
