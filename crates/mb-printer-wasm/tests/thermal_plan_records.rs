// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the editor prints today, from the document to the protocol plan
//! bytes (story E2-02), recorded before any printing code moves.
//!
//! The editor prints through two WebAssembly exports,
//! `renderProtocolPlanWithOptions` and `renderProtocolBatchPlanWithOptions`.
//! This test calls the plain Rust functions behind them natively,
//! `render_protocol_plan_with_options` and
//! `render_protocol_batch_plan_with_options`, which is the code the browser
//! runs, and `render::render_for_printer_with_limits` for the head raster
//! they plan from: the page after the Brother media fit, the rotation and the
//! head placement.
//!
//! `fixtures/thermal-plan/records.json` holds one record per case: its inputs
//! by name (the documents, the model, the options text the editor would
//! send), then the head raster of each document (`widthBytes`, `height` and
//! the SHA-256 of the packed bytes) and the plan (the length and SHA-256 of
//! the JSON text the export returns), each replaced by the error text when
//! today's code refuses it. The documents are the v5 corpus as the editor
//! sends it to print (`tools/convert-v5/fixtures/v5/*.thermal-input.json`,
//! story E1-11), the six documents of `fixtures/wasm/render-goldens.json`
//! and the two labels of `fixtures/thermal-plan`: `tape-12mm.json`, which
//! fits the P12's 12 mm tape as none of the others does, and
//! `dk-near-62x29.json`, 61.5 x 29.5 mm, which the single-label call plans
//! as a 62 x 29 mm DK label and the batch call as 62 x 30 mm. Five
//! `derived/` documents, corpus files with one media value changed in the
//! test, cover the per-document checks of the batch call and of the Brother
//! media fit (see `derived`).
//!
//! `fixtures/protocol/page-plans.json`, mirrored in
//! `crates/mb-printer-core/fixtures/protocol/`, holds nine of the cases, one
//! for each protocol and the Brother continuous roll, with the page raster
//! itself: the dithered page before any printer fitting, packed eight dots to
//! a byte, most significant bit first, as base64. The printer side keeps it
//! to check page to plan after the split, without the renderer.
//!
//! Run with `UPDATE_THERMAL_PLANS=1` to rewrite both files after a change
//! that is meant to change what prints; without it the test compares and
//! names every case that differs.
use base64::Engine as _;
use mb_printer_core::{Document, capabilities, limits::ProcessingLimits, render};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const UPDATE: &str = "UPDATE_THERMAL_PLANS";

/// One model for each protocol of `crates/mb-printer-core/data/printers.json`,
/// with the 300 dpi M02 Pro and both Brother models.
const MODELS: [&str; 9] = [
    "p12",
    "m02-pro",
    "m03",
    "m04s-53",
    "m110",
    "pm241",
    "d-series",
    "ql-1100",
    "ql-1110nwb",
];
const BROTHER: [&str; 2] = ["ql-1100", "ql-1110nwb"];
const CUT_MODES: [&str; 3] = ["after-each", "after-job", "none"];

/// The cases `page-plans.json` keeps: one for each protocol, the Brother
/// die-cut label and the Brother continuous roll.
const PAGE_CASES: [&str; 9] = [
    "defaults thermal-plan/tape-12mm p12",
    "defaults v5/sdk-v5-text m02-pro",
    "defaults v5/product-label m03",
    "defaults v5/media-round m04s-53",
    "defaults v5/atelier-products m110",
    "defaults v5/media-rectangle pm241",
    "defaults v5/example-label d-series",
    "defaults v5/template ql-1110nwb",
    "after-each-chained v5/media-continuous-fixed ql-1100",
];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

struct Source {
    /// `v5/<corpus name>` or `golden/<render golden name>`.
    id: String,
    text: String,
}

/// The v5 corpus as the editor prints it, in byte order of the names, the
/// render goldens in file order, then the two labels of
/// `fixtures/thermal-plan`.
fn sources() -> Vec<Source> {
    let folder = workspace().join("tools/convert-v5/fixtures/v5");
    let mut names: Vec<String> = fs::read_dir(&folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| name.strip_suffix(".thermal-input.json").map(str::to_owned))
        .collect();
    names.sort();
    assert_eq!(names.len(), 18, "the v5 corpus has 18 print documents");
    let mut sources: Vec<Source> = names
        .into_iter()
        .map(|name| Source {
            text: read(&folder.join(format!("{name}.thermal-input.json"))),
            id: format!("v5/{name}"),
        })
        .collect();
    let goldens: Value = serde_json::from_str(&read(
        &workspace().join("fixtures/wasm/render-goldens.json"),
    ))
    .unwrap();
    for case in goldens["cases"].as_array().unwrap() {
        sources.push(Source {
            id: format!("golden/{}", case["name"].as_str().unwrap()),
            text: serde_json::to_string(&case["document"]).unwrap(),
        });
    }
    // No document of either set fits the 12 mm head of the P12 tape printer,
    // and none is close enough to 62 x 29 mm for the single-label Brother
    // call to infer that DK label, which the batch call does not. One label
    // of each kind is added.
    for name in ["tape-12mm", "dk-near-62x29"] {
        sources.push(Source {
            id: format!("thermal-plan/{name}"),
            text: read(&workspace().join(format!("fixtures/thermal-plan/{name}.json"))),
        });
    }
    assert_eq!(sources.len(), 26);
    sources.extend(derived(&sources));
    sources
}

/// Corpus documents with one media value changed, for the per-document
/// checks of the batch call and the Brother media fit, which a page-based
/// plan with one media for the whole job must keep: a second DPI and a
/// die-cut copy of a continuous label beside the same width (the batch
/// refuses both), a longer continuous label of the same roll width (a batch
/// of mixed lengths), a continuous width no DK roll has (no media fit), and
/// a label wider than the Brother head.
fn derived(sources: &[Source]) -> Vec<Source> {
    let base = |id: &str| -> Value {
        let source = sources.iter().find(|source| source.id == id).unwrap();
        serde_json::from_str(&source.text).unwrap()
    };
    let derive = |name: &str, from: &str, edit: &dyn Fn(&mut Value)| {
        let mut document = base(from);
        edit(&mut document["media"]);
        Source {
            id: format!("derived/{name}"),
            text: serde_json::to_string(&document).unwrap(),
        }
    };
    vec![
        derive("example-label-300dpi", "v5/example-label", &|media| {
            media["dpi"] = 300.into();
        }),
        derive(
            "media-continuous-fixed-die-cut",
            "v5/media-continuous-fixed",
            &|media| {
                media["continuous"] = false.into();
            },
        ),
        derive(
            "media-continuous-fixed-60mm",
            "v5/media-continuous-fixed",
            &|media| {
                media["height"] = 60_000.into();
                media["printableBounds"]["height"] = 60_000.into();
            },
        ),
        derive(
            "media-continuous-fixed-45mm-wide",
            "v5/media-continuous-fixed",
            &|media| {
                media["width"] = 45_000.into();
                media["printableBounds"]["width"] = 45_000.into();
            },
        ),
        derive("text-120mm-300dpi", "v5/text", &|media| {
            media["width"] = 120_000.into();
            media["printableBounds"]["width"] = 120_000.into();
            media["dpi"] = 300.into();
        }),
    ]
}

#[derive(Clone, Copy)]
struct Continuous {
    cut_mode: &'static str,
    extra_feed_before_um: i64,
    extra_feed_after_um: i64,
    chain_copies: bool,
}

/// The options text the editor sends (`printer-sdk-adapter.ts`, `plan` and
/// `planBatch`), with its keys in the same order.
fn options(
    copies: u64,
    density: Option<u8>,
    streaming: bool,
    lzo: bool,
    continuous: Option<Continuous>,
) -> String {
    let mut text = format!("{{\"copies\":{copies}");
    if let Some(density) = density {
        text += &format!(",\"density\":{density}");
    }
    text += &format!(",\"streaming\":{streaming},\"lzo\":{lzo}");
    if let Some(job) = continuous {
        text += &format!(
            ",\"continuous\":{{\"cutMode\":\"{}\",\"extraFeedBeforeUm\":{},\"extraFeedAfterUm\":{},\"chainCopies\":{}}}",
            job.cut_mode, job.extra_feed_before_um, job.extra_feed_after_um, job.chain_copies
        );
    }
    text + "}"
}

fn editor_defaults() -> String {
    options(1, None, false, false, None)
}

struct Case {
    name: String,
    documents: Vec<String>,
    model: &'static str,
    batch: bool,
    options: String,
}

fn case(
    variant: &str,
    documents: &[&str],
    model: &'static str,
    batch: bool,
    options: String,
) -> Case {
    Case {
        name: format!("{variant} {} {model}", documents.join("+")),
        documents: documents.iter().map(|id| (*id).to_owned()).collect(),
        model,
        batch,
        options,
    }
}

fn cases(sources: &[Source]) -> Vec<Case> {
    let mut cases = Vec::new();
    // What the editor sends by default: one copy, the printer's density.
    for source in sources
        .iter()
        .filter(|source| !source.id.starts_with("derived/"))
    {
        for model in MODELS {
            cases.push(case(
                "defaults",
                &[&source.id],
                model,
                false,
                editor_defaults(),
            ));
        }
    }
    // Three copies with a density, on every model.
    for document in [
        "v5/example-label",
        "v5/media-rectangle",
        "v5/media-continuous-fit",
        "golden/text",
        "thermal-plan/tape-12mm",
    ] {
        for model in MODELS {
            cases.push(case(
                "copies-3-density-8",
                &[document],
                model,
                false,
                options(3, Some(8), false, false, None),
            ));
        }
    }
    // The transport switches on Brother.
    for document in [
        "v5/example-label",
        "v5/template",
        "v5/media-continuous-fixed",
    ] {
        for model in BROTHER {
            for (variant, streaming, lzo) in [
                ("streaming", true, false),
                ("lzo", false, true),
                ("streaming-lzo", true, true),
            ] {
                cases.push(case(
                    variant,
                    &[document],
                    model,
                    false,
                    options(1, None, streaming, lzo, None),
                ));
            }
        }
    }
    // Each continuous cut mode, with copies cut apart or chained, and with
    // an extra feed.
    for document in ["v5/media-continuous-fit", "v5/media-continuous-fixed"] {
        for model in BROTHER {
            for cut_mode in CUT_MODES {
                for (suffix, copies, chain_copies, before, after) in [
                    ("", 2, false, 0, 0),
                    ("-chained", 2, true, 0, 0),
                    ("-extra-feed", 1, false, 2_000, 3_000),
                ] {
                    cases.push(case(
                        &format!("{cut_mode}{suffix}"),
                        &[document],
                        model,
                        false,
                        options(
                            copies,
                            None,
                            false,
                            false,
                            Some(Continuous {
                                cut_mode,
                                extra_feed_before_um: before,
                                extra_feed_after_um: after,
                                chain_copies,
                            }),
                        ),
                    ));
                }
            }
        }
        cases.push(case(
            "after-each",
            &[document],
            "m03",
            false,
            continuous_options(2, "after-each", false),
        ));
    }
    cases.push(case(
        "after-each",
        &["v5/example-label"],
        "ql-1100",
        false,
        continuous_options(2, "after-each", false),
    ));
    // The Brother batch, which the editor also calls with a single document.
    for model in BROTHER {
        for documents in [
            &["v5/example-label"][..],
            &["v5/example-label", "v5/atelier-products"][..],
            &["thermal-plan/dk-near-62x29"][..],
        ] {
            cases.push(case(
                "batch-copies-2",
                documents,
                model,
                true,
                options(2, None, false, false, None),
            ));
        }
        // media-continuous-fit is 23 mm long, under the Brother minimum of
        // 25.4 mm, so the continuous batches use media-continuous-fixed, as
        // one label and as two, and one batch records the short label's
        // error.
        cases.push(case(
            "batch-copies-2-after-each",
            &["v5/media-continuous-fit"],
            model,
            true,
            continuous_options(2, "after-each", false),
        ));
        for documents in [
            &["v5/media-continuous-fixed"][..],
            &["v5/media-continuous-fixed", "v5/media-continuous-fixed"][..],
        ] {
            cases.push(case(
                "batch-copies-2",
                documents,
                model,
                true,
                options(2, None, false, false, None),
            ));
            for cut_mode in CUT_MODES {
                for (suffix, chain) in [("", false), ("-chained", true)] {
                    cases.push(case(
                        &format!("batch-copies-2-{cut_mode}{suffix}"),
                        documents,
                        model,
                        true,
                        continuous_options(2, cut_mode, chain),
                    ));
                }
            }
        }
    }
    // The per-document checks of the batch call: one roll width, DPI and
    // media mode for the whole job (the width case is below).
    for documents in [
        &["v5/example-label", "derived/example-label-300dpi"][..],
        &[
            "v5/media-continuous-fixed",
            "derived/media-continuous-fixed-die-cut",
        ][..],
    ] {
        cases.push(case(
            "batch-copies-2",
            documents,
            "ql-1100",
            true,
            options(2, None, false, false, None),
        ));
    }
    // The per-document Brother media fit: continuous labels of mixed lengths
    // on one roll, a continuous width no DK roll has, a die-cut label no DK
    // label matches, and a label wider than the head.
    for documents in [
        &[
            "v5/media-continuous-fixed",
            "derived/media-continuous-fixed-60mm",
        ][..],
        &[
            "derived/media-continuous-fixed-45mm-wide",
            "derived/media-continuous-fixed-45mm-wide",
        ][..],
    ] {
        for model in BROTHER {
            cases.push(case(
                "batch-copies-2-after-each",
                documents,
                model,
                true,
                continuous_options(2, "after-each", false),
            ));
        }
    }
    for document in [
        "derived/media-continuous-fixed-60mm",
        "derived/media-continuous-fixed-45mm-wide",
        "derived/text-120mm-300dpi",
    ] {
        cases.push(case(
            "defaults",
            &[document],
            "ql-1100",
            false,
            editor_defaults(),
        ));
    }
    for documents in [
        &["v5/text", "v5/text"][..],
        &["derived/text-120mm-300dpi"][..],
    ] {
        cases.push(case(
            "batch-copies-2",
            documents,
            "ql-1100",
            true,
            options(2, None, false, false, None),
        ));
    }
    let pair = ["v5/example-label", "v5/atelier-products"];
    cases.push(case(
        "batch-copies-2",
        &pair,
        "m03",
        true,
        options(2, None, false, false, None),
    ));
    cases.push(case(
        "batch-copies-2",
        &["v5/example-label", "v5/colours"],
        "ql-1100",
        true,
        options(2, None, false, false, None),
    ));
    cases.push(case(
        "batch-copies-200",
        &pair,
        "ql-1100",
        true,
        options(200, None, false, false, None),
    ));
    cases
}

fn continuous_options(copies: u64, cut_mode: &'static str, chain_copies: bool) -> String {
    options(
        copies,
        None,
        false,
        false,
        Some(Continuous {
            cut_mode,
            extra_feed_before_um: 0,
            extra_feed_after_um: 0,
            chain_copies,
        }),
    )
}

/// The limits the WebAssembly exports apply (`processing_limits` in
/// `src/lib.rs`).
fn limits() -> ProcessingLimits {
    let mut limits = ProcessingLimits::default();
    limits.max_plan_bytes = limits.max_plan_bytes.min(limits.max_output_bytes / 4);
    limits
}

fn sha256(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn printer(model: &str) -> capabilities::PrinterDefinition {
    capabilities::by_id(model).unwrap_or_else(|| panic!("unknown model {model}"))
}

/// A result as the records keep it: the value, or the error text in its
/// place.
#[derive(Clone, Serialize)]
#[serde(untagged)]
enum Outcome<T> {
    Done(T),
    Failed { error: String },
}

impl<T> Outcome<T> {
    fn failed(error: impl ToString) -> Self {
        Self::Failed {
            error: error.to_string(),
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Head {
    width_bytes: u16,
    height: u32,
    sha256: String,
}

#[derive(Clone, Serialize)]
struct PlanText {
    length: usize,
    sha256: String,
}

#[derive(Serialize)]
struct Record {
    name: String,
    call: &'static str,
    documents: Vec<String>,
    model: &'static str,
    options: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    head: Option<Outcome<Head>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    heads: Option<Vec<Outcome<Head>>>,
    plan: Outcome<PlanText>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    width_um: i64,
    height_um: i64,
    dpi: u16,
    continuous: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    width: u32,
    height: u32,
    sha256: String,
    packed_msb_base64: String,
}

#[derive(Serialize)]
struct PageRecord {
    name: String,
    document: String,
    model: &'static str,
    options: String,
    media: Media,
    page: Page,
    head: Outcome<Head>,
    plan: Outcome<PlanText>,
}

/// The raster a document's plan is made from, as the exports render it.
fn head(text: &str, model: &str) -> Outcome<Head> {
    let document = match Document::from_json(text) {
        Ok(document) => document,
        Err(error) => return Outcome::failed(error),
    };
    match render::render_for_printer_with_limits(
        &document,
        &printer(model),
        render::options_for_document(&document),
        &limits(),
    ) {
        Ok(raster) => Outcome::Done(Head {
            width_bytes: raster.width_bytes,
            height: raster.height,
            sha256: sha256(&raster.data),
        }),
        Err(error) => Outcome::failed(error),
    }
}

fn plan(result: Result<String, String>) -> Outcome<PlanText> {
    match result {
        Ok(text) => Outcome::Done(PlanText {
            length: text.len(),
            sha256: sha256(text.as_bytes()),
        }),
        Err(error) => Outcome::failed(error),
    }
}

struct Run<'a> {
    sources: BTreeMap<&'a str, &'a Source>,
    heads: BTreeMap<(String, &'static str), Outcome<Head>>,
}

impl<'a> Run<'a> {
    fn new(sources: &'a [Source]) -> Self {
        Self {
            sources: sources
                .iter()
                .map(|source| (source.id.as_str(), source))
                .collect(),
            heads: BTreeMap::new(),
        }
    }

    fn text(&self, id: &str) -> &'a str {
        &self
            .sources
            .get(id)
            .unwrap_or_else(|| panic!("no document {id}"))
            .text
    }

    fn head(&mut self, id: &str, model: &'static str) -> Outcome<Head> {
        let text = self.text(id);
        self.heads
            .entry((id.to_owned(), model))
            .or_insert_with(|| head(text, model))
            .clone()
    }

    fn record(&mut self, case: &Case) -> Record {
        let mut heads: Vec<Outcome<Head>> = case
            .documents
            .iter()
            .map(|id| self.head(id, case.model))
            .collect();
        let result = if case.batch {
            let documents: Vec<Value> = case
                .documents
                .iter()
                .map(|id| serde_json::from_str(self.text(id)).unwrap())
                .collect();
            mb_printer_wasm::render_protocol_batch_plan_with_options(
                &serde_json::to_string(&documents).unwrap(),
                case.model,
                &case.options,
            )
        } else {
            mb_printer_wasm::render_protocol_plan_with_options(
                self.text(&case.documents[0]),
                case.model,
                &case.options,
            )
        };
        Record {
            name: case.name.clone(),
            call: if case.batch { "batch" } else { "single" },
            documents: case.documents.clone(),
            model: case.model,
            options: case.options.clone(),
            head: (!case.batch).then(|| heads.remove(0)),
            heads: case.batch.then_some(heads),
            plan: plan(result),
        }
    }
}

/// The page-to-plan record of a single-document case: the page raster before
/// any printer fitting, the media the printer side needs, and the record's
/// head and plan.
fn page_record(run: &Run, case: &Case, record: &Record) -> PageRecord {
    assert!(!case.batch, "{}: page records are single labels", case.name);
    let document = Document::from_json(run.text(&case.documents[0])).unwrap();
    let page = render::render_with_limits(
        &document,
        render::options_for_document(&document),
        &limits(),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", case.name));
    let packed = page.pack_msb().unwrap();
    PageRecord {
        name: case.name.clone(),
        document: case.documents[0].clone(),
        model: case.model,
        options: case.options.clone(),
        media: Media {
            width_um: document.media.width,
            height_um: document.media.height,
            dpi: document.media.dpi,
            continuous: document.media.continuous,
        },
        page: Page {
            width: page.width,
            height: page.height,
            sha256: sha256(&packed),
            packed_msb_base64: base64::engine::general_purpose::STANDARD.encode(&packed),
        },
        head: record.head.clone().expect("a single label has one head"),
        plan: record.plan.clone(),
    }
}

fn pretty(value: &impl Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap() + "\n"
}

struct Recorded {
    records: Vec<Record>,
    pages: Vec<PageRecord>,
}

fn record_all() -> Recorded {
    let sources = sources();
    let cases = cases(&sources);
    let mut run = Run::new(&sources);
    let records: Vec<Record> = cases.iter().map(|case| run.record(case)).collect();
    let pages = PAGE_CASES
        .iter()
        .map(|name| {
            let index = cases
                .iter()
                .position(|case| case.name == *name)
                .unwrap_or_else(|| panic!("no case {name}"));
            page_record(&run, &cases[index], &records[index])
        })
        .collect();
    Recorded { records, pages }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct File<'a, T> {
    spdx_license: &'static str,
    description: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    records: Option<&'a [T]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cases: Option<&'a [T]>,
}

fn records_file(records: &[Record]) -> String {
    pretty(&File {
        spdx_license: "AGPL-3.0-or-later",
        description: "Document to head raster to protocol plan, as the editor prints today (story E2-02). Written by crates/mb-printer-wasm/tests/thermal_plan_records.rs; run it with UPDATE_THERMAL_PLANS=1 to rewrite.",
        records: Some(records),
        cases: None,
    })
}

fn pages_file(pages: &[PageRecord]) -> String {
    pretty(&File {
        spdx_license: "AGPL-3.0-or-later",
        description: "Page raster to head raster to protocol plan, one case for each protocol and the Brother continuous roll (story E2-02). A page is the dithered render before any printer fitting, packed eight dots to a byte, most significant bit first. Written by crates/mb-printer-wasm/tests/thermal_plan_records.rs, with fixtures/thermal-plan/records.json; run it with UPDATE_THERMAL_PLANS=1 to rewrite.",
        records: None,
        cases: Some(pages),
    })
}

/// Compares the written file with today's output, case by case, so that a
/// change names every case it touches.
fn compare(file: &str, key: &str, text: &str, problems: &mut Vec<String>) {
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
        file[key]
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

#[test]
fn plan_records_match_what_the_editor_prints_today() {
    let recorded = record_all();
    let records: Vec<Value> = recorded
        .records
        .iter()
        .map(|record| serde_json::to_value(record).unwrap())
        .collect();
    let pages = pages_file(&recorded.pages);
    check_coverage(&records, &pages);
    let files = [
        (
            "fixtures/thermal-plan/records.json",
            "records",
            records_file(&recorded.records),
        ),
        ("fixtures/protocol/page-plans.json", "cases", pages.clone()),
        (
            "crates/mb-printer-core/fixtures/protocol/page-plans.json",
            "cases",
            pages,
        ),
    ];
    if std::env::var_os(UPDATE).is_some() {
        for (file, _, text) in &files {
            let path = workspace().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        return;
    }
    let mut problems = Vec::new();
    for (file, key, text) in &files {
        compare(file, key, text, &mut problems);
    }
    assert!(
        problems.is_empty(),
        "{}\nRun with {UPDATE}=1 to rewrite the records if the change is intended.",
        problems.join("\n")
    );
}

/// The coverage story E2-02 asks for, checked on every run and before a
/// rewrite, so that a rewrite cannot drop it unnoticed.
fn check_coverage(records: &[Value], pages: &str) {
    assert!(records.len() >= 250, "{} records", records.len());
    let planned = |record: &&Value| record["plan"].get("sha256").is_some();
    let mut protocols: Vec<String> = records
        .iter()
        .map(|record| {
            let model = record["model"].as_str().unwrap();
            serde_json::to_value(printer(model).protocol)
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
    // Every protocol with a fixed head width gets a plan; the D-series head
    // width depends on the media, which today's render refuses.
    for model in MODELS {
        let planned_here = records
            .iter()
            .filter(|record| record["model"] == model)
            .filter(planned)
            .count();
        if model == "d-series" {
            assert_eq!(planned_here, 0, "d-series plans today");
        } else {
            assert!(planned_here > 0, "{model} has no plan");
        }
    }
    for cut_mode in CUT_MODES {
        for call in ["single", "batch"] {
            assert!(
                records
                    .iter()
                    .filter(|record| record["call"] == call)
                    .filter(|record| record["options"]
                        .as_str()
                        .unwrap()
                        .contains(&format!("\"cutMode\":\"{cut_mode}\"")))
                    .any(|record| planned(&record)),
                "no {call} plan with cut mode {cut_mode}"
            );
        }
    }
    for continuous in [false, true] {
        assert!(
            records
                .iter()
                .filter(|record| record["call"] == "batch")
                .filter(|record| {
                    let first = record["documents"][0].as_str().unwrap();
                    first.contains("continuous") == continuous
                })
                .any(|record| planned(&record)),
            "no batch plan on {} media",
            if continuous { "continuous" } else { "die-cut" }
        );
    }
    // MakersBrain/mb-printer-sdk#31: the small crop is refused today.
    let crop: Vec<&Value> = records
        .iter()
        .filter(|record| record["documents"][0] == "v5/image-crop-small")
        .collect();
    assert!(!crop.is_empty());
    assert!(
        crop.iter()
            .all(|record| record["plan"].get("error").is_some())
    );
    assert!(
        pages.len() < 500_000,
        "page-plans.json is {} bytes",
        pages.len()
    );
}
