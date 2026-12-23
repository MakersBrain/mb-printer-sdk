// SPDX-License-Identifier: AGPL-3.0-or-later
//! Rows O1 to O6 and D1 to D4 of Appendix C: the thermal output profile and
//! the document's data. Story E1-17.
//!
//! Everything is read from the [`EditorView`](crate::EditorView), the file as
//! the editor reads it and prints it.
//!
//! - O1: one profile, [`PROFILE_ID`], `kind: thermal`, `colour.space: mono`.
//!   `defaultOutput` is left out: with one profile it means the same.
//! - O2: `dpi` is the v5 `media.dpi`; `media.printableBounds` is written only
//!   when it differs from the page (x and y 0, the page's size). A DPI
//!   outside v6's 72 to 2,400 refuses the file
//!   ([`Refusal::NotRepresentable`]): no other value prints the same dots.
//! - O3: continuous media (M2: the page is a rectangle) gets
//!   `media.continuous` from the settings the editor prints with:
//!   `continuousSettings`, or, when the file has none, the editor's
//!   `defaultContinuousSettings` (`core/continuous.ts:40-49`): a fixed length
//!   of the media height, margins of 2 mm, a length per record. Lengths go to
//!   micrometres half away from zero. Settings the editor refuses to print
//!   (`validateContinuousMedia` and `resolveContinuousDocument`,
//!   `output/continuous-media.ts:137`, `:182`) and v6 cannot hold refuse the
//!   file: a fixed length of 0 in fixed mode, a preferred minimum above the
//!   maximum. A fixed length of 0 in fit-content mode, where nothing uses
//!   it, is left out.
//! - O4: `raster` is the dither the editor prints with
//!   ([`EditorView::print_dither`](crate::EditorView::print_dither)), the
//!   algorithm and the threshold both written: `auto` and 128 for a file with
//!   neither a render dither nor an image dither, as the editor prints it,
//!   where the SDK alone would use `Threshold(128)` (`render.rs:42`).
//! - O5: registration marks shown become `marks.registration: generic`. A
//!   thermal output draws no marks (S5), as v5 printing never drew them; only
//!   SVG export did (`formats/svg-export.ts:29`).
//! - O6: no `printer`: the file holds no printer model or density. v5 has no
//!   density field, in the file or in the editor state, so none can exceed
//!   the 8 that `printer.density` allows (S11).
//!
//! The name is `Thermal <width> × <height> mm, <dpi> dpi`, the page's width
//! and height in millimetres as JavaScript's `String(number)` writes them
//! (`63.5`, `33.9`, `50`), as the editor shows a label size in its library,
//! its source details and the Sheets review (`${media.width} × ...`). The
//! status bar's one decimal (`StatusBar.svelte:8`) is not used: it would give
//! a 63.25 mm and a 63.3 mm label the same name.
//!
//! Data (D1 to D4) come from the editor's template, which the view has already
//! read as `fromSdkDocument` does (`sdk-document.ts:556-571`): the file's
//! fields and labels over the saved ones, and the derived columns that v5
//! flattened into the fields and records taken out again (`restoreTemplate`,
//! `editor-metadata.ts:129-140`).
//!
//! - D1: `data.fields` in order, each with the editor's label when it has
//!   one. A key listed twice is written once, where it first appears: labels
//!   and record values are keyed by the key, so nothing is lost. A label
//!   longer than v6's 256 characters (code points) keeps its first 256, with
//!   `data.label_cut`: labels never print, and the editor shows them only in
//!   its quantity review (`QuantityReview.svelte:65`). A label of a derived
//!   column, which v6 has no field for, is not written; when it differs from
//!   the column's name, which v5 writes as the label of a column without one
//!   (`sdk-document.ts:352-355`), it is reported with `data.label_dropped`.
//! - D2: `data.derived` in order.
//! - D3: `data.quantityField` and `data.records`.
//! - D4: `data.previewRecord` is `currentRecord` as the editor's print path
//!   reads it (`output/output-preparation.ts:104`): at least 0 and at most
//!   the last record. Within those bounds, which the editor keeps, it is the
//!   file's value.
//!
//! A file without a template has no `data`. A template value v6 cannot hold
//! refuses the file ([`Refusal::NotRepresentable`]): more than 512 fields, a
//! key or derived name that is empty or longer than 1,024 characters, an
//! empty expression or one longer than 4,096, a derived name used twice, a
//! quantity field that names no field and no derived column, or a record
//! value longer than 65,536 characters. Cutting or dropping any of them would
//! change the data the label prints. The messages give indices and lengths,
//! never the values.
//!
//! Whether a derived expression parses (rule 8 of `studio-v6.md`) is not
//! checked yet, as E1-14 does not check barcode and QR data: an expression
//! that either evaluator refuses makes the output fail `model::validate`.

use mb_studio_render::model::StudioDocument;
use serde_json::{Map, Value, json};

use crate::editor_view::{
    BatchLengthMode, ContinuousSettings, EditorView, LabelShape, LengthMode, Template,
};
use crate::js::{mm, number_string};
use crate::read::{Refusal, Source};
use crate::report::{Notice, NoticeCode, Report};

/// The id of the one profile a v5 file gets.
pub(crate) const PROFILE_ID: &str = "thermal";

/// The DPI range of v6 profiles.
const DPI: std::ops::RangeInclusive<u16> = 72..=2400;

/// The largest length v6 allows, in micrometres.
const MAX_UM: i64 = 100_000_000;

/// The most data fields v6 allows.
const MAX_FIELDS: usize = 512;

/// The longest field key, derived name or quantity field, in characters.
const NAME_CHARACTERS: usize = 1024;

/// The longest field label, in characters.
const LABEL_CHARACTERS: usize = 256;

/// The longest derived expression, in characters.
const EXPRESSION_CHARACTERS: usize = 4096;

/// The longest record value, in characters.
const VALUE_CHARACTERS: usize = 65_536;

/// Maps the profile and the data of `source` into `document`.
pub(crate) fn map(
    source: &Source<'_>,
    document: &mut StudioDocument,
    report: &mut Report,
) -> Result<(), Refusal> {
    let view = &source.view;
    let profile = serde_json::from_value(profile(view)?)
        .expect("the converter writes a profile the generated types read");
    document.outputs = vec![profile];
    document.data = match &view.template {
        Some(template) => Some(
            serde_json::from_value(data(template, report)?)
                .expect("the converter writes data the generated types read"),
        ),
        None => None,
    };
    Ok(())
}

/// Millimetres in whole micrometres, half away from zero (the editor's `mm`).
fn um(value: f64) -> i64 {
    // Saturating: every value checked against MAX_UM lies well inside i64.
    #[allow(clippy::cast_possible_truncation)]
    let um = mm(value) as i64;
    um
}

/// A length of the continuous settings in micrometres, refused outside
/// `min` to 100 m. A positive length under half a micrometre is 1, as a size
/// is on the page (E1-14).
fn length(what: &str, value: f64, min: i64) -> Result<i64, Refusal> {
    let mut um = um(value);
    if min == 1 && value > 0.0 {
        um = um.max(1);
    }
    if (min..=MAX_UM).contains(&um) {
        Ok(um)
    } else {
        Err(Refusal::NotRepresentable(format!(
            "the continuous {what} is {um} micrometres, outside the v6 range {min} to {MAX_UM}"
        )))
    }
}

/// O1 to O6: the profile.
fn profile(view: &EditorView) -> Result<Value, Refusal> {
    let media = &view.media;
    if !DPI.contains(&media.dpi) {
        return Err(Refusal::NotRepresentable(format!(
            "the DPI is {}, outside the v6 range {} to {}",
            media.dpi,
            DPI.start(),
            DPI.end()
        )));
    }
    let name = format!(
        "Thermal {} × {} mm, {} dpi",
        number_string(media.width),
        number_string(media.height),
        media.dpi
    );
    let mut profile = Map::new();
    profile.insert("id".into(), json!(PROFILE_ID));
    profile.insert("name".into(), json!(name));
    profile.insert("kind".into(), json!("thermal"));
    profile.insert("colour".into(), json!({"space": "mono"}));
    profile.insert("dpi".into(), json!(media.dpi));
    profile.insert(
        "raster".into(),
        json!({
            "dither": view.print_dither.algorithm,
            "threshold": view.print_dither.threshold,
        }),
    );

    let mut output_media = Map::new();
    let bounds = &media.printable_bounds;
    let printable = [
        um(bounds.x),
        um(bounds.y),
        um(bounds.width),
        um(bounds.height),
    ];
    if printable != [0, 0, um(media.width), um(media.height)] {
        output_media.insert(
            "printableBounds".into(),
            json!({
                "x": printable[0],
                "y": printable[1],
                "width": printable[2],
                "height": printable[3],
            }),
        );
    }
    if media.shape == LabelShape::Continuous {
        let settings = media
            .continuous_settings
            .clone()
            .unwrap_or_else(|| default_continuous(media.height));
        output_media.insert("continuous".into(), continuous(&settings)?);
    }
    if !output_media.is_empty() {
        profile.insert("media".into(), Value::Object(output_media));
    }
    if media.registration_marks == Some(true) {
        profile.insert("marks".into(), json!({"registration": "generic"}));
    }
    Ok(Value::Object(profile))
}

/// `defaultContinuousSettings` (`core/continuous.ts:40-49`), what the editor
/// prints continuous media without settings with.
fn default_continuous(height: f64) -> ContinuousSettings {
    ContinuousSettings {
        version: 1,
        length_mode: LengthMode::Fixed,
        fixed_length_mm: height,
        leading_margin_mm: 2.0,
        trailing_margin_mm: 2.0,
        preferred_minimum_length_mm: None,
        preferred_maximum_length_mm: None,
        batch_length_mode: BatchLengthMode::PerRecord,
    }
}

/// O3: `media.continuous`.
fn continuous(settings: &ContinuousSettings) -> Result<Value, Refusal> {
    let mut value = Map::new();
    let fixed = settings.length_mode == LengthMode::Fixed;
    value.insert(
        "lengthMode".into(),
        json!(if fixed { "fixed" } else { "fit-content" }),
    );
    if settings.fixed_length_mm > 0.0 {
        value.insert(
            "fixedLength".into(),
            json!(length("fixed length", settings.fixed_length_mm, 1)?),
        );
    } else if fixed {
        return Err(Refusal::NotRepresentable(
            "the continuous fixed length is 0 in fixed mode, which v6 cannot hold and the \
             editor refuses to print"
                .into(),
        ));
    }
    value.insert(
        "leadingMargin".into(),
        json!(length("leading margin", settings.leading_margin_mm, 0)?),
    );
    value.insert(
        "trailingMargin".into(),
        json!(length("trailing margin", settings.trailing_margin_mm, 0)?),
    );
    let minimum = settings
        .preferred_minimum_length_mm
        .map(|value| length("preferred minimum length", value, 1))
        .transpose()?;
    let maximum = settings
        .preferred_maximum_length_mm
        .map(|value| length("preferred maximum length", value, 1))
        .transpose()?;
    if let (Some(minimum), Some(maximum)) = (minimum, maximum)
        && minimum > maximum
    {
        return Err(Refusal::NotRepresentable(format!(
            "the continuous preferred minimum length ({minimum} micrometres) is above the \
             maximum ({maximum}), which v6 cannot hold and the editor refuses to print"
        )));
    }
    if let Some(minimum) = minimum {
        value.insert("minLength".into(), json!(minimum));
    }
    if let Some(maximum) = maximum {
        value.insert("maxLength".into(), json!(maximum));
    }
    value.insert(
        "batchLength".into(),
        json!(match settings.batch_length_mode {
            BatchLengthMode::PerRecord => "per-record",
            BatchLengthMode::UniformLongest => "uniform-longest",
        }),
    );
    Ok(Value::Object(value))
}

/// The characters (code points) of `text`, as the schema's `maxLength`
/// counts them.
fn characters(text: &str) -> usize {
    text.chars().count()
}

/// A refusal for a template value v6 cannot hold.
fn refused(what: String) -> Refusal {
    Refusal::NotRepresentable(format!("the template's {what}"))
}

/// D1 to D4: `data`.
fn data(template: &Template, report: &mut Report) -> Result<Value, Refusal> {
    let labels = template.field_labels.as_ref();
    let mut keys: Vec<&str> = Vec::new();
    for key in &template.fields {
        if !keys.contains(&key.as_str()) {
            keys.push(key);
        }
    }
    if keys.len() > MAX_FIELDS {
        return Err(refused(format!(
            "{} fields are more than the {MAX_FIELDS} v6 allows",
            keys.len()
        )));
    }
    let mut fields = Vec::new();
    for (index, key) in keys.iter().enumerate() {
        let count = characters(key);
        if !(1..=NAME_CHARACTERS).contains(&count) {
            return Err(refused(format!(
                "field {index} has a key of {count} characters, outside the 1 to \
                 {NAME_CHARACTERS} v6 allows"
            )));
        }
        let mut field = Map::new();
        field.insert("key".into(), json!(key));
        if let Some(label) = labels.and_then(|labels| labels.get(*key)) {
            let count = characters(label);
            if count > LABEL_CHARACTERS {
                report.push(Notice::document(
                    NoticeCode::DataLabelCut,
                    format!(
                        "The label of data field {index} has {count} characters; the first \
                         {LABEL_CHARACTERS} are kept."
                    ),
                ));
            }
            let label: String = label.chars().take(LABEL_CHARACTERS).collect();
            field.insert("label".into(), json!(label));
        }
        fields.push(Value::Object(field));
    }

    let mut derived = Vec::new();
    let mut names: Vec<&str> = Vec::new();
    for (index, item) in template.derived.iter().flatten().enumerate() {
        let count = characters(&item.name);
        if !(1..=NAME_CHARACTERS).contains(&count) {
            return Err(refused(format!(
                "derived column {index} has a name of {count} characters, outside the 1 to \
                 {NAME_CHARACTERS} v6 allows"
            )));
        }
        if names.contains(&item.name.as_str()) {
            return Err(refused(format!(
                "derived column {index} repeats the name of an earlier one, which v6 does not \
                 allow"
            )));
        }
        let count = characters(&item.expression);
        if !(1..=EXPRESSION_CHARACTERS).contains(&count) {
            return Err(refused(format!(
                "derived column {index} has an expression of {count} characters, outside the 1 \
                 to {EXPRESSION_CHARACTERS} v6 allows"
            )));
        }
        if labels
            .and_then(|labels| labels.get(&item.name))
            .is_some_and(|label| *label != item.name)
        {
            report.push(Notice::document(
                NoticeCode::DataLabelDropped,
                format!(
                    "Derived column {index} has a label of its own, which is dropped: v6 \
                     derived columns have no label."
                ),
            ));
        }
        names.push(&item.name);
        derived.push(json!({"name": item.name, "expression": item.expression}));
    }

    let mut records = Vec::new();
    for (index, record) in template.records.iter().enumerate() {
        if let Some(count) = record
            .values()
            .map(|value| characters(value))
            .find(|count| *count > VALUE_CHARACTERS)
        {
            return Err(refused(format!(
                "record {index} has a value of {count} characters, more than the \
                 {VALUE_CHARACTERS} v6 allows"
            )));
        }
        records.push(json!(record));
    }

    let mut data = Map::new();
    data.insert("fields".into(), Value::Array(fields));
    if !derived.is_empty() {
        data.insert("derived".into(), Value::Array(derived));
    }
    if let Some(quantity) = &template.quantity_field {
        if !keys.contains(&quantity.as_str()) && !names.contains(&quantity.as_str()) {
            return Err(refused(
                "quantity field names no field and no derived column, which v6 does not allow"
                    .into(),
            ));
        }
        data.insert("quantityField".into(), json!(quantity));
    }
    if !records.is_empty() {
        data.insert("records".into(), Value::Array(records));
    }
    // `Math.max(0, Math.min(currentRecord, records.length - 1))`.
    let last = i64::try_from(template.records.len()).map_or(i64::MAX, |count| count - 1);
    let preview = template.current_record.min(last).max(0);
    data.insert("previewRecord".into(), json!(preview));
    Ok(Value::Object(data))
}
