//! Bounded, offline QR recognition for any decoded RGBA image.
//!
//! Inspired by Tokeii0/LoveLy-QRCode-Scanner's multiple preprocessing passes.
//! quircs applies Otsu thresholding to each input. Enhanced scans can also
//! pass the same grayscale images to OpenCV WeChat, supplied by the host.

use crate::RgbaImageBuffer;
use image::{imageops, GrayImage, Luma};
use quircs::{Code, Data, DataType, Eci, Quirc};

#[cfg(test)]
mod tests;

// Limit temporary images independently of the size of the original document.
// Nearest source pixels preserve the values used for low-bit extraction.
pub const MAX_SIDE: u32 = 2048;
pub const MAX_HITS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrMode {
    /// Original appearance on white and its inverse.
    Quick,
    /// Try alternate backgrounds, color channels, contrast, blur and scale.
    Enhanced,
    /// Inspect alpha and the four low bits of each unassociated RGBA channel.
    BitPlanes,
}

/// Only quircs supplies a QR version. Never guess one from a bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrDecoder {
    Quircs(u8),
    WeChat,
    Both(u8),
}

/// Coordinates returned by OpenCV are relative to the current pass.
pub struct WeChatCode {
    pub bytes: Vec<u8>,
    pub corners: [(f32, f32); 4],
}

pub trait WeChatDecoder {
    fn detect(&mut self, image: &GrayImage, fine: bool) -> Result<Vec<WeChatCode>, String>;
}

#[derive(Default)]
pub struct QrReport {
    pub hits: Vec<QrHit>,
    /// An optional engine failure does not invalidate previous decodes.
    pub wechat_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrHit {
    /// Payload exactly as decoded, including NULs and non-UTF-8 data.
    pub bytes: Vec<u8>,
    /// None when the payload cannot be displayed as plain text.
    pub text: Option<String>,
    /// Logical TL, TR, BR, BL in original image pixel coordinates.
    pub corners: [(u32, u32); 4],
    /// The first preprocessing pass which decoded this code.
    pub method: String,
    pub decoder: QrDecoder,
}

#[derive(Clone, Copy)]
enum Pass {
    Original,
    Raw,
    Channel(usize),
    Plane(usize, u8),
    Brighter,
    Darker,
    Threshold,
    Blur,
    Reduced,
    Enlarged,
    ArtLight(u32),
    ArtContrast(u32),
}

impl Pass {
    fn name(self) -> String {
        match self {
            Self::Original => "Original",
            Self::Raw => "Raw RGB",
            Self::Channel(n) => ["Red", "Green", "Blue", "Alpha"][n],
            Self::Plane(n, bit) => return format!("{} bit {bit}", ["R", "G", "B", "A"][n]),
            Self::Brighter => "Brighter",
            Self::Darker => "Darker",
            Self::Threshold => "Local threshold",
            Self::Blur => "Blur",
            Self::Reduced => "Reduced",
            Self::Enlarged => "Enlarged",
            Self::ArtLight(scale) => return format!("Art {scale}% / Brightened"),
            Self::ArtContrast(scale) => return format!("Art {scale}% / Contrast"),
        }
        .into()
    }

    fn render(self, surface: &Surface, gray: &GrayImage) -> GrayImage {
        match self {
            Self::Original => gray.clone(),
            Self::Raw => surface.channel(luma),
            Self::Channel(n) => surface.channel(|rgba| rgba[n]),
            Self::Plane(n, bit) => surface.channel(|rgba| ((rgba[n] >> bit) & 1) * 255),
            Self::Brighter | Self::Darker => {
                // Stretch one half of the dynamic range to find e.g. dark-on-dark codes.
                let low = if matches!(self, Self::Brighter) {
                    0
                } else {
                    127
                };
                GrayImage::from_fn(gray.width(), gray.height(), |x, y| {
                    Luma([gray[(x, y)][0].saturating_sub(low).saturating_mul(2)])
                })
            }
            Self::Threshold => adaptive_threshold(gray),
            Self::Blur => imageops::blur(gray, 1.25),
            Self::Reduced => imageops::resize(
                gray,
                gray.width() / 2,
                gray.height() / 2,
                imageops::FilterType::Triangle,
            ),
            Self::Enlarged => imageops::resize(
                gray,
                gray.width() * 2,
                gray.height() * 2,
                imageops::FilterType::Nearest,
            ),
            Self::ArtLight(percent) | Self::ArtContrast(percent) => imageops::resize(
                gray,
                gray.width() * percent / 100,
                gray.height() * percent / 100,
                imageops::FilterType::Triangle,
            ),
        }
    }

    fn is_art(self) -> bool {
        matches!(self, Self::ArtLight(_) | Self::ArtContrast(_))
    }

    // Artistic QR modules can be made up of many small details. Downsample
    // first, then apply the exposure curve and blur together. As in the
    // reference scanner, invert BEFORE clipping the brightness/contrast.
    fn art_filter(self, view: &GrayImage) -> Option<GrayImage> {
        let (gain, offset, sigma) = match self {
            Self::ArtLight(_) => (1i16, 50, 1.25),
            Self::ArtContrast(_) => (2i16, -75, 0.85),
            _ => return None,
        };
        let mut adjusted = view.clone();
        for pixel in adjusted.as_mut() {
            // Equivalent to OpenCV convertScaleAbs for these integer curves.
            *pixel = (i16::from(*pixel) * gain + offset).unsigned_abs().min(255) as u8;
        }
        Some(imageops::blur(&adjusted, sigma))
    }
}

fn luma(rgba: &[u8]) -> u8 {
    let [r, g, b] = [rgba[0], rgba[1], rgba[2]].map(u32::from);
    ((77 * r + 150 * g + 29 * b + 128) >> 8) as u8
}

struct Surface<'a> {
    source: &'a RgbaImageBuffer,
    width: u32,
    height: u32,
}

impl<'a> Surface<'a> {
    fn new(image: &'a RgbaImageBuffer) -> Result<Self, String> {
        let (w, h) = (image.width, image.height);
        let bytes = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(4));
        if w == 0 || h == 0 || bytes != Some(image.pixels.len()) {
            return Err("Invalid RGBA image dimensions".into());
        }
        let capped = |dim| {
            ((u64::from(dim) * u64::from(MAX_SIDE)) / u64::from(w.max(h).max(MAX_SIDE))).max(1)
                as u32
        };
        Ok(Self {
            source: image,
            width: capped(w),
            height: capped(h),
        })
    }

    fn channel(&self, read: impl Fn(&[u8]) -> u8) -> GrayImage {
        let image = self.source;
        GrayImage::from_fn(self.width, self.height, |x, y| {
            let sx = u64::from(x) * u64::from(image.width) / u64::from(self.width);
            let sy = u64::from(y) * u64::from(image.height) / u64::from(self.height);
            let off = ((sy * u64::from(image.width) + sx) * 4) as usize;
            Luma([read(&image.pixels[off..off + 4])])
        })
    }

    fn passes(&self, mode: QrMode) -> Vec<Pass> {
        use Pass::*;
        let mut out = Vec::new();
        match mode {
            QrMode::Quick => out.push(Original),
            QrMode::Enhanced => {
                out.extend([Original, Raw, Channel(3), Brighter, Darker, Threshold, Blur]);
                if self.width.min(self.height) >= 84 {
                    out.push(Reduced);
                }
                if self.width.max(self.height) <= MAX_SIDE / 2 {
                    out.push(Enlarged);
                }
                out.extend([Channel(0), Channel(1), Channel(2)]);
                // Bounded fallback for textured art. Avoid views too small to
                // retain the QR grid or large enough to repeat a full scan.
                for scale in [20, 33, 50, 70, 10] {
                    let short = self.width.min(self.height) * scale / 100;
                    let long = self.width.max(self.height) * scale / 100;
                    if short >= 64 && long <= 840 {
                        out.extend([ArtLight(scale), ArtContrast(scale)]);
                    }
                }
            }
            QrMode::BitPlanes => {
                out.push(Channel(3));
                for bit in 0..4 {
                    out.extend((0..4).map(|n| Plane(n, bit)));
                }
            }
        }
        out
    }
}

// Integral image for local binarization under uneven lighting. At MAX_SIDE
// the full sum is bounded by 2048 * 2048 * 255, safely within u32.
fn adaptive_threshold(gray: &GrayImage) -> GrayImage {
    let (w, h) = gray.dimensions();
    let pitch = w as usize + 1;
    let radius = (w.min(h) / 12).clamp(8, 96);
    let mut integral = vec![0u32; pitch * (h as usize + 1)];
    for (y, row) in gray.as_raw().chunks_exact(w as usize).enumerate() {
        let mut sum = 0u32;
        for (x, &v) in row.iter().enumerate() {
            sum += u32::from(v);
            let i = y * pitch + x + 1;
            integral[i + pitch] = integral[i] + sum;
        }
    }
    let at = |x: u32, y: u32| integral[y as usize * pitch + x as usize];
    GrayImage::from_fn(w, h, |x, y| {
        let (l, t) = (x.saturating_sub(radius), y.saturating_sub(radius));
        let (r, b) = ((x + radius + 1).min(w), (y + radius + 1).min(h));
        let sum = (at(r, b) - at(r, t)) - (at(l, b) - at(l, t));
        let dark = (u32::from(gray[(x, y)][0]) + 3) * (r - l) * (b - t) < sum;
        Luma([if dark { 0 } else { 255 }])
    })
}

fn payload_text(data: &Data) -> Option<String> {
    let bytes = &data.payload;
    let text = if data.eci == Some(Eci::ShiftJis) || data.data_type == Some(DataType::Kanji) {
        encoding_rs::SHIFT_JIS
            .decode_without_bom_handling_and_without_replacement(bytes)?
            .into_owned()
    } else if let Ok(utf8) = std::str::from_utf8(bytes) {
        utf8.to_owned()
    } else if data.eci.is_none() {
        // Some Chinese generators write untagged GBK. Preserve raw bytes and
        // require multiple Han characters before treating unknown data as text.
        let s = encoding_rs::GB18030.decode_without_bom_handling_and_without_replacement(bytes)?;
        if s.chars()
            .filter(|c| ('\u{4e00}'..='\u{9fff}').contains(c))
            .take(2)
            .count()
            < 2
        {
            return None;
        }
        s.into_owned()
    } else {
        return None;
    };
    (!text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t')))
    .then_some(text)
}

// Repair a mirrored observation by transposing its sampled module matrix.
fn decode(code: &mut Code) -> Option<Data> {
    if let Ok(data) = code.decode() {
        return Some(data);
    }
    let side = code.size as usize;
    if !(21..=177).contains(&side) {
        return None;
    }
    let original = code.cell_bitmap;
    code.cell_bitmap.fill(0);
    for y in 0..side {
        for x in 0..side {
            let (src, dst) = (y * side + x, x * side + y);
            if original[src / 8] & (1 << (src % 8)) != 0 {
                code.cell_bitmap[dst / 8] |= 1 << (dst % 8);
            }
        }
    }
    code.corners.swap(1, 3);
    code.decode().ok()
}

fn same_location(a: &QrHit, b: &QrHit) -> bool {
    if a.bytes != b.bytes {
        return false;
    }
    // AABB intersection over union preserves identical codes printed separately.
    let bounds = |h: &QrHit| {
        h.corners
            .iter()
            .fold((u32::MAX, u32::MAX, 0, 0), |(l, t, r, b), &(x, y)| {
                (l.min(x), t.min(y), r.max(x), b.max(y))
            })
    };
    let (l1, t1, r1, b1) = bounds(a);
    let (l2, t2, r2, b2) = bounds(b);
    let w = r1.min(r2).saturating_sub(l1.max(l2));
    let h = b1.min(b2).saturating_sub(t1.max(t2));
    let area = |w, h| u64::from(w) * u64::from(h);
    let intersect = area(w, h);
    intersect > 0 && intersect * 3 >= area(r1 - l1, b1 - t1) + area(r2 - l2, b2 - t2)
}

fn record(hits: &mut Vec<QrHit>, hit: QrHit) {
    if let Some(prev) = hits.iter_mut().find(|prev| same_location(prev, &hit)) {
        match (prev.decoder, hit.decoder) {
            (QrDecoder::WeChat, QrDecoder::Quircs(version)) => {
                // Preserve the ECI-aware text and version from quircs.
                prev.text = hit.text;
                prev.decoder = QrDecoder::Both(version);
            }
            (QrDecoder::Quircs(version), QrDecoder::WeChat) => {
                prev.decoder = QrDecoder::Both(version);
            }
            _ => {}
        }
    } else if hits.len() < MAX_HITS {
        hits.push(hit);
    }
}

fn map_corners(
    corners: [(f32, f32); 4],
    gray: &GrayImage,
    source: &RgbaImageBuffer,
) -> [(u32, u32); 4] {
    let map = |pos: f32, scanned: u32, original: u32| {
        let scaled = f64::from(pos) * f64::from(original) / f64::from(scanned);
        (scaled.round() as u32).min(original - 1)
    };
    corners.map(|(x, y)| {
        (
            map(x, gray.width(), source.width),
            map(y, gray.height(), source.height),
        )
    })
}

fn merge_wechat(
    codes: Vec<WeChatCode>,
    gray: &GrayImage,
    source: &RgbaImageBuffer,
    method: &str,
    hits: &mut Vec<QrHit>,
) {
    for code in codes.into_iter().take(MAX_HITS) {
        if code.bytes.is_empty()
            || code
                .corners
                .iter()
                .any(|(x, y)| !x.is_finite() || !y.is_finite())
        {
            continue;
        }
        let corners = map_corners(code.corners, gray, source);
        if corners.iter().all(|p| p.0 == corners[0].0)
            || corners.iter().all(|p| p.1 == corners[0].1)
        {
            continue;
        }
        let data = Data {
            payload: code.bytes,
            ..Default::default()
        };
        record(
            hits,
            QrHit {
                text: payload_text(&data),
                bytes: data.payload,
                corners,
                method: method.into(),
                decoder: QrDecoder::WeChat,
            },
        );
    }
}

fn scan_view(
    decoder: &mut Quirc,
    gray: &GrayImage,
    source: &RgbaImageBuffer,
    method: &str,
    hits: &mut Vec<QrHit>,
) {
    let (w, h) = gray.dimensions();
    for mut code in decoder
        .identify(w as usize, h as usize, gray.as_raw())
        .flatten()
    {
        let Some(data) = decode(&mut code) else {
            continue;
        };
        if data.payload.is_empty() {
            continue;
        }
        let hit = QrHit {
            text: payload_text(&data),
            bytes: data.payload,
            corners: map_corners(code.corners.map(|p| (p.x as f32, p.y as f32)), gray, source),
            method: method.into(),
            decoder: QrDecoder::Quircs(data.version as u8),
        };
        record(hits, hit);
        if hits.len() >= MAX_HITS {
            break;
        }
    }
}

/// Scan the image offline. The callback receives (completed passes, total,
/// next method) and an empty method when done. Return false to cancel before
/// another pass. Temporary images are capped at 2048 pixels on the long edge.
pub fn scan_qr(
    image: &RgbaImageBuffer,
    mode: QrMode,
    progress: impl FnMut(usize, usize, &str) -> bool,
) -> Result<Vec<QrHit>, String> {
    scan_qr_with_wechat(image, mode, None, progress).map(|report| report.hits)
}

/// Keep quick and bit-plane scans portable. Enhanced mode tries both engines
/// even after a hit, since the second decoder can find other nearby symbols.
pub fn scan_qr_with_wechat(
    image: &RgbaImageBuffer,
    mode: QrMode,
    mut wechat: Option<&mut dyn WeChatDecoder>,
    mut progress: impl FnMut(usize, usize, &str) -> bool,
) -> Result<QrReport, String> {
    let mut report = QrReport::default();
    let surface = Surface::new(image)?;
    if surface.width.min(surface.height) < 21 {
        return Ok(report);
    }
    let passes = surface.passes(mode);
    let total = passes.len() * 2;
    let mut decoder = Quirc::default();
    let mut base = None;
    for (step, pass) in passes.iter().enumerate() {
        // Always finish the normal multi-code scan. Only try combinations
        // after a miss and stop after a successful pair of polarities.
        if pass.is_art() && !report.hits.is_empty() {
            break;
        }
        let label = pass.name();
        if !progress(step * 2, total, &label) {
            return Err("Cancelled".into());
        }
        let gray = base.get_or_insert_with(|| {
            if mode == QrMode::BitPlanes {
                return GrayImage::default();
            }
            surface.channel(|rgba| {
                let alpha = u32::from(rgba[3]);
                ((u32::from(luma(rgba)) * alpha + 255 * (255 - alpha) + 127) / 255) as u8
            })
        });
        let mut view = pass.render(&surface, gray);
        // An opaque image has identical raw and composited RGB. Gray inputs
        // also repeat across channels. Avoid running either detector twice.
        if !matches!(pass, Pass::Original) && view == *gray {
            continue;
        }
        let flat = view.as_raw().iter().all(|v| *v == view.as_raw()[0]);
        for invert in [false, true] {
            let method = if invert {
                let name = format!("{label} / Inverted");
                if !progress(step * 2 + 1, total, &name) {
                    return Err("Cancelled".into());
                }
                imageops::invert(&mut view);
                name
            } else {
                label.clone()
            };
            if !flat {
                let filtered = pass.art_filter(&view);
                let input = filtered.as_ref().unwrap_or(&view);
                scan_view(&mut decoder, input, image, &method, &mut report.hits);
                if report.hits.len() == MAX_HITS {
                    return Ok(report);
                }
                if let Some(engine) = wechat.as_deref_mut().filter(|_| mode == QrMode::Enhanced) {
                    let done = step * 2 + usize::from(invert);
                    if !progress(done, total, &format!("WeChat / {method}")) {
                        return Err("Cancelled".into());
                    }
                    // A second, higher-resolution detection pass on large images.
                    match engine.detect(input, matches!(pass, Pass::Reduced)) {
                        Ok(codes) => merge_wechat(codes, input, image, &method, &mut report.hits),
                        Err(e) => {
                            report.wechat_error = Some(e);
                            wechat = None;
                        }
                    }
                }
            }
        }
    }
    if !progress(total, total, "") {
        return Err("Cancelled".into());
    }
    Ok(report)
}
