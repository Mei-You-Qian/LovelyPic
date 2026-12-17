//! Barcode and 2D-code detection & decoding.
//!
//! Decoding is done by `rxing` (a pure-Rust port of ZXing), so every symbology it supports is
//! available: QR Code, Micro QR, rMQR, Data Matrix, Aztec, PDF417 and MaxiCode, plus the 1D
//! symbologies (Codabar, Code 39/93/128, EAN-8/13, ITF, Telepen, UPC-A/E, GS1 DataBar).
//!
//! A single decode of the raw pixels is rarely enough for challenge images, so a scan tries a
//! sequence of *variants* of the image until one decodes: the pixels as displayed, the same with
//! an added quiet zone, nearest-neighbour upscales for tiny codes and, at
//! [`BarcodeScanLevel::Deep`], single colour channels and every bit plane, which is how codes
//! hidden in the least significant bits are found. Each [`DecodedBarcode`] reports which variant
//! produced it and where the code sits in the original image.

use rxing::common::HybridBinarizer;
use rxing::{
    BarcodeFormat, BinaryBitmap, DecodeHints, Luma8Source, MultiFormatReader,
    RXingResultMetadataType, RXingResultMetadataValue, Reader,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

use crate::types::{NativeSampleBuffer, RgbaImageBuffer};

/// Longest side kept when scanning the displayed pixels at [`BarcodeScanLevel::Quick`].
const QUICK_MAX_SIDE: u32 = 1200;
/// Longest side kept for the displayed pixels at [`BarcodeScanLevel::Deep`].
const DEEP_MAX_SIDE: u32 = 1800;
/// Longest side kept for bit planes and channel views, which are tried many times over.
const PLANE_MAX_SIDE: u32 = 1100;
/// Variants whose short side is below this are also scanned after enlarging.
const TINY_VARIANT_SIDE: u32 = 300;
/// Enlargement applied to tiny bit planes, whose modules are single pixels.
const TINY_PLANE_UPSCALE: u32 = 4;
/// Deep scans stop starting new variants once this much time has passed.
const DEEP_BUDGET: Duration = Duration::from_secs(20);
/// Upper bound on the number of codes returned for one image.
const MAX_CODES: usize = 16;
/// Codes looked for in one variant before moving on (each code found is blanked out first).
const READS_PER_VARIANT: usize = 6;
/// Overlap between neighbouring crops of a large image.
const CROP_OVERLAP: f32 = 0.2;
/// Width of one module in the image produced by [`repair_qr_finder_patterns`].
const REPAIR_MODULE_PX: u32 = 8;

/// The 2D symbologies. They all carry strong error detection, so they can be trusted on noisy
/// bit planes where 1D readers would read noise as a barcode.
const TWO_D_FORMATS: [BarcodeFormat; 7] = [
    BarcodeFormat::QR_CODE,
    BarcodeFormat::MICRO_QR_CODE,
    BarcodeFormat::RECTANGULAR_MICRO_QR_CODE,
    BarcodeFormat::DATA_MATRIX,
    BarcodeFormat::AZTEC,
    BarcodeFormat::PDF_417,
    BarcodeFormat::MAXICODE,
];

/// How hard the scanner looks for codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BarcodeScanLevel {
    /// Codes visible in the image: the pixels as displayed, an added-quiet-zone retry and an
    /// enlargement for tiny codes. Fast enough to run automatically when an image is opened.
    Quick,
    /// Everything in [`BarcodeScanLevel::Quick`] plus single channels, every bit plane (which is
    /// how codes hidden in LSBs are found), full-resolution crops of large images and reading
    /// several codes from one image.
    Deep,
}

/// Where the pixels that produced a decode came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BarcodeSource {
    /// The image pixels as displayed (alpha composited over white).
    Pixels,
    /// The pixels with a white border added around the existing content, for codes that were
    /// cropped without their quiet zone.
    QuietZone,
    /// The pixels enlarged by nearest-neighbour scaling, for codes only a few pixels per module.
    Upscaled(u32),
    /// A region of a large image, decoded at its original resolution.
    Crop {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    /// One colour channel shown on its own (`0..=3` = R, G, B, A).
    Channel(u8),
    /// One bit of one channel (`bit 0` is the least significant bit). `native` is set when the
    /// bit was read from the file's own samples instead of the 8-bit rendering.
    BitPlane { channel: u8, bit: u8, native: bool },
}

impl BarcodeSource {
    pub fn label_zh(self) -> String {
        match self {
            BarcodeSource::Pixels => "原图像素".to_string(),
            BarcodeSource::QuietZone => "加白边后".to_string(),
            BarcodeSource::Upscaled(k) => format!("放大 {k} 倍后"),
            BarcodeSource::Crop {
                x,
                y,
                width,
                height,
            } => format!("区域 ({x}, {y}) {width}×{height}"),
            BarcodeSource::Channel(c) => format!("{} 通道", rgba_name(c)),
            BarcodeSource::BitPlane {
                channel,
                bit,
                native,
            } => {
                let label = if native {
                    format!("原生通道 {channel}")
                } else {
                    rgba_name(channel).into()
                };
                format!("位平面 {label}·bit{bit}")
            }
        }
    }

    pub fn label_en(self) -> String {
        match self {
            BarcodeSource::Pixels => "Image pixels".to_string(),
            BarcodeSource::QuietZone => "With added quiet zone".to_string(),
            BarcodeSource::Upscaled(k) => format!("Upscaled ×{k}"),
            BarcodeSource::Crop {
                x,
                y,
                width,
                height,
            } => format!("Crop ({x}, {y}) {width}×{height}"),
            BarcodeSource::Channel(c) => format!("{} channel", rgba_name(c)),
            BarcodeSource::BitPlane {
                channel,
                bit,
                native,
            } => {
                let label = if native {
                    format!("native {channel}")
                } else {
                    rgba_name(channel).into()
                };
                format!("Bit plane {label}·bit{bit}")
            }
        }
    }
}

fn rgba_name(channel: u8) -> &'static str {
    ["R", "G", "B", "A"]
        .get(channel as usize)
        .copied()
        .unwrap_or("?")
}

/// What a decoded code contains, inferred from its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BarcodePayloadKind {
    Url,
    Wifi,
    Geo,
    Email,
    Phone,
    Sms,
    Contact,
    CalendarEvent,
    Text,
    /// Bytes that are not printable text, for example a file or a key.
    Binary,
}

impl BarcodePayloadKind {
    pub fn label_zh(self) -> &'static str {
        match self {
            BarcodePayloadKind::Url => "链接",
            BarcodePayloadKind::Wifi => "Wi-Fi 配置",
            BarcodePayloadKind::Geo => "地理位置",
            BarcodePayloadKind::Email => "邮件地址",
            BarcodePayloadKind::Phone => "电话号码",
            BarcodePayloadKind::Sms => "短信",
            BarcodePayloadKind::Contact => "联系人名片",
            BarcodePayloadKind::CalendarEvent => "日历事件",
            BarcodePayloadKind::Text => "文本",
            BarcodePayloadKind::Binary => "二进制数据",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            BarcodePayloadKind::Url => "Link",
            BarcodePayloadKind::Wifi => "Wi-Fi setup",
            BarcodePayloadKind::Geo => "Location",
            BarcodePayloadKind::Email => "Email address",
            BarcodePayloadKind::Phone => "Phone number",
            BarcodePayloadKind::Sms => "SMS",
            BarcodePayloadKind::Contact => "Contact card",
            BarcodePayloadKind::CalendarEvent => "Calendar event",
            BarcodePayloadKind::Text => "Text",
            BarcodePayloadKind::Binary => "Binary data",
        }
    }
}

/// One code found in an image.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecodedBarcode {
    /// Symbology name, for example `"QR Code"` or `"Code 128"`.
    pub format: String,
    /// Stable lowercase identifier of the symbology, for example `"qr_code"`.
    pub format_id: String,
    /// True for matrix and stacked symbologies (QR, Data Matrix, Aztec, PDF417, MaxiCode).
    pub is_2d: bool,
    /// Decoded text, exactly as read from the code.
    pub text: String,
    pub payload_kind: BarcodePayloadKind,
    /// Codeword bytes as reported by the decoder (these include mode and length headers).
    pub raw_bytes: Vec<u8>,
    /// Lowercase hex of [`DecodedBarcode::raw_bytes`], truncated to the first 64 bytes.
    pub raw_hex: String,
    /// The URL when [`DecodedBarcode::payload_kind`] is [`BarcodePayloadKind::Url`].
    pub url: Option<String>,
    /// Corner or anchor points of the code, in original-image pixels.
    pub points: Vec<(f32, f32)>,
    /// Bounding box `(x, y, width, height)` in original-image pixels, when the decoder located
    /// the code.
    pub bbox: Option<(f32, f32, f32, f32)>,
    /// True when the code is light-on-dark and was read from an inverted copy.
    pub inverted: bool,
    /// Which image variant decoded.
    pub source: BarcodeSource,
}

/// Symbologies the scanner can read, as `(name, is_2d)`.
pub fn supported_barcode_formats() -> &'static [(&'static str, bool)] {
    &[
        ("QR Code", true),
        ("Micro QR Code", true),
        ("rMQR (Rectangular Micro QR Code)", true),
        ("Data Matrix", true),
        ("Aztec", true),
        ("PDF417", true),
        ("MaxiCode", true),
        ("Code 128", false),
        ("Code 93", false),
        ("Code 39", false),
        ("Codabar", false),
        ("EAN-13", false),
        ("EAN-8", false),
        ("UPC-A", false),
        ("UPC-E", false),
        ("ITF", false),
        ("Telepen", false),
        ("GS1 DataBar", false),
        ("GS1 DataBar Expanded", false),
    ]
}

/// Check only finder geometry. Do not read the payload before user confirmation.
pub fn has_code_candidate(img: &RgbaImageBuffer) -> bool {
    use rxing::common::DetectorRXingResult;
    use rxing::qrcode::{
        cpp_port::detector::{DetectPureMQR, DetectPureRMQR},
        detector::FinderPatternFinder,
    };
    if !valid_image(img) {
        return false;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let (mut gray, _) = shrink_to(&to_gray(img), QUICK_MAX_SIDE);
        if gray.w.max(gray.h) < 100 {
            gray = upscale_nearest(&gray, 4);
        }
        for _ in 0..2 {
            let Ok(source) = Luma8Source::new_with_slice(&gray.data, gray.w, gray.h) else {
                return false;
            };
            let bitmap = BinaryBitmap::new(HybridBinarizer::new(source));
            let matrix = bitmap.get_black_matrix();
            if standalone_marker(matrix) {
                return true;
            }
            let mut finder = FinderPatternFinder::new(matrix);
            if finder.find(&DecodeHints::default()).is_ok()
                || DetectPureMQR(matrix).is_ok()
                || DetectPureRMQR(matrix).is_ok()
                || rxing::aztec::detector::Detector::new(matrix)
                    .detect_false()
                    .is_ok()
                || rxing::pdf417::detector::pdf_417_detector::detect(false, matrix)
                    .is_some_and(|rows| rows.iter().any(|r| r.iter().all(Option::is_some)))
            {
                return true;
            }
            // A rectangle alone isn't evidence of a Data Matrix. Require both the solid
            // L-shaped border and alternating clock tracks on the two opposite edges.
            if let Ok(dm) =
                rxing::datamatrix::detector::Detector::new(matrix).and_then(|d| d.detect())
            {
                let m = dm.getBits();
                let (w, h) = (m.width(), m.height());
                if (10..=144).contains(&w) && (8..=144).contains(&h) {
                    let valid_x = (0..w)
                        .filter(|&x| m.get(x, h - 1) && m.get(x, 0) == (x % 2 == 0))
                        .count();
                    let valid_y = (0..h)
                        .filter(|&y| m.get(0, y) && m.get(w - 1, y) == (y % 2 == 1))
                        .count();
                    if 10 * (valid_x + valid_y) >= 9 * (w + h) as usize {
                        return true;
                    }
                }
            }
            gray.data.iter_mut().for_each(|v| *v = 255 - *v);
        }
        false
    }))
    .unwrap_or(false)
}

/// Clean, axis-aligned symbols can be missed by photographic detectors. Check for a
/// Data Matrix clock border or a centered, six-ring MaxiCode target without reading data.
fn standalone_marker(m: &rxing::common::BitMatrix) -> bool {
    let Some([x, y, w, h]) = m.getEnclosingRectangle() else {
        return false;
    };
    if w < 10 || h < 8 || x + w > m.width() || y + h > m.height() {
        return false;
    }
    let changes = |line: &[bool]| line.windows(2).filter(|p| p[0] != p[1]).count();
    if (0..w).all(|i| m.get(x + i, y + h - 1)) && (0..h).all(|i| m.get(x, y + i)) {
        let nx = 1 + changes(&(0..w).map(|i| m.get(x + i, y)).collect::<Vec<_>>());
        let ny = 1 + changes(&(0..h).map(|i| m.get(x + w - 1, y + i)).collect::<Vec<_>>());
        if (10..=144).contains(&nx)
            && (8..=144).contains(&ny)
            && nx % 2 == 0
            && ny % 2 == 0
            && (w as f32 / nx as f32 - h as f32 / ny as f32).abs() < 1.0
        {
            return true;
        }
    }
    let (w, h) = (m.width() as i32, m.height() as i32);
    if w.min(h) < 80 || w.abs_diff(h) > w as u32 / 5 {
        return false;
    }
    let pitch = h as f32 / 37.;
    // The offset hexagonal rows shift the center by about half a cell.
    [-0.6, 0., 0.6].into_iter().any(|offset| {
        let cx = w / 2 + (pitch * offset).round() as i32;
        let center = m.get(cx as u32, (h / 2) as u32);
        (0..12)
            .filter(|&i| {
                let (sin, cos) = (i as f32 * std::f32::consts::PI / 6.).sin_cos();
                (1..=5).all(|n| {
                    let radius = (n as f32 + 0.25) * pitch;
                    let px = (cx + (cos * radius).round() as i32) as u32;
                    let py = (h / 2 + (sin * radius).round() as i32) as u32;
                    m.get(px, py) == (center == (n % 2 == 0))
                })
            })
            .count()
            >= 10
    })
}

fn valid_image(img: &RgbaImageBuffer) -> bool {
    let area = u64::from(img.width) * u64::from(img.height);
    img.width.min(img.height) >= 7 && area <= 64_000_000 && img.pixels.len() as u64 == area * 4
}

/// Decodes the codes visible in `img`. See [`scan_barcodes_native`] for 16-bit and palette images.
pub fn scan_barcodes(img: &RgbaImageBuffer, level: BarcodeScanLevel) -> Vec<DecodedBarcode> {
    scan_barcodes_native(img, None, level)
}

/// Decodes the codes in `img`, turning an unexpected failure of the decoder into an `Err` instead
/// of a panic, so it is safe to call from a worker thread. See [`scan_barcodes_native`].
pub fn scan_barcodes_safe(
    img: &RgbaImageBuffer,
    native: Option<&NativeSampleBuffer>,
    level: BarcodeScanLevel,
) -> Result<Vec<DecodedBarcode>, String> {
    catch_unwind(AssertUnwindSafe(|| {
        scan_barcodes_native(img, native, level)
    }))
    .map_err(|_| "The barcode decoder failed unexpectedly on this image".to_string())
}

/// Decodes every code found in `img`.
///
/// `native` supplies the file's own samples when they hold information the 8-bit rendering loses:
/// the low byte of 16-bit images and the palette index of 1/2/4-bit images. Pass `None` when it
/// is unavailable; bit planes then come from the 8-bit pixels.
pub fn scan_barcodes_native(
    img: &RgbaImageBuffer,
    native: Option<&NativeSampleBuffer>,
    level: BarcodeScanLevel,
) -> Vec<DecodedBarcode> {
    if !valid_image(img) {
        return Vec::new();
    }
    let deadline = Instant::now() + DEEP_BUDGET;
    let mut collector = Collector::default();
    let gray = to_gray(img);
    let max_side = if level == BarcodeScanLevel::Quick {
        QUICK_MAX_SIDE
    } else {
        DEEP_MAX_SIDE
    };
    let (base, shrink) = shrink_to(&gray, max_side);
    let pixel_variants = pixel_variants(&base, Map::IDENTITY.shrunk(shrink));

    // The displayed pixels always come first: a code you can see is the common case.
    if level == BarcodeScanLevel::Quick {
        for variant in &pixel_variants {
            for settings in [Settings::PLAIN, Settings::HARDER] {
                if run_variant(variant, settings, false, &mut collector) > 0 {
                    return collector.out;
                }
            }
        }
        return collector.out;
    }

    for settings in [Settings::HARDER, Settings::PURE] {
        for variant in &pixel_variants {
            if Instant::now() >= deadline {
                return collector.out;
            }
            run_variant(variant, settings, true, &mut collector);
        }
    }

    drop(pixel_variants);
    drop(base);
    // A code that is small inside a large photo disappears when the photo is shrunk, so large
    // images are also read region by region at full resolution.
    for variant in crop_variants(&gray) {
        if Instant::now() >= deadline || collector.out.len() >= MAX_CODES {
            break;
        }
        for settings in [Settings::HARDER, Settings::PURE] {
            if run_variant(&variant, settings, true, &mut collector) > 0 {
                break;
            }
        }
    }

    drop(gray);
    for variant in plane_variants(img, native) {
        if Instant::now() >= deadline || collector.out.len() >= MAX_CODES {
            break;
        }
        let settings = if variant.two_d_only {
            Settings::DEEP_2D
        } else {
            Settings::HARDER
        };
        run_variant(&variant, settings, true, &mut collector);
    }
    collector.out
}

/// Classifies the text of a decoded code.
pub fn classify_barcode_payload(text: &str) -> BarcodePayloadKind {
    let total = text.chars().count();
    if total == 0 {
        return BarcodePayloadKind::Text;
    }
    let printable = text.chars().filter(|c| !c.is_control()).count();
    if (printable as f32) < (total as f32) * 0.8 {
        return BarcodePayloadKind::Binary;
    }
    let lower = text.trim_start().to_ascii_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|p| lower.starts_with(p));
    if starts(&["http://", "https://", "www."]) {
        BarcodePayloadKind::Url
    } else if starts(&["wifi:"]) {
        BarcodePayloadKind::Wifi
    } else if starts(&["geo:"]) {
        BarcodePayloadKind::Geo
    } else if starts(&["mailto:"]) {
        BarcodePayloadKind::Email
    } else if starts(&["tel:"]) {
        BarcodePayloadKind::Phone
    } else if starts(&["sms:", "smsto:", "mms:"]) {
        BarcodePayloadKind::Sms
    } else if starts(&["mecard:"]) || lower.contains("begin:vcard") {
        BarcodePayloadKind::Contact
    } else if lower.contains("begin:vevent") {
        BarcodePayloadKind::CalendarEvent
    } else {
        BarcodePayloadKind::Text
    }
}

/// Copies the part of `img` around a decoded code, with a margin so the code's surroundings stay
/// visible. Returns the whole image when the code was not located.
pub fn crop_barcode_region(img: &RgbaImageBuffer, hit: &DecodedBarcode) -> RgbaImageBuffer {
    let Some((x, y, w, h)) = hit.bbox else {
        return img.clone();
    };
    let margin = (w.max(h) * 0.2).max(8.0);
    let x0 = (x - margin).max(0.0).floor() as u32;
    let y0 = (y - margin).max(0.0).floor() as u32;
    let x1 = (x + w + margin).min(img.width as f32).ceil() as u32;
    let y1 = (y + h + margin).min(img.height as f32).ceil() as u32;
    let (cw, ch) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if cw == 0 || ch == 0 || (cw == img.width && ch == img.height) {
        return img.clone();
    }
    let mut pixels = Vec::with_capacity(cw as usize * ch as usize * 4);
    for row in y0..y1 {
        let start = (row as usize * img.width as usize + x0 as usize) * 4;
        pixels.extend_from_slice(&img.pixels[start..start + cw as usize * 4]);
    }
    RgbaImageBuffer {
        width: cw,
        height: ch,
        pixels,
    }
}

/// The result of [`repair_qr_finder_patterns`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QrFinderRepair {
    /// The repaired black-and-white image, with a 4-module quiet zone.
    pub image: RgbaImageBuffer,
    /// A fresh decode of the rendered result. Empty for an unverified preview.
    pub decoded: Vec<DecodedBarcode>,
    /// Estimated width of one module in the input image, in pixels.
    pub module_px: f32,
    pub mode: QrRepairMode,
    /// QR version inferred from the grid size. Only confirmed when decoded is nonempty.
    #[serde(default)]
    pub version: u8,
    /// Changed module coordinates, excluding the four-module margin.
    #[serde(default)]
    pub changed_modules: Vec<(u8, u8)>,
}

/// How [`repair_qr_finder_patterns`] restored the finder patterns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QrRepairMode {
    /// The detector could still sample the original, possibly skewed grid.
    Rectified,
    /// The input held the whole code with blank corners; finders were drawn over them.
    DrawnOnCorners,
    /// The input held the inner part of a code; a frame with the three finders was added around it.
    Framed { border_modules: u32 },
}

impl QrRepairMode {
    pub fn label_zh(self) -> &'static str {
        match self {
            QrRepairMode::Rectified => "校正码面与白边",
            QrRepairMode::DrawnOnCorners => "补全定位图案与白边",
            QrRepairMode::Framed { .. } => "在外围加上带定位符的边框",
        }
    }

    pub fn label_en(self) -> &'static str {
        match self {
            QrRepairMode::Rectified => "Rectified grid and margin",
            QrRepairMode::DrawnOnCorners => "Rebuilt finders and margin",
            QrRepairMode::Framed { .. } => "Finder frame added around the image",
        }
    }
}

mod repair;

pub use repair::{repair_qr_finder_patterns, repair_qr_with_progress};

// ---------------------------------------------------------------------------
// Grayscale helpers
// ---------------------------------------------------------------------------

/// 8-bit luminance buffer.
#[derive(Clone)]
struct Gray {
    w: u32,
    h: u32,
    data: Vec<u8>,
}

/// Luminance of the image as displayed, with transparent pixels composited over white.
fn to_gray(img: &RgbaImageBuffer) -> Gray {
    let data = img.pixels.chunks_exact(4).map(luma).collect();
    Gray {
        w: img.width,
        h: img.height,
        data,
    }
}

fn luma(px: &[u8]) -> u8 {
    let alpha = px[3] as u32;
    let over_white = |c: u8| (c as u32 * alpha + 255 * (255 - alpha) + 127) / 255;
    let r = over_white(px[0]);
    let g = over_white(px[1]);
    let b = over_white(px[2]);
    ((r * 77 + g * 150 + b * 29) / 256) as u8
}

/// One channel of the image as displayed.
fn to_channel_gray(img: &RgbaImageBuffer, channel: usize) -> Gray {
    let data = img
        .pixels
        .chunks_exact(4)
        .map(|px| {
            let alpha = px[3] as u32;
            ((px[channel] as u32 * alpha + 255 * (255 - alpha) + 127) / 255) as u8
        })
        .collect();
    Gray {
        w: img.width,
        h: img.height,
        data,
    }
}

/// Area-averaged shrink so the longest side is at most `max_side`. Returns the input and `1.0`
/// when it already fits. The factor is the size of one result pixel relative to the input.
fn shrink_to(g: &Gray, max_side: u32) -> (Gray, f32) {
    let long = g.w.max(g.h);
    if long <= max_side {
        return (g.clone(), 1.0);
    }
    let factor = max_side as f32 / long as f32;
    let dw = ((g.w as f32 * factor).round() as u32).max(1) as usize;
    let dh = ((g.h as f32 * factor).round() as u32).max(1) as usize;
    let (sw, sh) = (g.w as usize, g.h as usize);
    let mut data = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let y0 = y * sh / dh;
        let y1 = ((y + 1) * sh / dh).max(y0 + 1);
        for x in 0..dw {
            let x0 = x * sw / dw;
            let x1 = ((x + 1) * sw / dw).max(x0 + 1);
            let mut sum = 0u64;
            for yy in y0..y1 {
                let row = yy * sw;
                sum += g.data[row + x0..row + x1]
                    .iter()
                    .map(|&v| v as u64)
                    .sum::<u64>();
            }
            data.push((sum / ((y1 - y0) * (x1 - x0)) as u64) as u8);
        }
    }
    (
        Gray {
            w: dw as u32,
            h: dh as u32,
            data,
        },
        factor,
    )
}

fn upscale_nearest(g: &Gray, k: u32) -> Gray {
    let (dw, dh) = (g.w * k, g.h * k);
    let mut data = Vec::with_capacity(dw as usize * dh as usize);
    for y in 0..dh {
        let row = (y / k) as usize * g.w as usize;
        data.extend((0..dw).map(|x| g.data[row + (x / k) as usize]));
    }
    Gray { w: dw, h: dh, data }
}

fn pad(g: &Gray, border: u32) -> Gray {
    let (dw, dh) = (g.w + 2 * border, g.h + 2 * border);
    let mut data = vec![255u8; dw as usize * dh as usize];
    for y in 0..g.h as usize {
        let src = y * g.w as usize;
        let dst = (y + border as usize) * dw as usize + border as usize;
        data[dst..dst + g.w as usize].copy_from_slice(&g.data[src..src + g.w as usize]);
    }
    Gray { w: dw, h: dh, data }
}

fn crop_gray(g: &Gray, x: u32, y: u32, w: u32, h: u32) -> Gray {
    let mut data = Vec::with_capacity(w as usize * h as usize);
    for row in y..y + h {
        let start = row as usize * g.w as usize + x as usize;
        data.extend_from_slice(&g.data[start..start + w as usize]);
    }
    Gray { w, h, data }
}

/// White border of about four modules for a variant whose short side is `short_side` pixels.
fn quiet_border(short_side: u32) -> u32 {
    (short_side / 10).clamp(10, 80)
}

/// Enlargement that brings a tiny variant's short side to a few hundred pixels.
fn tiny_upscale(short_side: u32) -> u32 {
    let k = (TINY_VARIANT_SIDE / short_side.max(1)).clamp(2, 8);
    if short_side.saturating_mul(k) < 64 {
        8
    } else {
        k
    }
}

/// Maps a point in a scan variant back to the original image.
#[derive(Debug, Clone, Copy)]
struct Map {
    /// Original-image pixels per variant pixel.
    scale: f32,
    /// Where the original image's origin sits, in variant pixels.
    ox: f32,
    oy: f32,
}

impl Map {
    const IDENTITY: Map = Map {
        scale: 1.0,
        ox: 0.0,
        oy: 0.0,
    };

    fn to_source(self, x: f32, y: f32) -> (f32, f32) {
        ((x - self.ox) / self.scale, (y - self.oy) / self.scale)
    }

    /// Map of a variant obtained by adding `border` pixels on every side.
    fn padded(self, border: u32) -> Map {
        Map {
            scale: self.scale,
            ox: self.ox + border as f32,
            oy: self.oy + border as f32,
        }
    }

    /// Map of a variant enlarged `k` times with nearest-neighbour sampling.
    fn upscaled(self, k: u32) -> Map {
        Map {
            scale: self.scale * k as f32,
            ox: self.ox * k as f32,
            oy: self.oy * k as f32,
        }
    }

    /// Map of the region starting at variant pixel `(x, y)`.
    fn cropped(self, x: u32, y: u32) -> Map {
        Map {
            scale: self.scale,
            ox: self.ox - x as f32,
            oy: self.oy - y as f32,
        }
    }

    /// Map of a variant shrunk to `factor` of its size.
    fn shrunk(self, factor: f32) -> Map {
        Map {
            scale: self.scale * factor,
            ox: self.ox * factor,
            oy: self.oy * factor,
        }
    }
}

// ---------------------------------------------------------------------------
// Variants
// ---------------------------------------------------------------------------

/// One image handed to the decoder.
struct Variant {
    gray: Gray,
    map: Map,
    source: BarcodeSource,
    /// Bit planes and channel views are noisy, so only 2D symbologies are read from them.
    two_d_only: bool,
}

/// Decoder switches for one attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Settings {
    /// Spend more time looking for the code; needed for rotated and low-contrast codes.
    try_harder: bool,
    /// The image is exactly the code, with no quiet zone and nothing around it.
    pure: bool,
    /// Restrict decoding to the 2D symbologies.
    two_d_only: bool,
}

impl Settings {
    const PLAIN: Settings = Settings {
        try_harder: false,
        pure: false,
        two_d_only: false,
    };
    const HARDER: Settings = Settings {
        try_harder: true,
        pure: false,
        two_d_only: false,
    };
    const PURE: Settings = Settings {
        try_harder: true,
        pure: true,
        two_d_only: false,
    };
    const DEEP_2D: Settings = Settings {
        try_harder: true,
        pure: false,
        two_d_only: true,
    };
}

/// The displayed pixels: as they are, with a quiet zone, and enlarged when tiny.
fn pixel_variants(base: &Gray, map: Map) -> Vec<Variant> {
    let mut variants = Vec::new();
    let border = quiet_border(base.w.min(base.h));
    variants.push(Variant {
        gray: base.clone(),
        map,
        source: BarcodeSource::Pixels,
        two_d_only: false,
    });
    variants.push(Variant {
        gray: pad(base, border),
        map: map.padded(border),
        source: BarcodeSource::QuietZone,
        two_d_only: false,
    });
    let short = base.w.min(base.h);
    if short < TINY_VARIANT_SIDE && base.w.max(base.h) < 900 {
        let k = tiny_upscale(short).min(1800 / base.w.max(base.h));
        let enlarged = upscale_nearest(base, k);
        let map = map.upscaled(k);
        variants.push(Variant {
            gray: enlarged.clone(),
            map,
            source: BarcodeSource::Upscaled(k),
            two_d_only: false,
        });
        let border = quiet_border(short * k);
        variants.push(Variant {
            gray: pad(&enlarged, border),
            map: map.padded(border),
            source: BarcodeSource::Upscaled(k),
            two_d_only: false,
        });
    }
    variants
}

/// Offsets of the full-resolution regions that cover a side of `len` pixels with overlap.
fn crop_starts(len: u32) -> Vec<u32> {
    let step = (DEEP_MAX_SIDE as f32 * (1.0 - CROP_OVERLAP)) as u32;
    let mut starts = Vec::new();
    let mut start = 0;
    while start + DEEP_MAX_SIDE < len {
        starts.push(start);
        start += step;
    }
    starts.push(len.saturating_sub(DEEP_MAX_SIDE));
    starts
}

/// Overlapping full-resolution regions of an image too large to decode in one piece.
fn crop_variants(gray: &Gray) -> impl Iterator<Item = Variant> + '_ {
    let starts = if gray.w.max(gray.h) > DEEP_MAX_SIDE {
        crop_starts(gray.h)
    } else {
        Vec::new()
    };
    starts
        .into_iter()
        .flat_map(move |y| crop_starts(gray.w).into_iter().map(move |x| (x, y)))
        .map(move |(x, y)| {
            let (x1, y1) = (
                (x + DEEP_MAX_SIDE).min(gray.w),
                (y + DEEP_MAX_SIDE).min(gray.h),
            );
            Variant {
                gray: crop_gray(gray, x, y, x1 - x, y1 - y),
                map: Map::IDENTITY.cropped(x, y),
                source: BarcodeSource::Crop {
                    x,
                    y,
                    width: x1 - x,
                    height: y1 - y,
                },
                two_d_only: false,
            }
        })
}

/// Iterate over planes rather than retaining up to 64 full-size buffers. Check low bits of
/// every channel first, including native palette indices (not the palette-rendered colours).
fn plane_variants<'a>(
    img: &'a RgbaImageBuffer,
    native: Option<&'a NativeSampleBuffer>,
) -> impl Iterator<Item = Variant> + 'a {
    let samples = native.filter(|n| {
        n.width == img.width
            && n.height == img.height
            && (1..=4).contains(&n.channels_per_pixel)
            && n.samples.len() == img.pixels.len() / 4 * n.channels_per_pixel as usize
            && (matches!(n.bit_depth, 1 | 2 | 4 | 16) || n.color_type == crate::ColorType::Indexed)
    });
    let mut sources = Vec::new();
    for bit in 0..samples.map_or(8, |n| n.bit_depth) {
        for channel in 0..samples.map_or(4, |n| n.channels_per_pixel) {
            sources.push(BarcodeSource::BitPlane {
                channel,
                bit,
                native: samples.is_some(),
            });
        }
    }
    sources.extend((0..3).map(BarcodeSource::Channel));
    sources.into_iter().flat_map(move |source| {
        let plane = match source {
            BarcodeSource::Channel(ch) => to_channel_gray(img, ch as usize),
            BarcodeSource::BitPlane { channel, bit, .. } => {
                let binary = |v: u16| if v & (1 << bit) == 0 { 255 } else { 0 };
                let data = match samples {
                    Some(n) => n
                        .samples
                        .chunks_exact(n.channels_per_pixel as usize)
                        .map(|px| binary(px[channel as usize]))
                        .collect(),
                    None => img
                        .pixels
                        .chunks_exact(4)
                        .map(|px| binary(px[channel as usize] as u16))
                        .collect(),
                };
                Gray {
                    w: img.width,
                    h: img.height,
                    data,
                }
            }
            _ => unreachable!(),
        };
        let mut variants = Vec::with_capacity(2);
        if plane.data.iter().all(|&v| v == plane.data[0]) {
            return variants;
        }
        let (gray, factor) = if plane.w.max(plane.h) <= PLANE_MAX_SIDE {
            (plane, 1.)
        } else {
            shrink_to(&plane, PLANE_MAX_SIDE)
        };
        let map = Map::IDENTITY.shrunk(factor);
        if gray.w.min(gray.h) < TINY_VARIANT_SIDE && gray.w.max(gray.h) <= 450 {
            variants.push(Variant {
                gray: upscale_nearest(&gray, TINY_PLANE_UPSCALE),
                map: map.upscaled(TINY_PLANE_UPSCALE),
                source,
                two_d_only: true,
            });
        }
        variants.push(Variant {
            gray,
            map,
            source,
            two_d_only: true,
        });
        variants
    })
}

// ---------------------------------------------------------------------------
// Decoding
// ---------------------------------------------------------------------------

struct RawHit {
    text: String,
    raw: Vec<u8>,
    format: BarcodeFormat,
    points: Vec<(f32, f32)>,
    inverted: bool,
}

#[derive(Default)]
struct Collector {
    out: Vec<DecodedBarcode>,
}

impl Collector {
    /// Adds a code unless the same code was already reported from another variant. Returns
    /// whether it was added.
    fn push(&mut self, hit: DecodedBarcode) -> bool {
        let same_code = |a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)| {
            let overlap_w = (a.0 + a.2).min(b.0 + b.2) - a.0.max(b.0);
            let overlap_h = (a.1 + a.3).min(b.1 + b.3) - a.1.max(b.1);
            if (a.2 * a.3).min(b.2 * b.3) == 0. {
                return overlap_w >= 0. && overlap_h >= -3.;
            }
            overlap_w > 0.
                && overlap_h > 0.
                && overlap_w * overlap_h > 0.3 * (a.2 * a.3).min(b.2 * b.3)
        };
        let duplicate = self.out.iter().any(|prev| {
            prev.format_id == hit.format_id
                && prev.text == hit.text
                && match (prev.bbox, hit.bbox) {
                    (Some(a), Some(b)) => same_code(a, b),
                    _ => true,
                }
        });
        if duplicate {
            return false;
        }
        self.out.push(hit);
        true
    }
}

fn format_info(format: &BarcodeFormat) -> (&'static str, &'static str, bool) {
    use BarcodeFormat::*;
    match format {
        AZTEC => ("Aztec", "aztec", true),
        CODABAR => ("Codabar", "codabar", false),
        CODE_39 => ("Code 39", "code_39", false),
        CODE_93 => ("Code 93", "code_93", false),
        CODE_128 => ("Code 128", "code_128", false),
        DATA_MATRIX => ("Data Matrix", "data_matrix", true),
        EAN_8 => ("EAN-8", "ean_8", false),
        EAN_13 => ("EAN-13", "ean_13", false),
        ITF => ("ITF", "itf", false),
        MAXICODE => ("MaxiCode", "maxicode", true),
        PDF_417 => ("PDF417", "pdf417", true),
        QR_CODE => ("QR Code", "qr_code", true),
        MICRO_QR_CODE => ("Micro QR Code", "micro_qr", true),
        RECTANGULAR_MICRO_QR_CODE => ("rMQR", "rmqr", true),
        RSS_14 => ("GS1 DataBar", "gs1_databar", false),
        RSS_EXPANDED => ("GS1 DataBar Expanded", "gs1_databar_expanded", false),
        TELEPEN => ("Telepen", "telepen", false),
        UPC_A => ("UPC-A", "upc_a", false),
        UPC_E => ("UPC-E", "upc_e", false),
        UPC_EAN_EXTENSION => ("UPC/EAN Extension", "upc_ean_extension", false),
        DXFilmEdge => ("DX Film Edge", "dx_film_edge", false),
        _ => ("Unknown", "unknown", false),
    }
}

/// Decodes one image, reading normal and inverted codes.
fn decode_gray(g: &Gray, settings: Settings) -> Option<RawHit> {
    if g.w < 7 || g.h < 7 {
        return None;
    }
    let binarizer = HybridBinarizer::new(Luma8Source::new_with_slice(&g.data, g.w, g.h).ok()?);
    let mut bitmap = BinaryBitmap::new(binarizer);
    let mut hints = DecodeHints {
        TryHarder: Some(settings.try_harder),
        AlsoInverted: Some(true),
        ..DecodeHints::default()
    };
    if settings.pure {
        hints.PureBarcode = Some(true);
    }
    if settings.two_d_only {
        hints.PossibleFormats = Some(TWO_D_FORMATS.iter().copied().collect::<HashSet<_>>());
    }
    let mut reader = MultiFormatReader::default();
    let result = reader.decode_with_hints(&mut bitmap, &hints).ok()?;
    Some(raw_hit(&result))
}

fn raw_hit(result: &rxing::RXingResult) -> RawHit {
    let inverted = result
        .getRXingResultMetadata()
        .get(&RXingResultMetadataType::IS_INVERTED)
        .is_some_and(|value| matches!(value, RXingResultMetadataValue::IsInverted(true)));
    RawHit {
        text: result.getText().to_string(),
        raw: result.getRawBytes().to_vec(),
        format: *result.getBarcodeFormat(),
        points: result.getPoints().iter().map(|p| (p.x, p.y)).collect(),
        inverted,
    }
}

/// Bounds of a set of points, as `(x, y, width, height)`.
fn bbox_of(points: &[(f32, f32)]) -> Option<(f32, f32, f32, f32)> {
    let &(first_x, first_y) = points.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first_x, first_y, first_x, first_y);
    for &(x, y) in points {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    Some((x0, y0, x1 - x0, y1 - y0))
}

/// Converts a hit on a variant into a code located in the original image.
fn to_decoded(hit: RawHit, map: &Map, source: BarcodeSource) -> DecodedBarcode {
    let (name, id, is_2d) = format_info(&hit.format);
    let points = hit
        .points
        .iter()
        .map(|&(x, y)| map.to_source(x, y))
        .collect::<Vec<_>>();
    let bbox = bbox_of(&points).map(|(x, y, w, h)| (x.max(0.0), y.max(0.0), w, h));
    let payload_kind = classify_barcode_payload(&hit.text);
    DecodedBarcode {
        format: name.to_string(),
        format_id: id.to_string(),
        is_2d,
        url: (payload_kind == BarcodePayloadKind::Url).then(|| hit.text.trim().to_string()),
        payload_kind,
        raw_hex: hex_preview(&hit.raw),
        raw_bytes: hit.raw,
        text: hit.text,
        points,
        bbox,
        inverted: hit.inverted,
        source,
    }
}

fn hex_preview(bytes: &[u8]) -> String {
    const MAX_BYTES: usize = 64;
    let shown = bytes.len().min(MAX_BYTES);
    let mut out = String::with_capacity(shown * 2 + 3);
    for byte in &bytes[..shown] {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    if bytes.len() > shown {
        out.push('…');
    }
    out
}

/// Reads codes from one variant, blanking out each code as it is found so the next one can be
/// read. Returns how many codes were added to `collector`.
fn run_variant(
    variant: &Variant,
    settings: Settings,
    multi: bool,
    collector: &mut Collector,
) -> usize {
    let mut work = std::borrow::Cow::Borrowed(&variant.gray);
    let mut added = 0;
    for _ in 0..if multi { READS_PER_VARIANT } else { 1 } {
        if collector.out.len() >= MAX_CODES {
            break;
        }
        let Some(hit) = decode_gray(&work, settings) else {
            break;
        };
        let Some(bbox) = bbox_of(&hit.points) else {
            // Some pure matrix decoders do not return locations, so no masking is possible.
            if format_info(&hit.format).2
                && collector.push(to_decoded(hit, &variant.map, variant.source))
            {
                added += 1;
            }
            break;
        };
        let is_2d = format_info(&hit.format).2;
        // 1D readers occasionally read texture as a barcode. A real code decodes the same way
        // when its surroundings are removed; a misread of texture almost never repeats.
        if !is_2d && !confirms_1d(&hit, bbox, &work) {
            break;
        }
        if collector.push(to_decoded(hit, &variant.map, variant.source)) {
            added += 1;
        }
        if !multi {
            break;
        }
        blank_region(work.to_mut(), bbox);
    }
    added
}

/// Re-reads a 1D code from a crop of just its surroundings.
fn confirms_1d(hit: &RawHit, bbox: (f32, f32, f32, f32), work: &Gray) -> bool {
    let (x, y, w, h) = bbox;
    let (mx, my) = (w * 0.5 + 4.0, h * 1.5 + 8.0);
    let x0 = (x - mx).max(0.0) as u32;
    let y0 = (y - my).max(0.0) as u32;
    let x1 = (x + w + mx).min(work.w as f32).ceil() as u32;
    let y1 = (y + h + my).min(work.h as f32).ceil() as u32;
    let (cw, ch) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    if cw < 7 || ch < 7 {
        return false;
    }
    let crop = crop_gray(work, x0, y0, cw, ch);
    [Settings::PLAIN, Settings::HARDER]
        .into_iter()
        .any(|settings| {
            matches!(
                decode_gray(&crop, settings),
                Some(again) if again.text == hit.text
            )
        })
}

fn blank_region(g: &mut Gray, bbox: (f32, f32, f32, f32)) {
    let (x, y, w, h) = bbox;
    let margin = (w.max(h) * 0.15).max(4.0);
    let x0 = (x - margin).max(0.0) as u32;
    let y0 = (y - margin).max(0.0) as u32;
    let x1 = (x + w + margin).min(g.w as f32).ceil() as u32;
    let y1 = (y + h + margin).min(g.h as f32).ceil() as u32;
    for yy in y0..y1.min(g.h) {
        let row = yy as usize * g.w as usize;
        g.data[row + x0 as usize..row + x1.min(g.w) as usize].fill(255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ColorType;
    use rxing::{EncodeHints, MultiFormatWriter, Writer};

    /// Encodes `text` as a QR code and returns its modules (`true` = dark), without quiet zone.
    fn qr_modules(text: &str) -> Vec<Vec<bool>> {
        let hints = EncodeHints {
            Margin: Some("0".to_string()),
            ..Default::default()
        };
        let matrix = MultiFormatWriter
            .encode_with_hints(text, &BarcodeFormat::QR_CODE, 0, 0, &hints)
            .expect("encode test code");
        let width = (0..)
            .take_while(|&x| matrix.try_get(x, 0).is_some())
            .count();
        let height = (0..)
            .take_while(|&y| matrix.try_get(0, y).is_some())
            .count();
        (0..height)
            .map(|y| (0..width).map(|x| matrix.get(x as u32, y as u32)).collect())
            .collect()
    }

    /// Draws modules with `scale` pixels per module and a quiet zone of `quiet` modules.
    fn render_modules(
        modules: &[Vec<bool>],
        scale: u32,
        quiet: u32,
        dark: [u8; 3],
        light: [u8; 3],
    ) -> RgbaImageBuffer {
        let n = modules.len() as u32;
        let side = (n + 2 * quiet) * scale;
        let mut pixels = Vec::with_capacity(side as usize * side as usize * 4);
        for y in 0..side {
            for x in 0..side {
                let (mx, my) = (x / scale, y / scale);
                let in_code = mx >= quiet && my >= quiet && mx < quiet + n && my < quiet + n;
                let is_dark = in_code && modules[(my - quiet) as usize][(mx - quiet) as usize];
                let c = if is_dark { dark } else { light };
                pixels.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        RgbaImageBuffer {
            width: side,
            height: side,
            pixels,
        }
    }

    /// Small deterministic generator, so noisy test images are the same on every run.
    struct Rng(u64);

    impl Rng {
        fn byte(&mut self) -> u8 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 56) as u8
        }
    }

    const BLACK: [u8; 3] = [0, 0, 0];
    const WHITE: [u8; 3] = [255, 255, 255];

    #[test]
    fn prompt_checks_finders_without_a_payload() {
        let image = render_modules(&qr_modules("prompt"), 4, 4, BLACK, WHITE);
        assert!(has_code_candidate(&image));
        assert!(has_code_candidate(&render_modules(
            &qr_modules("test"),
            1,
            4,
            WHITE,
            BLACK
        )));
        let blank = RgbaImageBuffer::new_transparent(50, 50);
        assert!(!has_code_candidate(&blank));
    }

    #[test]
    fn repair_rejects_uniform_and_malformed_images() {
        let mut image = RgbaImageBuffer::new_transparent(1024, 1024);
        image.pixels.fill(0);
        for p in image.pixels.chunks_exact_mut(4) {
            p[3] = 255;
        }
        assert!(repair_qr_finder_patterns(&image).is_none());
        assert!(repair_qr_finder_patterns(&RgbaImageBuffer {
            width: u32::MAX,
            height: 1024,
            pixels: vec![],
        })
        .is_none());
    }

    #[test]
    fn quick_scan_reads_a_visible_qr_code() {
        let img = render_modules(&qr_modules("flag{lovely_png}"), 6, 4, BLACK, WHITE);
        let hits = scan_barcodes(&img, BarcodeScanLevel::Quick);
        assert_eq!(hits.len(), 1, "{hits:#?}");
        assert_eq!(hits[0].text, "flag{lovely_png}");
        assert_eq!(hits[0].format_id, "qr_code");
        assert!(hits[0].is_2d);
        assert!(!hits[0].inverted);
        assert_eq!(hits[0].payload_kind, BarcodePayloadKind::Text);
        // The code covers 21 of the 29 modules, so its box must cover most of the image.
        let (_, _, w, _) = hits[0].bbox.expect("located");
        assert!(w > img.width as f32 * 0.6, "bbox {:?}", hits[0].bbox);
    }

    #[test]
    fn quick_scan_reads_an_inverted_qr_code() {
        let img = render_modules(&qr_modules("https://example.com/ctf"), 6, 4, WHITE, BLACK);
        let hits = scan_barcodes(&img, BarcodeScanLevel::Quick);
        assert_eq!(hits.len(), 1, "{hits:#?}");
        assert_eq!(hits[0].text, "https://example.com/ctf");
        assert!(hits[0].inverted);
        assert_eq!(hits[0].payload_kind, BarcodePayloadKind::Url);
        assert_eq!(hits[0].url.as_deref(), Some("https://example.com/ctf"));
    }

    #[test]
    fn quick_scan_reads_a_tiny_qr_code() {
        // One pixel per module: 21 modules plus a 4-module quiet zone.
        let img = render_modules(&qr_modules("tiny"), 1, 4, BLACK, WHITE);
        assert_eq!((img.width, img.height), (29, 29));
        let hits = scan_barcodes(&img, BarcodeScanLevel::Quick);
        assert_eq!(hits.len(), 1, "{hits:#?}");
        assert_eq!(hits[0].text, "tiny");
    }

    #[test]
    fn quick_scan_reads_a_qr_code_without_quiet_zone() {
        let img = render_modules(&qr_modules("no quiet zone"), 6, 0, BLACK, WHITE);
        let hits = scan_barcodes(&img, BarcodeScanLevel::Quick);
        assert_eq!(hits.len(), 1, "{hits:#?}");
        assert_eq!(hits[0].text, "no quiet zone");
    }

    #[test]
    fn quick_scan_reads_data_matrix_and_aztec() {
        for (text, format, id) in [
            (
                "flag{data_matrix}",
                BarcodeFormat::DATA_MATRIX,
                "data_matrix",
            ),
            ("flag{aztec}", BarcodeFormat::AZTEC, "aztec"),
        ] {
            let matrix = MultiFormatWriter
                .encode_with_hints(text, &format, 0, 0, &EncodeHints::default())
                .expect("encode test code");
            let width = (0..)
                .take_while(|&x| matrix.try_get(x, 0).is_some())
                .count();
            let height = (0..)
                .take_while(|&y| matrix.try_get(0, y).is_some())
                .count();
            let mut img = RgbaImageBuffer {
                width: width as u32,
                height: height as u32,
                pixels: Vec::new(),
            };
            for y in 0..height {
                for x in 0..width {
                    let shade = if matrix.get(x as u32, y as u32) {
                        0
                    } else {
                        255
                    };
                    img.pixels.extend_from_slice(&[shade, shade, shade, 255]);
                }
            }
            let hits = scan_barcodes(&img, BarcodeScanLevel::Quick);
            assert_eq!(hits.len(), 1, "{id}: {hits:#?}");
            assert_eq!(hits[0].text, text, "{id}");
            assert_eq!(hits[0].format_id, id);
        }
    }

    #[test]
    fn quick_scan_finds_no_code_in_a_plain_image() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let mut img = RgbaImageBuffer {
            width: 640,
            height: 480,
            pixels: Vec::new(),
        };
        for y in 0..480u32 {
            for x in 0..640u32 {
                let base = ((x * 255 / 639) as u16 + (y * 60 / 479) as u16) as u8;
                img.pixels
                    .extend_from_slice(&[base, base / 2, rng.byte(), 255]);
            }
        }
        assert!(scan_barcodes(&img, BarcodeScanLevel::Quick).is_empty());
    }

    #[test]
    fn deep_scan_finds_a_qr_code_hidden_in_the_least_significant_bit() {
        let modules = qr_modules("flag{in_lsb}");
        let (n, margin) = (modules.len(), 20);
        let side = n + 2 * margin;
        let mut rng = Rng(0x1234_5678_9ABC_DEF0);
        let mut img = RgbaImageBuffer {
            width: side as u32,
            height: side as u32,
            pixels: Vec::new(),
        };
        for y in 0..side {
            for x in 0..side {
                let (g, b) = (rng.byte(), rng.byte());
                let mut r = rng.byte();
                let in_code = x >= margin && y >= margin && x < margin + n && y < margin + n;
                let dark = in_code && modules[y - margin][x - margin];
                // The code lives in bit 0 of red only; nothing of it is visible.
                r = if dark { r | 1 } else { r & 0xFE };
                img.pixels.extend_from_slice(&[r, g, b, 255]);
            }
        }
        assert!(scan_barcodes(&img, BarcodeScanLevel::Quick).is_empty());
        let hits = scan_barcodes(&img, BarcodeScanLevel::Deep);
        assert!(
            hits.iter().any(|hit| hit.text == "flag{in_lsb}"
                && matches!(
                    hit.source,
                    BarcodeSource::BitPlane {
                        channel: 0,
                        bit: 0,
                        ..
                    }
                )),
            "{hits:#?}"
        );
    }

    #[test]
    fn deep_scan_reads_two_codes_from_one_image() {
        let (first, second) = (qr_modules("first code"), qr_modules("second code"));
        let (scale, gap) = (4u32, 12u32);
        let left = render_modules(&first, scale, gap, BLACK, WHITE);
        let right = render_modules(&second, scale, gap, BLACK, WHITE);
        // Place the second code to the right of the first.
        let row = left.width as usize * 4;
        let pixels = left
            .pixels
            .chunks_exact(row)
            .zip(right.pixels.chunks_exact(row))
            .flat_map(|(l, r)| l.iter().chain(r))
            .copied()
            .collect();
        let img = RgbaImageBuffer {
            width: left.width * 2,
            height: left.height,
            pixels,
        };
        let hits = scan_barcodes(&img, BarcodeScanLevel::Deep);
        let texts: Vec<&str> = hits.iter().map(|hit| hit.text.as_str()).collect();
        assert_eq!(
            repair_qr_with_progress(&img, |_, _| true).unwrap_err(),
            "Multiple QR codes"
        );
        assert!(
            texts.contains(&"first code") && texts.contains(&"second code"),
            "{texts:?}"
        );
    }

    #[test]
    fn deep_scan_reads_bit_planes_of_16_bit_samples() {
        // A code stored in the low bit of 16-bit samples is invisible in the 8-bit rendering.
        let modules = qr_modules("flag{16bit}");
        let (n, quiet) = (modules.len(), 4);
        let side = (n + 2 * quiet) as u32;
        let img = RgbaImageBuffer {
            width: side,
            height: side,
            pixels: vec![255; side as usize * side as usize * 4],
        };
        let samples = (0..side * side)
            .map(|i| {
                let (x, y) = ((i % side) as usize, (i / side) as usize);
                let in_code = x >= quiet && y >= quiet && x < quiet + n && y < quiet + n;
                u16::from(in_code && modules[y - quiet][x - quiet])
            })
            .collect();
        let native = NativeSampleBuffer {
            width: side,
            height: side,
            color_type: ColorType::Grayscale,
            bit_depth: 16,
            channels_per_pixel: 1,
            samples,
        };
        assert!(scan_barcodes(&img, BarcodeScanLevel::Deep).is_empty());
        let hits = scan_barcodes_native(&img, Some(&native), BarcodeScanLevel::Deep);
        assert!(
            hits.iter().any(|hit| hit.text == "flag{16bit}"
                && matches!(
                    hit.source,
                    BarcodeSource::BitPlane {
                        native: true,
                        bit: 0,
                        ..
                    }
                )),
            "{hits:#?}"
        );
    }

    #[test]
    fn deep_scan_finds_a_small_code_inside_a_large_image() {
        let modules = qr_modules("flag{far_away}");
        let (n, scale) = (modules.len() as u32, 4);
        let (width, height) = (2600u32, 2400u32);
        let (code_x, code_y) = (2150u32, 1900u32);
        let mut rng = Rng(0x0DDB_10CA_5EED_1234);
        let mut img = RgbaImageBuffer {
            width,
            height,
            pixels: Vec::new(),
        };
        for y in 0..height {
            for x in 0..width {
                let in_code =
                    x >= code_x && y >= code_y && x < code_x + n * scale && y < code_y + n * scale;
                let shade = if in_code {
                    if modules[((y - code_y) / scale) as usize][((x - code_x) / scale) as usize] {
                        0
                    } else {
                        255
                    }
                } else {
                    rng.byte()
                };
                img.pixels.extend_from_slice(&[shade, shade, shade, 255]);
            }
        }
        let hits = scan_barcodes(&img, BarcodeScanLevel::Deep);
        assert!(
            hits.iter().any(|hit| hit.text == "flag{far_away}"),
            "{hits:#?}"
        );
    }

    #[test]
    fn repair_restores_missing_finder_patterns() {
        let modules = qr_modules("flag{no_finders}");
        let (n, scale, quiet) = (modules.len() as u32, 4, 2);
        let mut img = render_modules(&modules, scale, quiet, BLACK, WHITE);
        let white = |img: &mut RgbaImageBuffer, mx: u32, my: u32| {
            for y in (quiet + my) * scale..(quiet + my + 7) * scale {
                for x in (quiet + mx) * scale..(quiet + mx + 7) * scale {
                    let i = (y * img.width + x) as usize * 4;
                    img.pixels[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        };
        for (mx, my) in [(0, 0), (n - 7, 0), (0, n - 7)] {
            white(&mut img, mx, my);
        }
        assert!(scan_barcodes(&img, BarcodeScanLevel::Quick).is_empty());

        let repair = repair_qr_finder_patterns(&img).expect("repair");
        assert_eq!(repair.mode, QrRepairMode::DrawnOnCorners);
        assert_eq!(repair.module_px, scale as f32);
        assert_eq!(repair.changed_modules.len(), 99);
        assert!(repair.image == render_modules(&modules, 8, 4, BLACK, WHITE));
        assert_eq!(repair.decoded.len(), 1, "{:#?}", repair.decoded);
        assert_eq!(repair.decoded[0].text, "flag{no_finders}");
    }

    #[test]
    fn repair_restores_data_and_reports_only_changed_cells() {
        let original = qr_modules("LovelyPic");
        let mut torn = original.clone();
        for row in &mut torn[10..12] {
            for value in &mut row[10..12] {
                *value = !*value;
            }
        }
        let source = render_modules(&torn, 5, 4, BLACK, WHITE);
        let result = repair_qr_finder_patterns(&source).unwrap();
        assert_eq!(result.decoded[0].text, "LovelyPic");
        assert_eq!(
            result.changed_modules,
            [(10, 10), (11, 10), (10, 11), (11, 11)]
        );
        let marked = result.marked_preview();
        assert!(marked != result.image);
        assert_eq!(marked.get_pixel(0, 0), Some([255; 4]));
        assert_ne!(marked.get_pixel(112, 112), result.image.get_pixel(112, 112));
        assert!(result.image == render_modules(&original, 8, 4, BLACK, WHITE));
        assert!(source == render_modules(&torn, 5, 4, BLACK, WHITE));
        let again = repair_qr_finder_patterns(&result.image).unwrap();
        assert!(again.changed_modules.is_empty());
        assert!(again.image == result.image);
    }

    #[test]
    fn repair_recovers_both_lost_format_strips_and_a_missing_finder() {
        let original = qr_modules("format recovery");
        let mut torn = original.clone();
        let n = torn.len();
        for (y, row) in torn.iter_mut().enumerate() {
            for (x, v) in row.iter_mut().enumerate() {
                if (x <= 8 && y <= 8) || (y == 8 && x >= n - 8) || (x == 8 && y >= n - 7) {
                    *v = false;
                }
            }
        }
        let result = repair_qr_finder_patterns(&render_modules(&torn, 6, 0, BLACK, WHITE)).unwrap();
        assert_eq!(result.decoded[0].text, "format recovery");
        assert!(result.image == render_modules(&original, 8, 4, BLACK, WHITE));
    }

    #[test]
    fn repair_handles_rotated_inverted_and_mirrored_codes() {
        let original = qr_modules("rotation");
        let n = original.len();
        let mut torn = original.clone();
        for row in &mut torn[..7] {
            row[..7].fill(false);
        }
        for mirror in [true, false] {
            let mut rotated = torn.clone();
            for (y, row) in torn.iter().enumerate() {
                for (x, value) in row.iter().enumerate() {
                    rotated[x][if mirror { y } else { n - 1 - y }] = *value;
                }
            }
            let image = render_modules(&rotated, 4, 4, WHITE, BLACK);
            let repair = repair_qr_finder_patterns(&image).unwrap();
            assert_eq!(repair.decoded[0].text, "rotation");
            assert_eq!(repair.changed_modules.len(), 33);
            assert!(repair.image == render_modules(&original, 8, 4, BLACK, WHITE));
        }
    }

    #[test]
    fn repair_preserves_binary_data_and_version_information() {
        use crate::qr::{scan_qr, QrMode};
        use qrcode::{Color, EcLevel, QrCode, Version};
        let data = [0x80, 0xff, 0, 1, 0x7f, 0x42, 0, 0xca, 0xfe];
        let qr = QrCode::with_version(data, Version::Normal(7), EcLevel::H).unwrap();
        let original: Vec<Vec<_>> = qr
            .to_colors()
            .chunks(qr.width())
            .map(|row| row.iter().map(|&v| v == Color::Dark).collect())
            .collect();
        let mut torn = original.clone();
        let n = torn.len();
        for row in &mut torn[..6] {
            row[n - 11..n - 8].fill(false);
        }
        for row in &mut torn[n - 11..n - 8] {
            row[..6].fill(false);
        }
        for row in &mut torn[12..17] {
            row[15..20].fill(true);
        }
        let result = repair_qr_finder_patterns(&render_modules(&torn, 4, 4, BLACK, WHITE)).unwrap();
        assert_eq!(result.version, 7);
        assert_eq!(result.decoded.len(), 1);
        assert!(result.image == render_modules(&original, 8, 4, BLACK, WHITE));
        let hits = scan_qr(&result.image, QrMode::Quick, |_, _, _| true).unwrap();
        assert_eq!(hits[0].bytes, data);
    }

    #[test]
    fn repair_only_previews_if_data_is_lost_and_can_be_cancelled() {
        let mut torn = qr_modules("irrecoverable");
        for row in &mut torn[9..] {
            row[9..].fill(false);
        }
        let img = render_modules(&torn, 5, 4, BLACK, WHITE);
        assert_eq!(
            repair_qr_with_progress(&img, |done, _| done < 1).unwrap_err(),
            "Cancelled"
        );
        let result = repair_qr_finder_patterns(&img).expect("locator grid");
        assert!(result.decoded.is_empty());
        assert!(result.image == render_modules(&torn, 8, 4, BLACK, WHITE));
    }

    #[test]
    fn repair_handles_three_torn_corners_including_format_bits() {
        let original = qr_modules("torn");
        let n = original.len();
        let mut torn = original.clone();
        for (y, row) in torn.iter_mut().enumerate() {
            for (x, value) in row.iter_mut().enumerate() {
                if (x < 9 && (y < 9 || y >= n - 9)) || (x >= n - 9 && y < 9) {
                    *value = false;
                }
            }
        }
        let source = render_modules(&torn, 5, 4, BLACK, WHITE);
        let mut progress = Vec::new();
        let result = repair_qr_with_progress(&source, |done, total| {
            progress.push((done, total));
            true
        })
        .unwrap()
        .unwrap();
        let total = progress[0].1;
        assert_eq!(progress[0].0, 0);
        assert_eq!(progress.last(), Some(&(total, total)));
        assert!(progress
            .windows(2)
            .all(|pair| pair[0].0 < pair[1].0 && pair[1].1 == total));
        assert_eq!(result.decoded[0].text, "torn");
        assert!(result.image == render_modules(&original, 8, 4, BLACK, WHITE));
    }

    #[test]
    fn repair_ignores_isolated_specks_in_the_quiet_zone() {
        let original = qr_modules("faded ink");
        let mut torn = original.clone();
        for row in &mut torn[..7] {
            row[..7].fill(false);
        }
        let mut source = render_modules(&torn, 6, 4, BLACK, WHITE);
        for (x, y) in [(3, 2), (source.width - 4, 15), (80, source.height - 1)] {
            source.set_pixel(x, y, [0, 0, 0, 255]);
        }
        let result = repair_qr_finder_patterns(&source).unwrap();
        assert_eq!(result.decoded[0].text, "faded ink");
        assert!(result.image == render_modules(&original, 8, 4, BLACK, WHITE));
    }

    #[test]
    fn repair_preserves_sparse_edges_of_large_grids() {
        use qrcode::{Color, EcLevel, QrCode, Version};
        let qr = QrCode::with_version("V40H", Version::Normal(40), EcLevel::H).unwrap();
        let n = qr.width();
        let mut torn: Vec<Vec<_>> = qr
            .to_colors()
            .chunks(n)
            .map(|row| row.iter().map(|&v| v == Color::Dark).collect())
            .collect();
        for row in &mut torn[..7] {
            row[..7].fill(false);
            row[n - 7..].fill(false);
        }
        for row in &mut torn[n - 7..] {
            row[..7].fill(false);
        }
        // One dark module remains in the first column. It must be sampled
        // rather than reconstructed and counted as a change.
        assert_eq!(torn.iter().filter(|row| row[0]).count(), 1);
        let source = render_modules(&torn, 5, 4, BLACK, WHITE);
        let result = repair_qr_finder_patterns(&source).unwrap();
        assert_eq!(result.decoded[0].text, "V40H");
        assert_eq!(result.changed_modules.len(), 99);
    }

    #[test]
    fn repair_preserves_the_inner_grid_preview_when_all_edges_are_cropped() {
        let original = qr_modules("frame");
        let n = original.len();
        let inner: Vec<_> = original[7..n - 7]
            .iter()
            .map(|row| row[7..n - 7].to_vec())
            .collect();
        let img = render_modules(&inner, 5, 2, BLACK, WHITE);
        let result = repair_qr_finder_patterns(&img).unwrap();
        assert_eq!(result.mode, QrRepairMode::Framed { border_modules: 7 });
        assert!(result.decoded.is_empty());
        assert_eq!(result.image.width, 29 * 8);
    }

    #[test]
    fn repair_does_not_frame_random_pixels() {
        let mut rng = Rng(0x6475_6374);
        for side in [33, 77, 288] {
            let mut image = RgbaImageBuffer::new_transparent(side, side);
            for pixel in image.pixels.chunks_exact_mut(4) {
                let value = rng.byte();
                pixel.copy_from_slice(&[value, value, value, 255]);
            }
            assert!(repair_qr_finder_patterns(&image).is_none());
        }
    }

    #[test]
    fn repair_gives_up_on_a_blank_image() {
        let img = RgbaImageBuffer {
            width: 40,
            height: 40,
            pixels: vec![255; 40 * 40 * 4],
        };
        assert!(repair_qr_finder_patterns(&img).is_none());
    }

    #[test]
    fn classifies_payloads() {
        for (text, kind) in [
            ("https://a.test/x", BarcodePayloadKind::Url),
            ("WIFI:T:WPA;S:name;P:pw;;", BarcodePayloadKind::Wifi),
            ("geo:31.2,121.4", BarcodePayloadKind::Geo),
            ("mailto:a@b.test", BarcodePayloadKind::Email),
            ("tel:+8613800000000", BarcodePayloadKind::Phone),
            ("smsto:10086:hi", BarcodePayloadKind::Sms),
            ("flag{a}", BarcodePayloadKind::Text),
            ("\u{1}\u{2}\u{3}\u{4}", BarcodePayloadKind::Binary),
            ("", BarcodePayloadKind::Text),
        ] {
            assert_eq!(classify_barcode_payload(text), kind, "{text:?}");
        }
    }
}
