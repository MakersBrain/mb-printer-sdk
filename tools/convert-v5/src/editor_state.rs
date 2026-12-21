// SPDX-License-Identifier: AGPL-3.0-or-later
//! The editor state of a v5 file, `extensions["makersbrain.editor:state"]`,
//! which only mb-studio's TypeScript reads today.
//!
//! E1-12 reads the three fields of the document header, as
//! `decodeEditorMetadata` does (mb-studio
//! `packages/studio-editor/src/engine/editor-metadata.ts:267-275`): the state
//! counts only when it is a JSON object, and each field only when it is a
//! string. Unlike `completeEditorMetadata` (`:198-202`), a missing field
//! stays missing: the converter never invents an id with `uuid()` or a time
//! with `new Date()`. A state that is not an object is ignored, as the editor
//! ignores it, with the notice `editor_state.ignored`. E1-13 ports the rest
//! of the decoder here.

use serde_json::Value;

use crate::report::{Notice, NoticeCode, Report};

/// The extension key of the editor state.
pub(crate) const KEY: &str = "makersbrain.editor:state";

/// The fields of the editor state that the converter reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EditorState {
    /// `id`, when it is a string.
    pub id: Option<String>,
    /// `createdAt`, when it is a string.
    pub created_at: Option<String>,
    /// `modifiedAt`, when it is a string.
    pub modified_at: Option<String>,
    /// What the state was when the file has one that is not an object, such
    /// as "a string": the editor ignores it, and the converter reports it.
    pub ignored: Option<&'static str>,
}

impl EditorState {
    /// Reads the state as `decodeEditorMetadata` does. Anything but an
    /// object is no state at all.
    pub(crate) fn decode(value: Option<&Value>) -> Self {
        let state = match value {
            None => return Self::default(),
            Some(Value::Object(state)) => state,
            Some(other) => {
                return Self {
                    ignored: Some(kind(other)),
                    ..Self::default()
                };
            }
        };
        let string = |key: &str| state.get(key).and_then(Value::as_str).map(str::to_owned);
        Self {
            id: string("id"),
            created_at: string("createdAt"),
            modified_at: string("modifiedAt"),
            ignored: None,
        }
    }

    /// The `editor_state.ignored` notice, for a state that is not an object.
    /// It names the JSON type found, nothing of its content.
    pub(crate) fn report(&self, report: &mut Report) {
        if let Some(kind) = self.ignored {
            report.push(Notice::document(
                NoticeCode::EditorStateIgnored,
                format!(
                    "The editor state (extension {KEY}) is {kind}, not an object; it is \
                     ignored, as the editor ignores it."
                ),
            ));
        }
    }
}

/// The JSON type of `value`, with its article.
fn kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}
