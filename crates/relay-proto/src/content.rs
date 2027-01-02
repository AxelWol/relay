use crate::*;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// What a person actually sends. Plain JSON in open channels, ciphertext everywhere else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Content {
    Text {
        body: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<EventId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mentions: Vec<UserAddr>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<Attachment>,
    },
    Edit { target: EventId, body: String },
    Reaction { target: EventId, emoji: String, #[serde(default)] remove: bool },
    /// Asks members to add someone who has no device yet. Counts only if it came encrypted, from
    /// somebody who may add people, and is newer than the last time that person came or went.
    /// Otherwise a malicious server could smuggle a listener into the group with it.
    Invite { user: UserAddr },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub blob: BlobId,
    /// Server that stores the file.
    pub server: String,
    pub name: String,
    pub mime: String,
    /// Size of the original file in bytes.
    pub size: u64,
    /// File key; absent in open channels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<B64>,
    /// SHA-256 of the original file. In encrypted channels every recipient knows the key, so without
    /// this one of them could swap the file together with a server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<B64>,
    /// Text alternative for people who cannot see the image or hear the audio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<String>,
}

/// What the sending device knew. Part of what is signed and encrypted, next to the [`Content`], as
/// `log`. Lets everybody notice if messages are missing or others see something else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Log {
    /// Counts the messages of one device in one channel. 1 begins a new series.
    pub n: u64,
    /// By the clock of the sender.
    pub at: DateTime<Utc>,
    pub seen: Mark,
}
/// How somebody saw a conversation: the running hash over the events after position `from` up to
/// and including `seq`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub from: i64,
    pub seq: i64,
    pub hash: B64,
}
/// Signed and encrypted by whoever deletes a message in an encrypted channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Deletion {
    pub target: EventId,
    /// Digest of the deleted message, so that the running hash goes on without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<B64>,
}

impl Content {
    pub fn text(body: impl Into<String>) -> Self {
        Self::Text { body: body.into(), reply_to: None, mentions: vec![], attachments: vec![] }
    }

    /// Words the server indexes in open channels. File names also count in parts, so that
    /// "report" finds "report-2026.pdf".
    pub fn search_text(&self) -> Option<String> {
        let Self::Text { body, attachments, .. } = self else { return None };
        let mut s = body.clone();
        for a in attachments {
            s += &format!(" {} {}", a.name, a.name.replace(['.', '_', '-'], " "));
        }
        Some(s)
    }

    /// Rejects content that no honest client produces.
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Text { body, attachments, mentions, .. } => {
                if body.len() > MAX_BODY_BYTES {
                    return Err("message is too long");
                }
                if body.trim().is_empty() && attachments.is_empty() {
                    return Err("message is empty");
                }
                if attachments.len() > 20 || mentions.len() > 200 {
                    return Err("too many attachments or mentions");
                }
                if attachments.iter().any(|a| a.name.len() > 255 || a.mime.len() > 127
                    || a.alt.as_ref().is_some_and(|t| t.len() > 2000)) {
                    return Err("attachment description is too long");
                }
            }
            Self::Edit { body, .. } if body.trim().is_empty() => return Err("message is empty"),
            Self::Edit { body, .. } if body.len() > MAX_BODY_BYTES => return Err("message is too long"),
            Self::Reaction { emoji, .. } if emoji.is_empty() || emoji.len() > 32 => return Err("invalid reaction"),
            _ => {}
        }
        Ok(())
    }
}

/// MIME types a client may display inline. Everything else is offered as a download only, because
/// types such as SVG or HTML can carry scripts.
pub fn is_inline_safe(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/avif"
        | "video/mp4" | "video/webm" | "video/ogg" | "audio/mpeg" | "audio/ogg" | "audio/mp4"
        | "audio/webm" | "audio/wav" | "audio/flac")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_text() {
        assert!(Content::text("hi").validate().is_ok());
        assert!(Content::text("  \n").validate().is_err());
        assert!(Content::text("x".repeat(MAX_BODY_BYTES + 1)).validate().is_err());
        assert!(Content::Reaction { target: EventId::new(), emoji: String::new(), remove: false }.validate().is_err());
    }

    #[test]
    fn scriptable_types_are_never_inline() {
        for m in ["image/svg+xml", "text/html", "application/pdf", "application/xhtml+xml", "IMAGE/PNG "] {
            assert!(!is_inline_safe(m), "{m}");
        }
        assert!(is_inline_safe("image/png"));
    }
}
