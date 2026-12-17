//! Framework-independent types shared across `workstation` and zero-cost no-op builds.

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use lovely_ws_proto::{
    CaseClosing, EvidenceOpen, LicenseState, ModePolicy, ModePreset, ModeSync, ProtocolError,
    SessionDiscovery, SessionWelcome, ThemeId, ThemeSync, ToolFramework, ViewJump,
};
use serde::{Deserialize, Serialize};

/// Errors returned by outbound `lovely-ws-gpui` operations.
#[derive(Debug)]
pub enum BridgeError {
    Disabled,
    NotConnected,
    ChannelClosed,
    InvalidConfig(String),
    Protocol(ProtocolError),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Disabled => write!(f, "workstation bridge feature is disabled"),
            Self::NotConnected => write!(f, "not connected to workstation bus"),
            Self::ChannelClosed => write!(f, "workstation transport thread is shut down"),
            Self::InvalidConfig(msg) => write!(f, "invalid workstation config: {msg}"),
            Self::Protocol(err) => write!(f, "protocol error: {err}"),
        }
    }
}

impl std::error::Error for BridgeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Protocol(err) => Some(err),
            _ => None,
        }
    }
}

impl From<ProtocolError> for BridgeError {
    fn from(value: ProtocolError) -> Self {
        Self::Protocol(value)
    }
}

/// Optional synchronous RPC handler invoked on a worker thread for inbound
/// `dataset.*` requests (`dataset.catalog`, `dataset.query`, `dataset.detail`,
/// `dataset.artifact`, `dataset.analyze`).
pub type DatasetHandler = Arc<
    dyn Fn(String, serde_json::Value) -> Result<serde_json::Value, (i32, String)> + Send + Sync,
>;

/// Startup configuration passed to `init_with_config`.
#[derive(Clone)]
pub struct WorkstationConfig {
    pub tool_id: String,
    pub tool_name: String,
    pub tool_version: String,
    pub framework: ToolFramework,
    pub capabilities: Vec<String>,
    pub session_id: Option<String>,
    pub auto_connect: bool,
    pub discovery_override: Option<SessionDiscovery>,
    pub discovery_dir: Option<PathBuf>,
    pub license_state: LicenseState,
    pub data_dir: Option<String>,
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    pub heartbeat_interval: Duration,
    pub dataset_handler: Option<DatasetHandler>,
}

impl fmt::Debug for WorkstationConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkstationConfig")
            .field("tool_id", &self.tool_id)
            .field("tool_name", &self.tool_name)
            .field("tool_version", &self.tool_version)
            .field("framework", &self.framework)
            .field("capabilities", &self.capabilities)
            .field("session_id", &self.session_id)
            .field("auto_connect", &self.auto_connect)
            .field("discovery_override", &self.discovery_override)
            .field("discovery_dir", &self.discovery_dir)
            .field("license_state", &self.license_state)
            .field("data_dir", &self.data_dir)
            .field("initial_backoff", &self.initial_backoff)
            .field("max_backoff", &self.max_backoff)
            .field("heartbeat_interval", &self.heartbeat_interval)
            .field("has_dataset_handler", &self.dataset_handler.is_some())
            .finish()
    }
}

impl WorkstationConfig {
    pub fn new(tool_id: impl Into<String>, tool_version: impl Into<String>) -> Self {
        let id = tool_id.into();
        Self {
            tool_name: id.clone(),
            tool_id: id,
            tool_version: tool_version.into(),
            framework: ToolFramework::Gpui022,
            capabilities: Vec::new(),
            session_id: None,
            auto_connect: true,
            discovery_override: None,
            discovery_dir: None,
            license_state: LicenseState::Unknown,
            data_dir: None,
            initial_backoff: Duration::from_millis(250),
            max_backoff: Duration::from_secs(5),
            heartbeat_interval: Duration::from_secs(30),
            dataset_handler: None,
        }
    }

    pub fn with_tool_name(mut self, name: impl Into<String>) -> Self {
        self.tool_name = name.into();
        self
    }

    pub fn with_capabilities(mut self, capabilities: Vec<String>) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_session_id(mut self, session_id: Option<String>) -> Self {
        self.session_id = session_id;
        self
    }

    pub fn with_auto_connect(mut self, auto_connect: bool) -> Self {
        self.auto_connect = auto_connect;
        self
    }

    pub fn with_discovery(mut self, discovery: SessionDiscovery) -> Self {
        self.discovery_override = Some(discovery);
        self
    }

    pub fn with_discovery_dir(mut self, dir: PathBuf) -> Self {
        self.discovery_dir = Some(dir);
        self
    }

    pub fn with_license_state(mut self, license_state: LicenseState) -> Self {
        self.license_state = license_state;
        self
    }

    pub fn with_data_dir(mut self, data_dir: impl Into<String>) -> Self {
        self.data_dir = Some(data_dir.into());
        self
    }

    pub fn with_dataset_handler<F>(mut self, handler: F) -> Self
    where
        F: Fn(String, serde_json::Value) -> Result<serde_json::Value, (i32, String)>
            + Send
            + Sync
            + 'static,
    {
        self.dataset_handler = Some(Arc::new(handler));
        self
    }

    pub fn with_dataset_handler_arc(mut self, handler: Option<DatasetHandler>) -> Self {
        self.dataset_handler = handler;
        self
    }
}

/// Cached connection and active case state held by `WorkstationHub`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkstationStatus {
    pub connected: bool,
    pub connecting: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ThemeId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ModePreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub policy: Option<ModePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

/// Inbound workstation events emitted via `gpui::EventEmitter<WorkstationEvent>`.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkstationEvent {
    ConnectionChanged {
        connected: bool,
        connecting: bool,
        session_id: Option<String>,
        error: Option<String>,
    },
    Welcome(SessionWelcome),
    ThemeSync(ThemeSync),
    ModeSync(ModeSync),
    EvidenceOpen(EvidenceOpen),
    ViewJump(ViewJump),
    CaseClosing(CaseClosing),
}
