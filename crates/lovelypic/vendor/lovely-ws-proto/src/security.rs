//! Loopback, origin, session-id, and constant-time comparison security helpers.

use std::hint::black_box;

use crate::ProtocolError;

/// Constant-time byte-slice equality helper for bearer tokens and secrets.
///
/// Iterates over `max(a.len(), b.len())` bytes without early exit on byte mismatch.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let max_len = a.len().max(b.len());
    let mut diff: u8 = if a.len() == b.len() { 0 } else { 1 };
    for i in 0..max_len {
        let lhs = if i < a.len() { a[i] } else { 0 };
        let rhs = if i < b.len() { b[i] } else { 0 };
        diff |= lhs ^ rhs;
    }
    black_box(diff) == 0
}

/// Strictly validates that `host` refers to a canonical loopback host.
///
/// Allows only:
/// - `127.0.0.1`
/// - `::1`
/// - `[::1]`
/// - `localhost` (ASCII case-insensitive)
///
/// Rejects `0.0.0.0`, wildcard binds, LAN IPs, alternate numeric IP encodings,
/// subdomains (`localhost.evil.com`), ports, userinfo, and whitespace.
pub fn validate_loopback_host(host: &str) -> bool {
    if host.is_empty() || host.bytes().any(|b| b.is_ascii_whitespace()) {
        return false;
    }
    host == "127.0.0.1"
        || host == "::1"
        || host == "[::1]"
        || host.eq_ignore_ascii_case("localhost")
}

/// Validates that a URL string uses `http`, `https`, `ws`, or `wss` targeting a
/// canonical loopback host with an optional valid port and no embedded userinfo.
pub fn validate_loopback_url(url: &str) -> Result<(), ProtocolError> {
    if url.is_empty() || url.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace()) {
        return Err(ProtocolError::InvalidLoopbackUrl(url.to_owned()));
    }

    let Some((scheme, rest)) = url.split_once("://") else {
        return Err(ProtocolError::InvalidLoopbackUrl(url.to_owned()));
    };

    let valid_scheme = scheme.eq_ignore_ascii_case("http")
        || scheme.eq_ignore_ascii_case("https")
        || scheme.eq_ignore_ascii_case("ws")
        || scheme.eq_ignore_ascii_case("wss");
    if !valid_scheme {
        return Err(ProtocolError::InvalidLoopbackUrl(url.to_owned()));
    }

    let authority = rest.split(&['/', '?', '#'][..]).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(ProtocolError::InvalidLoopbackUrl(url.to_owned()));
    }

    let (host, port_opt) = split_authority(authority)
        .ok_or_else(|| ProtocolError::InvalidLoopbackUrl(url.to_owned()))?;

    if !validate_loopback_host(host) {
        return Err(ProtocolError::InvalidLoopbackUrl(url.to_owned()));
    }

    if let Some(port_str) = port_opt {
        parse_valid_port(port_str)
            .ok_or_else(|| ProtocolError::InvalidLoopbackUrl(url.to_owned()))?;
    }

    Ok(())
}

/// Validates an HTTP/WebSocket `Origin` header to defend the loopback bus
/// against Cross-Site WebSocket Hijacking (CSWSH) and DNS-rebinding CSRF.
///
/// - `None` is accepted because native Rust/CLI/GPUI clients do not send `Origin`.
/// - `Some(origin)` is accepted only for canonical loopback origins
///   (`http(s)://127.0.0.1[:port]`, `http(s)://localhost[:port]`,
///   `http(s)://[::1][:port]`) and Tauri 2 desktop origins
///   (`https://tauri.localhost`, `http://tauri.localhost`, `tauri://localhost`).
/// - Rejects `"null"`, `file://`, paths/queries/userinfo, and any external origin.
pub fn validate_origin(origin: Option<&str>) -> bool {
    let Some(raw) = origin else {
        return true;
    };
    if raw.is_empty()
        || raw.eq_ignore_ascii_case("null")
        || raw.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return false;
    }

    let Some((scheme, authority)) = raw.split_once("://") else {
        return false;
    };

    // An Origin header must never contain a path, query, fragment, or userinfo.
    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('@')
    {
        return false;
    }

    let Some((host, port_opt)) = split_authority(authority) else {
        return false;
    };

    if let Some(port_str) = port_opt
        && parse_valid_port(port_str).is_none()
    {
        return false;
    }

    if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") {
        if validate_loopback_host(host) {
            return true;
        }
        if host.eq_ignore_ascii_case("tauri.localhost") && port_opt.is_none() {
            return true;
        }
        return false;
    }

    if scheme.eq_ignore_ascii_case("tauri") {
        return host.eq_ignore_ascii_case("localhost") && port_opt.is_none();
    }

    false
}

/// Validates a workstation session identifier (`1..=128` ASCII `[A-Za-z0-9_-]`),
/// preventing path traversal when constructing discovery filenames.
pub fn validate_session_id(session_id: &str) -> bool {
    !session_id.is_empty()
        && session_id.len() <= 128
        && session_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn split_authority(authority: &str) -> Option<(&str, Option<&str>)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let close = rest.find(']')?;
        let host = &authority[..=close + 1];
        let after = &rest[close + 1..];
        if after.is_empty() {
            Some((host, None))
        } else if let Some(port) = after.strip_prefix(':') {
            Some((host, Some(port)))
        } else {
            None
        }
    } else if let Some((host, port)) = authority.rsplit_once(':') {
        // Reject unbracketed IPv6 literals containing multiple colons.
        if host.contains(':') {
            return None;
        }
        Some((host, Some(port)))
    } else {
        Some((authority, None))
    }
}

fn parse_valid_port(port_str: &str) -> Option<u16> {
    if port_str.is_empty() || !port_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port = port_str.parse::<u16>().ok()?;
    if port == 0 {
        None
    } else {
        Some(port)
    }
}
