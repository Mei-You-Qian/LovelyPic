//! Conversion of raw ONNX ensemble runs into the core `NeuralEnsembleReport`.

use crate::*;
use lovelypic_core::{
    build_per_model_ensemble_entry, summarize_neural_ensemble, DetectedFaceRegion,
    ModelSpecialty, NeuralEnsembleReport, NeuralTileScore, PerModelEnsembleEntry, ThreeClassProbs,
};

/// Maps an ONNX `AiModelPreset` to its core forensic `ModelSpecialty`.
#[allow(dead_code)]
pub const fn preset_to_model_specialty(preset: AiModelPreset) -> ModelSpecialty {
    match preset {
        AiModelPreset::Frontier2026Fp16 => ModelSpecialty::FrontierModernAi,
        AiModelPreset::DeepfakeV2Int8 => ModelSpecialty::FaceDeepfake,
        AiModelPreset::AiDeepfakeReal3Class => ModelSpecialty::ThreeClassSynthetic,
        AiModelPreset::CommunityForensicsViT => ModelSpecialty::CrossGeneratorForensics,
        AiModelPreset::DistilledInt8 => ModelSpecialty::GeneralLightweight,
        AiModelPreset::SmogyInt8 => ModelSpecialty::LegacyDiffusion,
        AiModelPreset::Custom => ModelSpecialty::Custom,
    }
}

fn clean_unit_prob(p: f32) -> f32 {
    if p.is_finite() {
        p.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn raw_three_class_to_core(tc: crate::RawThreeClassProbs) -> ThreeClassProbs {
    ThreeClassProbs {
        artificial: clean_unit_prob(tc.artificial),
        deepfake: clean_unit_prob(tc.deepfake),
        real: clean_unit_prob(tc.real),
    }
}

/// Converts raw multi-model ONNX inference output (`crate::RawEnsembleRunOutput`) into a
/// specialist-weighted, disagreement-aware `lovelypic_core::NeuralEnsembleReport`.
#[allow(dead_code)]
pub fn raw_ensemble_to_core_report(raw: &crate::RawEnsembleRunOutput) -> NeuralEnsembleReport {
    let mut model_entries: Vec<PerModelEnsembleEntry> = raw
        .model_runs
        .iter()
        .map(|run| {
            let specialty = preset_to_model_specialty(run.preset);
            build_per_model_ensemble_entry(
                &run.model_id,
                &run.model_name,
                specialty,
                run.global_ai_prob,
                run.face_max_prob,
                run.local_max_prob,
                run.background_median_prob,
                run.three_class_global.map(raw_three_class_to_core),
                run.three_class_face.map(raw_three_class_to_core),
                run.tta_views,
                run.inference_ms,
            )
        })
        .collect();

    let has_non_legacy = raw
        .model_runs
        .iter()
        .any(|r| preset_to_model_specialty(r.preset) != ModelSpecialty::LegacyDiffusion);

    // Aggregate per-face scores across all models for each detected YuNet face bounding box.
    // `mean_fake_prob` uses specialist `face_weight()`, while `best_fake_prob` and
    // `top_model_name` restrict to non-legacy models whenever `has_non_legacy == true`.
    let face_boxes: Vec<crate::YunetFaceBox> = if !raw.detected_faces.is_empty() {
        raw.detected_faces.clone()
    } else {
        raw.model_runs
            .iter()
            .find(|r| !r.face_predictions.is_empty())
            .map(|r| {
                r.face_predictions
                    .iter()
                    .map(|fp| crate::YunetFaceBox {
                        x: fp.x,
                        y: fp.y,
                        width: fp.width,
                        height: fp.height,
                        score: fp.detect_score,
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let mut detected_faces: Vec<DetectedFaceRegion> = Vec::with_capacity(face_boxes.len());
    for (face_idx, face_box) in face_boxes.iter().enumerate() {
        let mut weighted_prob_sum = 0.0_f64;
        let mut weight_total = 0.0_f64;

        let mut non_legacy_best_prob = 0.0_f32;
        let mut non_legacy_best_weight = -1.0_f32;
        let mut non_legacy_top_model = String::new();
        let mut non_legacy_count = 0usize;

        let mut all_best_prob = 0.0_f32;
        let mut all_best_weight = -1.0_f32;
        let mut all_top_model = String::new();
        let mut all_count = 0usize;

        for (run, entry) in raw.model_runs.iter().zip(&mut model_entries) {
            let pred = run
                .face_predictions
                .get(face_idx)
                .filter(|fp| {
                    fp.x == face_box.x
                        && fp.y == face_box.y
                        && fp.width == face_box.width
                        && fp.height == face_box.height
                })
                .or_else(|| {
                    run.face_predictions.iter().find(|fp| {
                        fp.x == face_box.x
                            && fp.y == face_box.y
                            && fp.width == face_box.width
                            && fp.height == face_box.height
                    })
                });

            entry.face_scores.push(pred.map(|fp| clean_unit_prob(fp.fake_prob)));
            if let Some(fp) = pred {
                let p = clean_unit_prob(fp.fake_prob);
                let specialty = preset_to_model_specialty(run.preset);
                let w = specialty.face_weight();
                weighted_prob_sum += f64::from(p) * f64::from(w);
                weight_total += f64::from(w);
                all_count += 1;

                let is_better_all = all_count == 1
                    || p > all_best_prob + 1e-6
                    || ((p - all_best_prob).abs() <= 1e-6 && w > all_best_weight);
                if is_better_all {
                    all_best_prob = p;
                    all_best_weight = w;
                    all_top_model = run.model_name.clone();
                }

                if specialty != ModelSpecialty::LegacyDiffusion {
                    non_legacy_count += 1;
                    let is_better_nl = non_legacy_count == 1
                        || p > non_legacy_best_prob + 1e-6
                        || ((p - non_legacy_best_prob).abs() <= 1e-6
                            && w > non_legacy_best_weight);
                    if is_better_nl {
                        non_legacy_best_prob = p;
                        non_legacy_best_weight = w;
                        non_legacy_top_model = run.model_name.clone();
                    }
                }
            }
        }

        let (best_fake_prob, top_model_name) = if has_non_legacy && non_legacy_count > 0 {
            (non_legacy_best_prob, non_legacy_top_model)
        } else {
            (all_best_prob, all_top_model)
        };

        let mean_fake_prob = if weight_total > 0.0 {
            (weighted_prob_sum / weight_total).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        detected_faces.push(DetectedFaceRegion {
            x: face_box.x,
            y: face_box.y,
            width: face_box.width,
            height: face_box.height,
            detect_score: clean_unit_prob(face_box.score),
            best_fake_prob,
            mean_fake_prob,
            top_model_name,
        });
    }

    // Aggregate per-tile spatial predictions across all models using specialist-weighted fusion:
    // restrict to non-legacy models whenever `has_non_legacy == true`, blending
    // `0.65 * weighted_mean + 0.35 * non_legacy_max` so a single noisy tile never paints the
    // whole image solid red while real localized face-swaps remain bright coral-red.
    let mut canonical_tiles: Vec<(u32, u32, u32, u32, bool)> = Vec::new();
    for run in &raw.model_runs {
        for tile in &run.local_tiles {
            if let Some(existing) = canonical_tiles.iter_mut().find(|t| {
                t.0 == tile.x && t.1 == tile.y && t.2 == tile.width && t.3 == tile.height
            }) {
                existing.4 |= tile.is_face;
            } else {
                canonical_tiles.push((tile.x, tile.y, tile.width, tile.height, tile.is_face));
            }
        }
    }

    let mut local_tiles: Vec<NeuralTileScore> = Vec::with_capacity(canonical_tiles.len());
    for (tile_idx, &(tx, ty, tw, th, is_face_region)) in canonical_tiles.iter().enumerate() {
        let mut non_legacy_weighted_sum = 0.0_f64;
        let mut non_legacy_weight_total = 0.0_f64;
        let mut non_legacy_max = 0.0_f32;
        let mut non_legacy_best_weight = -1.0_f32;
        let mut non_legacy_top_model = String::new();
        let mut non_legacy_count = 0usize;

        let mut all_weighted_sum = 0.0_f64;
        let mut all_weight_total = 0.0_f64;
        let mut all_max = 0.0_f32;
        let mut all_best_weight = -1.0_f32;
        let mut all_top_model = String::new();
        let mut all_count = 0usize;

        for (run, entry) in raw.model_runs.iter().zip(&mut model_entries) {
            let pred = run
                .local_tiles
                .get(tile_idx)
                .filter(|t| t.x == tx && t.y == ty && t.width == tw && t.height == th)
                .or_else(|| {
                    run.local_tiles
                        .iter()
                        .find(|t| t.x == tx && t.y == ty && t.width == tw && t.height == th)
                });

            entry.tile_scores.push(pred.map(|tp| clean_unit_prob(tp.fake_prob)));
            if let Some(tp) = pred {
                let p = clean_unit_prob(tp.fake_prob);
                let specialty = preset_to_model_specialty(run.preset);
                if specialty == ModelSpecialty::FaceDeepfake && !is_face_region {
                    // Preserve the raw observation, but keep the face specialist
                    // out of the background heatmap.
                    continue;
                }
                let w = specialty.local_weight();

                all_weighted_sum += f64::from(p) * f64::from(w);
                all_weight_total += f64::from(w);
                all_count += 1;
                if all_count == 1
                    || p > all_max + 1e-6
                    || ((p - all_max).abs() <= 1e-6 && w > all_best_weight)
                {
                    all_max = p;
                    all_best_weight = w;
                    all_top_model = run.model_name.clone();
                }

                if specialty != ModelSpecialty::LegacyDiffusion {
                    non_legacy_weighted_sum += f64::from(p) * f64::from(w);
                    non_legacy_weight_total += f64::from(w);
                    non_legacy_count += 1;
                    if non_legacy_count == 1
                        || p > non_legacy_max + 1e-6
                        || ((p - non_legacy_max).abs() <= 1e-6 && w > non_legacy_best_weight)
                    {
                        non_legacy_max = p;
                        non_legacy_best_weight = w;
                        non_legacy_top_model = run.model_name.clone();
                    }
                }
            }
        }

        let (fake_prob, top_model_name) = if has_non_legacy && non_legacy_count > 0 {
            let weighted_mean = if non_legacy_weight_total > 0.0 {
                (non_legacy_weighted_sum / non_legacy_weight_total).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let blended = (0.65 * weighted_mean + 0.35 * non_legacy_max).clamp(0.0, 1.0);
            (blended, non_legacy_top_model)
        } else {
            let weighted_mean = if all_weight_total > 0.0 {
                (all_weighted_sum / all_weight_total).clamp(0.0, 1.0) as f32
            } else {
                0.0
            };
            let blended = (0.65 * weighted_mean + 0.35 * all_max).clamp(0.0, 1.0);
            (blended, all_top_model)
        };

        local_tiles.push(NeuralTileScore {
            x: tx,
            y: ty,
            width: tw,
            height: th,
            is_face_region,
            fake_prob: clean_unit_prob(fake_prob),
            top_model_name,
        });
    }

    let mut report = summarize_neural_ensemble(
        model_entries,
        detected_faces,
        local_tiles,
        raw.face_detector_used,
    );
    report.total_inference_ms = raw.total_inference_ms;
    report
}
