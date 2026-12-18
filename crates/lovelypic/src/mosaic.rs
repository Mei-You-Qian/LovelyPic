//! A single in-process analysis surface. The editor stays alive behind it.
use std::path::{Path, PathBuf};

use gpui::prelude::*;
use gpui::{Context, Entity, KeyDownEvent, Subscription, Window};
use lovelypic_mosaic::{Source, Studio};

use crate::app::LovelyPicApp;
use crate::components::ToastLevel;
use crate::data_paths;
use crate::i18n::tr;
use crate::state::DocumentTab;

type DocumentKey = Option<(u64, u64)>;

fn document_key(tab: Option<&DocumentTab>) -> DocumentKey {
    tab.map(|tab| (tab.id, tab.render_revision))
}

fn snapshot(tab: Option<&DocumentTab>) -> Result<Source, &'static str> {
    let Some(tab) = tab else {
        return Ok(Source::Example);
    };
    let decoded = tab
        .mod_decode
        .as_ref()
        .or(tab.orig_decode.as_ref())
        .ok_or("当前图片尚未解码，无法解析马赛克。")?;
    let pixels = &decoded.image;
    lovelypic_mosaic::snapshot(&tab.title, pixels.width, pixels.height, &pixels.pixels)
        .map_err(|_| "请使用像素完整、边长 4 至 10000 像素且总计不超过 1800 万像素的图片。")
}

fn profile() -> Option<PathBuf> {
    data_paths::active_data_dir_override()
        .map(Path::to_path_buf)
        .or_else(|| {
            std::env::var_os(data_paths::ENV_DATA_DIR)
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
        })
        .map(|dir| dir.join("MosaicLens"))
}

pub(crate) struct MosaicWorkspace {
    pub(crate) panel: Entity<Studio>,
    key: DocumentKey,
    pub(crate) visible: bool,
    _toolbar: Subscription,
}

impl LovelyPicApp {
    pub(crate) fn open_mosaic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prefs = &self.store.read(cx).prefs;
        if prefs.settings_open
            || prefs.chunk_editor_modal.is_some()
            || prefs.scanline_modal_open
            || prefs.similarity_modal_open
            || self.store.read(cx).show_authenticity_modal
        {
            return;
        }
        self.store
            .update(cx, |store, _| store.ensure_active_base_textures());
        self.discard_stale_mosaic(window, cx);
        if let Some(current) = self.mosaic.as_mut() {
            current.visible = true;
            current
                .panel
                .update(cx, |studio, cx| studio.resume(window, cx));
        } else {
            let tab = self.store.read(cx).active_tab();
            let key = document_key(tab);
            let source = match snapshot(tab) {
                Ok(source) => source,
                Err(detail) => {
                    self.store.update(cx, |store, cx| {
                        let message = tr(
                            store.prefs.lang,
                            detail,
                            "Use a decoded image of 4–10000 px per side, up to 18 megapixels.",
                        );
                        store.prefs.show_toast(ToastLevel::Error, message);
                        cx.notify();
                    });
                    return;
                }
            };
            let panel = cx.new(|cx| Studio::attach(source, profile(), window, cx));
            let toolbar = cx.observe(&panel, |this, _, cx| {
                if this.mosaic.as_ref().is_some_and(|m| m.visible) {
                    cx.notify();
                }
            });
            self.mosaic = Some(MosaicWorkspace {
                panel,
                key,
                visible: true,
                _toolbar: toolbar,
            });
        }
        self.is_dragging_external = false;
        cx.notify();
    }

    pub(crate) fn leave_mosaic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(current) = self.mosaic.as_mut() {
            current.visible = false;
            current.panel.update(cx, |studio, _| studio.suspend());
        }
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    // Keep one result while returning to the same document. Never reuse it
    // on a different tab or after an edit, including an undo/redo.
    pub(crate) fn discard_stale_mosaic(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .mosaic
            .as_ref()
            .is_some_and(|m| m.key != document_key(self.store.read(cx).active_tab()))
        {
            if let Some(old) = self.mosaic.take() {
                old.panel
                    .update(cx, |studio, _| studio.release_images(window));
                if old.visible {
                    window.focus(&self.focus_handle, cx);
                }
            }
        }
    }

    pub(crate) fn mosaic_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if !event.is_held
            && (key == "escape" || (key == "m" && mods.secondary(cx) && mods.shift && !mods.alt))
        {
            self.leave_mosaic(window, cx);
            cx.stop_propagation();
        }
    }
}
