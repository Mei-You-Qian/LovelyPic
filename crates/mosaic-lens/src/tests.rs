use crate::{demo, layout, solver};
use solver::{Mode, Options, solve};
use std::sync::atomic::AtomicBool;

#[test]
fn host_snapshot_keeps_resolution_rgb_order_and_flattens_alpha_once() {
    let mut image = image::RgbaImage::new(32, 16);
    image.put_pixel(0, 0, image::Rgba([10, 80, 200, 255]));
    image.put_pixel(1, 0, image::Rgba([0, 255, 0, 128]));
    let source = crate::app::Source::Host("未保存的图.png".to_owned(), image);
    let doc = crate::app::read(source).unwrap();
    assert_eq!(doc.name, "未保存的图.png");
    assert!(!doc.example);
    assert_eq!(doc.image.dimensions(), (32, 16));
    assert_eq!(doc.image.get_pixel(0, 0).0, [10, 80, 200]);
    assert_eq!(doc.image.get_pixel(1, 0).0, [127, 255, 127]);
    assert_eq!(doc.image.get_pixel(2, 0).0, [255, 255, 255]);
}

fn font_data() -> Vec<u8> {
    let raw = include_bytes!(concat!(env!("OUT_DIR"), "/builtin.ttf"));
    if !raw.is_empty() {
        raw.to_vec()
    } else {
        std::fs::read("C:/Windows/Fonts/msyh.ttc").expect("set MISANS_TTF or use Microsoft YaHei")
    }
}
#[test]
fn auto_tiles_and_center_samples() {
    let f = font_data();
    let im = demo::example(&f).unwrap();
    let l = layout::detect(&im);
    println!("{l:?}");
    assert_eq!(l.rows.iter().map(|r| r.count).collect::<Vec<_>>(), [7, 6]);
    assert_eq!((l.grid.block, l.grid.ox, l.grid.oy), (6, 2, 3));
    let o = Options {
        rows: l.rows,
        grid: l.grid,
        size: l.size,
        ..Default::default()
    };
    let r = solve(&im, &o, &f, &false.into()).unwrap();
    assert_eq!(r.text(), demo::EXAMPLE.concat());
}
#[test]
fn phases_modes_and_contrast() {
    let f = font_data();
    for (mode, b, px, py, light) in [
        (Mode::Average, 5, 1, 2, true),
        (Mode::Corner, 4, 3, 0, false),
        (Mode::Center, 7, 2, 6, false),
        (Mode::Average, 8, 4, 1, false),
    ] {
        let im = demo::render(&f, &["7510629384"], b, px, py, mode, light).unwrap();
        let l = layout::detect(&im);
        println!("{mode:?} {l:?}");
        assert_eq!(
            (l.grid.block, l.grid.ox, l.grid.oy),
            (b as u32, px as u32, py as u32)
        );
        let o = Options {
            rows: l.rows,
            grid: l.grid,
            size: l.size,
            mode,
            alphabet: "num".into(),
            ..Default::default()
        };
        let r = solve(&im, &o, &f, &false.into()).unwrap();
        assert_eq!(r.text(), "7510629384");
    }
}
#[test]
fn manual_and_custom() {
    let f = font_data();
    let im = demo::render(&f, &["树木山水"], 4, 0, 1, Mode::Center, true).unwrap();
    let rows = vec![layout::Row {
        sizing: None,
        x: 83.5,
        y: 83.5,
        count: 4,
        side: 70.,
        pitch: 84.,
    }];
    let grid = layout::grid(&im, &rows, 0);
    let mut o = Options {
        rows,
        grid,
        size: 42.5,
        alphabet: "custom".into(),
        custom: "  水山木树树 云 星 云".into(),
        ..Default::default()
    };
    let rep = solve(&im, &o, &f, &false.into()).unwrap();
    assert_eq!(rep.text(), "树木山水");
    assert_eq!(rep.tested, 6);
    assert!(solve(&im, &o, &f, &AtomicBool::new(true)).is_err());
    o.grid.block = 0;
    assert!(solve(&im, &o, &f, &AtomicBool::new(false)).is_err());
}
#[test]
fn reject_empty_images_and_bad_rows() {
    let f = font_data();
    let im = image::RgbImage::new(110, 80);
    assert!(layout::detect(&im).rows.is_empty());
    let mut o = Options::default();
    assert!(solve(&im, &o, &f, &false.into()).is_err());
    o.rows.push(layout::Row {
        sizing: None,
        x: 10.,
        y: 10.,
        count: 4,
        side: 16.,
        pitch: 16.,
    });
    assert!(solve(&im, &o, &f, &false.into()).is_err());
    o.rows[0].count = 0;
    assert!(solve(&im, &o, &f, &false.into()).is_err());
}

#[test]
fn blank_cell_has_no_invented_answer() {
    let f = font_data();
    let mut im = demo::render(&f, &["12345"], 5, 2, 0, Mode::Center, true).unwrap();
    let bg = *im.get_pixel(49, 49);
    for y in 49..119 {
        for x in 217..287 {
            im.put_pixel(x, y, bg)
        }
    }
    let l = layout::detect(&im);
    let o = Options {
        rows: l.rows,
        grid: l.grid,
        size: l.size,
        alphabet: "num".into(),
        ..Default::default()
    };
    let r = solve(&im, &o, &f, &false.into()).unwrap();
    assert_eq!(r.text(), "12?45");
    assert!(r.cells[2].weak && r.cells[2].top.is_empty());
}

#[test]
fn font_comparison_rejects_missing_cjk_coverage() {
    let fonts = crate::app::fonts();
    let Some(latin) = fonts.iter().position(|f| f.name == "Arial") else {
        return;
    };
    let f = fonts[0].load().unwrap();
    let im = demo::render(&f, &["北风吹369"], 4, 1, 1, Mode::Average, true).unwrap();
    let l = layout::detect(&im);
    let o = Options {
        rows: l.rows,
        grid: l.grid,
        size: l.size,
        mode: Mode::Average,
        alphabet: "custom".into(),
        custom: "吹风北船雪0369".into(),
        ..Default::default()
    };
    let trial = [(latin, fonts[latin].clone()), (0, fonts[0].clone())];
    let best = crate::app::compare(&im, &o, &trial, &false.into()).unwrap();
    assert_eq!(best.compared, 1);
    assert_eq!(best.face, 0);
    assert_eq!(best.report.text(), "北风吹369");
}

#[test]
fn manual_grid_on_plain_background_and_small_contrast() {
    let f = font_data();
    let mut im = demo::render(&f, &["JZ458X"], 4, 3, 1, Mode::Center, true).unwrap();
    let bg = *im.get_pixel(49, 49);
    let gutter = *im.get_pixel(0, 0);
    for p in im.pixels_mut() {
        if *p == gutter {
            *p = bg
        }
    }
    assert!(layout::detect(&im).rows.is_empty());
    let rows = vec![layout::Row {
        sizing: None,
        x: 83.5,
        y: 83.5,
        pitch: 84.,
        side: 70.,
        count: 6,
    }];
    let grid = layout::grid(&im, &rows, 0);
    let mut o = Options {
        rows,
        grid,
        size: 42.5,
        alphabet: "latin".into(),
        tone: "manual".into(),
        bg: bg.0,
        fg: [255; 3],
        ..Default::default()
    };
    let r = solve(&im, &o, &f, &false.into()).unwrap();
    assert_eq!(r.text(), "JZ458X");
    o.fg = o.bg;
    assert!(solve(&im, &o, &f, &false.into()).is_err());
}

/// Run on a local test case, independent of the packaged synthetic fixture.
#[test]
#[ignore = "set MOSAIC_CASE to a path to test a private image"]
fn local_case() {
    let p = std::env::var_os("MOSAIC_CASE").expect("MOSAIC_CASE");
    let doc = crate::app::read(crate::app::Source::Path(p.into())).unwrap();
    let l = doc.layout;
    println!("Detected {:?}", l);
    if l.explorer {
        for r in &l.rows {
            let x = (r.x - (r.pitch - 1.) / 2.).round() as i32;
            println!(
                "name area x {}..{}, y {}..{}",
                x,
                x + (r.pitch * r.count as f32).round() as i32,
                r.y - (r.side - 1.) / 2.,
                r.y + (r.side + 1.) / 2.
            );
        }
    }
    if std::env::var_os("MOSAIC_LAYOUT_ONLY").is_some() {
        return;
    }
    let o = Options {
        rows: l.rows,
        grid: l.grid,
        size: l.size,
        explorer: l.explorer,
        alphabet: std::env::var("MOSAIC_SET").unwrap_or_else(|_| "auto".to_owned()),
        ..Default::default()
    };
    let fs = crate::app::fonts()
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>();
    let a = crate::search::run(&doc.image, &o, &fs, l.strip, "", &false.into(), &0.into()).unwrap();
    println!("{}", a.summary());
    for (i, m) in a.messages.iter().enumerate() {
        println!(
            "line {} {:.4} {} · {} px",
            i + 1,
            m.ideas[0].error,
            m.ideas[0].text,
            m.opts.size
        )
    }
    for item in a.ideas {
        println!(
            "{}  rms {:.4} rank {:.4} {} {}  ({} adjusted / {})",
            item.text,
            item.error,
            item.score,
            fs[a.fits[item.fit].face].1.name,
            item.evidence,
            item.changes,
            a.fits[item.fit].report.text()
        );
    }
}

#[test]
fn automatic_finds_period_face_and_rule_from_wrong_defaults() {
    let fonts: Vec<_> = crate::app::fonts()
        .into_iter()
        .enumerate()
        .take(2)
        .collect();
    let f = fonts[0].1.load().unwrap();
    for (mode, block) in [(Mode::Average, 6), (Mode::Corner, 5), (Mode::Center, 4)] {
        let im = demo::render(&f, &["风吹山海", "晴空万里"], block, 2, 1, mode, true).unwrap();
        let l = layout::detect(&im);
        let o = Options {
            rows: l.rows,
            size: 31.,
            grid: layout::grid(&im, &[], 3),
            alphabet: "custom".into(),
            custom: "黄河长江山风吹海明日晴空万里画花北三春也".into(),
            ..Default::default()
        };
        let progress = std::sync::atomic::AtomicUsize::new(0);
        let result =
            crate::search::run(&im, &o, &fonts, false, "", &false.into(), &progress).unwrap();
        let answer = &result.ideas[0];
        let best = &result.fits[answer.fit];
        assert_eq!(answer.text, "风吹山海晴空万里");
        assert_eq!(best.face, 0);
        assert_eq!(best.opts.grid.block, block as u32);
        assert_eq!(best.opts.mode, mode);
        assert!((best.opts.size - 42.5).abs() < 0.2);
        assert!(result.modes == 3 && result.blocks >= 3 && result.sizes > 4 && result.tests >= 24);
        assert_eq!(progress.load(std::sync::atomic::Ordering::Relaxed), 100);
        assert!(crate::search::run(&im, &o, &fonts, false, "", &true.into(), &progress).is_err());
    }
}

#[test]
fn automatic_finds_single_band_without_boxes() {
    // A cropped band of flat, periodic blocks on paper with a thin frame.
    let mut im = image::RgbImage::from_pixel(144, 34, image::Rgb([248; 3]));
    for x in 0..144 {
        im.put_pixel(x, 1, image::Rgb([45; 3]));
        im.put_pixel(x, 32, image::Rgb([45; 3]));
    }
    for x in 12..132 {
        for y in 9..25 {
            let v = 35 + (((x - 12) / 4 * 23 + (y - 9) / 4 * 39) % 151) as u8;
            im.put_pixel(x, y, image::Rgb([v; 3]));
        }
    }
    let l = layout::detect(&im);
    assert!(l.strip);
    assert_eq!(l.rows.len(), 1);
    assert_eq!((l.grid.block, l.grid.ox, l.grid.oy), (4, 0, 1));
    let r = l.rows[0];
    assert!((r.pitch * r.count as f32 - 120.).abs() < 0.01);
    assert_eq!(r.side, 16.);
    assert!((r.y - 16.5).abs() < 0.01);
}

fn ranking_fixture() -> crate::search::Fit {
    use solver::{Candidate, Cell, Report};
    let sets = [
        vec![('学', 0.052), ('雪', 0.055)],
        vec![('校', 0.061), ('消', 0.063)],
        vec![('1', 0.02), ('2', 0.021)],
        vec![],
    ];
    let cells = sets
        .into_iter()
        .map(|v| Cell {
            weak: true,
            blank: v.is_empty(),
            samples: 12,
            top: v
                .into_iter()
                .map(|(ch, error)| Candidate { ch, error })
                .collect(),
        })
        .collect();
    let report = Report {
        native_centers: vec![],
        native_widths: vec![],
        cells,
        tested: 6,
        skipped: 0,
        ms: 1,
        colors: vec![],
        chroma: false,
    };
    crate::search::Fit {
        face: 0,
        loss: 0.05,
        opts: Options::default(),
        report,
    }
}
#[test]
fn context_respects_candidates_and_missing_evidence() {
    let fits = [ranking_fixture(), ranking_fixture()];
    let r = crate::language::rank(&fits, "", &false.into()).unwrap();
    assert_eq!(r[0].text, "学校1?");
    assert_eq!(r.len(), 5);
    assert_eq!(
        r.iter()
            .map(|x| &x.text)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        5
    );
    assert!(
        r.iter()
            .all(|x| x.text.ends_with('?') && x.error.is_finite())
    );
    let hinted = crate::language::rank(&fits, "??2天", &false.into()).unwrap();
    assert_eq!(hinted[0].text, "学校2?");
    assert!(hinted[0].evidence.contains("线索"));
    let word = crate::language::rank(&fits, "天空 2", &false.into()).unwrap();
    assert_eq!(word[0].text, "学校2?");
    assert!(crate::language::rank(&fits, "", &true.into()).is_err());
}
#[test]
fn language_can_resolve_a_visual_tie_without_overriding_a_clear_match() {
    let mut fit = ranking_fixture();
    fit.report.cells[0].top[0].ch = '错';
    fit.report.cells[0].top[1].ch = '学';
    assert_eq!(fit.report.text(), "错校1?");
    let first = crate::language::rank(std::slice::from_ref(&fit), "", &false.into()).unwrap();
    assert_eq!(first[0].text, "学校1?");
    fit.report.cells[0].top[1].error = 0.33;
    let second = crate::language::rank(&[fit], "学校", &false.into()).unwrap();
    assert_eq!(second[0].text, "错校1?");
}
#[test]
fn compatible_addresses_and_no_secret_in_urls() {
    use crate::ai::endpoint;
    for raw in [
        "https://host.example/",
        "https://host.example/v1",
        "https://host.example/v1/chat/completions",
    ] {
        assert_eq!(
            endpoint(raw, false).unwrap().as_str(),
            "https://host.example/v1/chat/completions"
        );
    }
    assert_eq!(
        endpoint("http://[::1]:8000/predict", true).unwrap().path(),
        "/predict"
    );
    assert_eq!(
        endpoint("https://host.example/v1/responses", false)
            .unwrap()
            .path(),
        "/v1/responses"
    );
    for bad in [
        "http://example.org/v1",
        "ftp://localhost/q",
        "https://u:key@example.org",
        "https://example.org/v1?api_key=secret",
        "file:///config",
    ] {
        assert!(endpoint(bad, false).is_err());
    }
}
#[test]
fn ai_response_is_checked_position_by_position() {
    use serde_json::json;
    let r = ranking_fixture().report;
    let choices = json!({"answers":[
       {"text":"学校1?","reason":"常见名词"},
       {"text":"学校1?"},
       {"text":"错校1?"},
       {"text":"学校1天"},
       {"text":"学校"},
       {"text":"雪消2?","reason":"do-not-print"}
    ]});
    let result =
        json!({"choices":[{"message":{"content":format!("模型结果\n```json\n{choices}\n```")}}]});
    let parsed = crate::ai::parse(&result, &r, "do-not-print").unwrap();
    assert_eq!(parsed.answers.len(), 2);
    assert_eq!(parsed.rejected, 4);
    assert_eq!(parsed.answers[0].text, "学校1?");
    assert!(parsed.answers[1].reason.is_empty());
    let res = json!({"output":[{"content":[{"type":"output_text","text":"[\"学校2?\"]"}]}]});
    assert_eq!(
        crate::ai::parse(&res, &r, "").unwrap().answers[0].text,
        "学校2?"
    );
    assert!(crate::ai::parse(&json!({"output_text":"[\"错校1?\"]"}), &r, "").is_err());
}
#[test]
fn api_round_trip_only_sends_text_and_rejects_redirects() {
    use crate::ai;
    use serde_json::{Value, json};
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    for (code, suffix) in [
        (200, "/v1"),
        (200, "/v1/responses"),
        (302, "/v1"),
        (401, "/v1"),
        (429, "/v1"),
    ] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}{}", server.local_addr().unwrap(), suffix);
        let config = ai::Config::new(&url, "only-a-test", "example-model", false).unwrap();
        let r = ranking_fixture().report;
        let check = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(6)))
                .unwrap();
            let mut data = Vec::new();
            let mut buf = [0u8; 4096];
            let (head, body) = loop {
                let n = stream.read(&mut buf).unwrap();
                assert!(n > 0);
                data.extend_from_slice(&buf[..n]);
                if let Some(j) = data.windows(4).position(|s| s == b"\r\n\r\n") {
                    let h = String::from_utf8_lossy(&data[..j]).to_ascii_lowercase();
                    let len = h
                        .lines()
                        .find_map(|s| s.strip_prefix("content-length: "))
                        .unwrap()
                        .parse::<usize>()
                        .unwrap();
                    if data.len() >= j + 4 + len {
                        break (h, data[j + 4..j + 4 + len].to_vec());
                    }
                }
            };
            let responses = suffix.ends_with("/responses");
            assert!(head.starts_with(if responses {
                "post /v1/responses "
            } else {
                "post /v1/chat/completions "
            }));
            assert!(head.contains("authorization: bearer only-a-test"));
            let payload: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(payload["model"], "example-model");
            let line = if responses {
                &payload["input"]
            } else {
                &payload["messages"][1]["content"]
            };
            let doc: Value = serde_json::from_str(line.as_str().unwrap()).unwrap();
            assert_eq!(doc["line_lengths"], json!([2, 2]));
            assert_eq!(doc["cells"][0]["candidates"][0], json!(["学", 0.052]));
            assert_eq!(doc["cells"][3]["candidates"], json!([]));
            assert_eq!(doc["context"], "校园");
            assert_eq!(doc.as_object().unwrap().len(), 4);
            for key in ["only-a-test", "image_url", "base64", "file_name"] {
                assert!(!payload.to_string().contains(key))
            }
            let body = if code != 200 {
                "only-a-test".into()
            } else if responses {
                json!({"output_text":"[\"学校1?\"]"}).to_string()
            } else {
                json!({"choices":[{"message":{"content":"{\"answers\":[{\"text\":\"学校1?\"}]}"}}]})
                    .to_string()
            };
            write!(stream,"HTTP/1.1 {code} Test\r\nContent-Type: application/json\r\nLocation: /secret\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        });
        let answer = ai::run(&config, &r, &[2, 2], "校园", &false.into());
        check.join().unwrap();
        if code == 200 {
            assert_eq!(answer.unwrap().answers[0].text, "学校1?")
        } else {
            let e = answer.err().unwrap();
            assert!(e.contains(&code.to_string()) && !e.contains("only-a-test"))
        }
        assert!(ai::run(&config, &r, &[2, 2], "", &true.into()).is_err());
    }
}
#[test]
#[cfg(windows)]
fn saved_key_is_encrypted_optional_and_bound_to_endpoint() {
    use crate::{ai::Config, preferences};
    let path = std::path::PathBuf::from(env!("OUT_DIR")).join("test-save-settings.json");
    let url = "https://example.org/v1";
    let cfg = Config::new(url, "unit-test-placeholder", "m", false).unwrap();
    preferences::save(&path, url, false, &cfg, false).unwrap();
    assert!(preferences::read(&path).unwrap().key.is_empty());
    preferences::save(&path, url, false, &cfg, true).unwrap();
    let bytes = std::fs::read_to_string(&path).unwrap();
    assert!(!bytes.contains("unit-test-placeholder"));
    assert_eq!(
        preferences::read(&path).unwrap().key,
        "unit-test-placeholder"
    );
    std::fs::write(&path, bytes.replace("example.org", "another.example")).unwrap();
    assert!(preferences::read(&path).is_err());
    preferences::clear(&path).unwrap();
}

// Optional diagnostics for locally supplied samples. Never embed user data.
#[cfg(windows)]
#[test]
#[ignore = "use MOSAIC_CASE and optional x,y,w,h regions to inspect one or more lines"]
fn strip_case() {
    let path = std::env::var_os("MOSAIC_CASE").unwrap();
    let doc = crate::app::read(crate::app::Source::Path(path.into())).unwrap();
    println!("geometry {:?}", doc.layout);
    let mut rows = doc.layout.rows.clone();
    if let Ok(strips) = std::env::var("MOSAIC_REGIONS") {
        rows.clear();
        for dims in strips.split(';') {
            let f: Vec<f32> = dims.split(',').map(|x| x.parse().unwrap()).collect();
            let n = (f[2] / f[3]).round() as usize;
            let pitch = f[2] / n as f32;
            rows.push(layout::Row {
                sizing: None,
                x: f[0] + (pitch - 1.) / 2.,
                y: f[1] + (f[3] - 1.) / 2.,
                count: n,
                pitch,
                side: f[3],
            })
        }
    }
    let fonts = crate::app::fonts()
        .into_iter()
        .enumerate()
        .collect::<Vec<_>>();
    for (id, r) in rows.into_iter().enumerate() {
        let grid = layout::grid(&doc.image, &[r], 0);
        println!("band {} {:?} {:?}", id + 1, r, grid);
        let o = Options {
            rows: vec![r],
            grid,
            size: r.pitch,
            ..Default::default()
        };
        let chars = solver::alphabet(&o).unwrap();
        let (fits, _) =
            crate::native::extra(&doc.image, &o, &fonts, &chars, &false.into(), &0.into());
        if fits.is_empty() {
            continue;
        }
        let ideas = crate::language::rank(&fits, "", &false.into()).unwrap();
        let fit = &fits[ideas[0].fit];
        println!(
            "chosen {} {:?} {} {:.4} raw {}",
            id + 1,
            fonts[fit.face].1.name,
            ideas[0].text,
            ideas[0].error,
            fit.report.text()
        );
        for (i, c) in fit.report.cells.iter().enumerate() {
            println!(
                "cell {} {} {}",
                i + 1,
                c.weak,
                c.top
                    .iter()
                    .map(|t| format!("{}:{:.3}", t.ch, t.error))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
    }
}
#[test]
fn resizing_preserves_bounds_and_reverses_limits() {
    let r = layout::Row {
        x: 29.5,
        y: 19.5,
        pitch: 36.,
        side: 40.,
        count: 8,
        sizing: None,
    };
    let mut q = r.with_count(12, 30., true);
    assert_eq!((q.pitch, q.font_size(30.)), (24., 20.));
    assert_eq!(q.x - q.pitch / 2., r.x - r.pitch / 2.);
    assert_eq!(
        q.cx(q.count - 1) + q.pitch / 2.,
        r.cx(r.count - 1) + r.pitch / 2.
    );
    assert!(q.count_set());
    for n in [17, 23, 11, 1, 64, 8] {
        q = q.with_count(n, 30., true);
        assert!((q.font_size(30.) - (240. / n as f32).clamp(5., 220.)).abs() < 0.001);
    }
    assert_eq!(q.font_size(30.), 30.);
    q.set_size(21.);
    q = q.with_count(12, 30., true);
    assert_eq!(q.font_size(30.), 14.);
    q = q.with_count(10, 30., false);
    assert_eq!(q.font_size(30.), 14.);
    assert_eq!(q.with_count(5, 30., true).font_size(30.), 28.);
}

#[test]
fn adjusted_font_size_is_local_to_the_edited_row() {
    let font = font_data();
    let im = demo::render(&font, &["春风又绿", "AbCd"], 5, 1, 2, Mode::Average, true).unwrap();
    let l = layout::detect(&im);
    let mut o = Options {
        rows: l.rows,
        grid: l.grid,
        size: 42.5,
        mode: Mode::Average,
        alphabet: "zh_en".into(),
        ..Default::default()
    };
    assert_eq!(o.rows.len(), 2);
    let initial = o.rows[1].with_count(2, o.size, false);
    o.rows[1] = initial.with_count(4, o.size, true);
    assert_eq!(o.rows[0].font_size(o.size), 42.5);
    assert_eq!(o.rows[1].font_size(o.size), 21.25);
    let diff = solve(&im, &o, &font, &false.into()).unwrap();
    o.rows[1].set_size(42.5);
    let actual = solve(&im, &o, &font, &false.into()).unwrap();
    assert_eq!(actual.text(), "春风又绿AbCd");
    assert_eq!(diff.cells[0].top[0].error, actual.cells[0].top[0].error);
    assert!(diff.cells[4].top[0].error > actual.cells[4].top[0].error);
    assert!(
        actual
            .cells
            .iter()
            .flat_map(|c| &c.top)
            .all(|v| v.ch.is_ascii_alphabetic() || ('\u{4e00}'..='\u{9fff}').contains(&v.ch))
    );
}

#[test]
fn han_english_excludes_numbers_and_all_separators() {
    let chars = solver::alphabet(&Options {
        alphabet: "zh_en".into(),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(chars.len(), 6763 + 52);
    assert_eq!(chars.iter().filter(|c| c.is_ascii_alphabetic()).count(), 52);
    assert!(
        chars
            .iter()
            .all(|c| c.is_ascii_alphabetic() || ('\u{4e00}'..='\u{9fff}').contains(c))
    );
    assert!(crate::english::enabled("zh_en"));
}
