//! Repair jobs share the scanner's source tracking, cancellation and image lifetime.
use super::*;
use lovelypic_core::{
    barcode::{repair_qr_with_progress, QrFinderRepair},
    encode_rgba_to_png_bytes,
    qr::scan_qr,
};
use std::io::Write;

pub(super) struct RepairPreview {
    pub(super) repair: QrFinderRepair,
    png: Vec<u8>,
    payload: Option<QrHit>,
    marked: bool,
}

impl RepairPreview {
    fn verified(&self) -> bool {
        !self.repair.decoded.is_empty()
    }

    fn filename(&self) -> &'static str {
        if self.verified() {
            "qr-repaired.png"
        } else {
            "qr-unverified.png"
        }
    }
}

pub(super) fn run(
    image: &RgbaImageBuffer,
    lang: Lang,
    progress: impl FnMut(usize, usize) -> bool,
) -> Result<RepairPreview, String> {
    let repair = repair_qr_with_progress(image, progress)
        .map_err(|err| match err.as_str() {
            "Multiple QR codes" => tr(
                lang,
                "检测到多个二维码。请先裁切，只保留要修补的那一个。",
                "Multiple QR codes detected. Crop to one code first.",
            )
            .to_owned(),
            _ => err,
        })?
        .ok_or_else(|| {
            tr(
                lang,
                "找不到可靠的二维码网格。请裁切到单个二维码，尽量保留四周边缘，摆正后重试。",
                "No reliable QR grid found. Crop to one upright code and keep its edges.",
            )
        })?;

    // The correction engine returns data codewords including mode headers.
    // Use the scanner's payload bytes for the same copy/export behavior as a normal scan.
    let payload = if repair.decoded.is_empty() {
        None
    } else {
        scan_qr(&repair.image, QrMode::Quick, |_, _, _| true)
            .ok()
            .and_then(|hits| hits.into_iter().next())
    };
    let png = encode_rgba_to_png_bytes(&repair.image).map_err(|e| e.to_string())?;
    Ok(RepairPreview {
        repair,
        png,
        payload,
        marked: false,
    })
}

impl ExpertInspectorView {
    fn toggle_qr_changes(&mut self, cx: &mut Context<Self>) {
        let Some(result) = self.qr.repair.as_mut() else {
            return;
        };
        result.marked = !result.marked;
        let image = if result.marked {
            rgba_to_render_image(&result.repair.marked_preview())
        } else {
            rgba_to_render_image(&result.repair.image)
        };
        let old = self.qr.preview.replace(image);
        self.queue_repair_stale_image(old);
        cx.notify();
    }

    fn open_repaired_qr(&self, cx: &mut Context<Self>) {
        let Some(result) = &self.qr.repair else {
            return;
        };
        self.store.update(cx, |store, cx| {
            if let Err(err) = store.open_extracted_png(result.filename(), &result.png) {
                store.prefs.show_toast(ToastLevel::Error, err.to_string());
            }
            cx.notify();
        });
    }

    fn save_repaired_qr(&self, cx: &mut Context<Self>) {
        let Some(result) = &self.qr.repair else {
            return;
        };
        let name = result.filename();
        let png = result.png.clone();
        let store = self.store.clone();
        let lang = store.read(cx).prefs.lang;
        cx.spawn(async move |_, cx| {
            let Some(file) = rfd::AsyncFileDialog::new()
                .set_title(tr(lang, "另存二维码", "Save QR code as"))
                .add_filter("PNG", &["png"])
                .set_file_name(name)
                .save_file()
                .await
            else {
                return;
            };
            let path = file.path().to_path_buf();
            let saved = cx
                .background_executor()
                .spawn(async move {
                    std::fs::File::create_new(path).and_then(|mut f| f.write_all(&png))
                })
                .await;
            store.update(cx, |store, cx| {
                match saved {
                    Ok(()) => store.prefs.show_toast(
                        ToastLevel::Success,
                        tr(lang, "二维码已另存为 PNG", "QR code saved as PNG"),
                    ),
                    Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                        store.prefs.show_toast(
                            ToastLevel::Warning,
                            tr(
                                lang,
                                "文件已存在，请换一个文件名。",
                                "File already exists. Choose a new name.",
                            ),
                        )
                    }
                    Err(err) => store.prefs.show_toast(ToastLevel::Error, err.to_string()),
                };
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_repair(
        &self,
        result: &RepairPreview,
        lang: Lang,
        theme: &ThemeColors,
        cx: &mut Context<Self>,
    ) -> Div {
        let qr = &result.repair;
        let count = qr.changed_modules.len();
        let (status, color) = if !result.verified() {
            (
                tr(lang, "仅供预览 · 未能回读", "Preview only · Unverified"),
                theme.warning,
            )
        } else if count == 0 {
            (
                tr(lang, "已回读验证 · 无需补格", "Verified · No cells changed"),
                theme.success,
            )
        } else {
            (
                tr(lang, "修补成功 · 已回读验证", "Repaired and verified"),
                theme.success,
            )
        };
        let details = match lang {
            Lang::Zh => format!(
                "QR v{} · {} · 改动 {count} 格",
                qr.version,
                qr.mode.label_zh()
            ),
            Lang::En => format!(
                "QR v{} · {} · {count} changed",
                qr.version,
                qr.mode.label_en()
            ),
        };
        let mut card = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(7.))
            .p(px(9.))
            .rounded(px(9.))
            .bg(theme.subcard_bg)
            .child(
                div()
                    .font(ui_font_semibold())
                    .text_color(color)
                    .child(status),
            )
            .child(details)
            .child(
                div()
                    .flex()
                    .justify_center()
                    .child(render_checker_thumbnail(
                        "qr-repaired-thumb",
                        self.qr.preview.clone(),
                        172.,
                        172.,
                        theme,
                    )),
            );
        if count > 0 {
            card = card.child(
                compact_button(
                    "qr-mark",
                    if result.marked {
                        tr(lang, "查看黑白码", "Show clean code")
                    } else {
                        tr(lang, "标出改动", "Highlight changes")
                    },
                    ButtonVariant::Secondary,
                    false,
                    theme,
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_qr_changes(cx))),
            );
            if result.marked {
                card = card.child(tr(
                    lang,
                    "蓝色为补黑，橙色为补白。标记仅用于预览。",
                    "Blue marks added black cells, orange marks added white cells. Preview only.",
                ));
            }
        }
        if !result.verified() {
            card = card.child(div().text_color(theme.warning).child(tr(lang,
                "未能恢复内容。可尝试裁切或换用更清晰的原图。保存的候选图可能无法扫码。",
                "Could not recover the data. Try a tighter crop or a clearer source. This preview may be unreadable.",
            )));
        }
        card = card.child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(5.))
                .child(
                    compact_button(
                        "qr-save-png",
                        if result.verified() {
                            tr(lang, "另存 PNG", "Save PNG")
                        } else {
                            tr(lang, "另存候选图", "Save preview")
                        },
                        if result.verified() {
                            ButtonVariant::SoftAccent
                        } else {
                            ButtonVariant::Secondary
                        },
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.save_repaired_qr(cx))),
                )
                .child(
                    compact_button(
                        "qr-new-tab",
                        tr(lang, "在新标签打开", "Open in new tab"),
                        ButtonVariant::Secondary,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.open_repaired_qr(cx))),
                ),
        );

        if let Some(hit) = &result.payload {
            return self.qr_payload(card, hit, lang, theme, cx);
        }
        if let Some(hit) = qr.decoded.first() {
            card = card.child(
                div()
                    .overflow_hidden()
                    .font(mono_font())
                    .child(truncate_chars(&hit.text, 320).replace(['\r', '\n', '\t', '\0'], " ")),
            );
        }
        card
    }
}
