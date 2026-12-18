//! Geometry is in source-image pixels, independent of zoom and DPI.
//! Integer coordinates are pixel centres. A row stores its first glyph centre.
mod bubbles;
mod coarse;
mod explorer;

pub const MAX_CELLS: usize = 512;
use image::RgbImage;
use serde::{Deserialize, Serialize};

/// Keep the unrounded product so repeated edits and hitting a size limit
/// can be reversed. It stays with its own row on insert, sort and removal.
#[derive(Debug, Clone, Copy)]
pub struct RowSizing {
    em_span: f32,
    count_set: bool,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Row {
    #[serde(skip)]
    pub sizing: Option<RowSizing>,
    pub x: f32,
    pub y: f32,
    pub pitch: f32,
    pub side: f32,
    pub count: usize,
}
impl Row {
    pub fn font_size(&self, default: f32) -> f32 {
        self.sizing
            .map_or(default, |s| s.em_span / self.count.max(1) as f32)
            .clamp(5., 220.)
    }
    pub fn count_set(&self) -> bool {
        self.sizing.is_some_and(|s| s.count_set)
    }
    pub fn set_size(&mut self, size: f32) {
        self.sizing = Some(RowSizing {
            em_span: size.clamp(5., 220.) * self.count as f32,
            count_set: self.count_set(),
        });
    }
    pub fn with_count(self, count: usize, default: f32, linked: bool) -> Self {
        let count = count.clamp(1, 64);
        let pitch = self.pitch * self.count as f32 / count as f32;
        let em_span = if linked {
            self.sizing
                .map_or(default * self.count as f32, |s| s.em_span)
        } else {
            self.font_size(default) * count as f32
        };
        Self {
            count,
            pitch,
            x: self.x + (pitch - self.pitch) * 0.5,
            sizing: Some(RowSizing {
                em_span,
                count_set: true,
            }),
            ..self
        }
    }
    pub fn cx(self, k: usize) -> f32 {
        self.x + self.pitch * k as f32
    }
    pub fn valid(self, im: &RgbImage) -> bool {
        let w = im.width() as f32;
        let h = im.height() as f32;
        (1..=64).contains(&self.count)
            && (3.0..=w.max(3.0)).contains(&self.pitch)
            && (4.0..=h).contains(&self.side)
            && self.x >= 0.
            && self.y >= 0.
            && self.cx(self.count - 1) < w
            && self.y < h
    }
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Grid {
    pub block: u32,
    pub ox: u32,
    pub oy: u32,
    #[serde(default)]
    pub strength: f32,
}
#[derive(Debug, Clone, Serialize)]
pub struct Layout {
    /// True for one or more continuous bands rather than square tiles.
    pub strip: bool,
    pub explorer: bool,
    pub rows: Vec<Row>,
    pub grid: Grid,
    pub size: f32,
}

pub fn diff(a: [u8; 3], b: [u8; 3]) -> u8 {
    a[0].abs_diff(b[0])
        .max(a[1].abs_diff(b[1]))
        .max(a[2].abs_diff(b[2]))
}
#[derive(Clone, Copy)]
struct Tile {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    color: [u8; 3],
}

// Flat, separated square components. Grouping by pitch removes most UI icons.
fn tiles(im: &RgbImage) -> Vec<Tile> {
    let (w, h) = (im.width() as usize, im.height() as usize);
    let px = |i: usize| {
        let p = &im.as_raw()[3 * i..];
        [p[0], p[1], p[2]]
    };
    let mut seen = vec![false; w * h];
    let mut out = vec![];
    let mut todo = Vec::new();
    for seed in 0..w * h {
        if seen[seed] {
            continue;
        }
        let key = px(seed);
        seen[seed] = true;
        if seed % w + 4 >= w
            || seed / w + 4 >= h
            || diff(px(seed + 4), key) > 28
            || diff(px(seed + 4 * w), key) > 28
        {
            continue;
        }
        todo.push(seed);
        let (mut l, mut r, mut t, mut b, mut n) = (w, 0, h, 0, 0);
        while let Some(i) = todo.pop() {
            let x = i % w;
            let y = i / w;
            l = l.min(x);
            r = r.max(x);
            t = t.min(y);
            b = b.max(y);
            n += 1;
            let mut check = |j: usize| {
                if !seen[j] && diff(px(j), key) <= 36 {
                    seen[j] = true;
                    todo.push(j);
                }
            };
            if x > 0 {
                check(i - 1)
            }
            if x + 1 < w {
                check(i + 1)
            }
            if y > 0 {
                check(i - w)
            }
            if y + 1 < h {
                check(i + w)
            }
        }
        let (a, d) = ((r + 1 - l) as f32, (b + 1 - t) as f32);
        if a >= 11.
            && d >= 11.
            && a.max(d) <= 600.
            && (0.67..1.48).contains(&(a / d))
            && n as f32 > a * d * 0.45
        {
            out.push(Tile {
                x: (l + r) as f32 / 2.,
                y: (t + b) as f32 / 2.,
                w: a,
                h: d,
                color: key,
            });
        }
        if out.len() > 3000 {
            break;
        }
    }
    out.sort_by(|a, b| a.x.total_cmp(&b.x));
    out
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_unstable_by(f32::total_cmp);
    let n = v.len();
    (v[(n - 1) / 2] + v[n / 2]) * 0.5
}
fn edge(im: &RgbImage, tile: Tile, horiz: bool, dir: f32) -> f32 {
    let (a, b, span, other) = if horiz {
        (tile.x, tile.y, tile.w, tile.h)
    } else {
        (tile.y, tile.x, tile.h, tile.w)
    };
    let mut edges = vec![];
    let mut smooth = vec![];
    // Use the still-visible border strips first. Interior edges may have
    // snapped to mosaic boundaries, in particular on narrow gutters.
    for j in 0..16 {
        let off = if j % 2 == 0 { 1. } else { -1. };
        let line = (b + off * other * (0.458 - 0.041 * (j / 2) as f32)).round();
        let at = |s: i32| {
            let (x, y) = if horiz {
                (s, line as i32)
            } else {
                (line as i32, s)
            };
            im.get_pixel_checked(x as u32, y as u32)
                .map(|p| diff(p.0, tile.color) as f32)
                .unwrap_or(255.)
        };
        let mut i = (a + dir * span * 0.32).round() as i32;
        let mut prev = at(i);
        let st = dir as i32;
        if prev > 79. {
            continue;
        }
        for _ in 0..(0.42 * span) as usize + 2 {
            i += st;
            let now = at(i);
            if now >= 88. {
                let balance = (now.max(at(i + st)) * 0.5 - prev) / (now - prev).max(1.);
                let pos = i as f32 - dir + dir * balance.clamp(0., 1.);
                edges.push(pos);
                let f = now.max(at(i + st));
                if (prev > f * 0.13 && prev < f * 0.85) || (now > f * 0.13 && now < f * 0.85) {
                    smooth.push(pos)
                }
                break;
            }
            prev = now;
        }
    }
    if !smooth.is_empty() {
        return median(&mut smooth);
    }
    if edges.is_empty() {
        return a + dir * span * 0.5;
    }
    let mut med = edges.clone();
    let m = median(&mut med);
    let near: Vec<_> = edges
        .iter()
        .take(8)
        .filter(|v| (**v - m).abs() < 1.35)
        .copied()
        .collect();
    if near.len() >= 2 {
        near.iter().sum::<f32>() / near.len() as f32
    } else {
        m
    }
}

fn rows_from_tiles(im: &RgbImage) -> Vec<Row> {
    let ts = tiles(im);
    let mut best: Vec<Row> = vec![];
    let mut best_score = 0.;
    for first in &ts {
        let s = first.h;
        let peers: Vec<_> = ts
            .iter()
            .filter(|p| {
                (p.y - first.y).abs() < s * 0.21
                    && (p.h - s).abs() < s * 0.25
                    && (p.w - first.w).abs() < s * 0.32
                    && diff(p.color, first.color) < 48
            })
            .copied()
            .collect();
        if peers.len() < 3 || peers[0].x != first.x {
            continue;
        }
        for group in peers.chunk_by(|a, b| (0.8 * s..=2.35 * s).contains(&(b.x - a.x))) {
            let n = group.len();
            if !(3..=64).contains(&n) {
                continue;
            }
            let span = group[n - 1].x - group[0].x;
            let step = span / (n - 1) as f32;
            if group
                .iter()
                .enumerate()
                .any(|(i, t)| (t.x - group[0].x - step * i as f32).abs() > step * 0.20)
            {
                continue;
            }
            let mut xx = vec![];
            let mut yy = vec![];
            let mut sides = vec![];
            let mut tops = vec![];
            let mut widths = vec![];
            for t in group {
                let l = edge(im, *t, true, -1.);
                let r = edge(im, *t, true, 1.);
                let top = edge(im, *t, false, -1.);
                let bot = edge(im, *t, false, 1.);
                xx.push((l + r) / 2.);
                yy.push((top + bot) / 2.);
                tops.push(top);
                widths.push(r - l);
                sides.push(bot - top);
            }
            // The median of distant pairs tolerates partially covered tile edges.
            let mut slopes = vec![];
            for i in 0..n {
                for j in i + n / 2..n {
                    slopes.push((xx[j] - xx[i]) / (j - i) as f32);
                }
            }
            let pitch = median(&mut slopes);
            for (i, x) in xx.iter_mut().enumerate() {
                *x -= i as f32 * pitch
            }
            let mut side = median(&mut sides);
            let mw = median(&mut widths);
            let my = median(&mut yy);
            let mt = median(&mut tops);
            let mut yy0 = my;
            if (pitch / mw - 1.2).abs() < 0.06 && (pitch / side - 1.2).abs() < 0.070 {
                side = pitch / 1.2;
                if tops.iter().filter(|v| (**v - mt).abs() < 0.35).count() * 2 > n {
                    yy0 = mt + side / 2.;
                }
            }

            let row = Row {
                sizing: None,
                x: median(&mut xx),
                y: yy0,
                pitch,
                side,
                count: n,
            };
            if !row.valid(im) {
                continue;
            }
            let score = n as f32 * s.sqrt();
            if best.is_empty() || score > best_score * 1.3 {
                best = vec![row];
                best_score = score
            } else if (best[0].pitch - pitch).abs() < pitch * 0.12
                && (best[0].side - row.side).abs() < s * 0.15
                && best.iter().all(|p| (p.y - row.y).abs() > s * 0.62)
            {
                best.push(row);
                best_score = best_score.max(score)
            }
        }
    }
    best.sort_by(|a, b| a.y.total_cmp(&b.y));
    best.truncate(12);
    if best.iter().map(|r| r.count).sum::<usize>() > MAX_CELLS {
        return vec![];
    }
    if !best.is_empty() {
        let mut step = median(&mut best.iter().map(|r| r.pitch).collect::<Vec<_>>());
        let mut side = median(&mut best.iter().map(|r| r.side).collect::<Vec<_>>());
        let mid = median(
            &mut best
                .iter()
                .map(|r| r.x + (r.count - 1) as f32 * 0.5 * r.pitch)
                .collect::<Vec<_>>(),
        );
        // A regular square-tile layout often uses 5:6 cell width to pitch.
        // Only stabilise it when both edge measurements support that ratio.
        if (step / side - 1.2).abs() < 0.019 {
            step = step * 0.6 + side * 1.2 * 0.4;
            side = step / 1.2;
        }
        for r in &mut best {
            let center = r.x + (r.count - 1) as f32 * 0.5 * r.pitch;
            if (center - mid).abs() < step * 0.045 {
                r.x = mid - (r.count - 1) as f32 * 0.5 * step;
                r.pitch = step;
                r.side = side;
            }
        }
    }
    best
}
fn bucket(v: &[f32], b: usize) -> (usize, f32) {
    let mut a = vec![0.; b];
    for (i, &value) in v.iter().enumerate() {
        a[i % b] += value
    }
    let (i, &max) = a
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .unwrap();
    let gain = ((max / a.iter().sum::<f32>().max(1.) - 1. / b as f32) / (1. - 1. / b as f32))
        .clamp(0., 1.);
    (i, gain)
}
pub fn grid(im: &RgbImage, rows: &[Row], forced: u32) -> Grid {
    let w = im.width() as usize;
    let h = im.height() as usize;
    let mut xs = vec![0.; w];
    let mut ys = vec![0.; h];
    let pixel = |x: usize, y: usize| im.get_pixel(x as u32, y as u32).0;
    let mut extent = 0;
    for r in rows.iter().filter(|r| r.valid(im)) {
        let x0 = ((r.x - r.pitch * 0.5).floor() as usize).max(1);
        let x1 = ((r.cx(r.count - 1) + r.pitch * 0.5).ceil() as usize).min(w);
        let y0 = ((r.y - r.side * 0.42).floor() as usize).max(1);
        let y1 = ((r.y + r.side * 0.42).ceil() as usize).min(h);
        extent = extent.max(x1.saturating_sub(x0));
        for (y, dy) in ys.iter_mut().enumerate().take(y1).skip(y0) {
            for (x, dx) in xs.iter_mut().enumerate().take(x1).skip(x0) {
                let k = ((x as f32 - r.x) / r.pitch).round();
                if (x as f32 - r.x - k * r.pitch).abs() > 0.43 * r.pitch.min(r.side) {
                    continue;
                }
                let p = pixel(x, y);
                let val = |q| ((diff(p, q) as f32 - 3.).clamp(0., 60.)).sqrt();
                *dx += val(pixel(x - 1, y));
                *dy += val(pixel(x, y - 1));
            }
        }
    }
    let mut best = Grid {
        block: 1,
        ox: 0,
        oy: 0,
        strength: 0.,
    };
    let max = if forced > 0 {
        forced.clamp(1, 64)
    } else {
        (extent as u32 / 4).clamp(2, 48)
    };
    if max == 1 {
        return best;
    }
    for b in (if forced > 0 { max } else { 2 })..=max {
        let (ox, hx) = bucket(&xs, b as usize);
        let (oy, hy) = bucket(&ys, b as usize);
        // A divisor is also periodic. Reward the longer period only if edges agree.
        let strength = (hx * hy).sqrt() * (b as f32).powf(0.13);
        if strength > best.strength || forced > 0 {
            best = Grid {
                block: b,
                ox: ox as u32,
                oy: oy as u32,
                strength,
            }
        }
    }
    if best.strength < 0.15 && forced == 0 {
        best.block = 1;
        best.ox = 0;
        best.oy = 0
    }
    best
}
/// A tightly cropped, single line often has no gaps between letters. Count
/// horizontal contrast transitions per scanline, ignoring the frame of the
/// crop. The final cut is conditional on a periodic grid in BOTH directions.
fn band(im: &RgbImage) -> Option<Layout> {
    let (w, h) = im.dimensions();
    if w < 30 || !(8..=480).contains(&h) || w * 10 < h * 17 {
        return None;
    }
    let inset = (w / 21).min(h / 3).max(1);
    let pixel = |x, y| im.get_pixel(x, y).0;
    let transitions: Vec<usize> = (0..h)
        .map(|y| {
            (inset..w - inset)
                .filter(|&x| diff(pixel(x, y), pixel(x - 1, y)) >= 13)
                .count()
        })
        .collect();
    let max = *transitions.iter().max()?;
    if max < 5 {
        return None;
    }
    let mut run = 0;
    let mut best = (0, 0);
    for (y, &v) in transitions.iter().enumerate() {
        if v >= 3 && v * 5 >= max {
            run += 1
        } else {
            run = 0
        }
        if run > best.1 {
            best = (y + 1 - run, run)
        }
    }
    let (top, height) = (best.0 as u32, best.1 as u32);
    if height < 6 || height * 4 < h || height * 2 > w {
        return None;
    }
    let ends: Vec<u32> = (inset..w - inset)
        .filter(|&x| (top..top + height).any(|y| diff(pixel(x, y), pixel(x - 1, y)) >= 12))
        .collect();
    let (l, r) = (*ends.first()?, *ends.last()?);
    let span = (r - l) as f32;
    let side = height as f32;
    if span < side * 1.8 || span < w as f32 * 0.40 {
        return None;
    }
    let n = (span / side).round().clamp(2., 64.) as usize;
    let pitch = span / n as f32;
    let mut row = Row {
        sizing: None,
        x: l as f32 + (pitch - 1.) / 2.,
        y: top as f32 + (side - 1.) / 2.,
        pitch,
        side,
        count: n,
    };
    if !row.valid(im) {
        return None;
    }
    let g = grid(im, &[row], 0);
    if g.block < 2 || g.strength < 0.34 || g.block * 2 > height {
        return None;
    }
    // Recover aligned edge blocks outside the conservative central inset.
    // Thin window borders and a partial next character are usually off phase.
    let edge = (g.block / 2 + 1).max(2);
    let aligned: Vec<_> = (edge..w - edge)
        .filter(|&x| {
            if x % g.block != g.ox {
                return false;
            }
            let contrast = (top..top + height)
                .filter(|&y| diff(pixel(x, y), pixel(x - 1, y)) >= 12)
                .count();
            if contrast < g.block as usize {
                return false;
            }
            // On the outer edge, reject thin vertical frame strokes where a
            // putative mosaic block is not actually flat across its width.
            if x < inset || x >= w - inset {
                let flat = (top..top + height)
                    .filter(|&y| {
                        let a = x.saturating_sub(g.block);
                        let b = (x + g.block - 1).min(w - 1);
                        diff(pixel(a, y), pixel(x - 1, y)) < 9 && diff(pixel(x, y), pixel(b, y)) < 9
                    })
                    .count();
                if flat * 2 < height as usize {
                    return false;
                }
            }
            true
        })
        .collect();
    let l = aligned.first().copied().map_or(l, |x| x.min(l));
    let r = aligned.last().copied().map_or(r, |x| x.max(r));
    let span = (r - l) as f32;
    let n = (span / side).round().clamp(2., 64.) as usize;
    // Prefer a near-integer em pitch when the band has very few vertical samples.
    let choose = (n.saturating_sub(1).max(2)..=(n + 1).min(64)).min_by(|a, b| {
        let cost = |k: usize| {
            let p = span / k as f32;
            (p - side).abs() / side + 0.17 * (p - p.round()).abs()
        };
        cost(*a).total_cmp(&cost(*b))
    })?;
    row.count = choose;
    row.pitch = span / choose as f32;
    row.x = l as f32 + (row.pitch - 1.) / 2.;
    if !row.valid(im) {
        return None;
    }
    Some(Layout {
        strip: true,
        explorer: false,
        rows: vec![row],
        grid: g,
        size: row.pitch.clamp(5., 220.),
    })
}

pub fn detect(im: &RgbImage) -> Layout {
    if let Some(layout) = explorer::detect(im) {
        return layout;
    }
    let rows = rows_from_tiles(im);
    if rows.is_empty() {
        let lines = bubbles::detect(im);
        let old = band(im);
        if lines.len() == 1
            && let Some(ref l) = old
        {
            let a = lines[0];
            let b = l.rows[0];
            if (a.y - b.y).abs() < 2.
                && (a.side - b.side).abs() < 2.
                && (a.pitch * a.count as f32 - b.pitch * b.count as f32).abs()
                    < l.grid.block as f32 * 1.5
            {
                return l.clone();
            }
        }
        if let Some(&first) = lines.first() {
            return Layout {
                strip: true,
                explorer: false,
                grid: grid(im, &[first], 0),
                size: first.pitch.clamp(5., 220.),
                rows: lines,
            };
        }
        if let Some(l) = old {
            return l;
        }
        let found = coarse::detect(im);
        if let Some(&first) = found.first() {
            return Layout {
                strip: true,
                explorer: false,
                grid: grid(im, &[first], 0),
                size: first.pitch,
                rows: found,
            };
        }
    }
    let grid = grid(im, &rows, 0);
    let size = rows
        .first()
        .map_or(24., |r| (r.side * 0.607 * 10.).round() / 10.);
    Layout {
        strip: false,
        explorer: false,
        rows,
        grid,
        size: size.clamp(5., 220.),
    }
}
