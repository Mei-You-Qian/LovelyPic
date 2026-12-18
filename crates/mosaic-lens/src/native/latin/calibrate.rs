//! Estimate scale and ink strength from several complete glyph interiors.
//! A repeated paragraph shares a rasterizer, but keeps a separate vertical
//! phase, palette, line width and list marker for every run.
use super::*;
use crate::layout;

const LEVELS: [f32; 17] = [
    0.32, 0.36, 0.40, 0.44, 0.48, 0.50, 0.52, 0.56, 0.60, 0.62, 0.64, 0.68, 0.72, 0.78, 0.85, 0.93,
    1.0,
];

#[derive(Clone, Copy)]
struct PoseGuess {
    loss: f32,
    gain: f32,
    baseline: i32,
    em: i32,
}

pub(crate) struct Calibrated {
    face: usize,
    bank: Bank,
    metrics: Vec<i32>,
    gain: f32,
    baseline: i32,
    block: i32,
    paragraph: bool,
    pub(crate) trials: usize,
}

fn margin_marker(s: &Strip) -> Option<usize> {
    if s.cols.len() < 12 || s.h < 3 {
        return None;
    }
    let mut row = None;
    for y in 0..s.h {
        let (a, b) = (s.cols[0][y], s.cols[1][y]);
        if a.max(b) < 0.028 {
            continue;
        }
        if row.is_some() || a.min(b) < 0.045 || (a - b).abs() > 0.05 || a.max(b) > 0.33 {
            return None;
        }
        row = Some(y);
    }
    row.filter(|_| s.cols[2][..s.h].iter().copied().all(|v| v < 0.135))
}

fn paragraph_options(im: &RgbImage, base: &Options, row: Row) -> Options {
    let mut opts = base.clone();
    opts.rows = vec![row];
    if base.rows.len() > 1 {
        opts.grid = layout::grid(im, &opts.rows, 0)
    }
    opts
}

// Only full blocks within the character box vote here. In particular an
// adjacent digit must not bias the baseline or contrast estimate.
fn interior(s: &Strip, bank: &Bank, x: i32, dy: i32) -> Option<[f32; LEVELS.len()]> {
    let b = s.band.step;
    let stride = bank.stride;
    let mut points = vec![];
    let mut energy = 0.;
    for col in (x + b - 1).div_euclid(b)..(x + bank.em).div_euclid(b) {
        let obs = s.cols.get(col as usize)?;
        let left = PAD + col * b - x;
        for (v, &val) in obs[..s.h].iter().enumerate() {
            let top = s.top - s.band.top - dy + PAD + v as i32 * b;
            if top < 0 || (top + b) as usize >= stride {
                return None;
            }
            points.push((top as usize * stride + left as usize, val));
            energy += val * val;
        }
    }
    if points.len() < s.h * 2 || energy < 0.04 {
        return None;
    }
    let step = b as usize;
    let d = stride * step;
    let scale = 1. / (255 * b * b) as f32;
    let mut best = [f32::INFINITY; LEVELS.len()];
    let n = points.len() as f32;
    let first = bank.chars.iter().take_while(|c| c.is_ascii()).count();
    for a in bank.data.chunks_exact(stride * stride).skip(first) {
        let (mut aa, mut ab) = (0., 0.);
        for &(k, v) in &points {
            let p = (a[k] + a[k + d + step] - a[k + d] - a[k + step]) as f32 * scale;
            aa += p * p;
            ab += p * v;
        }
        for (score, g) in best.iter_mut().zip(LEVELS) {
            *score = score.min(energy + g * (g * aa - 2. * ab));
        }
    }
    Some(best.map(|v| (v.max(0.) / n).sqrt()))
}

fn estimate(s: &Strip, bank: &Bank, skip: i32, stop: &AtomicBool) -> Option<PoseGuess> {
    let b = s.band.step;
    let em = bank.em;
    let center = ((s.h as i32 * b - bank.height) as f32 / 2.).round() as i32;
    let poses: Vec<_> = (-2..=2)
        .flat_map(|baseline| (1 - b..b).map(move |dx| (baseline, dx)))
        .collect();
    poses
        .par_iter()
        .filter_map(|&(baseline, dx)| {
            let mut losses = vec![];
            for k in 0..5 {
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                if let Some(v) = interior(s, bank, skip + dx + k * em, center + baseline) {
                    losses.push(v)
                }
            }
            if losses.len() < 3 {
                return None;
            }
            let (i, loss) = (0..LEVELS.len())
                .map(|i| {
                    let mut v: Vec<_> = losses.iter().map(|t| t[i]).collect();
                    v.sort_by(f32::total_cmp);
                    // Ignore one mismatch when the beginning contains a half-width run.
                    let count = v.len().min(4);
                    let loss = v[..count].iter().sum::<f32>() / count as f32;
                    (i, loss)
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))?;
            Some(PoseGuess {
                loss,
                em,
                gain: LEVELS[i],
                baseline,
            })
        })
        .min_by(|a, b| a.loss.total_cmp(&b.loss))
}

impl Calibrated {
    pub(crate) fn find(
        im: &RgbImage,
        base: &Options,
        fonts: &[(usize, Typeface)],
        chars: &[char],
        stop: &AtomicBool,
    ) -> Option<Self> {
        if !matches!(
            base.alphabet.as_str(),
            "auto" | "all" | "mixed" | "zh" | "zh_en"
        ) || base.tone == "manual"
        {
            return None;
        }
        let (face, _) = fonts.iter().find(|(_, f)| f.name == "微软雅黑")?;
        let paragraph = base.rows.len() >= 3;
        if base.rows.len() == 2 {
            return None;
        }
        let mut lines = vec![];
        for &r in &base.rows {
            let opts = paragraph_options(im, base, r);
            if !(10.0..=22.).contains(&r.side)
                || !(3..=5).contains(&opts.grid.block)
                || opts.grid.strength < 0.86
            {
                continue;
            }
            if let Some(band) = band(im, &opts) {
                lines.push(band)
            }
        }
        let mut samples: Vec<_> = lines
            .iter()
            .filter_map(Strip::new)
            .filter(|s| {
                let peak = s.band.samples.iter().map(|v| v.2).fold(0., f32::max);
                !s.underlined
                    && s.cols.len() >= 14
                    && (paragraph || base.alphabet == "mixed" || peak <= 0.43)
            })
            .collect();
        if samples.is_empty() {
            return None;
        }
        samples.sort_by_key(|s| std::cmp::Reverse((margin_marker(s).is_some(), s.h, s.cols.len())));
        let (mut ascii, han): (Vec<_>, Vec<_>) = chars.iter().copied().partition(char::is_ascii);
        if paragraph && matches!(base.alphabet.as_str(), "auto" | "all") {
            ascii.push(' ')
        }
        let all: Vec<_> = ascii.into_iter().chain(han).collect();
        let mut trials = 0;
        let mut found = None;
        for s in samples.iter().take(if paragraph { 2 } else { 1 }) {
            let height = s.h as i32 * s.band.step;
            let skip = if margin_marker(s).is_some() {
                2 * s.band.step
            } else {
                0
            };
            let target = height - 2;
            for offset in [0, -1, 1, -2, 2, 3, 4, -3] {
                let em = target + offset;
                if !(10..=22).contains(&em) || em < 3 * s.band.step {
                    continue;
                }
                if stop.load(Ordering::Relaxed) {
                    return None;
                }
                let bank = render(&all, em, 400, 5)?;
                trials += 5 * (2 * s.band.step - 1) as usize * LEVELS.len();
                if let Some(p) = estimate(s, &bank, skip, stop) {
                    #[cfg(test)]
                    if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
                        println!(
                            "calibration {em} {:.3} {:.4} dy {}",
                            p.gain, p.loss, p.baseline
                        );
                    }
                    if found
                        .as_ref()
                        .is_none_or(|(q, _, _): &(PoseGuess, Bank, i32)| q.loss > p.loss)
                    {
                        found = Some((p, bank, s.band.step))
                    }
                    if p.loss < 0.011 {
                        break;
                    }
                }
            }
            if found.as_ref().is_some_and(|(p, _, _)| p.loss < 0.015) {
                break;
            }
        }
        let (pose, bank, block) = found?;
        if pose.loss > 0.016 || (!paragraph && base.alphabet == "auto" && pose.gain > 0.72) {
            return None;
        }
        let style = Style {
            face: *face,
            family: YAHEI,
            em: pose.em,
            weight: 400,
            dy: 0,
            gain: pose.gain,
        };
        let widths = metrics::design_widths(&bank, style)?;
        Some(Self {
            face: *face,
            bank,
            metrics: widths,
            gain: pose.gain,
            baseline: pose.baseline,
            block,
            paragraph,
            trials,
        })
    }

    pub(crate) fn fit(&self, im: &RgbImage, opts: &Options, stop: &AtomicBool) -> Option<Fit> {
        if opts.grid.block as i32 != self.block
            || opts.grid.strength < 0.85
            || (opts.rows[0].side - self.bank.em as f32).abs() > 5.
        {
            return None;
        }
        let band = band(im, opts)?;
        let mut s = Strip::new(&band)?;
        if s.underlined || stop.load(Ordering::Relaxed) {
            return None;
        }
        let marker = if self.paragraph {
            margin_marker(&s)
        } else {
            None
        };
        if marker.is_some() {
            s.cols.drain(0..2);
            s.left += 2 * self.block
        }
        let dy =
            ((opts.rows[0].side - self.bank.height as f32) / 2.).round() as i32 + self.baseline;
        let style = Style {
            face: self.face,
            em: self.bank.em,
            weight: 400,
            family: YAHEI,
            dy,
            gain: self.gain,
        };
        let m = Matcher {
            bank: &self.bank,
            style,
            strip: &s,
            design: Some(&self.metrics),
        };
        let sol = m.search(6, stop)?;
        let mut fit = m.fit(sol, opts, im, stop)?;
        if let Some(y) = marker
            && self.bank.chars.contains(&'-')
            && fit.report.cells.len() < 64
        {
            let a = band.samples[y * (s.cols.len() + 2)].2;
            let b = band.samples[y * (s.cols.len() + 2) + 1].2;
            let err = ((a - b).abs() / 2.).max(0.001);
            let cell = Cell {
                top: vec![Candidate {
                    ch: '-',
                    error: err,
                }],
                samples: 2 * s.h,
                weak: true,
                blank: false,
            };
            let r = &mut fit.report;
            r.cells.insert(0, cell);
            r.native_widths.insert(0, 2. * self.block as f32);
            r.native_centers
                .insert(0, (s.left - self.block) as f32 - 0.5);
            let first = r.native_centers[0];
            let pitch = (*r.native_centers.last()? - first) / (r.cells.len() - 1) as f32;
            fit.opts.rows[0] = Row {
                x: first,
                pitch,
                count: r.cells.len(),
                ..fit.opts.rows[0]
            };
        }
        #[cfg(test)]
        if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
            println!(
                "calibrated {:.4} dy {dy} {} {:?}",
                fit.loss,
                fit.report.text(),
                fit.report.native_centers
            );
        }
        if !fit.opts.rows[0].valid(im) || fit.loss > if self.paragraph { 0.051 } else { 0.025 } {
            return None;
        }
        Some(fit)
    }
}
