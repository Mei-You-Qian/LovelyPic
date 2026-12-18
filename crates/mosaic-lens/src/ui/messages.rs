use super::*;
impl Studio {
    pub(super) fn messages(&self, set: &crate::search::Results, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let mut col = group()
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(palette.heading(if self.opts.filenames() {
                                "文件名候选"
                            } else {
                                "逐行结果"
                            }))
                            .child(palette.badge(
                                format!("{} 行", set.messages.len()),
                                LIGHT,
                                BLUE,
                            )),
                    )
                    .child(
                        action("change-bands", cx, |s, _, _| s.show_answers = false)
                            .ghost()
                            .small()
                            .icon(I::ChevronRight)
                            .label("调整选区"),
                    ),
            )
            .child(palette.note("选择一行查看候选，改选只影响当前行。"));
        for (i, m) in set.messages.iter().enumerate() {
            let active = i == self.row;
            let line = self.line_text(i);
            let weak = self
                .report
                .as_ref()
                .and_then(|p| p.cells.get(self.line_range(i)))
                .map_or(0, |cells| cells.iter().filter(|c| c.weak).count());
            let meta = format!(
                "{} 字  ·  {} px 块  ·  {:.0} px 字号",
                m.opts.rows[0].count, m.opts.grid.block, m.opts.size
            );
            let info = h_flex()
                .w_full()
                .justify_between()
                .child(palette.note(meta))
                .when(weak > 0, |d| {
                    d.child(palette.badge(format!("复核 {weak}"), 0xfff4e1, 0x9d590b))
                });
            let item = v_flex()
                .w_full()
                .id(("message", i))
                .gap_1()
                .rounded(px(8.))
                .border_1()
                .border_color(palette.color(if active { BLUE } else { HAIR }))
                .bg(palette.color(if active { LIGHT } else { WHITE }))
                .px_2()
                .py_2()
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
                                .text_color(palette.color(if active { BLUE } else { INK }))
                                .child(wrap_answer(&line)),
                        ),
                )
                .child(info)
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.move_to(s.line_range(i).start);
                    cx.notify()
                }));
            col = col.child(item)
        }
        let i = self.row;
        let Some(m) = set.messages.get(i) else {
            return col;
        };
        let selected = self.line_text(i);
        let mode = if m.native
            && self.report.as_ref().is_some_and(|r| {
                r.native_widths
                    .get(self.line_range(i))
                    .is_some_and(|w| w.windows(2).any(|p| p[0] != p[1]))
            }) {
            "按实际字宽"
        } else if m.native {
            "小字号"
        } else {
            MODES.iter().find(|v| v.1 == m.opts.mode).unwrap().0
        };
        col = col
            .child(palette.rule())
            .child(
                h_flex()
                    .w_full()
                    .justify_between()
                    .child(palette.heading(format!("第 {} 行候选", i + 1)))
                    .child(
                        action("copy-message", cx, move |s, _, _| s.copy_row(i))
                            .small()
                            .ghost()
                            .icon(I::Copy)
                            .label("复制本行"),
                    ),
            )
            .child(palette.note(format!(
                "{}  ·  {}  ·  字形误差越小越近",
                short(&self.fonts[m.face].name, 13),
                mode
            )));
        for (j, idea) in m.ideas.iter().enumerate() {
            let active = idea.text == selected;
            let color = if active { BLUE } else { INK };
            col = col.child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .id(("line-idea", i * 10 + j))
                    .px_2()
                    .py_1()
                    .rounded(px(6.))
                    .cursor_pointer()
                    .bg(palette.color(if active { LIGHT } else { WHITE }))
                    .hover(move |d| d.bg(palette.color(0xeef3fc)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(14.))
                            .text_color(palette.color(color))
                            .child(wrap_answer(&idea.text)),
                    )
                    .child(palette.note(format!("{:.4}", idea.error)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.choose_line(i, Some(j));
                        cx.notify()
                    })),
            )
        }
        col.child(
            action("raw-message", cx, move |s, _, _| s.choose_line(i, None))
                .small()
                .label("本行用逐字首选"),
        )
    }
}
