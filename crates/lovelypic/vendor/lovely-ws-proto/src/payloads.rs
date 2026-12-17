//! Bidirectional RPC payload structs shared across the Workstation bus and tools.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::domain::{
    ArtifactKind, HashScope, IocKind, JumpLocator, LicenseState, ModePolicy, ModePreset, Severity,
    ToolFramework,
};
use crate::theme::ThemeId;

/// Sent by a tool immediately after opening a session channel (`session.hello`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionHello {
    pub protocol_version: u32,
    pub tool_id: String,
    pub tool_name: String,
    pub tool_version: String,
    pub framework: ToolFramework,
    pub pid: u32,
    pub session_id: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub license_state: LicenseState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<String>,
}

/// Returned by the workstation in response to `session.hello` (`session.welcome`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionWelcome {
    pub protocol_version: u32,
    pub workstation_version: String,
    pub session_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_title: Option<String>,
    pub theme: ThemeId,
    pub locale: String,
    pub mode: ModePreset,
    pub policy: ModePolicy,
    pub server_time: String,
    #[serde(default)]
    pub accepted_capabilities: Vec<String>,
}

/// Synchronizes theme (and optional locale) between workstation and tools (`theme.sync`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSync {
    pub theme: ThemeId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_tool: Option<String>,
}

/// Synchronizes active mode preset and policy flags (`mode.sync`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeSync {
    pub mode: ModePreset,
    pub policy: ModePolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
}

/// Instructs a tool to open a specific evidence artifact (`evidence.open`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EvidenceOpen {
    pub evidence_id: String,
    pub case_id: String,
    pub path: String,
    #[serde(default)]
    pub kind: ArtifactKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default)]
    pub hash_scope: HashScope,
    #[serde(default = "default_true")]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub extra: Value,
}

fn default_true() -> bool {
    true
}

/// Instructs a tool to navigate to a deep locator inside its UI (`view.jump`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewJump {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub locator: JumpLocator,
    #[serde(default = "default_true")]
    pub focus_window: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Workstation notification before closing or switching a case (`case.closing`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseClosing {
    pub case_id: String,
    pub session_id: String,
    pub reason: String,
    pub deadline_ms: u64,
    #[serde(default)]
    pub force: bool,
}

/// Tool handshake reply acknowledging `case.closing` (`case.closing_ack`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseClosingAck {
    pub case_id: String,
    pub tool_id: String,
    pub ready: bool,
    #[serde(default)]
    pub has_unsaved_changes: bool,
    #[serde(default)]
    pub active_jobs: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Pushes a structured forensic finding into the active workstation case (`finding.push`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FindingPush {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub source_tool: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub severity: Severity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mitre_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default)]
    pub hash_scope: HashScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub metadata: Value,
}

/// Pushes an extracted or observed artifact into the active case (`artifact.push`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArtifactPush {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub source_tool: String,
    #[serde(default)]
    pub kind: ArtifactKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default)]
    pub hash_scope: HashScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub byte_size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_evidence_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collected_at: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub metadata: Value,
}

/// Pushes a discovered flag candidate or answer into Practice/Competition mode (`flag.push`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlagPush {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub source_tool: String,
    pub flag_value: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub discovered_at: Option<String>,
}

/// Pushes an IOC into the active workstation case (`ioc.push`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IocPush {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub source_tool: String,
    pub kind: IocKind,
    pub value: String,
    #[serde(default)]
    pub severity: Severity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verdict: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mitre_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub metadata: Value,
}

/// Pushes a timeline event into the unified case timeline (`timeline.push`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelinePush {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub source_tool: String,
    pub timestamp: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp_precision: Option<String>,
    pub event_type: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ioc_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub metadata: Value,
}

/// Pushes a pinboard bookmark/note with deep-link back-reference (`pin.push`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PinPush {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub source_tool: String,
    pub title: String,
    pub note: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// Requests the workstation to relay an artifact or action to another tool (`relay.request`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RelayRequest {
    pub request_id: String,
    pub from_tool: String,
    pub target_tool: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locator: Option<JumpLocator>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub payload: Value,
}

/// Lifecycle state of an asynchronous tool job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

/// Reports long-running job progress to the workstation task monitor (`job.progress`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobProgress {
    pub job_id: String,
    pub source_tool: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    pub status: JobStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default)]
    pub cancellable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

/// Periodic liveness heartbeat emitted by connected tools (`status.heartbeat`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusHeartbeat {
    pub tool_id: String,
    pub session_id: String,
    pub pid: u32,
    pub uptime_secs: u64,
    #[serde(default)]
    pub active_jobs: u32,
    #[serde(default)]
    pub license_state: LicenseState,
    #[serde(default)]
    pub busy: bool,
    pub timestamp: String,
}
