//! Inline mosaic workspace. The owning LovelyPic window supplies GPUI, the
//! title bar, the decoded document and the user configuration directory.
mod ai;
mod app;
mod assist;
mod demo;
mod english;
mod glyph;
mod key_demo;
mod language;
mod layout;
#[cfg(windows)]
mod native;
mod preferences;
mod search;
mod solver;
mod studio;
#[cfg(test)]
mod tests;
mod ui;
mod view;

pub use app::Source;
use gpui_kit::{App, Context, Window};
use std::{path::PathBuf, sync::atomic::Ordering};
pub use studio::Studio;

/// Validate before allocating an independent snapshot for the analysis.
pub fn snapshot(name: &str, width: u32, height: u32, rgba: &[u8]) -> Result<Source, String> {
    app::check(width, height)?;
    if rgba.len() != width as usize * height as usize * 4 {
        return Err("当前图片的像素数据不完整".into());
    }
    let image =
        image::RgbaImage::from_raw(width, height, rgba.to_vec()).ok_or("无法读取当前图片的像素")?;
    Ok(Source::Host(name.to_owned(), image))
}

impl Studio {
    pub fn attach(
        initial: Source,
        profile: Option<PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut panel = Self::new(profile, win, cx);
        panel.load(initial, win, cx);
        panel
    }

    pub fn resume(&self, window: &mut Window, cx: &mut App) {
        self.focus.focus(window, cx);
    }

    pub fn suspend(&mut self) {
        self.view.drag = None;
        self.eyedropper = None;
        if self.ai.network.is_some() || self.ai.pending {
            self.ai.cancel();
            self.announce("已取消 AI 请求");
        }
        if let Some(cancel) = self.solving.take() {
            cancel.store(true, Ordering::Relaxed);
            self.progress = None;
            self.announce("已停止匹配，可重新求解");
        }
    }

    pub fn release_images(&mut self, window: &mut Window) {
        self.suspend();
        if let Some(doc) = self.doc.take() {
            let _ = window.drop_image(doc.preview);
        }
        if let Some(practice) = self.key_demo.take() {
            let _ = window.drop_image(practice.preview);
        }
    }
}

#[cfg(test)]
mod integration {
    use super::*;

    #[test]
    fn snapshot_validates_before_copying_and_is_independent() {
        assert!(snapshot("bad", u32::MAX, u32::MAX, &[]).is_err());
        assert!(snapshot("large", 10_000, 1801, &[]).is_err());
        assert!(snapshot("short", 4, 4, &[0; 63]).is_err());
        assert!(snapshot("long", 4, 4, &[0; 65]).is_err());
        let mut pixels = vec![155; 64];
        let Source::Host(title, im) = snapshot("原图.png", 4, 4, &pixels).unwrap() else {
            panic!()
        };
        pixels.fill(0);
        assert_eq!(title, "原图.png");
        assert_eq!(im.as_raw(), &[155; 64]);
    }
}
