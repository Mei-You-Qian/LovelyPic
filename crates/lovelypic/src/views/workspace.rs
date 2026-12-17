use std::time::Duration;

use gpui::base::ElementExt as _;
use gpui::component::dock::{
    BasePanel, DockArea, DockAreaState, DockEvent, DockPlacement, DockSkin, DockState, Panel,
    PanelControl, PanelEvent, PanelId, PanelInfo, PanelState, PanelStyle, TabGroup, panel_handle,
    register_panel,
};
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, MouseButton, Render,
    Task, TestSupportExt as _, WeakEntity, Window, div, px, size, uniform_list,
};

use super::{canvas::CanvasView, easy_mode::EasyModeView, expert_mode::ExpertInspectorView};
use crate::app::LovelyPicApp;
use crate::components::{ButtonVariant, compact_button, evidence_text};
use crate::i18n::{Lang, tr};
use crate::state::{AppStore, ToolRailTab};
use crate::theme::{ThemeColors, mono_font};

const VERSION: usize = 1;
const PANELS: [(&str, &str, &str); 6] = [
    ("canvas", "画布", "Canvas"),
    ("tools", "图片工具", "Image tools"),
    ("inspector", "取证", "Forensics"),
    ("hex", "十六进制", "HEX"),
    ("scanlines", "扫描线", "Scanlines"),
    ("extracted", "提取结果", "Extracted"),
];

fn tabs(names: &[&str]) -> PanelState {
    PanelState {
        panel_name: "TabPanel".into(),
        children: names.iter().map(|&name| PanelState::new(name)).collect(),
        info: PanelInfo::tabs(0),
    }
}

fn default_layout() -> DockAreaState {
    DockAreaState {
        version: Some(VERSION),
        center: tabs(&["canvas"]),
        left_dock: Some(DockState::new(
            tabs(&["tools"]),
            DockPlacement::Left,
            px(284.),
            true,
        )),
        right_dock: Some(DockState::new(
            tabs(&["inspector"]),
            DockPlacement::Right,
            px(316.),
            true,
        )),
        bottom_dock: Some(DockState::new(
            tabs(&["hex", "scanlines", "extracted"]),
            DockPlacement::Bottom,
            px(212.),
            true,
        )),
    }
}

/// A layout may move panels between regions, but must not instantiate a view twice.
fn valid_layout(layout: &DockAreaState) -> bool {
    fn collect<'a>(node: &'a PanelState, names: &mut Vec<&'a str>) -> bool {
        match &node.info {
            PanelInfo::Panel(_) => {
                names.push(&node.panel_name);
                node.children.is_empty()
            }
            PanelInfo::Tabs { active_index } => {
                *active_index < node.children.len()
                    && node
                        .children
                        .iter()
                        .all(|c| matches!(c.info, PanelInfo::Panel(_)) && collect(c, names))
            }
            PanelInfo::Stack { sizes, axis } => {
                *axis < 2
                    && sizes.iter().all(|n| *n >= px(0.))
                    && node.children.iter().all(|c| collect(c, names))
            }
        }
    }
    let mut names = Vec::new();
    if layout.version != Some(VERSION) || !collect(&layout.center, &mut names) || names.is_empty() {
        return false;
    }
    for (dock, placement) in [
        (&layout.left_dock, DockPlacement::Left),
        (&layout.right_dock, DockPlacement::Right),
        (&layout.bottom_dock, DockPlacement::Bottom),
    ] {
        if let Some(dock) = dock {
            if dock.placement() != placement
                || dock.size() < px(0.)
                || !collect(dock.panel(), &mut names)
            {
                return false;
            }
        }
    }
    names.len() == PANELS.len() && PANELS.iter().all(|(name, _, _)| names.contains(name))
}

pub(crate) struct Workspace {
    pub area: Entity<DockArea>,
    panels: Vec<Entity<WorkspacePanel>>,
    save: Option<Task<()>>,
}

impl Workspace {
    pub fn new(
        store: Entity<AppStore>,
        canvas: Entity<CanvasView>,
        tools: Entity<EasyModeView>,
        inspector: Entity<ExpertInspectorView>,
        window: &mut Window,
        cx: &mut Context<LovelyPicApp>,
    ) -> Self {
        let panels = PANELS
            .iter()
            .map(|&(name, zh, en)| {
                let panel = cx.new(|cx| {
                    cx.observe(&store, |_, _, cx| cx.notify()).detach();
                    WorkspacePanel {
                        name,
                        zh,
                        en,
                        store: store.clone(),
                        canvas: canvas.clone(),
                        tools: tools.clone(),
                        inspector: inspector.clone(),
                        focus: cx.focus_handle(),
                        group: None,
                        hex_columns: 16,
                    }
                });
                let weak = panel.downgrade();
                register_panel(cx, name, move |_, _, _| {
                    panel_handle(weak.upgrade().expect("workspace owns registered panels"))
                });
                panel
            })
            .collect();
        let area = cx.new(|cx| {
            let skin = DockSkin::new(cx);
            // The skin notifies its owning area, which is still being constructed.
            let ready = skin.clone();
            cx.defer(move |cx| ready.set_panel_style(PanelStyle::TabBar, cx));
            DockArea::new("lovelypic-workspace", Some(VERSION), window, cx).with_renderer(skin)
        });
        let layout = store
            .read(cx)
            .prefs
            .dock
            .layout
            .clone()
            .and_then(|json| serde_json::from_value(json).ok())
            .filter(valid_layout)
            .unwrap_or_else(default_layout);
        area.update(cx, |area, cx| {
            area.set_center_min_size(size(px(440.), px(280.)), cx);
            if area.load(layout, window, cx).is_err() {
                let _ = area.load(default_layout(), window, cx);
            }
        });
        cx.subscribe(&area, |app, area, event, cx| {
            if !matches!(event, DockEvent::LayoutChanged) {
                return;
            }
            let Some(workspace) = &mut app.workspace else {
                return;
            };
            let state = area.read(cx).dump(cx);
            if !valid_layout(&state) {
                return;
            }
            let Ok(json) = serde_json::to_value(&state) else {
                return;
            };
            app.store
                .update(cx, |store, _| store.prefs.dock.layout = Some(json));
            workspace.save = Some(cx.spawn(async |app, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(240))
                    .await;
                let _ = app.update(cx, |app, cx| app.store.read(cx).persist_prefs());
            }));
        })
        .detach();
        Self {
            area,
            panels,
            save: None,
        }
    }

    pub fn reset(&self, window: &mut Window, cx: &mut App) {
        self.area.update(cx, |area, cx| {
            let _ = area.load(default_layout(), window, cx);
        });
    }

    pub fn reveal(&self, tab: ToolRailTab, window: &mut Window, cx: &mut App) {
        let name = match tab {
            ToolRailTab::AiDetect | ToolRailTab::Forensics | ToolRailTab::Repair => "inspector",
            _ => "tools",
        };
        let Some(panel) = self.panels.iter().find(|p| p.read(cx).name == name) else {
            return;
        };
        let id = PanelId::from(panel.entity_id());
        self.area.update(cx, |area, cx| {
            if area.is_zoomed() {
                area.set_zoomed_out(window, cx);
            }
            for placement in [
                DockPlacement::Left,
                DockPlacement::Right,
                DockPlacement::Bottom,
            ] {
                if !area.is_dock_open(placement)
                    && area
                        .layout(placement)
                        .is_some_and(|tree| tree.panels().any(|p| p == id))
                {
                    area.toggle_dock(placement, window, cx);
                }
            }
            area.select_panel(id, window, cx);
        });
    }
}

struct WorkspacePanel {
    name: &'static str,
    zh: &'static str,
    en: &'static str,
    store: Entity<AppStore>,
    canvas: Entity<CanvasView>,
    tools: Entity<EasyModeView>,
    inspector: Entity<ExpertInspectorView>,
    focus: FocusHandle,
    group: Option<WeakEntity<TabGroup>>,
    hex_columns: usize,
}

impl EventEmitter<PanelEvent> for WorkspacePanel {}

impl Focusable for WorkspacePanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for WorkspacePanel {
    fn panel_name(&self) -> &'static str {
        self.name
    }
    fn closable(&self, _: &App) -> bool {
        false
    }
    fn on_added_to(&mut self, group: WeakEntity<TabGroup>, _: &mut Window, _: &mut Context<Self>) {
        self.group = Some(group);
    }
}

impl Panel for WorkspacePanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = tr(self.store.read(cx).prefs.lang, self.zh, self.en);
        let group = self.group.clone();
        div()
            .id(format!("dock-tab-{}", self.name))
            .role(gpui::Role::Tab)
            .aria_label(title)
            .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                if ev.click_count == 2 {
                    if let Some(group) = &group {
                        let _ = group.update(cx, |group, cx| group.toggle_zoom(window, cx));
                    }
                }
            })
            .child(title)
            .test_support()
    }
    fn zoom_control(&self, _: &App) -> Option<PanelControl> {
        Some(PanelControl::Toolbar)
    }
}

impl Render for WorkspacePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = self.store.read(cx);
        let theme = store.prefs.theme_colors();
        let lang = store.prefs.lang;
        let body = match self.name {
            "canvas" => self.canvas.clone().into_any_element(),
            "tools" => self.tools.clone().into_any_element(),
            "inspector" => self.inspector.clone().into_any_element(),
            "hex" => self.hex(lang, &theme, cx),
            "scanlines" => self.scanlines(lang, &theme, cx),
            _ => self.extracted(lang, &theme, cx),
        };
        div()
            .id(format!("dock-{}", self.name))
            .size_full()
            .overflow_hidden()
            .bg(theme.card_bg)
            .text_color(theme.text_primary)
            .child(body)
            .test_support()
    }
}

impl WorkspacePanel {
    fn hex(&self, lang: Lang, theme: &ThemeColors, cx: &mut Context<Self>) -> AnyElement {
        let Some(tab) = self.store.read(cx).active_tab() else {
            return div().into_any_element();
        };
        let index = tab
            .selected_chunk_id
            .and_then(|id| tab.doc.chunk_index_by_id(id))
            .or_else(|| tab.doc.chunks.iter().position(|c| !c.data.is_empty()))
            .unwrap_or(0);
        let Some(chunk) = tab.doc.chunks.get(index) else {
            return div()
                .p_3()
                .child(tr(lang, "没有可查看的 PNG 块", "No PNG chunks"))
                .into_any_element();
        };
        let len = chunk.data.len();
        let kind = chunk.chunk_type.display_string();
        let theme = *theme;
        let columns = self.hex_columns;
        let panel = cx.entity().downgrade();
        let list = uniform_list(
            ("dock-hex-rows", chunk.id.0),
            len.div_ceil(columns),
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(chunk) = this
                    .store
                    .read(cx)
                    .active_tab()
                    .and_then(|t| t.doc.chunks.get(index))
                else {
                    return Vec::new();
                };
                range
                    .filter_map(|row| {
                        let off = row * columns;
                        let bytes = chunk.data.get(off..(off + columns).min(chunk.data.len()))?;
                        let hex = bytes
                            .iter()
                            .map(|b| format!("{b:02X}"))
                            .collect::<Vec<_>>()
                            .join(" ");
                        let ascii = bytes
                            .iter()
                            .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
                            .collect::<String>();
                        Some(
                            div()
                                .id(("dock-offset", off))
                                .flex()
                                .items_center()
                                .h(px(24.))
                                .gap_3()
                                .px_2()
                                .hover(move |s| s.bg(theme.surface_hover))
                                .child(
                                    div()
                                        .cursor_pointer()
                                        .text_color(theme.accent)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                this.store.update(cx, |s, cx| {
                                                    s.open_chunk_hex_at(index, off);
                                                    cx.notify();
                                                });
                                            }),
                                        )
                                        .child(format!("{off:08X}")),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .child(evidence_text(("dock-bytes", off), hex, &theme)),
                                )
                                .child(
                                    div()
                                        .id(("dock-ascii-column", off))
                                        .w(px(7. * columns as f32))
                                        .flex_shrink_0()
                                        .text_color(theme.teal)
                                        .child(evidence_text(("dock-ascii", off), ascii, &theme))
                                        .test_support(),
                                ),
                        )
                    })
                    .collect()
            }),
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .font(mono_font())
            .text_size(px(11.))
            .on_prepaint(move |bounds, window, _| {
                // Reserve room for the offset, gaps, hex pairs and ASCII in a narrow dock.
                let width = f32::from(bounds.size.width);
                let next = [16, 8, 4, 2]
                    .into_iter()
                    .find(|&n| width >= 94. + 27. * n as f32)
                    .unwrap_or(1);
                if next != columns && width > 0. {
                    window.on_next_frame(move |_, cx| {
                        let _ = panel.update(cx, |panel, cx| {
                            panel.hex_columns = next;
                            cx.notify();
                        });
                    });
                }
            })
            .child(
                div()
                    .px_2()
                    .py_1()
                    .text_color(theme.text_secondary)
                    .child(format!(
                        "{kind} · {len} B · {}",
                        tr(lang, "点击偏移量编辑", "Click an offset to edit")
                    )),
            )
            .child(list.flex_1().min_h_0().w_full())
            .into_any_element()
    }

    fn scanlines(&self, lang: Lang, theme: &ThemeColors, cx: &mut Context<Self>) -> AnyElement {
        let count = self
            .store
            .read(cx)
            .active_tab()
            .and_then(|t| t.mod_decode.as_ref())
            .map_or(0, |d| d.raw_scanline_filters.len());
        let theme = *theme;
        let list = uniform_list(
            "dock-filter-rows",
            count,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                let Some(decoded) = this
                    .store
                    .read(cx)
                    .active_tab()
                    .and_then(|t| t.mod_decode.as_ref())
                else {
                    return Vec::new();
                };
                range
                    .filter_map(|i| {
                        let byte = *decoded.raw_scanline_filters.get(i)?;
                        let filter = ["None", "Sub", "Up", "Average", "Paeth"]
                            .get(byte as usize)
                            .copied()
                            .unwrap_or("?");
                        Some(
                            div()
                                .id(("dock-filter", i))
                                .h(px(26.))
                                .px_3()
                                .cursor_pointer()
                                .hover(move |s| s.bg(theme.surface_hover))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.store.update(cx, |store, cx| {
                                        store.prefs.scanline_selected_row = Some(i);
                                        store.open_scanline_modal();
                                        cx.notify();
                                    });
                                }))
                                .child(format!("#{i:06}   0x{byte:02X}   {filter}"))
                                .test_support(),
                        )
                    })
                    .collect()
            }),
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .text_xs()
            .child(
                div()
                    .px_3()
                    .py_1()
                    .text_color(theme.text_secondary)
                    .child(match lang {
                        Lang::Zh => format!("{count} 行 · 点击行号在扫描线工作台查看"),
                        Lang::En => {
                            format!("{count} rows · Click a row to inspect it in the workbench")
                        }
                    }),
            )
            .child(list.flex_1().min_h_0().font(mono_font()).w_full())
            .into_any_element()
    }

    fn extracted(&self, lang: Lang, theme: &ThemeColors, cx: &mut Context<Self>) -> AnyElement {
        let run = compact_button(
            "dock-deep-search",
            tr(lang, "深度搜索", "Deep search"),
            ButtonVariant::SoftAccent,
            false,
            theme,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.store.update(cx, |s, cx| {
                s.open_rail_tab(ToolRailTab::Forensics);
                cx.notify();
            });
            this.inspector
                .update(cx, |view, cx| view.run_deep_search_action(cx));
        }))
        .test_support();
        let report = self
            .store
            .read(cx)
            .active_tab()
            .and_then(|t| t.deep_search_cache.as_ref())
            .map(|cache| cache.report.clone());
        let count = report.as_ref().map_or(0, |r| r.findings.len());
        let theme = *theme;
        div()
            .flex()
            .flex_col()
            .size_full()
            .text_xs()
            .child(
                div()
                    .px_2()
                    .py_1()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(run)
                    .child(format!(
                        "{count} {}",
                        tr(
                            lang,
                            "条线索 · 点击标题定位",
                            "findings · Click a title to locate"
                        )
                    )),
            )
            .when_some(report, |el, report| {
                el.child(
                    uniform_list(
                        "dock-findings",
                        count,
                        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|i| {
                                    let hit = &report.findings[i];
                                    let source = report.clone();
                                    let title =
                                        tr(lang, &hit.headline_zh, &hit.headline_en).to_string();
                                    let preview = if hit.preview_text.is_empty() {
                                        tr(lang, &hit.explain_zh, &hit.explain_en).to_string()
                                    } else {
                                        hit.preview_text.clone()
                                    };
                                    div()
                                        .id(("dock-hit", i))
                                        .px_2()
                                        .h(px(48.))
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .cursor_pointer()
                                                .truncate()
                                                .text_color(theme.accent)
                                                .on_mouse_down(
                                                    MouseButton::Left,
                                                    cx.listener(move |this, _, _, cx| {
                                                        this.store.update(cx, |s, cx| {
                                                            s.open_rail_tab(ToolRailTab::Forensics);
                                                            cx.notify();
                                                        });
                                                        this.inspector.update(cx, |v, cx| {
                                                            v.toggle_finding_spotlight(
                                                                &source.findings[i],
                                                                cx,
                                                            )
                                                        });
                                                    }),
                                                )
                                                .child(title),
                                        )
                                        .child(div().truncate().font(mono_font()).child(
                                            evidence_text(("dock-preview", i), preview, &theme),
                                        ))
                                })
                                .collect()
                        }),
                    )
                    .flex_1()
                    .min_h_0()
                    .w_full(),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_roundtrips_and_rejects_lost_or_duplicate_views() {
        let json = serde_json::to_value(default_layout()).unwrap();
        let mut layout: DockAreaState = serde_json::from_value(json).unwrap();
        assert!(valid_layout(&layout));
        layout.center.children[0].panel_name = "tools".into();
        assert!(!valid_layout(&layout));
        layout.center = tabs(&["canvas"]);
        layout.bottom_dock = None;
        assert!(!valid_layout(&layout));
    }
}
