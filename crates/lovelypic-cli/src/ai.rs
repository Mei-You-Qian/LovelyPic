//! Offline ONNX AI-model scoring and heatmap export for scripts and AI agents.
//!
//! Uses the same runtime, models, preprocessing and fusion as the desktop app; models and
//! the ONNX Runtime DLL are the ones downloaded there (or a custom directory through
//! `LOVELY_PIC_MODELS_DIR` / `--data-dir`).

use crate::load::load;
use crate::{write_file, Options};
use lovelypic_ai::{
    cached_runnable_presets, is_runtime_installed, is_yunet_cached, models_root_dir, preset_meta,
    raw_ensemble_to_core_report, run_balanced_ensemble_inference, runtime_dll_path, AiModelPreset,
    InferenceBackend, InferenceOptions, BUILTIN_PRESETS, RECOMMENDED_ENSEMBLE_PRESETS,
};
use lovelypic_core::encode_rgba_to_png_bytes;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Instant;

/// The command entry point. `Options` has already validated the option names.
pub fn ai(options: &Options) -> Result<Value, String> {
    let zh = options.chinese();
    if let Some(dir) = options.get("data-dir") {
        lovelypic_ai::set_data_dir_override(std::path::PathBuf::from(dir));
    }
    let files = options.images()?;
    let heatmap = options.get("heatmap");
    if heatmap.is_some() && files.len() != 1 {
        return Err(if zh {
            "--heatmap 只能和一张图片一起使用".into()
        } else {
            "--heatmap works with exactly one image".into()
        });
    }

    let options_infer = InferenceOptions {
        backend: parse_backend(options.get("backend"), zh)?,
        custom_ai_logit_index: 0,
        tta: options.has("tta"),
    };
    let presets = select_presets(options, zh)?;
    let missing_runtime = !is_runtime_installed();
    if missing_runtime {
        return Err(format!(
            "{} {}\n{}",
            if zh {
                "ONNX 运行库未安装："
            } else {
                "ONNX Runtime DLL is not installed:"
            },
            runtime_dll_path().display(),
            if zh {
                "请先在桌面版「AI 模型」中下载运行库和模型，或设置 LOVELY_PIC_MODELS_DIR 指向已安装目录。"
            } else {
                "Download the runtime and a model in the desktop app's AI Models panel, or set LOVELY_PIC_MODELS_DIR to an installed models directory."
            }
        ));
    }

    let mut results = Vec::new();
    for path in files {
        let started = Instant::now();
        let image = load(Path::new(path))?;
        let raw = run_balanced_ensemble_inference(
            &image.rgba,
            &presets,
            None,
            options_infer,
            is_yunet_cached(),
            |_, _, _| {},
        )?;
        let ensemble = raw_ensemble_to_core_report(&raw);
        let mut report = crate::commands::analyze(&image, path);
        lovelypic_core::fuse_authenticity_ensemble(&mut report, ensemble.clone());

        let mut heatmap_file = None;
        if let Some(out) = heatmap {
            let overlay = lovelypic_core::render_neural_local_overlay(&image.rgba, &ensemble);
            let png = encode_rgba_to_png_bytes(&overlay).map_err(|e| e.to_string())?;
            write_file(out, &png)?;
            heatmap_file = Some(out.to_string());
        }

        let models: Vec<Value> = ensemble
            .model_entries
            .iter()
            .map(|m| {
                json!({
                    "model_id": m.model_id,
                    "model_name": m.model_name,
                    "specialty": m.specialty.label_zh().to_string(),
                    "specialty_id": format!("{:?}", m.specialty),
                    "global_ai_prob": m.global_ai_prob,
                    "face_max_prob": m.face_max_prob,
                    "local_max_prob": m.local_max_prob,
                    "background_median_prob": m.background_median_prob,
                    "local_vs_bg_delta": m.local_vs_bg_delta,
                    "effective_prob": m.effective_prob,
                    "three_class": m.three_class,
                    "verdict_zh": m.verdict_zh,
                    "verdict_en": m.verdict_en,
                    "inference_ms": m.inference_ms,
                })
            })
            .collect();

        results.push(json!({
            "file": path,
            "width": image.rgba.width,
            "height": image.rgba.height,
            "backend": options_infer.backend.label(),
            "tta": options_infer.tta,
            "models": models,
            "ensemble": ensemble,
            "authenticity": {
                "verdict_zh": report.verdict.label_zh(),
                "verdict_en": report.verdict.label_en(),
                "risk_score": report.overall_risk_score,
                "summary_zh": report.summary_zh,
                "summary_en": report.summary_en,
                "ai_verdict_zh": report.ai_report.verdict.label_zh(),
                "ai_verdict_en": report.ai_report.verdict.label_en(),
                "evidence": report.ai_report.evidence,
                "detected_tools": report.ai_report.detected_tools,
                "contradictions": report.contradictions,
            },
            "heatmap": heatmap_file,
            "elapsed_ms": started.elapsed().as_millis(),
        }));
    }

    let payload = if results.len() == 1 {
        results.remove(0)
    } else {
        json!({"images": results})
    };
    let mut payload = payload;
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "runtime".into(),
            json!({
                "dll": runtime_dll_path().display().to_string(),
                "models_dir": models_root_dir().display().to_string(),
            }),
        );
    }
    Ok(payload)
}

fn parse_backend(value: Option<&str>, zh: bool) -> Result<InferenceBackend, String> {
    match value.map(str::to_ascii_lowercase).as_deref() {
        None | Some("") | Some("auto") => Ok(InferenceBackend::Auto),
        Some("cpu") => Ok(InferenceBackend::Cpu),
        Some("cuda") => Ok(InferenceBackend::Cuda),
        Some("directml" | "dml") => Ok(InferenceBackend::DirectMl),
        Some(other) => Err(if zh {
            format!("未知后端 `{other}`；可用 auto、cpu、cuda、directml")
        } else {
            format!("Unknown backend `{other}`; use auto, cpu, cuda or directml")
        }),
    }
}

fn select_presets(options: &Options, zh: bool) -> Result<Vec<AiModelPreset>, String> {
    let installed = cached_runnable_presets(None);
    let requested: Vec<AiModelPreset> = if let Some(model) = options.get("model") {
        let mut list = Vec::new();
        for raw in model.split(',') {
            let name = raw.trim().to_ascii_lowercase();
            if name.is_empty() {
                continue;
            }
            if name == "all" {
                list.extend(installed.iter().copied());
            } else if name == "recommended" {
                list.extend(
                    RECOMMENDED_ENSEMBLE_PRESETS
                        .iter()
                        .copied()
                        .filter(|p| installed.contains(p)),
                );
            } else if let Some(preset) = BUILTIN_PRESETS
                .iter()
                .copied()
                .find(|p| preset_meta(*p).id.eq_ignore_ascii_case(&name))
            {
                list.push(preset);
            } else {
                let ids = BUILTIN_PRESETS
                    .iter()
                    .map(|p| preset_meta(*p).id)
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(if zh {
                    format!("未知模型 `{raw}`；可用：{ids}")
                } else {
                    format!("Unknown model `{raw}`; available: {ids}")
                });
            }
        }
        list
    } else if options.has("all") {
        installed.clone()
    } else if options.has("recommended") {
        RECOMMENDED_ENSEMBLE_PRESETS
            .iter()
            .copied()
            .filter(|p| installed.contains(p))
            .collect()
    } else if installed.is_empty() {
        Vec::new()
    } else {
        let recommended: Vec<AiModelPreset> = RECOMMENDED_ENSEMBLE_PRESETS
            .iter()
            .copied()
            .filter(|p| installed.contains(p))
            .collect();
        if recommended.is_empty() {
            installed.clone()
        } else {
            recommended
        }
    };

    let mut unique = Vec::new();
    for preset in requested {
        if !unique.contains(&preset) {
            unique.push(preset);
        }
    }
    // Only presets whose model file exists can run; report which requested ones are missing.
    let runnable: Vec<AiModelPreset> = unique
        .iter()
        .copied()
        .filter(|p| installed.contains(p))
        .collect();
    if runnable.is_empty() {
        let expected = models_root_dir();
        let wanted: Vec<&str> = unique.iter().map(|p| preset_meta(*p).id).collect();
        return Err(if zh {
            format!(
                "所选模型未安装：{}。模型目录：{}（请先在桌面版中下载模型，或设置 LOVELY_PIC_MODELS_DIR）。",
                if wanted.is_empty() { "（无可用模型）".to_string() } else { wanted.join(", ") },
                expected.display()
            )
        } else {
            format!(
                "Requested models are not installed: {}. Models directory: {} (download them in the desktop app, or set LOVELY_PIC_MODELS_DIR).",
                if wanted.is_empty() { "(none available)".to_string() } else { wanted.join(", ") },
                expected.display()
            )
        });
    }
    Ok(runnable)
}
