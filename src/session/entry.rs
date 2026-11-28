//! Raw JSONL entry types as written by Claude Code.
//!
//! Each line in a `.jsonl` session file is one of these variants.
//! Unknown entry kinds are preserved as `Unknown` so we never silently
//! drop lines during a fork write.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Top-level entry
// ---------------------------------------------------------------------------

/// Every line in a Claude Code session file.
///
/// We keep the raw `Value` for fields we do not need to inspect so that
/// a fork write can round-trip them without loss.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Entry {
    User(MessageEntry),
    Assistant(MessageEntry),
    System(SystemEntry),
    Attachment(AttachmentEntry),
    #[serde(rename = "ai-title")]
    AiTitle(AiTitleEntry),
    #[serde(rename = "last-prompt")]
    LastPrompt(LastPromptEntry),
    #[serde(rename = "queue-operation")]
    QueueOperation(Value),
    #[serde(rename = "cost-state")]
    CostState(Value),
    #[serde(rename = "atis-latch")]
    AtisLatch(Value),
    Mode(Value),
    #[serde(rename = "file-history-snapshot")]
    FileHistorySnapshot(Value),
    #[serde(rename = "file-history-delta")]
    FileHistoryDelta(Value),
    #[serde(other)]
    Unknown,
}

impl Entry {
    /// The `uuid` field, present on message and attachment entries.
    pub fn uuid(&self) -> Option<Uuid> {
        match self {
            Entry::User(m) | Entry::Assistant(m) => Some(m.uuid),
            Entry::Attachment(a) => Some(a.uuid),
            Entry::System(s) => Some(s.uuid),
            _ => None,
        }
    }

    /// The `parentUuid` field.
    pub fn parent_uuid(&self) -> Option<Uuid> {
        match self {
            Entry::User(m) | Entry::Assistant(m) => m.parent_uuid,
            Entry::Attachment(a) => a.parent_uuid,
            Entry::System(s) => s.parent_uuid,
            _ => None,
        }
    }

    /// Whether this entry belongs on the ancestor chain (has a uuid).
    pub fn is_chainable(&self) -> bool {
        self.uuid().is_some()
    }

    /// Whether this entry is a compaction boundary.
    pub fn is_compact_boundary(&self) -> bool {
        matches!(
            self,
            Entry::System(s) if s.subtype.as_deref() == Some("compact_boundary")
        )
    }

    /// Session-level entries that Claude Code re-creates on resume.
    /// We drop these when writing a fork.
    pub fn is_session_level_ephemeral(&self) -> bool {
        matches!(
            self,
            Entry::AiTitle(_)
                | Entry::LastPrompt(_)
                | Entry::QueueOperation(_)
                | Entry::CostState(_)
                | Entry::AtisLatch(_)
        )
    }
}

// ---------------------------------------------------------------------------
// Message entries (user / assistant)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageEntry {
    pub uuid: Uuid,
    #[serde(default)]
    pub parent_uuid: Option<Uuid>,
    pub session_id: String,
    pub cwd: String,
    #[serde(default)]
    pub is_sidechain: bool,

    /// The Messages-API message object (role + content).
    pub message: MessageObject,

    /// Set on user entries that carry a tool result.
    #[serde(default)]
    pub source_tool_assistant_uuid: Option<Uuid>,

    /// All other fields preserved for round-trip.
    #[serde(flatten)]
    pub extra: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageObject {
    pub role: String,
    #[serde(default)]
    pub content: MessageContent,
    /// All other fields (model, id, stop_reason, usage, …).
    #[serde(flatten)]
    pub extra: Value,
}

/// Content is either a plain string or a list of content blocks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    Text(String),
    Blocks(Vec<ContentBlock>),
}

impl Default for MessageContent {
    fn default() -> Self {
        MessageContent::Blocks(Vec::new())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    Text { text: String },
    ToolUse {
        id: String,
        name: String,
        #[serde(default)]
        input: Value,
    },
    ToolResult {
        tool_use_id: String,
        #[serde(default)]
        content: Value,
        #[serde(default)]
        is_error: bool,
    },
    Thinking {
        #[serde(default)]
        thinking: String,
        #[serde(default)]
        signature: Option<String>,
    },
    RedactedThinking {
        data: String,
    },
    #[serde(other)]
    Unknown,
}

// ---------------------------------------------------------------------------
// Attachment entries
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentEntry {
    pub uuid: Uuid,
    #[serde(default)]
    pub parent_uuid: Option<Uuid>,
    pub session_id: String,
    pub cwd: String,
    #[serde(default)]
    pub is_sidechain: bool,

    /// The raw attachment payload (we don't parse it further).
    #[serde(default)]
    pub attachment: Value,

    #[serde(flatten)]
    pub extra: Value,
}

// ---------------------------------------------------------------------------
// System entries (compact_boundary etc.)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemEntry {
    pub uuid: Uuid,
    #[serde(default)]
    pub parent_uuid: Option<Uuid>,
    #[serde(default)]
    pub logical_parent_uuid: Option<Uuid>,
    pub session_id: String,

    #[serde(default)]
    pub subtype: Option<String>,

    #[serde(flatten)]
    pub extra: Value,
}

// ---------------------------------------------------------------------------
// Session-level entries
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTitleEntry {
    pub session_id: String,
    pub ai_title: String,
    #[serde(flatten)]
    pub extra: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LastPromptEntry {
    pub session_id: String,
    pub last_prompt: String,
    pub leaf_uuid: Uuid,
    #[serde(flatten)]
    pub extra: Value,
}
