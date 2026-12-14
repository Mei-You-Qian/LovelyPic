use super::*;
use qrcode::{Color, QrCode};

fn symbol(data: &[u8], module: u32) -> RgbaImageBuffer {
    let code = QrCode::new(data).unwrap();
    let width = code.width() as u32;
    let side = (width + 8) * module;
    let mut image = RgbaImageBuffer::new_transparent(side, side);
    image.pixels.fill(255);
    for y in 0..width {
        for x in 0..width {
            if code[(x as usize, y as usize)] == Color::Dark {
                for dy in 0..module {
                    for dx in 0..module {
                        image.set_pixel(
                            (x + 4) * module + dx,
                            (y + 4) * module + dy,
                            [0, 0, 0, 255],
                        );
                    }
                }
            }
        }
    }
    image
}

fn scan(image: &RgbaImageBuffer, mode: QrMode) -> Vec<QrHit> {
    scan_qr(image, mode, |_, _, _| true).unwrap()
}

#[test]
fn quick_recognizes_chinese_inverted_mirrored_and_binary_payloads() {
    let message = "你好，二维码！";
    let mut image = symbol(message.as_bytes(), 5);
    let side = image.width as usize;
    for row in image.pixels.chunks_exact_mut(side * 4) {
        for x in 0..side / 2 {
            for c in 0..4 {
                row.swap(4 * x + c, 4 * (side - 1 - x) + c);
            }
        }
    }
    for p in image.pixels.chunks_exact_mut(4) {
        for v in &mut p[..3] {
            *v = !*v;
        }
    }
    let hits = scan(&image, QrMode::Quick);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].text.as_deref(), Some(message));
    assert_eq!(hits[0].bytes, message.as_bytes());
    assert!(hits[0].method.contains("Inverted"));

    let bytes = [0u8, 0xFF, 0xFC, 0x09, 0x12];
    let hits = scan(&symbol(&bytes, 6), QrMode::Quick);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].bytes, bytes);
    assert_eq!(hits[0].text, None);
}

#[test]
fn enhanced_keeps_identical_codes_at_separate_locations_and_reports_original_pixels() {
    let original = symbol(b"repeated", 5);
    let side = original.width;
    let mut image = RgbaImageBuffer::new_transparent(side * 2, side);
    for (source, row) in original
        .pixels
        .chunks_exact(side as usize * 4)
        .zip(image.pixels.chunks_exact_mut(side as usize * 8))
    {
        let (l, r) = row.split_at_mut(side as usize * 4);
        l.copy_from_slice(source);
        r.copy_from_slice(source);
    }
    let before = image.clone();
    let mut hits = scan(&image, QrMode::Enhanced);
    assert_eq!(image, before);
    assert_eq!(hits.len(), 2);
    hits.sort_by_key(|hit| hit.corners[0].0);
    for (n, hit) in hits.into_iter().enumerate() {
        assert_eq!(hit.bytes, b"repeated");
        let x_offset = n as u32 * side;
        assert_eq!(hit.decoder, QrDecoder::Quircs(1));
        assert!(hit.corners[0].0.abs_diff(x_offset + 20) <= 2);
        assert!(hit.corners[0].1.abs_diff(20) <= 2);
        assert!(hit.corners[2].0.abs_diff(x_offset + side - 20) <= 2);
    }
}

#[test]
fn bit_planes_decode_low_bits_of_each_raw_channel_even_with_fully_transparent_rgb() {
    let mut image = symbol(b"low bits", 4);
    for channel in 0..4 {
        let bit = channel as u8;
        let name = ["R", "G", "B", "A"][channel];
        for (px, mask) in image
            .pixels
            .chunks_exact_mut(4)
            .zip(symbol(b"low bits", 4).pixels.chunks_exact(4))
        {
            px.fill(0);
            px[channel] = (mask[0] & 1) << bit;
        }
        let hits = scan(&image, QrMode::BitPlanes);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].bytes, b"low bits");
        if channel != 3 {
            assert_eq!(hits[0].method, format!("{name} bit {bit}"));
        }
    }
}

#[test]
fn enhanced_can_see_raw_rgb_where_white_composition_has_no_information() {
    let mut image = symbol(b"hidden under transparency", 6);
    for px in image.pixels.chunks_exact_mut(4) {
        px[3] = 0;
    }
    assert!(scan(&image, QrMode::Quick).is_empty());
    let hits = scan(&image, QrMode::Enhanced);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].method, "Raw RGB");
    assert_eq!(hits[0].bytes, b"hidden under transparency");
}

#[test]
fn local_threshold_reads_low_contrast_code_under_uneven_lighting() {
    let mut image = symbol(b"illumination", 6);
    for (i, pixel) in image.pixels.chunks_exact_mut(4).enumerate() {
        let shade = 15 + (i as u32 % image.width) * 176 / image.width;
        let v = shade as u8 + if pixel[0] == 255 { 48 } else { 0 };
        pixel[..3].fill(v);
    }
    assert!(scan(&image, QrMode::Quick).is_empty());
    let hits = scan(&image, QrMode::Enhanced);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].method, "Local threshold");
    assert_eq!(hits[0].bytes, b"illumination");
}

#[test]
fn art_retry_recovers_a_qr_obscured_by_a_finer_texture() {
    // A fine, high-contrast texture masks the weaker 14px QR grid. Neither
    // the normal detector nor blurring at the original scale can separate it.
    let mut image = symbol(b"texture", 14);
    for (i, pixel) in image.pixels.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i as u32 % image.width, i as u32 / image.width);
        let pattern = if (x / 5 + y / 5) % 2 == 1 { 155 } else { 0 };
        let value = if pixel[0] == 0 { pattern } else { pattern + 70 };
        pixel[..3].fill(value);
    }
    assert!(scan(&image, QrMode::Quick).is_empty());
    let hits = scan(&image, QrMode::Enhanced);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].bytes, b"texture");
    assert!(hits[0].method.starts_with("Art "));
    let [(x, y), _, (right, bottom), _] = hits[0].corners;
    assert!(x.abs_diff(56) <= 8 && y.abs_diff(56) <= 8);
    assert!(right.abs_diff(image.width - 56) <= 8 && bottom.abs_diff(image.height - 56) <= 8);
}

#[test]
fn art_retries_are_cancellable_and_skipped_after_normal_hits() {
    let regular = symbol(b"regular", 6);
    let before_art = |_: usize, _: usize, method: &str| !method.starts_with("Art ");
    let hits = scan_qr(&regular, QrMode::Enhanced, before_art).unwrap();
    assert_eq!(hits[0].bytes, b"regular");
    let blank = RgbaImageBuffer::new_transparent(180, 180);
    let error = scan_qr(&blank, QrMode::Enhanced, before_art).unwrap_err();
    assert_eq!(error, "Cancelled");
}

#[test]
fn untagged_gbk_reads_chinese_but_explicit_utf8_does_not_guess_after_error() {
    let mut data = Data {
        payload: vec![0xc4, 0xe3, 0xba, 0xc3],
        ..Default::default()
    };
    assert_eq!(payload_text(&data).as_deref(), Some("你好"));
    data.eci = Some(Eci::Utf8);
    assert!(payload_text(&data).is_none());
}

#[test]
fn scan_checks_bounds_and_cancellation_and_handles_empty_images() {
    let malformed = RgbaImageBuffer {
        width: u32::MAX,
        height: u32::MAX,
        pixels: vec![],
    };
    assert!(scan_qr(&malformed, QrMode::Quick, |_, _, _| true).is_err());
    let uniform = RgbaImageBuffer::new_transparent(100, 80);
    assert!(scan(&uniform, QrMode::Enhanced).is_empty());
    let mut seen = Vec::new();
    let stopped = scan_qr(&uniform, QrMode::BitPlanes, |done, total, _| {
        assert_eq!(total, 34);
        seen.push(done);
        done < 2
    });
    assert_eq!(stopped.unwrap_err(), "Cancelled");
    assert_eq!(seen, [0, 1, 2]);

    let mut last = 0;
    let complete = scan_qr(&uniform, QrMode::Quick, |done, total, label| {
        assert_eq!(total, 2);
        last = done;
        assert_eq!(label.is_empty(), done == total);
        true
    });
    assert!(complete.unwrap().is_empty());
    assert_eq!(last, 2);
}

#[test]
fn capped_long_edge_maps_corners_back_to_original_image() {
    let code = symbol(b"far edge", 8);
    let mut image = RgbaImageBuffer::new_transparent(MAX_SIDE * 2, code.height);
    image.pixels.fill(255);
    let offset = image.width - code.width;
    for (dst, src) in image
        .pixels
        .chunks_exact_mut(image.width as usize * 4)
        .zip(code.pixels.chunks_exact(code.width as usize * 4))
    {
        dst[offset as usize * 4..].copy_from_slice(src);
    }
    let hits = scan(&image, QrMode::Quick);
    assert_eq!(hits.len(), 1);
    assert!(hits[0].corners[0].0.abs_diff(offset + 32) <= 3);
    assert!(hits[0]
        .corners
        .iter()
        .all(|&(x, y)| x < image.width && y < image.height));
}

#[test]
fn wechat_rescales_fractional_corners_and_ignores_invalid_results() {
    let source = RgbaImageBuffer::new_transparent(400, 200);
    let view = GrayImage::new(100, 50);
    let mut hits = Vec::new();
    let code = |x| WeChatCode {
        bytes: b"additional".to_vec(),
        corners: [(x, -0.1), (100., 0.), (99.95, 50.), (x, 49.9)],
    };
    merge_wechat(
        vec![code(f32::NAN), code(68.25), code(68.75)],
        &view,
        &source,
        "Reduced",
        &mut hits,
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].decoder, QrDecoder::WeChat);
    assert_eq!(hits[0].text.as_deref(), Some("additional"));
    assert_eq!(
        hits[0].corners,
        [(273, 0), (399, 0), (399, 199), (273, 199)]
    );
}

#[test]
fn both_engines_must_match_payload_and_position_before_merging() {
    let make = |x, value: &str, decoder| QrHit {
        bytes: value.as_bytes().to_vec(),
        text: Some(value.to_owned()),
        corners: [(x, 0), (x + 24, 0), (x + 24, 24), (x, 24)],
        method: "Original".into(),
        decoder,
    };
    let mut hits = Vec::new();
    record(&mut hits, make(0, "a", QrDecoder::WeChat));
    record(&mut hits, make(1, "a", QrDecoder::Quircs(2)));
    record(&mut hits, make(0, "b", QrDecoder::Quircs(1)));
    record(&mut hits, make(26, "a", QrDecoder::WeChat));
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0].decoder, QrDecoder::Both(2));
    assert_eq!(hits[1].decoder, QrDecoder::Quircs(1));
    assert_eq!(hits[2].decoder, QrDecoder::WeChat);
}

#[test]
fn quick_bit_planes_and_cancelled_scans_do_not_start_wechat() {
    struct Unused;
    impl WeChatDecoder for Unused {
        fn detect(&mut self, _: &GrayImage, _: bool) -> Result<Vec<WeChatCode>, String> {
            panic!("unexpected call to WeChat")
        }
    }
    let image = symbol(b"offline", 3);
    for mode in [QrMode::Quick, QrMode::BitPlanes] {
        scan_qr_with_wechat(&image, mode, Some(&mut Unused), |_, _, _| true).unwrap();
    }
    let cancelled =
        scan_qr_with_wechat(&image, QrMode::Enhanced, Some(&mut Unused), |_, _, step| {
            !step.starts_with("WeChat / ")
        });
    assert_eq!(cancelled.err().as_deref(), Some("Cancelled"));
}
