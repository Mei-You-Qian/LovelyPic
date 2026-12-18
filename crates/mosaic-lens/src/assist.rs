use crate::{
    ai::{self, Config},
    preferences,
    solver::{Options, Report},
    studio::Studio,
};
use gpui_kit::{component::input::InputState, *};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub struct Suggestions {
    pub batch: ai::Batch,
    pub model: String,
    pub source: Report,
    pub opts: Options,
    pub face: usize,
}
pub struct Assist {
    pub open: bool,
    pub form: bool,
    pub address: Entity<InputState>,
    pub key: Entity<InputState>,
    pub model: Entity<InputState>,
    pub context: Entity<InputState>,
    pub exact: bool,
    pub remember: bool,
    pub pending: bool,
    pub network: Option<Arc<AtomicBool>>,
    pub results: Option<Suggestions>,
    pub note: String,
    last_address: String,
    settings: Result<std::path::PathBuf, String>,
}
impl Drop for Assist {
    fn drop(&mut self) {
        self.cancel()
    }
}
impl Assist {
    pub fn new(
        profile: Option<std::path::PathBuf>,
        w: &mut Window,
        cx: &mut Context<Studio>,
    ) -> (Self, Subscription) {
        let settings = preferences::location(profile);
        let stored = settings.clone().and_then(|p| preferences::read(&p));
        let msg = stored.as_ref().err().cloned().unwrap_or_default();
        let f = stored.unwrap_or_default();
        let address = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("https://…/v1")
                .default_value(f.address.clone())
        });
        let key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder("本地无鉴权模型可留空")
                .default_value(f.key.clone())
        });
        let model = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("请输入模型 ID")
                .default_value(f.model)
        });
        let context =
            cx.new(|cx| InputState::new(w, cx).placeholder("例如题材、场景或可能的关键词"));
        let sub = cx.observe_in(&address, w, |s, input, w, cx| {
            let text = input.read(cx).value().to_string();
            if s.ai.last_address != text {
                s.ai.clear_key(w, cx);
                s.ai.last_address = text;
                cx.notify()
            }
        });
        (
            Self {
                open: false,
                form: true,
                address,
                key,
                model,
                context,
                exact: f.exact,
                remember: !f.key.is_empty(),
                pending: false,
                network: None,
                results: None,
                note: msg,
                last_address: f.address,
                settings,
            },
            sub,
        )
    }
    pub fn clear_key(&mut self, w: &mut Window, cx: &mut Context<Studio>) {
        // Also replace empty inputs, so Undo can't restore the previous endpoint's token.
        let had_key = !self.key.read(cx).value().is_empty();
        self.key = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder("本地无鉴权模型可留空")
        });
        if had_key {
            self.note = "地址已变更，已清空本次使用的 Key".into()
        }
        self.remember = false;
    }
    pub fn editing(&self, w: &Window, cx: &App) -> bool {
        [&self.address, &self.key, &self.model, &self.context]
            .iter()
            .any(|e| e.focus_handle(cx).is_focused(w))
    }
    pub fn cancel(&mut self) {
        if let Some(flag) = self.network.take() {
            flag.store(true, Ordering::Relaxed)
        }
        self.pending = false;
    }
    pub fn reset(&mut self) {
        self.cancel();
        self.results = None;
        self.form = true;
    }
    pub fn config(&self, cx: &App) -> Result<Config, String> {
        if self.address.read(cx).value().as_str() != self.last_address.as_str() {
            return Err("地址刚刚变更，请核对地址和 Key 后重试".into());
        }
        Config::new(
            &self.address.read(cx).value(),
            &self.key.read(cx).value(),
            &self.model.read(cx).value(),
            self.exact,
        )
    }
    pub fn target(&self, cx: &App) -> String {
        ai::endpoint(&self.address.read(cx).value(), self.exact)
            .map(|s| s.to_string())
            .unwrap_or_default()
    }
}

impl Studio {
    pub fn save_ai(&mut self, cx: &mut Context<Self>) {
        let result = self.ai.config(cx).and_then(|c| {
            preferences::save(
                &self.ai.settings.clone()?,
                &self.ai.address.read(cx).value(),
                self.ai.exact,
                &c,
                self.ai.remember,
            )
        });
        match result {
            Ok(()) => {
                self.ai.note = if self.ai.remember && !self.ai.key.read(cx).value().is_empty() {
                    "已保存设置，Key 已用当前 Windows 账户加密".into()
                } else {
                    "已保存地址和模型，未保存 Key".into()
                };
                self.announce(self.ai.note.clone())
            }
            Err(e) => {
                self.ai.note = e.clone();
                self.warn(e)
            }
        }
    }
    pub fn forget_ai(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self
            .ai
            .settings
            .clone()
            .and_then(|p| preferences::clear(&p))
        {
            self.warn(e);
            return;
        }
        self.ai.clear_key(w, cx);
        for field in [&self.ai.address, &self.ai.model, &self.ai.context] {
            field.update(cx, |v, cx| v.set_value(String::new(), w, cx));
        }
        self.ai.exact = false;
        self.ai.remember = false;
        self.ai.note = "已清除连接设置和本机保存的 Key".into();
        self.announce(self.ai.note.clone());
    }
    pub fn ai_action(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.ai.network.is_some() || self.ai.pending {
            if self.ai.pending {
                self.invalidate()
            } else {
                self.ai.cancel()
            }
            self.announce("已取消 AI 辅助");
            return;
        }
        if self.busy || self.solving.is_some() {
            return;
        }
        let config = match self.ai.config(cx) {
            Ok(c) => c,
            Err(e) => {
                self.ai.note = e.clone();
                self.warn(e);
                return;
            }
        };
        if self.ai.context.read(cx).value().chars().count()
            + self.hint.read(cx).value().chars().count()
            > 1499
        {
            self.warn("请将上下文线索缩短到 1499 字以内");
            return;
        }
        self.focus.focus(w, cx);
        self.ai.note.clear();
        if self.report.is_none() {
            self.submit(true, true, Some(config), w, cx);
        } else {
            self.send_ai(config, cx)
        }
    }
    pub fn send_ai(&mut self, cfg: Config, cx: &mut Context<Self>) {
        self.ai.pending = false;
        let Some(source) = self.report.clone() else {
            return;
        };
        let opts = self.opts.clone();
        let face = self.font;
        let lines = opts.rows.iter().map(|r| r.count).collect::<Vec<_>>();
        let ctx = format!(
            "{}\n{}",
            self.hint.read(cx).value(),
            self.ai.context.read(cx).value()
        )
        .trim()
        .to_string();
        let stop = Arc::new(AtomicBool::new(false));
        self.ai.network = Some(stop.clone());
        self.announce(format!(
            "已提交 {} 格候选 · 正在等待模型",
            source.cells.len()
        ));
        let marker = stop.clone();
        let task = cx.background_executor().spawn(async move {
            ai::run(&cfg, &source, &lines, &ctx, &stop).map(|batch| Suggestions {
                batch,
                model: cfg.model,
                source,
                opts,
                face,
            })
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |s, cx| {
                if marker.load(Ordering::Relaxed) {
                    return;
                }
                s.ai.network = None;
                match result {
                    Ok(v) => {
                        s.ai.results = Some(v);
                        s.ai.form = false;
                        s.ai.open = true;
                        s.help = false;
                        s.choose_ai(0);
                    }
                    Err(e) => {
                        s.ai.form = true;
                        s.ai.note = e.clone();
                        s.warn(e)
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn choose_ai(&mut self, index: usize) {
        let Some(set) = &self.ai.results else { return };
        let Some(item) = set.batch.answers.get(index) else {
            return;
        };
        let status = format!(
            "AI 候选 {} / {}  ·  {}  ·  过滤 {} 项无效或重复输出",
            index + 1,
            set.batch.answers.len(),
            set.model,
            set.batch.rejected
        );
        self.font = set.face;
        self.opts = set.opts.clone();
        self.report = Some(set.source.clone());
        self.selected = item.text.chars().collect();
        let cursor = set
            .source
            .cells
            .iter()
            .zip(&self.selected)
            .position(|(c, &ch)| c.top.first().is_some_and(|a| a.ch != ch))
            .unwrap_or(0);
        self.move_to(cursor);
        self.announce(status);
    }
}
