//! JSON-RPC 2.0 wire envelope and bounded frame encoding/decoding.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::{MAX_FRAME_BYTES, ProtocolError};

/// JSON-RPC specification version string.
pub const JSONRPC_VERSION: &str = "2.0";

/// Universal Result Provider JSON-RPC 2.0 method names (`dataset.*`).
pub const METHOD_DATASET_CATALOG: &str = "dataset.catalog";
pub const METHOD_DATASET_QUERY: &str = "dataset.query";
pub const METHOD_DATASET_DETAIL: &str = "dataset.detail";
pub const METHOD_DATASET_ARTIFACT: &str = "dataset.artifact";
pub const METHOD_DATASET_ANALYZE: &str = "dataset.analyze";

/// Returns `true` if `method` is one of the canonical `dataset.*` RPC methods.
pub fn is_dataset_method(method: &str) -> bool {
    matches!(
        method,
        METHOD_DATASET_CATALOG
            | METHOD_DATASET_QUERY
            | METHOD_DATASET_DETAIL
            | METHOD_DATASET_ARTIFACT
            | METHOD_DATASET_ANALYZE
    )
}

/// Standard JSON-RPC 2.0 and Workstation application error codes.
pub mod error_codes {
    pub const PARSE_ERROR: i32 = -32700;
    pub const INVALID_REQUEST: i32 = -32600;
    pub const METHOD_NOT_FOUND: i32 = -32601;
    pub const INVALID_PARAMS: i32 = -32602;
    pub const INTERNAL_ERROR: i32 = -32603;

    // Workstation application-reserved codes (-32000..-32099)
    pub const UNAUTHORIZED: i32 = -32001;
    pub const UNSUPPORTED_VERSION: i32 = -32002;
    pub const FRAME_TOO_LARGE: i32 = -32003;
    pub const LICENSE_REQUIRED: i32 = -32004;
    pub const SESSION_MISMATCH: i32 = -32005;
    pub const CASE_LOCKED: i32 = -32006;
    pub const RATE_LIMITED: i32 = -32007;
}

/// JSON-RPC 2.0 request/response correlation identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RpcId {
    Number(u64),
    String(String),
}

impl From<u64> for RpcId {
    fn from(value: u64) -> Self {
        Self::Number(value)
    }
}

impl From<String> for RpcId {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for RpcId {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

fn default_jsonrpc() -> String {
    JSONRPC_VERSION.to_owned()
}

/// JSON-RPC 2.0 request expecting a matching [`RpcResponse`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcRequest {
    #[serde(default = "default_jsonrpc")]
    pub jsonrpc: String,
    pub id: RpcId,
    pub method: String,
    #[serde(default = "default_params")]
    pub params: Value,
}

fn default_params() -> Value {
    Value::Null
}

impl RpcRequest {
    pub fn new(id: impl Into<RpcId>, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: id.into(),
            method: method.into(),
            params,
        }
    }

    pub fn from_payload<T: Serialize>(
        id: impl Into<RpcId>,
        method: impl Into<String>,
        payload: &T,
    ) -> Result<Self, ProtocolError> {
        Ok(Self::new(id, method, serde_json::to_value(payload)?))
    }

    pub fn parse_params<T: for<'de> Deserialize<'de>>(&self) -> Result<T, ProtocolError> {
        Ok(serde_json::from_value(self.params.clone())?)
    }
}

/// JSON-RPC 2.0 error payload carried inside [`RpcResponse`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    pub fn with_data(code: i32, message: impl Into<String>, data: Value) -> Self {
        Self {
            code,
            message: message.into(),
            data: Some(data),
        }
    }
}

/// JSON-RPC 2.0 response matched to an [`RpcRequest`] by `id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcResponse {
    #[serde(default = "default_jsonrpc")]
    pub jsonrpc: String,
    pub id: Option<RpcId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    pub fn ok(id: impl Into<RpcId>, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id: Some(id.into()),
            result: Some(result),
            error: None,
        }
    }

    pub fn ok_payload<T: Serialize>(
        id: impl Into<RpcId>,
        payload: &T,
    ) -> Result<Self, ProtocolError> {
        Ok(Self::ok(id, serde_json::to_value(payload)?))
    }

    pub fn err(id: Option<RpcId>, error: RpcError) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }

    pub fn is_ok(&self) -> bool {
        self.error.is_none()
    }
}

/// JSON-RPC 2.0 one-way notification (no `id`, no response expected).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcNotification {
    #[serde(default = "default_jsonrpc")]
    pub jsonrpc: String,
    pub method: String,
    #[serde(default = "default_params")]
    pub params: Value,
}

impl RpcNotification {
    pub fn new(method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_owned(),
            method: method.into(),
            params,
        }
    }

    pub fn from_payload<T: Serialize>(
        method: impl Into<String>,
        payload: &T,
    ) -> Result<Self, ProtocolError> {
        Ok(Self::new(method, serde_json::to_value(payload)?))
    }

    pub fn parse_params<T: for<'de> Deserialize<'de>>(&self) -> Result<T, ProtocolError> {
        Ok(serde_json::from_value(self.params.clone())?)
    }
}

/// Discriminated JSON-RPC 2.0 wire message envelope.
#[derive(Debug, Clone, PartialEq)]
pub enum WireMessage {
    Request(RpcRequest),
    Response(RpcResponse),
    Notification(RpcNotification),
}

impl WireMessage {
    /// Serializes this wire message to JSON while enforcing [`MAX_FRAME_BYTES`].
    pub fn encode_frame(&self) -> Result<String, ProtocolError> {
        self.validate_version()?;
        let encoded = serde_json::to_string(self)?;
        if encoded.len() > MAX_FRAME_BYTES {
            return Err(ProtocolError::FrameTooLarge {
                actual: encoded.len(),
                max: MAX_FRAME_BYTES,
            });
        }
        Ok(encoded)
    }

    /// Decodes a wire message from raw bytes while enforcing [`MAX_FRAME_BYTES`]
    /// and strict JSON-RPC 2.0 envelope structure.
    pub fn decode_frame(bytes: &[u8]) -> Result<Self, ProtocolError> {
        if bytes.len() > MAX_FRAME_BYTES {
            return Err(ProtocolError::FrameTooLarge {
                actual: bytes.len(),
                max: MAX_FRAME_BYTES,
            });
        }
        let value: Value = serde_json::from_slice(bytes)?;
        Self::from_json_value(value)
    }

    /// Validates and classifies an already-parsed JSON object into a [`WireMessage`].
    pub fn from_json_value(value: Value) -> Result<Self, ProtocolError> {
        let obj = value.as_object().ok_or_else(|| {
            ProtocolError::InvalidWireMessage("top-level JSON-RPC message must be an object".into())
        })?;

        let version = obj.get("jsonrpc").and_then(Value::as_str).ok_or_else(|| {
            ProtocolError::InvalidWireMessage("missing string field 'jsonrpc'".into())
        })?;
        if version != JSONRPC_VERSION {
            return Err(ProtocolError::InvalidJsonRpcVersion(version.to_owned()));
        }

        let has_method = obj.contains_key("method");
        let has_id = obj.contains_key("id");
        let has_result = obj.contains_key("result");
        let has_error = obj.contains_key("error");

        if has_method {
            if has_result || has_error {
                return Err(ProtocolError::InvalidWireMessage(
                    "message cannot contain both 'method' and 'result'/'error'".into(),
                ));
            }
            if has_id {
                let req: RpcRequest = serde_json::from_value(value)?;
                if req.method.is_empty() {
                    return Err(ProtocolError::InvalidWireMessage(
                        "request 'method' must not be empty".into(),
                    ));
                }
                Ok(Self::Request(req))
            } else {
                let notif: RpcNotification = serde_json::from_value(value)?;
                if notif.method.is_empty() {
                    return Err(ProtocolError::InvalidWireMessage(
                        "notification 'method' must not be empty".into(),
                    ));
                }
                Ok(Self::Notification(notif))
            }
        } else {
            if has_result == has_error {
                return Err(ProtocolError::InvalidWireMessage(
                    "response must contain exactly one of 'result' or 'error'".into(),
                ));
            }
            if !has_id {
                return Err(ProtocolError::InvalidWireMessage(
                    "response must contain 'id' field".into(),
                ));
            }
            let resp: RpcResponse = serde_json::from_value(value)?;
            Ok(Self::Response(resp))
        }
    }

    fn validate_version(&self) -> Result<(), ProtocolError> {
        let v = match self {
            Self::Request(r) => r.jsonrpc.as_str(),
            Self::Response(r) => r.jsonrpc.as_str(),
            Self::Notification(n) => n.jsonrpc.as_str(),
        };
        if v != JSONRPC_VERSION {
            return Err(ProtocolError::InvalidJsonRpcVersion(v.to_owned()));
        }
        Ok(())
    }
}

impl Serialize for WireMessage {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Request(req) => req.serialize(serializer),
            Self::Response(resp) => resp.serialize(serializer),
            Self::Notification(notif) => notif.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for WireMessage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Self::from_json_value(value).map_err(serde::de::Error::custom)
    }
}
