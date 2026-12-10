use crate::{HostOperation, SearchResult, Settings, View};
use serde::{Deserialize, Serialize};

/// Identifiers are scoped to one host process. Zero is reserved for initialization.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    jsonrpc: Version,
    pub id: u64,
    #[serde(flatten)]
    pub method: Method,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum Version {
    #[serde(rename = "2.0")]
    V2,
}

impl Request {
    /// Encode a call with the required JSON-RPC version.
    pub fn new(id: u64, method: Method) -> Self {
        Self {
            jsonrpc: Version::V2,
            id,
            method,
        }
    }
}

/// Each call has a final response, including control messages.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum Method {
    Initialize {
        protocol_version: u32,
        settings: Settings,
    },
    Search(Search),
    Cancel {
        request_id: u64,
    },
    #[serde(rename = "command/execute")]
    CommandExecute(Invocation),
    #[serde(rename = "action/execute")]
    ActionExecute(Invocation),
    #[serde(rename = "view/event")]
    ViewEvent(Invocation),
    #[serde(rename = "view/page")]
    ViewPage(Invocation),
    #[serde(rename = "config/update")]
    ConfigUpdate {
        settings: Settings,
    },
    Shutdown,
}

/// A bounded search; context is opaque to the host.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Search {
    pub session_id: u64,
    pub query_id: u64,
    pub query: String,
    pub limit: usize,
    pub timeout_ms: u64,
    pub context: Option<String>,
}

/// Explicit command, selected object action, form change or page request.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Invocation {
    pub session_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_window: Option<u64>,
    pub action_id: String,
    pub result_id: Option<String>,
    pub view_id: Option<String>,
    #[serde(default)]
    pub values: Settings,
    pub cursor: Option<String>,
}

/// Notifications must match all three host-issued identifiers.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Batch {
    pub request_id: u64,
    pub session_id: u64,
    pub query_id: u64,
    pub results: Vec<SearchResult>,
}

/// A single, final disposition of an operation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Ready { protocol_version: u32 },
    None,
    Notification(String),
    RefreshSearch(String),
    Practice(Vec<String>),
    HostOperation(HostOperation),
    PushView(View),
    ReplaceView(View),
    UpdateView(View),
    RequestConfirmation { message: String, action_id: String },
}

/// JSON-RPC error suitable for display. Omit credentials and raw diagnostic data.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RpcError {
    pub code: i32,
    pub message: String,
}

impl RpcError {
    /// Application-defined server error.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            code: -32000,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RpcError {}

/// Host-facing responses and notifications, excluding transport metadata.
#[derive(Clone, Debug)]
pub enum Response {
    Success { id: u64, result: Outcome },
    Failure { id: u64, error: RpcError },
    Results(Batch),
    Progress { request_id: u64, message: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    jsonrpc: Version,
    id: Option<u64>,
    result: Option<Outcome>,
    error: Option<RpcError>,
    method: Option<String>,
    params: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct Progress {
    request_id: u64,
    message: String,
}

impl<'de> Deserialize<'de> for Response {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let e = Envelope::deserialize(d)?;
        let Version::V2 = e.jsonrpc;
        match (e.id, e.result, e.error, e.method.as_deref(), e.params) {
            (Some(id), Some(result), None, None, None) => Ok(Self::Success { id, result }),
            (Some(id), None, Some(error), None, None) => Ok(Self::Failure { id, error }),
            (None, None, None, Some("search/results"), Some(p)) => serde_json::from_value(p)
                .map(Self::Results)
                .map_err(Error::custom),
            (None, None, None, Some("notification/progress"), Some(p)) => {
                let Progress {
                    request_id,
                    message,
                } = serde_json::from_value(p).map_err(Error::custom)?;
                Ok(Self::Progress {
                    request_id,
                    message,
                })
            }
            _ => Err(Error::custom("invalid response envelope")),
        }
    }
}

impl Serialize for Response {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(3))?;
        map.serialize_entry("jsonrpc", "2.0")?;
        match self {
            Self::Success { id, result } => {
                map.serialize_entry("id", id)?;
                map.serialize_entry("result", result)?;
            }
            Self::Failure { id, error } => {
                map.serialize_entry("id", id)?;
                map.serialize_entry("error", error)?;
            }
            Self::Results(batch) => {
                map.serialize_entry("method", "search/results")?;
                map.serialize_entry("params", batch)?;
            }
            Self::Progress {
                request_id,
                message,
            } => {
                map.serialize_entry("method", "notification/progress")?;
                map.serialize_entry(
                    "params",
                    &Progress {
                        request_id: *request_id,
                        message: message.clone(),
                    },
                )?;
            }
        }
        map.end()
    }
}
