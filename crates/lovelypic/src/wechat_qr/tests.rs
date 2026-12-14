use super::*;
use lovelypic_core::{
    qr::{scan_qr_with_wechat, QrDecoder, QrMode},
    RgbaImageBuffer,
};
use qrcode::{Color, QrCode};

#[test]
#[ignore = "requires LOVELY_QR_SAMPLE and LOVELY_QR_EXPECTED for an offline art QR"]
fn offline_art_qr_import() {
    use crate::state::AppStore;
    let bytes = std::fs::read(std::env::var_os("LOVELY_QR_SAMPLE").unwrap()).unwrap();
    let expected = std::env::var("LOVELY_QR_EXPECTED").unwrap();
    let mut app = AppStore::new();
    app.open_any_image_bytes("art QR", None, &bytes).unwrap();
    app.ensure_active_base_textures();
    let image = &app.active_tab().unwrap().mod_decode.as_ref().unwrap().image;
    let mut engine = Engine::new(&|| false);
    let report =
        scan_qr_with_wechat(image, QrMode::Enhanced, Some(&mut engine), |_, _, _| true).unwrap();
    assert_eq!(report.wechat_error, None);
    let hits: Vec<_> = report
        .hits
        .iter()
        .filter(|h| h.bytes == expected.as_bytes())
        .collect();
    assert_eq!(hits.len(), 1);
    let hit = hits[0];
    assert!(hit.text.as_deref() == Some(expected.as_str()));
    assert!(matches!(
        hit.decoder,
        QrDecoder::WeChat | QrDecoder::Both(_)
    ));
    assert!(hit
        .corners
        .iter()
        .all(|&(x, y)| x < image.width && y < image.height));
    eprintln!(
        "{}x{} {:?} {} {:?}",
        image.width, image.height, hit.decoder, hit.method, hit.corners
    );
}

fn symbol(bytes: &[u8], module: u32) -> GrayImage {
    let code = QrCode::new(bytes).unwrap();
    let width = code.width() as u32;
    let side = (width + 8) * module;
    GrayImage::from_fn(side, side, |x, y| {
        let col = (x / module).wrapping_sub(4);
        let row = (y / module).wrapping_sub(4);
        let dark = col < width && row < width && code[(col as usize, row as usize)] == Color::Dark;
        image::Luma([if dark { 0 } else { 255 }])
    })
}

fn rgba(image: &GrayImage) -> RgbaImageBuffer {
    let pixels = image
        .as_raw()
        .iter()
        .flat_map(|&v| [v, v, v, 255])
        .collect();
    RgbaImageBuffer::from_raw(image.width(), image.height(), pixels).unwrap()
}

#[test]
fn real_wechat_worker_reads_small_chinese_and_binary_codes_and_removes_files() {
    let mut engine = Engine::new(&|| false);
    let text = "你好，二维码".as_bytes();
    let binary = [0x00, 0xfa, 0x0d, 0x0a, 0x1a, 0xff];
    for (payload, scale) in [(text, 5), (b"LovelyPic-QR".as_slice(), 2), (&binary[..], 6)] {
        let image = symbol(payload, scale);
        let codes = engine.detect(&image, false).unwrap();
        assert_eq!(codes.len(), 1);
        assert_eq!(codes[0].bytes, payload);
        for &(x, y) in &codes[0].corners {
            assert!((0.0..image.width() as f32).contains(&x));
            assert!((0.0..image.height() as f32).contains(&y));
        }
    }
    let path = engine.worker.as_ref().unwrap()._dir.path().to_owned();
    drop(engine);
    assert!(!path.exists());
}

#[test]
fn super_resolution_recovers_a_resampled_31px_code() {
    // The detector alone found the crop but did not decode it when tested
    // with OpenCV 4.13.0 and the two SR parameters omitted.
    let tiny = image::imageops::resize(
        &symbol(b"LovelyPic-QR", 6),
        31,
        31,
        image::imageops::FilterType::Triangle,
    );
    let mut engine = Engine::new(&|| false);
    let report = scan_qr_with_wechat(
        &rgba(&tiny),
        QrMode::Enhanced,
        Some(&mut engine),
        |_, _, _| true,
    )
    .unwrap();
    assert_eq!(report.wechat_error, None);
    assert_eq!(report.hits.len(), 1);
    let hit = &report.hits[0];
    assert_eq!(hit.decoder, QrDecoder::WeChat);
    assert_eq!(hit.text.as_deref(), Some("LovelyPic-QR"));
    assert_eq!(hit.method, "Original");
    assert!(hit.corners.iter().all(|(x, y)| *x < 31 && *y < 31));
}

#[test]
fn enhanced_scan_confirms_an_inverted_code_with_both_engines() {
    let mut image = symbol(b"LovelyPic-QR", 5);
    image::imageops::invert(&mut image);
    let mut engine = Engine::new(&|| false);
    let report = scan_qr_with_wechat(
        &rgba(&image),
        QrMode::Enhanced,
        Some(&mut engine),
        |_, _, _| true,
    )
    .unwrap();
    assert_eq!(report.wechat_error, None);
    assert_eq!(report.hits.len(), 1);
    assert_eq!(report.hits[0].bytes, b"LovelyPic-QR");
    assert!(matches!(report.hits[0].decoder, QrDecoder::Both(_)));
}

#[test]
fn two_prints_of_the_same_qr_keep_separate_positions() {
    let code = symbol(b"repeated", 6);
    let w = code.width();
    let pair = GrayImage::from_fn(w * 2, w, |x, y| code[(x % w, y)]);
    let mut engine = Engine::new(&|| false);
    let mut report = scan_qr_with_wechat(
        &rgba(&pair),
        QrMode::Enhanced,
        Some(&mut engine),
        |_, _, _| true,
    )
    .unwrap();
    assert_eq!(report.wechat_error, None);
    assert_eq!(report.hits.len(), 2);
    report.hits.sort_by_key(|code| code.corners[0].0);
    for (i, hit) in report.hits.iter().enumerate() {
        assert_eq!(hit.text.as_deref(), Some("repeated"));
        assert_eq!(hit.decoder, QrDecoder::Both(1));
        assert!(hit.corners.iter().all(|(x, _)| x / w == i as u32));
    }
}

#[test]
fn stopped_worker_preserves_quircs_and_reports_the_failure() {
    let mut engine = Engine::new(&|| false);
    let image = symbol(b"fallback", 4);
    engine.detect(&image, false).unwrap();
    let worker = engine.worker.as_mut().unwrap();
    worker.child.kill().unwrap();
    worker.child.wait().unwrap();
    let report = scan_qr_with_wechat(
        &rgba(&image),
        QrMode::Enhanced,
        Some(&mut engine),
        |_, _, _| true,
    )
    .unwrap();
    assert!(report.wechat_error.is_some());
    assert_eq!(report.hits.len(), 1);
    assert_eq!(report.hits[0].bytes, b"fallback");
    assert!(matches!(report.hits[0].decoder, QrDecoder::Quircs(_)));
}

#[test]
fn rejects_oversized_and_truncated_pipe_frames() {
    assert!(read_reply(&u32::MAX.to_le_bytes()[..]).is_err());
    assert!(read_reply(&[1, 0, 0, 0, 0xff, 0xff, 0, 0][..]).is_err());
    assert!(read_reply(&[1, 0, 0, 0, 0x10, 0, 0, 0][..]).is_err());
}
