//! Fallback for large blocks embedded in otherwise sharp UI text.
//! Vote for repeated flat steps, then group their x support in a sliding
//! vertical window. Adjacent lines can have entirely different x extents.
use super::*;

pub(super) fn detect(im: &RgbImage) -> Vec<Row> {
    let (w, h) = im.dimensions();
    if w < 48 || h < 12 || w as u64 * h as u64 > 4_000_000 {
        return vec![];
    }
    let mut edges = vec![Vec::new(); h as usize];
    let mut votes = [0_u32; 13];
    for y in 0..h {
        let p = |x| im.get_pixel(x, y).0;
        let mut prev = None;
        for x in 3..w - 2 {
            if diff(p(x - 1), p(x)) < 10
                || diff(p(x - 2), p(x - 3)) > 6
                || diff(p(x + 1), p(x + 2)) > 6
            {
                continue;
            }
            if let Some(a) = prev {
                let d = (x - a) as usize;
                if (6..=12).contains(&d) {
                    votes[d] += 1;
                    edges[y as usize].push((a as usize, d));
                }
            }
            prev = Some(x);
        }
    }
    let b = (6..=12).max_by_key(|&k| votes[k]).unwrap();
    if votes[b] < 4 * b as u32 || votes[b] * 2 < votes.iter().sum::<u32>() || h < (b * 2) as u32 {
        return vec![];
    }
    let mut candidates = vec![];
    let mut support = vec![0i32; w as usize];
    let depth = (b * 3).min(h as usize);
    let mut centers = Vec::new();
    for (y, line) in edges.iter().enumerate() {
        for &(x, d) in line {
            if d == b {
                support[x] += 1
            }
        }
        if y >= depth {
            for &(x, d) in &edges[y - depth] {
                if d == b {
                    support[x] -= 1
                }
            }
        }
        if y + 1 < depth {
            continue;
        }
        centers.clear();
        for (x, &s) in support.iter().enumerate() {
            if s > (b / 2) as i32
                && edges[y + 1 - depth + depth / 3..=y - depth / 3]
                    .iter()
                    .any(|line| line.contains(&(x, b)))
            {
                centers.push(x)
            }
        }
        let mut first = 0;
        for i in 0..centers.len() {
            if i + 1 < centers.len() && centers[i + 1] - centers[i] <= b * 5 {
                continue;
            }
            let xs = &centers[first..=i];
            first = i + 1;
            if xs.len() < 5 {
                continue;
            }
            let score = xs.iter().map(|&x| support[x]).sum::<i32>();
            if score < (b * 5) as i32 {
                continue;
            }
            let left = xs[0];
            let right = (centers[i] + b).min(w as usize);
            let count = ((right - left) as f32 / (depth as f32 * 0.8))
                .round()
                .clamp(2., 64.) as usize;
            let pitch = (right - left) as f32 / count as f32;
            let mut row = Row {
                sizing: None,
                x: left as f32 + (pitch - 1.) * 0.5,
                y: y as f32 - (depth - 1) as f32 * 0.5,
                pitch,
                side: depth as f32,
                count,
            };
            let g = grid(im, &[row], b as u32);
            if g.strength < 0.3 {
                continue;
            }
            let top = (y + 1 - depth) as i32;
            let phase = (g.oy as i32 - top + b as i32 / 2).rem_euclid(b as i32) - b as i32 / 2;
            row.y += (top + phase).clamp(0, h as i32 - depth as i32) as f32 - top as f32;
            if row.valid(im) {
                let check = grid(im, &[row], b as u32);
                if check.strength >= 0.35 {
                    candidates.push(((score as f32 * check.strength.sqrt()) as i32, row))
                }
            }
        }
    }
    candidates.sort_by_key(|v| std::cmp::Reverse(v.0));
    let mut out = Vec::<Row>::new();
    for (_, r) in candidates {
        if !out.iter().any(|s| {
            (s.y - r.y).abs() < r.side * 0.72 && s.x < r.cx(r.count - 1) && r.x < s.cx(s.count - 1)
        }) {
            out.push(r);
            if out.len() == 12 {
                break;
            }
        }
    }
    for r in &mut out {
        // Only one edge of a partial block may be visible. Check for
        // additional flat ink at the final (vertically aligned) bounds.
        let top = (r.y - (r.side - 1.) * 0.5).round() as u32;
        let extends = |start: usize, outside: usize| {
            (top..top + depth as u32)
                .filter(|&y| {
                    let pixel = |x: usize| im.get_pixel(x as u32, y).0;
                    let mid = pixel(start + b / 2);
                    diff(pixel(start + 2), mid) < 8
                        && diff(mid, pixel(start + b - 4)) < 8
                        && diff(mid, pixel(outside)) >= 14
                })
                .count()
                >= b / 2
        };
        let mut l = (r.x - (r.pitch - 1.) * 0.5).round() as usize;
        let mut end = l + (r.pitch * r.count as f32).round() as usize;
        for _ in 0..2 {
            if l >= b + 2 && extends(l - b, l - b - 2) {
                l -= b
            } else {
                break;
            }
        }
        if end + b + 1 < w as usize && extends(end, end + b + 1) {
            end += b
        }
        r.pitch = (end - l) as f32 / r.count as f32;
        r.x = l as f32 + (r.pitch - 1.) * 0.5;
    }
    out.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_adjacent_large_block_lines() {
        let mut im = RgbImage::from_pixel(360, 64, image::Rgb([30, 110, 220]));
        for (x0, y0, n) in [(115, 8, 26), (7, 32, 16)] {
            for i in 0..n {
                for j in 0..3 {
                    let val = 45 + ((57 * i + 41 * j) % 145) as u8;
                    for x in x0 + 8 * i..x0 + 8 * i + 8 {
                        for y in y0 + 8 * j..y0 + 8 * j + 8 {
                            im.put_pixel(x, y, image::Rgb([val, 115, 222]));
                        }
                    }
                }
            }
        }
        let rows = detect(&im);
        assert_eq!(rows.len(), 2, "{rows:?}");
        for (r, (left, y)) in rows.iter().zip([(115., 19.5), (7., 43.5)]) {
            assert!((r.x - (r.pitch - 1.) / 2. - left).abs() <= 8., "{r:?}");
            assert!((r.y - y).abs() <= 4., "{r:?}");
            assert_eq!(grid(&im, &[*r], 0).block, 8);
        }
    }
}
