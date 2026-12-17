//! Structural parsers. Lengths and offsets below are relative to the original
//! input. A missing terminator or a bogus length is never treated as a tail.
use super::{jpeg, read_u16_le, read_u32_le, steghide, Kind, Scan, MAX_FIELDS, MAX_FIELD_BYTES};

pub(super) fn jpeg(bytes: &[u8], scan: &mut Scan) -> Option<jpeg::Header> {
    bytes.strip_prefix(b"\xff\xd8")?;
    let mut header = jpeg::Header::default();
    let mut pos = 2;
    let mut headers = 0;
    let mut entropy = false;
    while pos < bytes.len() {
        if entropy {
            pos += bytes[pos..].iter().position(|b| *b == 0xff)?;
        }
        if bytes[pos] != 0xff {
            return None;
        }
        while bytes.get(pos) == Some(&0xff) {
            pos += 1;
        }
        let marker = *bytes.get(pos)?;
        pos += 1;
        match marker {
            0xd9 => {
                scan.trailer("JPEG EOI", bytes, pos);
                header.end = pos;
                return Some(header);
            }
            0x00 | 0xd0..=0xd7 if entropy => continue,
            0x01 => continue,
            0x00 | 0xd0..=0xd8 => return None,
            _ => {}
        }
        headers += 1;
        if headers > MAX_FIELDS {
            scan.limited = true;
            return None;
        }
        let length = u16::from_be_bytes(bytes.get(pos..pos + 2)?.try_into().ok()?) as usize;
        let field = bytes.get(pos + 2..pos + length)?;
        header.observe(marker, pos + 2, field);
        if marker == 0xfe {
            scan.record(Kind::Comment, "JPEG COM", pos + 2, field);
        } else if (0xe0..=0xef).contains(&marker) {
            // Common application segments carry thumbnails, ICC / XMP and
            // provenance records. Restrict these to strong textual markers.
            let standard = [
                b"JFIF\0".as_slice(),
                b"JFXX\0",
                b"Exif\0",
                b"ICC_PROFILE\0",
                b"http://ns.adobe.com/",
                b"Adobe",
                b"MPF\0",
                b"Photoshop ",
                b"JP",
                b"Ducky",
                b"FPXR",
                b"AVI1",
            ]
            .iter()
            .any(|sig| field.starts_with(sig));
            let kind = if standard {
                Kind::Metadata
            } else {
                Kind::Auxiliary
            };
            scan.record(kind, &format!("JPEG APP{}", marker - 0xe0), pos + 2, field);
        }
        entropy = marker == 0xda;
        pos += length;
    }
    None
}

pub(super) fn webp(bytes: &[u8], scan: &mut Scan) -> Option<()> {
    bytes
        .strip_prefix(b"RIFF")?
        .get(4..)?
        .strip_prefix(b"WEBP")?;
    let end = 8usize.checked_add(read_u32_le(bytes, 4)? as usize)?;
    let riff = bytes.get(..end)?;
    let mut pos = 12usize;
    for _ in 0..MAX_FIELDS {
        if pos == end {
            scan.trailer("WebP RIFF", bytes, end);
            return Some(());
        }
        let id = riff.get(pos..pos + 4)?;
        let length = read_u32_le(riff, pos + 4)? as usize;
        pos += 8;
        let payload = riff.get(pos..pos.checked_add(length)?)?;
        let kind = match id {
            b"VP8 " | b"VP8X" | b"VP8L" | b"ALPH" | b"ANIM" | b"ANMF" => None,
            b"EXIF" | b"XMP " | b"ICCP" => Some(Kind::Metadata),
            _ => Some(Kind::Auxiliary),
        };
        if let Some(kind) = kind {
            let id: String = id
                .iter()
                .map(|&b| if b.is_ascii_graphic() { b as char } else { ' ' })
                .collect();
            scan.record(kind, &format!("WebP {id}"), pos, payload);
        }
        // The alignment byte is outside the chunk and not part of its data.
        pos += length + (length & 1);
    }
    scan.limited = true;
    None
}

pub(super) fn bmp(bytes: &[u8], scan: &mut Scan, passphrase: &str) -> Option<()> {
    bytes.strip_prefix(b"BM")?;
    let file_end = read_u32_le(bytes, 2)? as usize;
    let start = read_u32_le(bytes, 10)? as usize;
    let dib = read_u32_le(bytes, 14)? as usize;
    let (w, h, bpp, compression, colors, entry) = match dib {
        12 if read_u16_le(bytes, 22)? == 1 => (
            read_u16_le(bytes, 18)? as usize,
            read_u16_le(bytes, 20)? as usize,
            read_u16_le(bytes, 24)? as usize,
            0,
            0,
            3,
        ),
        40 | 52 | 56 | 108 | 124 if read_u16_le(bytes, 26)? == 1 => (
            usize::try_from(read_u32_le(bytes, 18)? as i32).ok()?,
            (read_u32_le(bytes, 22)? as i32).unsigned_abs() as usize,
            read_u16_le(bytes, 28)? as usize,
            read_u32_le(bytes, 30)?,
            read_u32_le(bytes, 46)? as usize,
            4,
        ),
        _ => return None,
    };
    if w == 0 || h == 0 || !matches!(bpp, 1 | 4 | 8 | 16 | 24 | 32) || start > bytes.len() {
        return None;
    }
    let masks = match (dib, compression) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let colors = if colors == 0 && bpp <= 8 {
        1usize << bpp
    } else {
        colors
    };
    let header = (14 + dib + masks).checked_add(colors.checked_mul(entry)?)?;
    let gap = bytes.get(header..start)?;
    // A V5 ICC profile can appear before or after the raster.
    let profile = dib == 124 && read_u32_le(bytes, 14 + 116)? != 0;
    if !profile {
        scan.record(Kind::Auxiliary, "BMP bfOffBits", header, gap);
    }
    let mut image_end = start;
    if matches!(compression, 0 | 3 | 6) {
        let row = w.checked_mul(bpp)?.div_ceil(8);
        let stride = row.div_ceil(4).checked_mul(4)?;
        let pad = stride - row;
        image_end = start.checked_add(stride.checked_mul(h)?)?;
        let raster = bytes.get(start..image_end)?;
        if compression == 0 && matches!(bpp, 1 | 4 | 8 | 24) {
            steghide::bmp(raster, w, stride, bpp, passphrase, scan);
        }
        if pad != 0 {
            if pad.checked_mul(h)? <= MAX_FIELD_BYTES {
                let mut padding = Vec::with_capacity(pad * h);
                for line in raster.chunks_exact(stride) {
                    padding.extend_from_slice(&line[row..]);
                }
                scan.record(
                    Kind::RowPadding { stride, pad },
                    "BMP padding",
                    start + row,
                    &padding,
                );
            } else {
                scan.limited = true;
            }
        }
        if !profile && file_end > image_end && file_end <= bytes.len() {
            scan.record(
                Kind::Auxiliary,
                "BMP pixel end",
                image_end,
                &bytes[image_end..file_end],
            );
        }
    }
    if file_end >= image_end && file_end <= bytes.len() {
        scan.trailer("BMP bfSize", bytes, file_end);
        Some(())
    } else {
        None
    }
}

fn gif_palette(packed: u8) -> usize {
    if packed & 0x80 == 0 {
        0
    } else {
        3 * (2usize << (packed & 7))
    }
}

pub(super) fn gif(bytes: &[u8], scan: &mut Scan) -> Option<()> {
    if !matches!(bytes.get(..6)?, b"GIF87a" | b"GIF89a") {
        return None;
    }
    let mut pos = 13 + gif_palette(*bytes.get(10)?);
    for _ in 0..MAX_FIELDS {
        let block = *bytes.get(pos)?;
        pos += 1;
        let inspect = match block {
            0x3b => {
                scan.trailer("GIF trailer", bytes, pos);
                return Some(());
            }
            0x2c => {
                let packed = *bytes.get(pos + 8)?;
                pos += 9 + gif_palette(packed) + 1; // Descriptor, local palette, LZW code size.
                None
            }
            0x21 => {
                let label = *bytes.get(pos)?;
                pos += 1;
                match label {
                    0xfe => Some((Kind::GifBlocks, "GIF COM")),
                    0xff => {
                        let n = *bytes.get(pos)? as usize;
                        pos += 1;
                        let app = bytes.get(pos..pos + n)?;
                        pos += n;
                        let kind = if matches!(
                            app,
                            b"NETSCAPE2.0" | b"ANIMEXTS1.0" | b"XMP DataXMP" | b"ICCRGBG1012"
                        ) {
                            Kind::Metadata
                        } else {
                            Kind::GifBlocks
                        };
                        Some((kind, "GIF APP"))
                    }
                    _ => None,
                }
            }
            0x00 => continue,
            _ => return None,
        };
        let offset = pos + 1;
        let mut assembled = Vec::new();
        loop {
            let n = *bytes.get(pos)? as usize;
            pos += 1;
            if n == 0 {
                break;
            }
            let data = bytes.get(pos..pos + n)?;
            if inspect.is_some() {
                if assembled.len() + n > MAX_FIELD_BYTES {
                    scan.limited = true;
                    return None;
                }
                assembled.extend_from_slice(data);
            }
            pos += n;
        }
        if let Some((kind, name)) = inspect {
            scan.record(kind, name, offset, &assembled);
        }
    }
    scan.limited = true;
    None
}

pub(super) fn tiff(bytes: &[u8], scan: &mut Scan) -> Option<()> {
    let le = match bytes.get(..4)? {
        b"II*\x00" => true,
        b"MM\x00*" => false,
        _ => return None,
    };
    let short = |pos: usize| -> Option<u16> {
        let raw = bytes.get(pos..pos.checked_add(2)?)?.try_into().ok()?;
        Some(if le {
            u16::from_le_bytes(raw)
        } else {
            u16::from_be_bytes(raw)
        })
    };
    let long = |pos: usize| -> Option<usize> {
        let raw = bytes.get(pos..pos.checked_add(4)?)?.try_into().ok()?;
        Some(if le {
            u32::from_le_bytes(raw)
        } else {
            u32::from_be_bytes(raw)
        } as usize)
    };
    // TIFF has no end marker. Follow only explicit IFD offsets and byte
    // counts, never guess a trailer from the end of the first image strip.
    let mut pending = vec![long(4)?];
    let mut visited = std::collections::HashSet::new();
    let mut budget = MAX_FIELDS;
    while let Some(ifd) = pending.pop() {
        if ifd == 0 || !visited.insert(ifd) {
            continue;
        }
        let n = short(ifd)? as usize;
        if n > budget || visited.len() > 128 {
            scan.limited = true;
            return None;
        }
        budget -= n;
        let start = ifd + 2;
        let end = start.checked_add(n * 12)?;
        pending.push(long(end)?);
        for pos in (start..end).step_by(12) {
            let tag = short(pos)?;
            let ty = short(pos + 2)?;
            let count = long(pos + 4)?;
            if tag == 34665 && ty == 4 && count == 1 {
                pending.push(long(pos + 8)?);
                continue;
            }
            if !matches!(ty, 1 | 2 | 7) || count == 0 {
                continue;
            }
            let kind = match tag {
                270 | 37510 => Kind::Comment,
                269 | 305 | 315 | 700 | 32768..=65535 => Kind::Metadata,
                _ => continue,
            };
            let at = if count <= 4 { pos + 8 } else { long(pos + 8)? };
            let data = bytes.get(at..at.checked_add(count)?)?;
            scan.record(kind, &format!("TIFF 0x{tag:04X}"), at, data);
        }
    }
    Some(())
}
