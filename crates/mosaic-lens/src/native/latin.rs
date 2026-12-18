//! Proportional Windows type. A column is scored only after its right edge
//! has passed the pen. Until then each path carries the shared ink forward.
mod calibrate;
pub(crate) use calibrate::Calibrated;
mod files;
pub(crate) use files::FileFaces;
mod lowercase;
mod metrics;
pub(crate) use lowercase::latin_line;
#[cfg(test)]
mod tests;
mod words;
use super::*;
use std::sync::atomic::AtomicUsize;

const HEIGHT: usize = 16;
type Column = [f32; HEIGHT];
const EMPTY: Column = [0.; HEIGHT];
const YAHEI: &str = "Microsoft YaHei";

struct Strip<'a> {
    band: &'a Band,
    left: i32,
    top: i32,
    h: usize,
    cols: Vec<Column>,
    underlined: bool,
}
impl<'a> Strip<'a> {
    fn new(band: &'a Band) -> Option<Self> {
        let &(x, y, _) = band.samples.first()?;
        let b = band.step;
        let n = band.samples.iter().take_while(|p| p.1 == y).count();
        let h = band.samples.len().checked_div(n)?;
        if !(2..=12).contains(&h) || n < 4 || n * b as usize > 960 {
            return None;
        }
        let mut cols = vec![EMPTY; n];
        for (i, &(_, _, v)) in band.samples.iter().enumerate() {
            cols[i % n][i / n] = v
        }
        let underlined = metrics::underline(&mut cols, h, b);
        // An underline can replace descender pixels, so the final row
        // carries less evidence even after its background is corrected.
        if underlined {
            for c in &mut cols {
                c[h - 1] *= 0.45
            }
        }
        Some(Self {
            underlined,
            band,
            left: x - b / 2,
            top: y - b / 2,
            h,
            cols,
        })
    }
    fn col(&self, j: i32) -> &Column {
        self.cols.get(j as usize).unwrap_or(&EMPTY)
    }
    fn norm(&self) -> f32 {
        (self.h * self.cols.len()) as f32
    }
}
#[derive(Clone, Copy, Debug)]
struct Style {
    face: usize,
    family: &'static str,
    em: i32,
    weight: i32,
    dy: i32,
    gain: f32,
}
struct Glyph {
    id: usize,
    advance: i32,
    columns: Vec<Column>,
}
struct Matcher<'a> {
    strip: &'a Strip<'a>,
    bank: &'a Bank,
    style: Style,
    design: Option<&'a [i32]>,
}
impl Matcher<'_> {
    fn raster(&self, id: usize, phase: i32) -> Glyph {
        let s = self.strip;
        let b = s.band.step;
        let advance = self.bank.advances[id];
        let mut columns = vec![EMPTY; ((phase + advance + b - 1) / b) as usize];
        let stride = self.bank.stride;
        let a = &self.bank.data[id * stride * stride..][..stride * stride];
        let factor = self.style.gain / (255 * b * b) as f32;
        let color = !self.bank.rb.is_empty();
        for (j, col) in columns.iter_mut().enumerate() {
            let l = PAD + j as i32 * b - phase;
            let clamp = |k: i32| k.clamp(0, stride as i32 - 1) as usize;
            let (x0, x1) = (clamp(l), clamp(l + b));
            let channels = if color { 3 } else { 1 };
            for (v, ink) in col[..s.h].chunks_exact_mut(channels).enumerate() {
                let t = s.top - s.band.top - self.style.dy + PAD + v as i32 * b;
                let (r0, r1) = (clamp(t) * stride, clamp(t + b) * stride);
                ink[channels / 2] =
                    (a[r1 + x1] + a[r0 + x0] - a[r0 + x1] - a[r1 + x0]) as f32 * factor;
                if color {
                    let rb = &self.bank.rb[id * stride * stride..];
                    for ch in 0..2 {
                        ink[ch * 2] = (rb[r1 + x1][ch] + rb[r0 + x0][ch]
                            - rb[r0 + x1][ch]
                            - rb[r1 + x0][ch]) as f32
                            * factor;
                    }
                }
            }
        }
        if s.underlined {
            for c in &mut columns {
                c[s.h - 1] *= 0.45
            }
        }
        Glyph {
            id,
            advance,
            columns,
        }
    }
    // Interior blocks are independent of both neighbours. At the edges
    // only excess ink is a hard mismatch, since the next glyph can add ink.
    fn han(&self, x: i32, first: usize) -> Vec<Glyph> {
        let s = self.strip;
        let b = s.band.step;
        let phase = x.rem_euclid(b);
        let col = x.div_euclid(b);
        let n = (phase + self.bank.em + b - 1) / b;
        let stride = self.bank.stride;
        let mut pts = vec![];
        for j in 0..n {
            if (col + j) as usize >= s.cols.len() {
                continue;
            }
            let l = PAD + j * b - phase;
            let shared = j * b < phase || (j + 1) * b > phase + self.bank.em;
            // Use green for a cheap shortlist, then compare all available channels.
            let channels = if self.bank.rb.is_empty() { 1 } else { 3 };
            for v in 0..s.h / channels {
                let t = s.top - s.band.top - self.style.dy + PAD + v as i32 * b;
                if l < 0 || t < 0 || (l.max(t) + b) as usize >= stride {
                    continue;
                }
                pts.push((
                    t as usize * stride + l as usize,
                    s.col(col + j)[v * channels + channels / 2],
                    shared,
                ))
            }
        }
        let factor = self.style.gain / (255 * b * b) as f32;
        let step = b as usize;
        let d = stride * step;
        let mut best: Vec<_> = self
            .bank
            .data
            .chunks_exact(stride * stride)
            .enumerate()
            .skip(first)
            .map(|(id, a)| {
                let mut sq = 0.;
                for &(k, obs, shared) in &pts {
                    let delta =
                        (a[k + d + step] + a[k] - a[k + d] - a[k + step]) as f32 * factor - obs;
                    sq += delta * delta * if shared && delta < 0. { 0.06 } else { 1. };
                }
                (id, sq)
            })
            .collect();
        if best.len() > 24 {
            best.select_nth_unstable_by(24, |a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            best.truncate(24)
        }
        best.into_iter()
            .map(|(id, _)| self.raster(id, phase))
            .collect()
    }
}
#[derive(Clone, Copy)]
struct Path {
    partial: Column,
    cost: f32,
    bound: f32,
    count: usize,
    previous: (usize, usize),
    id: usize,
}
struct Solution {
    score: f32,
    letters: Vec<(i32, usize)>,
}
fn keep(bucket: &mut Vec<Path>, p: Path, width: usize) {
    if bucket.len() < width {
        bucket.push(p)
    } else if p.bound < bucket[0].bound {
        bucket[0] = p
    } else {
        return;
    }
    if width > 1 {
        let i = (0..bucket.len())
            .max_by(|&i, &j| bucket[i].bound.total_cmp(&bucket[j].bound))
            .unwrap();
        bucket.swap(0, i)
    }
}
impl Matcher<'_> {
    fn search(&self, beam: usize, stop: &AtomicBool) -> Option<Solution> {
        let s = self.strip;
        let unit = self.unit();
        let b = s.band.step * unit;
        let first = self
            .bank
            .chars
            .iter()
            .position(|c| !c.is_ascii())
            .unwrap_or(self.bank.chars.len());
        let ascii: Vec<Vec<_>> = (0..b)
            .map(|p| (0..first).map(|id| self.glyph(id, p)).collect())
            .collect();
        let end = s.cols.len() as i32 * b;
        let filename = !self.bank.rb.is_empty();
        let prose = !filename && self.bank.chars[..first].contains(&' ');
        let edge_cost = if filename { 0.00001 } else { 0.0005 };
        let pad = (s.band.step - 1) * unit;
        let tail = pad.max(self.bank.em * unit / 2);
        let mut table = vec![vec![]; (end + pad + tail + 1) as usize];
        let han: Vec<Vec<Glyph>> = if first < self.bank.chars.len() {
            (-pad / unit..=(end + tail) / unit - self.bank.em)
                .into_par_iter()
                .map(|x| {
                    if stop.load(Ordering::Relaxed) {
                        vec![]
                    } else {
                        self.han(x, first)
                    }
                })
                .collect()
        } else {
            vec![]
        };
        let mut winner = None;
        let mut lowest = f32::INFINITY;
        for start in -pad..=pad {
            let cost = edge_cost * start.unsigned_abs() as f32 / unit as f32;
            table[(start + pad) as usize].push(Path {
                cost,
                bound: cost,
                partial: EMPTY,
                count: 0,
                previous: (0, 0),
                id: 0,
            })
        }
        for i in 0..table.len() {
            if table[i].is_empty() {
                continue;
            }
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let x = i as i32 - pad;
            let phase = x.rem_euclid(b);
            let j = x.div_euclid(b);
            let (left, right) = table.split_at_mut(i + 1);
            let items = &left[i];
            if x >= end - pad {
                for (slot, p) in items.iter().enumerate() {
                    if p.count == 0 || self.bank.chars[p.id] == ' ' {
                        continue;
                    }
                    let mut score =
                        p.cost + edge_cost * (end - x).unsigned_abs() as f32 / unit as f32;
                    if let Some(obs) = s.cols.get(j as usize) {
                        for (a, z) in p.partial[..s.h].iter().zip(obs) {
                            score += (a - z).powi(2)
                        }
                    }
                    if score < lowest {
                        lowest = score;
                        winner = Some((i, slot));
                    }
                }
            }
            if right.is_empty() {
                continue;
            }
            let candidates = han.get((i + unit as usize / 2) / unit as usize);
            let aligned;
            let extra = if unit == 1 {
                candidates.into_iter().flatten()
            } else {
                aligned = candidates
                    .into_iter()
                    .flatten()
                    .map(|g| self.glyph(g.id, phase))
                    .collect::<Vec<_>>();
                Some(&aligned).into_iter().flatten()
            };
            for g in ascii[phase as usize].iter().chain(extra) {
                // A narrow leading/trailing glyph wholly outside a filename
                // would get zero observed samples and invalidate the fit.
                if filename && (x + g.advance <= 0 || x >= end) {
                    continue;
                }
                let Some(dest) = right.get_mut((g.advance - 1) as usize) else {
                    continue;
                };
                let done = ((phase + g.advance) / b) as usize;
                let mut common = if filename {
                    0.00004
                } else if self.bank.chars[g.id].is_ascii_punctuation() && !s.underlined {
                    0.004
                } else {
                    0.0014
                };
                for (k, column) in g.columns.iter().enumerate().take(done).skip(1) {
                    let Some(obs) = s.cols.get((j + k as i32) as usize) else {
                        continue;
                    };
                    for (a, z) in column[..s.h].iter().zip(obs) {
                        common += (a - z).powi(2)
                    }
                }
                for (slot, p) in items.iter().enumerate() {
                    if p.count >= 64
                        || (self.bank.chars[g.id] == ' '
                            && (p.count == 0 || self.bank.chars[p.id] == ' '))
                    {
                        continue;
                    }
                    let mut cost = p.cost + common;
                    if prose && p.count > 0 {
                        // Avoid preferring letter pairs to a digit followed by
                        // a period in decimals and dotted version numbers.
                        let (prev, next) = (self.bank.chars[p.id], self.bank.chars[g.id]);
                        if prev.is_ascii_digit() && next == '.' {
                            cost -= 0.0026;
                        } else if prev == '.' && p.count > 1 && !next.is_ascii_digit() {
                            let (i, k) = p.previous;
                            if self.bank.chars[left[i][k].id].is_ascii_digit() {
                                cost += 0.003;
                            }
                        }
                    }
                    if s.underlined
                        && p.count > 36
                        && (p.count + 1) as i32 * end > 64 * (x + g.advance + unit * 10)
                    {
                        cost += 0.002;
                    }
                    if !filename
                        && p.count > 0
                        && (p.id < first) != (g.id < first)
                        && self.bank.chars[g.id] != ' '
                        && self.bank.chars[p.id] != ' '
                    {
                        cost += 0.004
                    }
                    if dest.len() >= beam && cost >= dest[0].bound {
                        continue;
                    }
                    let mut partial = EMPTY;
                    let obs = s.col(j);
                    if done > 0 {
                        for (v, z) in obs[..s.h].iter().enumerate() {
                            cost += (p.partial[v] + g.columns[0][v] - z).powi(2)
                        }
                        if let Some(tail) = g.columns.get(done) {
                            partial = *tail
                        }
                    } else {
                        for (v, t) in partial[..s.h].iter_mut().enumerate() {
                            *t = p.partial[v] + g.columns[0][v]
                        }
                    }
                    if dest.len() >= beam && cost >= dest[0].bound {
                        continue;
                    }
                    let mut bound = cost;
                    if (phase + g.advance) % b != 0 && x + g.advance < end {
                        for (ink, z) in partial[..s.h].iter().zip(s.col(j + done as i32)) {
                            bound += (ink - z).max(0.).powi(2)
                        }
                    }
                    keep(
                        dest,
                        Path {
                            partial,
                            cost,
                            bound,
                            id: g.id,
                            count: p.count + 1,
                            previous: (i, slot),
                        },
                        beam,
                    )
                }
            }
        }
        let (mut i, mut k) = winner?;
        let mut letters = vec![];
        while table[i][k].count > 0 {
            let p = table[i][k];
            letters.push((p.previous.0 as i32 - pad, p.id));
            (i, k) = p.previous;
        }
        letters.reverse();
        Some(Solution {
            score: (lowest / s.norm()).sqrt(),
            letters,
        })
    }
}
impl Matcher<'_> {
    fn fit(&self, sol: Solution, base: &Options, im: &RgbImage, stop: &AtomicBool) -> Option<Fit> {
        let s = self.strip;
        let unit = self.unit();
        let b = s.band.step * unit;
        let mut total = vec![EMPTY; s.cols.len()];
        let mut centers = vec![];
        let mut widths = vec![];
        for &(x, id) in &sol.letters {
            let g = self.glyph(id, x.rem_euclid(b));
            centers.push(s.left as f32 + (x as f32 + g.advance as f32 * 0.5) / unit as f32 - 0.5);
            widths.push(g.advance as f32 / unit as f32);
            for (j, col) in g.columns.iter().enumerate() {
                if let Some(dest) = total.get_mut((x.div_euclid(b) + j as i32) as usize) {
                    for v in 0..s.h {
                        dest[v] += col[v]
                    }
                }
            }
        }
        let count = centers.len();
        let pitch = if count > 1 {
            (centers[count - 1] - centers[0]) / (count - 1) as f32
        } else {
            widths[0]
        };
        let mut opts = base.clone();
        opts.rows[0] = Row {
            x: centers[0],
            count,
            pitch,
            ..opts.rows[0]
        };
        if !opts.rows[0].valid(im) {
            return None;
        }
        opts.mode = Mode::Average;
        opts.size = self.bank.em as f32;
        opts.dy =
            self.style.dy as f32 - ((opts.rows[0].side - self.bank.height as f32) * 0.5).round();
        opts.dx = 0.;
        let mut cells = vec![];
        for &(x, id) in &sol.letters {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let phase = x.rem_euclid(b);
            let win = self.glyph(id, phase);
            let is_ascii = self.bank.chars[id].is_ascii();
            let mut samples = 0;
            let mut residual = vec![];
            for (j, col) in win.columns.iter().enumerate() {
                let pos = x.div_euclid(b) + j as i32;
                let mut dest = EMPTY;
                if let Some(actual) = total.get(pos as usize) {
                    samples += s.h;
                    for v in 0..s.h {
                        dest[v] = s.col(pos)[v] - actual[v] + col[v]
                    }
                }
                residual.push(dest);
            }
            if samples == 0 {
                return None;
            }
            let mut top = vec![];
            for (k, &ch) in self.bank.chars.iter().enumerate() {
                let delta = (win.advance - self.width(k)).abs() as f32 / unit as f32;
                if ch.is_ascii() != is_ascii || delta > 2.0 {
                    continue;
                }
                let g = self.glyph(k, phase);
                let mut sq = 0.;
                for (j, col) in residual.iter().enumerate() {
                    let guess = g.columns.get(j).unwrap_or(&EMPTY);
                    if (x.div_euclid(b) + j as i32) as usize >= total.len() {
                        continue;
                    }
                    for v in 0..s.h {
                        sq += (col[v] - guess[v]).powi(2)
                    }
                }
                // A changed advance shifts all following glyphs. Conditional
                // alternates at a fixed boundary are only approximate.
                let error = (sq / samples as f32 + 0.0009 * (delta * delta)).sqrt();
                top.push(Candidate { ch, error });
            }
            let order =
                |a: &Candidate, b: &Candidate| a.error.total_cmp(&b.error).then(a.ch.cmp(&b.ch));
            if top.len() > 10 {
                top.select_nth_unstable_by(10, order);
                top.truncate(10)
            }
            top.sort_unstable_by(order);
            let weak = s.h <= if self.bank.rb.is_empty() { 3 } else { 9 }
                || samples < 7
                || top.len() < 2
                || top[0].error > 0.06
                || top[1].error - top[0].error < 0.012;
            cells.push(Cell {
                top,
                weak,
                samples,
                blank: false,
            })
        }
        let fg = std::array::from_fn(|i| {
            let base = s.band.bg[i] as f32;
            (base + self.style.gain * (s.band.fg[i] as f32 - base)).clamp(0., 255.) as u8
        });
        let report = Report {
            cells,
            native_centers: centers,
            native_widths: widths,
            colors: vec![[s.band.bg, fg]],
            tested: self.bank.chars.len(),
            skipped: 0,
            ms: 0,
            chroma: !self.bank.rb.is_empty(),
        };
        Some(Fit {
            face: self.style.face,
            loss: sol.score,
            opts,
            report,
        })
    }
}
fn family(name: &str) -> Option<(&'static str, i32)> {
    Some(match name {
        "微软雅黑" => (YAHEI, 400),
        "微软雅黑 粗体" => (YAHEI, 700),
        "Arial" => ("Arial", 400),
        "Arial Bold" => ("Arial", 700),
        "Segoe UI" => ("Segoe UI", 400),
        "Consolas" => ("Consolas", 400),
        _ => return None,
    })
}
pub(crate) fn proportional(
    im: &RgbImage,
    base: &Options,
    fonts: &[(usize, Typeface)],
    chars: &[char],
    stop: &AtomicBool,
    progress: &AtomicUsize,
) -> (Vec<Fit>, usize) {
    let line = base.rows[0];
    if !(9.0..=36.).contains(&line.side)
        || !(2..=12).contains(&base.grid.block)
        || !(matches!(
            base.alphabet.as_str(),
            "auto" | "all" | "latin" | "english" | "id" | "num" | "mixed" | "zh_en" | "custom"
        ))
    {
        return (vec![], 0);
    }
    let Some(band) = band(im, base) else {
        return (vec![], 0);
    };
    let Some(strip) = Strip::new(&band) else {
        return (vec![], 0);
    };
    let (mut ascii, han): (Vec<_>, Vec<_>) = chars.iter().copied().partition(char::is_ascii);
    if ascii.is_empty() {
        return (vec![], 0);
    }
    let approx = line.side.round() as i32;
    let mut jobs = vec![];
    for (face, font) in fonts {
        if let Some((family, weight)) = family(&font.name) {
            for em in (approx - (approx / 4).max(4)).max(8)..=approx + 2 {
                jobs.push(Style {
                    face: *face,
                    family,
                    em,
                    weight,
                    dy: 0,
                    gain: 1.,
                });
            }
        }
    }
    // Greedy screening on a long link can exhaust the 64-character
    // limit before ever testing its correct font. Screen a prefix only,
    // then require every full candidate to explain the whole band.
    let screen = Strip {
        cols: strip
            .cols
            .iter()
            .take(if strip.underlined {
                46
            } else {
                strip.cols.len()
            })
            .copied()
            .collect(),
        ..strip
    };
    // The first pass estimates size and baseline without rendering the Han bank.
    // Use the same range of sparse and dense shapes as automatic mode here.
    // All full fits and their alternatives use only the selected alphabet.
    let probes: Vec<_> = if base.alphabet == "zh_en" {
        crate::solver::LATIN_PROBES.chars().collect()
    } else {
        ascii.clone()
    };
    let finished = AtomicUsize::new(0);
    let mut choices: Vec<_> = jobs
        .par_iter()
        .flat_map_iter(|&style| {
            let mut v = vec![];
            if stop.load(Ordering::Relaxed) {
                return v;
            }
            let Some(bank) = render_face(&probes, style.em, style.weight, 5, style.family) else {
                return v;
            };
            let center = ((line.side - bank.height as f32) * 0.5).round() as i32;
            for dy in center - 2..=center + 2 {
                for gain in [0.72, 0.87, 1., 1.16] {
                    let style = Style { dy, gain, ..style };
                    let m = Matcher {
                        bank: &bank,
                        style,
                        strip: &screen,
                        design: None,
                    };
                    if let Some(sol) = m.search(1, stop) {
                        v.push((sol.score, style))
                    }
                    if stop.load(Ordering::Relaxed) {
                        return v;
                    }
                }
            }
            progress.fetch_max(
                22 + finished.fetch_add(1, Ordering::Relaxed) * 18 / jobs.len(),
                Ordering::Relaxed,
            );
            v
        })
        .collect();
    choices.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.face.cmp(&b.1.face))
            .then(a.1.em.cmp(&b.1.em))
            .then(a.1.dy.cmp(&b.1.dy))
            .then(a.1.gain.total_cmp(&b.1.gain))
    });
    let mut tests = choices.len();
    let mut pool: Vec<_> = choices.iter().take(10).map(|v| (v.1, false)).collect();
    // With fewer than three horizontal samples per Han character thousands
    // of full-width shapes overfit almost any set of grey values. Keep an
    // explicit user request for Han, but do not infer it from that alone.
    if !han.is_empty() && (line.side >= band.step as f32 * 3.25 || base.alphabet != "auto") {
        for weight in [400, 700] {
            let mut seen = std::collections::HashSet::new();
            for &(_, style) in choices
                .iter()
                .filter(|x| x.1.family == YAHEI && x.1.weight == weight)
            {
                if !seen.insert((style.em, style.dy)) {
                    continue;
                }
                pool.push((style, true));
                let gain = if weight == 400 { 0.87 } else { 1. };
                if style.gain != gain {
                    pool.push((Style { gain, ..style }, true))
                }
                if seen.len() == if strip.underlined { 1 } else { 4 } {
                    break;
                }
            }
        }
    }
    let n = ascii.len();
    ascii.extend(han);
    let mut fits = vec![];
    let mut finalists = vec![];
    for (i, (style, mixed)) in pool.iter().copied().enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        progress.fetch_max(40 + i * 30 / pool.len(), Ordering::Relaxed);
        let set = if mixed { &ascii[..] } else { &ascii[..n] };
        let Some(bank) = render_face(set, style.em, style.weight, 5, style.family) else {
            continue;
        };
        let matcher = Matcher {
            bank: &bank,
            style,
            strip: &strip,
            design: None,
        };
        tests += 1;
        if let Some(sol) = matcher.search(16, stop) {
            if strip.h > 3
                && sol.score < 0.055
                && crate::english::enabled(&base.alphabet)
                && fits.iter().all(|f: &Fit| f.loss + 0.003 > sol.score)
                && let Some(variant) = matcher.resegment(&sol, stop)
                && let Some(f) = matcher.fit(variant, base, im, stop)
            {
                #[cfg(test)]
                if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
                    println!("word {style:?} {:.5} {}", f.loss, f.report.text());
                }
                fits.push(f);
            }
            let Some(f) = matcher.fit(sol, base, im, stop) else {
                continue;
            };
            #[cfg(test)]
            if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
                println!("var {mixed} {style:?} {:.5} {}", f.loss, f.report.text());
            }
            finalists.push((f.loss, style, mixed));
            fits.push(f)
        }
    }
    finalists.sort_by(|a, b| a.0.total_cmp(&b.0));
    if strip.h >= 4
        && strip.cols.len() * band.step as usize <= 660
        && let Some(&(best, _, _)) = finalists.first()
        && best > 0.011
    {
        let mut picked = std::collections::HashSet::new();
        // Integer raster advances are particularly misleading for long
        // links. Include the best baseline for each plausible small size.
        let mut refine = vec![];
        if strip.underlined {
            for size in approx - 3..=approx - 1 {
                if let Some(&(_, style)) = choices
                    .iter()
                    .find(|t| t.1.family == YAHEI && t.1.weight == 400 && t.1.em == size)
                {
                    refine.push((style, false))
                }
            }
        }
        for &(loss, style, mixed) in &finalists {
            if stop.load(Ordering::Relaxed) || loss > best + 0.012 || picked.len() >= 3 {
                break;
            }
            if !picked.insert((style.face, style.em, style.dy, mixed)) {
                continue;
            }
            if !strip.underlined
                && best > 0.021
                && refine.is_empty()
                && (style.gain - 0.96).abs() > 0.02
            {
                refine.push((
                    Style {
                        gain: 0.96,
                        ..style
                    },
                    mixed,
                ));
            }
            if !strip.underlined
                || !refine
                    .iter()
                    .any(|(v, _)| v.face == style.face && v.em == style.em && v.dy == style.dy)
            {
                refine.push((style, mixed))
            }
        }
        for (style, mixed) in refine {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let set = if mixed { &ascii[..] } else { &ascii[..n] };
            let Some(bank) = render_face(set, style.em, style.weight, 5, style.family) else {
                continue;
            };
            let Some(metrics) = metrics::design_widths(&bank, style) else {
                continue;
            };
            let style = if strip.underlined {
                Style {
                    gain: 0.96,
                    ..style
                }
            } else {
                style
            };
            let matcher = Matcher {
                bank: &bank,
                style,
                strip: &strip,
                design: Some(&metrics),
            };
            tests += 1;
            if let Some(sol) = matcher.search(5, stop) {
                if strip.underlined
                    && sol.score < 0.040
                    && crate::english::enabled(&base.alphabet)
                    && let Some(variant) = matcher.resegment(&sol, stop)
                    && let Some(f) = matcher.fit(variant, base, im, stop)
                {
                    fits.push(f);
                }
                let Some(f) = matcher.fit(sol, base, im, stop) else {
                    continue;
                };
                #[cfg(test)]
                if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
                    println!(
                        "frac {mixed} {style:?} {:.5} {} {:?}",
                        f.loss,
                        f.report.text(),
                        f.report.native_centers
                    );
                }
                fits.push(f)
            }
        }
    }
    fits.sort_by(|a, b| a.loss.total_cmp(&b.loss));
    (fits, tests)
}
