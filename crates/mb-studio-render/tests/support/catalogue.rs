// SPDX-License-Identifier: AGPL-3.0-or-later
//! The catalogue check of `schema/studio-output-profile.md`: the printer models
//! and media presets of a document's output profiles against mb-printer-core's
//! bundled catalogue, through its public API (`capabilities::by_id` and
//! `media::presets_for`).
//!
//! The schema and the model rules leave these ids to mb-printer-core, which
//! checks them when a job is prepared (rule 10 of `schema/studio-v6.md`,
//! decision D4). This check keeps the documents Studio ships, the fixtures and
//! later the v5 converter's output, to ids that such a job would accept.
//!
//! It is a file of its own so that the converter's tests (E1-12 to E1-18) can
//! run it on what the converter writes, with
//! `#[path = "<to>/crates/mb-studio-render/tests/support/catalogue.rs"] mod catalogue;`.
//! The including crate needs mb-printer-core and mb-studio-render with its
//! `model` feature.

use mb_printer_core::{capabilities, media};
use mb_studio_render::model::StudioDocument;

/// One message for each printer model and media preset in `document`'s output
/// profiles that mb-printer-core's catalogue does not know; empty when it
/// knows them all.
///
/// - `printer.model` is the id of a printer definition in
///   `crates/mb-printer-core/data/printers.json`.
/// - `media.preset` is the id of a preset that the profile's model can carry,
///   as `media::presets_for` lists them. Preset ids belong to a model (`50x30`
///   is a Phomemo roll, `62` a Brother DK roll), so a preset without a model
///   is reported too. A preset of an unknown model is not looked up: the
///   model is reported instead.
pub fn unknown_catalogue_ids(document: &StudioDocument) -> Vec<String> {
    let mut problems = Vec::new();
    for profile in &document.outputs {
        let id = profile.id.as_str();
        let model = profile
            .printer
            .as_ref()
            .and_then(|printer| printer.model.as_ref())
            .map(|model| model.as_str());
        let preset = profile
            .media
            .as_ref()
            .and_then(|media| media.preset.as_ref())
            .map(|preset| preset.as_str());
        let definition = model.and_then(capabilities::by_id);
        if let (Some(model), None) = (model, &definition) {
            problems.push(format!(
                "output {id}: printer model {model:?} is not in mb-printer-core's catalogue"
            ));
        }
        match (preset, model, &definition) {
            (Some(preset), None, _) => problems.push(format!(
                "output {id}: media preset {preset:?} names no printer model, and preset ids belong to a model"
            )),
            (Some(preset), Some(model), Some(definition))
                if !media::presets_for(definition)
                    .iter()
                    .any(|known| known.id == preset) =>
            {
                problems.push(format!(
                    "output {id}: media preset {preset:?} is not one that printer model {model:?} can carry"
                ));
            }
            _ => {}
        }
    }
    problems
}
