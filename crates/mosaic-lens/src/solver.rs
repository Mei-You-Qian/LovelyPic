use crate::{
    glyph::Raster,
    layout::{Grid, Row},
};
use image::RgbImage;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};
use ttf_parser::Face;

#[derive(Clone, Copy, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Center,
    Average,
    Corner,
}
#[derive(Clone, Deserialize, Debug)]
pub struct Options {
    pub rows: Vec<Row>,
    #[serde(default)]
    pub explorer: bool,
    pub grid: Grid,
    pub size: f32,
    pub mode: Mode,
    pub alphabet: String,
    pub custom: String,
    pub dx: f32,
    pub dy: f32,
    pub refine: bool,
    pub tone: String,
    pub fg: [u8; 3],
    pub bg: [u8; 3],
}
impl Options {
    pub fn filenames(&self) -> bool {
        self.alphabet == "filename" || (self.explorer && self.alphabet == "auto")
    }
}
impl Default for Options {
    fn default() -> Self {
        Self {
            rows: vec![],
            explorer: false,
            grid: Grid {
                block: 1,
                ox: 0,
                oy: 0,
                strength: 0.,
            },
            size: 24.,
            mode: Mode::Center,
            alphabet: "auto".into(),
            custom: String::new(),
            dx: 0.,
            dy: 0.,
            refine: true,
            tone: "auto".into(),
            fg: [255; 3],
            bg: [0; 3],
        }
    }
}
pub(crate) const LATIN_PROBES: &str =
    "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ._-@+/:,[]?=%&~#";
pub(crate) fn alphabet(o: &Options) -> Result<Vec<char>, String> {
    let digits = "0123456789";
    let cn = include_str!("gb2312.txt").trim();
    let abc = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let s = match if o.filenames() {
        "filename"
    } else {
        o.alphabet.as_str()
    } {
        "auto" | "all" => format!("{LATIN_PROBES}{cn}，。！？、：；（）【】《》"),
        "filename" => format!("{digits}{abc}._- ()[]{{}}+@#&~%!,;='`$^{cn}，。！（）【】、"),
        "english" => abc.into(),
        "id" => format!("{digits}{abc}._-@+/"),
        "mixed" => format!("{digits}{cn}"),
        "zh_en" => format!("{abc}{cn}"),
        "zh" => cn.to_owned(),
        "num" => digits.into(),
        "latin" => format!("{digits}{abc}"),
        "custom" => o.custom.clone(),
        _ => return Err("请选择字符集".into()),
    };
    let mut set = HashSet::new();
    let chars: Vec<_> = s
        .chars()
        .filter(|c| {
            !c.is_control()
                && (!c.is_whitespace() || (o.filenames() && *c == ' '))
                && set.insert(*c)
        })
        .collect();
    if chars.is_empty() || chars.len() > 8192 {
        return Err("请提供 1 至 8192 个不同的候选字符".into());
    }
    Ok(chars)
}
#[derive(Clone, Debug, Serialize)]
pub struct Candidate {
    pub ch: char,
    pub error: f32,
}
#[derive(Clone, Serialize, Debug)]
pub struct Cell {
    pub top: Vec<Candidate>,
    pub samples: usize,
    pub weak: bool,
    pub blank: bool,
}
#[derive(Clone, Serialize, Debug)]
pub struct Report {
    /// Fitted pixel centers for variably spaced Windows text. Empty for uniform layouts.
    pub native_centers: Vec<f32>,
    /// Actual advances on proportional lines, aligned with native_centers.
    pub native_widths: Vec<f32>,
    pub cells: Vec<Cell>,
    pub tested: usize,
    pub skipped: usize,
    pub ms: u128,
    pub colors: Vec<[[u8; 3]; 2]>,
    pub chroma: bool,
}
impl Report {
    pub fn text(&self) -> String {
        self.cells
            .iter()
            .map(|c| if c.blank { '?' } else { c.top[0].ch })
            .collect()
    }
}
fn lum(p: [u8; 3]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}
fn median_color(mut pixels: Vec<[u8; 3]>) -> [u8; 3] {
    if pixels.is_empty() {
        return [255; 3];
    }
    std::array::from_fn(|i| {
        let mid = pixels.len() / 2;
        pixels.select_nth_unstable_by_key(mid, |p| p[i]).1[i]
    })
}
fn colors(im: &RgbImage, r: Row, o: &Options) -> [[u8; 3]; 2] {
    if o.tone == "manual" {
        return [o.bg, o.fg];
    }
    let mut points = Vec::new();
    let limit = 0.41 * r.side.min(r.pitch);
    for k in 0..r.count {
        for j in -6..=6 {
            for i in -6..=6 {
                let x = (r.cx(k) + limit * i as f32 / 6.).round() as i32;
                let y = (r.y + 0.41 * r.side * j as f32 / 6.).round() as i32;
                if let Some(px) = im.get_pixel_checked(x as u32, y as u32) {
                    points.push(px.0)
                }
            }
        }
    }
    let mut bg = median_color(points.clone());
    // In continuous, deeply averaged text over half the pixels can be ink.
    // Estimate the paper colour from two flat strips just outside the band.
    if r.pitch < 1.17 * r.side && r.pitch > 0.56 * r.side && o.mode == Mode::Average {
        let mut margin = vec![];
        for k in 0..r.count {
            for d in [-1., 1.] {
                for f in [-0.26, 0., 0.26] {
                    let x = (r.cx(k) + f * r.pitch).round() as i32;
                    let y = (r.y + d * (r.side * 0.5 + 1.)).round() as i32;
                    if let Some(p) = im.get_pixel_checked(x as u32, y as u32) {
                        margin.push(p.0)
                    }
                }
            }
        }
        if margin.len() >= 4 {
            let c = median_color(margin.clone());
            if margin
                .iter()
                .filter(|&&p| crate::layout::diff(c, p) < 15)
                .count()
                * 4
                >= 3 * margin.len()
                && points.iter().any(|&p| crate::layout::diff(c, p) < 13)
            {
                bg = c;
            }
        }
    }
    let y = lum(bg);
    let light = match o.tone.as_str() {
        "light" => true,
        "dark" => false,
        _ => {
            let (mut lo, mut hi) = (0f32, 0f32);
            for p in &points {
                let d = lum(*p) - y;
                lo = lo.max(-d);
                hi = hi.max(d)
            }
            if (lo - hi).abs() < 18. {
                y < 128.
            } else {
                hi > lo
            }
        }
    };
    let mut fg = if light { [255; 3] } else { [0; 3] };
    if o.tone == "auto" && o.mode != Mode::Average && !points.is_empty() {
        points.sort_unstable_by(|a, b| lum(*a).total_cmp(&lum(*b)));
        let n = (points.len() / 60).max(1);
        let sample = if light {
            &points[points.len() - n..]
        } else {
            &points[..n]
        };
        let p = median_color(sample.to_vec());
        let d = (lum(p) - y).abs();
        if d > 70.
            && (lum(p) - lum(fg)).abs() > 27.
            && p.iter().max().unwrap() - p.iter().min().unwrap() > 70
        {
            fg = p
        }
    }
    [bg, fg]
}
#[derive(Debug)]
struct Observation {
    x: f32,
    y: f32,
    l: f32,
    c: f32,
}
struct Slot {
    size: f32,
    points: Vec<Observation>,
    chroma_ok: bool,
    photo: bool,
    blank: bool,
}
fn observe(
    im: &RgbImage,
    o: &Options,
    r: Row,
    idx: usize,
    palette: [[u8; 3]; 2],
) -> Result<Slot, String> {
    let [bg, fg] = palette;
    let (a, b) = (lum(bg), lum(fg));
    let (p, q) = (0..3)
        .flat_map(|i| (0..3).map(move |j| (i, j)))
        .max_by_key(|&(i, j)| ((bg[i] as i32 - fg[i] as i32) - (bg[j] as i32 - fg[j] as i32)).abs())
        .unwrap();
    let chroma = |v: [u8; 3]| v[p] as f32 - v[q] as f32;
    let cd = chroma(fg) - chroma(bg);
    if (b - a).abs().max(cd.abs()) < 18. {
        return Err("字色和背景太接近，请在高级参数中手动指定颜色".into());
    }
    let mut points = vec![];
    let g = o.grid;
    let step = g.block as i32;
    let (cx, cy) = (r.cx(idx), r.y);
    let avg = o.mode == Mode::Average;
    let margin = if avg { 0.2 * step as f32 } else { 0. };
    let size = r.font_size(o.size);
    let ex = (size * 0.52 + margin).min(r.pitch * 0.4999);
    let ey = (size * 0.54 + margin).min(r.side * 0.5);
    let start = |v: f32, offset: u32| {
        let n = v.ceil() as i32;
        n + (offset as i32 + step / 2 - n).rem_euclid(step)
    };
    let mut mismatched = 0;
    let mut max_signal = 0f32;
    let mut y = start(cy - ey, g.oy);
    while (y as f32) <= cy + ey {
        let mut x = start(cx - ex, g.ox);
        while (x as f32) <= cx + ex {
            if let Some(px) = im.get_pixel_checked(x as u32, y as u32) {
                let l = if (b - a).abs() >= 18. {
                    (lum(px.0) - a) / (b - a)
                } else {
                    (chroma(px.0) - chroma(bg)) / cd
                };
                let c = if cd.abs() > 55. {
                    (chroma(px.0) - chroma(bg)) / cd
                } else {
                    l
                };
                let left = x - step / 2;
                let top = y - step / 2;
                let sample_pos = |v: i32| match o.mode {
                    Mode::Center => (v + step / 2) as f32,
                    Mode::Corner => v as f32,
                    Mode::Average => v as f32 + (step - 1) as f32 / 2.,
                };
                let xx = sample_pos(left) - cx - o.dx;
                let yy = sample_pos(top) - cy - o.dy;
                if (l - c).abs() > 0.11 {
                    mismatched += 1
                }
                max_signal = max_signal.max(l.abs()).max(c.abs());
                points.push(Observation {
                    x: xx,
                    y: yy,
                    l: l.clamp(-0.05, 1.05),
                    c: c.clamp(-0.05, 1.05),
                });
            }
            x += step;
        }
        y += step;
    }
    // Colour fringes can carry a weak independent observation in JPEG-derived screenshots.
    let chroma_ok = !avg && cd.abs() > 70. && (b - a).abs() > 60.;
    let photo = chroma_ok && mismatched > 0;
    let blank = points.is_empty() || max_signal < 0.06;
    Ok(Slot {
        size,
        points,
        chroma_ok,
        photo,
        blank,
    })
}

fn score(
    glyph: &Raster,
    slot: &Slot,
    o: &Options,
    dx: f32,
    dy: f32,
    size: f32,
    cutoff: f32,
) -> f32 {
    let avg = o.mode == Mode::Average;
    let main = if avg { o.grid.block as f32 } else { 1.0 };
    let mut cost = 0.;
    for p in &slot.points {
        let x = p.x - dx;
        let y = p.y - dy;

        let coverage = if slot.photo {
            0.72 * glyph.sample(x, y, size, 1.05) + 0.28 * glyph.sample(x, y, size, 2.05)
        } else {
            glyph.sample(x, y, size, main)
        };
        let err = (coverage - p.l).powi(2);
        cost += if slot.photo {
            let wide =
                0.62 * glyph.sample(x, y, size, 2.58) + 0.38 * glyph.sample(x, y, size, 4.72);
            let chroma = (1.16 * wide + 0.06 * coverage)
                .max(1.16 * coverage - 0.16)
                .min(1.);
            (err + 0.9 * (chroma - p.c).powi(2)) / 1.9
        } else {
            err
        };
        if cost > cutoff {
            return f32::INFINITY;
        }
    }
    cost
}
fn evaluate(glyph: &Raster, slot: &Slot, o: &Options) -> f32 {
    let n = slot.points.len().max(1) as f32;
    let mut best = score(glyph, slot, o, 0., 0., slot.size, f32::INFINITY);
    if o.refine && best > 0.00001 {
        let d = (slot.size / 148.).clamp(0.12, 0.55);
        let mut pos = (0., 0.);
        for (u, v) in [
            (-1., 0.),
            (1., 0.),
            (0., -1.),
            (0., 1.),
            (1., 1.),
            (-1., 1.),
            (1., -1.),
            (-1., -1.),
            (0., -2.),
            (0., 2.),
            (2., 0.),
            (-2., 0.),
        ] {
            let c = score(glyph, slot, o, u * d, v * d, slot.size, best)
                + 0.00035 * n * (u * u + v * v);
            if c < best {
                best = c;
                pos = (u * d, v * d)
            }
        }
        if best / n < 0.065 {
            for f in [0.981, 1.019] {
                let c = score(glyph, slot, o, pos.0, pos.1, slot.size * f, best) + 0.00095 * n;
                best = best.min(c)
            }
        }
    }
    (best / n).sqrt()
}
pub fn solve(im: &RgbImage, o: &Options, font: &[u8], stop: &AtomicBool) -> Result<Report, String> {
    let t = Instant::now();
    if !(5.0..=220.).contains(&o.size)
        || !(-100.0..=100.).contains(&o.dx)
        || !(-100.0..=100.).contains(&o.dy)
        || !(1..=64).contains(&o.grid.block)
        || o.grid.ox >= o.grid.block
        || o.grid.oy >= o.grid.block
    {
        return Err("请检查字号、偏移和网格设置".into());
    }
    if o.rows.is_empty()
        || o.rows.len() > 16
        || o.rows.iter().any(|r| !r.valid(im))
        || o.rows.iter().map(|r| r.count).sum::<usize>() > crate::layout::MAX_CELLS
    {
        return Err("请框选图片内的文字，每行至多 64 字，共至多 512 字".into());
    }
    let chars = alphabet(o)?;
    let face = Face::parse(font, 0)
        .map_err(|_| "无法解析所选字体，请换用 TTF、OTF 或 TTC 文件".to_owned())?;
    let mut slots = Vec::new();
    let mut palettes = vec![];
    for &r in &o.rows {
        let pal = colors(im, r, o);
        palettes.push(pal);
        for k in 0..r.count {
            slots.push(observe(im, o, r, k, pal)?)
        }
    }
    let photo = slots.iter().filter(|s| s.photo).count() * 4 >= slots.len();
    if photo {
        for s in &mut slots {
            s.photo = s.chroma_ok;
        }
    }
    if slots.iter().all(|s| s.blank) {
        return Err("没有检测到可比较的笔画，请检查选区、字数、色差与网格大小".into());
    }
    let samples = slots.iter().map(|s| s.points.len()).sum::<usize>();
    if samples.saturating_mul(chars.len()) > 130_000_000 {
        return Err("选区过大，请提高块宽、缩小字符集或分行求解".into());
    }
    let scored: Vec<_> = chars
        .par_iter()
        .map_init(Raster::new, |ras, &ch| {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            ras.draw(&face, ch)?;
            let scores = slots
                .iter()
                .map(|s| if s.blank { 1. } else { evaluate(ras, s, o) })
                .collect::<Vec<_>>();
            Some((ch, scores))
        })
        .flatten()
        .collect();
    if stop.load(Ordering::Relaxed) {
        return Err("已停止匹配".into());
    }
    if scored.is_empty() {
        return Err("所选字体不包含这些字符，请更换字体或字符集".into());
    }
    let mut cells = vec![];
    for (i, s) in slots.iter().enumerate() {
        let mut top: Vec<_> = scored
            .iter()
            .map(|a| Candidate {
                ch: a.0,
                error: a.1[i],
            })
            .collect();
        top.sort_unstable_by(|a, b| a.error.total_cmp(&b.error).then(a.ch.cmp(&b.ch)));
        top.truncate(10);
        let weak = s.blank
            || s.points.len() < 6
            || top[0].error > 0.14
            || top.len() < 2
            || top[1].error - top[0].error < 0.014 + 0.1 * top[0].error;
        if s.blank {
            top.clear()
        }
        cells.push(Cell {
            top,
            samples: s.points.len(),
            weak,
            blank: s.blank,
        });
    }
    Ok(Report {
        native_centers: vec![],
        native_widths: vec![],
        cells,
        tested: scored.len(),
        skipped: chars.len() - scored.len(),
        ms: t.elapsed().as_millis(),
        colors: palettes,
        chroma: photo,
    })
}
/// Low-cost first pass. Rasterize each glyph once for the entire batch of
/// proposed settings. Keep only a minimum per probe cell and worker, so the
/// glyph dictionary never multiplies the memory footprint of the search.
pub(crate) fn screen(
    im: &RgbImage,
    plans: &[Options],
    chars: &[char],
    font: &[u8],
    stop: &AtomicBool,
) -> Result<(usize, Vec<f32>), String> {
    let face = Face::parse(font, 0).map_err(|_| "无法读取字体".to_owned())?;
    let covered = chars
        .iter()
        .filter(|c| face.glyph_index(**c).is_some())
        .count();
    if covered == 0 || (chars.len() > 3000 && covered < chars.len() / 4) {
        return Err("字体覆盖的候选字太少".into());
    }
    let mut probes = Vec::new();
    let mut ranges = vec![];
    for (id, p) in plans.iter().enumerate() {
        let first = probes.len();
        let total = p.rows.iter().map(|r| r.count).sum::<usize>();
        let take = total.min(7);
        let mut pos = 0;
        let mut index = 0;
        for &r in &p.rows {
            let pal = colors(im, r, p);
            for k in 0..r.count {
                if index < take && pos == index * (total - 1) / (take - 1).max(1) {
                    index += 1;
                    if let Ok(mut slot) = observe(im, p, r, k, pal) {
                        slot.photo = false;
                        if slot.points.len() > 46 {
                            let n = slot.points.len();
                            let mut idx = 0;
                            let mut next = 0;
                            slot.points.retain(|_| {
                                let keep = idx == next * n / 46;
                                idx += 1;
                                if keep {
                                    next += 1
                                }
                                keep
                            });
                        }
                        // Large foreground residuals prune competing glyphs first.
                        slot.points.sort_by(|a, b| b.l.total_cmp(&a.l));
                        probes.push((id, slot));
                    }
                }
                pos += 1;
            }
        }
        ranges.push((first..probes.len(), take));
    }
    let count = probes.len();
    let best = chars
        .par_chunks(320)
        .map(|chunk| {
            let mut ras = Raster::new();
            let mut loss = vec![f32::INFINITY; count];
            for &ch in chunk {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if ras.draw(&face, ch).is_none() {
                    continue;
                }
                for (cur, (id, slot)) in loss.iter_mut().zip(&probes) {
                    if slot.blank || *cur < 1.0e-8_f32 {
                        continue;
                    }
                    let p = &plans[*id];
                    let value = score(&ras, slot, p, 0., 0., slot.size, *cur);
                    *cur = cur.min(value);
                }
            }
            loss
        })
        .reduce(
            || vec![f32::INFINITY; count],
            |mut a, b| {
                for (x, y) in a.iter_mut().zip(b) {
                    *x = x.min(y)
                }
                a
            },
        );
    if stop.load(Ordering::Relaxed) {
        return Err("已停止匹配".into());
    }
    let scores = ranges
        .into_iter()
        .map(|(range, take)| {
            if range.len() != take || take == 0 {
                return f32::INFINITY;
            }
            let mut cost = 0.;
            let mut blank = 0;
            for i in range {
                let s = &probes[i].1;
                if s.blank {
                    blank += 1;
                    continue;
                }
                cost += (best[i] / s.points.len() as f32).min(1.);
            }
            if blank == take {
                return f32::INFINITY;
            }
            (cost / (take - blank) as f32).sqrt() + 0.22 * blank as f32 / take as f32
        })
        .collect();
    Ok((covered, scores))
}
