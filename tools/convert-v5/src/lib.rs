// SPDX-License-Identifier: AGPL-3.0-or-later
//! The one-time converter of v5 label documents to Studio v6 documents.
//!
//! Story E1-12 adds the converter itself. Until then the crate holds the v5
//! corpus it is tested on (`fixtures/v5`, written by mb-studio's
//! `tools/convert-v5-corpus`) and the thermal output users get today for each
//! corpus file (`fixtures/expected/<name>.thermal.json`, written and checked by
//! `tests/thermal_records.rs`).
