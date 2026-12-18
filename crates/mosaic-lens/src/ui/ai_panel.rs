use super::*;

impl Studio {
    pub(super) fn ai_panel(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let pending = self.ai.pending || self.ai.network.is_some();
        let show = !self.ai.form && self.ai.results.is_some();
        let mut content = v_flex().gap(px(12.)).w_full().p(px(16.)).flex_1().min_h_0();
        let mut title = h_flex().w_full().justify_between().child(
            h_flex()
                .gap_2()
                .child(palette.heading("AI 辅助"))
                .child(palette.badge(if show { "整句候选" } else { "可选" }, LIGHT, BLUE)),
        );
        if !pending {
            title = title.child(
                action("back-local", cx, |s, w, cx| {
                    s.ai.open = false;
                    s.focus.focus(w, cx)
                })
                .small()
                .ghost()
                .label("返回本地")
                .icon(I::ChevronRight),
            );
        }
        content = content.child(title);
        let action_label;
        if pending {
            let stage = if self.ai.pending {
                "正在本地比对字形"
            } else {
                "正在等待模型回复"
            };
            let loading = self
                .progress
                .as_ref()
                .map_or(0, |v| v.load(std::sync::atomic::Ordering::Relaxed));
            content = content
                .child(
                    group()
                        .p_3()
                        .bg(palette.color(LIGHT))
                        .rounded(px(8.))
                        .child(palette.heading(stage))
                        .child(palette.note(if self.ai.pending {
                            format!("本地进度 {loading}% · 完成后发送候选")
                        } else {
                            "可以取消等待。已发出的请求可能仍会计费。".to_owned()
                        })),
                )
                .child(palette.note(self.ai.target(cx)));
            action_label = "取消 AI 辅助";
        } else if let Some(set) = self.ai.results.as_ref().filter(|_| show) {
            let text = self.selected.iter().collect::<String>();
            content = content.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(palette.color(MUTED))
                            .text_size(px(12.))
                            .child(set.model.clone()),
                    )
                    .child(
                        action("ai-settings", cx, |s, _, _| s.ai.form = true)
                            .ghost()
                            .small()
                            .icon(I::Settings)
                            .label("设置与线索"),
                    ),
            );
            let mut list = v_flex().gap(px(9.)).w_full().flex_shrink_0();
            for (i, a) in set.batch.answers.iter().enumerate() {
                let active = a.text == text;
                let line = v_flex()
                    .id(("ai-answer", i))
                    .w_full()
                    .gap_1()
                    .rounded(px(8.))
                    .px_2()
                    .py_2()
                    .bg(palette.color(if active { LIGHT } else { WHITE }))
                    .border_1()
                    .border_color(palette.color(if active { BLUE } else { HAIR }))
                    .cursor_pointer()
                    .hover(move |d| d.border_color(palette.color(BLUE)))
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .child(palette.badge(
                                format!("{}", i + 1),
                                if active { BLUE } else { 0xf1f4f9 },
                                if active { WHITE } else { MUTED },
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(palette.color(if active { BLUE } else { INK }))
                                    .child(
                                        self.formatted(&a.text)
                                            .lines()
                                            .map(wrap_answer)
                                            .collect::<Vec<_>>()
                                            .join("\n"),
                                    ),
                            ),
                    )
                    .when(!a.reason.is_empty(), |d| {
                        d.child(palette.note(a.reason.clone()))
                    })
                    .child(palette.note(format!("字形误差 {:.4}", a.rms)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.choose_ai(i);
                        cx.notify()
                    }));
                list = list.child(line);
            }
            content = content
                .child(list)
                .child(palette.note(format!(
                    "已校验 {} 组，过滤 {} 项无效或重复输出。模型判断仍需复核。",
                    set.batch.answers.len(),
                    set.batch.rejected
                )))
                .child(
                    action("ai-to-raw", cx, |s, _, _| s.raw())
                        .small()
                        .label("对照逐字首选"),
                );
            action_label = "再次发送候选";
        } else {
            let mut form = v_flex().gap(px(11.)).w_full().flex_shrink_0();
            form =
                form.child(palette.note(
                    "兼容 OpenAI 的 Chat Completions 接口，也可填写完整的 /responses 地址。",
                ))
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            h_flex()
                                .justify_between()
                                .w_full()
                                .child(palette.note("API 地址"))
                                .child(
                                    action("ai-address-kind", cx, |s, w, cx| {
                                        let before = s.ai.target(cx);
                                        s.ai.exact = !s.ai.exact;
                                        if before != s.ai.target(cx) {
                                            s.ai.clear_key(w, cx)
                                        }
                                    })
                                    .xsmall()
                                    .ghost()
                                    .label(if self.ai.exact {
                                        "完整地址 ✓"
                                    } else {
                                        "自动补路径 ✓"
                                    }),
                                ),
                        )
                        .child(Input::new(&self.ai.address).small()),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(palette.note("API Key"))
                        .child(Input::new(&self.ai.key).small().mask_toggle()),
                )
                .child(
                    v_flex()
                        .gap_1()
                        .child(palette.note("模型"))
                        .child(Input::new(&self.ai.model).small().cleanable(true)),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .w_full()
                        .child(
                            action("remember-ai", cx, |s, _, _| s.ai.remember = !s.ai.remember)
                                .small()
                                .ghost()
                                .label(if self.ai.remember {
                                    "✓  加密记住 Key"
                                } else {
                                    "□  加密记住 Key"
                                })
                                .selected(self.ai.remember)
                                .tooltip("点击保存后，使用当前 Windows 账户加密存储"),
                        )
                        .child(div().flex_1())
                        .child(
                            action("erase-ai", cx, |s, w, cx| s.forget_ai(w, cx))
                                .small()
                                .ghost()
                                .label("清除"),
                        )
                        .child(
                            action("save-ai", cx, |s, _, cx| s.save_ai(cx))
                                .small()
                                .label("保存设置"),
                        ),
                )
                .when(!self.ai.note.is_empty(), |v| {
                    v.child(palette.note(self.ai.note.clone()))
                })
                .child(palette.rule())
                .child(
                    v_flex()
                        .gap_1()
                        .child(palette.note("补充上下文  ·  选填"))
                        .child(Input::new(&self.ai.context).small().cleanable(true)),
                );
            let n = self.report.as_ref().map(|r| r.cells.len());
            let share = if let Some(n) = n {
                format!(
                    "发送全部 {} 行共 {n} 格的候选字、误差、行长、复核标记和线索。",
                    self.opts.rows.len()
                )
            } else {
                "先本地求解，再发送全部选中行的候选字、误差、行长、复核标记和线索。".to_owned()
            };
            let target = self.ai.target(cx);
            let hint = self.hint.read(cx).value();
            form = form.child(
                v_flex()
                    .p(px(11.))
                    .w_full()
                    .rounded(px(8.))
                    .bg(palette.color(LIGHT))
                    .gap_1()
                    .child(
                        div()
                            .text_color(palette.color(BLUE))
                            .text_size(px(12.))
                            .child("仅点下方按钮时联网"),
                    )
                    .child(palette.note(format!("{share}不发送图片和文件名。")))
                    .when(!hint.is_empty(), |d| {
                        d.child(palette.note(format!("已有线索  {}", short(&hint, 70))))
                    })
                    .child(palette.note(if target.is_empty() {
                        "请先填写有效的接口地址".into()
                    } else {
                        wrap_answer(&target)
                    })),
            );
            if self.ai.results.is_some() {
                form = form.child(
                    action("ai-previous", cx, |s, _, _| s.ai.form = false)
                        .small()
                        .label("返回上次 AI 候选"),
                );
            }
            content = content.child(form);
            action_label = if n.is_some() {
                "发送候选并求解"
            } else {
                "本地求解并发送"
            };
        }
        let disabled =
            !pending && (self.busy || self.solving.is_some() || self.opts.rows.is_empty());
        v_flex()
            .w(px(338.))
            .h_full()
            .flex_shrink_0()
            .rounded(px(11.))
            .border_1()
            .border_color(palette.color(HAIR))
            .bg(palette.color(WHITE))
            .overflow_hidden()
            .child(content.overflow_y_scrollbar().id(if pending {
                "ai-progress"
            } else if show {
                "ai-list"
            } else {
                "ai-config"
            }))
            .child(palette.rule())
            .child(
                div().p(px(13.)).w_full().flex_shrink_0().child(
                    action("ai-run", cx, |s, w, cx| s.ai_action(w, cx))
                        .primary()
                        .w_full()
                        .h(px(39.))
                        .icon(if pending { I::Pause } else { I::Search })
                        .disabled(disabled)
                        .label(action_label),
                ),
            )
    }
}
