// SPDX-License-Identifier: AGPL-3.0-or-later
//! The error codes of the printer module (story E2-37):
//! `fixtures/printer-errors.json` holds every code with its fixed English
//! message, and cases that each give an export a request that fails with
//! one of them: the wire error the export rejects with and the text it
//! threw before story E2-37.
//!
//! A request's arguments are the export's, in its order, as JSON, with five
//! forms for what JSON cannot write:
//!
//! - `{"$bytes": "<hex>"}` is a `Uint8Array` of those bytes;
//! - `{"$zeros": <n>}` is a `Uint8Array` of `n` zero bytes;
//! - `{"$string": "<text>", "$times": <n>}` is the text `n` times over;
//! - `{"$repeat": <value>, "$times": <n>}` is an array of `n` such values;
//! - `{"$transport": {"payloadLimit": <n>}}` is a transport for
//!   `executePlan` that accepts and records every write, whose
//!   `payloadLimit` getter throws when `<n>` is `"$throws"`.
//!
//! `accepted` lists requests the export takes, each given twice (`args` and
//! `sameAs`), which must resolve to the same result and write the same
//! bytes: a plan object and its plan JSON for `executePlan`. The JavaScript
//! tests run them.
//!
//! This test runs the cases marked `native` through the Rust functions the
//! exports wrap, and checks every case's error against the codes.
//! `wasm-node-equivalence.cjs` runs every case through the Node build and
//! `browser-equivalence.html` through the web build. The other cases fail in
//! the bindings, before any Rust function runs: arguments of the wrong
//! type, pages read from JavaScript, and `executePlan`.
//!
//! Run with `UPDATE_PRINTER_ERRORS=1` to rewrite the codes and the native
//! cases' texts and errors after a change that is meant to change them.
use mb_printer_core::{
    page,
    raster::{self, PackedMonoRaster},
};
use mb_printer_wasm::{ErrorCode, PrinterError};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const FILE: &str = "fixtures/printer-errors.json";
const UPDATE: &str = "UPDATE_PRINTER_ERRORS";
/// The string the requests put where a request value could reach a
/// message: model names, options fields, IPP fields and plan names.
const MARKER: &str = "e2-37-marker";
/// The cases whose requests cannot carry the marker: they hold only
/// numbers, bytes, the names of bundled models and option values, none of
/// which a message could quote as text.
const UNMARKED: [&str; 51] = [
    "status frames over the encoded input limit together",
    "IPP limits below the header",
    "a model that is not a string",
    "an IPP limit that is not a whole number",
    "the status plan of a printer without one",
    "the status of a printer without a status plan",
    "pixels of the wrong length",
    "a height that is not a whole number",
    "a dpi of 0",
    "a media width of 0",
    "a negative media height",
    "a raster shorter than its size",
    "a page too large for the head",
    "a raster over the page pixels",
    "pages over the total pixels of one call",
    "a printer whose head width depends on the media",
    "two pages that are not a batch",
    "no page",
    "a batch of no page",
    "a batch of more pages than a job takes",
    "a batch for a printer without native batches",
    "a batch of two resolutions",
    "a batch of more labels than the cutter counts",
    "a continuous page for a printer without continuous media",
    "a continuous page shorter than the printer feeds",
    "continuous options for a die-cut page",
    "an extra feed outside the printer's range",
    "more copies than the cutter counts",
    "a density outside the protocol's range",
    "LZO compression",
    "more copies than a job takes",
    "more status frames than a reply holds",
    "a Brother reply over the status bytes",
    "a Brother reply that is not 32 bytes",
    "a Brother reply of another header",
    "no Brother reply",
    "a truncated IPP message",
    "an IPP message over its limit",
    "a plan that is a number",
    "a threshold over 255",
    "more pages than one call prepares",
    "grey pixels of the wrong length",
    "colour pixels of the wrong length",
    "a page to prepare with a dpi of 0",
    "a page to prepare over the page pixels",
    "a page over the pixel bytes of one call",
    "a region whose dither is null",
    "a region whose threshold is null",
    "more regions than one call prepares",
    "more regions than one call prepares across two pages",
    "regions over the dots of one call",
];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// An argument as bytes: `$bytes` or `$zeros`.
fn bytes(value: &Value) -> Vec<u8> {
    if let Some(hex) = value["$bytes"].as_str() {
        return (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect();
    }
    let zeros = value["$zeros"]
        .as_u64()
        .unwrap_or_else(|| panic!("not bytes: {value}"));
    vec![0; zeros as usize]
}

/// An argument as a string: a JSON string or `$string`.
fn string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        _ => value["$string"]
            .as_str()
            .unwrap_or_else(|| panic!("not a string: {value}"))
            .repeat(value["$times"].as_u64().unwrap() as usize),
    }
}

/// An argument as a list: a JSON array or `$repeat`.
fn list(value: &Value) -> Vec<Value> {
    match value {
        Value::Array(items) => items.clone(),
        _ => vec![value["$repeat"].clone(); value["$times"].as_u64().unwrap() as usize],
    }
}

/// A page as the bindings read it from JavaScript.
fn page(value: &Value) -> page::Page {
    assert_eq!(value["kind"], "mono", "{value}");
    let dimension = |name: &str| u32::try_from(value[name].as_u64().unwrap()).unwrap();
    let media = &value["media"];
    page::Page {
        raster: PackedMonoRaster::try_new(
            dimension("width"),
            dimension("height"),
            bytes(&value["pixels"]),
            u64::MAX,
        )
        .unwrap(),
        dpi: u16::try_from(value["dpi"].as_u64().unwrap()).unwrap(),
        media: page::MediaSpec {
            width_um: media["widthUm"].as_i64().unwrap(),
            height_um: media["heightUm"].as_i64().unwrap(),
            continuous: media["continuous"].as_bool().unwrap(),
        },
    }
}

/// A page of `prepare` as the bindings read it from JavaScript: a grey,
/// colour or mono page, each region of the first two read as
/// `raster_region` reads it.
fn printer_page(value: &Value, index: u32) -> Result<raster::PrinterPage, PrinterError> {
    let dimension = |name: &str| u32::try_from(value[name].as_u64().unwrap()).unwrap();
    let (width, height, pixels) = (
        dimension("width"),
        dimension("height"),
        bytes(&value["pixels"]),
    );
    let regions = || -> Result<Vec<raster::RasterRegion>, PrinterError> {
        value.get("regions").map_or(Ok(Vec::new()), |regions| {
            list(regions)
                .iter()
                .enumerate()
                .map(|(item, region)| {
                    mb_printer_wasm::raster_region(region, index, u32::try_from(item).unwrap())
                })
                .collect()
        })
    };
    let form = match value["kind"].as_str().unwrap() {
        "grey" => raster::PageForm::Grey {
            raster: raster::GrayRaster::from_pixels(width, height, pixels, u64::MAX).unwrap(),
            regions: regions()?,
        },
        "rgba" => raster::PageForm::Rgba {
            raster: raster::RgbaRaster::from_pixels(width, height, pixels, u64::MAX).unwrap(),
            regions: regions()?,
        },
        _ => {
            let page = page(value);
            return Ok(raster::PrinterPage {
                form: raster::PageForm::Mono(page.raster),
                dpi: page.dpi,
                media: page.media,
            });
        }
    };
    let media = &value["media"];
    Ok(raster::PrinterPage {
        form,
        dpi: u16::try_from(value["dpi"].as_u64().unwrap()).unwrap(),
        media: page::MediaSpec {
            width_um: media["widthUm"].as_i64().unwrap(),
            height_um: media["heightUm"].as_i64().unwrap(),
            continuous: media["continuous"].as_bool().unwrap(),
        },
    })
}

/// The export of a native case, run through the Rust function it wraps:
/// its error, or a panic when it succeeds.
fn run(export: &str, args: &[Value]) -> PrinterError {
    let model = || string(&args[0]);
    let result = match export {
        "plan" => {
            let pages: Vec<page::Page> = list(&args[1]).iter().map(page).collect();
            mb_printer_wasm::plan_bytes(&model(), &pages, &string(&args[2])).map(drop)
        }
        // The bindings read the raster settings, which `raster_settings`
        // reads as JSON, then the pages, each region as `raster_region`
        // reads it, then prepare them, checking the caps first.
        "prepare" => mb_printer_wasm::raster_settings(&args[1])
            .and_then(|settings| {
                let pages = list(&args[0])
                    .iter()
                    .enumerate()
                    .map(|(index, page)| printer_page(page, u32::try_from(index).unwrap()))
                    .collect::<Result<Vec<_>, _>>()?;
                mb_printer_wasm::prepare_pages(&pages, settings)
            })
            .map(drop),
        "parseStatus" => {
            let frames: Vec<Vec<u8>> = list(&args[1]).iter().map(bytes).collect();
            mb_printer_wasm::parse_status_json(&model(), &frames).map(drop)
        }
        "statusPlan" => mb_printer_wasm::status_plan_bytes(&model()).map(drop),
        "mediaPresets" => mb_printer_wasm::media_presets_json(&model()).map(drop),
        "matchMedia" => mb_printer_wasm::match_media_json(
            &model(),
            args[1].as_f64().unwrap(),
            args[2].as_f64().unwrap(),
        )
        .map(drop),
        "protocolPlan" => mb_printer_wasm::protocol_plan_json(
            &model(),
            u16::try_from(args[1].as_u64().unwrap()).unwrap(),
            u32::try_from(args[2].as_u64().unwrap()).unwrap(),
            &string(&args[3]),
        )
        .map(drop),
        "decodeIpp" => {
            mb_printer_wasm::decode_ipp_json(&bytes(&args[0]), args[1].as_u64().unwrap() as usize)
                .map(drop)
        }
        "encodeIpp" => {
            mb_printer_wasm::encode_ipp_json(&string(&args[0]), args[1].as_u64().unwrap() as usize)
                .map(drop)
        }
        _ => panic!("no native function for {export}"),
    };
    result.expect_err("the request succeeded")
}

/// Whether `error` is a wire error of 8.2: version 1, a code and message of
/// the codes, and details of indices and a pointer only.
fn check_wire(name: &str, error: &Value, messages: &BTreeMap<String, String>) {
    let object = error
        .as_object()
        .unwrap_or_else(|| panic!("{name}: {error}"));
    assert!(
        object
            .keys()
            .all(|key| ["version", "code", "message", "details"].contains(&key.as_str())),
        "{name}: {error}"
    );
    assert_eq!(error["version"], 1, "{name}");
    let code = error["code"].as_str().unwrap();
    assert_eq!(
        messages.get(code).map(String::as_str),
        error["message"].as_str(),
        "{name}: the message of {code}"
    );
    if let Some(details) = error.get("details") {
        let details = details.as_object().unwrap();
        assert!(!details.is_empty(), "{name}: empty details");
        for (key, value) in details {
            match key.as_str() {
                "item" | "page" | "action" => assert!(value.is_u64(), "{name}: {key}"),
                "field" => assert!(
                    value.as_str().is_some_and(|field| field.starts_with('/')
                        && !field.ends_with('/')
                        && field.len() <= 256),
                    "{name}: {value}"
                ),
                _ => panic!("{name}: detail {key}"),
            }
        }
    }
}

/// The file as the update writes it: each object's keys in the order the
/// description gives them, the arguments as they are.
fn written(file: &Value) -> String {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct File<'a> {
        spdx_license: &'a Value,
        description: &'a Value,
        codes: Vec<Code<'a>>,
        cases: Vec<Case<'a>>,
        accepted: Vec<Accepted<'a>>,
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Accepted<'a> {
        name: &'a Value,
        export: &'a Value,
        args: &'a Value,
        same_as: &'a Value,
    }
    #[derive(Serialize)]
    struct Code<'a> {
        code: &'a Value,
        message: &'a Value,
    }
    #[derive(Serialize)]
    struct Case<'a> {
        name: &'a Value,
        export: &'a Value,
        args: &'a Value,
        native: &'a Value,
        text: &'a Value,
        error: Wire<'a>,
    }
    #[derive(Serialize)]
    struct Wire<'a> {
        version: &'a Value,
        code: &'a Value,
        message: &'a Value,
        #[serde(skip_serializing_if = "Option::is_none")]
        details: Option<Details<'a>>,
    }
    #[derive(Serialize)]
    struct Details<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        item: Option<&'a Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        page: Option<&'a Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        action: Option<&'a Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        field: Option<&'a Value>,
    }
    let ordered = File {
        spdx_license: &file["spdxLicense"],
        description: &file["description"],
        codes: file["codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|code| Code {
                code: &code["code"],
                message: &code["message"],
            })
            .collect(),
        cases: file["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let error = &case["error"];
                Case {
                    name: &case["name"],
                    export: &case["export"],
                    args: &case["args"],
                    native: &case["native"],
                    text: &case["text"],
                    error: Wire {
                        version: &error["version"],
                        code: &error["code"],
                        message: &error["message"],
                        details: error.get("details").map(|details| Details {
                            item: details.get("item"),
                            page: details.get("page"),
                            action: details.get("action"),
                            field: details.get("field"),
                        }),
                    },
                }
            })
            .collect(),
        accepted: file["accepted"]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| Accepted {
                name: &case["name"],
                export: &case["export"],
                args: &case["args"],
                same_as: &case["sameAs"],
            })
            .collect(),
    };
    serde_json::to_string_pretty(&ordered).unwrap() + "\n"
}

/// Every code with its message, every case with a known code and message,
/// every code in a case, a text never standing for two codes, no message or
/// detail holding the marker, and each native case failing with its
/// recorded error and text. With `UPDATE_PRINTER_ERRORS=1` the test writes
/// the codes and the native cases' texts and errors instead.
#[test]
fn printer_errors_match_the_exports() {
    let path = workspace().join(FILE);
    let mut file: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let update = std::env::var_os(UPDATE).is_some();
    let codes: Vec<Value> = ErrorCode::ALL
        .iter()
        .map(|code| json!({ "code": code.as_str(), "message": code.message() }))
        .collect();
    if update {
        file["codes"] = codes.clone().into();
    }
    assert_eq!(
        file["codes"],
        Value::from(codes),
        "the codes and messages of ErrorCode"
    );
    let messages: BTreeMap<String, String> = ErrorCode::ALL
        .iter()
        .map(|code| (code.as_str().to_owned(), code.message().to_owned()))
        .collect();
    let mut problems = Vec::new();
    for case in file["cases"].as_array_mut().unwrap() {
        if case["native"] != true {
            // A case of the bindings keeps its code and details; the
            // update gives it the code's message.
            if update {
                let code = case["error"]["code"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                let mut error = json!({
                    "version": 1,
                    "code": code,
                    "message": messages.get(&code).cloned().unwrap_or_default(),
                });
                if let Some(details) = case["error"].get("details") {
                    error["details"] = details.clone();
                }
                case["error"] = error;
            }
            continue;
        }
        let name = case["name"].as_str().unwrap().to_owned();
        let args = case["args"].as_array().unwrap().clone();
        let error = run(case["export"].as_str().unwrap(), &args);
        let wire: Value = serde_json::from_str(&error.wire_json()).unwrap();
        if update {
            case["error"] = wire;
            case["text"] = error.text().into();
            continue;
        }
        if case["error"] != wire {
            problems.push(format!("{name}: rejects with {wire}"));
        }
        if case["text"] != error.text() {
            problems.push(format!("{name}: the text is {:?}", error.text()));
        }
    }
    if update {
        fs::write(&path, written(&file)).unwrap();
    }
    assert!(
        problems.is_empty(),
        "{}\nRun with {UPDATE}=1 to rewrite the native cases if the change is intended.",
        problems.join("\n")
    );
    let mut seen = BTreeSet::new();
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    let mut names = BTreeSet::new();
    for case in file["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        assert!(names.insert(name), "{name}: listed twice");
        let error = &case["error"];
        check_wire(name, error, &messages);
        let code = error["code"].as_str().unwrap();
        seen.insert(code.to_owned());
        assert_eq!(
            case["args"].to_string().contains(MARKER),
            !UNMARKED.contains(&name),
            "{name}: the marker in the request"
        );
        assert!(
            !error.to_string().contains(MARKER),
            "{name}: the error holds request data"
        );
        let text = case["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: no text"));
        if let Some(other) = texts.insert(text.to_owned(), code.to_owned()) {
            assert_eq!(
                other, code,
                "{name}: the text {text:?} stands for two codes"
            );
        }
    }
    let missing: Vec<&str> = messages
        .keys()
        .map(String::as_str)
        .filter(|code| !seen.contains(*code))
        .collect();
    assert!(missing.is_empty(), "codes without a case: {missing:?}");
    for name in UNMARKED {
        assert!(names.contains(name), "UNMARKED names no case {name:?}");
    }
    let accepted = file["accepted"].as_array().expect("accepted requests");
    assert!(
        accepted.iter().all(|case| case["export"] == "executePlan"
            && case["args"].is_array()
            && case["sameAs"].is_array()),
        "each accepted request gives an executePlan call twice"
    );
}

/// Every text the page-plan records and the status records hold is the text
/// of a case, so that a record's error names its code
/// (`wasm-node-equivalence.cjs` and mb-studio's plan test map them so).
#[test]
fn every_recorded_error_text_has_a_case() {
    let file: Value =
        serde_json::from_str(&fs::read_to_string(workspace().join(FILE)).unwrap()).unwrap();
    let texts: BTreeSet<&str> = file["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|case| case["text"].as_str())
        .collect();
    let mut recorded = Vec::new();
    let page_plans: Value = serde_json::from_str(
        &fs::read_to_string(workspace().join("fixtures/protocol/page-plans.json")).unwrap(),
    )
    .unwrap();
    for case in page_plans["cases"].as_array().unwrap() {
        recorded.extend(case["plan"]["error"].as_str().map(str::to_owned));
        for page in case["pages"].as_array().unwrap() {
            recorded.extend(page["head"]["error"].as_str().map(str::to_owned));
        }
    }
    let status: Value = serde_json::from_str(include_str!("fixtures/status-frames.json")).unwrap();
    for case in status["cases"].as_array().unwrap() {
        recorded.extend(case["expected"]["error"].as_str().map(str::to_owned));
    }
    assert!(recorded.len() >= 3);
    for text in recorded {
        assert!(
            texts.contains(text.as_str()),
            "no case has the text {text:?}"
        );
    }
}

/// `PlanBytes::to_json` gives the plan JSON the exports returned before
/// story E2-37, for the status plan of every model that has one.
#[test]
fn status_plan_bytes_put_back_are_the_status_plan_json() {
    let mut planned = 0;
    for printer in mb_printer_core::capabilities::bundled() {
        let json = mb_printer_wasm::status_plan_json(&printer.id);
        let bytes = mb_printer_wasm::status_plan_bytes(&printer.id);
        assert_eq!(
            bytes.clone().map(|plan| plan.to_json()),
            json,
            "{}",
            printer.id
        );
        if let Ok(plan) = bytes {
            assert!(!plan.writes.is_empty(), "{}", printer.id);
            assert_eq!(
                plan.skeleton.matches("\"bytes\":[]").count(),
                plan.writes.len(),
                "{}",
                printer.id
            );
            assert!(!plan.skeleton.contains("\"bytes\":[0"), "{}", printer.id);
            planned += 1;
        }
    }
    assert!(planned >= 10);
}
