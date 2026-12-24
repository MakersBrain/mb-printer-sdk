// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the editor prints today, from the document to the protocol plan
//! bytes (story E2-02), recorded before any printing code moves.
//!
//! The editor prints through two WebAssembly exports,
//! `renderProtocolPlanWithOptions` and `renderProtocolBatchPlanWithOptions`.
//! This test calls the plain Rust functions behind them natively,
//! `render_protocol_plan_with_options` and
//! `render_protocol_batch_plan_with_options`, which is the code the browser
//! runs, and `render_head_raster` for the head raster they plan from: the
//! page after the Brother media fit, the rotation and the head placement,
//! as the exports render, pack and fit it.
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
//! as a 62 x 29 mm DK label and the batch call as 62 x 30 mm. Seven
//! `derived/` documents, each one of those with one media value changed by
//! the test and written to `fixtures/thermal-plan/derived/`, cover the
//! per-document checks of the batch call and of the Brother media fit (see
//! `derived`).
//!
//! `fixtures/protocol/page-plans.json`, mirrored in
//! `crates/mb-printer-core/fixtures/protocol/`, holds twelve of the cases
//! (see `PAGE_CASES`) with each document's page raster itself: the dithered
//! page before any printer fitting, packed eight dots to a byte, most
//! significant bit first, as base64, with its dpi and its document's media.
//! The printer side keeps it to check page to plan after the split, without
//! the renderer.
//!
//! `wasm-node-equivalence.cjs` replays every record in the Node WebAssembly
//! build and compares the plan hash or the error text.
//!
//! Run with `UPDATE_THERMAL_PLANS=1` to rewrite the files after a change
//! that is meant to change what prints; without it the test compares and
//! names every case that differs.
//!
//! It renders, so it builds only with the default feature `studio`.
#![cfg(feature = "studio")]
use base64::Engine as _;
use mb_printer_core::capabilities;
use mb_studio_render::v5::{Document, limits::ProcessingLimits, render};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

const UPDATE: &str = "UPDATE_THERMAL_PLANS";
const DERIVED: &str = "fixtures/thermal-plan/derived";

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

/// The cases `page-plans.json` keeps: one for each of the 8 protocols, a
/// second Brother die-cut label (resampled to the DK printable strip and
/// planned with the 62 x 29 mm inference), the Brother continuous roll, and
/// the two mixed batches that plan: die-cut labels of two heights and
/// continuous labels of two lengths.
const PAGE_CASES: [&str; 12] = [
    "defaults thermal-plan/tape-12mm p12",
    "defaults v5/sdk-v5-text m02-pro",
    "defaults v5/product-label m03",
    "defaults v5/media-round m04s-53",
    "defaults v5/atelier-products m110",
    "defaults v5/media-rectangle pm241",
    "defaults v5/example-label d-series",
    "defaults v5/template ql-1110nwb",
    "defaults thermal-plan/dk-near-62x29 ql-1110nwb",
    "after-each-chained v5/media-continuous-fixed ql-1100",
    "batch-copies-2 thermal-plan/dk-near-62x29+derived/dk-near-62x29-100mm ql-1110nwb",
    "batch-copies-2-after-each v5/media-continuous-fixed+derived/media-continuous-fixed-60mm ql-1100",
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

/// Documents with one media value changed, for the per-document checks of
/// the batch call and the Brother media fit, which a page-based plan with one
/// media for the whole job must keep: a second DPI and a die-cut copy of a
/// continuous label beside the same width (the batch refuses both), a longer
/// continuous label of the same roll width (a batch of mixed lengths), a
/// continuous width no DK roll has (no media fit), a label wider than the
/// Brother head, a 100 mm high copy of the near-62 x 29 label (a die-cut
/// batch of two heights, each matched to its own DK label) and a 203 dpi copy
/// of it (the DK fit scales up). The test writes each to
/// `fixtures/thermal-plan/derived/<name>.json`, so that the Node check reads
/// the same documents.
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
            text: pretty(&document),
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
        derive(
            "dk-near-62x29-100mm",
            "thermal-plan/dk-near-62x29",
            &|media| {
                media["height"] = 100_000.into();
                media["printableBounds"]["height"] = 100_000.into();
            },
        ),
        derive(
            "dk-near-62x29-203dpi",
            "thermal-plan/dk-near-62x29",
            &|media| {
                media["dpi"] = 203.into();
            },
        ),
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
    // What the editor sends by default on the Bluetooth route: one copy, the
    // printer's density, and no streaming, which the editor turns on for
    // every other transport (`streaming = kind !== 'bluetooth'`).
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
    // Streaming, as the editor sends it on USB, serial and the network: it
    // drops the per-chunk delay, which is 0 on Brother anyway, so the
    // other protocols show it. One LZO record, refused today, on the M110.
    for model in MODELS
        .into_iter()
        .filter(|model| *model != "d-series" && !BROTHER.contains(model))
    {
        cases.push(case(
            "streaming",
            &["thermal-plan/tape-12mm"],
            model,
            false,
            options(1, None, true, false, None),
        ));
    }
    cases.push(case(
        "lzo",
        &["thermal-plan/tape-12mm"],
        "m110",
        false,
        options(1, None, false, true, None),
    ));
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
    // The per-document Brother media fit: die-cut labels of two heights,
    // continuous labels of mixed lengths on one roll, a continuous width no
    // DK roll has, a die-cut label no DK label matches, a label the DK fit
    // scales up, and a label wider than the head.
    for model in BROTHER {
        cases.push(case(
            "batch-copies-2",
            &["thermal-plan/dk-near-62x29", "derived/dk-near-62x29-100mm"],
            model,
            true,
            options(2, None, false, false, None),
        ));
        cases.push(case(
            "defaults",
            &["derived/dk-near-62x29-203dpi"],
            model,
            false,
            editor_defaults(),
        ));
    }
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

/// The document limits the WebAssembly exports render with
/// (`processing_limits()` in `src/lib.rs`). They feed only the render of
/// the recorded pages here.
fn limits() -> ProcessingLimits {
    ProcessingLimits::default()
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

/// The document's media, in micrometres, as the printer side's `MediaSpec`
/// will carry it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Media {
    width_um: i64,
    height_um: i64,
    continuous: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Raster {
    width: u32,
    height: u32,
    sha256: String,
    packed_msb_base64: String,
}

/// One document's page: the dithered render before any printer fitting, its
/// dpi and media, and the head raster the exports fit it to.
#[derive(Serialize)]
struct Page {
    document: String,
    dpi: u16,
    media: Media,
    raster: Raster,
    head: Outcome<Head>,
}

#[derive(Serialize)]
struct PageRecord {
    name: String,
    call: &'static str,
    model: &'static str,
    options: String,
    pages: Vec<Page>,
    plan: Outcome<PlanText>,
}

/// The raster a document's plan is made from, as the exports render it.
fn head(text: &str, model: &str) -> Outcome<Head> {
    let document = match Document::from_json(text) {
        Ok(document) => document,
        Err(error) => return Outcome::failed(error),
    };
    match mb_printer_wasm::render_head_raster(&document, &printer(model)) {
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

/// The page-to-plan record of a case: for each document the page raster
/// before any printer fitting, its dpi and media, and its head raster, then
/// the record's plan.
fn page_record(run: &Run, case: &Case, record: &Record) -> PageRecord {
    let heads: Vec<Outcome<Head>> = match (&record.head, &record.heads) {
        (Some(head), None) => vec![head.clone()],
        (None, Some(heads)) => heads.clone(),
        _ => unreachable!("a record has a head or heads"),
    };
    let pages = case
        .documents
        .iter()
        .zip(heads)
        .map(|(id, head)| {
            let document = Document::from_json(run.text(id)).unwrap();
            let page = render::render_with_limits(
                &document,
                render::options_for_document(&document),
                &limits(),
            )
            .unwrap_or_else(|error| panic!("{}: {error}", case.name));
            let packed = page.pack_msb().unwrap();
            Page {
                document: id.clone(),
                dpi: document.media.dpi,
                media: Media {
                    width_um: document.media.width,
                    height_um: document.media.height,
                    continuous: document.media.continuous,
                },
                raster: Raster {
                    width: page.width,
                    height: page.height,
                    sha256: sha256(&packed),
                    packed_msb_base64: base64::engine::general_purpose::STANDARD.encode(&packed),
                },
                head,
            }
        })
        .collect();
    PageRecord {
        name: case.name.clone(),
        call: record.call,
        model: case.model,
        options: case.options.clone(),
        pages,
        plan: record.plan.clone(),
    }
}

fn pretty(value: &impl Serialize) -> String {
    serde_json::to_string_pretty(value).unwrap() + "\n"
}

/// A document's media as the coverage checks read it.
#[derive(Clone, Copy)]
struct MediaFacts {
    height_um: i64,
    continuous: bool,
}

struct Recorded {
    records: Vec<Record>,
    pages: Vec<PageRecord>,
    /// The derived documents, by file name, and their text.
    derived: Vec<(String, String)>,
    media: BTreeMap<String, MediaFacts>,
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
    let derived = sources
        .iter()
        .filter_map(|source| {
            let name = source.id.strip_prefix("derived/")?;
            Some((format!("{name}.json"), source.text.clone()))
        })
        .collect();
    let media = sources
        .iter()
        .map(|source| {
            let document = Document::from_json(&source.text).unwrap();
            let facts = MediaFacts {
                height_um: document.media.height,
                continuous: document.media.continuous,
            };
            (source.id.clone(), facts)
        })
        .collect();
    Recorded {
        records,
        pages,
        derived,
        media,
    }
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
        description: "Page raster to head raster to protocol plan: one case for each protocol, a second Brother die-cut label, the Brother continuous roll and two mixed Brother batches (story E2-02). A page is the dithered render before any printer fitting, packed eight dots to a byte, most significant bit first, with its dpi and its document's media in micrometres. Written by crates/mb-printer-wasm/tests/thermal_plan_records.rs, with fixtures/thermal-plan/records.json; run it with UPDATE_THERMAL_PLANS=1 to rewrite.",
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
    check_coverage(&records, &recorded.media, &pages);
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
    let derived_folder = workspace().join(DERIVED);
    if std::env::var_os(UPDATE).is_some() {
        for (file, _, text) in &files {
            let path = workspace().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        if derived_folder.is_dir() {
            fs::remove_dir_all(&derived_folder).unwrap();
        }
        fs::create_dir_all(&derived_folder).unwrap();
        for (name, text) in &recorded.derived {
            fs::write(derived_folder.join(name), text).unwrap();
        }
        return;
    }
    let mut problems = Vec::new();
    for (file, key, text) in &files {
        compare(file, key, text, &mut problems);
    }
    // The derived documents, which the Node check reads, must be the ones
    // the records were made from.
    let mut written: Vec<String> = fs::read_dir(&derived_folder)
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect()
        })
        .unwrap_or_default();
    written.sort();
    let mut expected: Vec<String> = recorded
        .derived
        .iter()
        .map(|(name, _)| name.clone())
        .collect();
    expected.sort();
    if written != expected {
        problems.push(format!(
            "{DERIVED} holds {written:?}, the test derives {expected:?}"
        ));
    }
    for (name, text) in &recorded.derived {
        if fs::read_to_string(derived_folder.join(name))
            .ok()
            .as_deref()
            != Some(text.as_str())
        {
            problems.push(format!(
                "{DERIVED}/{name} differs from the derived document"
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "{}\nRun with {UPDATE}=1 to rewrite the records if the change is intended.",
        problems.join("\n")
    );
}

/// The coverage story E2-02 asks for, checked on every run and before a
/// rewrite, so that a rewrite cannot drop it unnoticed.
fn check_coverage(records: &[Value], media: &BTreeMap<String, MediaFacts>, pages: &str) {
    assert!(records.len() >= 250, "{} records", records.len());
    let mut names: Vec<&str> = records
        .iter()
        .map(|record| record["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    let count = names.len();
    names.dedup();
    assert_eq!(names.len(), count, "record names repeat");
    let facts = |record: &Value| -> Vec<MediaFacts> {
        record["documents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| media[id.as_str().unwrap()])
            .collect()
    };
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
    // Both batch kinds plan, each also with documents of two heights.
    for continuous in [false, true] {
        let kind = if continuous { "continuous" } else { "die-cut" };
        let batches: Vec<Vec<MediaFacts>> = records
            .iter()
            .filter(|record| record["call"] == "batch")
            .filter(planned)
            .map(facts)
            .filter(|documents| documents.iter().all(|media| media.continuous == continuous))
            .collect();
        assert!(!batches.is_empty(), "no batch plan on {kind} media");
        assert!(
            batches.iter().any(|documents| documents
                .iter()
                .any(|media| media.height_um != documents[0].height_um)),
            "no {kind} batch of two heights plans"
        );
    }
    // The batch refuses documents of two roll widths, DPIs or media modes.
    assert!(records.iter().any(|record| record["plan"]["error"]
        == "batch documents must use the same roll width, DPI, and media mode"));
    // Streaming shows on a protocol that paces its chunks.
    assert!(
        records
            .iter()
            .filter(planned)
            .filter(|record| !BROTHER.contains(&record["model"].as_str().unwrap()))
            .any(|record| record["options"]
                .as_str()
                .unwrap()
                .contains("\"streaming\":true")),
        "no streaming plan outside Brother"
    );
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

/// Story E2-09: the two exports the editor prints through next,
/// `render_mono_page` for each document and then `plan_json` with the
/// record's options, `"batch": true` added for the batch call, give every
/// record of `fixtures/thermal-plan/records.json` its plan text or its error
/// text, byte for byte. `wasm-node-equivalence.cjs` replays the same in the
/// Node WebAssembly build.
#[test]
fn page_exports_reproduce_every_plan_record() {
    let sources = sources();
    let text = |id: &str| -> &str {
        &sources
            .iter()
            .find(|source| source.id == id)
            .unwrap_or_else(|| panic!("no document {id}"))
            .text
    };
    let file: Value = serde_json::from_str(&read(
        &workspace().join("fixtures/thermal-plan/records.json"),
    ))
    .unwrap();
    let records = file["records"].as_array().unwrap();
    assert!(records.len() >= 250, "{} records", records.len());
    let mut problems = Vec::new();
    for record in records {
        let mut options: Value = serde_json::from_str(record["options"].as_str().unwrap()).unwrap();
        if record["call"] == "batch" {
            options["batch"] = true.into();
        }
        let result = record["documents"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| mb_printer_wasm::render_mono_page(text(id.as_str().unwrap())))
            .collect::<Result<Vec<_>, _>>()
            .and_then(|pages| {
                mb_printer_wasm::plan_json(
                    record["model"].as_str().unwrap(),
                    &pages,
                    &options.to_string(),
                )
            });
        let actual = serde_json::to_value(plan(result)).unwrap();
        if actual != record["plan"] {
            problems.push(format!(
                "{}\n  recorded: {}\n  pages:    {actual}",
                record["name"], record["plan"]
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Story E2-09: `render_mono_page` gives each page of
/// `fixtures/protocol/page-plans.json` as recorded, and `plan_json` plans
/// the recorded pages, without the renderer, to the recorded plan.
#[test]
fn page_exports_reproduce_every_page_plan() {
    let sources = sources();
    let file: Value = serde_json::from_str(&read(
        &workspace().join("fixtures/protocol/page-plans.json"),
    ))
    .unwrap();
    let cases = file["cases"].as_array().unwrap();
    assert_eq!(cases.len(), PAGE_CASES.len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let mut pages = Vec::new();
        for recorded in case["pages"].as_array().unwrap() {
            let id = recorded["document"].as_str().unwrap();
            let source = sources.iter().find(|source| source.id == id).unwrap();
            let page = mb_printer_wasm::render_mono_page(&source.text).unwrap();
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(recorded["raster"]["packedMsbBase64"].as_str().unwrap())
                .unwrap();
            assert_eq!(page.raster.bytes(), bytes, "{name}: {id}");
            assert_eq!(
                serde_json::json!({
                    "dpi": page.dpi,
                    "media": page.media,
                    "width": page.raster.width(),
                    "height": page.raster.height(),
                    "sha256": sha256(page.raster.bytes()),
                }),
                serde_json::json!({
                    "dpi": recorded["dpi"],
                    "media": recorded["media"],
                    "width": recorded["raster"]["width"],
                    "height": recorded["raster"]["height"],
                    "sha256": recorded["raster"]["sha256"],
                }),
                "{name}: {id}"
            );
            pages.push(mb_printer_core::page::Page {
                raster: mb_printer_core::raster::PackedMonoRaster::try_new(
                    page.raster.width(),
                    page.raster.height(),
                    bytes,
                    u64::MAX,
                )
                .unwrap(),
                dpi: serde_json::from_value(recorded["dpi"].clone()).unwrap(),
                media: serde_json::from_value(recorded["media"].clone()).unwrap(),
            });
        }
        let mut options: Value = serde_json::from_str(case["options"].as_str().unwrap()).unwrap();
        if case["call"] == "batch" {
            options["batch"] = true.into();
        }
        let actual = plan(mb_printer_wasm::plan_json(
            case["model"].as_str().unwrap(),
            &pages,
            &options.to_string(),
        ));
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            case["plan"],
            "{name}"
        );
    }
}
