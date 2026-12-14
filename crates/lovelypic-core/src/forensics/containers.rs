//! Deep search for the original bytes of imported images. Re-encoding as PNG
//! would lose the metadata, unused gaps, row padding, and actual file offsets.
use super::*;
use crate::ai_detect::ImageSourceFormat;
use crate::authenticity_container::{detect_format_magic, DetectedFileFormat};

mod formats;
#[cfg(test)]
mod tests;

const MAX_FIELDS: usize = 65_536;
const MAX_FINDINGS: usize = 24;
const MAX_FIELD_BYTES: usize = 4 << 20;
const MAX_SCAN_BYTES: usize = 16 << 20;
const MAX_EXPORTED: usize = 8 << 20;
const MAX_RAW_PIXELS: usize = 16_777_216;

/// Analyze a decoded frame and the source file, without manufacturing an
/// intermediate PNG. Use [run_deep_search_native] for native-depth PNG edits.
pub fn run_image_deep_search(
    format: ImageSourceFormat,
    bytes: &[u8],
    pixels: &RgbaImageBuffer,
) -> DeepSearchReport {
    use ImageSourceFormat::*;
    if format == Png {
        if let Ok(doc) = PngDocument::from_bytes(bytes) {
            return run_deep_search(&doc, Some(pixels));
        }
    }

    let mut scan = Scan::default();
    let (valid, mut zh, mut en) = match format {
        Jpeg => (
            formats::jpeg(bytes, &mut scan),
            "JPEG APP/COM 段和 EOI 后数据".to_owned(),
            "JPEG APP/COM segments and data after EOI".to_owned(),
        ),
        Webp => (
            formats::webp(bytes, &mut scan),
            "WebP RIFF 扩展块和容器尾部".to_owned(),
            "WebP RIFF extensions and trailer".to_owned(),
        ),
        Bmp => (
            formats::bmp(bytes, &mut scan),
            "BMP 像素前间隙、行填充和尾部".to_owned(),
            "BMP pre-pixel gap, row padding and trailer".to_owned(),
        ),
        Gif => (
            formats::gif(bytes, &mut scan),
            "GIF 注释、应用扩展和尾部".to_owned(),
            "GIF comments, application extensions and trailer".to_owned(),
        ),
        Tiff => (
            formats::tiff(bytes, &mut scan),
            "TIFF 目录中的文本与私有字段".to_owned(),
            "Classic TIFF text and private fields".to_owned(),
        ),
        Other | Png => (None, format.label().to_owned(), format.label().to_owned()),
    };

    if valid.is_none() {
        zh.push_str("（容器缺损或结构不支持，仅检查可读部分）");
        en.push_str(" (partial or unsupported container)");
    }
    if scan.limited {
        zh.push_str("（达到扫描或导出上限）");
        en.push_str(" (scan or export limit reached)");
    }
    let mut findings = scan.findings;
    if let Some((w, h)) = effective_dims(pixels).filter(|(_, h)| *h == pixels.height as usize) {
        collect_pixel_bits_findings(
            None,
            pixels,
            None,
            &mut PixelDedupState::new(),
            &mut findings,
        );
        zh.push_str(" · 当前解码帧的位平面与 LSB");
        en.push_str(" · bit planes and LSBs of the decoded frame");
        // The raw carver materializes a complete layout. The separate bit
        // scanner already examines a bounded prefix in each direction.
        if w * h <= MAX_RAW_PIXELS {
            collect_pixel_buffer_findings(pixels, &mut findings);
            zh.push_str("、像素缓冲区");
            en.push_str(" and raw pixel buffers");
        } else {
            zh.push_str("（大图已跳过整帧缓冲区搜索）");
            en.push_str(" (raw buffer search skipped for large image)");
        }
        if matches!(format, Jpeg | Webp) {
            zh.push_str("。有损压缩可能改变低位，像素结果不代表原始编码系数。");
            en.push_str(
                ". Lossy encoding may change low bits. These are decoded pixels, not coefficients.",
            );
        }
    } else {
        zh.push_str(" · 像素不可用");
        en.push_str(" · pixels unavailable");
    }
    rank_findings(&mut findings);
    DeepSearchReport {
        findings,
        scanned_axes_zh: zh,
        scanned_axes_en: en,
        unused_idat_stride_noise: Vec::new(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Trailer,
    Auxiliary,
    Comment,
    Metadata,
    RowPadding { stride: usize, pad: usize },
    GifBlocks,
}

#[derive(Default)]
struct Scan {
    inspected: usize,
    exported: usize,
    findings: Vec<DeepSearchFinding>,
    limited: bool,
}

impl Scan {
    fn trailer(&mut self, source: &str, bytes: &[u8], end: usize) {
        if let Some(tail) = bytes.get(end..) {
            self.record(Kind::Trailer, source, end, tail);
        }
    }

    fn record(&mut self, kind: Kind, name: &str, offset: usize, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        if self.inspected >= MAX_SCAN_BYTES || self.findings.len() >= MAX_FINDINGS {
            self.limited = true;
            return;
        }

        let len = data.len();
        let head = &data[..len
            .min(MAX_FIELD_BYTES)
            .min(MAX_SCAN_BYTES - self.inspected)];
        self.inspected += head.len();
        self.limited |= len != head.len();
        if head.iter().all(|&b| b == head[0]) {
            return;
        }

        let flag = find_flag_substring(head).map(|(_, value)| value);
        let signature = detect_format_magic(head);
        let known = signature != DetectedFileFormat::Unknown;
        // Standard camera metadata, ICC profiles, and encoder records are
        // expected in clean photos. Do not report them just for existing.
        if kind == Kind::Metadata && flag.is_none() {
            return;
        }
        let readable = (!known).then(|| plain_text(head)).flatten();
        let is_padding = matches!(kind, Kind::RowPadding { .. });
        if !known && flag.is_none() {
            if len < 4 || (is_padding && readable.is_none()) {
                return;
            }
            if readable.is_none() && (len < 12 || head.iter().all(|b| matches!(b, 0 | 255))) {
                return;
            }
        }

        let (label_zh, label_en, score, ext) = if known {
            let ext = match signature {
                DetectedFileFormat::Ico | DetectedFileFormat::Cur | DetectedFileFormat::Svg => {
                    "bin"
                }
                _ => signature
                    .canonical_extensions()
                    .first()
                    .copied()
                    .unwrap_or("bin"),
            };
            (signature.label(), signature.label(), 89., ext)
        } else if readable.is_some() {
            (
                "文本",
                "text",
                if matches!(kind, Kind::Comment | Kind::GifBlocks) {
                    38.
                } else {
                    62.
                },
                "txt",
            )
        } else {
            ("附加字节", "extra bytes", 42., "bin")
        };

        let can_export = len == head.len() && len <= MAX_EXPORTED - self.exported;
        self.limited |= !can_export;
        let carved_bytes = can_export.then(|| {
            self.exported += len;
            data.to_vec()
        });
        let openable_png = if can_export && head.starts_with(&PNG_SIGNATURE) {
            carve_embedded_png(head).filter(|p| p.ends_with(b"IEND\xAE\x42\x60\x82"))
        } else {
            None
        };
        let hex = format_hex_short(head, 16);
        let copy_text = flag.clone().or(readable);
        let preview_text = copy_text
            .as_deref()
            .map(|s| s.chars().take(256).collect())
            .unwrap_or_else(|| hex.clone());
        let (method_zh, method_en) = match kind {
            Kind::Trailer => (
                "提取容器结束后的字节".into(),
                "Read bytes after container end".into(),
            ),
            Kind::Auxiliary => (
                "提取扩展字段或未用间隙".into(),
                "Read extension data or unused gap".into(),
            ),
            Kind::Comment | Kind::Metadata => (
                "核对注释或元数据字段".into(),
                "Inspect comment or metadata".into(),
            ),
            Kind::RowPadding { stride, pad } => (
                format!("按文件行序，每隔 {stride} 字节取 {pad} 字节填充"),
                format!("Read {pad} padding byte(s) every {stride} bytes in file order"),
            ),
            Kind::GifBlocks => (
                "按顺序拼接子块，跳过长度字节".into(),
                "Join sub-blocks, excluding length bytes".into(),
            ),
        };
        let where_zh = format!("{name} · 起点 0x{offset:X} · 提取长度 {len} 字节");
        let where_en = format!("{name} · start 0x{offset:X} · {len} payload bytes");
        let mut explain_zh = "此处数据不直接构成显示像素，也可能是正常注释、附加媒体或软件写入的信息。请核对预览和原始位置。".to_owned();
        let mut explain_en = "These bytes may be ordinary comments, attached media or software data. Review the preview and source offset.".to_owned();
        if !can_export {
            explain_zh.push_str(" 达到大小上限，仅显示预览，不导出不完整内容。");
            explain_en.push_str(" Size limit reached. Preview only, partial export disabled.");
        }
        let proof = StegoProofStep {
            title_zh: method_zh.clone(),
            title_en: method_en.clone(),
            detail_zh: format!("{where_zh} · 开头字节 {hex}"),
            detail_en: format!("{where_en} · first bytes {hex}"),
            bit_samples: Vec::new(),
            assembled_bits: None,
            result_byte_hex: None,
            result_char: None,
        };
        self.findings.push(DeepSearchFinding {
            id: 0,
            category: DeepSearchCategory::ContainerData,
            confidence: if flag.is_some() { 97. } else { score },
            headline_zh: format!("{name} · {label_zh}"),
            headline_en: format!("{name} · {label_en}"),
            where_zh,
            where_en,
            method_zh,
            method_en,
            tech_spec: format!("{name} @ 0x{offset:X} · {len} B"),
            explain_zh,
            explain_en,
            preview_text,
            copy_text,
            proof_steps: vec![proof],
            target: DeepSearchTarget::ChunkStructure {
                chunk_indices: Vec::new(),
                highlight_label_zh: name.to_owned(),
                highlight_label_en: name.to_owned(),
                file_offset: Some(offset),
                byte_len: len,
                preview_png_bytes: openable_png.clone(),
            },
            carved_bytes,
            carved_extension: can_export.then(|| ext.to_owned()),
            zip_entries: Vec::new(),
            openable_png_bytes: openable_png,
        });
    }
}

fn plain_text(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?.trim_matches('\0').trim();
    if text.len() < 4
        || text
            .chars()
            .any(|c| c.is_control() && !c.is_ascii_whitespace())
    {
        return None;
    }
    Some(text.chars().take(4096).collect())
}
