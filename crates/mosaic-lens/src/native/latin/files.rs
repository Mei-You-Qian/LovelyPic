//! File names in Windows Details view. The three ClearType channels carry
//! different edge samples even after averaging a four-pixel square.
use super::*;

fn file_band(im: &RgbImage, opts: &Options) -> Option<(Band, Vec<Column>, usize)> {
    let r = opts.rows[0];
    let b = opts.grid.block as i32;
    if !(2..=9).contains(&b) || opts.tone == "manual" {
        return None;
    }
    let snap = |p: f32, o: u32| o as i32 + ((p - o as f32) / b as f32).round() as i32 * b;
    let left = snap(r.x - (r.pitch - 1.) * 0.5, opts.grid.ox);
    let top = snap(r.y - (r.side - 1.) * 0.5, opts.grid.oy);
    let n = (r.pitch * r.count as f32 / b as f32).round() as i32;
    let h = (r.side / b as f32).round() as i32;
    if !(2..=5).contains(&h) || n < 1 || n * b > 960 || left + b / 2 < 0 || top + b / 2 < 0 {
        return None;
    }
    let right = left + n * b;
    let mut cols = vec![EMPTY; n as usize];
    let mut band = Band {
        left,
        top,
        step: b,
        samples: vec![],
        bg: [255; 3],
        fg: [0; 3],
    };
    let margin = if opts.explorer {
        None
    } else {
        Some(super::band(im, opts)?.bg)
    };
    for i in 0..h {
        let y = top + b / 2 + i * b;
        let pixel = |x: i32| im.get_pixel_checked(x as u32, y as u32).map(|p| p.0);
        // The gap before the date has the exact selection tint, including
        // top/bottom borders. A manual crop instead uses its own margin.
        let bg = margin
            .or_else(|| pixel(right + b + b / 2))
            .or_else(|| pixel(right + b / 2))?;
        let light = opts.tone == "light" || (opts.tone != "dark" && luminance(bg) < 128.);
        let fg = if light { [255; 3] } else { [0; 3] };
        if i == h / 2 {
            band.bg = bg;
            band.fg = fg;
        }
        for (j, col) in cols.iter_mut().enumerate() {
            let p = pixel(left + b / 2 + j as i32 * b)?;
            for c in 0..3 {
                let range = fg[c] as f32 - bg[c] as f32;
                if range.abs() > 20. {
                    col[3 * i as usize + c] = ((p[c] as f32 - bg[c] as f32) / range).clamp(0., 1.);
                }
            }
        }
    }
    Some((band, cols, h as usize * 3))
}

// Lifetime is one solve, so fonts and the base alphabet stay fixed.
#[derive(Default)]
pub(crate) struct FileFaces {
    latin: std::collections::HashMap<(usize, i32), Bank>,
    mixed: Option<Bank>,
    last: Option<Style>,
}

impl FileFaces {
    pub(crate) fn fit(
        &mut self,
        im: &RgbImage,
        opts: &Options,
        fonts: &[(usize, Typeface)],
        chars: &[char],
        stop: &AtomicBool,
    ) -> Option<(Fit, usize)> {
        if !opts.filenames() || stop.load(Ordering::Relaxed) {
            return None;
        }
        let (band, cols, h) = file_band(im, opts)?;
        let strip = Strip {
            band: &band,
            left: band.left,
            top: band.top,
            cols,
            h,
            underlined: false,
        };
        let row = opts.rows[0];
        let ascii: Vec<_> = chars.iter().copied().take_while(char::is_ascii).collect();
        let estimate = if opts.explorer || row.sizing.is_some() {
            row.font_size(opts.size)
        } else {
            // A hand-drawn line may have up to a full spare grid row.
            (row.side * 0.7).max(row.side.min(12.))
        };
        let em = estimate.round().clamp(9., 24.) as i32;
        let mut trials = 0;
        let mut search = |bank: &Bank, style, beam| {
            trials += 1;
            let matcher = Matcher {
                bank,
                style,
                strip: &strip,
                design: None,
            };
            let sol = matcher.search(beam, stop)?;
            if row.count_set() && sol.letters.len() != row.count {
                return None;
            }
            Some((sol.score, style, sol))
        };
        let mut best: Option<(f32, Style, Solution)> = None;
        if let Some(style) = self.last
            && let Some(bank) = self.latin.get(&(style.face, style.em))
        {
            best = search(bank, style, 16);
        }
        if best.as_ref().is_none_or(|t| t.0 > 0.007) {
            let mut probes = vec![];
            for (face, f) in fonts {
                let Some((family, 400)) = family(&f.name) else {
                    continue;
                };
                for size in [em, em - 1, em + 1, em - 2, em + 2] {
                    if stop.load(Ordering::Relaxed) {
                        return None;
                    }
                    if !(8..=26).contains(&size) {
                        continue;
                    }
                    let bank = match self.latin.entry((*face, size)) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::hash_map::Entry::Vacant(e) => {
                            let Some(bank) = render_bank(&ascii, size, 400, 5, family, true) else {
                                continue;
                            };
                            e.insert(bank)
                        }
                    };
                    let center = ((row.side - bank.height as f32) * 0.5).round() as i32;
                    for dy in center - 2..=center + 2 {
                        let style = Style {
                            face: *face,
                            family,
                            em: size,
                            dy,
                            gain: 1.,
                            weight: 400,
                        };
                        if let Some((loss, style, _)) = search(bank, style, 3) {
                            probes.push((loss, style))
                        }
                    }
                    if probes.iter().any(|t| t.0 < 0.005) {
                        break;
                    }
                }
                if probes.iter().any(|t| t.0 < 0.005) {
                    break;
                }
            }
            probes.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, style) in probes.into_iter().take(4) {
                let bank = &self.latin[&(style.face, style.em)];
                if let Some(t) = search(bank, style, 24)
                    && best.as_ref().is_none_or(|v| t.0 < v.0)
                {
                    best = Some(t)
                }
                if best.as_ref().is_some_and(|t| t.0 < 0.005) {
                    break;
                }
            }
        }
        // A full Han bank is relatively expensive. Build it only when the
        // Latin pass leaves unexplained strokes, and share it across rows.
        let mut mixed = false;
        if !stop.load(Ordering::Relaxed)
            && best.as_ref().is_none_or(|t| t.0 > 0.012)
            && let Some((face, _)) = fonts.iter().find(|(_, f)| f.name == "微软雅黑")
        {
            let size = self.last.filter(|s| s.family == YAHEI).map_or(em, |s| s.em);
            if self.mixed.as_ref().is_none_or(|b| b.em != size) {
                self.mixed = render_bank(chars, size, 400, 5, YAHEI, true);
            }
            if let Some(bank) = &self.mixed {
                let center = ((row.side - bank.height as f32) * 0.5).round() as i32;
                let baseline = self.last.map_or(center - 1, |s| s.dy);
                for dy in [baseline, baseline - 1, baseline + 1, center - 2, center + 2] {
                    if stop.load(Ordering::Relaxed) {
                        return None;
                    }
                    let style = Style {
                        face: *face,
                        family: YAHEI,
                        weight: 400,
                        em: size,
                        dy,
                        gain: 1.,
                    };
                    if let Some(t) = search(bank, style, 16)
                        && best.as_ref().is_none_or(|v| t.0 < v.0)
                    {
                        best = Some(t);
                        mixed = true;
                    }
                    if best.as_ref().is_some_and(|t| t.0 < 0.007) {
                        break;
                    }
                }
            }
        }
        let (loss, style, sol) = best?;
        let bank = if mixed {
            self.mixed.as_ref()?
        } else {
            self.latin.get(&(style.face, style.em))?
        };
        let matcher = Matcher {
            bank,
            style,
            strip: &strip,
            design: None,
        };
        let fit = matcher.fit(sol, opts, im, stop)?;
        if loss < 0.009 {
            self.last = Some(style)
        }
        #[cfg(test)]
        if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
            println!(
                "filename {loss:.5} {style:?} {} trials {trials} mixed {mixed}",
                fit.report.text()
            );
        }
        Some((fit, trials))
    }
}
