mod ai_panel;
mod key_demo;
mod messages;
use crate::{
    app::{self, Source},
    studio::{ALPHABETS, Choice, Field, MODES, Studio, TONES},
    view::Fit,
};
use gpui_kit::{
    assets::IconName as I,
    component::{
        Disableable as _, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::Input,
        menu::{DropdownMenu as _, PopupMenuItem},
        scroll::ScrollableElement as _,
        v_flex,
    },
    prelude::FluentBuilder as _,
    *,
};

const BLUE: u32 = 0x2059c7;
const INK: u32 = 0x19253a;
const MUTED: u32 = 0x62728a;
const LIGHT: u32 = 0xeff5ff;
const HAIR: u32 = 0xdce3ee;
const WHITE: u32 = 0xffffff;

// Resolve UI chrome from the active window theme. Sampled image colours and
// colour-picker swatches always use the original RGB channels.
#[derive(Clone, Copy)]
struct Palette(bool);

impl Palette {
    fn new(cx: &App) -> Self {
        use gpui_kit::component::ActiveTheme as _;
        Self(cx.theme().is_dark())
    }

    fn color(self, light: u32) -> Rgba {
        if !self.0 {
            return rgb(light);
        }
        rgb(match light {
            WHITE => 0x1c2330,
            BLUE => 0x87b4ff,
            INK => 0xe7edf7,
            MUTED => 0xa2b1c7,
            LIGHT | 0xeef3fc => 0x213c61,
            HAIR => 0x354258,
            0xf3f6fa | 0xe7ecf4 => 0x111722,
            0xf6f8fb | 0xf5f7fb | 0xf6f8fc | 0xf0f2f7 | 0xf0f3f8 | 0xf1f4f9 | 0xf1f5fa
            | 0xf3f5f9 => 0x283347,
            0xbad2fa => 0x466ba5,
            0xfff4e1 | 0xffe6bd => 0x49311b,
            0x97500a | 0x8e4200 | 0x9d590b => 0xffc782,
            0xe2f5ee | 0xe2f6ef | 0xe5f4ee => 0x153e38,
            0x087b65 | 0x11644a | 0x1d987b => 0x62d9bb,
            0xb23627 | 0xc44930 => 0xff968c,
            _ => light,
        })
    }
    fn heading(self, s: impl Into<SharedString>) -> Div {
        div()
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(14.))
            .text_color(self.color(INK))
            .child(s.into())
    }
    fn note(self, s: impl Into<SharedString>) -> Div {
        div()
            .text_size(px(12.))
            .line_height(px(19.))
            .text_color(self.color(MUTED))
            .child(s.into())
    }
    fn rule(self) -> Div {
        div()
            .h(px(1.))
            .w_full()
            .flex_shrink_0()
            .bg(self.color(HAIR))
    }
    fn badge(self, s: impl Into<SharedString>, bg: u32, fg: u32) -> Div {
        div()
            .rounded(px(5.))
            .px(px(7.))
            .py(px(3.))
            .bg(self.color(bg))
            .text_size(px(11.))
            .text_color(self.color(fg))
            .child(s.into())
    }
}
fn group() -> Div {
    v_flex().gap(px(10.)).flex_shrink_0().w_full()
}
fn action(
    id: impl Into<ElementId>,
    cx: &mut Context<Studio>,
    f: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Button {
    Button::new(id).on_click(cx.listener(move |s, _: &ClickEvent, w, cx| {
        f(s, w, cx);
        cx.notify()
    }))
}
fn icon(
    id: impl Into<ElementId>,
    ic: I,
    tip: &'static str,
    cx: &mut Context<Studio>,
    f: impl Fn(&mut Studio, &mut Window, &mut Context<Studio>) + 'static,
) -> Button {
    action(id, cx, f)
        .ghost()
        .icon(ic)
        .tooltip(tip)
        .accessibility_label(tip)
}
fn rgb8([a, b, c]: [u8; 3]) -> Rgba {
    rgb(u32::from_be_bytes([0, a, b, c]))
}
// Avoid cutting off a whole-sentence alternative, even for long strings of
// unbroken digits that the text shaper cannot wrap at word boundaries.
fn wrap_answer(s: &str) -> String {
    let mut line = 0;
    let mut out = String::new();
    for ch in s.chars() {
        let advance = if ch.is_ascii() { 1 } else { 2 };
        if line + advance > 30 {
            out.push('\n');
            line = 0
        }
        out.push(ch);
        line += advance;
    }
    out
}
fn short(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        format!("{}…", s.chars().take(max - 1).collect::<String>())
    } else {
        s.into()
    }
}
impl Studio {
    fn menu(&self, id: &'static str, kind: Choice, cx: &mut Context<Self>) -> impl IntoElement {
        let (names, index): (Vec<String>, usize) = match kind {
            Choice::Typeface => (
                self.fonts.iter().map(|f| f.name.clone()).collect(),
                self.font,
            ),
            Choice::Mode => (
                MODES.iter().map(|i| i.0.to_owned()).collect(),
                MODES
                    .iter()
                    .position(|i| i.1 == self.opts.mode)
                    .unwrap_or(0),
            ),
            Choice::Alphabet => (
                ALPHABETS.iter().map(|i| i.1.to_owned()).collect(),
                ALPHABETS
                    .iter()
                    .position(|i| i.0 == self.opts.alphabet)
                    .unwrap_or(0),
            ),
            Choice::Tone => (
                TONES.iter().map(|i| i.1.to_owned()).collect(),
                TONES
                    .iter()
                    .position(|i| i.0 == self.opts.tone)
                    .unwrap_or(0),
            ),
        };
        let view = cx.weak_entity();
        let title = names
            .get(index)
            .map(|s| short(s, 22))
            .unwrap_or_else(|| "选择字体".to_string());
        Button::new(id)
            .small()
            .w_full()
            .h(px(31.))
            .justify_between()
            .label(title)
            .child(I::ChevronDown)
            .dropdown_menu(move |mut m, _, _| {
                m = m.min_w(px(180.)).max_h(px(274.));
                for (i, n) in names.iter().enumerate() {
                    let view = view.clone();
                    m = m.item(PopupMenuItem::new(n.clone()).checked(i == index).on_click(
                        move |_, w, cx| {
                            let _ = view.update(cx, |s, cx| {
                                s.choose(kind, i);
                                if s.key_demo.is_some() {
                                    s.focus.focus(w, cx);
                                }
                                cx.notify()
                            });
                        },
                    ));
                }
                m
            })
    }
    fn step(&self, f: Field, step: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(cx);
        let v = self.field(f);
        let id = |name: &'static str| (name, f as usize);
        let val = if step < 1. {
            format!("{v:.1}")
        } else {
            format!("{v:.0}")
        };
        let adjust = |name, ic, sign: f32, cx: &mut Context<Studio>| {
            Button::new(id(name))
                .ghost()
                .xsmall()
                .icon(ic)
                .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                    let v = s.field(f) + sign * step * if e.modifiers().shift { 10. } else { 1. };
                    s.set_field(f, (v * 100.).round() / 100.);
                    cx.notify()
                }))
        };
        h_flex()
            .w_full()
            .h(px(31.))
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(palette.color(HAIR))
            .bg(palette.color(WHITE))
            .child(adjust("minus", I::Minus, -1., cx))
            .child(div().flex_1().min_w_0().child(if self.editing == Some(f) {
                Input::new(&self.number)
                    .small()
                    .bordered(false)
                    .into_any_element()
            } else {
                div()
                    .id(id("number"))
                    .cursor_text()
                    .rounded_sm()
                    .hover(move |d| d.bg(palette.color(LIGHT)))
                    .text_size(px(13.))
                    .text_center()
                    .py(px(4.))
                    .child(val)
                    .on_click(cx.listener(move |s, _, w, cx| s.edit(f, w, cx)))
                    .into_any_element()
            }))
            .child(adjust("plus", I::Plus, 1., cx))
    }
    fn pair(
        &self,
        a: (&'static str, Field, f32),
        b: (&'static str, Field, f32),
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = Palette::new(cx);
        h_flex()
            .w_full()
            .gap(px(12.))
            .children([a, b].map(|(title, f, step)| {
                let label = h_flex()
                    .w_full()
                    .justify_between()
                    .h(px(20.))
                    .child(palette.note(title))
                    .when(f == Field::Size, |row| {
                        row.child(
                            action("link-count-size", cx, |s, _, _| {
                                s.link_size = !s.link_size;
                                s.announce(if s.link_size {
                                    "修改本行字数时，字号随字距等比调整"
                                } else {
                                    "修改字数时保留当前字号"
                                });
                            })
                            .xsmall()
                            .h(px(20.))
                            .px_1()
                            .label(if self.link_size {
                                "联动开"
                            } else {
                                "联动关"
                            })
                            .selected(self.link_size)
                            .tooltip("字数改变时，按比例调整本行字号。关闭后仅调整字距。"),
                        )
                    });
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(label)
                    .child(self.step(f, step, cx))
            }))
    }
    pub fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        if self.key_demo.is_some() {
            return div();
        }
        h_flex()
            .gap_2()
            .flex_shrink_0()
            .child(
                action("demo", cx, |s, w, cx| s.load(Source::Example, w, cx))
                    .ghost()
                    .icon(I::BookOpen)
                    .label("示例题"),
            )
            .child(
                action("paste", cx, |s, w, cx| s.load(Source::Paste, w, cx))
                    .icon(I::ClipboardPaste)
                    .label("粘贴截图")
                    .tooltip("Ctrl + V"),
            )
            .child(
                action("open", cx, |s, w, cx| s.open(w, cx))
                    .icon(I::FolderOpen)
                    .label("打开图片")
                    .primary()
                    .tooltip("Ctrl + O"),
            )
            .child(
                action("toggle-ai", cx, |s, w, cx| {
                    s.help = false;
                    s.ai.open = !s.ai.open;
                    s.focus.focus(w, cx)
                })
                .label("AI 辅助")
                .icon(I::Settings)
                .selected(self.ai.open)
                .tooltip("设置 API 或发送候选求解"),
            )
            .child(
                icon(
                    "help",
                    I::CircleQuestionMark,
                    "使用帮助",
                    cx,
                    |s, _, _| {
                        s.help = !s.help;
                        s.ai.open = false
                    },
                )
                .selected(self.help),
            )
    }
    fn tools(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let doc = self.doc.as_ref();
        h_flex()
            .w_full()
            .px(px(13.))
            .h(px(45.))
            .flex_shrink_0()
            .gap_1()
            .border_b_1()
            .border_color(palette.color(HAIR))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(doc.map_or("原图", |d| d.name.as_str()).to_owned()),
            )
            .child(
                icon(
                    "select",
                    I::SquareDashed,
                    "框选一行，Shift 追加",
                    cx,
                    |s, _, _| s.pan = false,
                )
                .selected(!self.pan),
            )
            .child(
                icon(
                    "pan",
                    I::Hand,
                    "拖动画布，也可按住右键",
                    cx,
                    |s, _, _| s.pan = true,
                )
                .selected(self.pan),
            )
            .child(
                icon(
                    "grid",
                    I::Grid3x3,
                    "显示马赛克网格",
                    cx,
                    |s, _, _| s.view.grid = !s.view.grid,
                )
                .selected(self.view.grid),
            )
            .child(div().mx_1().h(px(16.)).w_px().bg(palette.color(HAIR)))
            .child(icon("minus-zoom", I::ZoomOut, "缩小", cx, |s, _, _| {
                s.view.zoom(0.8, None)
            }))
            .child(icon("plus-zoom", I::ZoomIn, "放大", cx, |s, _, _| {
                s.view.zoom(1.25, None)
            }))
            .child(icon("fit", I::Maximize, "查看整图", cx, |s, _, _| {
                s.view.fit = Fit::Full
            }))
            .child(icon("crop", I::Focus, "定位到字格", cx, |s, _, _| {
                s.view.fit = Fit::Tiles
            }))
    }
    fn viewport(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let area = div()
            .id("artboard")
            .size_full()
            .overflow_hidden()
            .bg(palette.color(0xe7ecf4))
            .when(self.pan, |s| s.cursor_move())
            .when(!self.pan, |s| s.cursor_crosshair())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::start_drag))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::start_drag))
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if s.view.drag.is_some() {
                    s.view.motion(e.position);
                    cx.notify()
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::end_drag))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::end_drag))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::end_drag))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Self::end_drag))
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                if s.view.drag.is_none() {
                    let dist = f32::from(e.delta.pixel_delta(px(20.)).y);
                    s.view
                        .zoom((dist * 0.005).clamp(-0.48, 0.48).exp(), Some(e.position));
                    cx.notify()
                }
            }))
            .when_some(self.doc.as_ref(), |s, d| {
                s.child(self.view.surface(
                    d.preview.clone(),
                    d.image.dimensions(),
                    self.opts.rows.clone(),
                    self.display_grids(),
                    self.row,
                    self.report.as_ref().map(|r| {
                        (
                            self.cursor,
                            r.native_centers.clone(),
                            r.native_widths.clone(),
                        )
                    }),
                ))
            });
        let dims = self
            .doc
            .as_ref()
            .map(|d| format!("{} × {} px", d.image.width(), d.image.height()))
            .unwrap_or_default();
        v_flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(palette.color(WHITE))
            .rounded(px(11.))
            .border_1()
            .border_color(palette.color(HAIR))
            .child(self.tools(cx))
            .child(div().flex_1().min_h_0().w_full().child(area))
            .child(
                h_flex()
                    .w_full()
                    .h(px(33.))
                    .px(px(14.))
                    .gap_2()
                    .flex_shrink_0()
                    .child(palette.note(dims))
                    .child(div().flex_1())
                    .child(palette.note(if self.eyedropper.is_some() {
                        "单击原图取色"
                    } else if self.pan {
                        "拖动平移  ·  滚轮缩放"
                    } else {
                        "拖动框选  ·  Shift 追加  ·  右键平移"
                    })),
            )
    }
    fn geometry(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let mut group = group().child(
            h_flex()
                .w_full()
                .justify_between()
                .child(palette.heading(if self.opts.explorer {
                    "名称列"
                } else {
                    "文字区域"
                }))
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            action("filename-mode", cx, |s, _, _| {
                                let key = if s.opts.alphabet == "filename" {
                                    "auto"
                                } else {
                                    "filename"
                                };
                                if let Some(i) = ALPHABETS.iter().position(|a| a.0 == key) {
                                    s.choose(Choice::Alphabet, i)
                                }
                            })
                            .label("文件名")
                            .xsmall()
                            .selected(self.opts.filenames())
                            .disabled(self.busy || self.solving.is_some())
                            .tooltip("匹配文件和文件夹名称，保留大小写、数字、空格和扩展名"),
                        )
                        .child(
                            action("reset", cx, |s, _, _| s.reset_rows())
                                .ghost()
                                .xsmall()
                                .icon(I::RefreshCw)
                                .label("自动定位"),
                        )
                        .child(icon("clear", I::X, "清空所有选框", cx, |s, _, _| {
                            s.invalidate();
                            s.opts.rows.clear();
                            s.row = 0;
                            s.auto = false;
                            s.announce("拖动框选一行文字，按 Shift 可追加行")
                        })),
                ),
        );
        if self.opts.rows.is_empty() {
            return group.child(palette.note("在左图框住一行文字。选区宽度将按字数等分。"));
        }
        for (i, r) in self.opts.rows.iter().enumerate() {
            let active = i == self.row;
            let line = h_flex()
                .id(("row", i))
                .w_full()
                .rounded(px(7.))
                .px(px(8.))
                .h(px(34.))
                .gap(px(8.))
                .bg(palette.color(if active { LIGHT } else { 0xf6f8fb }))
                .border_1()
                .border_color(palette.color(if active { 0xbad2fa } else { 0xf0f2f7 }))
                .child(
                    div()
                        .flex_1()
                        .id(("line", i))
                        .cursor_pointer()
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    div()
                                        .text_color(palette.color(if active { BLUE } else { INK }))
                                        .text_size(px(13.))
                                        .child(format!("第 {} 行", i + 1)),
                                )
                                .child(palette.note(format!(
                                    "{} 字  ·  字距 {:.1}  ·  字号 {:.1}",
                                    r.count,
                                    r.pitch,
                                    r.font_size(self.opts.size)
                                ))),
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.move_to(s.opts.rows[..i].iter().map(|r| r.count).sum());
                            cx.notify()
                        })),
                )
                .child(
                    icon(
                        ("delete", i),
                        I::X,
                        "删除这一行",
                        cx,
                        move |s, _, _| s.remove_row(i),
                    )
                    .xsmall(),
                );
            group = group.child(line)
        }
        group.child(self.pair(
            ("本行字数", Field::Count, 1.),
            ("字号 / px", Field::Size, 0.1),
            cx,
        ))
    }
    fn scripts(&self, cx: &mut Context<Self>) -> Div {
        let mut bar = h_flex().w_full().gap(px(3.)).flex_shrink_0();
        for (key, label, tip) in [
            ("auto", "自动", "比较汉字、英文和混排"),
            ("english", "英文", "仅使用 52 个大小写英文字母"),
            ("latin", "英数", "只使用大小写字母和数字"),
            ("id", "编号", "允许字母、数字和 . _ - @ + /"),
            ("mixed", "汉数", "只用汉字和数字，自动匹配数字宽度"),
            ("zh_en", "中英", "只用汉字和大小写英文字母，排除数字和标点"),
            ("all", "混排", "同时尝试汉字、英文与编号符号"),
            (
                "apikey",
                "Key",
                "API Key 模拟练习 · 字母、数字、短横线和下划线",
            ),
        ] {
            let i = ALPHABETS.iter().position(|v| v.0 == key).unwrap();
            let rerun = self.show_answers;
            bar = bar.child(
                action(("script", i), cx, move |s, w, cx| {
                    s.choose(Choice::Alphabet, i);
                    if s.key_demo.is_some() {
                        s.focus.focus(w, cx);
                    }
                    if rerun && key != "apikey" {
                        s.automatic(w, cx)
                    }
                })
                .label(label)
                .tooltip(tip)
                .small()
                .px(px(1.))
                .flex_1()
                .min_w_0()
                .selected(self.opts.alphabet == key)
                .disabled(self.busy || self.solving.is_some()),
            );
        }
        bar
    }
    fn matching(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let mut g = group()
            .child(
                h_flex()
                    .justify_between()
                    .w_full()
                    .child(palette.heading("字形匹配"))
                    .child(
                        action("auto-font", cx, |s, w, cx| s.run(true, w, cx))
                            .small()
                            .ghost()
                            .icon(I::Search)
                            .label("试配字体")
                            .tooltip("选取字库覆盖充分且整段误差最小的字体")
                            .disabled(
                                self.busy
                                    || self.solving.is_some()
                                    || self.opts.rows.is_empty()
                                    || self.fonts.len() < 2,
                            ),
                    ),
            )
            .child(
                v_flex().gap_1().child(palette.note("匹配字体")).child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(div().flex_1().min_w_0().child(self.menu(
                            "font",
                            Choice::Typeface,
                            cx,
                        )))
                        .child(
                            action("add-font", cx, |s, _, _| s.add_font())
                                .icon(I::Plus)
                                .tooltip("载入 TTF、OTF 或 TTC 字体"),
                        ),
                ),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(palette.note("候选字符集"))
                    .child(self.menu("alphabet", Choice::Alphabet, cx)),
            );
        if self.opts.alphabet == "custom" {
            g = g.child(Input::new(&self.dictionary).small().cleanable(true))
        }
        g = g.child(
            h_flex()
                .w_full()
                .gap(px(12.))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(palette.note("块宽 / px"))
                        .child(self.step(Field::Block, 1., cx)),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(palette.note("采样方式"))
                        .child(self.menu("method", Choice::Mode, cx)),
                ),
        );
        g
    }
    fn extra(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let mut g = group().child(
            h_flex()
                .justify_between()
                .child(
                    action("advanced", cx, |s, _, _| s.advanced = !s.advanced)
                        .icon(if self.advanced {
                            I::ChevronUp
                        } else {
                            I::ChevronRight
                        })
                        .label("高级参数")
                        .ghost(),
                )
                .child(
                    action("detect-grid", cx, |s, _, _| {
                        s.invalidate();
                        s.set_grid(0);
                        s.view.grid = true
                    })
                    .ghost()
                    .xsmall()
                    .label("重测网格"),
                ),
        );
        if self.advanced {
            g = g
                .child(self.pair(
                    ("网格原点 X", Field::Ox, 1.),
                    ("网格原点 Y", Field::Oy, 1.),
                    cx,
                ))
                .child(self.pair(
                    ("文字偏移 X", Field::Dx, 0.1),
                    ("文字偏移 Y", Field::Dy, 0.1),
                    cx,
                ));
            if !self.opts.rows.is_empty() {
                g = g
                    .child(self.pair(
                        ("本行首字中心 X", Field::X, 0.1),
                        ("本行中心 Y", Field::Y, 0.1),
                        cx,
                    ))
                    .child(self.pair(
                        ("本行字距", Field::Pitch, 0.1),
                        ("本行框高", Field::Height, 0.1),
                        cx,
                    ));
            }
            g = g.child(self.menu("tone", Choice::Tone, cx));
            if self.opts.tone == "manual" {
                g = g.child(h_flex().gap_2().children(
                    [(true, "底色", self.opts.bg), (false, "字色", self.opts.fg)].map(
                        |(bg, label, col)| {
                            action(("pick", bg as usize), cx, move |s, _, _| {
                                s.eyedropper = Some(bg);
                                s.announce("单击图上对应的颜色")
                            })
                            .selected(self.eyedropper == Some(bg))
                            .label(label)
                            .child(
                                div()
                                    .size(px(15.))
                                    .rounded_sm()
                                    .border_1()
                                    .border_color(palette.color(HAIR))
                                    .bg(rgb8(col)),
                            )
                        },
                    ),
                ));
            }
            g = g
                .child(
                    action("refine", cx, |s, _, _| {
                        s.invalidate();
                        s.opts.refine = !s.opts.refine
                    })
                    .label(if self.opts.refine {
                        "细调字形位置 · 开"
                    } else {
                        "细调字形位置 · 关"
                    })
                    .selected(self.opts.refine),
                )
                .child(
                    palette.note("点击数值可以直接输入。按住 Shift 点击加减键，可调整十倍步长。"),
                )
        }
        g
    }

    fn guide(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let mut v = group().child(
            h_flex()
                .justify_between()
                .child(palette.heading("使用帮助"))
                .child(icon("close-help", I::X, "关闭帮助", cx, |s, _, _| {
                    s.help = false
                })),
        );
        for (title, txt) in [
            (
                "1   导入题图",
                "打开或拖入 PNG、JPG、WebP、BMP。Ctrl + V 可以读取剪贴板中的截图。尽量保留原始尺寸。",
            ),
            (
                "2   核对字格",
                "框住一整行，按 Shift 追加行。「中英」只匹配汉字和英文字母，「汉数」只匹配汉字和数字。开启「联动」后，修改本行字数会按比例调整字号，选区宽度不变。",
            ),
            (
                "3   一键求解",
                "自动比较字体、字号、块宽及采样，结合本地词频和搭配给出最多五个候选。线索可留空，多个词用空格分开。也可写等长句式，如「春?又?」。线索只影响排序。",
            ),
            (
                "文件名",
                "资源管理器详细信息截图可用「自动」定位名称列。只截了单个名称时，框住文字，点「文件名」后求解。隐藏的扩展名无法从图中判断。",
            ),
            (
                "多行文字",
                "列表和聊天截图可以逐行求解。点右侧切换行，改选候选只影响该行。右侧可复制本行，底部可分行复制全部。",
            ),
            (
                "按参数匹配",
                "选相近的字体，或点「试配字体」自动比较。边缘清晰的方块可试中心取样，颜色普遍变淡可试整块平均。点击数值可以直接输入。",
            ),
            (
                "4   复核候选",
                "点击整句即可切换文字和参数。弱备选与第一名的综合得分差距较大。点击字格或按左右键查看候选。误差越小表示字形越接近，数值不代表正确率。橙色格需要复核。问号表示没有有效样本。",
            ),
            (
                "AI 辅助（可选）",
                "点右上角 AI 辅助，填写接口、Key 和模型。仅点发送按钮时会将候选与线索发至该地址。换题、取消或改动参数会丢弃迟到的回复。Key 默认仅在本次运行使用。",
            ),
            (
                "调整网格",
                "点击网格图标检查方块边缘。高级参数中的网格原点按整图坐标计算。向右、向下为正方向。",
            ),
            (
                "适用范围",
                "适合规则方块和横排文字。英文候选会标明大小写。纵向仅剩两三格时，字数和内容都可能猜错。",
            ),
            (
                "快捷键",
                "Ctrl + O 打开图片，Ctrl + Enter 一键求解，Ctrl + Shift + Enter 按参数匹配，右键平移，滚轮缩放。",
            ),
        ] {
            v = v.child(palette.heading(title)).child(palette.note(txt))
        }
        v.child(palette.rule())
            .child(palette.note(if app::FONT.is_empty() {
                concat!(
                    "LovelyPic ",
                    env!("CARGO_PKG_VERSION"),
                    "  ·  GPUI Kit 1.0.0"
                )
            } else {
                concat!(
                    "LovelyPic ",
                    env!("CARGO_PKG_VERSION"),
                    "  ·  GPUI Kit 1.0.0\n本软件使用小米 MiSans Medium 字体。"
                )
            }))
            .child(
                action("licenses", cx, |s, _, _| {
                    match app::save(
                        include_str!("../THIRD_PARTY_NOTICES.txt"),
                        "LovelyPic-马赛克解析-第三方许可.txt",
                    ) {
                        Ok(true) => s.announce("已导出第三方许可"),
                        Ok(false) => (),
                        Err(e) => s.warn(e),
                    }
                })
                .ghost()
                .small()
                .icon(I::FileDown)
                .label("导出第三方许可"),
            )
    }
    fn whole(&self, results: &crate::search::Results, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        if !results.messages.is_empty() {
            return self.messages(results, cx);
        }
        let text = self.selected.iter().collect::<String>();
        let mut col = v_flex().w_full().flex_shrink_0().gap(px(9.));
        let header = h_flex()
            .justify_between()
            .w_full()
            .child(
                h_flex()
                    .gap_2()
                    .child(palette.heading("整句候选"))
                    .child(palette.badge(format!("{} 组", results.ideas.len()), LIGHT, BLUE)),
            )
            .child(
                action("edit-params", cx, |s, _, _| s.show_answers = false)
                    .small()
                    .ghost()
                    .label("调整参数")
                    .icon(I::ChevronRight),
            );
        col = col
            .child(header)
            .child(palette.note("按字形与上下文排序  ·  字形误差越小越近"));
        for (i, item) in results.ideas.iter().enumerate() {
            let active = item.text == text;
            let label = if i > 0
                && item.weaker_than(&results.ideas[0])
                && item.text.chars().count() <= 11
            {
                "弱备选"
            } else {
                ""
            };
            let card = v_flex()
                .id(("sentence", i))
                .w_full()
                .gap(px(5.))
                .rounded(px(8.))
                .px(px(10.))
                .py(px(8.))
                .border_1()
                .border_color(palette.color(if active { BLUE } else { HAIR }))
                .bg(palette.color(if active { LIGHT } else { WHITE }))
                .hover(move |d| d.border_color(palette.color(BLUE)))
                .cursor_pointer()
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
                                .min_w_0()
                                .flex_1()
                                .text_size(px(15.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.color(if active { BLUE } else { INK }))
                                .child(wrap_answer(&item.text)),
                        )
                        .when(!label.is_empty(), |el| {
                            el.child(palette.badge(label, 0xf3f5f9, MUTED))
                        }),
                )
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .text_color(palette.color(MUTED))
                                .child(item.evidence.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(palette.color(MUTED))
                                .child(format!("字形 {:.4}", item.error)),
                        ),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.pick_idea(i);
                    cx.notify()
                }));
            col = col.child(card);
        }
        let mode = MODES.iter().find(|m| m.1 == self.opts.mode).unwrap().0;
        let mode = if self
            .report
            .as_ref()
            .is_some_and(|r| !r.native_widths.is_empty())
        {
            "平均 · 变宽"
        } else if self
            .report
            .as_ref()
            .is_some_and(|r| !r.native_centers.is_empty())
        {
            "整块平均 · 小字号"
        } else {
            mode
        };
        let raw = self.report.as_ref().map(|r| r.text()).unwrap_or_default();
        let changes = raw
            .chars()
            .zip(text.chars())
            .filter(|(a, b)| a != b)
            .count();
        col.child(palette.rule())
            .child(
                h_flex()
                    .justify_between()
                    .w_full()
                    .child(palette.heading("当前字形"))
                    .child(
                        action("raw", cx, |s, _, _| s.raw())
                            .small()
                            .ghost()
                            .label("用逐字首选")
                            .disabled(changes == 0 || self.solving.is_some()),
                    ),
            )
            .child(palette.note(format!(
                "{}  ·  {:.1} px  ·  {} px 块  ·  {}",
                short(&self.fonts[self.font].name, 17),
                self.field(Field::Size),
                self.opts.grid.block,
                mode
            )))
            .child(
                div()
                    .w_full()
                    .rounded(px(6.))
                    .bg(palette.color(0xf5f7fb))
                    .px_2()
                    .py_1()
                    .child(palette.note(format!("逐字首选   {raw}"))),
            )
            .child(palette.note(if changes > 0 {
                format!("调整了 {changes} 个字，绿色格与逐字首选不同。")
            } else {
                "当前整句与逐字首选一致。".to_owned()
            }))
    }
    fn panel(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        if self.ai.open {
            return self.ai_panel(cx);
        }
        let mut body = v_flex().min_h_0().flex_1().w_full().gap(px(13.)).p(px(15.));
        let answers = self.show_answers && self.answers.is_some();
        if self.help {
            body = body.child(self.guide(cx))
        } else if let Some(results) = self.answers.as_ref().filter(|_| answers) {
            body = body.child(self.scripts(cx));
            let sparse = if results.messages.is_empty() {
                self.opts
                    .rows
                    .iter()
                    .any(|r| r.side <= self.opts.grid.block as f32 * 3.2)
            } else {
                results
                    .messages
                    .iter()
                    .any(|m| m.opts.rows[0].side <= m.opts.grid.block as f32 * 3.2)
            };
            if sparse {
                body = body.child(
                    div()
                        .text_size(px(12.))
                        .rounded(px(6.))
                        .p_2()
                        .bg(palette.color(0xfff4e1))
                        .text_color(palette.color(0x97500a))
                        .child("纵向仅约 3 格或更少，字数和字符都不确定。可切换上方字符集重算。"),
                )
            }
            body = body.child(self.whole(results, cx));
        } else {
            body = body.child(self.scripts(cx));
            if self.answers.is_some() {
                body = body.child(
                    action("to-answers", cx, |s, _, _| s.show_answers = true)
                        .small()
                        .w_full()
                        .label("返回整句候选"),
                );
            }
            body = body
                .child(self.geometry(cx))
                .child(palette.rule())
                .child(self.matching(cx))
                .child(
                    v_flex()
                        .w_full()
                        .gap_1()
                        .flex_shrink_0()
                        .child(palette.note("上下文线索  ·  选填"))
                        .child(Input::new(&self.hint).cleanable(true).small()),
                )
                .child(palette.rule())
                .child(self.extra(cx))
        }
        let solving = self.solving.is_some();
        let title = if let Some(p) = &self.progress {
            format!("停止   {}%", p.load(std::sync::atomic::Ordering::Relaxed))
        } else if solving {
            "停止匹配".into()
        } else {
            "一键求解".into()
        };
        let disabled = self.busy || self.opts.rows.is_empty();
        let footer = h_flex()
            .w_full()
            .gap_2()
            .p(px(13.))
            .flex_shrink_0()
            .child(
                action("by-hand", cx, |s, w, cx| s.solve(w, cx))
                    .label("按参数匹配")
                    .h(px(39.))
                    .w(px(107.))
                    .disabled(disabled || solving)
                    .tooltip("只使用当前参数与字体  ·  Ctrl + Shift + Enter"),
            )
            .child(
                div().min_w_0().flex_1().child(
                    action("solve", cx, |s, w, cx| s.automatic(w, cx))
                        .primary()
                        .icon(if solving { I::Pause } else { I::Search })
                        .h(px(39.))
                        .w_full()
                        .label(title)
                        .disabled(disabled)
                        .tooltip("自动试算并生成整句候选  ·  Ctrl + Enter"),
                ),
            );
        v_flex()
            .w(px(322.))
            .h_full()
            .flex_shrink_0()
            .rounded(px(11.))
            .border_1()
            .border_color(palette.color(HAIR))
            .bg(palette.color(WHITE))
            .overflow_hidden()
            .child(body.overflow_y_scrollbar().id(if self.help {
                "help-panel"
            } else if answers {
                "full-answers"
            } else {
                "configuration"
            }))
            .child(palette.rule())
            .child(footer)
    }
    fn result(&self, cx: &mut Context<Self>) -> Div {
        let palette = Palette::new(cx);
        let mut tray = v_flex()
            .w_full()
            .gap(px(10.))
            .p(px(15.))
            .bg(palette.color(WHITE))
            .rounded(px(11.))
            .border_1()
            .border_color(palette.color(HAIR))
            .flex_shrink_0();
        let mut title = h_flex().w_full().gap_2().child(palette.heading("匹配结果"));
        let Some(rep) = &self.report else {
            return tray
                .child(title.child(palette.badge("等待匹配", 0xf0f3f8, MUTED)))
                .child(palette.note(if self.doc.as_ref().is_some_and(|d| d.example) {
                    "这张练习图由程序生成。点「一键求解」，查看整句候选与已知答案的对照。"
                } else {
                    "核对选区，按 Ctrl + Enter 一键求解。可填写关键词，或用 ? 标出整句中未知的字。"
                }));
        };
        let chosen = self.selected.iter().collect::<String>();
        title = title
            .child(
                div()
                    .id("mosaic-result")
                    .aria_label("匹配结果")
                    .aria_value(self.formatted(&chosen))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(palette.color(BLUE))
                    .text_size(px(15.))
                    .child(if self.has_messages() {
                        format!("第 {} 行   {}", self.row + 1, self.line_text(self.row))
                    } else {
                        chosen.clone()
                    }),
            )
            .child(
                action("export", cx, |s, _, _| s.export())
                    .ghost()
                    .icon(I::FileDown)
                    .label("导出"),
            )
            .child(action("copy", cx, |s, _, _| s.copy()).icon(I::Copy).label(
                if self.has_messages() {
                    "复制全部"
                } else {
                    "复制文字"
                },
            ));
        let mut tiles = h_flex().gap(px(5.)).w_full().pb_1();
        let visible = if self.has_messages() {
            self.line_range(self.row)
        } else {
            0..rep.cells.len()
        };
        for (i, (cell, &picked)) in rep.cells.iter().zip(&self.selected).enumerate() {
            if !visible.contains(&i) {
                continue;
            }
            let selected = self.cursor == i;
            let changed = cell.top.first().is_some_and(|p| p.ch != picked);
            let color = if changed {
                0x087b65
            } else if cell.weak {
                0x9d590b
            } else {
                INK
            };
            let bg = if changed {
                0xe2f6ef
            } else if cell.weak {
                0xfff4e1
            } else {
                0xf1f5fa
            };
            tiles = tiles.child(
                div()
                    .id(("cell", i))
                    .w(px(40.))
                    .h(px(43.))
                    .flex_shrink_0()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(palette.color(if selected { BLUE } else { bg }))
                    .bg(palette.color(if selected { LIGHT } else { bg }))
                    .text_color(palette.color(if selected { BLUE } else { color }))
                    .cursor_pointer()
                    .hover(move |s| s.border_color(palette.color(BLUE)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(19.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(if picked == ' ' {
                        "␣".to_owned()
                    } else {
                        picked.to_string()
                    })
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.move_to(i);
                        cx.notify()
                    })),
            );
        }
        let index = self.cursor.min(rep.cells.len() - 1);
        let cell = &rep.cells[index];
        let mut alts = h_flex().w_full().pb_1().gap(px(6.));
        for (i, c) in cell.top.iter().enumerate() {
            let ch = c.ch;
            let active = self.selected[index] == ch;
            alts = alts.child(
                v_flex()
                    .id(("alt", i))
                    .flex_shrink_0()
                    .items_center()
                    .justify_center()
                    .h(px(47.))
                    .w(px(55.))
                    .border_1()
                    .rounded(px(6.))
                    .border_color(palette.color(if active { BLUE } else { HAIR }))
                    .bg(palette.color(if active { LIGHT } else { WHITE }))
                    .cursor_pointer()
                    .hover(move |s| s.border_color(palette.color(BLUE)))
                    .child(
                        h_flex()
                            .gap_1()
                            .text_size(px(16.))
                            .line_height(px(21.))
                            .child(if ch == ' ' {
                                "␣".to_owned()
                            } else {
                                ch.to_string()
                            })
                            .when(ch.is_ascii_alphabetic(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(palette.color(MUTED))
                                        .child(if ch.is_ascii_uppercase() {
                                            "大写"
                                        } else {
                                            "小写"
                                        }),
                                )
                            }),
                    )
                    .child(
                        div()
                            .text_color(palette.color(MUTED))
                            .line_height(px(15.))
                            .text_size(px(11.))
                            .child(format!("{:.3}", c.error)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(a) = s.selected.get_mut(index) {
                            *a = ch
                        }
                        s.announce(format!("第 {} 格已选「{}」", index + 1, ch));
                        cx.notify()
                    })),
            );
        }
        if cell.blank {
            alts = alts.child(palette.note("没有足够的笔画样本。请核对网格和字距。"))
        }
        let mut hint = h_flex()
            .w_full()
            .gap_2()
            .child(palette.note(format!(
                "第 {} 格   ·   {} 个采样点",
                index.saturating_sub(visible.start) + 1,
                cell.samples
            )))
            .child(div().flex_1())
            .child(palette.note("橙色建议复核  ·  误差越小越接近"));
        if self.doc.as_ref().is_some_and(|d| d.example) {
            let correct = chosen == crate::demo::EXAMPLE.concat();
            hint = hint.child(palette.badge(
                if correct {
                    "与答案一致"
                } else {
                    "与答案有差异"
                },
                if correct { 0xe5f4ee } else { 0xfff4e1 },
                if correct { 0x11644a } else { 0x9d590b },
            ));
        }
        tray = tray
            .child(title)
            .child(
                tiles
                    .id("cells")
                    .overflow_x_scroll()
                    .track_scroll(&self.cells_scroll)
                    .horizontal_scrollbar(&self.cells_scroll),
            )
            .child(hint)
            .child(
                alts.id("alternatives")
                    .overflow_x_scroll()
                    .track_scroll(&self.alts_scroll)
                    .horizontal_scrollbar(&self.alts_scroll),
            );
        tray
    }
    fn keyboard(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        if e.is_held {
            return;
        }
        let writing = self.editing.is_some()
            || self.dictionary.focus_handle(cx).is_focused(w)
            || self.hint.focus_handle(cx).is_focused(w)
            || self.ai.editing(w, cx);
        if key == "escape"
            && (writing
                || self.view.drag.is_some()
                || self.eyedropper.is_some()
                || self.help
                || self.ai.open)
        {
            if !writing {
                self.help = false;
                self.ai.open = false;
            }
            self.view.drag = None;
            self.eyedropper = None;
            self.editing = None;
            self.focus.focus(w, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if !writing && self.report.is_some() && matches!(key, "left" | "right") {
            self.move_to(if key == "left" {
                self.cursor.saturating_sub(1)
            } else {
                self.cursor + 1
            });
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if e.keystroke.modifiers.control {
            match key {
                "o" => self.open(w, cx),
                "v" if !writing => self.load(Source::Paste, w, cx),
                "enter" if self.ai.open && writing => return,
                "enter" if e.keystroke.modifiers.shift => self.solve(w, cx),
                "enter" => self.automatic(w, cx),
                "c" if !writing => self.copy(),
                _ => return,
            }
            cx.stop_propagation();
            cx.notify()
        }
    }
}
impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::new(cx);
        if let Some(practice) = &self.key_demo {
            return self.practice_view(practice, cx).into_any_element();
        }
        let status = div()
            .id("mosaic-status")
            .aria_label(self.status.clone())
            .test_support()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(px(12.))
            .text_color(palette.color(if self.error { 0xb23627 } else { MUTED }))
            .child(self.status.clone());
        v_flex()
            .id("mosaic-studio")
            .aria_label(
                self.doc
                    .as_ref()
                    .map(|doc| doc.name.clone())
                    .unwrap_or_default(),
            )
            .aria_value(self.opts.rows.len().to_string())
            .size_full()
            .overflow_hidden()
            .bg(palette.color(0xf3f6fa))
            .font_family("Microsoft YaHei UI")
            .text_size(px(14.))
            .text_color(palette.color(INK))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::keyboard))
            .on_drop(cx.listener(|s, paths: &ExternalPaths, w, cx| {
                if let Some(p) = paths.paths().first() {
                    s.load(Source::Path(p.clone()), w, cx)
                }
            }))
            .child(
                h_flex()
                    .items_start()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px(px(16.))
                    .pt(px(15.))
                    .gap(px(14.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .h_full()
                            .gap(px(12.))
                            .child(self.viewport(cx))
                            .child(self.result(cx)),
                    )
                    .child(self.panel(cx)),
            )
            .child(
                h_flex()
                    .h(px(36.))
                    .px(px(19.))
                    .w_full()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        div()
                            .rounded_full()
                            .size(px(7.))
                            .bg(palette.color(if self.error { 0xc44930 } else { 0x1d987b })),
                    )
                    .child(status)
                    .child(palette.note(if self.ai.network.is_some() {
                        "AI 请求中    /    GPUI Kit 1.0"
                    } else {
                        "本地处理    /    GPUI Kit 1.0"
                    })),
            )
            .test_support()
            .into_any_element()
    }
}
