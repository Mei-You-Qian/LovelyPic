//! Shared domain enums, mode policies, and cross-tool jump locators.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// High-level operating mode presets for Lovely Forensic Workstation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModePreset {
    #[default]
    Forensic,
    Practice,
    Competition,
    Custom,
}

impl ModePreset {
    /// Returns the default [`ModePolicy`] associated with this preset.
    pub const fn default_policy(self) -> ModePolicy {
        match self {
            Self::Forensic => ModePolicy {
                read_only_evidence: true,
                require_sha256: true,
                strict_audit_journal: true,
                timer_enabled: false,
                hints_locked: false,
                walkthrough_locked: false,
                compact_layout: false,
            },
            Self::Practice => ModePolicy {
                read_only_evidence: true,
                require_sha256: false,
                strict_audit_journal: false,
                timer_enabled: false,
                hints_locked: false,
                walkthrough_locked: false,
                compact_layout: false,
            },
            Self::Competition => ModePolicy {
                read_only_evidence: true,
                require_sha256: true,
                strict_audit_journal: true,
                timer_enabled: true,
                hints_locked: true,
                walkthrough_locked: true,
                compact_layout: true,
            },
            Self::Custom => ModePolicy {
                read_only_evidence: true,
                require_sha256: true,
                strict_audit_journal: false,
                timer_enabled: false,
                hints_locked: false,
                walkthrough_locked: false,
                compact_layout: false,
            },
        }
    }
}

/// Fine-grained operational policy flags synchronized to connected tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModePolicy {
    pub read_only_evidence: bool,
    pub require_sha256: bool,
    pub strict_audit_journal: bool,
    pub timer_enabled: bool,
    pub hints_locked: bool,
    pub walkthrough_locked: bool,
    pub compact_layout: bool,
}

impl Default for ModePolicy {
    fn default() -> Self {
        ModePreset::Forensic.default_policy()
    }
}

/// UI / runtime framework used by a connected tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolFramework {
    Tauri2,
    Gpui022,
    Cli,
    External,
}

/// License activation state reported by a connected tool (e.g. LovelymemLuxe).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LicenseState {
    Active,
    Unlicensed,
    #[default]
    Unknown,
}

/// Canonical severity level for findings and indicators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    #[default]
    Info,
    Low,
    Medium,
    High,
    Critical,
}

/// Canonical IOC type union covering LovelyHawk, LovelySandbox, LovelyCarve,
/// LovelySpark, LovelymemLuxe, LovelyPic, and Lovelycat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IocKind {
    Ip,
    Domain,
    Url,
    Hash,
    Path,
    DroppedFile,
    RegistryKey,
    Mutex,
    NamedPipe,
    Process,
    Command,
    User,
    Email,
    Credential,
    CryptoKey,
    Other,
}

/// Clarifies exactly what bytes a reported SHA-256 hash covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HashScope {
    #[default]
    FullFile,
    PartialSample,
    StoredPreview,
    ExternalArtifact,
}

/// Canonical forensic artifact classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactKind {
    DiskImage,
    MemoryDump,
    Pcap,
    ImageFile,
    Archive,
    Executable,
    Document,
    LogFile,
    RegistryHive,
    SqliteDb,
    HashFile,
    SandboxSample,
    Snapshot,
    Report,
    EvidenceBundle,
    #[default]
    Other,
}

/// Tagged cross-tool deep-link locator for `view.jump`, `evidence.open`, and
/// provenance back-references on findings, IOCs, timeline rows, and pins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case")]
pub enum JumpLocator {
    Carve {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        case_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        volume_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        uri: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        offset: Option<u64>,
    },
    Spark {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        packet_no: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stream_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        panel_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<String>,
    },
    Mem {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pid: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plugin: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        query: Option<String>,
    },
    Pic {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        inspector: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        overlay: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chunk_index: Option<u32>,
    },
    Cat {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        protected_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hash: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hash_mode: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_path: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        job_id: Option<String>,
    },
    Sandbox {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sample_sha256: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pid: Option<u32>,
    },
    Hawk {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        case_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        view: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        evidence_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ioc_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        operation_id: Option<String>,
    },
    Generic {
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        locator: Option<String>,
        #[serde(default, skip_serializing_if = "Value::is_null")]
        extra: Value,
    },
}
