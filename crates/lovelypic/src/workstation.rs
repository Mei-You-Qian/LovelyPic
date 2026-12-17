//! Optional Lovely Forensic Workstation bridge (`--features workstation`).
//!
//! Connects LovelyPic to the local Workstation bus via `lovely-ws-gpui`, handles
//! inbound `theme.sync`, `evidence.open`, `view.jump`, and `case.closing`, and
//! pushes structured stego findings, QR payloads, authenticity reports, and flags
//! back to the active case.

use std::path::{Path, PathBuf};

use gpui::{App, Context, Window};
use lovely_ws_gpui::{WorkstationConfig, WorkstationEvent, WorkstationGlobal};
use lovely_ws_proto::{
    ArtifactKind, ArtifactPush, CaseClosingAck, FindingPush, FlagPush, HashScope, JumpLocator,
    Severity, ThemeId,
};
use lovelypic_core::{
    AuthenticityVerdict, ChannelView, DeepSearchTarget, export_authenticity_report_json,
    hex_encode, sha256,
};
use serde_json::json;

use crate::app::LovelyPicApp;
use crate::components::ToastLevel;
use crate::i18n::Lang;
use crate::state::{CanvasOverlayMode, DocumentTab, ExpertInspectorTab, ToolRailTab, WorkspaceMode};
use crate::theme::ThemeMode;

const TOOL_ID: &str = "lovelypic";
const TOOL_NAME: &str = "LovelyPic";

/// Initializes the background workstation transport and registers `WorkstationGlobal`.
pub fn init(cx: &mut App, session_id: Option<String>) {
    let data_dir = crate::data_paths::DataSet::Settings
        .path()
        .parent()
        .map(|p| p.display().to_string());
    let mut config = WorkstationConfig::new(TOOL_ID, env!("CARGO_PKG_VERSION"))
        .with_tool_name(TOOL_NAME)
        .with_capabilities(vec![
            "evidence.open".to_string(),
            "view.jump".to_string(),
            "theme.sync".to_string(),
            "mode.sync".to_string(),
            "case.closing".to_string(),
            "finding.push".to_string(),
            "flag.push".to_string(),
            "artifact.push".to_string(),
        ])
        .with_session_id(session_id)
        .with_auto_connect(true);
    if let Some(dir) = data_dir {
        config = config.with_data_dir(dir);
    }
    let _ = lovely_ws_gpui::init_with_config(cx, config);
}

/// Cleanly shuts down the workstation transport thread on window close.
pub fn shutdown(cx: &mut App) {
    WorkstationGlobal::shutdown(cx);
}

/// Returns `true` when LovelyPic is actively connected to a Workstation session.
pub fn is_connected(cx: &App) -> bool {
    WorkstationGlobal::try_hub(cx).is_some_and(|hub| hub.read(cx).is_connected())
}

/// Returns the compact badge label rendered in the topbar when connected.
pub fn connected_badge_text(cx: &App, lang: Lang) -> Option<String> {
    let hub = WorkstationGlobal::try_hub(cx)?;
    let state = hub.read(cx);
    if !state.is_connected() {
        return None;
    }
    let case_label = state
        .current_case_title()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| state.current_case().filter(|s| !s.trim().is_empty()));
    let prefix = match lang {
        Lang::Zh => "工作台",
        Lang::En => "Workstation",
    };
    Some(match case_label {
        Some(title) => format!("{prefix} · {}", truncate_badge(title, 18)),
        None => match lang {
            Lang::Zh => format!("{prefix} · 已连接"),
            Lang::En => format!("{prefix} · Connected"),
        },
    })
}

fn truncate_badge(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// Maps any canonical Workstation theme ID into LovelyPic's Light / Dark mode.
pub fn map_theme_mode(theme: ThemeId) -> ThemeMode {
    if theme.is_dark() {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    }
}

/// Parses a Workstation locale string into LovelyPic's `Lang`.
pub fn parse_locale(locale: &str) -> Option<Lang> {
    let lower = locale.trim().to_ascii_lowercase();
    if lower.starts_with("zh") || lower == "cn" {
        Some(Lang::Zh)
    } else if lower.starts_with("en") {
        Some(Lang::En)
    } else {
        None
    }
}

/// Parses a `JumpLocator::Pic.mode` value.
pub fn parse_workspace_mode(mode: &str) -> Option<WorkspaceMode> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "easy" | "studio" => Some(WorkspaceMode::Easy),
        "expert" | "lab" => Some(WorkspaceMode::Expert),
        _ => None,
    }
}

/// Parses a `JumpLocator::Pic.inspector` value into an optional legacy inspector tab and V2 rail tab.
pub fn parse_inspector_target(inspector: &str) -> Option<(Option<ExpertInspectorTab>, ToolRailTab)> {
    match inspector.trim().to_ascii_lowercase().as_str() {
        "struct" | "structured" | "blocks" | "chunks" => {
            Some((Some(ExpertInspectorTab::Structured), ToolRailTab::Blocks))
        }
        "hex" => Some((Some(ExpertInspectorTab::Hex), ToolRailTab::Blocks)),
        "forensics" | "stego" | "deep_search" | "qr" => {
            Some((Some(ExpertInspectorTab::Forensics), ToolRailTab::Forensics))
        }
        "diag" | "diagnostics" | "valid" => {
            Some((Some(ExpertInspectorTab::Diagnostics), ToolRailTab::Repair))
        }
        "repair" | "fix" => Some((Some(ExpertInspectorTab::Repair), ToolRailTab::Repair)),
        "ai" | "authenticity" | "ai_detect" => Some((None, ToolRailTab::AiDetect)),
        "privacy" | "metadata" | "exif" => Some((None, ToolRailTab::Privacy)),
        "palette" => Some((None, ToolRailTab::Palette)),
        "optimize" => Some((None, ToolRailTab::Optimize)),
        _ => None,
    }
}

/// Parses a `JumpLocator::Pic.overlay` value into `CanvasOverlayMode`.
pub fn parse_overlay_mode(overlay: &str) -> Option<CanvasOverlayMode> {
    match overlay.trim().to_ascii_lowercase().as_str() {
        "normal" | "rgba" => Some(CanvasOverlayMode::Normal),
        "filters" | "filter" | "heatmap" => Some(CanvasOverlayMode::FilterHeatmap),
        "bit0" | "r0" => Some(CanvasOverlayMode::BitPlane {
            channel: 0,
            bit: 0,
        }),
        "lsb" => Some(CanvasOverlayMode::LsbHighlight),
        "r" | "red" => Some(CanvasOverlayMode::Channel(ChannelView::Red)),
        "g" | "green" => Some(CanvasOverlayMode::Channel(ChannelView::Green)),
        "b" | "blue" => Some(CanvasOverlayMode::Channel(ChannelView::Blue)),
        "a" | "alpha" => Some(CanvasOverlayMode::Channel(ChannelView::Alpha)),
        _ => None,
    }
}

/// Extracts a common CTF flag token (e.g. `flag{...}`, `ctfshow{...}`) from text, if present.
pub fn extract_flag_candidate(text: &str) -> Option<String> {
    const PREFIXES: &[&str] = &[
        "ctfshow{",
        "picoctf{",
        "dasctf{",
        "nssctf{",
        "buuctf{",
        "flag{",
        "iscc{",
        "sctf{",
        "ctf{",
        "htb{",
        "thm{",
        "qwb{",
    ];
    let lower = text.to_ascii_lowercase();
    let bytes = text.as_bytes();
    for prefix in PREFIXES {
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find(prefix) {
            let start = search_from + rel;
            let body_start = start + prefix.len();
            let valid_boundary = start == 0
                || (!bytes[start - 1].is_ascii_alphanumeric() && bytes[start - 1] != b'_');
            if valid_boundary {
                if let Some(close_rel) = text[body_start..].find('}') {
                    let end = body_start + close_rel + 1;
                    let candidate = &text[start..end];
                    if close_rel > 0 && close_rel <= 256 && !candidate.contains(['\r', '\n']) {
                        return Some(candidate.to_string());
                    }
                }
            }
            search_from = body_start;
        }
    }
    None
}

/// Maps Deep Search finding confidence (`0..=100`) to canonical Workstation `Severity`.
pub fn finding_confidence_severity(confidence: f32) -> Severity {
    if confidence >= 85.0 {
        Severity::High
    } else if confidence >= 60.0 {
        Severity::Medium
    } else {
        Severity::Low
    }
}

/// Maps an 8-pillar `AuthenticityVerdict` to canonical Workstation `Severity`.
pub fn authenticity_verdict_severity(verdict: AuthenticityVerdict) -> Severity {
    match verdict {
        AuthenticityVerdict::TamperedOrContradictory
        | AuthenticityVerdict::AiGeneratedConfirmed => Severity::High,
        AuthenticityVerdict::AiOrSyntheticSuspected | AuthenticityVerdict::EditedOrReencoded => {
            Severity::Medium
        }
        AuthenticityVerdict::Inconclusive | AuthenticityVerdict::InsufficientMetadata => {
            Severity::Low
        }
        AuthenticityVerdict::AuthenticConsistent => Severity::Info,
    }
}

/// Handles an inbound `WorkstationEvent` delivered on the GPUI foreground thread.
pub fn handle_event(
    app: &mut LovelyPicApp,
    event: &WorkstationEvent,
    window: &mut Window,
    cx: &mut Context<LovelyPicApp>,
) {
    match event {
        WorkstationEvent::ConnectionChanged { .. } | WorkstationEvent::ModeSync(_) => {
            app.store.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
        WorkstationEvent::Welcome(welcome) => {
            app.set_theme_mode(map_theme_mode(welcome.theme), window, cx);
            if let Some(lang) = parse_locale(&welcome.locale) {
                app.set_lang(lang, window, cx);
            }
            app.store.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
        WorkstationEvent::ThemeSync(sync) => {
            if sync.source_tool.as_deref() == Some(TOOL_ID) {
                return;
            }
            app.set_theme_mode(map_theme_mode(sync.theme), window, cx);
            if let Some(lang) = sync.locale.as_deref().and_then(parse_locale) {
                app.set_lang(lang, window, cx);
            }
        }
        WorkstationEvent::EvidenceOpen(ev) => {
            if !ev.path.trim().is_empty() {
                open_or_focus_file(app, Path::new(&ev.path), cx);
            }
            if let Some(JumpLocator::Pic {
                file_path,
                mode,
                inspector,
                overlay,
                chunk_index,
            }) = &ev.locator
            {
                if ev.path.trim().is_empty() {
                    if let Some(path) = file_path.as_deref().filter(|p| !p.trim().is_empty()) {
                        open_or_focus_file(app, Path::new(path), cx);
                    }
                }
                apply_pic_locator(
                    app,
                    mode.as_deref(),
                    inspector.as_deref(),
                    overlay.as_deref(),
                    *chunk_index,
                    cx,
                );
            }
            window.activate_window();
            cx.notify();
        }
        WorkstationEvent::ViewJump(jump) => {
            if let JumpLocator::Pic {
                file_path,
                mode,
                inspector,
                overlay,
                chunk_index,
            } = &jump.locator
            {
                if let Some(path) = file_path.as_deref().filter(|p| !p.trim().is_empty()) {
                    open_or_focus_file(app, Path::new(path), cx);
                }
                apply_pic_locator(
                    app,
                    mode.as_deref(),
                    inspector.as_deref(),
                    overlay.as_deref(),
                    *chunk_index,
                    cx,
                );
                if jump.focus_window {
                    window.activate_window();
                }
                cx.notify();
            }
        }
        WorkstationEvent::CaseClosing(closing) => {
            let has_unsaved_changes = app
                .store
                .read(cx)
                .tabs
                .iter()
                .any(|tab| tab.dirty && !tab.is_sample);
            if let Some(hub) = WorkstationGlobal::try_hub(cx) {
                let _ = hub.read(cx).ack_case_closing(CaseClosingAck {
                    case_id: closing.case_id.clone(),
                    tool_id: TOOL_ID.to_string(),
                    ready: true,
                    has_unsaved_changes,
                    active_jobs: 0,
                    message: None,
                });
            }
        }
    }
}

fn open_or_focus_file(app: &mut LovelyPicApp, target: &Path, cx: &mut Context<LovelyPicApp>) {
    let existing_idx = {
        let store = app.store.read(cx);
        let target_canon = std::fs::canonicalize(target).ok();
        store.tabs.iter().position(|tab| {
            tab.file_path.as_ref().is_some_and(|p| {
                p == target
                    || target_canon
                        .as_ref()
                        .is_some_and(|tc| std::fs::canonicalize(p).ok().as_ref() == Some(tc))
            })
        })
    };
    if let Some(idx) = existing_idx {
        app.store.update(cx, |s, cx| {
            s.select_tab(idx);
            s.show_welcome_overlay = false;
            cx.notify();
        });
    } else {
        app.open_files_from_paths(vec![PathBuf::from(target)], cx);
    }
}

fn apply_pic_locator(
    app: &mut LovelyPicApp,
    mode: Option<&str>,
    inspector: Option<&str>,
    overlay: Option<&str>,
    chunk_index: Option<u32>,
    cx: &mut Context<LovelyPicApp>,
) {
    app.store.update(cx, |s, cx| {
        if let Some(ws_mode) = mode.and_then(parse_workspace_mode) {
            s.prefs.workspace_mode = ws_mode;
        }
        if let Some((expert_tab, rail_tab)) = inspector.and_then(parse_inspector_target) {
            if let Some(tab) = expert_tab {
                s.prefs.expert_inspector_tab = tab;
            }
            s.open_rail_tab(rail_tab);
        }
        if let Some(ov) = overlay.and_then(parse_overlay_mode) {
            if let Some(tab) = s.active_tab_mut() {
                tab.overlay_mode = ov;
                tab.mark_dirty_render();
            }
        }
        if let Some(idx) = chunk_index {
            s.open_chunk_hex_at(idx as usize, 0);
        }
        cx.notify();
    });
}

fn tab_source_sha256(tab: &DocumentTab) -> String {
    if let Some(raw) = tab.raw_source_bytes.as_deref() {
        hex_encode(&sha256(raw))
    } else {
        hex_encode(&sha256(&tab.doc.to_bytes()))
    }
}

fn tab_file_path_string(tab: &DocumentTab) -> Option<String> {
    tab.file_path
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
}

fn active_case_id(cx: &App) -> Option<String> {
    WorkstationGlobal::try_hub(cx).and_then(|hub| hub.read(cx).current_case().map(str::to_string))
}

/// Pushes a cached Deep Search finding (and any detected flag candidate) to Workstation.
pub fn push_deep_search_finding(
    app: &mut LovelyPicApp,
    finding_id: u64,
    cx: &mut Context<LovelyPicApp>,
) {
    let Some(hub) = WorkstationGlobal::try_hub(cx) else {
        return;
    };
    if !hub.read(cx).is_connected() {
        show_not_connected_toast(app, cx);
        return;
    }

    let case_id = active_case_id(cx);
    let snapshot = {
        let store = app.store.read(cx);
        let lang = store.prefs.lang;
        let Some(tab) = store.active_tab() else {
            return;
        };
        let Some(finding) = tab
            .deep_search_cache
            .as_ref()
            .and_then(|c| c.report.findings.iter().find(|f| f.id == finding_id))
            .cloned()
        else {
            return;
        };
        let sha = tab_source_sha256(tab);
        let path = tab_file_path_string(tab);
        (lang, tab.title.clone(), sha, path, finding)
    };

    let (lang, tab_title, evidence_sha256, file_path, finding) = snapshot;
    let chunk_index = match &finding.target {
        DeepSearchTarget::ChunkStructure { chunk_indices, .. } => {
            chunk_indices.first().copied().map(|i| i as u32)
        }
        _ => None,
    };
    let locator = JumpLocator::Pic {
        file_path,
        mode: Some("expert".to_string()),
        inspector: Some("forensics".to_string()),
        overlay: None,
        chunk_index,
    };

    let title = match lang {
        Lang::Zh => finding.headline_zh.clone(),
        Lang::En => finding.headline_en.clone(),
    };
    let summary = match lang {
        Lang::Zh => format!(
            "{} · {} — {}",
            finding.where_zh, finding.method_zh, finding.preview_text
        ),
        Lang::En => format!(
            "{} · {} — {}",
            finding.where_en, finding.method_en, finding.preview_text
        ),
    };
    let flag_candidate = finding
        .copy_text
        .as_deref()
        .and_then(extract_flag_candidate)
        .or_else(|| extract_flag_candidate(&finding.preview_text));

    let push_res = hub.read(cx).push_finding(FindingPush {
        id: None,
        case_id: case_id.clone(),
        source_tool: TOOL_ID.to_string(),
        title,
        summary,
        severity: finding_confidence_severity(finding.confidence),
        category: Some(format!("{:?}", finding.category)),
        confidence: Some((finding.confidence / 100.0).clamp(0.0, 1.0)),
        mitre_ids: Vec::new(),
        tags: vec!["stego".to_string(), "deep_search".to_string()],
        evidence_sha256: Some(evidence_sha256.clone()),
        hash_scope: HashScope::FullFile,
        locator: Some(locator.clone()),
        observed_at: None,
        metadata: json!({
            "tab_title": tab_title,
            "finding_id": finding.id,
            "tech_spec": finding.tech_spec,
            "copy_text": finding.copy_text,
            "explain_zh": finding.explain_zh,
            "explain_en": finding.explain_en,
        }),
    });

    let mut pushed_flag = false;
    if push_res.is_ok() {
        if let Some(flag_value) = flag_candidate {
            if hub
                .read(cx)
                .push_flag(FlagPush {
                    id: None,
                    case_id,
                    source_tool: TOOL_ID.to_string(),
                    flag_value,
                    question_id: None,
                    confidence: Some((finding.confidence / 100.0).clamp(0.0, 1.0)),
                    evidence_sha256: Some(evidence_sha256),
                    locator: Some(locator),
                    note: Some(format!("{} · {}", finding.headline_zh, finding.method_zh)),
                    discovered_at: None,
                })
                .is_ok()
            {
                pushed_flag = true;
            }
        }
    }

    report_push_toast(
        app,
        lang,
        push_res,
        if pushed_flag {
            "已推送隐写发现与 Flag 到工作台"
        } else {
            "已推送隐写发现到工作台"
        },
        if pushed_flag {
            "Pushed finding & flag to Workstation"
        } else {
            "Pushed finding to Workstation"
        },
        cx,
    );
}

/// Pushes an explicit flag string to the active Workstation case.
pub fn push_flag(
    app: &mut LovelyPicApp,
    flag: String,
    note: Option<String>,
    chunk_index: Option<u32>,
    cx: &mut Context<LovelyPicApp>,
) {
    let Some(hub) = WorkstationGlobal::try_hub(cx) else {
        return;
    };
    if !hub.read(cx).is_connected() {
        show_not_connected_toast(app, cx);
        return;
    }

    let case_id = active_case_id(cx);
    let (lang, sha, path) = {
        let store = app.store.read(cx);
        let lang = store.prefs.lang;
        let sha = store.active_tab().map(tab_source_sha256);
        let path = store.active_tab().and_then(tab_file_path_string);
        (lang, sha, path)
    };

    let push_res = hub.read(cx).push_flag(FlagPush {
        id: None,
        case_id,
        source_tool: TOOL_ID.to_string(),
        flag_value: flag,
        question_id: None,
        confidence: Some(0.95),
        evidence_sha256: sha,
        locator: Some(JumpLocator::Pic {
            file_path: path,
            mode: Some("expert".to_string()),
            inspector: Some("forensics".to_string()),
            overlay: None,
            chunk_index,
        }),
        note,
        discovered_at: None,
    });

    report_push_toast(
        app,
        lang,
        push_res,
        "已推送 Flag 到工作台",
        "Pushed flag to Workstation",
        cx,
    );
}

/// Pushes a decoded QR code result (as finding + artifact, plus flag if matched) to Workstation.
pub fn push_qr_result(
    app: &mut LovelyPicApp,
    text: Option<String>,
    hex: String,
    method: String,
    decoder: String,
    cx: &mut Context<LovelyPicApp>,
) {
    let Some(hub) = WorkstationGlobal::try_hub(cx) else {
        return;
    };
    if !hub.read(cx).is_connected() {
        show_not_connected_toast(app, cx);
        return;
    }

    let case_id = active_case_id(cx);
    let (lang, tab_title, sha, path) = {
        let store = app.store.read(cx);
        let lang = store.prefs.lang;
        let Some(tab) = store.active_tab() else {
            return;
        };
        (
            lang,
            tab.title.clone(),
            tab_source_sha256(tab),
            tab_file_path_string(tab),
        )
    };

    let locator = JumpLocator::Pic {
        file_path: path,
        mode: Some("expert".to_string()),
        inspector: Some("forensics".to_string()),
        overlay: None,
        chunk_index: None,
    };

    let preview = text
        .clone()
        .unwrap_or_else(|| format!("HEX: {}", truncate_badge(&hex, 128)));
    let summary = format!("{decoder} ({method}) — {preview}");

    let push_res = hub.read(cx).push_finding(FindingPush {
        id: None,
        case_id: case_id.clone(),
        source_tool: TOOL_ID.to_string(),
        title: match lang {
            Lang::Zh => format!("二维码解码 · {tab_title}"),
            Lang::En => format!("QR Decoded · {tab_title}"),
        },
        summary: summary.clone(),
        severity: Severity::Medium,
        category: Some("qr_code".to_string()),
        confidence: Some(1.0),
        mitre_ids: Vec::new(),
        tags: vec!["qr".to_string(), "barcode".to_string()],
        evidence_sha256: Some(sha.clone()),
        hash_scope: HashScope::FullFile,
        locator: Some(locator.clone()),
        observed_at: None,
        metadata: json!({
            "decoder": decoder,
            "method": method,
            "text": text,
            "hex": hex,
        }),
    });

    let mut pushed_flag = false;
    if push_res.is_ok() {
        let _ = hub.read(cx).push_artifact(ArtifactPush {
            id: None,
            case_id: case_id.clone(),
            source_tool: TOOL_ID.to_string(),
            kind: ArtifactKind::Other,
            label: format!("QR Payload · {tab_title}"),
            path: None,
            preview: Some(preview),
            sha256: Some(sha.clone()),
            hash_scope: HashScope::FullFile,
            byte_size: Some((hex.len() / 2) as u64),
            mime_type: Some(
                if text.is_some() {
                    "text/plain"
                } else {
                    "application/octet-stream"
                }
                .to_string(),
            ),
            parent_evidence_id: None,
            locator: Some(locator.clone()),
            collected_at: None,
            metadata: json!({ "decoder": decoder, "method": method }),
        });

        if let Some(flag_value) = text.as_deref().and_then(extract_flag_candidate) {
            if hub
                .read(cx)
                .push_flag(FlagPush {
                    id: None,
                    case_id,
                    source_tool: TOOL_ID.to_string(),
                    flag_value,
                    question_id: None,
                    confidence: Some(1.0),
                    evidence_sha256: Some(sha),
                    locator: Some(locator),
                    note: Some(format!("QR ({decoder} / {method})")),
                    discovered_at: None,
                })
                .is_ok()
            {
                pushed_flag = true;
            }
        }
    }

    report_push_toast(
        app,
        lang,
        push_res,
        if pushed_flag {
            "已推送二维码结果与 Flag 到工作台"
        } else {
            "已推送二维码结果到工作台"
        },
        if pushed_flag {
            "Pushed QR payload & flag to Workstation"
        } else {
            "Pushed QR payload to Workstation"
        },
        cx,
    );
}

/// Pushes the active tab's 8-pillar Authenticity Forensics report (finding + JSON report artifact).
pub fn push_authenticity_report(app: &mut LovelyPicApp, cx: &mut Context<LovelyPicApp>) {
    let Some(hub) = WorkstationGlobal::try_hub(cx) else {
        return;
    };
    if !hub.read(cx).is_connected() {
        show_not_connected_toast(app, cx);
        return;
    }

    let case_id = active_case_id(cx);
    let snapshot = app.store.update(cx, |s, _| {
        let lang = s.prefs.lang;
        let _ = s.ensure_authenticity_report()?;
        let tab = s.active_tab()?;
        let report = tab.authenticity_cache.as_ref()?.report.clone();
        let sha = tab_source_sha256(tab);
        let path = tab_file_path_string(tab);
        Some((lang, tab.title.clone(), sha, path, report))
    });
    let Some((lang, tab_title, sha, path, report)) = snapshot else {
        return;
    };

    let locator = JumpLocator::Pic {
        file_path: path,
        mode: Some("expert".to_string()),
        inspector: Some("authenticity".to_string()),
        overlay: None,
        chunk_index: None,
    };

    let verdict_label = match lang {
        Lang::Zh => report.verdict.label_zh(),
        Lang::En => report.verdict.label_en(),
    };
    let summary = match lang {
        Lang::Zh => report.summary_zh.clone(),
        Lang::En => report.summary_en.clone(),
    };
    let report_json_value = export_authenticity_report_json(&report)
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .unwrap_or_else(|| json!({ "verdict": format!("{:?}", report.verdict) }));

    let push_res = hub.read(cx).push_finding(FindingPush {
        id: None,
        case_id: case_id.clone(),
        source_tool: TOOL_ID.to_string(),
        title: format!("{verdict_label} · {tab_title}"),
        summary: summary.clone(),
        severity: authenticity_verdict_severity(report.verdict),
        category: Some("authenticity_forensics".to_string()),
        confidence: Some((report.overall_risk_score / 100.0).clamp(0.0, 1.0)),
        mitre_ids: Vec::new(),
        tags: vec!["authenticity".to_string(), "image_forensics".to_string()],
        evidence_sha256: Some(sha.clone()),
        hash_scope: HashScope::FullFile,
        locator: Some(locator.clone()),
        observed_at: None,
        metadata: json!({
            "verdict": format!("{:?}", report.verdict),
            "overall_risk_score": report.overall_risk_score,
            "contradiction_count": report.contradictions.len(),
            "pillar_count": report.pillars.len(),
        }),
    });

    if push_res.is_ok() {
        let _ = hub.read(cx).push_artifact(ArtifactPush {
            id: None,
            case_id,
            source_tool: TOOL_ID.to_string(),
            kind: ArtifactKind::Report,
            label: match lang {
                Lang::Zh => format!("图像真实性报告 · {tab_title}"),
                Lang::En => format!("Authenticity Report · {tab_title}"),
            },
            path: None,
            preview: Some(summary),
            sha256: Some(sha),
            hash_scope: HashScope::FullFile,
            byte_size: None,
            mime_type: Some("application/json".to_string()),
            parent_evidence_id: None,
            locator: Some(locator),
            collected_at: None,
            metadata: report_json_value,
        });
    }

    report_push_toast(
        app,
        lang,
        push_res,
        "已推送真实性取证报告到工作台",
        "Pushed authenticity report to Workstation",
        cx,
    );
}

fn show_not_connected_toast(app: &mut LovelyPicApp, cx: &mut Context<LovelyPicApp>) {
    app.store.update(cx, |s, cx| {
        let msg = match s.prefs.lang {
            Lang::Zh => "当前未连接到 Lovely 取证工作台".to_string(),
            Lang::En => "Not connected to Lovely Forensic Workstation".to_string(),
        };
        s.prefs.show_toast(ToastLevel::Warning, msg);
        cx.notify();
    });
}

fn report_push_toast(
    app: &mut LovelyPicApp,
    lang: Lang,
    result: Result<(), lovely_ws_gpui::BridgeError>,
    ok_zh: &str,
    ok_en: &str,
    cx: &mut Context<LovelyPicApp>,
) {
    app.store.update(cx, |s, cx| {
        match result {
            Ok(()) => {
                let msg = match lang {
                    Lang::Zh => ok_zh.to_string(),
                    Lang::En => ok_en.to_string(),
                };
                s.prefs.show_toast(ToastLevel::Success, msg);
            }
            Err(err) => {
                let msg = match lang {
                    Lang::Zh => format!("推送到工作台失败：{err}"),
                    Lang::En => format!("Failed to push to Workstation: {err}"),
                };
                s.prefs.show_toast(ToastLevel::Error, msg);
            }
        }
        cx.notify();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_canonical_workstation_themes_to_light_or_dark() {
        for light in ThemeId::LIGHT_ALL {
            assert_eq!(map_theme_mode(light), ThemeMode::Light);
        }
        for dark in ThemeId::DARK_ALL {
            assert_eq!(map_theme_mode(dark), ThemeMode::Dark);
        }
    }

    #[test]
    fn parses_pic_jump_locator_fields() {
        assert_eq!(parse_workspace_mode("expert"), Some(WorkspaceMode::Expert));
        assert_eq!(parse_workspace_mode("easy"), Some(WorkspaceMode::Easy));
        assert_eq!(
            parse_inspector_target("forensics"),
            Some((Some(ExpertInspectorTab::Forensics), ToolRailTab::Forensics))
        );
        assert_eq!(
            parse_inspector_target("authenticity"),
            Some((None, ToolRailTab::AiDetect))
        );
        assert_eq!(parse_overlay_mode("lsb"), Some(CanvasOverlayMode::LsbHighlight));
        assert_eq!(
            parse_overlay_mode("bit0"),
            Some(CanvasOverlayMode::BitPlane { channel: 0, bit: 0 })
        );
        assert_eq!(parse_locale("zh-CN"), Some(Lang::Zh));
        assert_eq!(parse_locale("en-US"), Some(Lang::En));
    }

    #[test]
    fn extracts_common_ctf_flag_candidates() {
        assert_eq!(
            extract_flag_candidate("LSB payload: flag{stego_png_42} trailing"),
            Some("flag{stego_png_42}".to_string())
        );
        assert_eq!(
            extract_flag_candidate("CTFSHOW{abc-123}"),
            Some("CTFSHOW{abc-123}".to_string())
        );
        assert_eq!(
            extract_flag_candidate("hint NSSCTF{png_chunks_ok} done"),
            Some("NSSCTF{png_chunks_ok}".to_string())
        );
        assert_eq!(extract_flag_candidate("plain text without braces"), None);
        assert_eq!(extract_flag_candidate("flag{}"), None);
    }

    #[test]
    fn maps_verdict_and_confidence_to_severity() {
        assert_eq!(finding_confidence_severity(92.0), Severity::High);
        assert_eq!(finding_confidence_severity(70.0), Severity::Medium);
        assert_eq!(finding_confidence_severity(35.0), Severity::Low);
        assert_eq!(
            authenticity_verdict_severity(AuthenticityVerdict::TamperedOrContradictory),
            Severity::High
        );
        assert_eq!(
            authenticity_verdict_severity(AuthenticityVerdict::AuthenticConsistent),
            Severity::Info
        );
    }
}
