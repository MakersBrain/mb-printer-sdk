// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the editor prints today, from the page to the protocol plan bytes
//! (story E2-02): the printer side's records, which it keeps after the split
//! without the renderer.
//!
//! `fixtures/protocol/page-plans.json`, mirrored in
//! `crates/mb-printer-core/fixtures/protocol/`, holds twelve cases of the
//! document records of `fixtures/thermal-plan/records.json`: one for each of
//! the 8 protocols, a second Brother die-cut label (resampled to the DK
//! printable strip and planned with the 62 x 29 mm inference), the Brother
//! continuous roll, and the two mixed batches that plan: die-cut labels of
//! two heights and continuous labels of two lengths. Each case has each
//! document's page itself: the dithered page before any printer fitting,
//! packed eight dots to a byte, most significant bit first, as base64, with
//! its dpi and its document's media, then the head raster each page fits to
//! (`head_raster`) and the plan of the pages (`plan_json`, with `"batch":
//! true` for a batch), each replaced by the error text when the code refuses
//! it.
//!
//! The document records are mb-studio-sdk's
//! (`fixtures/thermal-plan/records.json`, checked by
//! `crates/mb-studio-render/tests/thermal_plan.rs` there), which renders the
//! pages and plans them through mb-printer-core. Here the pages are read
//! from the file, so the test needs no renderer: it checks the head rasters
//! and the plans of the recorded pages. The description it writes into the
//! file still names the records beside it, as story E2-02 wrote it, so that
//! the file stays as recorded.
//!
//! `wasm-node-equivalence.cjs` replays the same in the Node WebAssembly
//! build.
//!
//! Run with `UPDATE_THERMAL_PLANS=1` to rewrite the files from the recorded
//! pages after a change that is meant to change what prints. Without it the
//! test compares and names every case that differs.
use base64::Engine as _;
use mb_printer_core::{capabilities, page, raster::PackedMonoRaster};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const UPDATE: &str = "UPDATE_THERMAL_PLANS";
const FILES: [&str; 2] = [
    "fixtures/protocol/page-plans.json",
    "crates/mb-printer-core/fixtures/protocol/page-plans.json",
];
const DESCRIPTION: &str = "Page raster to head raster to protocol plan: one case for each protocol, a second Brother die-cut label, the Brother continuous roll and two mixed Brother batches (story E2-02). A page is the dithered render before any printer fitting, packed eight dots to a byte, most significant bit first, with its dpi and its document's media in micrometres. Written by crates/mb-printer-wasm/tests/thermal_plan_records.rs, with fixtures/thermal-plan/records.json; run it with UPDATE_THERMAL_PLANS=1 to rewrite.";
/// One model for each protocol, then a second Brother die-cut label, the
/// Brother continuous roll and the two mixed batches.
const CASES: usize = 12;

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn printer(model: &str) -> capabilities::PrinterDefinition {
    capabilities::by_id(model).unwrap_or_else(|| panic!("unknown model {model}"))
}

/// A result as the records keep it: the value, or the error text in its
/// place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Outcome<T> {
    Done(T),
    Failed { error: String },
}

impl<T> Outcome<T> {
    /// The value, or the error's text, which the records hold.
    fn of(result: Result<T, mb_printer_wasm::PrinterError>) -> Self {
        match result {
            Ok(value) => Self::Done(value),
            Err(error) => Self::Failed {
                error: error.text().to_owned(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Head {
    width_bytes: u16,
    height: u32,
    sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanText {
    length: usize,
    sha256: String,
}

/// The document's media, in micrometres, as `page::MediaSpec` carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Media {
    width_um: i64,
    height_um: i64,
    continuous: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Raster {
    width: u32,
    height: u32,
    sha256: String,
    packed_msb_base64: String,
}

/// One document's page: the dithered render before any printer fitting, its
/// dpi and media, and the head raster it fits to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Page {
    document: String,
    dpi: u16,
    media: Media,
    raster: Raster,
    head: Outcome<Head>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageRecord {
    name: String,
    call: String,
    model: String,
    options: String,
    pages: Vec<Page>,
    plan: Outcome<PlanText>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct File {
    spdx_license: String,
    description: String,
    cases: Vec<PageRecord>,
}

impl Raster {
    fn bytes(&self) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD
            .decode(&self.packed_msb_base64)
            .unwrap()
    }
}

impl Page {
    /// The page as `plan_json` takes it.
    fn page(&self) -> page::Page {
        page::Page {
            raster: PackedMonoRaster::try_new(
                self.raster.width,
                self.raster.height,
                self.raster.bytes(),
                u64::MAX,
            )
            .unwrap_or_else(|error| panic!("{}: {error}", self.document)),
            dpi: self.dpi,
            media: page::MediaSpec {
                width_um: self.media.width_um,
                height_um: self.media.height_um,
                continuous: self.media.continuous,
            },
        }
    }
}

/// The options of a case as `plan_json` reads them: the export's options,
/// with `"batch": true` for the batch call.
fn plan_options(call: &str, options: &str) -> String {
    let mut options: Value = serde_json::from_str(options).unwrap();
    if call == "batch" {
        options["batch"] = true.into();
    }
    options.to_string()
}

/// A case as the printer side makes it today from its pages: each page's
/// head raster, then the plan of the pages.
fn replan(case: &PageRecord) -> PageRecord {
    let printer = printer(&case.model);
    let pages: Vec<Page> = case
        .pages
        .iter()
        .map(|recorded| Page {
            head: Outcome::of(
                mb_printer_wasm::head_raster(&recorded.page(), &printer).map(|raster| Head {
                    width_bytes: raster.width_bytes,
                    height: raster.height,
                    sha256: sha256(&raster.data),
                }),
            ),
            ..recorded.clone()
        })
        .collect();
    let planned: Vec<page::Page> = pages.iter().map(Page::page).collect();
    let options = plan_options(&case.call, &case.options);
    let plan = mb_printer_wasm::plan_json(&case.model, &planned, &options);
    // Story E2-37: `plan` returns the plan with its writes taken out, which
    // put back as arrays of numbers are the plan JSON, or the same error.
    assert_eq!(
        mb_printer_wasm::plan_bytes(&case.model, &planned, &options).map(|plan| plan.to_json()),
        plan,
        "{}",
        case.name
    );
    let plan = plan.map(|text| PlanText {
        length: text.len(),
        sha256: sha256(text.as_bytes()),
    });
    PageRecord {
        pages,
        plan: Outcome::of(plan),
        ..case.clone()
    }
}

fn pretty(value: &impl Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap() + "\n"
}

/// Compares the written file with today's output, case by case, so that a
/// change names every case it touches.
fn compare(file: &str, text: &str, problems: &mut Vec<String>) {
    let Ok(written) = fs::read_to_string(workspace().join(file)) else {
        problems.push(format!("{file} is missing"));
        return;
    };
    if written == text {
        return;
    }
    let before: Value = serde_json::from_str(&written).unwrap_or(Value::Null);
    let expected: Value = serde_json::from_str(text).unwrap();
    let by_name = |file: &Value| -> BTreeMap<String, Value> {
        file["cases"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| (item["name"].as_str().unwrap_or("").to_owned(), item.clone()))
            .collect()
    };
    let (old, new) = (by_name(&before), by_name(&expected));
    let mut named = false;
    for (name, value) in &new {
        match old.get(name) {
            None => problems.push(format!("{file}: case {name} is new")),
            Some(previous) if previous != value => problems.push(format!(
                "{file}: case {name} differs\n  recorded: {previous}\n  today:    {value}"
            )),
            Some(_) => continue,
        }
        named = true;
    }
    for name in old.keys().filter(|name| !new.contains_key(*name)) {
        problems.push(format!("{file}: case {name} is gone"));
        named = true;
    }
    if !named {
        problems.push(format!(
            "{file} differs from today's output outside the cases (order or layout)"
        ));
    }
}

/// Each recorded page fits to the recorded head raster and the pages of each
/// case plan to the recorded plan, or fail with the recorded text; both
/// copies of the file are the same. With `UPDATE_THERMAL_PLANS=1` the test
/// writes both copies instead.
#[test]
fn page_plans_match_what_the_printer_side_plans_today() {
    let file: File = serde_json::from_str(&read(&workspace().join(FILES[0]))).unwrap();
    assert_eq!(file.cases.len(), CASES);
    let update = std::env::var_os(UPDATE).is_some();
    let cases: Vec<PageRecord> = file.cases.iter().map(replan).collect();
    let mut protocols: Vec<String> = cases
        .iter()
        .map(|case| {
            serde_json::to_value(printer(&case.model).protocol)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    protocols.sort();
    protocols.dedup();
    assert_eq!(
        protocols,
        [
            "brother", "d-series", "m-series", "m02", "m04", "m110", "p12", "tspl"
        ]
    );
    assert!(
        cases.iter().any(|case| case.call == "batch"),
        "no batch case"
    );
    let text = pretty(&File {
        spdx_license: "AGPL-3.0-or-later".into(),
        description: DESCRIPTION.into(),
        cases,
    });
    assert!(
        text.len() < 500_000,
        "page-plans.json is {} bytes",
        text.len()
    );
    if update {
        for file in FILES {
            fs::write(workspace().join(file), &text).unwrap();
        }
        return;
    }
    let mut problems = Vec::new();
    for file in FILES {
        compare(file, &text, &mut problems);
    }
    assert!(
        problems.is_empty(),
        "{}\nRun with {UPDATE}=1 to rewrite the records if the change is intended.",
        problems.join("\n")
    );
}
