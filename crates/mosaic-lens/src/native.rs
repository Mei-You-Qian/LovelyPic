//! Extra Windows small-type matcher for tightly cropped, averaged mosaics.
//! The device context is memory-only: it renders dictionary glyphs, never the screen.
mod latin;
use crate::{
    app::Typeface,
    layout::Row,
    search::Fit,
    solver::{Candidate, Cell, Mode, Options, Report},
};
use image::RgbImage;
pub(crate) use latin::{Calibrated, FileFaces, latin_line, proportional};
use rayon::prelude::*;
use std::{
    ptr::null_mut,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Graphics::Gdi::*;

struct Bank {
    chars: Vec<char>,
    advances: Vec<i32>,
    data: Vec<u32>,
    rb: Vec<[u32; 2]>,
    stride: usize,
    em: i32,
    height: i32,
}
const PAD: i32 = 8;
const GAIN: [f32; 8] = [0.68, 0.78, 0.84, 0.9, 0.96, 1., 1.12, 1.23];

fn render(chars: &[char], em: i32, weight: i32, quality: u32) -> Option<Bank> {
    render_face(chars, em, weight, quality, "Microsoft YaHei")
}
fn render_face(chars: &[char], em: i32, weight: i32, quality: u32, family: &str) -> Option<Bank> {
    render_bank(chars, em, weight, quality, family, false)
}
fn render_bank(
    chars: &[char],
    em: i32,
    weight: i32,
    quality: u32,
    family: &str,
    color: bool,
) -> Option<Bank> {
    let units: Vec<u16> = chars
        .iter()
        .filter_map(|&c| u16::try_from(c as u32).ok())
        .collect();
    if units.is_empty() || units.len() > 8192 {
        return None;
    }
    let name: Vec<_> = format!("{family}\0").encode_utf16().collect();
    let stride = (em + 22) as usize;
    let side = stride - 1;
    let cols = 96;
    let rows = units.len().div_ceil(cols);
    let width = cols * side;
    let height = rows * side;
    // SAFETY: all GDI handles are created here and restored before deletion.
    // A top-down 32-bit DIB has exactly width * height * 4 bytes. GdiFlush
    // completes pending writes before any pixel data is read.
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return None;
        }
        let font = CreateFontW(
            -em,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            if family == "Microsoft YaHei" { 134 } else { 1 },
            0,
            0,
            quality,
            0,
            name.as_ptr(),
        );
        if font.is_null() {
            DeleteDC(dc);
            return None;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width as i32;
        info.bmiHeader.biHeight = -(height as i32);
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut pixels = null_mut();
        let bm = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        if bm.is_null() || pixels.is_null() {
            if !bm.is_null() {
                DeleteObject(bm);
            }
            DeleteObject(font);
            DeleteDC(dc);
            return None;
        }
        let old_font = SelectObject(dc, font);
        let old_bmp = SelectObject(dc, bm);
        let mut tm: TEXTMETRICW = std::mem::zeroed();
        let mut glyphs = vec![0u16; units.len()];
        let mut ok = GetTextMetricsW(dc, &mut tm) != 0
            && GetGlyphIndicesW(
                dc,
                units.as_ptr(),
                units.len() as i32,
                glyphs.as_mut_ptr(),
                GGI_MARK_NONEXISTING_GLYPHS,
            ) != u32::MAX;
        std::ptr::write_bytes(pixels.cast::<u8>(), 255, width * height * 4);
        SetBkMode(dc, TRANSPARENT as i32);
        let advance = vec![side as i32; cols];
        for (row, chunk) in units.chunks(cols).enumerate() {
            ok &= ExtTextOutW(
                dc,
                PAD,
                (row * side) as i32 + PAD,
                0,
                std::ptr::null(),
                chunk.as_ptr(),
                chunk.len() as u32,
                advance.as_ptr(),
            ) != 0;
        }
        ok &= GdiFlush() != 0;
        let raw = std::slice::from_raw_parts(pixels.cast::<u8>(), width * height * 4);
        let mut data = Vec::with_capacity(units.len() * stride * stride);
        let mut rb = if color {
            Vec::with_capacity(units.len() * stride * stride)
        } else {
            Vec::new()
        };
        let mut valid = Vec::new();
        let mut advances = Vec::new();
        if ok {
            for (i, &unit) in units.iter().enumerate() {
                if glyphs[i] == u16::MAX || glyphs[i] == 0 {
                    continue;
                }
                let start = data.len();
                data.resize(start + stride * stride, 0u32);
                if color {
                    rb.resize(data.len(), [0u32; 2]);
                }
                let x = i % cols * side;
                let y = i / cols * side;
                for r in 0..side {
                    let mut sum = 0;
                    let (mut red, mut blue) = (0u32, 0u32);
                    let src = 4 * ((y + r) * width + x);
                    for j in 0..side {
                        sum += 255 - raw[src + 4 * j + 1] as u32;
                        let t = start + r * stride + j + 1;
                        data[t + stride] = data[t] + sum;
                        if color {
                            red += 255 - raw[src + 4 * j + 2] as u32;
                            blue += 255 - raw[src + 4 * j] as u32;
                            rb[t + stride] = [rb[t][0] + red, rb[t][1] + blue];
                        }
                    }
                }
                if data.last() == Some(&0) && unit != b' ' as u16 {
                    data.truncate(start);
                    rb.truncate(start);
                    continue;
                }
                let mut extent = std::mem::zeroed::<windows_sys::Win32::Foundation::SIZE>();
                let advance = if unit < 128 && GetTextExtentPoint32W(dc, &unit, 1, &mut extent) != 0
                {
                    extent.cx.clamp(1, em + 4)
                } else {
                    em
                };
                advances.push(advance);
                valid.push(char::from_u32(unit as u32).unwrap());
            }
        }
        SelectObject(dc, old_bmp);
        SelectObject(dc, old_font);
        DeleteObject(bm);
        DeleteObject(font);
        DeleteDC(dc);
        if valid.is_empty() {
            None
        } else {
            Some(Bank {
                chars: valid,
                advances,
                data,
                rb,
                stride,
                em,
                height: tm.tmHeight,
            })
        }
    }
}

struct Point {
    idx: usize,
    ink: f32,
}
struct Probe {
    points: Vec<Point>,
    den: f32,
    blank: bool,
}
struct Band {
    left: i32,
    top: i32,
    step: i32,
    samples: Vec<(i32, i32, f32)>,
    bg: [u8; 3],
    fg: [u8; 3],
}
fn luminance(p: [u8; 3]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}
fn band(im: &RgbImage, o: &Options) -> Option<Band> {
    let r = o.rows[0];
    let top = (r.y - (r.side - 1.) / 2.).round() as i32;
    let left = (r.x - (r.pitch - 1.) / 2.).round() as i32;
    let mut margin = Vec::new();
    for x in left..left + (r.count as f32 * r.pitch).round() as i32 {
        for y in [top - 2, top + r.side as i32 + 1] {
            if let Some(p) = im.get_pixel_checked(x as u32, y as u32) {
                margin.push(p.0)
            }
        }
    }
    if margin.is_empty() {
        return None;
    }
    margin.sort_unstable_by_key(|&p| luminance(p) as i32);
    let bg = if o.tone == "manual" {
        o.bg
    } else {
        margin[margin.len() / 2]
    };
    let base = luminance(bg);
    let b = o.grid.block as i32;
    let mut samples = vec![];
    let (mut hi, mut lo) = (0f32, 0f32);
    for y in (o.grid.oy as i32 + b / 2..im.height() as i32).step_by(b as usize) {
        if y < top || y >= top + r.side as i32 {
            continue;
        }
        for x in (o.grid.ox as i32 + b / 2..im.width() as i32).step_by(b as usize) {
            if x < left || x >= left + (r.pitch * r.count as f32).round() as i32 {
                continue;
            }
            let delta = luminance(im.get_pixel(x as u32, y as u32).0) - base;
            hi = hi.max(delta);
            lo = lo.max(-delta);
            samples.push((x, y, delta));
        }
    }
    let fg = match o.tone.as_str() {
        "manual" => o.fg,
        "light" => [255; 3],
        "dark" => [0; 3],
        _ if hi > lo => [255; 3],
        _ => [0; 3],
    };
    let range = luminance(fg) - base;
    if range.abs() < 25. || samples.is_empty() {
        return None;
    }
    for (_, _, v) in &mut samples {
        *v = (*v / range).clamp(0., 1.)
    }
    Some(Band {
        left,
        top,
        step: b,
        samples,
        bg,
        fg,
    })
}
impl Bank {
    fn probe(&self, band: &Band, x0: i32, dy: i32) -> Probe {
        let mut den = 0.;
        let mut points = vec![];
        for &(x, y, ink) in &band.samples {
            if x < x0 || x >= x0 + self.em {
                continue;
            }
            let l = x - x0 + PAD - band.step / 2;
            let t = y - band.top - dy + PAD - band.step / 2;
            if l < 0 || t < 0 || (l.max(t) + band.step) as usize >= self.stride {
                continue;
            }
            points.push(Point {
                idx: t as usize * self.stride + l as usize,
                ink,
            });
            den += ink * ink;
        }
        Probe {
            points,
            den,
            blank: den < 0.004,
        }
    }
    // The relative stencil is identical at offsets one grid period apart.
    // During alignment we only need the best score at a single gain. Keep
    // each glyph's sums hot while evaluating all positions with that stencil.
    fn position_costs(
        &self,
        band: &Band,
        probes: &[Probe],
        gain: f32,
        stop: &AtomicBool,
    ) -> Vec<f32> {
        let mut groups = std::collections::BTreeMap::<Vec<usize>, Vec<usize>>::new();
        for (i, p) in probes.iter().enumerate() {
            if p.blank || p.points.len() < 6 {
                continue;
            }
            groups
                .entry(p.points.iter().map(|q| q.idx).collect())
                .or_default()
                .push(i)
        }
        let b = band.step as usize;
        let d = b * self.stride;
        let inv = gain / (255 * b * b) as f32;
        let chunk = self.stride * self.stride;
        let empty = || vec![f32::INFINITY; probes.len()];
        self.data
            .par_chunks(128 * chunk)
            .map(|block| {
                let mut result = empty();
                if stop.load(Ordering::Relaxed) {
                    return result;
                }
                for (stencil, ids) in &groups {
                    let mut patch = vec![0.; stencil.len()];
                    for glyph in block.chunks_exact(chunk) {
                        for (v, &k) in patch.iter_mut().zip(stencil) {
                            let sum = glyph[k + d + b] + glyph[k] - glyph[k + b] - glyph[k + d];
                            *v = sum as f32 * inv
                        }
                        for &id in ids {
                            let mut score = 0.;
                            for (val, pt) in patch.iter().zip(&probes[id].points) {
                                score += (val - pt.ink).powi(2)
                            }
                            result[id] = result[id].min(score);
                        }
                    }
                    for &id in ids {
                        result[id] /= stencil.len() as f32
                    }
                }
                result
            })
            .reduce(empty, |mut a, b| {
                for (x, y) in a.iter_mut().zip(b) {
                    *x = x.min(y)
                }
                a
            })
    }
    fn compare(
        &self,
        band: &Band,
        p: &Probe,
        all: bool,
    ) -> ([f32; GAIN.len()], Vec<[f32; GAIN.len()]>) {
        let mut best = [f32::INFINITY; GAIN.len()];
        let mut scores = Vec::new();
        let b = band.step as usize;
        let d = b * self.stride;
        let inv = 1. / (255 * b * b) as f32;
        let norm = 1. / p.points.len().max(1) as f32;
        for glyph in self.data.chunks_exact(self.stride * self.stride) {
            let (mut aa, mut ab) = (0., 0.);
            for pt in &p.points {
                let k = pt.idx;
                let sum = glyph[k + d + b] + glyph[k] - glyph[k + b] - glyph[k + d];
                let ink = sum as f32 * inv;
                aa += ink * ink;
                ab += ink * pt.ink;
            }
            let errors = GAIN.map(|a| ((p.den + a * (a * aa - 2. * ab)) * norm).max(0.));
            for (dst, v) in best.iter_mut().zip(errors) {
                *dst = dst.min(v)
            }
            if all {
                scores.push(errors)
            }
        }
        (best, scores)
    }
}

#[derive(Clone, Copy, Debug)]
struct Pose {
    y: i32,
    g: usize,
    score: f32,
}

// Tightly cropped Chinese lines typically begin on full-width advances. Use
// that prefix to shortlist the rasterizer before fitting variable whitespace.
fn shortlist(bank: &Bank, band: &Band, base: &Options, stop: &AtomicBool) -> Option<(Pose, usize)> {
    let width = (base.rows[0].pitch * base.rows[0].count as f32).round() as i32;
    let n = (width as f32 / bank.em as f32).round() as usize;
    if !(2..=66).contains(&n) {
        return None;
    }
    let center = ((base.rows[0].side - bank.height as f32) / 2.).round() as i32;
    let poses: Vec<_> = (-2..=3)
        .flat_map(|dx| (-2..=2).map(move |dy| (band.left + dx, center + dy)))
        .collect();
    let best = poses
        .par_iter()
        .filter_map(|&(x, y)| {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let mut losses = [0f32; GAIN.len()];
            let take = n.min(4);
            for i in 0..take {
                let q = bank.probe(band, x + bank.em * i as i32, y);
                if q.blank || q.points.len() < 6 {
                    return None;
                }
                let local = bank.compare(band, &q, false).0;
                for (dst, v) in losses.iter_mut().zip(local) {
                    *dst += v
                }
            }
            let (g, v) = losses
                .iter()
                .enumerate()
                .min_by(|a, b| a.1.total_cmp(b.1))?;
            let score = (v / take as f32).sqrt() + 0.001 * (x - band.left).abs() as f32;
            Some(Pose { y, g, score })
        })
        .min_by(|a, b| a.score.total_cmp(&b.score))?;
    Some((best, poses.len() * GAIN.len()))
}

// Minimize the total cost of character cells and the ink left in the gaps.
// A full-width advance is free. Kerning and spaces cost extra, so an evenly
// spaced run stays aligned unless the observations support a break.
fn align(bank: &Bank, band: &Band, width: i32, pose: Pose, stop: &AtomicBool) -> Option<Vec<i32>> {
    let em = bank.em;
    let edge = band.step.min(em / 3);
    let start = band.left - edge;
    let end = band.left + width;
    let last = end - em + edge;
    if last <= start || last - start > 1800 {
        return None;
    }
    let probes: Vec<_> = (start..=last)
        .map(|x| bank.probe(band, x, pose.y))
        .collect();
    let costs = bank.position_costs(band, &probes, GAIN[pose.g], stop);
    let mut prefix = vec![0.; (end - start + 1) as usize];
    for &(x, _, ink) in &band.samples {
        if x >= start && x < end {
            prefix[(x - start + 1) as usize] += ink * ink
        }
    }
    for i in 1..prefix.len() {
        prefix[i] += prefix[i - 1]
    }
    let energy = |x: i32| prefix[(x - start).clamp(0, end - start) as usize];
    let missed = |a: i32, b: i32| 0.12 * (energy(b) - energy(a)).max(0.);
    let mut dp = vec![(f32::INFINITY, None); costs.len()];
    let mut best = (f32::INFINITY, 0usize);
    for (i, &cost) in costs.iter().enumerate() {
        if !cost.is_finite() {
            continue;
        }
        let x = start + i as i32;
        if x <= band.left + edge {
            dp[i] = (
                cost + 0.0005 * (x - band.left).abs() as f32 + missed(band.left, x),
                None,
            )
        }
        for gap in -1..=em * 3 / 4 {
            let Some(j) = i.checked_sub((em + gap) as usize) else {
                continue;
            };
            let penalty = match gap {
                0 => 0.,
                -1 => 0.0045,
                _ => 0.0035 + 0.0005 * gap as f32 + missed(x - gap, x),
            };
            let trial = dp[j].0 + cost + penalty;
            if trial < dp[i].0 {
                dp[i] = (trial, Some(j))
            }
        }
        let delta = end - (x + em);
        if delta <= edge + 1 {
            let v = dp[i].0 + 0.0005 * delta.abs() as f32 + missed(x + em, end);
            if v < best.0 {
                best = (v, i)
            }
        }
    }
    if !best.0.is_finite() {
        return None;
    }
    let mut starts = vec![];
    let mut tail = Some(best.1);
    while let Some(i) = tail {
        starts.push(start + i as i32);
        tail = dp[i].1
    }
    if !(2..=64).contains(&starts.len()) {
        return None;
    }
    starts.reverse();
    Some(starts)
}
// A single mosaic square can straddle two glyphs. In each pass, predict
// the whole line then subtract the other glyphs before ranking this one.
// This lets both characters use the same boundary samples without counting
// their neighbour's ink as part of their own shape.
fn refine(
    bank: &Bank,
    band: &Band,
    starts: &[i32],
    pose: Pose,
    stop: &AtomicBool,
) -> Option<(Vec<Cell>, f32)> {
    let n = starts.len();
    let step = band.step;
    let stride = bank.stride;
    let square = step as usize;
    let gain0 = GAIN[pose.g];
    let mut best = Vec::with_capacity(n);
    let mut stencils = Vec::with_capacity(n);
    let mut order = Vec::with_capacity(n);
    for &x0 in starts {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let q = bank.probe(band, x0, pose.y);
        let scores = bank.compare(band, &q, true).1;
        let (index, score) = scores
            .iter()
            .enumerate()
            .min_by(|a, b| a.1[pose.g].total_cmp(&b.1[pose.g]))?;
        order.push((best.len(), score[pose.g]));
        best.push(index);
        let mut shape = vec![];
        for (k, &(x, y, _)) in band.samples.iter().enumerate() {
            let dx = x - step / 2 - x0;
            if dx >= bank.em || dx + step <= 0 {
                continue;
            }
            let l = dx + PAD;
            let t = y - band.top - pose.y + PAD - step / 2;
            if l < 0 || t < 0 || (l.max(t) + step) as usize >= stride {
                continue;
            }
            shape.push((k, t as usize * stride + l as usize));
        }
        if shape.is_empty() {
            return None;
        }
        stencils.push(shape)
    }
    let pixel = |glyph: usize, offset: usize| {
        let k = glyph * stride * stride + offset;
        let d = stride * square;
        let a = &bank.data;
        (a[k + d + square] + a[k] - a[k + d] - a[k + square]) as f32
            / (255 * square * square) as f32
    };
    // Revisit the least reliable cells first. Their neighbours already
    // have the cleanest readings and make better initial boundary estimates.
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut cells = Vec::with_capacity(n);
    let mut gain = gain0;
    for _ in 0..3 {
        let mut total = vec![0.; band.samples.len()];
        for (i, shape) in stencils.iter().enumerate() {
            for &(k, p) in shape {
                total[k] += pixel(best[i], p)
            }
        }
        let (mut dot, mut power) = (0., 0.);
        for (&pred, &(_, _, ink)) in total.iter().zip(&band.samples) {
            dot += pred * ink;
            power += pred * pred;
        }
        if power > 0.01 {
            gain = (dot / power).clamp(gain0 - 0.085, gain0 + 0.085)
        }
        cells.clear();
        let mut changed = false;
        for &(i, _) in &order {
            let shape = &stencils[i];
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let mut points = Vec::with_capacity(shape.len());
            for &(k, p) in shape {
                let ink = band.samples[k].2 - gain * (total[k] - pixel(best[i], p));
                points.push(Point { idx: p, ink });
            }
            let mut scores: Vec<_> = (0..bank.chars.len())
                .map(|glyph| {
                    let mut sq = 0.;
                    for point in &points {
                        let d = point.ink - gain * pixel(glyph, point.idx);
                        sq += d * d;
                    }
                    (glyph, sq)
                })
                .collect();
            let cmp = |a: &(usize, f32), b: &(usize, f32)| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0));
            if scores.len() > 10 {
                scores.select_nth_unstable_by(10, cmp);
                scores.truncate(10)
            }
            scores.sort_unstable_by(cmp);
            let win = scores[0].0;
            if win != best[i] {
                changed = true;
                for &(k, p) in shape {
                    total[k] += pixel(win, p) - pixel(best[i], p)
                }
                best[i] = win
            }
            let top: Vec<_> = scores
                .iter()
                .map(|&(idx, sq)| Candidate {
                    ch: bank.chars[idx],
                    error: (sq / shape.len() as f32).sqrt(),
                })
                .collect();
            let weak = top.len() < 2 || top[0].error > 0.075 || top[1].error - top[0].error < 0.015;
            cells.push((
                i,
                Cell {
                    blank: false,
                    weak,
                    top,
                    samples: shape.len(),
                },
            ));
        }
        if !changed {
            break;
        }
    }
    cells.sort_by_key(|a| a.0);
    Some((cells.into_iter().map(|a| a.1).collect(), gain))
}
fn fit_bank(
    bank: &Bank,
    band: &Band,
    base: &Options,
    face: usize,
    pose: Pose,
    stop: &AtomicBool,
) -> Option<Fit> {
    let width = (base.rows[0].pitch * base.rows[0].count as f32).round() as i32;
    let starts = align(bank, band, width, pose, stop)?;
    let n = starts.len();
    let center = ((base.rows[0].side - bank.height as f32) / 2.).round() as i32;
    let (cells, gain) = refine(bank, band, &starts, pose, stop)?;
    let sq = cells.iter().map(|c| c.top[0].error.powi(2)).sum::<f32>();
    let mut opts = base.clone();
    let centers: Vec<_> = starts
        .iter()
        .map(|&x| x as f32 + (bank.em - 1) as f32 / 2.)
        .collect();
    let pitch = (centers[n - 1] - centers[0]) / (n - 1) as f32;
    opts.rows[0] = Row {
        x: centers[0],
        count: n,
        pitch,
        ..base.rows[0]
    };
    opts.size = bank.em as f32;
    opts.mode = Mode::Average;
    opts.dx = 0.;
    opts.dy = (pose.y - center) as f32;
    let fg = std::array::from_fn(|i| {
        (band.bg[i] as f32 + gain * (band.fg[i] as f32 - band.bg[i] as f32)).clamp(0., 255.) as u8
    });
    let loss = (sq / n as f32).sqrt();
    let report = Report {
        cells,
        tested: bank.chars.len(),
        skipped: 0,
        ms: 0,
        colors: vec![[band.bg, fg]],
        chroma: false,
        native_centers: centers,
        native_widths: vec![],
    };
    Some(Fit {
        face,
        opts,
        report,
        loss,
    })
}
// A per-screenshot cache. Never retain image pixels or guesses between
// runs. Grid, background, baseline, weight of ink and spacing are re-fitted.
pub(crate) struct RepeatedFace {
    bank: Bank,
    face: usize,
    skipped: usize,
}
impl RepeatedFace {
    pub(crate) fn new(fit: &Fit, fonts: &[(usize, Typeface)], chars: &[char]) -> Option<Self> {
        if fit.report.native_centers.is_empty() || !fit.report.native_widths.is_empty() {
            return None;
        }
        let file = &fonts.iter().find(|(id, _)| *id == fit.face)?.1;
        let weight = match file.name.as_str() {
            "微软雅黑" => 400,
            "微软雅黑 粗体" => 700,
            _ => return None,
        };
        let bank = render(chars, fit.opts.size as i32, weight, 5)?;
        Some(Self {
            face: fit.face,
            skipped: chars.len() - bank.chars.len(),
            bank,
        })
    }
    pub(crate) fn try_row(
        &self,
        im: &RgbImage,
        opts: &Options,
        stop: &AtomicBool,
    ) -> Option<(Fit, usize)> {
        let r = opts.rows[0];
        if !(2..=5).contains(&opts.grid.block)
            || opts.grid.strength < 0.85
            || !(9.0..=25.).contains(&r.side)
            || !(-3..=2).contains(&(self.bank.em - r.side.round() as i32))
        {
            return None;
        }
        let samples = band(im, opts)?;
        let (pose, trials) = shortlist(&self.bank, &samples, opts, stop)?;
        if pose.score > 0.068 {
            return None;
        }
        let mut fit = fit_bank(&self.bank, &samples, opts, self.face, pose, stop)?;
        if !fit.opts.rows[0].valid(im) || !reliable(&fit) {
            return None;
        }
        fit.report.skipped = self.skipped;
        Some((fit, trials))
    }
}
pub(crate) fn reliable(fit: &Fit) -> bool {
    if !fit.report.native_widths.is_empty() || fit.opts.grid.strength < 0.85 {
        return false;
    }
    match fit.opts.alphabet.as_str() {
        "all" | "mixed" | "zh_en" => false,
        "auto" => {
            fit.loss < 0.037
                && fit.report.cells.iter().all(|c| {
                    c.top
                        .first()
                        .is_some_and(|t| !t.ch.is_ascii_alphabetic() && t.error < 0.056)
                })
        }
        _ => fit.loss < 0.05,
    }
}
pub fn extra(
    im: &RgbImage,
    base: &Options,
    fonts: &[(usize, Typeface)],
    chars: &[char],
    stop: &AtomicBool,
    progress: &std::sync::atomic::AtomicUsize,
) -> (Vec<Fit>, usize) {
    let mut result = vec![];
    let mut tested = 0;
    let line = base.rows[0];
    if !(9.0..=25.).contains(&line.side)
        || !(2..=5).contains(&base.grid.block)
        || chars.iter().all(|c| c.is_ascii())
    {
        return (result, 0);
    }
    let Some(band) = band(im, base) else {
        return (result, 0);
    };
    let mut choices = vec![];
    for dy in -3..=2 {
        progress.store(1 + (dy + 3) as usize * 3, Ordering::Relaxed);
        let em = line.side.round() as i32 + dy;
        if !(9..=26).contains(&em) {
            continue;
        }
        for (name, weight) in [("微软雅黑", 400), ("微软雅黑 粗体", 700)] {
            let Some((face, _)) = fonts.iter().find(|(_, f)| f.name == name) else {
                continue;
            };
            if stop.load(Ordering::Relaxed) {
                return (result, tested);
            }
            let Some(bank) = render(chars, em, weight, 5) else {
                continue;
            };
            if bank.chars.len() * 10 < chars.len() * 9 {
                continue;
            }
            if let Some((pose, trials)) = shortlist(&bank, &band, base, stop) {
                choices.push((pose, em, weight, *face));
                tested += trials;
            }
        }
    }
    choices.sort_by(|a, b| a.0.score.total_cmp(&b.0.score));
    for (i, (pose, em, weight, face)) in choices.into_iter().take(3).enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if result
            .iter()
            .any(|f: &Fit| f.loss < 0.032 && f.loss + 0.035 < pose.score)
        {
            break;
        }
        progress.store(19 + i, Ordering::Relaxed);
        let Some(bank) = render(chars, em, weight, 5) else {
            continue;
        };
        if let Some(mut fit) = fit_bank(&bank, &band, base, face, pose, stop) {
            if !fit.opts.rows[0].valid(im) {
                continue;
            }
            fit.report.skipped = chars.len() - bank.chars.len();
            #[cfg(test)]
            if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
                println!(
                    "win {em} {weight} {pose:?} loss {:.4} {} {:?}",
                    fit.loss,
                    fit.report.text(),
                    fit.report.native_centers
                );
            }
            result.push(fit);
        }
    }
    result.sort_by(|a, b| a.loss.total_cmp(&b.loss));
    (result, tested)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_a_spaced_run_and_matches_scalar_errors() {
        let alphabet = ['W', 'B', 'M', 'R', 'N', 'V'];
        let bank = render(&alphabet, 15, 400, 5).unwrap();
        let mut band = Band {
            left: 6,
            top: 0,
            step: 3,
            samples: vec![],
            bg: [255; 3],
            fg: [0; 3],
        };
        let expected = [6, 21, 42, 57];
        let pose = Pose {
            y: -3,
            g: 5,
            score: 0.,
        };
        for x in (7..72).step_by(3) {
            for y in (1..15).step_by(3) {
                let val = expected
                    .iter()
                    .enumerate()
                    .find(|&(_, &x0)| x >= x0 && x < x0 + 15)
                    .map_or(0., |(index, &x0)| {
                        let s = bank.stride;
                        let idx = index * s * s
                            + (y - pose.y + PAD - 1) as usize * s
                            + (x - x0 + PAD - 1) as usize;
                        let d = &bank.data;
                        (d[idx + 3 * s + 3] + d[idx] - d[idx + 3] - d[idx + 3 * s]) as f32
                            / (255. * 9.)
                    });
                band.samples.push((x, y, val));
            }
        }
        let probes: Vec<_> = (3..=60).map(|x| bank.probe(&band, x, pose.y)).collect();
        let batched = bank.position_costs(&band, &probes, GAIN[pose.g], &false.into());
        for (p, v) in probes.iter().zip(batched) {
            if !p.blank && p.points.len() >= 6 {
                assert!((bank.compare(&band, p, false).0[pose.g] - v).abs() < 0.00001)
            }
        }
        assert_eq!(
            align(&bank, &band, 66, pose, &false.into()).unwrap(),
            expected
        );
        assert!(align(&bank, &band, 66, pose, &true.into()).is_none());
    }

    #[test]
    #[cfg_attr(not(has_yahei), ignore = "requires Microsoft YaHei glyph metrics")]
    fn mixed_grids_in_one_image_keep_their_own_text_and_boundaries() {
        use crate::{app, layout, search};
        use image::Rgb;
        let mut im = RgbImage::from_pixel(310, 154, Rgb([213, 236, 221]));
        // Different contrasts, grid periods and phases. A 14 px glyph
        // cannot align to every boundary of a 4 px mosaic.
        let lines = [
            ("明天我们去公园散步", 52, 27, 3, 15, 239, 28),
            ("周末一起去看电影", 111, 98, 4, 16, 72, 244),
        ];
        let alphabet = "明天我们去公园散步周末一起看电影雪学风海早间空走"
            .chars()
            .collect::<Vec<_>>();
        let font = render(&alphabet, 14, 400, 5).unwrap();
        for (text, x0, y0, b, h, bg, fg) in lines {
            for x in x0 - 10..x0 + 150 {
                for y in y0 - 8..y0 + h + 9 {
                    im.put_pixel(x, y, Rgb([bg; 3]));
                }
            }
            // Non-periodic artwork next to the text should be ignored.
            for x in 9..36 {
                for y in y0 - 5..y0 + 20 {
                    im.put_pixel(x, y, Rgb([((x * 53 + y * 17) % 255) as u8, 55, 130]));
                }
            }
            let width = text.chars().count() as u32 * 14;
            for left in (0..width).step_by(b as usize) {
                for top in (0..h).step_by(b as usize) {
                    let mut ink = 0;
                    for x in left..left + b {
                        let ch = text.chars().nth((x / 14) as usize).unwrap();
                        let glyph = font.chars.iter().position(|&v| v == ch).unwrap();
                        let s = font.stride;
                        for y in top..top + b {
                            let k = glyph * s * s
                                + (PAD as usize + y as usize + 4) * s
                                + PAD as usize
                                + (x % 14) as usize;
                            let a = &font.data;
                            ink += a[k + s + 1] + a[k] - a[k + 1] - a[k + s];
                        }
                    }
                    let shade = (bg as f32
                        + (fg as f32 - bg as f32) * ink as f32 / (255 * b * b) as f32)
                        .round() as u8;
                    for x in left..left + b {
                        for y in top..top + b {
                            im.put_pixel(x0 + x, y0 + y, Rgb([shade; 3]))
                        }
                    }
                }
            }
        }
        let detected = layout::detect(&im);
        assert!(detected.strip);
        assert_eq!(detected.rows.len(), 2);
        let opts = Options {
            rows: detected.rows,
            grid: detected.grid,
            alphabet: "custom".into(),
            custom: alphabet.iter().collect(),
            ..Default::default()
        };
        let fonts = app::fonts().into_iter().enumerate().collect::<Vec<_>>();
        let result = search::run(&im, &opts, &fonts, true, "", &false.into(), &0.into()).unwrap();
        assert_eq!(result.messages.len(), 2);
        let fit = &result.fits[0];
        assert_eq!(fit.report.native_centers.len(), 17);
        assert_eq!(fit.report.text(), format!("{}{}", lines[0].0, lines[1].0));
        for (i, m) in result.messages.iter().enumerate() {
            let (text, x, y, b, ..) = lines[i];
            let g = m.opts.grid;
            assert_eq!((g.block, g.ox, g.oy), (b, x % b, y % b));
            assert_eq!(m.ideas[0].text, text);
            assert!(m.native);
        }
        let p = crate::ai::payload(&fit.report, &[9, 8], "");
        assert_eq!(p["cells"].as_array().unwrap().len(), 17);
        assert_eq!(p["line_lengths"], serde_json::json!([9, 8]));
        assert!(search::run(&im, &opts, &fonts, true, "", &true.into(), &0.into()).is_err());
    }
}
