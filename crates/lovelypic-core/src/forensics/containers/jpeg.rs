//! Scans the main JPEG only. Never treat EXIF thumbnails, entropy bytes
//! or trailers as markers, and never infer coefficients from pixel LSBs.
use super::{
    steghide, DeepSearchCategory, DeepSearchFinding, DeepSearchTarget, RgbaImageBuffer, Scan,
    StegoProofStep, MAX_RAW_PIXELS,
};
use libjpeg_turbo_rs::{common::quant_table::NATURAL_ORDER, read_coefficients, JpegCoefficients};

#[derive(Default)]
pub(super) struct Header {
    pub(super) end: usize,
    frames: usize,
    scans: usize,
    supported: bool,
    baseline_420: bool,
    packed_dqt: bool,
    packed_dht: bool,
    weeks: Option<(usize, usize)>,
    gd: Option<(usize, usize)>,
}

impl Header {
    pub(super) fn observe(&mut self, marker: u8, offset: usize, data: &[u8]) {
        match marker {
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                self.frames += 1;
                self.supported = matches!(marker, 0xc0..=0xc2) && bounded_frame(data);
                self.baseline_420 = marker == 0xc0
                    && data.get(5..) == Some(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
            }
            0xda => self.scans += 1,
            0xdb if data.len() == 130 && data[0] == 0 && data[65] == 1 => self.packed_dqt = true,
            0xc4 if data.len() == 416
                && [data[0], data[29], data[208], data[237]] == [0, 0x10, 1, 0x11] =>
            {
                self.packed_dht = true
            }
            0xfe if self.scans == 0 && data.len() <= 80 => {
                // Westfeld's Java encoder writes a length two bytes short.
                let text = data.trim_ascii();
                if matches!(
                    text,
                    b"JPEG Encoder Copyright 1998, James R. Weeks and BioElectroMech."
                        | b"JPEG Encoder Copyright 1998, James R. Weeks and BioElectroMech"
                ) {
                    self.weeks = Some((offset, data.len()));
                } else if text == b"CREATOR: gd-jpeg v1.0 (using IJG JPEG v62), quality = 80" {
                    self.gd = Some((offset, data.len()));
                }
            }
            _ => {}
        }
    }

    pub(super) fn inspect(
        self,
        bytes: &[u8],
        pixels: &RgbaImageBuffer,
        passphrase: &str,
        scan: &mut Scan,
    ) {
        if self.frames != 1 || self.scans == 0 {
            return;
        }
        // Real gd/libjpeg uses separate tables. A generic gd comment alone
        // is common in ordinary photos and does not identify the F5 encoder.
        let java_layout =
            self.baseline_420 && self.scans == 1 && self.packed_dqt && self.packed_dht;
        let signature = self.weeks.or(self.gd.filter(|_| java_layout));
        let mut estimate = None;
        if self.supported && self.scans <= 32 && self.end <= 64 << 20 {
            let decoded = std::panic::catch_unwind(|| read_coefficients(&bytes[..self.end]));
            if let Ok(Ok(jpeg)) = decoded {
                let (count, parities) = sample_parities(&jpeg);
                steghide::jpeg(count, &parities, passphrase, scan);
                estimate = calibrate(&jpeg, pixels);
                scan.f5_calibrated = estimate.is_some();
            }
        } else {
            scan.limited = true;
        }

        let shrinkage = estimate.filter(Estimate::consistent);
        if signature.is_none() && shrinkage.is_none() {
            return;
        }
        let mut proof_steps = Vec::new();
        let mut evidence = Vec::new();
        let (mut where_zh, mut where_en) = (String::new(), String::new());
        let mut preview = String::new();
        if let Some((offset, len)) = signature {
            // Replace this exact COM field, keeping unrelated comments and
            // trailers. Encoder information is not an extracted secret.
            scan.findings.retain(|f| {
                !matches!(f.target, DeepSearchTarget::ChunkStructure {
                file_offset: Some(pos), .. } if pos == offset)
            });
            preview = String::from_utf8_lossy(&bytes[offset..offset + len])
                .trim()
                .to_string();
            where_zh = format!("JPEG COM 注释 · 0x{offset:X}");
            where_en = format!("JPEG COM at 0x{offset:X}");
            let encoder = if self.weeks.is_some() {
                "James R. Weeks"
            } else {
                "gd-jpeg v1.0"
            };
            evidence.push(if java_layout {
                format!("{encoder} · SOF0 4:2:0 · DQT 130 B · DHT 416 B")
            } else {
                format!("{encoder} · COM")
            });
            proof_steps.push(StegoProofStep {
                title_zh: "核对主图编码器特征".into(),
                title_en: "Check the main image encoder".into(),
                detail_zh: format!("{where_zh} · {}", evidence[0]),
                detail_en: format!("{where_en} · {}", evidence[0]),
                bit_samples: Vec::new(),
                assembled_bits: None,
                result_byte_hex: None,
                result_char: None,
            });
        }
        if let Some(stats) = shrinkage {
            if signature.is_none() {
                where_zh = "JPEG 亮度分量 · 量化 DCT 系数".into();
                where_en = "JPEG luminance · quantized DCT coefficients".into();
            }
            let [x, y, xy] = stats.beta;
            let ratios = format!("β(1,0)={x:.3} · β(0,1)={y:.3} · β(1,1)={xy:.3}");
            evidence.push(format!("{} blocks · {ratios}", stats.blocks));
            proof_steps.push(StegoProofStep {
                title_zh: "比较三个低频位置的系数直方图".into(),
                title_en: "Compare three low-frequency histograms".into(),
                detail_zh: format!("将 8×8 网格横纵各移 4 像素，用原量化表估计参考分布。三个位置均出现系数向零收缩的迹象。{ratios}"),
                detail_en: format!("Estimate a reference on a grid shifted 4 pixels each way with the original quantization table. All three modes suggest shrinkage toward zero. {ratios}"),
                bit_samples: Vec::new(),
                assembled_bits: None, result_byte_hex: None, result_char: None,
            });
        }
        let (headline_zh, headline_en, confidence) = match (signature, shrinkage) {
            (Some(_), Some(_)) => (
                "疑似 F5 隐写 · 编码器与系数特征吻合",
                "Possible F5 · encoder and shrinkage match",
                90.,
            ),
            (Some(_), None) => (
                "疑似 F5 编码器特征",
                "Possible F5 encoder trace",
                if java_layout { 78. } else { 60. },
            ),
            _ => (
                "疑似 F5 隐写 · 系数收缩",
                "Possible F5 · coefficient shrinkage",
                55.,
            ),
        };
        let method = match (signature, shrinkage) {
            (Some(_), Some(_)) => (
                "核对 JPEG 标记段和低频系数收缩",
                "Check JPEG markers and low-frequency shrinkage",
            ),
            (Some(_), None) => (
                "核对 JPEG 注释与编码结构",
                "Check JPEG comments and marker layout",
            ),
            _ => (
                "对比原始与错位重采样的 DCT 直方图",
                "Compare original and shifted-grid DCT histograms",
            ),
        };
        scan.add_tool_finding(DeepSearchFinding {
            id: 0, category: DeepSearchCategory::StegoTool, confidence,
            headline_zh: headline_zh.into(), headline_en: headline_en.into(),
            where_zh, where_en, method_zh: method.0.into(), method_en: method.1.into(),
            tech_spec: format!("F5 · {}", evidence.join(" · ")),
            explain_zh: "其他软件可能使用相同编码器，重复压缩也会改变系数分布。仅凭这些线索无法确认存在隐藏内容。".into(),
            explain_en: "Other software can share this encoder. Recompression can also change coefficient counts. These clues cannot confirm a hidden payload.".into(),
            preview_text: preview, copy_text: None, proof_steps,
            target: DeepSearchTarget::ChunkStructure {
                chunk_indices: Vec::new(),
                highlight_label_zh: "F5 线索".into(), highlight_label_en: "F5 trace".into(),
                file_offset: signature.map(|s| s.0),
                byte_len: signature.map_or(0, |s| s.1),
                preview_png_bytes: None,
            },
            carved_bytes: None, carved_extension: None,
            zip_entries: Vec::new(), openable_png_bytes: None,
        });
    }
}

// Bound the padded block allocation before handing untrusted SOF data to
// the decoder. A very narrow or very tall image can have substantial padding.
fn bounded_frame(data: &[u8]) -> bool {
    let [8, yh, yl, xh, xl, count, components @ ..] = data else {
        return false;
    };
    let w = usize::from(u16::from_be_bytes([*xh, *xl]));
    let h = usize::from(u16::from_be_bytes([*yh, *yl]));
    if w == 0
        || h == 0
        || !matches!(count, 1 | 3 | 4)
        || components.len() != usize::from(*count) * 3
    {
        return false;
    }
    let (mut max_h, mut max_v, mut blocks) = (0, 0, 0);
    for c in components.chunks_exact(3) {
        let (x, y) = (usize::from(c[1] >> 4), usize::from(c[1] & 15));
        if !(1..=4).contains(&x) || !(1..=4).contains(&y) {
            return false;
        }
        max_h = max_h.max(x);
        max_v = max_v.max(y);
        blocks += x * y;
    }
    w * h <= MAX_RAW_PIXELS
        && w.div_ceil(8 * max_h) * h.div_ceil(8 * max_v) <= (3 * MAX_RAW_PIXELS / 64) / blocks
}

// steghide walks libjpeg's unpadded component grids in natural coefficient
// order, including the DC coefficient and skipping all zero values.
fn sample_parities(jpeg: &JpegCoefficients) -> (usize, Vec<u8>) {
    let max_h = jpeg
        .components
        .iter()
        .map(|c| c.h_sampling)
        .max()
        .unwrap_or(1);
    let max_v = jpeg
        .components
        .iter()
        .map(|c| c.v_sampling)
        .max()
        .unwrap_or(1);
    let mut out = Vec::new();
    let mut count = 0;
    for c in &jpeg.components {
        let w = (jpeg.width as usize * c.h_sampling as usize).div_ceil(8 * max_h as usize);
        let h = (jpeg.height as usize * c.v_sampling as usize).div_ceil(8 * max_v as usize);
        for row in c.blocks.chunks_exact(c.blocks_x).take(h) {
            for block in &row[..w] {
                for i in NATURAL_ORDER {
                    if block[i] != 0 {
                        // One bit per nonzero value, at most 6 MiB.
                        if count % 8 == 0 {
                            out.push(0);
                        }
                        out[count / 8] |= ((block[i] & 1) as u8) << (count % 8);
                        count += 1;
                    }
                }
            }
        }
    }
    (count, out)
}

#[derive(Clone, Copy)]
struct Estimate {
    blocks: usize,
    beta: [f64; 3],
}

impl Estimate {
    // Conservative heuristic. Large disagreement is common with strong
    // directional patterns and double compression. Never call this proof.
    fn consistent(&self) -> bool {
        let min = self.beta.into_iter().fold(f64::INFINITY, f64::min);
        let max = self.beta.into_iter().fold(f64::NEG_INFINITY, f64::max);
        min >= 0.12 && max <= 0.58 && max - min <= 0.16 && self.beta.iter().sum::<f64>() >= 0.60
    }
}

// Fridrich, Goljan & Hogea, "Steganalysis of JPEG Images: Breaking the F5
// Algorithm", Eq. 3. Compare |AC| bins 0 and 1 with a grid shifted (4,4).
// Derive only the three required coefficients, using the source quantizers.
fn calibrate(jpeg: &JpegCoefficients, pixels: &RgbaImageBuffer) -> Option<Estimate> {
    const MODES: [usize; 3] = [1, 8, 9];
    let (w, h) = (usize::from(jpeg.width), usize::from(jpeg.height));
    let luma = jpeg.components.first()?;
    if !matches!(jpeg.components.len(), 1 | 3)
        || luma.component_id != 1
        || jpeg.adobe_transform == Some(0)
        || super::effective_dims(pixels) != Some((w, h))
        || w < 12
        || h < 12
        || jpeg
            .components
            .iter()
            .any(|c| c.h_sampling > luma.h_sampling || c.v_sampling > luma.v_sampling)
    {
        return None;
    }
    let (cols, rows) = ((w - 4) / 8, (h - 4) / 8);
    let blocks = (cols * rows).min(65_536);
    if blocks < 2048 {
        return None;
    }
    let table = jpeg.quant_tables.get(luma.quant_table_index as usize)?;
    let q = MODES.map(|k| f64::from(table[k]));
    if q.contains(&0.) {
        return None;
    }
    let basis: [f64; 8] =
        std::array::from_fn(|i| 0.5 * ((2 * i + 1) as f64 * std::f64::consts::PI / 16.).cos());
    let mut observed = [[0.; 3]; 3];
    let mut reference = [[0.; 3]; 3];
    for sample in 0..blocks {
        let index = (sample as u64 * (cols * rows) as u64 / blocks as u64) as usize;
        let (x, y) = (index % cols, index / cols);
        let original = &luma.blocks[y * luma.blocks_x + x];
        let mut ac = [0.; 3];
        for (dy, &by) in basis.iter().enumerate() {
            let start = ((y * 8 + 4 + dy) * w + x * 8 + 4) * 4;
            let mut dc_row = 0.;
            let mut ac_row = 0.;
            for (px, &bx) in pixels.pixels[start..start + 32].chunks_exact(4).zip(&basis) {
                let l =
                    0.299 * f64::from(px[0]) + 0.587 * f64::from(px[1]) + 0.114 * f64::from(px[2]);
                dc_row += l;
                ac_row += bx * l;
            }
            ac[0] += ac_row / 8f64.sqrt();
            ac[1] += by * dc_row / 8f64.sqrt();
            ac[2] += by * ac_row;
        }
        for i in 0..3 {
            let actual = original[NATURAL_ORDER[MODES[i]]].unsigned_abs() as usize;
            let expected = (ac[i].abs() / q[i]).round() as usize;
            if actual < 3 {
                observed[i][actual] += 1.;
            }
            if expected < 3 {
                reference[i][expected] += 1.;
            }
        }
    }
    let mut beta = [0.; 3];
    for i in 0..3 {
        let [h0, h1, h2] = reference[i];
        if h1 < 200. {
            return None;
        }
        let d = h2 - h1;
        beta[i] = (h1 * (observed[i][0] - h0) + d * (observed[i][1] - h1)) / (h1 * h1 + d * d);
    }
    Some(Estimate { blocks, beta })
}

#[cfg(test)]
mod tests {
    use super::*;
    use libjpeg_turbo_rs::write_coefficients;

    fn inspect(bytes: &[u8]) -> Scan {
        let rgba = image::load_from_memory(bytes).unwrap().into_rgba8();
        let pixels =
            RgbaImageBuffer::from_raw(rgba.width(), rgba.height(), rgba.into_raw()).unwrap();
        let mut scan = Scan::default();
        super::super::formats::jpeg(bytes, &mut scan)
            .unwrap()
            .inspect(bytes, &pixels, "", &mut scan);
        scan
    }

    #[test]
    fn f5_calibration_distinguishes_shrinkage_without_a_comment() {
        let mut state = 42u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let image =
            image::GrayImage::from_fn(512, 512, |_, _| image::Luma([110 + (next() % 37) as u8]));
        let mut original = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut original, 80)
            .encode_image(&image)
            .unwrap();
        let clean = inspect(&original);
        assert!(clean.f5_calibrated);
        assert!(clean.findings.is_empty());

        // Simulate strong shrinkage only, without encoding a message.
        let mut coeffs = read_coefficients(&original).unwrap();
        for block in &mut coeffs.components[0].blocks {
            for c in &mut block[1..] {
                if next() % 100 < 40 {
                    *c -= c.signum();
                }
            }
        }
        let changed = write_coefficients(&coeffs).unwrap();
        let probe = inspect(&changed);
        assert!(probe.f5_calibrated);
        assert_eq!(probe.findings.len(), 1);
        assert!(probe.findings[0].headline_en.contains("shrinkage"));
        assert!(probe.findings[0].confidence < 70.);
    }
}
