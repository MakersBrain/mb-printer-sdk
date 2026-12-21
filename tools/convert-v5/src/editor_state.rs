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
//! with `new Date()`. E1-13 ports the rest of the decoder here.

use serde_json::Value;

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
}

impl EditorState {
    /// Reads the state as `decodeEditorMetadata` does. Anything but an
    /// object is no state at all.
    pub(crate) fn decode(value: Option<&Value>) -> Self {
        let Some(Value::Object(state)) = value else {
            return Self::default();
        };
        let string = |key: &str| state.get(key).and_then(Value::as_str).map(str::to_owned);
        Self {
            id: string("id"),
            created_at: string("createdAt"),
            modified_at: string("modifiedAt"),
        }
    }
}
