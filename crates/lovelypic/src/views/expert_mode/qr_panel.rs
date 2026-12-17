//! Local QR scans. Payloads stay inert until the user copies or exports them.
use super::*;
use gpui::Task;
use lovelypic_core::{
    apng, hex_encode,
    qr::{scan_qr_with_wechat, QrDecoder, QrHit, QrMode, WeChatDecoder, MAX_SIDE},
};

mod repair;
use repair::RepairPreview;

#[derive(Clone, Copy, PartialEq, Eq)]
enum QrTool {
    Scan(QrMode),
    Repair,
}

impl Default for QrTool {
    fn default() -> Self {
        Self::Scan(QrMode::Quick)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Source {
    tab: u64,
    content: u64,
    render: u64,
    frame: Option<usize>,
}

impl Source {
    fn of(tab: &DocumentTab) -> Self {
        let animated = tab.is_png()
            && tab.doc.chunks.iter().any(|c| {
                c.chunk_type == ChunkType::ACTL
                    && !tab.preview_options.disabled_chunk_ids.contains(&c.id)
            });
        Self {
            tab: tab.id,
            content: tab.content_revision,
            render: tab.render_revision,
            frame: animated.then_some(tab.apng_frame_index),
        }
    }
}

struct Entry {
    hit: QrHit,
    crop: RgbaImageBuffer,
}

enum Output {
    Scan(QrMode, Vec<Entry>, Option<String>),
    Repair(Box<RepairPreview>),
}

enum Update {
    Progress(usize, usize, String),
    Finished(Result<Output, String>),
}

#[derive(Default)]
pub(super) struct QrPanel {
    source: Option<Source>,
    mode: QrTool,
    repair: Option<Box<RepairPreview>>,
    task: Option<Task<()>>,
    progress: Option<(usize, usize, String)>,
    results: Vec<Entry>,
    selected: usize,
    preview: Option<Arc<RenderImage>>,
    message: Option<String>,
    warning: Option<String>,
    quick_missed: bool,
}

fn method_label(method: &str, lang: Lang) -> String {
    if lang == Lang::En {
        return method.to_owned();
    }
    if let Some(pass) = method.strip_prefix("WeChat / ") {
        return format!("微信 · {}", method_label(pass, lang));
    }
    let base = method.strip_suffix(" / Inverted").unwrap_or(method);
    let mut label = match base {
        "Original" => "原图",
        "Raw RGB" => "原始颜色",
        "Alpha" => "透明度",
        "Red" => "红通道",
        "Green" => "绿通道",
        "Blue" => "蓝通道",
        "Brighter" => "提亮",
        "Darker" => "压暗",
        "Local threshold" => "局部二值化",
        "Blur" => "模糊",
        "Reduced" => "缩小",
        "Enlarged" => "放大",
        "Repairing QR" => "修补并回读验证",
        _ => base,
    }
    .replace(" bit ", " 位 ")
    .replace("Art ", "艺术码 · 缩至 ")
    .replace(" / Brightened", " · 提亮")
    .replace(" / Contrast", " · 对比度");
    if base != method {
        label.push_str(" · 反色");
    }
    label
}

fn decoder_label(decoder: QrDecoder, lang: Lang) -> String {
    match decoder {
        QrDecoder::Quircs(v) => format!("QR v{v} · quircs"),
        QrDecoder::WeChat => tr(lang, "微信 · OpenCV", "WeChat · OpenCV").into(),
        QrDecoder::Both(v) => match lang {
            Lang::Zh => format!("QR v{v} · 双引擎一致"),
            Lang::En => format!("QR v{v} · Both agree"),
        },
    }
}

fn channel_mask(method: &str) -> Option<(usize, Option<u8>, bool)> {
    let base = method.strip_suffix(" / Inverted").unwrap_or(method);
    if let Some(index) = ["Red", "Green", "Blue", "Alpha"]
        .iter()
        .position(|&c| c == base)
    {
        return Some((index, None, base != method));
    }
    let (channel, bit) = base.split_once(" bit ")?;
    let index = ["R", "G", "B", "A"].iter().position(|&ch| ch == channel)?;
    let n = bit.parse::<u8>().ok().filter(|&b| b < 8)?;
    Some((index, Some(n), base != method))
}

fn bounds(corners: &[(u32, u32); 4]) -> (u32, u32, u32, u32) {
    let (x, y) = corners[0];
    corners
        .iter()
        .fold((x, y, x, y), |(left, top, right, bottom), &(x, y)| {
            (left.min(x), top.min(y), right.max(x), bottom.max(y))
        })
}

// Sample a bounded crop directly from the source, even if a QR spans an 8K frame.
// For a hidden QR, display the individual bits instead of the covering picture.
fn preview(image: &RgbaImageBuffer, hit: &QrHit) -> RgbaImageBuffer {
    let (left, top, right, bottom) = bounds(&hit.corners);
    let padding = (right - left).max(bottom - top) / 12;
    let x = left
        .saturating_sub(padding)
        .min(image.width.saturating_sub(1));
    let y = top
        .saturating_sub(padding)
        .min(image.height.saturating_sub(1));
    let w = right
        .saturating_add(padding + 1)
        .min(image.width)
        .saturating_sub(x)
        .max(1);
    let h = bottom
        .saturating_add(padding + 1)
        .min(image.height)
        .saturating_sub(y)
        .max(1);
    let scale = 144. / w.max(h) as f32;
    let mut sample = RgbaImageBuffer::new_transparent(
        (w as f32 * scale).round().max(1.) as u32,
        (h as f32 * scale).round().max(1.) as u32,
    );
    let mask = channel_mask(&hit.method);
    for j in 0..sample.height {
        for i in 0..sample.width {
            let sx = x + (i as u64 * w as u64 / sample.width as u64) as u32;
            let sy = y + (j as u64 * h as u64 / sample.height as u64) as u32;
            let mut color = image.get_pixel(sx, sy).unwrap_or_default();
            if let Some((channel, bit, inverted)) = mask {
                let value = bit.map_or(color[channel], |n| ((color[channel] >> n) & 1) * 255);
                let v = if inverted { 255 - value } else { value };
                color = [v, v, v, 255];
            } else if hit.method.starts_with("Raw RGB") {
                color[3] = 255;
            }
            sample.set_pixel(i, j, color);
        }
    }
    // Some transparent codes differ by just a few alpha levels. Stretch
    // the preview only, leaving the input and the recovered data unchanged.
    if matches!(mask, Some((_, None, _))) {
        let (min, max) = sample
            .pixels
            .chunks_exact(4)
            .fold((u8::MAX, 0u8), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        if (1..64).contains(&(max - min)) {
            for p in sample.pixels.chunks_exact_mut(4) {
                let v = (u16::from(p[0] - min) * 255 / u16::from(max - min)) as u8;
                p[..3].fill(v);
            }
        }
    }
    sample
}

impl ExpertInspectorView {
    pub(super) fn sync_qr_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.store.read(cx).active_tab().map(Source::of);
        if source != self.qr.source {
            if let Some(image) = self.qr.preview.take() {
                let _ = window.drop_image(image);
            }
            self.qr = QrPanel {
                source,
                mode: self.qr.mode,
                ..Default::default()
            };
        }
    }

    fn clear_qr(&mut self) {
        let old = self.qr.preview.take();
        self.queue_repair_stale_image(old);
        self.qr = QrPanel {
            source: self.qr.source,
            mode: self.qr.mode,
            ..Default::default()
        };
    }

    fn select_qr(&mut self, index: usize) {
        let Some(entry) = self.qr.results.get(index) else {
            return;
        };
        let old = self.qr.preview.replace(rgba_to_render_image(&entry.crop));
        self.qr.selected = index;
        self.queue_repair_stale_image(old);
    }

    fn scan_qr_action(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.qr.source else {
            return;
        };
        let store = self.store.read(cx);
        let lang = store.prefs.lang;
        let Some(tab) = store
            .active_tab()
            .filter(|t| Source::of(t) == source && !t.apng_playing)
        else {
            return;
        };
        let tool = self.qr.mode;
        // When the APNG is paused, its composited frame may differ from the fallback IDAT.
        let animation = source
            .frame
            .map(|index| (tab.doc.clone(), tab.preview_options.clone(), index));
        let pixels = if animation.is_none() {
            let Some(decoded) = tab.mod_decode.as_ref() else {
                return;
            };
            Some(decoded.image.clone())
        } else {
            None
        };
        self.clear_qr();
        let (tx, rx) = async_channel::unbounded();
        cx.background_executor()
            .spawn(async move {
                let scan = || -> Result<_, String> {
                    let pixels = if let Some((doc, opts, index)) = animation {
                        apng::decode_apng_frames_with_options(&doc, &opts)
                            .map_err(|e| e.to_string())?
                            .into_iter()
                            .nth(index)
                            .ok_or_else(|| {
                                tr(
                                    lang,
                                    "所选动画帧不可用",
                                    "Selected animation frame unavailable",
                                )
                                .to_string()
                            })?
                            .image
                    } else {
                        pixels.ok_or_else(|| {
                            tr(lang, "图像不可用", "Image unavailable").to_string()
                        })?
                    };
                    let QrTool::Scan(mode) = tool else {
                        let result = repair::run(&pixels, lang, |done, total| {
                            tx.try_send(Update::Progress(done, total, "Repairing QR".into()))
                                .is_ok()
                        })?;
                        return Ok(Output::Repair(Box::new(result)));
                    };
                    #[cfg(wechat_qr)]
                    let cancelled = || tx.is_closed();
                    #[cfg(wechat_qr)]
                    let mut engine = crate::wechat_qr::Engine::new(&cancelled);
                    #[cfg(wechat_qr)]
                    let wechat: Option<&mut dyn WeChatDecoder> = Some(&mut engine);
                    #[cfg(not(wechat_qr))]
                    let wechat: Option<&mut dyn WeChatDecoder> = None;
                    let report =
                        scan_qr_with_wechat(&pixels, mode, wechat, |done, total, label| {
                            tx.try_send(Update::Progress(done, total, label.to_owned()))
                                .is_ok()
                        })?;
                    let entries = report
                        .hits
                        .into_iter()
                        .take_while(|_| !tx.is_closed())
                        .map(|hit| {
                            let crop = preview(&pixels, &hit);
                            Entry { hit, crop }
                        })
                        .collect();
                    Ok(Output::Scan(mode, entries, report.wechat_error))
                };
                let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(scan))
                    .unwrap_or_else(|_| {
                        Err(tr(
                            lang,
                            "二维码处理失败，请裁切后重试。",
                            "QR processing failed. Try cropping the image.",
                        )
                        .into())
                    });
                let _ = tx.try_send(Update::Finished(out));
            })
            .detach();
        self.qr.task = Some(cx.spawn(async move |this, cx| {
            while let Ok(msg) = rx.recv().await {
                let result = this.update(cx, |view, cx| {
                    if view.qr.source != Some(source) || view.qr.mode != tool {
                        return false;
                    }
                    if view.store.read(cx).active_tab().map(Source::of) != Some(source) {
                        view.clear_qr();
                        cx.notify();
                        return false;
                    }
                    let keep_running = match msg {
                        Update::Progress(done, total, method) => {
                            view.qr.progress = Some((done, total, method));
                            true
                        }
                        Update::Finished(out) => {
                            view.qr.task = None;
                            view.qr.progress = None;
                            match out {
                                Ok(Output::Repair(result)) => {
                                    view.qr.preview = Some(rgba_to_render_image(&result.repair.image));
                                    view.qr.repair = Some(result);
                                }
                                Ok(Output::Scan(mode, entries, warning)) => {
                                    view.qr.warning = warning;
                                    if entries.is_empty() {
                                        view.qr.quick_missed = mode == QrMode::Quick;
                                        view.qr.message = Some(
                                            match mode {
                                                QrMode::Quick => tr(
                                                    lang,
                                                    "快速解析未读出二维码。增强扫码会尝试更多处理方法。",
                                                    "Quick scan found no code. Try more preprocessing passes.",
                                                ),
                                                QrMode::Enhanced => tr(
                                                    lang,
                                                    "未能解析。请裁切二维码区域后重试。码面有破损时，可试试「修补」。",
                                                    "No code decoded. Crop to one code or try Repair for damaged codes.",
                                                ),
                                                QrMode::BitPlanes => tr(
                                                    lang,
                                                    "本次检查的位平面中未解析出二维码。",
                                                    "No QR decoded from the tested bit planes.",
                                                ),
                                            }
                                            .into(),
                                        );
                                    } else {
                                        view.qr.results = entries;
                                        view.select_qr(0);
                                    }
                                }
                                Err(e) => view.qr.message = Some(truncate_chars(&e, 160)),
                            }
                            false
                        }
                    };
                    cx.notify();
                    keep_running
                });
                if !matches!(result, Ok(true)) {
                    break;
                }
            }
        }));
        cx.notify();
    }

    pub(super) fn render_qr_panel(
        &self,
        lang: Lang,
        theme: &ThemeColors,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.qr;
        let mode = state.mode;
        let tab = self.store.read(cx).active_tab();
        let frame = state.source.and_then(|s| s.frame);
        let running = state.task.is_some();
        let count = state.results.len();
        let badge = if count > 0 {
            match lang {
                Lang::Zh => format!("已识别 {count} 个"),
                Lang::En => format!("{count} decoded"),
            }
        } else if let Some(n) = frame {
            format!("APNG · #{}", n + 1)
        } else {
            tr(lang, "离线", "Offline").to_owned()
        };
        let mut section = drawer_section(theme)
            .text_size(px(11.))
            .line_height(px(16.))
            .text_color(theme.text_secondary)
            .child(drawer_section_header(
                tr(lang, "二维码解析", "QR scanner"),
                Some(badge.into()),
                theme,
            ));
        let mut modes = segmented_pill_container(theme);
        for (id, m, title) in [
            (
                "qr-quick",
                QrTool::Scan(QrMode::Quick),
                tr(lang, "快速", "Quick"),
            ),
            (
                "qr-enhanced",
                QrTool::Scan(QrMode::Enhanced),
                tr(lang, "增强扫码", "Enhanced"),
            ),
            (
                "qr-planes",
                QrTool::Scan(QrMode::BitPlanes),
                tr(lang, "位平面", "Bit planes"),
            ),
            ("qr-repair", QrTool::Repair, tr(lang, "修补", "Repair")),
        ] {
            let item = segmented_pill_item(id, title, mode == m, theme)
                .flex_1()
                .px(px(2.));
            modes = modes.child(if running || m == mode {
                item
            } else {
                item.on_click(cx.listener(move |this, _, _, cx| {
                    this.clear_qr();
                    this.qr.mode = m;
                    cx.notify();
                }))
            });
        }
        section = section.child(modes);
        if running {
            let mut row = div().flex().items_center().gap(px(8.)).w_full();
            let (mut progress, mut label) = (0., tr(lang, "准备图像…", "Preparing…").to_owned());
            if let Some((done, total, method)) = &state.progress {
                progress = *done as f32 / (*total).max(1) as f32;
                label = format!("{done}/{total}  {}", method_label(method, lang));
            }
            row = row
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(
                    compact_button_with_icon(
                        "qr-stop",
                        IconName::X,
                        tr(lang, "停止", "Stop"),
                        ButtonVariant::Secondary,
                        false,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.clear_qr();
                        cx.notify();
                    })),
                );
            return section.child(row).child(
                div()
                    .w_full()
                    .rounded(px(3.))
                    .h(px(5.))
                    .bg(theme.track_bg)
                    .child(
                        div()
                            .rounded(px(3.))
                            .h_full()
                            .bg(theme.accent)
                            .w(relative(progress.clamp(0., 1.))),
                    ),
            );
        }
        if tab.is_some_and(|t| t.apng_playing) {
            return section.child(tr(
                lang,
                "先暂停动画，再解析当前帧。",
                "Pause playback to scan this frame.",
            ));
        }
        if frame.is_none() && tab.is_none_or(|t| t.mod_decode.is_none()) {
            return section.child(tr(
                lang,
                "需要能正常解码的图片。",
                "A decoded image is required.",
            ));
        }
        let hint = match mode {
            QrTool::Scan(QrMode::Quick) => tr(
                lang,
                "解析可见二维码，可识别多码。不会自动打开链接。",
                "Scan visible codes. Links stay unopened.",
            ),
            QrTool::Scan(QrMode::Enhanced) if cfg!(wechat_qr) => tr(
                lang,
                "微信检测与超分辨率模型配合 quircs 离线解析。未识别时自动组合缩放、调亮和模糊，尝试还原艺术码。",
                "WeChat detection and super-resolution plus quircs. If no code is found, try scaled, brightened and blurred views for artistic codes offline.",
            ),
            QrTool::Scan(QrMode::Enhanced) => tr(
                lang,
                "尝试反色、调整亮度与缩放，适合低对比度和艺术二维码。",
                "Try inversion, brightness and scaling for faint or artistic codes.",
            ),
            QrTool::Scan(QrMode::BitPlanes) => tr(
                lang,
                "检查透明度和 RGBA 各通道的低 4 位，寻找隐藏的二维码。",
                "Check transparency and the lowest four bits of each RGBA channel.",
            ),
            QrTool::Repair => tr(
                lang,
                "选一张只含一个二维码的图片。可补全角上的定位方块，用纠错信息恢复部分污损。原图保持不变。",
                "Use one QR code per image. Restore corner squares and correct limited damage. The source stays unchanged.",
            ),
        };
        section = section.child(hint);
        if tab
            .and_then(|t| t.mod_decode.as_ref())
            .is_some_and(|d| d.image.width.max(d.image.height) > MAX_SIDE)
        {
            section = section.child(tr(
                lang,
                "长边会缩小至 2048 像素。小码未识别时可裁切原图后重试。",
                "The long edge is reduced to 2048 px. For tiny codes, crop the original and retry.",
            ));
        }
        section = section.child(
            rounded_button_with_icon(
                "qr-scan",
                IconName::Scan,
                if mode == QrTool::Repair {
                    if state.repair.is_some() {
                        tr(lang, "重新修补", "Repair again")
                    } else {
                        tr(lang, "修补二维码", "Repair QR code")
                    }
                } else if state.quick_missed {
                    tr(lang, "改用增强扫码", "Try enhanced scan")
                } else if count > 0 {
                    tr(lang, "重新解析", "Scan again")
                } else {
                    tr(lang, "解析二维码", "Scan QR codes")
                },
                if count > 0 || state.repair.is_some() {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::SoftAccent
                },
                false,
                theme,
            )
            .w_full()
            .h(px(32.))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.qr.quick_missed {
                    this.qr.mode = QrTool::Scan(QrMode::Enhanced);
                }
                this.scan_qr_action(cx)
            })),
        );
        if let Some(error) = &state.warning {
            let reason = truncate_chars(error, 96);
            let text = match lang {
                Lang::Zh => format!("微信引擎中断，已用 quircs 继续解析。{reason}"),
                Lang::En => format!("WeChat stopped. Continued with quircs. {reason}"),
            };
            section = section.child(div().text_color(theme.warning).child(text));
        }
        if let Some(message) = &state.message {
            return section.child(div().text_color(theme.warning).child(message.clone()));
        }
        if let Some(repair) = &state.repair {
            return section.child(self.render_repair(repair, lang, theme, cx));
        }
        let Some(entry) = state.results.get(state.selected) else {
            return section;
        };
        let hit = &entry.hit;
        let n = state.selected + 1;
        if count > 1 {
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        compact_button_with_icon(
                            "qr-prev",
                            IconName::ChevronLeft,
                            tr(lang, "上一项", "Prev"),
                            ButtonVariant::Secondary,
                            false,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_qr((n + count - 2) % count);
                            cx.notify();
                        })),
                    )
                    .child(format!("{n} / {count}"))
                    .child(
                        compact_button_with_icon(
                            "qr-next",
                            IconName::ChevronRight,
                            tr(lang, "下一项", "Next"),
                            ButtonVariant::Secondary,
                            false,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select_qr(n % count);
                            cx.notify();
                        })),
                    ),
            );
        }
        let (x, y, x1, y1) = bounds(&hit.corners);
        let method = method_label(&hit.method, lang);
        let pos = match lang {
            Lang::Zh => format!("原图范围 ({x}, {y}) – ({x1}, {y1})"),
            Lang::En => format!("Bounds ({x}, {y}) – ({x1}, {y1})"),
        };
        let mut details = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(3.))
            .child(
                div()
                    .font(ui_font_semibold())
                    .text_color(theme.text_primary)
                    .child(decoder_label(hit.decoder, lang)),
            )
            .child(
                div()
                    .text_color(theme.accent)
                    .child(format!("{method} · {}", format_bytes(hit.bytes.len()))),
            )
            .child(pos);
        if matches!(channel_mask(&hit.method), Some((_, None, _))) {
            details = details.child(tr(
                lang,
                "通道预览 · 自动对比度",
                "Channel preview · Auto contrast",
            ));
        }
        if let Some(frame) = frame {
            details = details.child(format!("APNG · #{}", frame + 1));
        }
        let card = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(9.))
            .rounded(px(9.))
            .bg(theme.subcard_bg)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(render_checker_thumbnail(
                        "qr-thumb",
                        state.preview.clone(),
                        76.,
                        76.,
                        theme,
                    ))
                    .child(details),
            );
        section.child(self.qr_payload(card, hit, lang, theme, cx))
    }

    fn qr_payload(
        &self,
        mut card: Div,
        hit: &QrHit,
        lang: Lang,
        theme: &ThemeColors,
        cx: &mut Context<Self>,
    ) -> Div {
        let n = self.qr.selected + 1;
        let text = hit
            .text
            .as_ref()
            .filter(|v| !v.is_empty() && !v.contains('\0'));
        let preview = if let Some(t) = text {
            t.clone()
        } else if hit.bytes.is_empty() {
            tr(lang, "空内容", "Empty payload").into()
        } else {
            format!("HEX  {}", hex_encode(&hit.bytes))
        };
        card = card.child(
            div()
                .w_full()
                .min_w_0()
                .overflow_hidden()
                .px(px(8.))
                .py(px(6.))
                .bg(theme.input_bg)
                .rounded(px(6.))
                .text_color(theme.text_primary)
                .font(mono_font())
                .id("qr-payload")
                .max_h(px(168.))
                .overflow_y_scroll()
                .child(crate::components::evidence_text(
                    ("qr-data", n),
                    preview,
                    theme,
                )),
        );
        if hit.bytes.is_empty() {
            return card;
        }
        let mut controls = div().flex().flex_wrap().items_center().gap(px(5.));
        if let Some(text) = text {
            let text = text.clone();
            controls = controls.child(
                compact_button(
                    "qr-copy",
                    tr(lang, "复制文本", "Copy text"),
                    ButtonVariant::SoftAccent,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.copy_text_with_toast(
                        text.clone(),
                        "已复制二维码文本",
                        "QR text copied",
                        cx,
                    )
                })),
            );
        }
        let hex = hex_encode(&hit.bytes);
        let ext = if text.is_some_and(|t| t.as_bytes() == hit.bytes) {
            "txt"
        } else {
            "bin"
        };
        let bytes = hit.bytes.clone();
        controls = controls
            .child(
                compact_button(
                    "qr-hex",
                    tr(lang, "复制 HEX", "Copy HEX"),
                    ButtonVariant::Secondary,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.copy_text_with_toast(hex.clone(), "已复制十六进制内容", "Hex copied", cx)
                })),
            )
            .child(
                compact_button(
                    "qr-save",
                    tr(lang, "导出原始数据", "Save bytes"),
                    ButtonVariant::Secondary,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.export_bytes_dialog(
                        bytes.clone(),
                        tr(lang, "导出二维码原始数据", "Export raw QR data"),
                        format!("qr-{n}.{ext}"),
                        "二维码原始数据",
                        "QR bytes",
                        cx,
                    )
                })),
            );
        #[cfg(feature = "workstation")]
        if crate::workstation::is_connected(cx) {
            let push_text = text.cloned();
            let push_hex = hex_encode(&hit.bytes);
            let push_method = hit.method.clone();
            let push_decoder = decoder_label(hit.decoder, lang);
            controls = controls.child(
                compact_button_with_icon(
                    ("qr-push-ws", n),
                    IconName::ExternalLink,
                    tr(lang, "推送到工作台", "Push to Workstation"),
                    ButtonVariant::SoftAccent,
                    false,
                    theme,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.request_pending_action(
                        PendingAppAction::PushQrToWorkstation {
                            text: push_text.clone(),
                            hex: push_hex.clone(),
                            method: push_method.clone(),
                            decoder: push_decoder.clone(),
                        },
                        cx,
                    );
                })),
            );
        }
        card.child(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn qr_bounds_allow_rotated_symbols() {
        assert_eq!(
            method_label("WeChat / Art 20% / Brightened / Inverted", Lang::Zh),
            "微信 · 艺术码 · 缩至 20% · 提亮 · 反色"
        );
        assert_eq!(
            method_label("WeChat / Original / Inverted", Lang::Zh),
            "微信 · 原图 · 反色"
        );
        assert_eq!(decoder_label(QrDecoder::WeChat, Lang::Zh), "微信 · OpenCV");
        assert_eq!(
            decoder_label(QrDecoder::Both(1), Lang::Zh),
            "QR v1 · 双引擎一致"
        );
        assert_eq!(
            bounds(&[(16, 8), (24, 16), (16, 24), (8, 16)]),
            (8, 8, 24, 24)
        );
        assert_eq!(
            method_label("R bit 0 / Inverted", Lang::Zh),
            "R 位 0 · 反色"
        );
        assert_eq!(channel_mask("A bit 3 / Inverted"), Some((3, Some(3), true)));
        assert_eq!(channel_mask("Alpha"), Some((3, None, false)));
        assert_eq!(channel_mask("B bit 8"), None);
    }

    #[test]
    fn qr_crop_uses_selected_plane_and_clips_at_edges() {
        let src = RgbaImageBuffer::from_raw(2, 1, vec![254, 0, 0, 0, 255, 0, 0, 175]).unwrap();
        let mut hit = QrHit {
            bytes: Vec::new(),
            text: None,
            corners: [(0, 0), (2, 0), (2, 1), (0, 1)],
            method: "R bit 0 / Inverted".into(),
            decoder: QrDecoder::Quircs(1),
        };
        let crop = preview(&src, &hit);
        assert_eq!((crop.width, crop.height), (144, 72));
        assert_eq!(crop.get_pixel(0, 0), Some([255; 4]));
        assert_eq!(crop.get_pixel(143, 71), Some([0, 0, 0, 255]));
        hit.method = "Alpha".into();
        let crop = preview(&src, &hit);
        assert_eq!(crop.get_pixel(0, 0), Some([0, 0, 0, 255]));
        assert_eq!(crop.get_pixel(143, 71), Some([175, 175, 175, 255]));
        let faint = RgbaImageBuffer::from_raw(2, 1, vec![0, 0, 0, 2, 0, 0, 0, 4]).unwrap();
        let crop = preview(&faint, &hit);
        assert_eq!(crop.get_pixel(0, 0), Some([0, 0, 0, 255]));
        assert_eq!(crop.get_pixel(143, 71), Some([255; 4]));
        assert_eq!(faint.pixels[7], 4);
    }
}
