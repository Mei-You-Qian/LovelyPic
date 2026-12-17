//! Reconstruct one standard QR symbol. Only the sampled grid is edited.
//! A successful result has passed error correction and a fresh image decode.

use super::{
    raw_hit, to_decoded, to_gray, valid_image, BarcodeSource, Gray, Map, QrFinderRepair,
    QrRepairMode, RgbaImageBuffer, REPAIR_MODULE_PX,
};
use crate::qr::MAX_SIDE;
use qrcode::{
    bits::Bits,
    canvas::{Canvas, MaskPattern, Module},
    ec::{construct_codewords, create_error_correction_code},
    Color, EcLevel, Version,
};
use rxing::{
    common::{BitMatrix, HybridBinarizer},
    qrcode::{
        common::ErrorCorrectionLevel,
        decoder::{qrcode_decoder, BitMatrixParser, DataBlock},
        QRCodeReader,
    },
    BinaryBitmap, Luma8Source, Reader,
};
use std::panic::{catch_unwind, AssertUnwindSafe};

const QUIET: usize = 4;
const MAX_GRIDS: usize = 24;
// One detector pass and MAX_GRIDS samples per polarity, followed by at most
// 32 alternate formats when both copies of the format information are lost.
const PASSES: usize = MAX_GRIDS + 1;
const TOTAL: usize = 2 * PASSES + 32;
const MASKS: [MaskPattern; 8] = [
    MaskPattern::Checkerboard,
    MaskPattern::HorizontalLines,
    MaskPattern::VerticalLines,
    MaskPattern::DiagonalLines,
    MaskPattern::LargeCheckerboard,
    MaskPattern::Fields,
    MaskPattern::Diamonds,
    MaskPattern::Meadow,
];

impl QrFinderRepair {
    /// Render a separate preview. The saved image always stays monochrome.
    pub fn marked_preview(&self) -> RgbaImageBuffer {
        let mut marked = self.image.clone();
        let size = REPAIR_MODULE_PX;
        for &(x, y) in &self.changed_modules {
            let left = (x as u32 + QUIET as u32) * size;
            let top = (y as u32 + QUIET as u32) * size;
            let color = match self.image.get_pixel(left, top) {
                Some([0, ..]) => [0x18, 0x62, 0xd9, 255],
                Some(_) => [0xff, 0xbb, 0x4e, 255],
                None => continue,
            };
            for row in top..top + size {
                for col in left..left + size {
                    marked.set_pixel(col, row, color);
                }
            }
        }
        marked
    }
}

/// Attempt repair on a single QR. An empty decoder result means preview only.
pub fn repair_qr_finder_patterns(image: &RgbaImageBuffer) -> Option<QrFinderRepair> {
    repair_qr_with_progress(image, |_, _| true).ok().flatten()
}

/// The callback can cancel before each grid or format trial. Neither the source
/// image nor decoded payload bytes are used as a destination for drawing.
pub fn repair_qr_with_progress(
    image: &RgbaImageBuffer,
    mut progress: impl FnMut(usize, usize) -> bool,
) -> Result<Option<QrFinderRepair>, String> {
    if !valid_image(image) {
        return Ok(None);
    }
    let mut report = |done| {
        if progress(done, TOTAL) {
            Ok(())
        } else {
            Err("Cancelled".to_owned())
        }
    };
    report(0)?;
    let result = search(image, &mut report)?;
    report(TOTAL)?;
    Ok(result)
}

fn search(
    image: &RgbaImageBuffer,
    report: &mut impl FnMut(usize) -> Result<(), String>,
) -> Result<Option<QrFinderRepair>, String> {
    let scale = (image.width.max(image.height) as f32 / MAX_SIDE as f32).max(1.);
    let mut gray = if scale > 1. {
        to_gray(&crate::downscale_rgba_fast(image, MAX_SIDE))
    } else {
        to_gray(image)
    };
    if gray.data.iter().all(|&v| v == gray.data[0]) {
        return Ok(None);
    }
    let mut best: Option<(i32, Grid)> = None;
    let mut detector = quircs::Quirc::default();
    for polarity in 0..2 {
        if polarity == 1 {
            report(PASSES)?;
            for p in &mut gray.data {
                *p = 255 - *p;
            }
        }
        // Intact locators allow the normal detector to rectify a perspective view,
        // even when decoding the data area would fail.
        if gray.w.min(gray.h) >= 21 {
            let mut found = detector
                .identify(gray.w as usize, gray.h as usize, &gray.data)
                .flatten();
            if let Some(code) = found.next() {
                if found.next().is_some() {
                    return Err("Multiple QR codes".into());
                }
                if let Some(grid) = Grid::detected(&code, scale) {
                    if let Some(repair) = grid.recover(None) {
                        return Ok(Some(repair));
                    }
                    best = Some((10000, grid));
                }
            }
        }
        let (w, h, bits) = binarize(&gray, otsu_threshold(&gray));
        let Some(bounds) = dark_bbox(&bits, w, h) else {
            continue;
        };
        let (left, top, width, height) = bounds;
        if width.min(height) < 7 || width.max(height) * 4 > width.min(height) * 5 {
            continue;
        }
        let Some(pitch) = estimate_pitch(&bits, w, bounds) else {
            continue;
        };
        for (i, guess) in candidates(width, height, pitch)
            .into_iter()
            .take(MAX_GRIDS)
            .enumerate()
        {
            report(polarity * PASSES + 1 + i)?;
            let Some(mut grid) = guess.sample(&bits, w, left, top, scale) else {
                continue;
            };
            // With a completely cropped border no locator or timing cells
            // survive. Only offer a frame for a well-aligned pixel grid.
            if matches!(guess.mode, QrRepairMode::Framed { .. })
                && guess.pitch_x == pitch
                && guess.pitch_y == pitch
                && best.is_none()
            {
                best = Some((1, grid.clone()));
            }
            // Try the four orientations before redrawing any corner. A misplaced
            // finder would otherwise erase data in the original bottom right.
            for _ in 0..4 {
                let evidence = grid.evidence();
                if evidence > 0 || guess.cost <= 10. {
                    if let Some(repair) = grid.recover(None) {
                        return Ok(Some(repair));
                    }
                }
                let score = evidence - guess.cost.round() as i32;
                if score > 0 && best.as_ref().is_none_or(|(old, _)| score > *old) {
                    best = Some((score, grid.clone()));
                }
                grid.rotate();
            }
        }
    }
    let Some((_, grid)) = best else {
        return Ok(None);
    };
    // A torn corner can remove BOTH copies of the format information. Only
    // accept an alternate level/mask if the surviving data passes RS and rescan.
    for (i, level) in [EcLevel::M, EcLevel::L, EcLevel::Q, EcLevel::H]
        .into_iter()
        .enumerate()
    {
        for (j, mask) in MASKS.into_iter().enumerate() {
            report(2 * PASSES + i * 8 + j)?;
            if let Some(repair) = grid.recover(Some((level, mask))) {
                return Ok(Some(repair));
            }
        }
    }
    // Never put a guessed format or any guessed data in the fallback image.
    Ok(Some(grid.render(&grid.patterns(None), false)))
}

#[derive(Clone)]
struct Grid {
    cells: Vec<u8>,
    side: usize,
    pitch: f32,
    mode: QrRepairMode,
}

impl Grid {
    fn detected(code: &quircs::Code, scale: f32) -> Option<Self> {
        let side = usize::try_from(code.size).ok()?;
        if !(21..=177).contains(&side) || side % 4 != 1 {
            return None;
        }
        let a = code.corners[0];
        let b = code.corners[1];
        let pitch = (b.x as f32 - a.x as f32).hypot(b.y as f32 - a.y as f32) / side as f32;
        Some(Self {
            cells: (0..side * side)
                .map(|i| (code.cell_bitmap[i / 8] >> (i % 8)) & 1)
                .collect(),
            side,
            pitch: pitch * scale,
            mode: QrRepairMode::Rectified,
        })
    }

    fn version(&self) -> Version {
        Version::Normal(((self.side - 17) / 4) as i16)
    }

    fn rotate(&mut self) {
        let n = self.side;
        let old = self.cells.clone();
        for y in 0..n {
            for x in 0..n {
                self.cells[x * n + n - 1 - y] = old[y * n + x];
            }
        }
    }

    // Preserve masked data and the two observed format strips. All other
    // functional patterns (including alignment, timing and version) are fixed.
    fn patterns(&self, format: Option<(EcLevel, MaskPattern)>) -> Vec<u8> {
        let mut canvas = Canvas::new(self.version(), format.map_or(EcLevel::M, |v| v.0));
        canvas.draw_all_functional_patterns();
        let n = self.side as i16;
        for y in 0..n {
            for x in 0..n {
                let strip = (y == 8 && x != 6 && (x <= 8 || x >= n - 8))
                    || (x == 8 && y != 6 && (y <= 8 || y >= n - 7));
                if canvas.get(x, y) == Module::Empty || (strip && format.is_none()) {
                    let bit = self.cells[y as usize * self.side + x as usize];
                    canvas.put(x, y, if bit == 1 { Color::Dark } else { Color::Light });
                }
            }
        }
        if let Some((_, mask)) = format {
            canvas.apply_mask(mask);
        }
        bits_of(canvas)
    }

    // Backgrounds must not produce a plausible-looking QR just because they
    // are square. Require a surviving finder or strong timing/edge evidence.
    fn evidence(&self) -> i32 {
        let n = self.side;
        let mut anchors = 0;
        let mut missing = 0;
        for (x, y) in [(0, 0), (n - 7, 0), (0, n - 7)] {
            let mut errors = 0;
            let mut ink = 0;
            for j in 0..7 {
                for i in 0..7 {
                    let expected = i == 0
                        || j == 0
                        || i == 6
                        || j == 6
                        || ((2..5).contains(&i) && (2..5).contains(&j));
                    let value = self.cells[(y + j) * n + x + i];
                    errors += i32::from(value != u8::from(expected));
                    ink += i32::from(value);
                }
            }
            if errors <= 8 {
                anchors += 1;
            }
            if ink <= 3 || ink >= 46 {
                missing += 1;
            }
        }
        // Tears can include the format strips and both ends of the timing
        // lines. Check the remaining interior even for the smallest symbol.
        let edge = if missing == 3 { 9 } else { 8 };
        let mut timing = 0;
        for i in edge..n - edge {
            for bit in [self.cells[6 * n + i], self.cells[i * n + 6]] {
                timing += if bit == u8::from(i % 2 == 0) { 1 } else { -1 };
            }
        }
        let timing = 100 * timing / (2 * (n - 2 * edge) as i32);
        if anchors == 0 && (missing != 3 || timing < 45) {
            return 0;
        }
        140 * anchors + 20 * missing + timing
    }

    fn recover(&self, format: Option<(EcLevel, MaskPattern)>) -> Option<QrFinderRepair> {
        let cells = self.patterns(format);
        catch_unwind(AssertUnwindSafe(|| self.correct(&cells, format.is_some()))).ok()?
    }

    fn correct(&self, bits: &[u8], try_erasures: bool) -> Option<QrFinderRepair> {
        let n = self.side as u32;
        let mut matrix = BitMatrix::new(n, n).ok()?;
        for (i, &v) in bits.iter().enumerate() {
            if v != 0 {
                matrix.set(i as u32 % n, i as u32 / n);
            }
        }
        let result = match qrcode_decoder::decode_bitmatrix(&matrix) {
            Ok(result) => result,
            Err(_) if try_erasures => {
                fill_erasures(&mut matrix, &erased_cells(self))?;
                qrcode_decoder::decode_bitmatrix(&matrix).ok()?
            }
            Err(_) => return None,
        };
        let raw = result.getRawBytes();
        if raw.first().is_none_or(|b| b >> 4 == 0) {
            return None;
        }
        let mut parser = BitMatrixParser::new(matrix).ok()?;
        parser.setMirror(result.getOther().is_some());
        let info = parser.readFormatInformation().ok()?;
        let level = match info.getErrorCorrectionLevel() {
            ErrorCorrectionLevel::L => EcLevel::L,
            ErrorCorrectionLevel::M => EcLevel::M,
            ErrorCorrectionLevel::Q => EcLevel::Q,
            ErrorCorrectionLevel::H => EcLevel::H,
            _ => return None,
        };
        let mask = MASKS.get(info.getDataMask() as usize)?;
        let version = self.version();
        if Bits::new(version).max_len(level).ok()? != raw.len() * 8 {
            return None;
        }
        // rxing exposes the corrected data codewords, including encoding modes,
        // ECI and padding. Rebuild parity from these, never from display text.
        let (data, parity) = construct_codewords(raw, version, level).ok()?;
        let mut canvas = Canvas::new(version, level);
        canvas.draw_all_functional_patterns();
        canvas.draw_data(&data, &parity);
        canvas.apply_mask(*mask);
        let mut repair = self.render(&bits_of(canvas), result.getOther().is_some());
        // Use the same QR reader for the independent pixel pass. The multi-
        // format reader can return payload bytes instead of data codewords.
        let gray = to_gray(&repair.image);
        let source = Luma8Source::new_with_slice(&gray.data, gray.w, gray.h).ok()?;
        let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
        let check = QRCodeReader.decode(&mut bitmap).ok()?;
        if check.getRawBytes() != raw {
            return None;
        }
        repair.decoded.push(to_decoded(
            raw_hit(&check),
            &Map::IDENTITY,
            BarcodeSource::Pixels,
        ));
        Some(repair)
    }

    fn render(&self, cells: &[u8], mirrored: bool) -> QrFinderRepair {
        let n = self.side;
        let span = n + 2 * QUIET;
        let mut padded = vec![0; span * span];
        let mut changed_modules = Vec::new();
        for (i, &bit) in cells.iter().enumerate() {
            let (x, y) = (i % n, i / n);
            padded[(y + QUIET) * span + x + QUIET] = bit;
            if self.cells[if mirrored { x * n + y } else { i }] != bit {
                changed_modules.push((x as u8, y as u8));
            }
        }
        QrFinderRepair {
            image: render_bits_as_rgba(&padded, span as u32, span as u32),
            module_px: self.pitch,
            version: ((n - 17) / 4) as u8,
            mode: self.mode,
            changed_modules,
            decoded: vec![],
        }
    }
}

// A missing 9x9 corner includes up to eight data cells beyond the finder,
// separator and format bits. Treat these cells as known erasures, so a small
// symbol can still be recovered even when many different bytes were touched.
fn erased_cells(grid: &Grid) -> Vec<(u32, u32)> {
    let n = grid.side;
    let mut cells = Vec::new();
    for (x, y) in [(n - 9, 0), (0, n - 9)] {
        let shade = grid.cells[y * n + x];
        if (y..y + 9).all(|row| {
            grid.cells[row * n + x..row * n + x + 9]
                .iter()
                .all(|&b| b == shade)
        }) {
            for i in (0..9).filter(|&i| i != 6) {
                let (col, row) = if x == 0 { (i, y) } else { (x, i) };
                cells.push((col as u32, row as u32));
            }
        }
    }
    cells
}

// Compare the observed parity with parity computed from the observed data
// for each deinterleaved Reed–Solomon block. All zeroes means an exact match.
fn parity_residual(matrix: BitMatrix) -> Option<Vec<u8>> {
    let mut parser = BitMatrixParser::new(matrix).ok()?;
    let version = parser.readVersion().ok()?;
    let level = parser
        .readFormatInformation()
        .ok()?
        .getErrorCorrectionLevel();
    let bytes = parser.readCodewords().ok()?;
    let blocks = DataBlock::getDataBlocks(&bytes, version, level).ok()?;
    let mut residual = Vec::new();
    for block in blocks {
        let (data, parity) = block
            .getCodewords()
            .split_at(block.getNumDataCodewords() as usize);
        let predicted = create_error_correction_code(data, parity.len());
        residual.extend(predicted.iter().zip(parity).map(|(a, b)| a ^ b));
    }
    Some(residual)
}

// Parity is linear over XOR. A column describes how flipping one erased
// module changes the parity bits. Each row fits in 16 unknowns and one RHS.
// Refuse inconsistent or underdetermined systems instead of guessing values.
fn fill_erasures(matrix: &mut BitMatrix, cells: &[(u32, u32)]) -> Option<()> {
    if cells.is_empty() || cells.len() > 16 {
        return None;
    }
    let base = parity_residual(matrix.clone())?;
    let rhs = 1u32 << cells.len();
    let mut rows: Vec<u32> = base
        .iter()
        .flat_map(|&byte| (0..8).map(move |bit| rhs * u32::from((byte >> bit) & 1)))
        .collect();
    for (col, &(x, y)) in cells.iter().enumerate() {
        let mut trial = matrix.clone();
        trial.flip_coords(x, y);
        let changed = parity_residual(trial)?;
        for (i, (a, b)) in base.iter().zip(changed).enumerate() {
            for bit in 0..8 {
                if (a ^ b) & (1 << bit) != 0 {
                    rows[i * 8 + bit] |= 1 << col;
                }
            }
        }
    }
    for col in 0..cells.len() {
        let pivot = (col..rows.len()).find(|&j| rows[j] & (1 << col) != 0)?;
        rows.swap(col, pivot);
        let value = rows[col];
        for (j, row) in rows.iter_mut().enumerate() {
            if j != col && *row & (1 << col) != 0 {
                *row ^= value;
            }
        }
    }
    if rows[cells.len()..].iter().any(|&row| row != 0) {
        return None;
    }
    for (&row, &(x, y)) in rows.iter().zip(cells) {
        if row & rhs != 0 {
            matrix.flip_coords(x, y);
        }
    }
    Some(())
}

fn bits_of(canvas: Canvas) -> Vec<u8> {
    canvas
        .into_colors()
        .into_iter()
        .map(|c| u8::from(c == Color::Dark))
        .collect()
}

// A run of a single module is usually the most frequent run length.
// Ignore the outside white margin when estimating pitch.
fn estimate_pitch(bits: &[u8], stride: u32, bounds: (u32, u32, u32, u32)) -> Option<f32> {
    let (x, y, w, h) = bounds;
    let mut histogram = [0usize; 129];
    let mut scan = |offset: usize, step: usize, count: u32| {
        let mut run = 1;
        for j in 1..count as usize {
            let idx = offset + j * step;
            if bits[idx] == bits[idx - step] {
                run += 1;
            } else {
                if run < histogram.len() {
                    histogram[run] += 1;
                }
                run = 1;
            }
        }
    };
    for r in y..y + h {
        scan((r * stride + x) as usize, 1, w);
    }
    for c in x..x + w {
        scan((y * stride + c) as usize, stride as usize, h);
    }
    let best = (1..histogram.len()).max_by_key(|&j| histogram[j])?;
    (histogram[best] > 0).then_some(best as f32)
}

struct Guess {
    side: usize,
    pitch_x: f32,
    pitch_y: f32,
    inset_x: usize,
    inset_y: usize,
    cols: usize,
    rows: usize,
    cost: f32,
    mode: QrRepairMode,
}

fn candidates(w: u32, h: u32, pitch: f32) -> Vec<Guess> {
    let mut out = Vec::new();
    for side in (21..=177).step_by(4) {
        let mut add = |l: usize, t: usize, r: usize, b: usize, mode| {
            let (cols, rows) = (side - l - r, side - t - b);
            let (px, py) = (w as f32 / cols as f32, h as f32 / rows as f32);
            if px.min(py) < 1. || (px - pitch).abs() > 1.05 || (py - pitch).abs() > 1.05 {
                return;
            }
            // Estimate the two pitches separately to tolerate pixel rounding.
            let cost = 8. * ((pitch - px).abs() + (pitch - py).abs())
                + 18. * (px - py).abs()
                + match mode {
                    QrRepairMode::Framed { .. } => 10.,
                    _ => 3. * (l + t + r + b) as f32,
                };
            out.push(Guess {
                side,
                pitch_x: px,
                pitch_y: py,
                inset_x: l,
                inset_y: t,
                cols,
                rows,
                cost,
                mode,
            });
        };
        for x in 0..=2 {
            for y in 0..=2 {
                for l in 0..=x {
                    for t in 0..=y {
                        add(l, t, x - l, y - t, QrRepairMode::DrawnOnCorners);
                    }
                }
            }
        }
        for b in [7usize, 8] {
            add(
                b,
                b,
                b,
                b,
                QrRepairMode::Framed {
                    border_modules: b as u32,
                },
            );
        }
    }
    out.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    out
}

impl Guess {
    fn sample(&self, bits: &[u8], stride: u32, left: u32, top: u32, scale: f32) -> Option<Grid> {
        let mut cells = vec![0; self.side * self.side];
        let mut mixed = 0;
        // Avoid grid lines. Nine samples per cell keep the cost independent
        // of input resolution, including when a module spans many pixels.
        for y in 0..self.rows {
            for x in 0..self.cols {
                let mut dark = 0;
                for dy in [0.25, 0.5, 0.75] {
                    let sy = top + ((y as f32 + dy) * self.pitch_y) as u32;
                    for dx in [0.25, 0.5, 0.75] {
                        let sx = left + ((x as f32 + dx) * self.pitch_x) as u32;
                        dark += bits[(sy * stride + sx) as usize];
                    }
                }
                mixed += usize::from(dark != 0 && dark != 9);
                cells[(self.inset_y + y) * self.side + self.inset_x + x] = u8::from(dark >= 5);
            }
        }
        if matches!(self.mode, QrRepairMode::Framed { .. }) {
            // Reject noise or solid shapes before adding the entire border.
            let total = self.rows * self.cols;
            let ink: usize = cells.iter().map(|&v| v as usize).sum();
            if self.pitch_x.min(self.pitch_y) < 2.
                || mixed * 10 > total
                || !(total / 5..=4 * total / 5).contains(&ink)
            {
                return None;
            }
        }
        Some(Grid {
            cells,
            side: self.side,
            mode: self.mode,
            pitch: (self.pitch_x + self.pitch_y) * 0.5 * scale,
        })
    }
}

/// Otsu's threshold: pixels at or below it count as dark.
fn otsu_threshold(g: &Gray) -> u8 {
    let mut hist = [0u64; 256];
    for &v in &g.data {
        hist[v as usize] += 1;
    }
    let total = g.data.len() as f64;
    let sum_all: f64 = (0..256).map(|i| i as f64 * hist[i] as f64).sum();
    let (mut sum_dark, mut count_dark) = (0.0f64, 0.0f64);
    let (mut best_variance, mut best_threshold) = (0.0f64, 127u8);
    for (threshold, &count) in hist.iter().enumerate() {
        count_dark += count as f64;
        if count_dark == 0.0 {
            continue;
        }
        let count_light = total - count_dark;
        if count_light == 0.0 {
            break;
        }
        sum_dark += threshold as f64 * count as f64;
        let mean_dark = sum_dark / count_dark;
        let mean_light = (sum_all - sum_dark) / count_light;
        let variance = count_dark * count_light * (mean_dark - mean_light).powi(2);
        if variance > best_variance {
            best_variance = variance;
            best_threshold = threshold as u8;
        }
    }
    best_threshold
}

/// Thresholds an image into dark (`1`) and light (`0`) pixels.
fn binarize(g: &Gray, threshold: u8) -> (u32, u32, Vec<u8>) {
    let bits = g.data.iter().map(|&v| u8::from(v <= threshold)).collect();
    (g.w, g.h, bits)
}

/// Bounds of the dark pixels, as `(x, y, width, height)`.
fn dark_bbox(bits: &[u8], w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    // A speck in the quiet zone must not shift every sampling point.
    // Scale the threshold by actual ink so that tiny codes retain their edges.
    fn extent(hist: &[u32]) -> Option<(u32, u32)> {
        let peak = *hist.iter().max()?;
        // A version 40 code can have a single dark cell on an edge when
        // its finders are gone. Keep even a one-pixel edge next to the grid.
        let min = (peak / 177).max(2);
        let mut first = hist.iter().position(|&v| v >= min)?;
        let mut last = hist.iter().rposition(|&v| v >= min)?;
        while first > 0 && hist[first - 1] != 0 {
            first -= 1;
        }
        while last + 1 < hist.len() && hist[last + 1] != 0 {
            last += 1;
        }
        Some((first as u32, (last - first + 1) as u32))
    }
    let mut rows = vec![0; h as usize];
    let mut cols = vec![0; w as usize];
    for (row, count) in bits.chunks_exact(w as usize).zip(&mut rows) {
        for (&bit, column) in row.iter().zip(&mut cols) {
            *count += u32::from(bit);
            *column += u32::from(bit);
        }
    }
    let (x, width) = extent(&cols)?;
    let (y, height) = extent(&rows)?;
    Some((x, y, width, height))
}

/// Renders dark/light bits as a black-and-white image with [`REPAIR_MODULE_PX`] pixels per bit.
fn render_bits_as_rgba(bits: &[u8], width: u32, height: u32) -> RgbaImageBuffer {
    let (out_w, out_h) = (width * REPAIR_MODULE_PX, height * REPAIR_MODULE_PX);
    let mut pixels = Vec::with_capacity(out_w as usize * out_h as usize * 4);
    for y in 0..out_h {
        let row = (y / REPAIR_MODULE_PX) as usize * width as usize;
        for x in 0..out_w {
            let shade = if bits[row + (x / REPAIR_MODULE_PX) as usize] == 1 {
                0
            } else {
                255
            };
            pixels.extend_from_slice(&[shade, shade, shade, 255]);
        }
    }
    RgbaImageBuffer {
        width: out_w,
        height: out_h,
        pixels,
    }
}
