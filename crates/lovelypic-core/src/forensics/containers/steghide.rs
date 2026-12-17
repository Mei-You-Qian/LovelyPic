//! steghide 0.5.1 header recognition. The 65-bit header is scattered across
//! samples. A raw byte search for the magic or for "steghide" is meaningless.
//! Format reference: https://github.com/StegHigh/steghide/tree/master/src
use super::{DeepSearchCategory, DeepSearchFinding, DeepSearchTarget, Scan, StegoProofStep};
use md5::{Digest, Md5};
use std::collections::HashMap;

const MAGIC: u32 = 0x73688d;
const HEADER_BITS: usize = 65;
const CIPHERS: [&str; 23] = [
    "none",
    "twofish",
    "rijndael-128",
    "rijndael-192",
    "rijndael-256",
    "saferplus",
    "rc2",
    "xtea",
    "serpent",
    "safer-sk64",
    "safer-sk128",
    "cast-256",
    "loki97",
    "gost",
    "threeway",
    "cast-128",
    "blowfish",
    "des",
    "tripledes",
    "enigma",
    "arcfour",
    "panama",
    "wake",
];
const MODES: [&str; 8] = ["ecb", "cbc", "ofb", "cfb", "nofb", "ncfb", "ctr", "stream"];

pub(super) fn bmp(
    raster: &[u8],
    width: usize,
    stride: usize,
    bpp: usize,
    passphrase: &str,
    scan: &mut Scan,
) {
    // The BMP parser already validated the raster. Positions are in file
    // order (usually bottom-up), without row padding or palette expansion.
    let Some(count) = width.checked_mul(raster.len() / stride) else {
        return;
    };
    let (samples, bits) = match bpp {
        1 | 4 => (2, 1),
        8 => (3, 2),
        24 => (2, 2),
        _ => return,
    };
    let value = |pos: usize| {
        let row = &raster[pos / width * stride..];
        let x = pos % width;
        if bpp == 24 {
            let [b, g, r] = [row[3 * x], row[3 * x + 1], row[3 * x + 2]];
            (((r ^ g) & 1) << 1) | ((r ^ b) & 1)
        } else {
            let bit = x * bpp;
            row[bit / 8] >> (8 - bpp - bit % 8)
        }
    };
    inspect(
        count,
        samples,
        bits,
        value,
        passphrase,
        &format!("BMP {bpp} bpp"),
        scan,
    );
}

pub(super) fn jpeg(count: usize, parities: &[u8], passphrase: &str, scan: &mut Scan) {
    inspect(
        count,
        3,
        1,
        |i| (parities[i / 8] >> (i % 8)) & 1,
        passphrase,
        "JPEG DCT",
        scan,
    );
}

fn inspect(
    count: usize,
    samples: usize,
    bits: usize,
    value: impl Fn(usize) -> u8,
    passphrase: &str,
    source: &str,
    scan: &mut Scan,
) {
    let Ok(count) = u32::try_from(count) else {
        return;
    };
    let capacity = count as usize / samples * bits;
    if capacity < HEADER_BITS + 10 {
        return;
    }
    scan.steghide_checked = true;
    // MD5 is part of the file format's selector, not a password verifier.
    let mut state = Md5::digest(passphrase.as_bytes())
        .chunks_exact(4)
        .fold(0u32, |s, word| {
            s ^ u32::from_le_bytes(word.try_into().unwrap())
        });
    // Sparse Fisher-Yates. Only the first <=195 positions are needed.
    let mut swaps = HashMap::new();
    let mut next = (0..count).map(|i| {
        state = state.wrapping_mul(1_367_208_549).wrapping_add(1);
        let j = i + ((u64::from(count - i) * u64::from(state)) >> 32) as u32;
        let at_i = swaps.remove(&i).unwrap_or(i);
        let index = if i == j {
            at_i
        } else {
            swaps.insert(j, at_i).unwrap_or(j)
        };
        value(index as usize)
    });
    let mut header = 0u128;
    for shift in (0..HEADER_BITS).step_by(bits) {
        let sum: u16 = next.by_ref().take(samples).map(u16::from).sum();
        header |= u128::from(sum & ((1 << bits) - 1)) << shift;
        if shift + bits == 24 && header != u128::from(MAGIC) {
            return;
        }
    }
    let Some((algorithm, mode, plain_bits)) = parse_header(header, capacity) else {
        return;
    };
    let (phrase_zh, phrase_en) = if passphrase.is_empty() {
        ("空口令", "empty passphrase")
    } else {
        ("指定口令", "supplied passphrase")
    };
    let (encryption_zh, encryption_en) = if algorithm == 0 {
        ("未加密", "unencrypted")
    } else {
        ("已加密", "encrypted")
    };
    let cipher = if algorithm == 0 {
        "none".to_owned()
    } else {
        format!("{} / {}", CIPHERS[algorithm as usize], MODES[mode as usize])
    };
    let proof = StegoProofStep {
        title_zh: "核对 steghide 数据头与容量".into(),
        title_en: "Validate steghide header and capacity".into(),
        detail_zh: format!("按{phrase_zh}确定采样顺序，每 {samples} 个样本读 {bits} 位。魔数和版本匹配，声明的 {plain_bits} 位明文在 {capacity} 位载体容量内。"),
        detail_en: format!("Using the {phrase_en}, read {bits} bit(s) per {samples} samples. Magic and version match. The declared {plain_bits} plaintext bits fit the {capacity}-bit carrier."),
        bit_samples: Vec::new(),
        assembled_bits: None,
        result_byte_hex: None,
        result_char: None,
    };
    scan.add_tool_finding(DeepSearchFinding {
        id: 0,
        category: DeepSearchCategory::StegoTool,
        confidence: 98.,
        headline_zh: format!("检出 steghide 数据头 · {encryption_zh}"),
        headline_en: format!("steghide header detected · {encryption_en}"),
        where_zh: format!("{source} · 分散在 {count} 个可用样本中"),
        where_en: format!("{source} · scattered across {count} eligible samples"),
        method_zh: format!("用{phrase_zh}核验魔数、版本、加密参数和长度"),
        method_en: format!("Check magic, version, cipher fields and length with the {phrase_en}"),
        tech_spec: format!("steghide v0 · 0x{MAGIC:06X} · algo={algorithm} mode={mode}"),
        explain_zh: "仅识别到数据头。长度包含内部字段，不能据此推断原文件大小。未解密或校验内容。".into(),
        explain_en: "The declared size includes internal fields. The original file size is unknown. Contents were neither decrypted nor verified.".into(),
        preview_text: format!("{cipher} · {plain_bits} bit"),
        copy_text: None,
        proof_steps: vec![proof],
        target: DeepSearchTarget::ChunkStructure {
            chunk_indices: Vec::new(),
            highlight_label_zh: "steghide 数据头".into(),
            highlight_label_en: "steghide header".into(),
            file_offset: None,
            byte_len: 0,
            preview_png_bytes: None,
        },
        carved_bytes: None,
        carved_extension: None,
        zip_entries: Vec::new(),
        openable_png_bytes: None,
    });
}

fn parse_header(header: u128, capacity: usize) -> Option<(u8, u8, usize)> {
    // LSB first: magic (24), unary version 0 (1), cipher (5), mode (3),
    // plaintext bit count (32). Ignore the extra bit from a 4-ary symbol.
    let algorithm = ((header >> 25) & 31) as u8;
    let mode = ((header >> 30) & 7) as u8;
    let plain_bits = (header >> 33) as u32 as usize;
    // Uncompressed streams have two flags and a NUL-terminated name.
    // Compressed streams have one flag, a 32-bit size and whole zlib bytes.
    let plausible_size = match plain_bits % 8 {
        2 => plain_bits >= 10,
        1 => plain_bits > 33,
        _ => false,
    };
    if header & 0x1ff_ffff != u128::from(MAGIC) || !plausible_size {
        return None;
    }
    // Block ciphers require padding and, except for ECB, an IV. Validate
    // the encoded size without allocating anything based on file contents.
    let stored_bits = match algorithm {
        0 => plain_bits,
        1..=18 if mode != 7 => {
            let block_bits = match algorithm {
                1 | 2 | 5 | 8 | 11 | 12 => 128,
                3 => 192,
                4 => 256,
                14 => 96,
                _ => 64,
            };
            plain_bits
                .checked_next_multiple_of(block_bits)?
                .checked_add(if mode == 0 { 0 } else { block_bits })?
        }
        19..=22 if mode == 7 => plain_bits.checked_next_multiple_of(8)?,
        _ => return None,
    };
    (HEADER_BITS.checked_add(stored_bits)? <= capacity).then_some((algorithm, mode, plain_bits))
}

#[test]
fn rejects_corrupt_or_impossible_headers() {
    let header = u128::from(MAGIC) | (2 << 25) | (1 << 30) | (74 << 33);
    assert_eq!(parse_header(header, 321), Some((2, 1, 74)));
    assert!(parse_header(header, 320).is_none());
    for invalid in [
        header ^ 1,
        header | (1 << 24),
        header | (31 << 25),
        header | (7 << 30),
        header | (1 << 33),
        header | (1 << 64),
    ] {
        assert!(parse_header(invalid, 1000).is_none());
    }
}
