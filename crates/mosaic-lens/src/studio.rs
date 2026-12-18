use crate::{
    app::{self, Document, Source, Typeface},
    layout::{self, Row},
    search,
    solver::{Mode, Options, Report},
    view::{Drag, Fit, View},
};
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    Count,
    Size,
    Block,
    Ox,
    Oy,
    Dx,
    Dy,
    Pitch,
    X,
    Y,
    Height,
}
#[derive(Clone, Copy)]
pub enum Choice {
    Typeface,
    Alphabet,
    Mode,
    Tone,
}
pub const ALPHABETS: &[(&str, &str)] = &[
    ("auto", "自动 · 中英文与数字"),
    ("english", "仅英文字母 · A–Z a–z"),
    ("latin", "英文字母 + 数字"),
    ("id", "英文编号 · 含 . _ - @ + /"),
    ("filename", "文件名 · 中英文、数字与符号"),
    ("apikey", "API Key · 模拟练习"),
    ("all", "中英文混排 · 含编号符号"),
    ("mixed", "汉字 + 数字"),
    ("zh_en", "中英 · 汉字 + 英文字母"),
    ("zh", "常用汉字"),
    ("num", "仅数字"),
    ("custom", "自定义字符集"),
];
pub const MODES: &[(&str, Mode)] = &[
    ("中心取样", Mode::Center),
    ("整块平均", Mode::Average),
    ("左上角取样", Mode::Corner),
];
pub const TONES: &[(&str, &str)] = &[
    ("auto", "自动估计"),
    ("light", "浅字深底"),
    ("dark", "深字浅底"),
    ("manual", "在图中取色"),
];

pub struct Studio {
    pub key_demo: Option<crate::key_demo::Practice>,
    pub ai: crate::assist::Assist,
    pub doc: Option<Document>,
    pub view: View,
    pub opts: Options,
    pub row: usize,
    pub fonts: Vec<Typeface>,
    pub font: usize,
    pub advanced: bool,
    pub help: bool,
    pub status: String,
    pub error: bool,
    pub auto: bool,
    pub link_size: bool,
    pub busy: bool,
    pub solving: Option<Arc<AtomicBool>>,
    pub report: Option<Report>,
    pub answers: Option<search::Results>,
    pub show_answers: bool,
    pub hint: Entity<InputState>,
    pub progress: Option<Arc<AtomicUsize>>,
    pub selected: Vec<char>,
    pub cursor: usize,
    pub dictionary: Entity<InputState>,
    pub editing: Option<Field>,
    pub number: Entity<InputState>,
    pub cells_scroll: ScrollHandle,
    pub alts_scroll: ScrollHandle,
    pub focus: FocusHandle,
    pub eyedropper: Option<bool>,
    pub pan: bool,
    _subscriptions: Vec<Subscription>,
}
impl Studio {
    pub(crate) fn new(
        profile: Option<std::path::PathBuf>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let dictionary =
            cx.new(|cx| InputState::new(win, cx).placeholder("输入允许出现的字符，自动去重"));
        let hint =
            cx.new(|cx| InputState::new(win, cx).placeholder("关键词空格分开，或用 ? 表示未知字"));
        let number = cx.new(|cx| InputState::new(win, cx));
        let (ai, on_address) = crate::assist::Assist::new(profile, win, cx);
        let subscriptions = vec![
            on_address,
            cx.subscribe(&hint, |s, _, event, cx| {
                if matches!(event, InputEvent::Change)
                    && (s.answers.is_some() || s.solving.is_some())
                {
                    s.invalidate();
                    cx.notify()
                }
            }),
            cx.subscribe(&dictionary, |s, input, event, cx| {
                if matches!(event, InputEvent::Change) {
                    s.opts.custom = input.read(cx).value().to_string();
                    if s.opts.alphabet == "custom" {
                        s.invalidate();
                        cx.notify()
                    }
                }
            }),
            cx.subscribe_in(&number, win, |s, input, event, win, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                    && let Some(f) = s.editing.take()
                {
                    let text = input.read(cx).value();
                    if let Ok(n) = text.trim().parse::<f32>()
                        && n.is_finite()
                    {
                        s.set_field(f, n)
                    } else {
                        s.warn("数值无效，已保留原值")
                    }
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        s.focus.focus(win, cx)
                    }
                    cx.notify();
                }
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(win, cx);
        Self {
            key_demo: None,
            ai,
            doc: None,
            view: View::default(),
            opts: Options::default(),
            row: 0,
            fonts: app::fonts(),
            font: 0,
            status: "载入中…".into(),
            error: false,
            auto: false,
            link_size: true,
            busy: false,
            solving: None,
            advanced: false,
            help: false,
            report: None,
            answers: None,
            show_answers: false,
            hint,
            progress: None,
            selected: vec![],
            cursor: 0,
            number,
            dictionary,
            editing: None,
            cells_scroll: ScrollHandle::new(),
            alts_scroll: ScrollHandle::new(),
            focus,
            eyedropper: None,
            pan: false,
            _subscriptions: subscriptions,
        }
    }

    pub fn announce(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.error = false;
    }
    pub fn warn(&mut self, msg: impl Into<String>) {
        self.status = msg.into();
        self.error = true;
    }
    pub fn invalidate(&mut self) {
        self.ai.reset();
        if let Some(stop) = self.solving.take() {
            stop.store(true, Ordering::Relaxed)
        }
        self.report = None;
        self.answers = None;
        self.show_answers = false;
        self.progress = None;
        self.selected.clear();
        self.cursor = 0;
        self.announce("参数已更新，点「一键求解」重新计算");
    }
    pub fn load(&mut self, src: Source, win: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.focus.focus(win, cx);
        if self.solving.is_some() {
            self.invalidate()
        }
        self.ai.cancel();
        self.busy = true;
        self.announce("正在读取原始像素并定位字格…");
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { app::read(src) });
        cx.spawn_in(win, async move |this, cx| {
            let result = task.await;
            let _ = cx.update(|win, cx| {
                let _ = this.update(cx, |s, cx| {
                    s.busy = false;
                    match result {
                        Ok(doc) => {
                            if let Some(old) = s.doc.take() {
                                let _ = win.drop_image(old.preview);
                            }
                            let ex = doc.example;
                            s.doc = Some(doc);
                            s.ai.open = false;
                            s.ai.context
                                .update(cx, |v, cx| v.set_value(String::new(), win, cx));
                            s.hint
                                .update(cx, |v, cx| v.set_value(String::new(), win, cx));
                            if ex {
                                s.font = 0
                            }
                            let custom = s.opts.custom.clone();
                            s.opts = Options {
                                custom,
                                alphabet: s.opts.alphabet.clone(),
                                ..Default::default()
                            };
                            s.view = View::default();
                            s.pan = false;
                            s.eyedropper = None;
                            s.advanced = false;
                            s.help = false;
                            s.reset_rows();
                        }
                        Err(e) => s.warn(e),
                    }
                    cx.notify();
                });
            });
        })
        .detach();
    }
    pub fn open(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(p) = app::pick()
        {
            self.load(p, win, cx)
        }
    }
    pub fn reset_rows(&mut self) {
        self.invalidate();
        self.row = 0;
        self.eyedropper = None;
        if let Some(d) = &self.doc {
            self.opts.rows = d.layout.rows.clone();
            self.opts.grid = d.layout.grid;
            self.opts.size = d.layout.size;
            self.opts.explorer = d.layout.explorer;
            if d.layout.strip && !d.layout.explorer && self.opts.rows.len() > 1 {
                for r in &mut self.opts.rows {
                    r.set_size(r.pitch);
                }
            }
            self.opts.dx = 0.;
            self.opts.dy = 0.;
            let example = d.example;
            self.auto = !self.opts.rows.is_empty();
            self.view.fit = if self.auto && !example {
                Fit::Tiles
            } else {
                Fit::Full
            };
            if !self.auto {
                self.announce("请框住一行文字。英文或编号可点上方快捷按钮")
            } else if d.layout.explorer {
                self.announce(format!(
                    "已定位 {} 个名称  ·  只选取名称列  ·  使用「自动」或「文件名」逐行求解",
                    self.opts.rows.len()
                ))
            } else if d.layout.strip && d.layout.rows.len() > 1 {
                self.announce(format!(
                    "检测到 {} 行文字 · 一键求解将逐行核对字数、字号和网格",
                    self.opts.rows.len()
                ))
            } else if d.layout.strip {
                self.announce(format!(
                    "检测到单行马赛克，按等宽初估 {} 字。一键求解会复核字宽",
                    self.total()
                ))
            } else if example {
                self.announce("点「一键求解」试算示例，或直接拖入自己的图片")
            } else {
                self.announce(format!(
                    "找到 {} 行，共 {} 格。请检查选框与文字是否对齐",
                    self.opts.rows.len(),
                    self.total()
                ))
            }
        }
    }
    pub fn total(&self) -> usize {
        self.opts.rows.iter().map(|r| r.count).sum()
    }
    pub fn choose(&mut self, key: Choice, i: usize) {
        if matches!(key, Choice::Alphabet) && ALPHABETS[i].0 == "apikey" {
            if self.busy || self.solving.is_some() || self.key_demo.is_some() {
                return;
            }
            match crate::key_demo::Practice::new(32, 6) {
                Ok(practice) => self.key_demo = Some(practice),
                Err(e) => self.warn(e),
            }
            return;
        }
        self.invalidate();
        self.eyedropper = None;
        match key {
            Choice::Typeface => self.font = i,
            Choice::Alphabet => self.opts.alphabet = ALPHABETS[i].0.into(),
            Choice::Mode => self.opts.mode = MODES[i].1,
            Choice::Tone => {
                self.opts.tone = TONES[i].0.into();
                if self.opts.tone == "manual" {
                    self.announce("分别点击「底色」和「字色」，然后在图上取色")
                }
            }
        }
    }
    pub fn add_font(&mut self) {
        match app::add_font() {
            Ok(Some(f)) => {
                self.fonts.push(f);
                self.choose(Choice::Typeface, self.fonts.len() - 1);
                self.announce("已为本次会话载入字体")
            }
            Ok(None) => (),
            Err(e) => self.warn(e),
        }
    }
    pub fn set_grid(&mut self, block: u32) {
        if let Some(d) = &self.doc {
            self.opts.grid = layout::grid(&d.image, &self.opts.rows, block);
            if block == 0 && self.opts.grid.block == 1 {
                self.announce("未发现稳定的方格周期。可手动调整块宽，1 表示逐像素匹配")
            }
        }
    }
    pub fn field(&self, f: Field) -> f32 {
        let r = self.opts.rows.get(self.row).copied().unwrap_or(Row {
            sizing: None,
            x: 0.,
            y: 0.,
            side: 1.,
            pitch: 1.,
            count: 0,
        });
        let o = &self.opts;
        match f {
            Field::Count => r.count as f32,
            Field::Size => r.font_size(o.size),
            Field::Block => o.grid.block as f32,
            Field::Ox => o.grid.ox as f32,
            Field::Oy => o.grid.oy as f32,
            Field::Dx => o.dx,
            Field::Dy => o.dy,
            Field::Pitch => r.pitch,
            Field::X => r.x,
            Field::Y => r.y,
            Field::Height => r.side,
        }
    }
    pub fn set_field(&mut self, f: Field, n: f32) {
        if !n.is_finite() {
            return;
        }
        if f == Field::Count {
            let Some(&old) = self.opts.rows.get(self.row) else {
                return;
            };
            let count = n.round().clamp(1., 64.) as usize;
            if count == old.count {
                return;
            }
            if self.total() - old.count + count > layout::MAX_CELLS {
                self.warn("调整后超过 512 字，请减少字数或选区");
                return;
            }
            let row = old.with_count(count, self.opts.size, self.link_size);
            if !self.doc.as_ref().is_some_and(|d| row.valid(&d.image)) {
                self.warn("字距过小或超出原图，已保留原字数和字号");
                return;
            }
            self.invalidate();
            self.opts.rows[self.row] = row;
            let size = row.font_size(self.opts.size);
            if self.opts.rows.len() == 1 {
                self.opts.size = size;
            }
            self.announce(format!(
                "第 {} 行  ·  {} 字  ·  字距 {:.1} px  ·  字号 {:.1} px",
                self.row + 1,
                count,
                row.pitch,
                size
            ));
            return;
        }
        self.invalidate();
        let o = &mut self.opts;
        let int = n.round() as u32;
        match f {
            Field::Size => {
                if o.rows.len() <= 1 {
                    o.size = n.clamp(5., 220.);
                }
                if let Some(r) = o.rows.get_mut(self.row) {
                    r.set_size(n);
                }
            }
            Field::Block => self.set_grid(int.clamp(1, 64)),
            Field::Ox => o.grid.ox = (n.round() as i32).rem_euclid(o.grid.block as i32) as u32,
            Field::Oy => o.grid.oy = (n.round() as i32).rem_euclid(o.grid.block as i32) as u32,
            Field::Dx => o.dx = n.clamp(-100., 100.),
            Field::Dy => o.dy = n.clamp(-100., 100.),
            _ => {
                let Some(r) = o.rows.get_mut(self.row) else {
                    return;
                };
                self.auto = false;
                let old = *r;
                match f {
                    Field::Pitch => r.pitch = n,
                    Field::X => r.x = n,
                    Field::Y => r.y = n,
                    Field::Height => r.side = n,
                    _ => (),
                }
                if !self.doc.as_ref().is_some_and(|d| r.valid(&d.image)) {
                    *r = old;
                    self.warn("字格超出原图或间距过小");
                }
            }
        }
    }
    pub fn edit(&mut self, f: Field, window: &mut Window, cx: &mut Context<Self>) {
        let val = self.field(f);
        let t = format!("{val:.2}");
        self.editing = Some(f);
        self.number.update(cx, |s, cx| {
            s.set_value(
                t.trim_end_matches('0').trim_end_matches('.').to_string(),
                window,
                cx,
            );
            s.focus(window, cx);
            s.select_all(window, cx);
        });
        cx.notify();
    }
    pub fn remove_row(&mut self, i: usize) {
        if i >= self.opts.rows.len() {
            return;
        }
        self.invalidate();
        self.opts.rows.remove(i);
        self.row = self.row.min(self.opts.rows.len().saturating_sub(1));
        self.auto = self.auto
            && !self.opts.rows.is_empty()
            && self.doc.as_ref().is_some_and(|d| d.layout.strip);
        if self.opts.rows.is_empty() {
            self.announce("拖动框选一行文字，按 Shift 可追加行")
        }
    }
    pub fn start_drag(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(w, cx);
        let m = self.view.map.get();
        if self.doc.is_none() || m.z <= 0. || self.busy {
            return;
        }
        if let Some(bg) = self.eyedropper.take() {
            let (x, y) = m.local(e.position);
            if x >= 0.
                && y >= 0.
                && let Some(p) = self
                    .doc
                    .as_ref()
                    .unwrap()
                    .image
                    .get_pixel_checked(x as u32, y as u32)
            {
                if bg {
                    self.opts.bg = p.0
                } else {
                    self.opts.fg = p.0
                }
                self.invalidate();
                self.announce("已读取原图颜色")
            } else {
                self.warn("请在图片内部取色")
            }
            cx.notify();
            return;
        }
        self.view.drag = Some(Drag {
            start: e.position,
            end: e.position,
            pan: self.pan || e.button == MouseButton::Right,
            append: e.modifiers.shift,
            map: m,
        });
        cx.notify()
    }
    pub fn end_drag(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.view.motion(e.position);
        let Some(d) = self.view.drag.take() else {
            return;
        };
        cx.notify();
        if d.pan {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let (a, b) = d.map.local(d.start);
        let (c, h) = d.map.local(d.end);
        let (w, ht) = doc.image.dimensions();
        let left = a.min(c).round().clamp(0., w as f32);
        let right = a.max(c).round().clamp(0., w as f32);
        let top = b.min(h).round().clamp(0., ht as f32);
        let bot = b.max(h).round().clamp(0., ht as f32);
        let width = right - left;
        let height = bot - top;
        if width < 5. || height < 5. {
            if let Some(rep) = self
                .report
                .as_ref()
                .filter(|r| !r.native_centers.is_empty())
            {
                let mut offset = 0;
                for row in &self.opts.rows {
                    if (h - 0.5 - row.y).abs() <= row.side * 0.5
                        && let Some((k, _)) = rep.native_centers[offset..offset + row.count]
                            .iter()
                            .enumerate()
                            .map(|(i, x)| (i, (c - 0.5 - x).abs()))
                            .filter(|(i, d)| {
                                *d <= rep
                                    .native_widths
                                    .get(offset + *i)
                                    .copied()
                                    .unwrap_or(row.pitch)
                                    * 0.5
                            })
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                    {
                        self.move_to(offset + k);
                        break;
                    }
                    offset += row.count;
                }
                return;
            }
            let mut off = 0;
            for r in &self.opts.rows {
                let j = ((c - 0.5 - r.x) / r.pitch).round();
                if (h - 0.5 - r.y).abs() <= r.side * 0.5 && j >= 0. && j < r.count as f32 {
                    self.move_to(off + j as usize);
                    break;
                }
                off += r.count;
            }
            return;
        }
        let n = ((width / height).round() as usize).clamp(1, 64);
        let pitch = width / n as f32;
        let mut r = Row {
            sizing: None,
            x: left + pitch * 0.5 - 0.5,
            y: top + height * 0.5 - 0.5,
            pitch,
            side: height,
            count: n,
        };
        if !r.valid(&doc.image) {
            self.warn("选区过小");
            return;
        }
        if !d.append {
            self.opts.rows.clear()
        }
        if self.opts.rows.len() >= 16 || self.total() + n > crate::layout::MAX_CELLS {
            self.warn("最多同时处理 16 行、512 个字符");
            return;
        }
        self.invalidate();
        self.auto = false;
        self.opts.explorer = false;
        if self.opts.rows.is_empty() {
            self.opts.size = (height * 0.94).clamp(5., 220.);
            self.opts.dx = 0.;
            self.opts.dy = 0.;
        } else {
            r.set_size(height * 0.94);
        }
        self.opts.rows.push(r);
        self.opts
            .rows
            .sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        self.row = self
            .opts
            .rows
            .iter()
            .position(|p| p.x == r.x && p.y == r.y)
            .unwrap_or(0);
        self.view.fit = Fit::Custom(
            (d.map.mx - d.map.x) / d.map.z,
            (d.map.my - d.map.y) / d.map.z,
            d.map.z,
        );
        self.announce("已框选，请校对字数和字号。按住 Shift 继续框选下一行");
        self.set_grid(0);
    }
    pub fn move_to(&mut self, index: usize) {
        self.cursor = index.min(self.total().saturating_sub(1));
        let mut at = 0;
        for (i, r) in self.opts.rows.iter().enumerate() {
            at += r.count;
            if self.cursor < at {
                self.row = i;
                break;
            }
        }
        let position = if self.has_messages() {
            self.cursor.saturating_sub(self.line_range(self.row).start)
        } else {
            self.cursor
        };
        self.cells_scroll.scroll_to_item(position);
        self.alts_scroll.scroll_to_item(0);
    }
    pub fn solve(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.run(false, win, cx)
    }
    pub fn pick_idea(&mut self, index: usize) {
        if self.solving.is_some() {
            return;
        }
        let Some(results) = &self.answers else { return };
        let Some(choice) = results.ideas.get(index) else {
            return;
        };
        let fit = &results.fits[choice.fit];
        let info = results.summary();
        self.font = fit.face;
        self.opts = fit.opts.clone();
        self.report = Some(fit.report.clone());
        self.selected = choice.text.chars().collect();
        let start = fit.report.cells.iter().position(|c| c.weak).unwrap_or(0);
        let weak = fit.report.cells.iter().filter(|c| c.weak).count();
        self.move_to(start);
        self.announce(format!("{info}   ·   {weak} 格建议复核"));
    }
    pub fn raw(&mut self) {
        if let Some(rep) = &self.report {
            self.selected = rep.text().chars().collect();
            self.announce("已切换为当前参数的逐字首选，点击整句候选可恢复");
        }
    }
    pub fn run(&mut self, auto_font: bool, win: &mut Window, cx: &mut Context<Self>) {
        self.submit(auto_font, false, None, win, cx)
    }
    pub fn automatic(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.submit(true, true, None, win, cx)
    }
    pub(crate) fn submit(
        &mut self,
        auto_font: bool,
        smart: bool,
        ai_cfg: Option<crate::ai::Config>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        if self.solving.is_some() {
            self.invalidate();
            self.announce("已停止匹配");
            cx.notify();
            return;
        }
        if let Some(f) = self.editing.take() {
            if let Ok(n) = self.number.read(cx).value().trim().parse::<f32>()
                && n.is_finite()
            {
                self.set_field(f, n)
            } else {
                self.warn("数值无效，请检查输入");
                cx.notify();
                return;
            }
        }
        let Some(doc) = &self.doc else { return };
        let mut fonts: Vec<_> = self
            .fonts
            .iter()
            .cloned()
            .enumerate()
            .filter(|(i, _)| auto_font || *i == self.font)
            .collect();
        fonts.sort_by_key(|(i, _)| *i != self.font);
        if fonts.is_empty() {
            self.warn("请先添加字体");
            return;
        }
        self.ai.reset();
        self.ai.pending = ai_cfg.is_some();
        if !self.ai.pending {
            self.ai.open = false
        }
        let im = doc.image.clone();
        let strip = doc.layout.strip && self.auto;
        self.focus.focus(win, cx);
        self.eyedropper = None;
        let mut opts = self.opts.clone();
        if smart && strip {
            // Recover only the original bands still in the selection. Removing
            // one chat row should never restore it on the next solve.
            for row in &mut opts.rows {
                if row.count_set() {
                    continue;
                }
                if let Some(orig) = doc
                    .layout
                    .rows
                    .iter()
                    .filter(|p| p.y == row.y)
                    .min_by(|a, b| (a.x - row.x).abs().total_cmp(&(b.x - row.x).abs()))
                {
                    *row = *orig
                }
            }
            if opts.rows.len() == 1 && doc.layout.rows.len() > 1 && !opts.explorer {
                opts.grid = layout::grid(&doc.image, &opts.rows, 0);
                opts.size = opts.rows[0].font_size(opts.rows[0].pitch);
            }
        }
        if let [row] = opts.rows.as_slice() {
            opts.size = row.font_size(opts.size);
        }
        // For a hand-drawn line the initial count assumes square glyphs.
        // Let explicit Latin modes re-segment that line on the smart path.
        let strip = strip
            || (!self.auto
                && matches!(
                    opts.alphabet.as_str(),
                    "english" | "latin" | "id" | "all" | "mixed" | "zh_en" | "filename"
                ));
        opts.custom = self.dictionary.read(cx).value().to_string();
        let stop = Arc::new(AtomicBool::new(false));
        self.solving = Some(stop.clone());
        self.help = false;
        if smart {
            let hint = self.hint.read(cx).value().to_string();
            let progress = Arc::new(AtomicUsize::new(0));
            self.progress = Some(progress.clone());
            self.announce("正在试算字体、字号、块宽与采样方式…");
            cx.notify();
            let marker = stop.clone();
            let work = cx.background_executor().spawn(async move {
                search::run(&im, &opts, &fonts, strip, &hint, &stop, &progress)
            });
            let ticking = marker.clone();
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(170))
                        .await;
                    if ticking.load(Ordering::Relaxed) {
                        break;
                    }
                    let active = this
                        .update(cx, |s, cx| {
                            let go = s.solving.as_ref().is_some_and(|p| Arc::ptr_eq(p, &ticking));
                            if go {
                                cx.notify()
                            }
                            go
                        })
                        .unwrap_or(false);
                    if !active {
                        break;
                    }
                }
            })
            .detach();
            cx.spawn(async move |this, cx| {
                let result = work.await;
                let _ = this.update(cx, |s, cx| {
                    if marker.load(Ordering::Relaxed) {
                        return;
                    }
                    s.progress = None;
                    s.solving = None;
                    s.ai.pending = false;
                    match result {
                        Ok(results) => {
                            s.answers = Some(results);
                            s.show_answers = true;
                            s.pick_idea(0);
                            if let Some(cfg) = ai_cfg {
                                s.send_ai(cfg, cx)
                            }
                        }
                        Err(e) => s.warn(e),
                    }
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        self.announce(if auto_font {
            "正在比较字体，按「停止匹配」可取消…"
        } else {
            "正在逐字比对…"
        });
        cx.notify();
        let marker = stop.clone();
        let task = cx
            .background_executor()
            .spawn(async move { app::compare(&im, &opts, &fonts, &stop) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if marker.load(Ordering::Relaxed) {
                    return;
                }
                s.solving = None;
                match result {
                    Ok(app::MatchResult {
                        report: rep,
                        face,
                        compared,
                    }) => {
                        s.answers = None;
                        s.show_answers = false;
                        s.font = face;
                        s.selected = rep.text().chars().collect();
                        s.move_to(rep.cells.iter().position(|c| c.weak).unwrap_or(0));
                        let uncertain = rep.cells.iter().filter(|c| c.weak).count();
                        let info = if auto_font {
                            format!("试配 {compared} 种字体  ·  ")
                        } else {
                            String::new()
                        };
                        s.announce(format!(
                            "{info}比对 {} 个字符  ·  {} ms  ·  {} 格建议复核{}",
                            rep.tested,
                            rep.ms,
                            uncertain,
                            if rep.skipped > 0 {
                                format!("  ·  字体缺 {} 字", rep.skipped)
                            } else {
                                String::new()
                            }
                        ));
                        s.report = Some(rep)
                    }
                    Err(e) => s.warn(e),
                }
                cx.notify()
            });
        })
        .detach()
    }

    pub fn has_messages(&self) -> bool {
        self.answers
            .as_ref()
            .is_some_and(|a| !a.messages.is_empty())
    }
    pub fn line_range(&self, i: usize) -> std::ops::Range<usize> {
        let start = self
            .opts
            .rows
            .iter()
            .take(i)
            .map(|r| r.count)
            .sum::<usize>();
        start..(start + self.opts.rows.get(i).map_or(0, |r| r.count))
    }
    pub fn line_text(&self, i: usize) -> String {
        self.selected
            .get(self.line_range(i))
            .unwrap_or_default()
            .iter()
            .collect()
    }
    pub fn formatted(&self, text: &str) -> String {
        if !self.has_messages() {
            return text.to_owned();
        }
        let mut it = text.chars();
        self.opts
            .rows
            .iter()
            .map(|r| it.by_ref().take(r.count).collect::<String>())
            .collect::<Vec<_>>()
            .join("\r\n")
    }
    pub fn copy_row(&mut self, i: usize) {
        let text = self.line_text(i);
        if text.is_empty() {
            return;
        }
        match app::copy(text) {
            Ok(_) => self.announce(format!("已复制第 {} 行", i + 1)),
            Err(e) => self.warn(e),
        }
    }
    pub fn choose_line(&mut self, i: usize, rank: Option<usize>) {
        let Some(message) = self.answers.as_ref().and_then(|a| a.messages.get(i)) else {
            return;
        };
        let range = self.line_range(i);
        let replacement: Vec<char> = if let Some(j) = rank {
            let Some(idea) = message.ideas.get(j) else {
                return;
            };
            idea.text.chars().collect()
        } else {
            let Some(rep) = &self.report else { return };
            rep.text()
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect()
        };
        if range.len() != replacement.len() || range.end > self.selected.len() {
            return;
        }
        self.selected[range.clone()].copy_from_slice(&replacement);
        self.move_to(range.start);
        self.announce(format!("已更新第 {} 行，其他行保持原样", i + 1));
    }
    pub fn display_grids(&self) -> Vec<layout::Grid> {
        if let Some(results) = self.answers.as_ref().filter(|a| !a.messages.is_empty()) {
            return results.messages.iter().map(|m| m.opts.grid).collect();
        }
        if self.auto
            && self.view.grid
            && !self.opts.explorer
            && self.opts.rows.len() > 1
            && let Some(d) = self.doc.as_ref().filter(|d| d.layout.strip)
        {
            return self
                .opts
                .rows
                .iter()
                .map(|r| layout::grid(&d.image, &[*r], 0))
                .collect();
        }
        vec![self.opts.grid; self.opts.rows.len()]
    }
    pub fn copy(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        match app::copy(self.formatted(&self.selected.iter().collect::<String>())) {
            Ok(_) => self.announce("已复制当前文字"),
            Err(e) => self.warn(e),
        }
    }
    pub fn record_text(&self) -> Option<String> {
        let rep = self.report.as_ref()?;
        let size_label = |o: &Options| match o.rows.as_slice() {
            [row] => format!("{:.2} px", row.font_size(o.size)),
            _ => "分行设置".to_string(),
        };
        let mut s = if self.has_messages() {
            format!(
                "LovelyPic · 逐行匹配记录\r\n{}\r\n\r\n",
                self.formatted(&self.selected.iter().collect::<String>())
            )
        } else {
            format!(
                "LovelyPic · 字形匹配记录\r\n{}\r\n\r\n字体 {}   字号 {}   网格 {} px   原点 ({}, {})   {}\r\n",
                self.selected.iter().collect::<String>(),
                self.fonts[self.font].name,
                size_label(&self.opts),
                self.opts.grid.block,
                self.opts.grid.ox,
                self.opts.grid.oy,
                MODES.iter().find(|a| a.1 == self.opts.mode).unwrap().0
            )
        };
        if !rep.native_centers.is_empty() && !self.has_messages() {
            s.push_str(&format!(
                "字形渲染  Windows 小字号   各字中心 X {:?}\r\n",
                rep.native_centers
            ))
        }
        if !self.has_messages() {
            s.push_str(&format!(
                "文字偏移 ({:.2}, {:.2})   字符集 {}   比对 {} 字   位置细调 {}\r\n",
                self.opts.dx,
                self.opts.dy,
                ALPHABETS
                    .iter()
                    .find(|a| a.0 == self.opts.alphabet)
                    .map_or("自定义", |a| a.1),
                rep.tested,
                if self.opts.refine { "开" } else { "关" }
            ));
        }
        for (i, (row, [bg, fg])) in self.opts.rows.iter().zip(&rep.colors).enumerate() {
            let hex = |p: &[u8; 3]| format!("#{:02X}{:02X}{:02X}", p[0], p[1], p[2]);
            s.push_str(&format!("第 {} 行   {} 字   首字中心 ({:.2}, {:.2})   间距 {:.2}   框高 {:.2}   字号 {:.2} px   底色 {}   字色 {}\r\n",i+1,row.count,row.x,row.y,row.pitch,row.side,row.font_size(self.opts.size),hex(bg),hex(fg)));
        }
        if let Some(set) = &self.answers {
            s.push_str(&format!(
                "\r\n一键求解  {}\r\n按字形与上下文共同排序，字形误差单独列出。\r\n",
                set.summary()
            ));
            for (i, m) in set.messages.iter().enumerate() {
                let g = m.opts.grid;
                let mode = MODES.iter().find(|v| v.1 == m.opts.mode).unwrap().0;
                s.push_str(&format!(
                    "\r\n第 {} 行   {}    {} {:.1} px   {} px 块   原点 ({}, {})   {}\r\n",
                    i + 1,
                    self.line_text(i),
                    self.fonts[m.face].name,
                    m.opts.size,
                    g.block,
                    g.ox,
                    g.oy,
                    mode
                ));
                for (j, a) in m.ideas.iter().enumerate() {
                    s.push_str(&format!(
                        "  {}. {}   字形误差 {:.4}   {}\r\n",
                        j + 1,
                        a.text,
                        a.error,
                        a.evidence
                    ))
                }
            }
            for (i, item) in set
                .ideas
                .iter()
                .enumerate()
                .filter(|_| set.messages.is_empty())
            {
                let fit = &set.fits[item.fit];
                let mode = MODES.iter().find(|a| a.1 == fit.opts.mode).unwrap().0;
                let grade = if i == 0 {
                    "首选"
                } else if item.weaker_than(&set.ideas[0]) {
                    "弱备选"
                } else {
                    "备选"
                };
                s.push_str(&format!("{}. [{}] {}    字形误差 {:.4}    {}    调整 {} 字\r\n   {}   字号 {}   块宽 {}   {}   逐字首选 {}\r\n",
                    i+1,grade,item.text,item.error,item.evidence,item.changes,self.fonts[fit.face].name,size_label(&fit.opts),fit.opts.grid.block,mode,fit.report.text()));
            }
        }
        if let Some(res) = &self.ai.results {
            s.push_str(&format!(
                "\r\nAI 辅助  {}  ·  本地已检查字数与逐字候选\r\n",
                res.model
            ));
            for (i, a) in res.batch.answers.iter().enumerate() {
                s.push_str(&format!(
                    "{}. {}   字形误差 {:.4}   {}\r\n",
                    i + 1,
                    self.formatted(&a.text),
                    a.rms,
                    a.reason
                ));
            }
        }
        s.push_str("\r\n误差越低，当前条件下越相似。* 表示建议复核，? 表示样本不足。\r\n\r\n");
        for (i, cell) in rep.cells.iter().enumerate() {
            s.push_str(&format!(
                "{:02} {}{}   {} 点    {}\r\n",
                i + 1,
                self.selected[i],
                if cell.weak { "*" } else { " " },
                cell.samples,
                cell.top
                    .iter()
                    .map(|c| format!("{} {:.4}", c.ch, c.error))
                    .collect::<Vec<_>>()
                    .join("   ")
            ));
        }
        Some(s)
    }
    pub fn export(&mut self) {
        let Some(s) = self.record_text() else { return };
        match app::save(&s, "LovelyPic-马赛克候选.txt") {
            Ok(true) => self.announce("已导出候选记录"),
            Ok(false) => (),
            Err(e) => self.warn(e),
        }
    }
}
