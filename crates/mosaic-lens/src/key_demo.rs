//! Standalone known-answer exercises. The only image used here comes from
//! the local example renderer. Neither the open document nor API settings
//! are inputs to a practice session.
use crate::{
    app, demo, layout,
    solver::{self, Mode, Options, Report},
};
use gpui_kit::RenderImage;
use image::RgbImage;
use std::{
    hash::{BuildHasher, RandomState},
    sync::Arc,
};

pub const CHARSET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
pub const LENGTHS: [usize; 5] = [16, 24, 32, 48, 64];
pub const BLOCKS: [i32; 4] = [4, 6, 8, 12];

// Deliberately marked as example data. This is for display only.
fn sample(len: usize) -> String {
    let state = RandomState::new();
    let mut s = String::from("demo_");
    for i in s.len()..len {
        let index = state.hash_one(i) as usize;
        let ch = match i {
            5 => b'A' + (index % 26) as u8,
            6 => b'0' + (index % 10) as u8,
            10 => b'-',
            _ => CHARSET.as_bytes()[index % CHARSET.len()],
        };
        s.push(char::from(ch));
    }
    s
}

pub struct Practice {
    answer: String,
    pixels: RgbImage,
    pub preview: Arc<RenderImage>,
    pub block: i32,
    pub report: Option<Report>,
    pub reveal: bool,
    pub status: String,
}

impl Practice {
    pub fn new(len: usize, block: i32) -> Result<Self, String> {
        if !LENGTHS.contains(&len) {
            return Err("请选择练习长度".into());
        }
        Self::render(sample(len), block)
    }
    pub fn change_block(&self, block: i32) -> Result<Self, String> {
        Self::render(self.answer.clone(), block)
    }
    fn render(answer: String, block: i32) -> Result<Self, String> {
        if !BLOCKS.contains(&block) {
            return Err("请选择马赛克块宽".into());
        }
        let font = app::fonts().first().ok_or("缺少练习字体")?.load()?;
        let n = if answer.len() == 24 { 12 } else { 16 };
        let lines = answer
            .as_bytes()
            .chunks(n)
            .map(|s| std::str::from_utf8(s).expect("ASCII sample"))
            .collect::<Vec<_>>();
        let pixels = demo::render(&font, &lines, block, 1, 2, Mode::Average, true)?;
        let preview = app::preview(&pixels);
        Ok(Self {
            answer,
            pixels,
            preview,
            block,
            report: None,
            reveal: false,
            status: String::new(),
        })
    }
    pub fn expected(&self) -> &str {
        &self.answer
    }
    pub fn solve(&mut self) -> Result<(), String> {
        let font = app::fonts().first().ok_or("缺少练习字体")?.load()?;
        let layout = layout::detect(&self.pixels);
        let opts = Options {
            rows: layout.rows,
            grid: layout.grid,
            size: layout.size,
            alphabet: "custom".into(),
            custom: CHARSET.to_owned(),
            mode: Mode::Average,
            ..Default::default()
        };
        let report = solver::solve(&self.pixels, &opts, &font, &false.into())?;
        self.report = Some(report);
        self.reveal = true;
        self.status.clear();
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mock_charset_and_examples_are_distinct_and_marked() {
        let alphabet: std::collections::BTreeSet<_> = CHARSET.chars().collect();
        assert_eq!(alphabet.len(), 64);
        assert!(
            alphabet
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
        );
        for n in LENGTHS {
            let s = sample(n);
            assert_eq!(s.len(), n);
            assert!(s.starts_with("demo_") && s.contains('-'));
            assert!(s.chars().all(|c| alphabet.contains(&c)));
        }
        assert!(Practice::new(0, 6).is_err());
        assert!(Practice::new(32, 0).is_err());
    }
    #[test]
    fn all_exercise_lengths_render_the_requested_number_of_tiles() {
        for n in LENGTHS {
            let mut exercise = Practice::new(n, 6).unwrap();
            exercise.solve().unwrap();
            assert_eq!(exercise.report.as_ref().unwrap().cells.len(), n);
        }
    }
    #[test]
    fn mock_roundtrip_keeps_all_symbols_and_resets_on_regrid() {
        let mut p = Practice::render(CHARSET.to_owned(), 6).unwrap();
        p.solve().unwrap();
        let r = p.report.as_ref().unwrap();
        assert_eq!(r.cells.len(), 64);
        assert_eq!(r.tested, 64);
        assert!(
            r.cells
                .iter()
                .flat_map(|c| &c.top)
                .all(|v| CHARSET.contains(v.ch))
        );
        assert_eq!(r.text(), CHARSET);
        for b in BLOCKS {
            let mut q = p.change_block(b).unwrap();
            assert_eq!(p.expected(), q.expected());
            assert!(q.report.is_none() && !q.reveal);
            q.solve().unwrap();
            assert_eq!(q.report.as_ref().unwrap().cells.len(), 64);
        }
    }
}
