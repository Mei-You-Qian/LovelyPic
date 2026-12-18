//! Joint search over font, scale, sampling rule, mosaic period, and (for
//! unboxed single lines) segmentation. No image-specific strings or presets.
mod messages;
use crate::{
    app::Typeface,
    language,
    layout::{self, Grid, Row},
    solver::{self, Mode, Options, Report},
};
use image::RgbImage;
use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};

#[derive(Clone)]
pub struct Fit {
    pub face: usize,
    pub opts: Options,
    pub report: Report,
    pub loss: f32,
}
pub struct Results {
    pub messages: Vec<messages::Message>,
    pub fits: Vec<Fit>,
    pub ideas: Vec<language::Idea>,
    pub fonts: usize,
    pub tests: usize,
    pub sizes: usize,
    pub blocks: usize,
    pub modes: usize,
    pub elapsed: u128,
}
impl Results {
    pub fn summary(&self) -> String {
        if !self.messages.is_empty() {
            return format!(
                "已求解 {} 行 · {} 组参数 · {:.1} 秒",
                self.messages.len(),
                self.tests,
                self.elapsed as f32 / 1000.
            );
        }
        format!(
            "{} 种字体 · {} 个字号 · {} 种块宽 · {} 种采样 · {} 组 · {:.1} 秒",
            self.fonts,
            self.sizes,
            self.blocks,
            self.modes,
            self.tests,
            self.elapsed as f32 / 1000.
        )
    }
}

fn plans(im: &RgbImage, base: &Options, strip: bool) -> Vec<(Options, f32)> {
    let r = base.rows[0];
    let strip = strip && !r.count_set();
    let auto = layout::grid(im, &base.rows, 0);
    let b = auto.block;
    // Many distinct shades across a small strip are stronger evidence of
    // area averaging than a few pixels sampled at the center of each block.
    let soft_strip = strip && b >= 2 && auto.strength > 0.5 && r.side <= 26. && {
        let mut values = HashSet::new();
        let left = (r.x - r.pitch * 0.5).max(0.) as u32;
        let right = ((r.cx(r.count - 1) + r.pitch * 0.5) as u32).min(im.width());
        let top = (r.y - r.side * 0.5).max(0.) as u32;
        let bottom = ((r.y + r.side * 0.5) as u32).min(im.height());
        for y in (top..bottom).step_by(b as usize) {
            for x in (left..right).step_by(b as usize) {
                let rgb = im.get_pixel(x, y).0;
                values.insert((rgb[0] as u16 + rgb[1] as u16 + rgb[2] as u16) / 3);
            }
        }
        values.len() >= 30
    };
    let mut grids = vec![auto];
    if base.grid.block != b || base.grid.ox != auto.ox || base.grid.oy != auto.oy {
        let mut grid = base.grid;
        grid.strength = if grid.ox == auto.ox && grid.oy == auto.oy && grid.block == b {
            auto.strength
        } else if grid.block == b {
            0.85 * auto.strength
        } else {
            layout::grid(im, &base.rows, grid.block).strength
        };
        grids.push(grid);
    }
    for block in [
        b.saturating_sub(1).max(1),
        (b + 1).min(64),
        if b <= 2 { 3 } else { b / 2 },
    ] {
        if !grids.iter().any(|g| g.block == block) && block as f32 <= r.side * 0.65 {
            grids.push(layout::grid(im, &base.rows, block));
        }
    }
    let mut out = vec![];
    let mut seen = HashSet::new();
    let modes = [Mode::Average, Mode::Center, Mode::Corner];
    let mut trial = |row: Row, grid: Grid, mode: Mode, em: f32, dx: f32, dy: f32| {
        if !(5.0..=220.0).contains(&em) || !row.valid(im) {
            return;
        }
        let size = (em * 10.).round() / 10.;
        let dx = dx.clamp(-100., 100.);
        let dy = dy.clamp(-100., 100.);
        let key = (
            row.count,
            row.pitch.to_bits(),
            grid.block,
            grid.ox,
            grid.oy,
            mode as u8,
            size.to_bits(),
            dx.to_bits(),
            dy.to_bits(),
        );
        if !seen.insert(key) {
            return;
        }
        let mut p = base.clone();
        p.size = size;
        p.mode = mode;
        p.grid = grid;
        p.rows[0] = row;
        if p.rows.len() == 1 && row.sizing.is_some() {
            p.rows[0].set_size(size);
        }
        p.dx = dx;
        p.dy = dy;
        let mut reg = if soft_strip && mode != Mode::Average {
            0.028
        } else {
            0.0
        };
        if auto.strength > 0.15 {
            reg += 0.16 * ((auto.strength - grid.strength) / auto.strength).clamp(0., 1.);
        } else if grid.block != b {
            reg += 0.025;
        }
        // Sparse grids can otherwise win just by ignoring most of the ink.
        let samples = row.side.min(size) * row.pitch.min(size) / (grid.block * grid.block) as f32;
        if samples < 6. {
            reg += 0.014 * (6. - samples)
        }
        if strip {
            reg += 0.035 * (row.pitch / row.side - 1.).abs() + 0.05 * (size / row.pitch - 1.).abs();
        }
        reg += 0.001 * ((dx - base.dx).abs() + (dy - base.dy).abs());
        out.push((p, reg));
    };
    trial(r, base.grid, base.mode, base.size, base.dx, base.dy);
    for (gi, &grid) in grids.iter().enumerate() {
        for mode in modes {
            for em in [base.size, 0.607 * r.side, r.side * 0.92] {
                trial(r, grid, mode, em, base.dx, base.dy);
            }
            if gi > 0 {
                continue;
            }
            if !strip {
                for em in [
                    base.size * 0.8,
                    base.size * 0.91,
                    base.size * 1.09,
                    base.size * 1.2,
                    r.side * 0.51,
                    r.side * 0.73,
                    r.side * 0.83,
                    r.pitch,
                    r.side,
                ] {
                    trial(r, grid, mode, em, base.dx, base.dy);
                }
                for dy in [-0.65, 0.65] {
                    trial(r, grid, mode, base.size, base.dx, base.dy + dy);
                }
            } else {
                let span = r.pitch * r.count as f32;
                let midpoint = r.x + r.pitch * (r.count - 1) as f32 * 0.5;
                for count in r.count.saturating_sub(2).max(1)..=(r.count + 2).min(64) {
                    let p = span / count as f32;
                    if !(0.60..=1.54).contains(&(p / r.side)) {
                        continue;
                    }
                    for pitch in [p, p.round()] {
                        if (pitch * count as f32 - span).abs() > grid.block as f32 {
                            continue;
                        }
                        let row = Row {
                            count,
                            x: midpoint - pitch * (count - 1) as f32 * 0.5,
                            pitch,
                            ..r
                        };
                        for em in [pitch, pitch - 0.6, pitch + 0.6] {
                            trial(row, grid, mode, em, base.dx, base.dy);
                            if mode == Mode::Average || em == pitch {
                                for dy in [-0.6, 0.6] {
                                    trial(row, grid, mode, em, base.dx, base.dy + dy);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    out
}
#[test]
fn search_keeps_explicit_count_and_varies_the_adjusted_size() {
    let im = RgbImage::new(220, 28);
    let r = Row {
        sizing: None,
        x: 16.5,
        y: 13.5,
        pitch: 18.,
        side: 20.,
        count: 10,
    };
    let mut o = Options {
        rows: vec![r],
        size: 18.,
        ..Default::default()
    };
    assert!(
        plans(&im, &o, true)
            .iter()
            .any(|(p, _)| p.rows[0].count != 10)
    );
    o.rows[0] = r.with_count(12, o.size, true);
    o.size = o.rows[0].font_size(o.size);
    let variants = plans(&im, &o, true);
    assert_eq!(variants[0].0.size, 15.);
    assert!(variants.iter().any(|(p, _)| p.size != 15.));
    for (p, _) in variants {
        assert_eq!(p.rows[0].count, 12);
        assert!(p.rows[0].count_set());
        assert!((p.rows[0].font_size(o.size) - p.size).abs() < 0.001);
    }
}

struct Trial {
    index: usize,
    face: usize,
    covered: usize,
    cost: f32,
}

pub fn run(
    im: &RgbImage,
    base: &Options,
    fonts: &[(usize, Typeface)],
    strip: bool,
    hint: &str,
    stop: &AtomicBool,
    progress: &AtomicUsize,
) -> Result<Results, String> {
    if base.rows.is_empty()
        || base.rows.len() > 16
        || base.rows.iter().any(|r| !r.valid(im))
        || base.rows.iter().map(|r| r.count).sum::<usize>() > crate::layout::MAX_CELLS
    {
        return Err("请先核对选区与字数".into());
    }
    if strip && base.rows.len() > 1 {
        return messages::solve(im, base, fonts, hint, stop, progress);
    }
    let start = Instant::now();
    let chars = solver::alphabet(base)?;
    #[cfg(windows)]
    let (mut text, text_tests) = if strip && base.rows.len() == 1 {
        if base.filenames() {
            if let Some((fit, trials)) =
                crate::native::FileFaces::default().fit(im, base, fonts, &chars, stop)
            {
                (vec![fit], trials)
            } else {
                (vec![], 0)
            }
        } else if let Some(lines) = crate::native::latin_line(im, base, fonts, &chars, stop) {
            lines
        } else if let Some(cal) = crate::native::Calibrated::find(im, base, fonts, &chars, stop)
            && let Some(fit) = cal.fit(im, base, stop)
        {
            (vec![fit], cal.trials)
        } else {
            let (mut native, mut tests) =
                crate::native::extra(im, base, fonts, &chars, stop, progress);
            if !native.first().is_some_and(crate::native::reliable) {
                let (variable, trials) =
                    crate::native::proportional(im, base, fonts, &chars, stop, progress);
                tests += trials;
                native.extend(variable);
                native.sort_by(|a, b| a.loss.total_cmp(&b.loss));
            }
            (native, tests)
        }
    } else {
        (vec![], 0)
    };
    #[cfg(not(windows))]
    let (mut text, text_tests) = (vec![], 0);
    if base.rows.len() == 1 {
        let row = base.rows[0];
        if row.count_set() {
            text.retain(|f| f.report.cells.len() == row.count);
        }
        if row.sizing.is_some() {
            for fit in &mut text {
                fit.opts.rows[0].set_size(fit.opts.size);
            }
        }
    }
    if stop.load(Ordering::Relaxed) {
        return Err("已停止匹配".into());
    }
    #[cfg(windows)]
    let strong = text.first().is_some_and(crate::native::reliable);
    #[cfg(not(windows))]
    let strong = false;
    if strong
        || text.first().is_some_and(|f: &Fit| {
            !f.report.native_widths.is_empty()
                && (f.loss < 0.045 || (f.opts.grid.block >= 6 && f.opts.grid.strength > 0.45))
        })
    {
        let best = text[0].loss;
        text.retain(|f| (strong || !f.report.native_widths.is_empty()) && f.loss <= best + 0.009);
        text.truncate(7);
        let ideas = language::rank(&text, hint, stop)?;
        progress.store(100, Ordering::Relaxed);
        return Ok(Results {
            messages: vec![],
            fonts: text.iter().map(|f| f.face).collect::<HashSet<_>>().len(),
            sizes: text
                .iter()
                .map(|f| f.opts.size.to_bits())
                .collect::<HashSet<_>>()
                .len(),
            blocks: 1,
            modes: 1,
            tests: text_tests,
            elapsed: start.elapsed().as_millis(),
            fits: text,
            ideas,
        });
    }
    let (plans, penalty): (Vec<_>, Vec<_>) = plans(im, base, strip && base.rows.len() == 1)
        .into_iter()
        .unzip();
    let from = progress.load(Ordering::Relaxed).min(70);
    let mut trials = vec![];
    let check = || {
        if stop.load(Ordering::Relaxed) {
            Err("已停止匹配".to_string())
        } else {
            Ok(())
        }
    };
    for (j, (id, f)) in fonts.iter().enumerate() {
        check()?;
        progress.store(from + (83 - from) * j / fonts.len(), Ordering::Relaxed);
        let Ok(data) = f.load() else { continue };
        let Ok((covered, costs)) = solver::screen(im, &plans, &chars, &data, stop) else {
            continue;
        };
        for (index, loss) in costs.into_iter().enumerate() {
            if loss.is_finite() {
                trials.push(Trial {
                    face: *id,
                    covered,
                    index,
                    cost: loss + penalty[index],
                });
            }
        }
    }
    check()?;
    let coverage = trials
        .iter()
        .map(|x| x.covered)
        .max()
        .ok_or("没有可比较的样本，请检查字库、颜色、选区与马赛克网格")?;
    trials.retain(|x| x.covered * 100 >= coverage * 95);
    let compared = trials.iter().map(|x| x.face).collect::<HashSet<_>>().len();
    let sizes = trials
        .iter()
        .map(|x| plans[x.index].size.to_bits())
        .collect::<HashSet<_>>()
        .len();
    let blocks = trials
        .iter()
        .map(|x| plans[x.index].grid.block)
        .collect::<HashSet<_>>()
        .len();
    let modes = trials
        .iter()
        .map(|x| plans[x.index].mode as u8)
        .collect::<HashSet<_>>()
        .len();
    trials.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    let mut tests = trials.len();
    // Keep several settings from the best face plus strong alternative fonts.
    let mut cuts = Vec::new();
    for t in &trials {
        if cuts.len() >= 7 {
            break;
        }
        if cuts.iter().filter(|u: &&&Trial| u.face == t.face).count() >= 3 {
            continue;
        }
        cuts.push(t);
    }
    let mut fits = Vec::new();
    let mut last_error = "没有有效的比对结果".to_string();
    for (num, t) in cuts.iter().enumerate() {
        check()?;
        progress.store(83 + 13 * num / cuts.len(), Ordering::Relaxed);
        let Some((_, file)) = fonts.iter().find(|(i, _)| *i == t.face) else {
            continue;
        };
        let opts = plans[t.index].clone();
        let report = match file
            .load()
            .and_then(|data| solver::solve(im, &opts, &data, stop))
        {
            Ok(x) => x,
            Err(e) => {
                last_error = e;
                continue;
            }
        };
        let loss = (report
            .cells
            .iter()
            .map(|c| c.top.first().map_or(0.09, |t| t.error.powi(2)))
            .sum::<f32>()
            / report.cells.len() as f32)
            .sqrt();
        let loss = 0.9 * (loss + penalty[t.index]) + 0.1 * t.cost;
        #[cfg(test)]
        if std::env::var_os("MATCH_DIAGNOSTICS").is_some() {
            println!(
                "face {} {:?} size {:.1} block {} dy {:.2} pitch {:.2} loss {:.4}  {}",
                file.name,
                opts.mode,
                opts.size,
                opts.grid.block,
                opts.dy,
                opts.rows[0].pitch,
                loss,
                report.text()
            );
            if fits.is_empty() {
                for c in &report.cells {
                    println!(
                        "{}",
                        c.top
                            .iter()
                            .map(|a| format!("{} {:.3}", a.ch, a.error))
                            .collect::<Vec<_>>()
                            .join(" ")
                    )
                }
            }
        }
        fits.push(Fit {
            face: t.face,
            opts,
            report,
            loss,
        });
    }
    check()?;
    progress.store(96, Ordering::Relaxed);
    tests += text_tests;
    fits.append(&mut text);
    check()?;
    if fits.is_empty() {
        return Err(last_error);
    }
    fits.sort_by(|a, b| a.loss.total_cmp(&b.loss));
    fits.truncate(7);
    progress.store(98, Ordering::Relaxed);
    let ideas = language::rank(&fits, hint, stop)?;
    check()?;
    let mut results = Results {
        messages: vec![],
        fits,
        ideas,
        fonts: compared,
        tests,
        sizes,
        blocks,
        modes,
        elapsed: 0,
    };
    results.elapsed = start.elapsed().as_millis();
    progress.store(100, Ordering::Relaxed);
    Ok(results)
}
