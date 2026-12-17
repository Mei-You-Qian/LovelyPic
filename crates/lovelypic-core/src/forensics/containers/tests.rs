use super::*;
use ImageSourceFormat::*;

fn scan(format: ImageSourceFormat, bytes: &[u8]) -> Vec<DeepSearchFinding> {
    let pixels = RgbaImageBuffer::new_transparent(0, 0);
    run_image_deep_search(format, bytes, &pixels).findings
}

// Reference files made with steghide 0.5.1 and synthetic noise. Both
// contain the four bytes "demo". JPEG has partial 4:2:0 MCUs, BMP has
// three padding bytes per row. Tests require no external executables.
const KNOWN_JPEG: &[u8] = include_bytes!("testdata/steghide-known.jpg");
const EMPTY_BMP: &[u8] = include_bytes!("testdata/steghide-empty.bmp");

#[test]
fn steghide_detects_real_headers_without_returning_secrets_or_payloads() {
    for (format, bytes, phrase, encryption) in [
        (Jpeg, KNOWN_JPEG, "fixture", "algo=2"),
        (Bmp, EMPTY_BMP, "", "algo=0"),
    ] {
        let pixels = RgbaImageBuffer::new_transparent(0, 0);
        let report = run_image_deep_search_with_passphrase(format, bytes, &pixels, phrase);
        let hit = report
            .findings
            .iter()
            .find(|f| f.category == DeepSearchCategory::StegoTool)
            .unwrap_or_else(|| panic!("missing steghide header: {report:?}"));
        assert!(hit.headline_zh.contains("steghide"));
        assert!(hit.tech_spec.contains(encryption), "{}", hit.tech_spec);
        assert!(hit.carved_bytes.is_none() && hit.copy_text.is_none());
        assert!(!serde_json::to_string(&report).unwrap().contains("fixture"));
        let other = run_image_deep_search_with_passphrase(format, bytes, &pixels, "incorrect");
        assert!(!other
            .findings
            .iter()
            .any(|f| f.category == DeepSearchCategory::StegoTool));
    }
    assert!(scan(Jpeg, KNOWN_JPEG).is_empty());
}

fn commented_jpeg(comment: &[u8]) -> Vec<u8> {
    let mut bytes = b"\xff\xd8\xff\xfe".to_vec();
    bytes.extend_from_slice(&((comment.len() + 2) as u16).to_be_bytes());
    bytes.extend_from_slice(comment);
    bytes.extend_from_slice(&KNOWN_JPEG[2..]);
    bytes
}

#[test]
fn jpeg_steghide_uses_unpadded_blocks_even_after_progressive_transcoding() {
    let coefficients = libjpeg_turbo_rs::read_coefficients(KNOWN_JPEG).unwrap();
    let bytes = libjpeg_turbo_rs::write_coefficients_progressive(&coefficients, None).unwrap();
    let pixels = RgbaImageBuffer::new_transparent(0, 0);
    let report = run_image_deep_search_with_passphrase(Jpeg, &bytes, &pixels, "fixture");
    assert!(report
        .findings
        .iter()
        .any(|f| f.tech_spec.starts_with("steghide")));
}

#[test]
fn f5_default_comment_matches_only_with_combined_java_tables() {
    // Combine this fixture's two DQT and four DHT segments into one each,
    // preserving coefficients. This deliberately tests encoder evidence alone.
    let src = KNOWN_JPEG;
    let mut jpg = src[..20].to_vec();
    jpg.extend_from_slice(
        b"\xff\xfe\x00\x3bCREATOR: gd-jpeg v1.0 (using IJG JPEG v62), quality = 80\n",
    );
    jpg.extend_from_slice(b"\xff\xdb\x00\x84");
    jpg.extend_from_slice(&src[24..89]);
    jpg.extend_from_slice(&src[93..177]);
    jpg.extend_from_slice(b"\xff\xc4\x01\xa2");
    for segment in [181..210, 214..393, 397..426, 430..609, 609..src.len()] {
        jpg.extend_from_slice(&src[segment]);
    }
    image::load_from_memory(&jpg).unwrap();
    let hits = scan(Jpeg, &jpg);
    assert_eq!(hits.len(), 1);
    assert_eq!(offset(&hits[0]), 24);
    assert!(hits[0].tech_spec.contains("F5 · gd-jpeg"));
    assert!(hits[0].confidence < 90.);
}

#[test]
fn oversized_frame_skips_coefficients_but_keeps_trailer() {
    let mut bytes = KNOWN_JPEG.to_vec();
    assert_eq!(&bytes[158..160], b"\xff\xc0");
    bytes[163..167].fill(0xff);
    bytes.extend_from_slice(b"flag{trailer}");
    let report = run_image_deep_search(Jpeg, &bytes, &RgbaImageBuffer::new_transparent(0, 0));
    assert!(report.scanned_axes_en.contains("steghide skipped"));
    assert_eq!(report.findings.len(), 1);
    assert_eq!(
        report.findings[0].copy_text.as_deref(),
        Some("flag{trailer}")
    );
}

#[test]
fn f5_matches_encoder_comment_once_and_ignores_text_and_trailers() {
    let weeks = b"JPEG Encoder Copyright 1998, James R. Weeks and BioElectroMech.";
    let mut bytes = commented_jpeg(weeks);
    let hits = scan(Jpeg, &bytes);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].category, DeepSearchCategory::StegoTool);
    assert!(hits[0].headline_en.contains("Possible F5"));
    assert!(hits[0].carved_bytes.is_none());
    assert_eq!(offset(&hits[0]), 6);
    bytes.truncate(bytes.len() - 2);
    assert!(!scan(Jpeg, &bytes)
        .iter()
        .any(|f| f.category == DeepSearchCategory::StegoTool));
    for comment in [
        b"F5 steghide 0x73688D".as_slice(),
        b"CREATOR: gd-jpeg v1.0 (using IJG JPEG v62), quality = 80",
    ] {
        let mut clean = commented_jpeg(comment);
        clean.extend_from_slice(weeks);
        let found = scan(Jpeg, &clean);
        assert_eq!(found.len(), 2);
        assert!(found
            .iter()
            .all(|f| f.category == DeepSearchCategory::ContainerData));
    }
}

fn offset(finding: &DeepSearchFinding) -> usize {
    let DeepSearchTarget::ChunkStructure {
        file_offset: Some(pos),
        ..
    } = finding.target
    else {
        panic!("missing file offset")
    };
    pos
}

#[test]
fn jpeg_walks_segments_and_entropy_without_confusing_thumbnail_eoi() {
    let mut bytes = b"\xff\xd8\xff\xe1\x00\x0cExif\0\0\xff\xd8\xff\xd9".to_vec();
    bytes.extend_from_slice(b"\xff\xfe\x00\x07hello");
    bytes.extend_from_slice(b"\xff\xef\x00\x0eFLAG{APP_15}");
    bytes.extend_from_slice(b"\xff\xda\x00\x02\x11\xff\x00\xd9\xff\xd0\x01\xff\xd9");
    let tail = bytes.len();
    assert_eq!(scan(Jpeg, &bytes).len(), 2);
    bytes.extend_from_slice(b"PK\x03\x04trailer");
    let found = scan(Jpeg, &bytes);
    assert_eq!(found.len(), 3);
    assert_eq!(found[0].copy_text.as_deref(), Some("FLAG{APP_15}"));
    assert!(found[0].where_en.contains("APP15"));
    assert_eq!(offset(&found[1]), tail);
    assert_eq!(found[1].carved_extension.as_deref(), Some("zip"));
    assert_eq!(found[2].copy_text.as_deref(), Some("hello"));
    for (i, f) in found.iter().enumerate() {
        assert_eq!(f.id, 1 + i as u64);
        let data = f.carved_bytes.as_deref().unwrap();
        assert_eq!(data, &bytes[offset(f)..offset(f) + data.len()]);
    }
}

#[test]
fn real_jpeg_reports_only_an_appended_png_and_preserves_source_pixels() {
    let image = image::RgbImage::from_fn(24, 16, |x, y| {
        image::Rgb([(x * 7) as u8, (y * 10) as u8, 72])
    });
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&image)
        .unwrap();
    let decoded = image::load_from_memory(&jpeg).unwrap().to_rgba8();
    let pixels = RgbaImageBuffer::from_raw(24, 16, decoded.into_raw()).unwrap();
    let clean = run_image_deep_search(Jpeg, &jpeg, &pixels);
    assert!(clean
        .findings
        .iter()
        .all(|f| f.category != DeepSearchCategory::ContainerData));
    let png = crate::samples::generate_sample_png("ai_artwork")
        .unwrap()
        .to_bytes();
    let end = jpeg.len();
    jpeg.extend_from_slice(&png);
    let original = pixels.clone();
    let report = run_image_deep_search(Jpeg, &jpeg, &pixels);
    let mut attachments = report
        .findings
        .iter()
        .filter(|f| f.category == DeepSearchCategory::ContainerData);
    let attached = attachments.next().unwrap();
    assert!(attachments.next().is_none());
    assert_eq!(offset(attached), end);
    assert_eq!(attached.openable_png_bytes.as_deref(), Some(png.as_slice()));
    assert_eq!(attached.carved_bytes.as_deref(), Some(png.as_slice()));
    assert_eq!(pixels, original);
}

#[test]
fn webp_respects_odd_chunk_padding_and_ignores_codec_and_normal_xmp() {
    let mut bytes = b"RIFF\0\0\0\0WEBPVP8L\x05\0\0\0abcde\0XMP \x04\0\0\0text".to_vec();
    bytes.extend_from_slice(b"NOTE\x05\0\0\0hello\x00");
    let end = bytes.len();
    bytes[4..8].copy_from_slice(&(end as u32 - 8).to_le_bytes());
    bytes.extend_from_slice(b"flag{webp_tail}");
    let found = scan(Webp, &bytes);
    assert_eq!(found.len(), 2);
    assert_eq!(offset(&found[0]), end);
    assert_eq!(found[1].copy_text.as_deref(), Some("hello"));
    assert_eq!(found[1].carved_bytes.as_deref().unwrap(), b"hello");
    assert_eq!(offset(&found[1]), end - 6);
    bytes[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(scan(Webp, &bytes).is_empty());
}

#[test]
fn bmp_padding_is_gathered_in_file_order_without_exporting_pixels() {
    let message = b"flag{rows12}";
    let gap = b"note only";
    let start = 54 + gap.len();
    let end = start + 4 * message.len();
    let mut bytes = vec![0; end];
    bytes[..2].copy_from_slice(b"BM");
    bytes[2..6].copy_from_slice(&(end as u32).to_le_bytes());
    bytes[10..14].copy_from_slice(&(start as u32).to_le_bytes());
    bytes[14] = 40;
    bytes[18] = 1;
    bytes[22..26].copy_from_slice(&(-(message.len() as i32)).to_le_bytes());
    bytes[26] = 1;
    bytes[28] = 24;
    assert!(scan(Bmp, &bytes).is_empty());
    bytes[54..start].copy_from_slice(gap);
    for (&value, row) in message.iter().zip(bytes[start..].chunks_exact_mut(4)) {
        row.copy_from_slice(&[0x10, 0x20, 0x30, value]);
    }
    bytes.extend_from_slice(b"appended bytes");
    let found = scan(Bmp, &bytes);
    assert_eq!(found.len(), 3);
    assert_eq!(offset(&found[0]), start + 3);
    assert_eq!(found[0].carved_bytes.as_deref().unwrap(), message);
    assert!(found
        .iter()
        .any(|f| offset(f) == 54 && f.carved_bytes.as_deref().unwrap() == gap));
    assert!(found.iter().any(|f| offset(f) == end));
    bytes[22..26].copy_from_slice(&i32::MIN.to_le_bytes());
    assert!(!scan(Bmp, &bytes)
        .iter()
        .any(|f| f.tech_spec.contains("padding")));
}

#[test]
fn gif_joins_comment_subblocks_and_skips_internal_semicolons() {
    let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0;\0\0\0\0\0".to_vec();
    gif.extend_from_slice(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0");
    gif.extend_from_slice(b"\x21\xfe\x04abc;\x05hello\0");
    gif.extend_from_slice(b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02;;\0;");
    let end = gif.len();
    gif.extend_from_slice(b"flag{giftail}");
    let found = scan(Gif, &gif);
    assert_eq!(found.len(), 2);
    assert_eq!(offset(&found[0]), end);
    assert_eq!(found[1].carved_bytes.as_deref().unwrap(), b"abc;hello");
    assert_eq!(gif[offset(&found[1])], b'a');
}

#[test]
fn tiff_endian_aware_fields_do_not_guess_trailers_or_follow_ifd_cycles() {
    for header in [
        b"II\x2a\0\x08\0\0\0\x01\0\x0e\x01\x02\0\x06\0\0\0\x1a\0\0\0\x08\0\0\0",
        b"MM\0\x2a\0\0\0\x08\0\x01\x01\x0e\0\x02\0\0\0\x06\0\0\0\x1a\0\0\0\x08",
    ] {
        let mut bytes = header.to_vec();
        bytes.extend_from_slice(b"hello\0flag{unused_raster_bytes}");
        let found = scan(Tiff, &bytes);
        assert_eq!(found.len(), 1);
        assert_eq!(offset(&found[0]), 26);
        assert_eq!(found[0].copy_text.as_deref(), Some("hello"));
    }
}

#[test]
fn malformed_fields_and_uniform_padding_are_not_payloads() {
    for (format, bytes) in [
        (Jpeg, b"\xff\xd8\xff\xe1\x00\x01\xff\xd9payload".as_slice()),
        (Webp, b"RIFF\x0c\0\0\0WEBPDATA\xff\xff\xff\xffpayload"),
        (Gif, b"GIF89a\x01\0\x01\0\0\0\0\x21\xfe\xff;"),
        (Bmp, b"BM\x88\0\0\0\0\0\0\0\xff\xff\xff\xff"),
        (Tiff, b"II\x2a\0\xff\xff\xff\xff"),
        (Jpeg, b"\xff\xd8\xff\xd9\0\0\0\0\0\0\0"),
    ] {
        for n in 0..=bytes.len() {
            assert!(scan(format, &bytes[..n]).is_empty());
        }
    }
}

#[test]
fn oversized_fields_never_export_a_truncated_payload() {
    let mut bytes = b"\xff\xd8\xff\xd9flag{size_limit}".to_vec();
    bytes.resize(MAX_FIELD_BYTES + 128, 0);
    let found = scan(Jpeg, &bytes);
    assert_eq!(found.len(), 1);
    assert!(found[0].carved_bytes.is_none());
    assert!(found[0].carved_extension.is_none());
    assert!(found[0].explain_en.contains("partial export disabled"));
}

#[test]
fn non_png_uses_real_pixel_bit_scan_and_native_coordinates() {
    let mut pixels = RgbaImageBuffer::new_transparent(24, 16);
    let message = b"flag{real_pixels_2026}";
    for (i, px) in pixels.pixels.chunks_exact_mut(4).enumerate() {
        let bit = message.get(i / 8).map_or(0, |b| (b >> (7 - i % 8)) & 1);
        px.copy_from_slice(&[128 | bit, 64, 128, 255]);
    }
    let report = run_image_deep_search(Bmp, &[], &pixels);
    let hit = report
        .findings
        .iter()
        .find(|f| f.copy_text.as_deref() == Some("flag{real_pixels_2026}"))
        .unwrap();
    assert_eq!(hit.category, DeepSearchCategory::PixelBits);
    assert!(matches!(hit.target, DeepSearchTarget::PixelRegion(_)));
    assert!(!hit.proof_steps.is_empty());
}
