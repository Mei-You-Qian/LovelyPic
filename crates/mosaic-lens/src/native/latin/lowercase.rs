//! In a long lowercase line, the x-height is dense while ascenders and
//! descenders leave sparse outer rows. Screen on that vertical profile
//! before a large Han alphabet can overfit the two middle samples.
use super::*;

fn profile(strip: &Strip) -> Option<Column> {
    if strip.underlined || !(4..=7).contains(&strip.h) || strip.cols.len() < 18 {
        return None;
    }
    let mut z = EMPTY;
    for col in &strip.cols {
        for (row, v) in z.iter_mut().zip(col) {
            *row += v / strip.cols.len() as f32
        }
    }
    let h = strip.h;
    let body = z[1..h - 1].iter().sum::<f32>() / (h - 2) as f32;
    let sparse =
        |k: usize| strip.cols.iter().filter(|c| c[k] > body * 0.16).count() * 2 <= strip.cols.len();
    if body < 0.06 || z[0].max(z[h - 1]) > 0.31 * body || !sparse(0) || !sparse(h - 1) {
        return None;
    }
    Some(z)
}

// Use a whole alphabet as a reference so the calculation doesn't depend
// on knowing any particular substring. Fit a single contrast multiplier.
fn pose(m: &Matcher<'_>, obs: &Column) -> Option<(f32, Style)> {
    let mut mean = EMPTY;
    let mut width = 0;
    for (id, _) in m
        .bank
        .chars
        .iter()
        .enumerate()
        .filter(|(_, c)| c.is_ascii_lowercase())
    {
        let g = m.glyph(id, 0);
        width += g.advance;
        for col in &g.columns {
            for (v, p) in mean.iter_mut().zip(col) {
                *v += p
            }
        }
    }
    let scale = (m.unit() * m.strip.band.step) as f32 / width as f32;
    let (mut ab, mut aa) = (0., 0.);
    for (a, b) in mean.iter_mut().zip(obs) {
        *a *= scale;
        ab += *a * b;
        aa += *a * *a;
    }
    let gain = ab / aa;
    if !(0.29..=1.30).contains(&gain) {
        return None;
    }
    let cost = mean
        .iter()
        .zip(obs)
        .map(|(a, b)| (gain * a - b).powi(2))
        .sum::<f32>()
        .sqrt();
    Some((cost, Style { gain, ..m.style }))
}

pub(crate) fn latin_line(
    im: &RgbImage,
    base: &Options,
    fonts: &[(usize, Typeface)],
    chars: &[char],
    stop: &AtomicBool,
) -> Option<(Vec<Fit>, usize)> {
    if !matches!(
        base.alphabet.as_str(),
        "auto" | "all" | "english" | "id" | "latin" | "zh_en"
    ) || base.tone == "manual"
        || base.grid.strength < 0.86
        || !(2..=5).contains(&base.grid.block)
        || !(10.0..=25.).contains(&base.rows[0].side)
    {
        return None;
    }
    let band = band(im, base)?;
    let s = Strip::new(&band)?;
    let obs = profile(&s)?;
    let ascii: Vec<_> = chars.iter().copied().filter(char::is_ascii).collect();
    let height = s.h as i32 * band.step;
    let mut poses = vec![];
    let mut trials = 0;
    for (face, f) in fonts {
        let Some((family, weight)) = family(&f.name) else {
            continue;
        };
        for em in (height - 5).max(9)..=height + 2 {
            if stop.load(Ordering::Relaxed) {
                return None;
            }
            let Some(bank) = render_face(&ascii, em, weight, 5, family) else {
                continue;
            };
            let style = Style {
                family,
                weight,
                em,
                face: *face,
                gain: 1.,
                dy: 0,
            };
            let Some(widths) = metrics::design_widths(&bank, style) else {
                continue;
            };
            let center = ((height - bank.height) as f32 * 0.5).round() as i32;
            let best = (center - 3..=center + 3)
                .filter_map(|dy| {
                    trials += 1;
                    pose(
                        &Matcher {
                            strip: &s,
                            bank: &bank,
                            style: Style { dy, ..style },
                            design: Some(&widths),
                        },
                        &obs,
                    )
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((loss, style)) = best
                && loss < 0.055
            {
                poses.push((loss, style, bank, widths))
            }
        }
    }
    poses.sort_by(|a, b| a.0.total_cmp(&b.0));
    poses.truncate(20);
    let jobs: Vec<_> = poses
        .iter()
        .flat_map(|(_, style, bank, design)| {
            [0.95, 1., 1.05, 1.10].into_iter().map(move |g| {
                (
                    Style {
                        gain: style.gain * g,
                        ..*style
                    },
                    bank,
                    design,
                )
            })
        })
        .collect();
    trials += jobs.len();
    let screen = Strip {
        cols: s.cols.iter().take(25).copied().collect(),
        ..s
    };
    let mut choices: Vec<_> = jobs
        .par_iter()
        .filter_map(|&(style, bank, design)| {
            let m = Matcher {
                strip: &screen,
                bank,
                design: Some(design),
                style,
            };
            let sol = m.search(2, stop)?;
            Some((sol.score, style, bank, design))
        })
        .collect();
    choices.sort_by(|a, b| a.0.total_cmp(&b.0));
    choices.truncate(9);
    trials += choices.len();
    let mut fits: Vec<_> = choices
        .par_iter()
        .filter_map(|&(_, style, bank, design)| {
            let m = Matcher {
                strip: &s,
                bank,
                style,
                design: Some(design),
            };
            let sol = m.search(8, stop)?;
            let fit = m.fit(sol, base, im, stop)?;
            #[cfg(test)]
            if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
                println!(
                    "roman {style:?} {:.5} {} {:?}",
                    fit.loss,
                    fit.report.text(),
                    fit.report.native_centers
                )
            }
            (fit.loss < 0.033).then_some(fit)
        })
        .collect();
    // Narrow rounding errors can accumulate over a long identifier. Try a
    // small tracking correction on lowercase-only paths in addition to the
    // unconstrained, case-sensitive fit.
    if !fits.is_empty() && crate::english::enabled(&base.alphabet) && s.cols.len() >= 24 {
        let lowercase: Vec<_> = ascii
            .iter()
            .copied()
            .filter(char::is_ascii_lowercase)
            .collect();
        let mut count = std::collections::HashMap::new();
        let lower: Vec<_> = choices
            .iter()
            .filter_map(|&(_, style, _, _)| {
                let n = count.entry((style.face, style.em)).or_insert(0);
                if *n >= 2 {
                    return None;
                }
                *n += 1;
                let bank = render_face(&lowercase, style.em, style.weight, 5, style.family)?;
                let widths = metrics::design_widths(&bank, style)?;
                Some((style, bank, widths))
            })
            .collect();
        let probes: Vec<_> = lower
            .iter()
            .flat_map(|(style, bank, widths)| {
                [-1, 0, 1]
                    .into_iter()
                    .map(move |dx| (*style, bank, widths, dx))
            })
            .collect();
        trials += probes.len();
        fits.extend(
            probes
                .par_iter()
                .filter_map(|&(style, bank, widths, dx)| {
                    if stop.load(Ordering::Relaxed) {
                        return None;
                    }
                    let adjusted: Vec<_> = widths.iter().map(|x| x + dx).collect();
                    let m = Matcher {
                        strip: &s,
                        bank,
                        style,
                        design: Some(&adjusted),
                    };
                    let sol = m.search(8, stop)?;
                    let fit = m.fit(sol, base, im, stop)?;
                    #[cfg(test)]
                    if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
                        println!(
                            "lower {} {} {dx} {:.3} {:.5} {}",
                            style.face,
                            style.em,
                            style.gain,
                            fit.loss,
                            fit.report.text()
                        );
                    }
                    (fit.loss < 0.033).then_some(fit)
                })
                .collect::<Vec<_>>(),
        );
    }
    fits.sort_by(|a, b| a.loss.total_cmp(&b.loss));
    (!fits.is_empty()).then_some((fits, trials))
}
