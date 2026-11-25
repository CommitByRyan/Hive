//! Ephemeral `agent.delta` frames broadcast to desktop clients.
//!
//! Deltas are never persisted: they carry token-level (or coarse) streaming
//! progress that the client merges into the current turn and reconciles by
//! re-pulling the transcript on disconnect. They do not occupy `events.seq`.

use hive_types::{AgentSessionId, AttemptNo, MissionId, NodeId, TurnId};
use serde::Serialize;

/// The wire `kind` of one `agent.delta` frame. Serialized as snake_case to
/// match `FRONTEND_CONTRACT.md` §4.4.2.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentDeltaKind {
    Text,
    ToolCallStart,
    ToolCallEnd,
    ToolResult,
    Finish,
    Error,
}

impl AgentDeltaKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::ToolCallStart => "tool_call_start",
            Self::ToolCallEnd => "tool_call_end",
            Self::ToolResult => "tool_result",
            Self::Finish => "finish",
            Self::Error => "error",
        }
    }
}

/// One ephemeral streaming frame. All optional fields are omitted when `None`.
#[derive(Clone, Debug, Serialize)]
pub struct AgentDelta {
    pub mission_id: MissionId,
    pub node_id: NodeId,
    pub session_id: AgentSessionId,
    pub turn_id: TurnId,
    pub attempt_no: AttemptNo,
    /// Message ordinal within the turn. Advisory: the persisted transcript in
    /// V7 `agent_messages` is authoritative, and the client re-pulls it on
    /// disconnect rather than using `index` as a durable cursor.
    pub index: u32,
    pub kind: AgentDeltaKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    pub model: String,
    pub created_at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}
