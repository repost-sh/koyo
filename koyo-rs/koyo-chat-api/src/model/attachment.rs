//! A file of a chat's its host keeps.

use serde::{Deserialize, Serialize};

use crate::ids::Time;

/// A file in the host's attachments folder, named there: a message's, or a picture a tool gave
/// back or an answer shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub file: String,
    pub name: String,
    pub mime: String,
    /// For a picture an answer shows: what it's written as there, the target of each image and link
    /// to it that differs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    /// When the host kept it, which it didn't always note.
    #[serde(default, rename = "keptAt", skip_serializing_if = "Option::is_none")]
    pub kept_at: Option<Time>,
    /// For a picture an answer shows: what the answer calls it, where that's more than its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Attachment {
    /// The file the host names `file`, called `name`, of type `mime`: all there is to say of one a
    /// message attaches.
    pub fn new(
        file: impl Into<String>,
        name: impl Into<String>,
        mime: impl Into<String>,
    ) -> Attachment {
        Attachment {
            file: file.into(),
            name: name.into(),
            mime: mime.into(),
            sources: Vec::new(),
            kept_at: None,
            title: None,
        }
    }

    /// Whether it's a picture, which a chat shows and opens as one.
    pub fn is_picture(&self) -> bool {
        self.mime.starts_with("image/")
    }
}
