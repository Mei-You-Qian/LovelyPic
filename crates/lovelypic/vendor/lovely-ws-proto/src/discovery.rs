//! Session discovery records, environment variable names, and atomic
//! discovery file helpers (`%LOCALAPPDATA%\LovelyWorkstation\bus\...`).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::security::{validate_loopback_url, validate_session_id};
use crate::{PROTOCOL_VERSION, ProtocolError};

/// Environment variable holding the workstation loopback HTTP base URL.
pub const ENV_WS_URL: &str = "LOVELY_WS_URL";
/// Environment variable holding the workstation loopback WebSocket URL.
pub const ENV_WS_WS_URL: &str = "LOVELY_WS_WS_URL";
/// Environment variable holding the per-session bearer token.
pub const ENV_WS_TOKEN: &str = "LOVELY_WS_TOKEN";
/// Environment variable holding the active workstation session identifier.
pub const ENV_WS_SESSION: &str = "LOVELY_WS_SESSION";
/// Environment variable holding the active workstation case identifier.
pub const ENV_WS_CASE_ID: &str = "LOVELY_WS_CASE_ID";

/// Directory name under the bus root containing per-session JSON files.
pub const SESSIONS_SUBDIR: &str = "sessions";
/// Filename under the bus root pointing to the latest active session.
pub const CURRENT_SESSION_FILE: &str = "current.json";

/// Discovery metadata published by a running Lovely Forensic Workstation bus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDiscovery {
    pub protocol_version: u32,
    pub session_id: String,
    pub http_url: String,
    pub ws_url: String,
    pub token: String,
    pub pid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case_id: Option<String>,
    pub started_at: String,
}

impl SessionDiscovery {
    /// Validates protocol version, session ID, non-empty token, and strict
    /// loopback URLs.
    pub fn validate(&self) -> Result<(), ProtocolError> {
        if self.protocol_version != PROTOCOL_VERSION {
            return Err(ProtocolError::UnsupportedProtocolVersion {
                actual: self.protocol_version,
                expected: PROTOCOL_VERSION,
            });
        }
        if !validate_session_id(&self.session_id) {
            return Err(ProtocolError::InvalidSessionId(self.session_id.clone()));
        }
        if self.token.trim().is_empty() {
            return Err(ProtocolError::InvalidWireMessage(
                "session discovery token must not be empty".into(),
            ));
        }
        validate_loopback_url(&self.http_url)?;
        validate_loopback_url(&self.ws_url)?;
        Ok(())
    }
}

/// Computes the canonical bus discovery directory underneath an explicit base dir.
pub fn discovery_bus_dir_from_base(base: &Path) -> PathBuf {
    base.join("LovelyWorkstation").join("bus")
}

/// Returns the platform-appropriate discovery bus directory:
/// - Windows: `%LOCALAPPDATA%\LovelyWorkstation\bus`
/// - macOS: `~/Library/Application Support/LovelyWorkstation/bus`
/// - Linux/other Unix: `$XDG_STATE_HOME/LovelyWorkstation/bus`, falling back to
///   `$XDG_DATA_HOME/LovelyWorkstation/bus` and `$HOME/.local/share/LovelyWorkstation/bus`
pub fn discovery_bus_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(local_app_data) = env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            return Some(discovery_bus_dir_from_base(Path::new(&local_app_data)));
        }
        if let Some(user_profile) = env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            return Some(discovery_bus_dir_from_base(
                &PathBuf::from(user_profile).join("AppData").join("Local"),
            ));
        }
        None
    }

    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME").filter(|v| !v.is_empty()).map(|home| {
            discovery_bus_dir_from_base(
                &PathBuf::from(home).join("Library").join("Application Support"),
            )
        })
    }

    #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
    {
        if let Some(state_home) = env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
            return Some(discovery_bus_dir_from_base(Path::new(&state_home)));
        }
        if let Some(data_home) = env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return Some(discovery_bus_dir_from_base(Path::new(&data_home)));
        }
        env::var_os("HOME").filter(|v| !v.is_empty()).map(|home| {
            discovery_bus_dir_from_base(&PathBuf::from(home).join(".local").join("share"))
        })
    }
}

/// Builds `<bus_dir>/sessions/<session_id>.json` after validating `session_id`.
pub fn session_file_path(bus_dir: &Path, session_id: &str) -> Result<PathBuf, ProtocolError> {
    if !validate_session_id(session_id) {
        return Err(ProtocolError::InvalidSessionId(session_id.to_owned()));
    }
    Ok(bus_dir
        .join(SESSIONS_SUBDIR)
        .join(format!("{session_id}.json")))
}

/// Builds `<bus_dir>/current.json`.
pub fn current_session_file_path(bus_dir: &Path) -> PathBuf {
    bus_dir.join(CURRENT_SESSION_FILE)
}

/// Atomically writes a validated [`SessionDiscovery`] to
/// `<bus_dir>/sessions/<session_id>.json` (and optionally updates
/// `<bus_dir>/current.json`).
pub fn write_session_discovery(
    bus_dir: &Path,
    discovery: &SessionDiscovery,
    set_current: bool,
) -> Result<PathBuf, ProtocolError> {
    discovery.validate()?;
    let session_path = session_file_path(bus_dir, &discovery.session_id)?;
    let bytes = serde_json::to_vec_pretty(discovery)?;

    write_file_atomic(&session_path, &bytes)?;
    if set_current {
        let current_path = current_session_file_path(bus_dir);
        write_file_atomic(&current_path, &bytes)?;
    }

    Ok(session_path)
}

/// Reads and validates a [`SessionDiscovery`] JSON file.
pub fn read_session_discovery_from_file(path: &Path) -> Result<SessionDiscovery, ProtocolError> {
    let raw = fs::read(path)?;
    let discovery: SessionDiscovery = serde_json::from_slice(&raw)?;
    discovery.validate()?;
    Ok(discovery)
}

/// Constructs a [`SessionDiscovery`] from `LOVELY_WS_*` environment variables if
/// all required variables are present and valid.
pub fn read_session_discovery_from_env() -> Option<SessionDiscovery> {
    let http_url = env::var(ENV_WS_URL).ok().filter(|s| !s.trim().is_empty())?;
    let ws_url = env::var(ENV_WS_WS_URL)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| derive_ws_url_from_http(&http_url));
    let token = env::var(ENV_WS_TOKEN).ok().filter(|s| !s.trim().is_empty())?;
    let session_id = env::var(ENV_WS_SESSION)
        .ok()
        .filter(|s| !s.trim().is_empty())?;
    let case_id = env::var(ENV_WS_CASE_ID)
        .ok()
        .filter(|s| !s.trim().is_empty());

    let discovery = SessionDiscovery {
        protocol_version: PROTOCOL_VERSION,
        session_id,
        http_url,
        ws_url,
        token,
        pid: 0,
        case_id,
        started_at: String::new(),
    };
    discovery.validate().ok()?;
    Some(discovery)
}

/// Resolves a session discovery record using the standard precedence:
/// 1. `LOVELY_WS_*` environment variables (when `session_id` is `None` or matches)
/// 2. `<bus_dir>/sessions/<session_id>.json` (when `session_id` is `Some`)
/// 3. `<bus_dir>/current.json` (when `session_id` is `None`)
pub fn resolve_session_discovery(
    session_id: Option<&str>,
    bus_dir_override: Option<&Path>,
) -> Result<Option<SessionDiscovery>, ProtocolError> {
    if let Some(env_discovery) = read_session_discovery_from_env() {
        let matches = match session_id {
            Some(requested) => env_discovery.session_id == requested,
            None => true,
        };
        if matches {
            return Ok(Some(env_discovery));
        }
    }

    let Some(bus_dir) = bus_dir_override
        .map(PathBuf::from)
        .or_else(discovery_bus_dir)
    else {
        return Ok(None);
    };

    if let Some(id) = session_id {
        let path = session_file_path(&bus_dir, id)?;
        if path.exists() {
            return Ok(Some(read_session_discovery_from_file(&path)?));
        }
        return Ok(None);
    }

    let current = current_session_file_path(&bus_dir);
    if current.exists() {
        return Ok(Some(read_session_discovery_from_file(&current)?));
    }

    Ok(None)
}

/// Removes a session discovery file and cleans up `current.json` only if it
/// still points to the same `session_id`.
pub fn remove_session_discovery(bus_dir: &Path, session_id: &str) -> Result<(), ProtocolError> {
    let path = session_file_path(bus_dir, session_id)?;
    if path.exists() {
        fs::remove_file(&path)?;
    }

    let current = current_session_file_path(bus_dir);
    if current.exists()
        && let Ok(existing) = read_session_discovery_from_file(&current)
        && existing.session_id == session_id
    {
        let _ = fs::remove_file(&current);
    }
    Ok(())
}

fn derive_ws_url_from_http(http_url: &str) -> String {
    let trimmed = http_url.trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}/ws")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}/ws")
    } else {
        trimmed.to_owned()
    }
}

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), ProtocolError> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("session.json");
    let pid = std::process::id();
    let tmp_path = target.with_file_name(format!(".{file_name}.{pid}.tmp"));

    fs::write(&tmp_path, bytes)?;
    set_owner_only_permissions(&tmp_path);

    if target.exists() {
        let _ = fs::remove_file(target);
    }
    fs::rename(&tmp_path, target)?;
    Ok(())
}

#[cfg(unix)]
fn set_owner_only_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_owner_only_permissions(_path: &Path) {}
