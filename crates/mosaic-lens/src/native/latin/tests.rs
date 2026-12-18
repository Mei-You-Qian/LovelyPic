use super::*;
use crate::{layout::Grid, solver::alphabet};

// Generate average blocks by integrating individual pixels in a line.
// Deliberately leave the estimated count at one character per em.
fn sample(text: &str, mode: &str) -> (RgbImage, Options) {
    let b = 3;
    let em = 16;
    let chars: Vec<_> = text.chars().collect();
    let font = render(&chars, em, 400, 5).unwrap();
    let width = font.advances.iter().sum::<i32>();
    let width = (width + b - 1) / b * b;
    let h = 18;
    let mut ink = vec![0u32; (width * h) as usize];
    let mut pen = 0;
    for (i, &advance) in font.advances.iter().enumerate() {
        let s = font.stride;
        for y in 0..h {
            for x in 0..advance {
                let k = i * s * s + (PAD + y + 2) as usize * s + (PAD + x) as usize;
                let a = &font.data;
                ink[(y * width + pen + x) as usize] += a[k + s + 1] + a[k] - a[k + 1] - a[k + s];
            }
        }
        pen += advance;
    }
    let mut im = RgbImage::from_pixel((width + 12) as u32, (h + 12) as u32, image::Rgb([255; 3]));
    for left in (0..width).step_by(b as usize) {
        for top in (0..h).step_by(b as usize) {
            let mut sum = 0;
            for y in top..top + b {
                for x in left..left + b {
                    sum += ink[(y * width + x) as usize]
                }
            }
            let shade = 255 - (sum as f32 / (b * b) as f32).round() as u8;
            for y in top..top + b {
                for x in left..left + b {
                    im.put_pixel((6 + x) as u32, (6 + y) as u32, image::Rgb([shade; 3]))
                }
            }
        }
    }
    let count = (width / em) as usize;
    let pitch = width as f32 / count as f32;
    let opts = Options {
        rows: vec![Row {
            sizing: None,
            x: 6. + (pitch - 1.) / 2.,
            y: 14.5,
            pitch,
            side: h as f32,
            count,
        }],
        grid: Grid {
            block: b as u32,
            ox: 0,
            oy: 0,
            strength: 1.,
        },
        alphabet: mode.into(),
        ..Default::default()
    };
    (im, opts)
}
#[test]
#[cfg_attr(not(has_yahei), ignore = "requires Microsoft YaHei glyph metrics")]
fn narrow_wide_letters_and_digits_cross_grid_edges() {
    let fonts = crate::app::fonts()
        .into_iter()
        .enumerate()
        .filter(|(_, f)| f.name == "微软雅黑")
        .collect::<Vec<_>>();
    for (text, mode) in [
        ("WiFi82", "latin"),
        ("Wink", "english"),
        ("Hi-29", "id"),
        ("WiFi下载", "zh_en"),
    ] {
        let (im, opts) = sample(text, mode);
        let chars = alphabet(&opts).unwrap();
        let (fits, trials) = proportional(&im, &opts, &fonts, &chars, &false.into(), &0.into());
        assert!(trials > 1);
        let f = &fits[0];
        assert_eq!(f.report.text(), text);
        assert_eq!(f.opts.rows[0].count, text.chars().count());
        assert!(f.report.native_widths.windows(2).any(|w| w[0] != w[1]));
        assert!(fits.iter().all(|f| {
            f.report
                .cells
                .iter()
                .flat_map(|c| &c.top)
                .all(|v| chars.contains(&v.ch))
        }));
    }
}
#[test]
#[cfg_attr(not(has_yahei), ignore = "requires Microsoft YaHei glyph metrics")]
fn switches_scripts_and_keeps_case() {
    let (im, mut opts) = sample("WiFi下载", "all");
    opts.alphabet = "custom".into();
    opts.custom = "下载上传WiFamDki".into();
    let fonts = crate::app::fonts()
        .into_iter()
        .enumerate()
        .filter(|(_, f)| f.name == "微软雅黑")
        .collect::<Vec<_>>();
    let chars = alphabet(&opts).unwrap();
    let (fits, _) = proportional(&im, &opts, &fonts, &chars, &false.into(), &0.into());
    assert_eq!(fits[0].report.text(), "WiFi下载");
    assert!(
        proportional(&im, &opts, &fonts, &chars, &true.into(), &0.into())
            .0
            .is_empty()
    );
}
#[test]
fn explicit_alphabets_are_strict() {
    for mode in [
        "english", "id", "latin", "auto", "all", "mixed", "zh", "num", "zh_en",
    ] {
        let chars = alphabet(&Options {
            alphabet: mode.into(),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            chars.contains(&'中'),
            matches!(mode, "auto" | "all" | "zh" | "mixed" | "zh_en")
        );
        assert_eq!(
            chars.contains(&'7'),
            !matches!(mode, "english" | "zh" | "zh_en")
        );
        assert_eq!(chars.contains(&'-'), matches!(mode, "auto" | "all" | "id"));
        for c in ['w', 'W'] {
            assert_eq!(chars.contains(&c), !matches!(mode, "zh" | "mixed" | "num"));
        }
    }
    assert!(crate::english::bonus("window") > 0.);
    assert_eq!(crate::english::bonus("id-01"), 0.);
    assert!(!crate::english::enabled("id"));
}
#[test]
fn subtract_only_sustained_underline() {
    let mut cols = vec![EMPTY; 60];
    for (i, c) in cols.iter_mut().enumerate() {
        c[1] = 0.3;
        c[3] = if i < 10 {
            0.04
        } else {
            0.25 + (i % 4) as f32 * 0.05
        };
    }
    assert!(metrics::underline(&mut cols, 4, 4));
    assert_eq!(cols[0][3], 0.04);
    assert!(cols[20][3] < 0.02);
    assert_eq!(cols[50][1], 0.3);
    assert!(!metrics::underline(&mut cols, 4, 4));
}
#[test]
#[cfg_attr(not(has_yahei), ignore = "requires Microsoft YaHei glyph metrics")]
fn small_letter_metrics_preserve_fractions_and_punctuation() {
    let chars = alphabet(&Options::default()).unwrap();
    for c in "，。:【】[]".chars() {
        assert!(chars.contains(&c))
    }
    let bank = render(&['W', 'i', 'n', '宽'], 14, 400, 5).unwrap();
    let style = Style {
        face: 0,
        family: YAHEI,
        em: 14,
        weight: 400,
        dy: -3,
        gain: 1.,
    };
    let widths = metrics::design_widths(&bank, style).unwrap();
    assert!(widths[0] > widths[1]);
    assert_eq!(widths[3], 14 * metrics::SUB);
    assert!(widths.iter().any(|x| x % metrics::SUB != 0));
}
#[test]
#[cfg_attr(not(has_yahei), ignore = "requires Microsoft YaHei glyph metrics")]
fn faint_han_with_narrow_digits_uses_only_the_requested_alphabet() {
    let (mut im, opts) = sample("今天阅读第23页", "mixed");
    for p in im.pixels_mut() {
        *p = image::Rgb([255 - (255 - p[0]) / 2; 3]);
    }
    let fonts = crate::app::fonts()
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>();
    let chars = alphabet(&opts).unwrap();
    let model = Calibrated::find(&im, &opts, &fonts, &chars, &false.into()).unwrap();
    let f = model.fit(&im, &opts, &false.into()).unwrap();
    assert_eq!(f.report.text(), "今天阅读第23页");
    assert!(
        f.report
            .cells
            .iter()
            .flat_map(|c| &c.top)
            .all(|v| !v.ch.is_ascii() || v.ch.is_ascii_digit())
    );
    assert!(f.report.native_widths[5] < f.report.native_widths[4]);
    assert!(model.fit(&im, &opts, &true.into()).is_none());
}

#[test]
fn joined_words_in_hashtags_require_both_parts() {
    assert!(crate::english::tag_bonus("windowmanager") > 0.);
    assert_eq!(crate::english::tag_bonus("zqwxmanager"), 0.);
    assert_eq!(crate::english::tag_bonus("简短中文manager"), 0.);
}
#[test]
#[cfg_attr(not(has_yahei), ignore = "requires Microsoft YaHei glyph metrics")]
fn continuous_lowercase_uses_word_breaks_without_inserting_spaces() {
    let (mut image, opts) = sample("greenpepper", "auto");
    for p in image.pixels_mut() {
        *p = image::Rgb([255 - ((255 - p[0]) as u16 * 2 / 3) as u8; 3]);
    }
    let fonts = crate::app::fonts()
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>();
    let chars = alphabet(&opts).unwrap();
    let (fits, _) = latin_line(&image, &opts, &fonts, &chars, &false.into()).unwrap();
    let ideas = crate::language::rank(&fits, "", &false.into()).unwrap();
    assert_eq!(ideas[0].text, "greenpepper");
    assert!(fits.iter().all(|fit| {
        fit.report
            .cells
            .iter()
            .flat_map(|c| &c.top)
            .all(|v| v.ch.is_ascii())
    }));
    assert!(latin_line(&image, &opts, &fonts, &chars, &true.into()).is_none());
    let strict = Options {
        alphabet: "mixed".into(),
        ..opts
    };
    assert!(latin_line(&image, &strict, &fonts, &chars, &false.into()).is_none());
}

#[test]
fn filename_alphabet_allows_spaces_but_excludes_windows_path_separators() {
    let explicit = Options {
        alphabet: "filename".into(),
        ..Default::default()
    };
    let auto = Options {
        explorer: true,
        ..Default::default()
    };
    let allowed = alphabet(&explicit).unwrap();
    assert_eq!(allowed, alphabet(&auto).unwrap());
    for c in "Aa文件7._- ()[]+".chars() {
        assert!(allowed.contains(&c));
    }
    for c in "\\/:*?\"<>|\t\n".chars() {
        assert!(!allowed.contains(&c));
    }
    let strict = Options {
        alphabet: "num".into(),
        ..auto
    };
    assert_eq!(alphabet(&strict).unwrap().len(), 10);
}

// Integrate all channels of the glyphs pixel by pixel. Do not use the
// matcher's block rasterizer or any filesystem data as a name dictionary.
#[test]
#[cfg_attr(not(has_yahei), ignore = "requires Microsoft YaHei glyph metrics")]
fn file_list_distinguishes_a_selection_dotfiles_and_mixed_case() {
    let mut im = RgbImage::from_pixel(512, 152, image::Rgb([255; 3]));
    let labels = [".Config", "Map_3.7.zip", "lib", "报告 A2.md", "Test-01.txt"];
    let ox = 3u32;
    let oy = 2u32;
    let paint = |im: &mut RgbImage, x: u32, y: u32, c: [u8; 3]| {
        for j in y..y + 4 {
            for k in x..x + 4 {
                im.put_pixel(k, j, image::Rgb(c));
            }
        }
    };
    for (idx, label) in labels.iter().enumerate() {
        let y = oy + 8 + 28 * idx as u32;
        let background = if idx == 1 { [204, 232, 255] } else { [255; 3] };
        for dy in 0..5 {
            for dx in 0..126 {
                paint(&mut im, ox + dx * 4, y + dy * 4, background)
            }
            for dx in 1..5 {
                paint(&mut im, ox + dx * 4, y + dy * 4, [237, 194, 50])
            }
        }
        for dy in 1..4 {
            for dx in (64..90).chain(103..114) {
                let color = 140 + (dx + dy * 3) % 5 * 16;
                paint(&mut im, ox + dx * 4, y + dy * 4, [color as u8; 3])
            }
        }
        let chars: Vec<_> = label.chars().collect();
        let f = render_bank(&chars, 12, 400, 5, YAHEI, true).unwrap();
        let mut ink = [[[0u32; 3]; 5]; 52];
        let mut pen = 2;
        let st = f.stride;
        for (k, &advance) in f.advances.iter().enumerate() {
            for v in 0..19 {
                for u in 0..advance as usize {
                    let t = k * st * st + (PAD as usize + v) * st + PAD as usize + u;
                    let values = |p: usize| [f.rb[p][0], f.data[p], f.rb[p][1]];
                    for (c, channel) in ink[(pen + u) / 4][(1 + v) / 4].iter_mut().enumerate() {
                        *channel += values(t + st + 1)[c] + values(t)[c]
                            - values(t + 1)[c]
                            - values(t + st)[c]
                    }
                }
            }
            pen += advance as usize;
        }
        for (i, col) in ink.iter().enumerate() {
            for (j, total) in col.iter().enumerate() {
                let rgb = std::array::from_fn(|c| {
                    (background[c] as f32 * (1. - total[c] as f32 / (16. * 255.))).round() as u8
                });
                paint(&mut im, ox + 24 + i as u32 * 4, y + j as u32 * 4, rgb)
            }
        }
    }
    let detected = crate::layout::detect(&im);
    assert!(detected.explorer);
    assert_eq!(
        (detected.grid.block, detected.grid.ox, detected.grid.oy),
        (4, ox, oy)
    );
    assert_eq!(detected.rows.len(), labels.len());
    assert!(
        detected
            .rows
            .iter()
            .all(|r| (r.x - (r.pitch - 1.) / 2. - 27.).abs() < 0.01 && r.cx(r.count - 1) < 230.)
    );
    let options = Options {
        explorer: true,
        grid: detected.grid,
        size: detected.size,
        rows: detected.rows,
        ..Default::default()
    };
    let fonts = crate::app::fonts()
        .into_iter()
        .enumerate()
        .filter(|(_, f)| f.name == "微软雅黑")
        .collect::<Vec<_>>();
    let r = crate::search::run(&im, &options, &fonts, true, "", &false.into(), &0.into()).unwrap();
    let names: Vec<_> = r
        .messages
        .iter()
        .map(|m| m.ideas[0].text.as_str())
        .collect();
    assert_eq!(names, labels);
    assert!(r.fits[0].report.chroma);
    let manual = Options {
        alphabet: "filename".into(),
        grid: options.grid,
        rows: vec![Row {
            sizing: None,
            ..options.rows[4]
        }],
        ..Default::default()
    };
    let single =
        crate::search::run(&im, &manual, &fonts, true, "", &false.into(), &0.into()).unwrap();
    assert_eq!(single.ideas[0].text, labels[4]);
    assert!(crate::search::run(&im, &options, &fonts, true, "", &true.into(), &0.into()).is_err());
    // A single-column chat with the same rhythm has no Details-view anchors.
    for y in 0..im.height() {
        for x in 244..im.width() {
            im.put_pixel(x, y, image::Rgb([255; 3]))
        }
    }
    assert!(!crate::layout::detect(&im).explorer);
}
