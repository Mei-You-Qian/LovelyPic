//! Find rows of repeated, square, flat samples amid non-mosaic surroundings.
//! No assumptions about the position of an avatar, bubble or the text colour.
use super::{Row, diff, grid};
use image::RgbImage;

struct Track {
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
    block: u32,
    lines: u32,
}
impl Track {
    fn accepts(&self, l: u32, r: u32, y: u32, b: u32) -> bool {
        if self.block != b || l % b != self.left % b || y > self.bottom + b || self.top == y {
            return false;
        }
        let common = self.right.min(r).saturating_sub(self.left.max(l));
        common * 2 >= (self.right - self.left).min(r - l)
    }
    fn row(mut self, im: &RgbImage) -> Option<Row> {
        let b = self.block;
        let h = self.bottom - self.top;
        // Bubble outlines sometimes share the grid phase. Trim any flat
        // side padding by checking the local margin, including both ends.
        let has_ink = |x: u32| {
            let x = x + b / 2;
            let ref_y = self
                .top
                .checked_sub(2)
                .unwrap_or_else(|| (self.bottom + 1).min(im.height() - 1));
            let bg = im.get_pixel(x, ref_y).0;
            (self.top + b / 2..self.bottom)
                .step_by(b as usize)
                .any(|y| diff(im.get_pixel(x, y).0, bg) >= 12)
        };
        while self.left + b <= self.right && !has_ink(self.left) {
            self.left += b
        }
        while self.left + b <= self.right && !has_ink(self.right - b) {
            self.right -= b
        }
        let w = self.right - self.left;
        if h < 3 * b
            || h > 12 * b
            || w < h * 2
            || h > 100
            || !h.is_multiple_of(b)
            || self.lines * b * 2 < h * (b - 1)
        {
            return None;
        }
        let count = (w as f32 / h as f32).round().clamp(2., 64.) as usize;
        let pitch = w as f32 / count as f32;
        let row = Row {
            sizing: None,
            x: self.left as f32 + (pitch - 1.) / 2.,
            y: self.top as f32 + (h - 1) as f32 / 2.,
            side: h as f32,
            pitch,
            count,
        };
        let g = grid(im, &[row], 0);
        if g.block != b || g.strength < 0.74 || g.ox != self.left % b || g.oy != self.top % b {
            return None;
        }
        // Exclude striped backgrounds with no independent vertical texture.
        let mut tones = std::collections::HashSet::new();
        for y in (self.top..self.bottom).step_by(b as usize) {
            for x in (self.left..self.right).step_by(b as usize) {
                let c = im.get_pixel(x, y).0;
                tones.insert((c[0] as u16 + c[1] as u16 + c[2] as u16) / 6);
            }
        }
        (tones.len() >= 9).then_some(row)
    }
}

// A few descenders may continue through a nominally blank block. Measure
// support relative to the peak in this band and require ink on both sides.
fn split_lines(im: &RgbImage, row: Row, out: &mut Vec<Row>) {
    let g = grid(im, &[row], 0);
    let b = g.block;
    let h = row.side.round() as u32;
    if b < 2 || h < 7 * b || !h.is_multiple_of(b) {
        out.push(row);
        return;
    }
    let left = (row.x - (row.pitch - 1.) / 2.).round() as u32;
    let end = (left + (row.pitch * row.count as f32).round() as u32).min(im.width());
    let top = (row.y - (row.side - 1.) / 2.).round() as u32;
    if top + h > im.height() {
        out.push(row);
        return;
    }
    let profile: Vec<_> = (0..h / b)
        .map(|i| {
            let y = top + i * b + b / 2;
            (left + b..end)
                .step_by(b as usize)
                .filter(|&x| diff(im.get_pixel(x - 1, y).0, im.get_pixel(x, y).0) >= 10)
                .count()
        })
        .collect();
    let peak = profile.iter().copied().max().unwrap_or(0);
    let mut spans = vec![];
    let mut start = None;
    for (i, &v) in profile.iter().chain([0].iter()).enumerate() {
        if v >= 4 && v * 10 >= 3 * peak {
            start.get_or_insert(i);
        } else if let Some(a) = start.take()
            && i >= a + 3
        {
            spans.push((a, i))
        }
    }
    if spans.len() < 2 {
        out.push(row);
        return;
    }
    let mut rows = vec![];
    for (a, z) in spans {
        let y0 = top + a as u32 * b;
        let mut side = (z - a) as u32 * b;
        // A nearly uniform underline has few transitions along x. Keep
        // a final block row that contrasts with the margin below it.
        if z + 1 == profile.len() && top + h < im.height() {
            let line = (left..end)
                .step_by(b as usize)
                .filter(|&x| {
                    diff(
                        im.get_pixel(x, top + h - b / 2).0,
                        im.get_pixel(x, top + h).0,
                    ) >= 16
                })
                .count();
            if line * 3 * b as usize >= (end - left) as usize {
                side += b
            }
        }
        let mut edges = (left.max(1)..=end.min(im.width() - 1))
            .filter(|x| x % b == g.ox)
            .filter(|&x| {
                (y0 + b / 2..y0 + side)
                    .step_by(b as usize)
                    .any(|y| diff(im.get_pixel(x - 1, y).0, im.get_pixel(x, y).0) >= 12)
            });
        let Some(l) = edges.next() else { continue };
        let Some(r) = edges.next_back() else { continue };
        if r - l < side * 2 {
            continue;
        }
        let count = ((r - l) as f32 / side as f32).round().clamp(2., 64.) as usize;
        let pitch = (r - l) as f32 / count as f32;
        let line = Row {
            sizing: None,
            x: l as f32 + (pitch - 1.) / 2.,
            y: y0 as f32 + (side - 1) as f32 / 2.,
            pitch,
            count,
            side: side as f32,
        };
        if line.valid(im) && grid(im, &[line], 0).block == b {
            rows.push(line)
        }
    }
    if rows.len() >= 2 {
        out.extend(rows)
    } else {
        out.push(row)
    }
}

pub(super) fn detect(im: &RgbImage) -> Vec<Row> {
    let (w, h) = im.dimensions();
    if w < 28 || h < 10 {
        return vec![];
    }
    let pixel = |x, y| im.get_pixel(x, y).0;
    let mut tracks = Vec::<Track>::new();
    let mut output = vec![];
    let mut edges = Vec::new();
    for y in 0..h - 1 {
        let mut j = 0;
        while j < tracks.len() {
            if y > tracks[j].bottom + tracks[j].block {
                if let Some(r) = tracks.swap_remove(j).row(im) {
                    output.push(r)
                }
            } else {
                j += 1
            }
        }
        if output.len() > 32 {
            return vec![];
        }
        edges.clear();
        for x in 2..w - 1 {
            let l = pixel(x - 1, y);
            let r = pixel(x, y);
            if diff(l, r) >= 10
                && diff(l, pixel(x - 2, y)) <= 3
                && diff(r, pixel(x + 1, y)) <= 3
                && diff(l, pixel(x - 1, y + 1)) <= 3
                && diff(r, pixel(x, y + 1)) <= 3
            {
                edges.push(x)
            }
        }
        if edges.len() < 6 {
            continue;
        }
        // Permit blank cells within a phrase. A changed phase ends the run,
        // so nearby decorative edges do not move its start.
        let mut gaps = [0u32; 13];
        for pair in edges.windows(2) {
            if let Some(a) = gaps.get_mut((pair[1] - pair[0]) as usize) {
                *a += 1
            }
        }
        for (b, &num) in gaps.iter().enumerate().skip(2) {
            if num < 3 {
                continue;
            }
            let b = b as u32;
            let mut first = 0;
            let mut exact = 0;
            for i in 1..=edges.len() {
                if i < edges.len() {
                    let delta = edges[i] - edges[i - 1];
                    if delta <= b * 8 && delta.is_multiple_of(b) {
                        exact += u32::from(delta == b);
                        continue;
                    }
                }
                let l = edges[first];
                let r = edges[i - 1];
                if i - first >= 6 && exact >= 3 && r - l >= 7 * b {
                    if let Some(t) = tracks.iter_mut().find(|t| t.accepts(l, r, y, b)) {
                        t.left = t.left.min(l);
                        t.right = t.right.max(r);
                        t.bottom = y + 2;
                        t.lines += 1;
                    } else {
                        tracks.push(Track {
                            left: l,
                            right: r,
                            top: y,
                            bottom: y + 2,
                            block: b,
                            lines: 1,
                        })
                    }
                }
                first = i;
                exact = 0;
            }
        }
    }
    output.extend(tracks.into_iter().filter_map(|t| t.row(im)));
    let mut split = vec![];
    for row in output {
        split_lines(im, row, &mut split)
    }
    let mut output = split;
    for row in &mut output {
        extend_faint_edge(im, row)
    }
    output.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    if output.len() > 16 || output.iter().map(|r| r.count).sum::<usize>() > crate::layout::MAX_CELLS
    {
        return vec![];
    }
    output
}
// An antialiased last block can be nearly invisible to the main tracker.
// Only accept it when its vertical boundaries coincide with this row's grid,
// its interior is flat, and a quieter margin follows it.
fn extend_faint_edge(im: &RgbImage, r: &mut Row) {
    let g = grid(im, &[*r], 0);
    let b = g.block;
    if !(2..=5).contains(&b) || g.strength < 0.8 || r.side > 3.5 * b as f32 {
        return;
    }
    let l = (r.x - (r.pitch - 1.) * 0.5).round() as u32;
    let end = (l + (r.pitch * r.count as f32).round() as u32).min(im.width());
    let bottom = (r.y + (r.side + 1.) * 0.5).round() as u32;
    if bottom + b + 1 >= im.height() || l + b >= end || bottom < 3 * b {
        return;
    }
    let mut active = 0;
    let mut edges = 0;
    let mut tails = 0;
    let mut ascenders = 0;
    let mut body = 0;
    let mut noise = 0;
    let mut blocks = 0;
    for x in (l..end - b + 1).step_by(b as usize) {
        let p = |x, y| im.get_pixel(x, y).0;
        let mid = bottom + b / 2;
        let ink = p(x + b / 2, mid);
        let reference = p(x + b / 2, bottom + b + 1);
        let density = |row: u32| diff(reference, p(x + b / 2, bottom - row * b + b / 2));
        ascenders += usize::from(density(3) >= 9);
        body += usize::from(density(1).min(density(2)) >= 12);
        active += usize::from(diff(ink, reference) >= 7 && diff(ink, p(x, bottom)) <= 3);
        // A Latin descender may occupy only one or two isolated tiles.
        // Require flat tiles that meet actual text and end at the next grid line.
        if diff(ink, reference) >= 10
            && diff(ink, p(x, bottom)) <= 3
            && diff(ink, p(x + b - 1, bottom + b - 1)) <= 3
            && diff(reference, p(x + b / 2, bottom)) >= 10
            && density(1) >= 15
            && diff(reference, p(x + b / 2, bottom + b)) <= 3
        {
            tails += 1;
        }
        if x > 0 {
            edges += usize::from(diff(p(x, mid), p(x - 1, mid)) >= 5);
            noise += usize::from(diff(p(x, bottom + b + 1), p(x - 1, bottom + b + 1)) >= 5)
        }
        blocks += 1
    }
    let dense = active >= 4 && active * 3 >= blocks && edges * 4 >= blocks;
    let sparse = blocks >= 18
        && r.side.round() as u32 == 3 * b
        && ascenders * 2 <= blocks
        && body * 4 >= blocks * 3
        && tails >= 3
        && tails * 16 >= blocks
        && edges >= tails
        && tails * 4 >= active * 3;
    if (dense || sparse) && edges > noise * 2 {
        r.side += b as f32;
        r.y += b as f32 / 2.;
        let span = r.pitch * r.count as f32;
        r.count = (span / r.side).round().clamp(2., 64.) as usize;
        r.pitch = span / r.count as f32;
        r.x = l as f32 + (r.pitch - 1.) * 0.5;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sparse_descenders_only_extend_a_lowercase_profile() {
        for dense_top in [false, true] {
            let mut im = RgbImage::from_pixel(144, 32, image::Rgb([245; 3]));
            for col in 0..32 {
                for j in 0..4 {
                    if (j == 0 && !dense_top && col % 4 != 0) || (j == 3 && col % 8 != 3) {
                        continue;
                    }
                    let ink = if j == 3 {
                        215
                    } else {
                        115 + ((col * 53 + j * 17) % 89) as u8
                    };
                    for y in 8 + j * 4..12 + j * 4 {
                        for x in 8 + col * 4..12 + col * 4 {
                            im.put_pixel(x, y, image::Rgb([ink; 3]));
                        }
                    }
                }
            }
            let mut r = Row {
                sizing: None,
                x: 15.5,
                y: 13.5,
                pitch: 16.,
                side: 12.,
                count: 8,
            };
            extend_faint_edge(&im, &mut r);
            assert_eq!(r.side, if dense_top { 12. } else { 16. });
            assert_eq!(r.y - (r.side - 1.) / 2., 8.);
        }
    }
    #[test]
    fn keep_eight_aligned_lines_over_128_cells() {
        let mut im = RgbImage::from_pixel(312, 188, image::Rgb([244; 3]));
        for line in 0..8 {
            let top = 8 + 22 * line;
            for i in 0..(72 - line) {
                for j in 0..(3 + line % 2) {
                    let v = 94 + ((i * 51 + j * 39 + line * 7) % 117) as u8;
                    for y in top + j * 4..top + j * 4 + 4 {
                        for x in 7 + 4 * i..11 + 4 * i {
                            im.put_pixel(x, y, image::Rgb([v; 3]));
                        }
                    }
                }
            }
        }
        let rows = detect(&im);
        assert_eq!(rows.len(), 8, "{rows:?}");
        assert!(rows.iter().map(|r| r.count).sum::<usize>() > 128);
        for (line, r) in rows.iter().enumerate() {
            assert_eq!(r.side, 12. + 4. * (line % 2) as f32);
            assert_eq!(r.y - (r.side - 1.) / 2., 8. + 22. * line as f32);
        }
    }

    #[test]
    fn split_aligned_lines_across_descenders_and_keep_underline() {
        let mut im = RgbImage::from_pixel(312, 50, image::Rgb([232; 3]));
        for i in 0..70 {
            for j in 0..10 {
                let v = match j {
                    4 if i % 8 == 0 => 180,
                    4 | 5 => 232,
                    9 => 175,
                    _ if j >= 6 && i >= 55 => 232,
                    _ => 80 + ((i * 51 + j * 39) % 117) as u8,
                };
                if j == 9 && i >= 55 {
                    continue;
                }
                for y in 6 + 4 * j..10 + 4 * j {
                    for x in 7 + 4 * i..11 + 4 * i {
                        im.put_pixel(x, y, image::Rgb([v; 3]))
                    }
                }
            }
        }
        let row = Row {
            sizing: None,
            x: 26.5,
            y: 25.5,
            pitch: 40.,
            side: 40.,
            count: 7,
        };
        let mut rows = vec![];
        split_lines(&im, row, &mut rows);
        assert_eq!(rows.len(), 2, "{rows:?}");
        assert_eq!((rows[0].y, rows[1].y), (13.5, 37.5));
        assert_eq!((rows[0].side, rows[1].side), (16., 16.));
        assert!(rows[0].pitch * rows[0].count as f32 > rows[1].pitch * rows[1].count as f32);
    }
}
