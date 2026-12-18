use super::*;
use crate::key_demo::{BLOCKS, LENGTHS, Practice};

impl Studio {
    fn replace_practice(&mut self, length: Option<usize>, block: Option<i32>, w: &mut Window) {
        let Some(p) = &mut self.key_demo else { return };
        let result = if let Some(b) = block {
            p.change_block(b)
        } else {
            Practice::new(length.unwrap_or(p.expected().len()), p.block)
        };
        match result {
            Ok(q) => {
                let old = std::mem::replace(p, q);
                let _ = w.drop_image(old.preview);
            }
            Err(e) => p.status = e,
        }
    }
    fn leave_practice(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(old) = self.key_demo.take() {
            let _ = w.drop_image(old.preview);
        }
        self.focus.focus(w, cx);
        cx.notify();
    }
    fn solve_practice(&mut self) {
        if let Some(p) = &mut self.key_demo
            && let Err(e) = p.solve()
        {
            p.status = e;
        }
    }
    pub(super) fn practice_view(
        &self,
        p: &Practice,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = Palette::new(cx);
        let len = p.expected().len();
        let mut lengths = h_flex().gap_1().w_full();
        for n in LENGTHS {
            lengths = lengths.child(
                action(("key-length", n), cx, move |s, w, _| {
                    s.replace_practice(Some(n), None, w)
                })
                .small()
                .px_1()
                .flex_1()
                .label(n.to_string())
                .selected(len == n),
            );
        }
        let mut widths = h_flex().gap_1().w_full();
        for b in BLOCKS {
            widths = widths.child(
                action(("key-block", b as usize), cx, move |s, w, _| {
                    s.replace_practice(None, Some(b), w)
                })
                .small()
                .px_1()
                .flex_1()
                .label(format!("{b} px"))
                .selected(p.block == b),
            );
        }
        let panel = v_flex()
            .w(px(308.))
            .flex_shrink_0()
            .h_full()
            .min_h_0()
            .rounded(px(12.))
            .border_1()
            .border_color(palette.color(HAIR))
            .bg(palette.color(WHITE))
            .overflow_hidden()
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .gap_4()
                    .p_4()
                    .id("key-options")
                    .overflow_y_scrollbar()
                    .child(
                        group()
                            .child(
                                h_flex()
                                    .w_full()
                                    .justify_between()
                                    .child(palette.heading("候选字符集"))
                                    .child(palette.badge("64 个字符", LIGHT, BLUE)),
                            )
                            .child(
                                v_flex()
                                    .gap_1()
                                    .rounded(px(8.))
                                    .p_3()
                                    .bg(palette.color(0xf3f6fa))
                                    .font_family("Consolas")
                                    .text_size(px(14.))
                                    .child("ABCDEFGHIJKLMNOPQRSTUVWXYZ")
                                    .child("abcdefghijklmnopqrstuvwxyz")
                                    .child("0123456789-_"),
                            ),
                    )
                    .child(group().child(palette.heading("模拟串长度")).child(lengths))
                    .child(
                        group()
                            .child(palette.heading("马赛克块宽"))
                            .child(widths)
                            .child(palette.note("调整块宽会保留同一串字符，便于对照。")),
                    )
                    .child(palette.rule())
                    .child(palette.note(
                        "只使用本机生成的练习图。不会读取原图、连接模型或使用你配置的 API Key。",
                    )),
            )
            .child(palette.rule())
            .child(
                h_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .child(
                        action("key-refresh", cx, |s, w, _| {
                            s.replace_practice(None, None, w)
                        })
                        .label("换一题")
                        .h(px(38.)),
                    )
                    .child(
                        action("key-solve", cx, |s, _, _| s.solve_practice())
                            .label("一键求解")
                            .primary()
                            .icon(I::Search)
                            .flex_1()
                            .h(px(38.))
                            .tooltip("Ctrl + Enter"),
                    ),
            );
        let mut cards = v_flex()
            .w_full()
            .min_w_0()
            .p_4()
            .gap_2()
            .rounded(px(12.))
            .bg(palette.color(WHITE))
            .border_1()
            .border_color(palette.color(HAIR))
            .flex_shrink_0();
        let mut top = h_flex().gap_2().child(palette.heading("对照结果"));
        let mut lines = group();
        if let Some(r) = &p.report {
            let text = r.text();
            let matched = text
                .chars()
                .zip(p.expected().chars())
                .filter(|(a, b)| a == b)
                .count();
            let ok = text == p.expected();
            top = top.child(palette.badge(
                format!("{matched} / {len} 一致"),
                if ok { 0xe2f5ee } else { 0xfff4e1 },
                if ok { 0x11644a } else { 0x9d590b },
            ));
            lines = lines.child(comparison(palette, "求解", &text, Some(p.expected())));
        } else {
            lines = lines.child(palette.note("点「一键求解」比对模拟图，橙色标出不一致的字符。"));
        }
        if p.reveal {
            lines = lines.child(comparison(palette, "原文", p.expected(), None));
        }
        top = top
            .child(div().flex_1())
            .child(
                action("key-reveal", cx, |s, _, _| {
                    if let Some(p) = &mut s.key_demo {
                        p.reveal = !p.reveal
                    }
                })
                .small()
                .ghost()
                .label(if p.reveal {
                    "隐藏原文"
                } else {
                    "查看原文"
                }),
            )
            .child(
                action("key-copy", cx, |s, _, _| {
                    if let Some(p) = &mut s.key_demo {
                        p.status = match app::copy(p.expected().to_owned()) {
                            Ok(()) => "已复制模拟串".into(),
                            Err(e) => e,
                        };
                    }
                })
                .small()
                .icon(I::Copy)
                .label("复制模拟串"),
            );
        cards = cards.child(top).child(lines);
        if !p.status.is_empty() {
            cards = cards.child(palette.note(p.status.clone()));
        }
        let preview = v_flex()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .w_full()
            .border_1()
            .border_color(palette.color(HAIR))
            .rounded(px(12.))
            .bg(palette.color(WHITE))
            .overflow_hidden()
            .child(
                h_flex()
                    .p_3()
                    .gap_2()
                    .child(palette.heading("模拟题图"))
                    .child(div().flex_1())
                    .child(palette.note(format!("{len} 字符  ·  {} px 块  ·  整块平均", p.block))),
            )
            .child(palette.rule())
            .child(
                div()
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .bg(palette.color(0xf6f8fc))
                    .child(img(p.preview.clone()).size_full()),
            );
        v_flex()
            .id("key-practice")
            .size_full()
            .bg(palette.color(0xf3f6fa))
            .font_family("Microsoft YaHei UI")
            .text_color(palette.color(INK))
            .text_size(px(14.))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if !e.is_held {
                    match e.keystroke.key.as_str() {
                        "escape" => s.leave_practice(w, cx),
                        "enter" if e.keystroke.modifiers.control => s.solve_practice(),
                        _ => return,
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .child(
                h_flex()
                    .w_full()
                    .px_5()
                    .h(px(62.))
                    .flex_shrink_0()
                    .gap_3()
                    .bg(palette.color(WHITE))
                    .border_b_1()
                    .border_color(palette.color(HAIR))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_size(px(19.))
                            .child("API Key 模拟练习"),
                    )
                    .child(palette.badge("仅本机", 0xe2f5ee, 0x11644a))
                    .child(div().flex_1())
                    .child(palette.note("Esc"))
                    .child(
                        action("key-close", cx, |s, w, cx| s.leave_practice(w, cx))
                            .label("返回原图"),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p_4()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap_3()
                            .child(preview)
                            .child(cards),
                    )
                    .child(panel),
            )
    }
}
fn comparison(palette: Palette, label: &'static str, text: &str, expected: Option<&str>) -> Div {
    let mut block = v_flex()
        .min_w_0()
        .gap_1()
        .font_family("Consolas")
        .text_size(px(15.));
    for (row, chunk) in text.as_bytes().chunks(32).enumerate() {
        let mut line = h_flex();
        for (i, &ch) in chunk.iter().enumerate() {
            let wrong = expected.is_some_and(|s| s.as_bytes().get(row * 32 + i) != Some(&ch));
            line = line.child(
                div()
                    .w(px(10.))
                    .when(wrong, |v| {
                        v.bg(palette.color(0xffe6bd))
                            .text_color(palette.color(0x8e4200))
                    })
                    .child(char::from(ch).to_string()),
            );
        }
        block = block.child(line);
    }
    h_flex()
        .gap_3()
        .items_start()
        .child(palette.note(label))
        .child(block)
}
