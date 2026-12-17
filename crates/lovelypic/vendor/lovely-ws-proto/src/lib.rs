//! Pure Rust wire protocol crate for Lovely Forensic Workstation.
//!
//! This crate is dual-licensed under `MIT OR Apache-2.0` and intentionally has
//! **zero** UI, Tauri, GPUI, HTTP, or proprietary dependencies so that sibling
//! tools (including AGPL-3.0, MIT, and proprietary apps) can cleanly vendor and
//! communicate with the workstation strictly out-of-process.

pub mod dataset;
pub mod discovery;
pub mod domain;
pub mod payloads;
pub mod rpc;
pub mod security;
pub mod theme;

use std::fmt;

/// Current wire protocol version.
pub const PROTOCOL_VERSION: u32 = 1;

/// Maximum serialized JSON-RPC frame size in bytes (8 MiB).
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

/// Canonical JSON-RPC 2.0 method names shared between workstation and tools.
pub mod methods {
    pub const SESSION_HELLO: &str = "session.hello";
    pub const SESSION_WELCOME: &str = "session.welcome";
    pub const THEME_SYNC: &str = "theme.sync";
    pub const MODE_SYNC: &str = "mode.sync";
    pub const EVIDENCE_OPEN: &str = "evidence.open";
    pub const VIEW_JUMP: &str = "view.jump";
    pub const CASE_CLOSING: &str = "case.closing";
    pub const CASE_CLOSING_ACK: &str = "case.closing_ack";
    pub const FINDING_PUSH: &str = "finding.push";
    pub const ARTIFACT_PUSH: &str = "artifact.push";
    pub const FLAG_PUSH: &str = "flag.push";
    pub const IOC_PUSH: &str = "ioc.push";
    pub const TIMELINE_PUSH: &str = "timeline.push";
    pub const PIN_PUSH: &str = "pin.push";
    pub const RELAY_REQUEST: &str = "relay.request";
    pub const JOB_PROGRESS: &str = "job.progress";
    pub const STATUS_HEARTBEAT: &str = "status.heartbeat";
    pub const DATASET_CATALOG: &str = crate::rpc::METHOD_DATASET_CATALOG;
    pub const DATASET_QUERY: &str = crate::rpc::METHOD_DATASET_QUERY;
    pub const DATASET_DETAIL: &str = crate::rpc::METHOD_DATASET_DETAIL;
    pub const DATASET_ARTIFACT: &str = crate::rpc::METHOD_DATASET_ARTIFACT;
    pub const DATASET_ANALYZE: &str = crate::rpc::METHOD_DATASET_ANALYZE;
}

/// Errors produced while encoding, decoding, or validating protocol structures
/// and session discovery artifacts.
#[derive(Debug)]
pub enum ProtocolError {
    FrameTooLarge { actual: usize, max: usize },
    InvalidJsonRpcVersion(String),
    InvalidWireMessage(String),
    InvalidSessionId(String),
    InvalidLoopbackUrl(String),
    UnsupportedProtocolVersion { actual: u32, expected: u32 },
    Json(serde_json::Error),
    Io(std::io::Error),
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameTooLarge { actual, max } => {
                write!(f, "wire frame size {actual} bytes exceeds maximum {max} bytes")
            }
            Self::InvalidJsonRpcVersion(v) => {
                write!(f, "invalid JSON-RPC version '{v}', expected '2.0'")
            }
            Self::InvalidWireMessage(msg) => write!(f, "invalid wire message: {msg}"),
            Self::InvalidSessionId(id) => write!(f, "invalid session id: '{id}'"),
            Self::InvalidLoopbackUrl(url) => write!(f, "invalid loopback URL: '{url}'"),
            Self::UnsupportedProtocolVersion { actual, expected } => {
                write!(
                    f,
                    "unsupported protocol version {actual}, expected {expected}"
                )
            }
            Self::Json(err) => write!(f, "JSON serialization error: {err}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for ProtocolError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(err) => Some(err),
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<serde_json::Error> for ProtocolError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl From<std::io::Error> for ProtocolError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

pub use dataset::{
    DatasetAnalyzeRequest, DatasetAnalyzeResponse, DatasetArtifactRequest, DatasetArtifactResponse,
    DatasetCatalogRequest, DatasetCatalogResponse, DatasetColumn, DatasetDetailRequest,
    DatasetDetailResponse, DatasetModuleInfo, DatasetQueryRequest, DatasetQueryResponse,
    DatasetRenderHint, DatasetRow, DecryptHints, DetailSection, ExtractableArtifactRef,
};
pub use discovery::{
    CURRENT_SESSION_FILE, ENV_WS_CASE_ID, ENV_WS_SESSION, ENV_WS_TOKEN, ENV_WS_URL, ENV_WS_WS_URL,
    SESSIONS_SUBDIR, SessionDiscovery, current_session_file_path, discovery_bus_dir,
    discovery_bus_dir_from_base, read_session_discovery_from_env,
    read_session_discovery_from_file, remove_session_discovery, resolve_session_discovery,
    session_file_path, write_session_discovery,
};
pub use domain::{
    ArtifactKind, HashScope, IocKind, JumpLocator, LicenseState, ModePolicy, ModePreset, Severity,
    ToolFramework,
};
pub use payloads::{
    ArtifactPush, CaseClosing, CaseClosingAck, EvidenceOpen, FindingPush, FlagPush, IocPush,
    JobProgress, JobStatus, ModeSync, PinPush, RelayRequest, SessionHello, SessionWelcome,
    StatusHeartbeat, ThemeSync, TimelinePush, ViewJump,
};
pub use rpc::{
    JSONRPC_VERSION, METHOD_DATASET_ANALYZE, METHOD_DATASET_ARTIFACT, METHOD_DATASET_CATALOG,
    METHOD_DATASET_DETAIL, METHOD_DATASET_QUERY, RpcError, RpcId, RpcNotification, RpcRequest,
    RpcResponse, WireMessage, error_codes, is_dataset_method,
};
pub use security::{
    constant_time_eq, validate_loopback_host, validate_loopback_url, validate_origin,
    validate_session_id,
};
pub use theme::ThemeId;
