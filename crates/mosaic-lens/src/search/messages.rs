//! Each detected message has its own grid, palette, spacing and candidates.
//! Keep rows independent during language scoring. Concatenate cells only
//! after ranking to preserve the global indexing used by the UI and AI.
use super::*;

pub struct Message {
    pub opts: Options,
    pub face: usize,
    pub ideas: Vec<language::Idea>,
    pub native: bool,
}

fn best_fit(
    im: &RgbImage,
    opts: &Options,
    fonts: &[(usize, Typeface)],
    stop: &AtomicBool,
) -> Result<(Fit, usize), String> {
    let progress = AtomicUsize::new(0);
    let mut r = super::run(im, opts, fonts, true, "", stop, &progress)?;
    let index = r.ideas[0].fit;
    Ok((r.fits.swap_remove(index), r.tests))
}

pub(super) fn solve(
    im: &RgbImage,
    base: &Options,
    fonts: &[(usize, Typeface)],
    hint: &str,
    stop: &AtomicBool,
    progress: &AtomicUsize,
) -> Result<Results, String> {
    let start = Instant::now();
    let chars = solver::alphabet(base)?;
    let mut outputs = Vec::with_capacity(base.rows.len());
    let mut tests = 0;
    #[cfg(windows)]
    let mut previous = None::<crate::native::RepeatedFace>;
    #[cfg(windows)]
    let mut files = crate::native::FileFaces::default();
    #[cfg(windows)]
    let calibration = if base.filenames() {
        None
    } else {
        crate::native::Calibrated::find(im, base, fonts, &chars, stop)
    };
    #[cfg(windows)]
    if let Some(c) = &calibration {
        tests += c.trials
    }
    for (i, &row) in base.rows.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err("已停止匹配".into());
        }
        progress.store(1 + i * 94 / base.rows.len(), Ordering::Relaxed);
        let mut opts = base.clone();
        opts.rows = vec![row];
        if !base.explorer {
            opts.grid = layout::grid(im, &opts.rows, 0);
        }
        opts.size = row.font_size(row.pitch);
        #[cfg(windows)]
        let fast = if base.filenames() {
            files.fit(im, &opts, fonts, &chars, stop)
        } else {
            calibration
                .as_ref()
                .and_then(|cal| cal.fit(im, &opts, stop))
                .map(|fit| (fit, 1))
                .or_else(|| {
                    previous
                        .as_ref()
                        .and_then(|prev| prev.try_row(im, &opts, stop))
                })
        };
        #[cfg(not(windows))]
        let fast = None;
        let (mut fit, trials) = if let Some(good) =
            fast.filter(|(f, _)| !row.count_set() || f.report.cells.len() == row.count)
        {
            good
        } else {
            let result =
                best_fit(im, &opts, fonts, stop).map_err(|e| format!("第 {} 行 · {e}", i + 1))?;
            #[cfg(windows)]
            if i + 1 < base.rows.len() {
                previous = crate::native::RepeatedFace::new(&result.0, fonts, &chars)
            }
            result
        };
        fit.opts.rows[0].set_size(fit.opts.size);
        tests += trials;
        outputs.push(fit)
    }
    let total: usize = outputs.iter().map(|f| f.report.cells.len()).sum();
    if total > crate::layout::MAX_CELLS {
        return Err("分行后超过 512 字，请分两次选择文字行".into());
    }
    let mut joined = outputs[0].clone();
    let mut messages = vec![];
    let mut text = String::new();
    let mut squared = 0.;
    let mut changes = 0;
    let mut offset = 0;
    let pattern: Vec<_> = hint.chars().filter(|c| !c.is_whitespace()).collect();
    let use_pattern = pattern.len() == total && hint.contains(['?', '？']);
    joined.opts.rows.clear();
    joined.report.native_centers.clear();
    joined.report.native_widths.clear();
    let variable = outputs.iter().any(|f| !f.report.native_widths.is_empty());
    joined.report.cells.clear();
    joined.report.colors.clear();
    joined.loss = 0.;
    for mut f in outputs {
        let row = f.opts.rows[0];
        let n = row.count;
        let clue = if use_pattern {
            pattern[offset..offset + n].iter().collect::<String>()
        } else {
            hint.to_owned()
        };
        let ideas = language::rank(std::slice::from_ref(&f), &clue, stop)?;
        let a = &ideas[0];
        text.push_str(&a.text);
        changes += a.changes;
        squared += a.error.powi(2) * n as f32;
        let native = !f.report.native_centers.is_empty();
        if native {
            joined
                .report
                .native_centers
                .append(&mut f.report.native_centers)
        } else {
            joined
                .report
                .native_centers
                .extend((0..n).map(|k| row.cx(k)))
        }
        if variable {
            if f.report.native_widths.is_empty() {
                joined
                    .report
                    .native_widths
                    .extend(std::iter::repeat_n(row.pitch.min(row.side), n))
            } else {
                joined
                    .report
                    .native_widths
                    .append(&mut f.report.native_widths)
            }
        }
        joined.report.cells.append(&mut f.report.cells);
        joined.report.colors.append(&mut f.report.colors);
        joined.report.chroma |= f.report.chroma;
        joined.report.tested = joined.report.tested.min(f.report.tested);
        joined.report.skipped = joined.report.skipped.max(f.report.skipped);
        joined.opts.rows.push(row);
        joined.loss += f.loss * n as f32;
        messages.push(Message {
            opts: f.opts,
            face: f.face,
            ideas,
            native,
        });
        offset += n;
    }
    joined.loss /= total as f32;
    let answer = language::Idea {
        text,
        evidence: format!("逐行匹配 {} 行", messages.len()),
        error: (squared / total as f32).sqrt(),
        changes,
        fit: 0,
        score: 0.,
    };
    let elapsed = start.elapsed().as_millis();
    joined.report.ms = elapsed;
    progress.store(100, Ordering::Relaxed);
    Ok(Results {
        fits: vec![joined],
        ideas: vec![answer],
        fonts: messages
            .iter()
            .map(|m| m.face)
            .collect::<HashSet<_>>()
            .len(),
        sizes: messages
            .iter()
            .map(|m| m.opts.size.to_bits())
            .collect::<HashSet<_>>()
            .len(),
        blocks: messages
            .iter()
            .map(|m| m.opts.grid.block)
            .collect::<HashSet<_>>()
            .len(),
        modes: messages
            .iter()
            .map(|m| m.opts.mode as u8)
            .collect::<HashSet<_>>()
            .len(),
        tests,
        elapsed,
        messages,
    })
}
