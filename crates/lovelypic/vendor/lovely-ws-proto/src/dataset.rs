//! Universal Result Provider (`dataset.*`) RPC schemas shared between
//! Lovely Forensic Workstation and connected forensic tools.
//!
//! Enables tools to expose structured catalog, paginated query, row detail,
//! artifact extraction, and analysis triggers uniformly over JSON-RPC 2.0.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::{IocKind, JumpLocator, Severity};

/// Suggested presentation layout for a dataset module inside Workstation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatasetRenderHint {
    #[default]
    Table,
    KeyValue,
    Tree,
    Stream,
    Gallery,
}

/// Column metadata descriptor for tabular dataset views.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetColumn {
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_hint: Option<u16>,
    #[serde(default)]
    pub mono: bool,
    #[serde(default)]
    pub severity_column: bool,
    #[serde(default)]
    pub badge: bool,
}

/// Summary descriptor for a single dataset module returned by `dataset.catalog`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetModuleInfo {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub row_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default)]
    pub render_hint: DatasetRenderHint,
    #[serde(default)]
    pub columns: Vec<DatasetColumn>,
    #[serde(default)]
    pub supports_gui_jump: bool,
    #[serde(default)]
    pub heavy_gui_only: bool,
}

/// Request payload for `dataset.catalog`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetCatalogRequest {
    pub evidence_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>,
    #[serde(default)]
    pub include_empty: bool,
}

/// Response payload for `dataset.catalog`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetCatalogResponse {
    pub tool_id: String,
    pub evidence_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub db_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_version: Option<String>,
    #[serde(default)]
    pub modules: Vec<DatasetModuleInfo>,
    #[serde(default)]
    pub total_records: usize,
    #[serde(default)]
    pub cached: bool,
}

/// Request payload for `dataset.query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetQueryRequest {
    pub evidence_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>,
    pub module_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity_filter: Option<Severity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    #[serde(default)]
    pub sort_desc: bool,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub limit: usize,
}

/// Single paginated record returned by `dataset.query`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetRow {
    pub row_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(default)]
    pub cells: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump_locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
    #[serde(default)]
    pub flag_candidates: Vec<String>,
    #[serde(default)]
    pub ioc_candidates: Vec<(IocKind, String)>,
}

/// Response payload for `dataset.query`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetQueryResponse {
    pub module_id: String,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub limit: usize,
    #[serde(default)]
    pub columns: Vec<DatasetColumn>,
    #[serde(default)]
    pub rows: Vec<DatasetRow>,
}

/// Request payload for `dataset.detail`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetDetailRequest {
    pub evidence_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>,
    pub module_id: String,
    pub row_id: String,
}

/// Titled key-value section rendered inside a `dataset.detail` inspector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetailSection {
    pub title: String,
    #[serde(default)]
    pub entries: Vec<(String, String)>,
}

/// Reference to an extractable artifact linked to a detail record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractableArtifactRef {
    pub artifact_id: String,
    pub filename: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_relay_tool: Option<String>,
}

/// Response payload for `dataset.detail`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DatasetDetailResponse {
    pub row_id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(default)]
    pub sections: Vec<DetailSection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_hex: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub raw_json: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jump_locator: Option<JumpLocator>,
    #[serde(default)]
    pub extractable_artifacts: Vec<ExtractableArtifactRef>,
    #[serde(default)]
    pub suggested_actions: Vec<String>,
}

/// Request payload for `dataset.artifact`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetArtifactRequest {
    pub evidence_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>,
    pub artifact_id: String,
    pub export_dir: String,
}

/// Response payload for `dataset.artifact`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetArtifactResponse {
    pub artifact_id: String,
    pub path: String,
    pub filename: String,
    pub size_bytes: u64,
    pub sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_relay_tool: Option<String>,
}

/// Optional decryption material supplied to `dataset.analyze`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DecryptHints {
    #[serde(default)]
    pub passwords: Vec<String>,
    #[serde(default)]
    pub nt_hashes: Vec<String>,
    #[serde(default)]
    pub wifi_passwords: Vec<String>,
    #[serde(default)]
    pub tls_keylog_files: Vec<String>,
    #[serde(default)]
    pub cs_beacon_keys_files: Vec<String>,
    #[serde(default)]
    pub kerberos_keys: Vec<String>,
}

/// Request payload for `dataset.analyze`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DatasetAnalyzeRequest {
    pub evidence_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>,
    #[serde(default)]
    pub force: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decrypt: Option<DecryptHints>,
}

/// Response payload for `dataset.analyze`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DatasetAnalyzeResponse {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub db_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_version: Option<String>,
    #[serde(default)]
    pub total_modules: usize,
    #[serde(default)]
    pub non_empty_modules: usize,
    #[serde(default)]
    pub total_records: usize,
    #[serde(default)]
    pub findings_count: usize,
    #[serde(default)]
    pub flags_count: usize,
    #[serde(default)]
    pub iocs_count: usize,
    #[serde(default)]
    pub timeline_count: usize,
}
