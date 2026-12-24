// SPDX-License-Identifier: AGPL-3.0-or-later
//! The exports against the crates they wrap. The Studio exports and the
//! exports that rendered and planned in one call left with story E2-22; the
//! planning tests that went through them plan pages built here instead, the
//! size and media a rendered document would have, so they need no renderer.
use mb_printer_core::page;
use mb_printer_core::protocol::{Action, Boundary, Plan};
use mb_printer_core::raster::PackedMonoRaster;

/// A page of `width_um` x `height_um` at `dpi` with that media, as the
/// Studio module's `renderMonoPage` gives it for a document of that media:
/// as many dots as the render has, a frame of printed dots around the edge.
fn page(width_um: i64, height_um: i64, dpi: u16, continuous: bool) -> page::Page {
    let dots = |um: i64| u32::try_from((um * i64::from(dpi) + 12_700) / 25_400).unwrap();
    let (width, height) = (dots(width_um), dots(height_um));
    let stride = width.div_ceil(8) as usize;
    let mut bytes = vec![0u8; stride * height as usize];
    for y in 0..height {
        for x in 0..width {
            if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                bytes[y as usize * stride + x as usize / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    page::Page {
        raster: PackedMonoRaster::try_new(width, height, bytes, u64::MAX).unwrap(),
        dpi,
        media: page::MediaSpec {
            width_um,
            height_um,
            continuous,
        },
    }
}

/// The page of the 10 x 10 mm label at 203 dpi that these tests planned as
/// a document.
fn label() -> page::Page {
    page(10_000, 10_000, 203, false)
}

/// A continuous label of `length_um` on a 10 mm roll at `dpi`.
fn continuous(length_um: i64, dpi: u16) -> page::Page {
    page(10_000, length_um, dpi, true)
}

fn planned(model: &str, pages: &[page::Page], options: &str) -> Plan {
    serde_json::from_str(&mb_printer_wasm::plan_json(model, pages, options).unwrap()).unwrap()
}

fn commands<'a>(plan: &'a Plan, command: &str) -> Vec<&'a [u8]> {
    plan.actions
        .iter()
        .filter_map(|action| match action {
            Action::CommandWrite { name, bytes, .. } if name == command => Some(bytes.as_slice()),
            _ => None,
        })
        .collect()
}

#[test]
fn wasm_capabilities_expose_core_ble_profiles() {
    let wasm: serde_json::Value =
        serde_json::from_str(&mb_printer_wasm::capabilities_json()).unwrap();
    let core = serde_json::to_value(mb_printer_core::capabilities::bundled()).unwrap();
    assert_eq!(wasm, core);
    let printers = wasm.as_array().unwrap();
    assert_eq!(
        printers
            .iter()
            .find(|printer| printer["id"] == "m110")
            .unwrap()["ble"]["capabilities"]["writeCharacteristic"],
        "0000ff02-0000-1000-8000-00805f9b34fb"
    );
    assert_eq!(
        printers
            .iter()
            .find(|printer| printer["id"] == "ql-1100")
            .unwrap()["ble"]["kind"],
        "unsupported"
    );
}

#[test]
fn wasm_facade_builds_a_protocol_plan_of_a_page() {
    let plan = mb_printer_wasm::plan_json("m03", &[label()], "{}").unwrap();
    let value: serde_json::Value = serde_json::from_str(&plan).unwrap();
    assert_eq!(value["protocol"], "m-series");
    assert!(value["actions"].as_array().unwrap().len() > 5)
}

#[test]
fn wasm_protocol_options_control_copies_density_and_reject_unknown_fields() {
    let plan = planned("m03", &[label()], r#"{"copies":2,"density":8}"#);
    assert_eq!(commands(&plan, "ESC @ init").len(), 2);
    assert!(commands(&plan, "GS | density").contains(&&[0x1d, 0x7c, 8][..]));
    assert!(mb_printer_wasm::plan_json("m03", &[label()], r#"{"copies":1,"retry":true}"#).is_err());
}

#[test]
fn continuous_job_options_are_capability_checked_and_control_brother_cutting() {
    let roll = [continuous(100_000, 203)];
    let plan = planned(
        "ql-1110nwb",
        &roll,
        r#"{"copies":1,"continuous":{"cutMode":"none","extraFeedBeforeUm":0,"extraFeedAfterUm":0,"chainCopies":false}}"#,
    );
    assert!(commands(&plan, "ESC i M autocut").is_empty());
    let after_job = planned(
        "ql-1110nwb",
        &roll,
        r#"{"copies":1,"continuous":{"cutMode":"after-job","extraFeedBeforeUm":0,"extraFeedAfterUm":0,"chainCopies":false}}"#,
    );
    assert!(commands(&after_job, "ESC i A cut every").contains(&&[0x1b, 0x69, 0x41, 1][..]));
    let chained = planned(
        "ql-1110nwb",
        &roll,
        r#"{"copies":3,"continuous":{"cutMode":"after-each","extraFeedBeforeUm":0,"extraFeedAfterUm":0,"chainCopies":true}}"#,
    );
    assert!(commands(&chained, "ESC i A cut every").contains(&&[0x1b, 0x69, 0x41, 3][..]));
}

#[test]
fn continuous_pages_are_capability_checked_without_job_options() {
    let roll = [continuous(100_000, 203)];
    assert!(mb_printer_wasm::plan_json("ql-1110nwb", &roll, "{}").is_ok());
    let unsupported = mb_printer_wasm::plan_json("m03", &roll, "{}")
        .unwrap_err()
        .text()
        .to_owned();
    assert!(unsupported.contains("does not support qualified continuous-media jobs"));
    let too_short = [continuous(10_000, 203)];
    let invalid_length = mb_printer_wasm::plan_json("ql-1110nwb", &too_short, "{}")
        .unwrap_err()
        .text()
        .to_owned();
    assert!(invalid_length.contains("length is outside the printer capability range"));
}

#[test]
fn every_page_in_a_continuous_batch_is_length_checked() {
    let error = mb_printer_wasm::plan_json(
        "ql-1110nwb",
        &[continuous(100_000, 300), continuous(10_000, 300)],
        r#"{"batch":true}"#,
    )
    .unwrap_err()
    .text()
    .to_owned();
    assert!(error.contains("length is outside the printer capability range"));
}

/// The options as `page::JobOptions` reads them (story E2-08), and the
/// page counts of a job.
#[test]
fn plan_reads_options_as_job_options() {
    let single = |options: &str| mb_printer_wasm::plan_json("ql-1110nwb", &[label()], options);
    let batch = |options: &str| {
        let mut value: serde_json::Value = serde_json::from_str(options).unwrap();
        if let Some(object) = value.as_object_mut() {
            object.insert("batch".into(), true.into());
        }
        mb_printer_wasm::plan_json("ql-1110nwb", &[label(), label()], &value.to_string())
    };
    assert_eq!(
        single("null").unwrap_err().text().to_owned(),
        "invalid type: null, expected struct Options"
    );
    assert!(
        single(r#"{"copies":"2"}"#)
            .unwrap_err()
            .text()
            .to_owned()
            .starts_with("invalid type: string")
    );
    assert_eq!(
        batch(r#"{"copies":"2"}"#).unwrap_err().text().to_owned(),
        single(r#"{"copies":"2"}"#).unwrap_err().text().to_owned()
    );
    // Options that are not an object plan with the defaults.
    assert_eq!(single("[]").unwrap(), single("{}").unwrap());
    assert_eq!(single(r#"{"batch":false}"#).unwrap(), single("{}").unwrap());
    // A batch to a printer that is not a Brother is refused.
    assert_eq!(
        mb_printer_wasm::plan_json("m03", &[label()], r#"{"batch":true}"#)
            .unwrap_err()
            .text()
            .to_owned(),
        "printer protocol does not support native variable-raster batches"
    );
    // A job that is not a batch plans one page; a batch plans at least one.
    assert_eq!(
        mb_printer_wasm::plan_json("m03", &[label(), label()], "{}")
            .unwrap_err()
            .text()
            .to_owned(),
        "a job that is not a batch plans exactly one page"
    );
    assert_eq!(
        mb_printer_wasm::plan_json("m03", &[], "{}")
            .unwrap_err()
            .text()
            .to_owned(),
        "a job that is not a batch plans exactly one page"
    );
    assert_eq!(
        mb_printer_wasm::plan_json("ql-1100", &[], r#"{"batch":true}"#)
            .unwrap_err()
            .text()
            .to_owned(),
        "batch document count exceeds processing limit"
    );
    assert_eq!(
        mb_printer_wasm::plan_json("nope", &[label()], "{}")
            .unwrap_err()
            .text()
            .to_owned(),
        "unknown model: nope"
    );
}

#[test]
fn native_brother_batch_has_one_boundary_and_one_batch_cut_counter() {
    let plan = planned(
        "ql-1110nwb",
        &[continuous(100_000, 300), continuous(120_000, 300)],
        r#"{"copies":2,"batch":true,"continuous":{"cutMode":"after-job","extraFeedBeforeUm":0,"extraFeedAfterUm":0,"chainCopies":true}}"#,
    );
    assert_eq!(
        plan.actions
            .iter()
            .filter(|action| matches!(
                action,
                Action::JobBoundary {
                    kind: Boundary::Start
                }
            ))
            .count(),
        1
    );
    assert_eq!(
        commands(&plan, "ESC i A cut every"),
        [&[0x1b, 0x69, 0x41, 4][..]]
    );
    assert_eq!(commands(&plan, "print").len(), 4);
}

#[test]
fn wasm_facade_infers_brother_62x29_media_and_printable_rows() {
    let plan = planned("ql-1110nwb", &[page(62_000, 29_000, 300, false)], "{}");
    assert!(plan.actions.iter().any(|action| matches!(
        action,
        Action::CommandWrite { bytes, .. }
            if bytes == &[0x1b, 0x69, 0x7a, 0xce, 0x0b, 62, 29, 0x0f, 0x01, 0, 0, 0, 0]
    )));
}

#[test]
fn wasm_facade_rejects_oversized_options_and_copies() {
    let oversized = " ".repeat(mb_printer_core::limits::WireLimits::default().max_input_bytes + 1);
    assert_eq!(
        mb_printer_wasm::plan_json("m03", &[label()], &oversized)
            .unwrap_err()
            .text()
            .to_owned(),
        "request exceeds encoded input limit"
    );
    assert!(
        mb_printer_wasm::plan_json("m03", &[label()], r#"{"copies":1001}"#)
            .unwrap_err()
            .text()
            .to_owned()
            .contains("copies")
    );
}

#[test]
fn wasm_facade_uses_the_portable_bounded_ipp_codec() {
    use mb_printer_core::ipp::{
        self, Attribute, AttributeGroup, Message, Value, ValueTag, Version,
    };
    let message = Message {
        version: Version::V2_0,
        code: 0,
        request_id: 7,
        groups: vec![AttributeGroup {
            tag: ipp::PRINTER_ATTRIBUTES_TAG,
            attributes: vec![Attribute::new(
                b"x-vendor".to_vec(),
                Value::raw(ValueTag::Extension(0x7f), [1, 2, 3]),
            )],
        }],
        original_bytes: Vec::new(),
    };
    let bytes = message.encode(ipp::Limits::default()).unwrap();
    let json = mb_printer_wasm::decode_ipp_json(&bytes, 1024).unwrap();
    let decoded: Message = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.original_bytes, bytes);
    assert_eq!(decoded.groups, message.groups);
    assert_eq!(
        mb_printer_wasm::encode_ipp_json(&json, 1024).unwrap(),
        bytes
    );
    assert!(mb_printer_wasm::decode_ipp_json(&bytes, 8).is_err());
}

#[test]
fn wasm_build_info_reports_package_and_commit() {
    let info: serde_json::Value =
        serde_json::from_str(&mb_printer_wasm::build_info_json()).unwrap();
    assert_eq!(info["name"], "mb-printer-wasm");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    let commit = info["commit"].as_str().unwrap();
    assert!(
        commit == "unknown" || commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
        "{commit}"
    );
    assert!(info["dirty"].is_boolean());
    assert_eq!(
        info["protocolSourceCommit"],
        mb_printer_core::protocol::SOURCE_COMMIT
    );
}

/// The status the editor composed, until story E2-18, from
/// `parseBrotherStatus` or `parsePhomemoStatus` and `matchMedia` (mb-studio
/// `printer-sdk-adapter.ts`, `parseStatus`), without its `raw` frames: the
/// protocol, the status and, for a Brother printer, the matched media when
/// there is one. The two parsers are no longer exported (story E2-22); their
/// Rust functions are.
fn composed_status(model: &str, frames: &[Vec<u8>]) -> Result<serde_json::Value, String> {
    let printer = mb_printer_core::capabilities::by_id(model).unwrap();
    let mut status = serde_json::json!({ "protocol": printer.protocol });
    let decoded: serde_json::Value = if printer.protocol
        == mb_printer_core::capabilities::Protocol::Brother
    {
        let decoded: serde_json::Value = serde_json::from_str(
            &mb_printer_wasm::parse_brother_status_json(frames.last().unwrap())
                .map_err(|error| error.text().to_owned())?,
        )
        .unwrap();
        let media: serde_json::Value = serde_json::from_str(
            &mb_printer_wasm::match_media_json(
                model,
                decoded["mediaWidthMm"].as_f64().unwrap(),
                decoded["mediaLengthMm"].as_f64().unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        if !media.is_null() {
            status["media"] = media;
        }
        decoded
    } else {
        serde_json::from_str(
            &mb_printer_wasm::parse_phomemo_status_json(&serde_json::to_string(frames).unwrap())
                .map_err(|error| error.text().to_owned())?,
        )
        .unwrap()
    };
    for (key, value) in decoded.as_object().unwrap() {
        status[key] = value.clone();
    }
    Ok(status)
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
        .collect()
}

/// Story E2-09: `parseStatus` decodes every status reply of
/// `tests/fixtures/status-frames.json` as the editor's composition did,
/// error texts included, to the text the case records in `expected`, which
/// `wasm-node-equivalence.cjs` and `browser-equivalence.html` check the
/// WebAssembly module against.
#[test]
fn parse_status_matches_the_editor_composition() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/status-frames.json")).unwrap();
    let cases = fixture["cases"].as_array().unwrap();
    assert!(cases.len() >= 10);
    let mut media = 0;
    for case in cases {
        let model = case["model"].as_str().unwrap();
        let frames: Vec<Vec<u8>> = case["frames"]
            .as_array()
            .unwrap()
            .iter()
            .map(|frame| hex(frame.as_str().unwrap()))
            .collect();
        let text = mb_printer_wasm::parse_status_json(model, &frames)
            .map_err(|error| error.text().to_owned());
        let recorded = match &text {
            Ok(status) => serde_json::json!({ "status": status }),
            Err(error) => serde_json::json!({ "error": error }),
        };
        assert_eq!(recorded, case["expected"], "{}", case["name"]);
        let actual = text.map(|text| serde_json::from_str::<serde_json::Value>(&text).unwrap());
        let expected = composed_status(model, &frames);
        assert_eq!(actual, expected, "{}", case["name"]);
        media += usize::from(actual.is_ok_and(|status| status.get("media").is_some()));
    }
    assert!(media >= 2, "only {media} statuses name their media");
}

#[test]
fn parse_status_refuses_what_the_status_plan_refuses() {
    let status = |model: &str, frames: &[Vec<u8>]| {
        mb_printer_wasm::parse_status_json(model, frames)
            .unwrap_err()
            .text()
            .to_owned()
    };
    assert_eq!(status("nope", &[]), "unknown model: nope");
    // TSPL printers have no status request.
    assert_eq!(
        status("pm241", &[vec![0x1a, 0x05, 0x99]]),
        mb_printer_wasm::status_plan_json("pm241")
            .unwrap_err()
            .text()
            .to_owned()
    );
    // A Brother reply is the last frame; none is a reply of no bytes.
    assert_eq!(
        status("ql-1100", &[]),
        mb_printer_wasm::parse_brother_status_json(&[])
            .unwrap_err()
            .text()
            .to_owned()
    );
    let limits = mb_printer_core::limits::PlanLimits::default();
    assert_eq!(
        status("ql-1100", &[vec![0; limits.max_status_bytes + 1]]),
        "status frame exceeds processing limit"
    );
    assert_eq!(
        status("m110", &vec![vec![0x1a]; limits.max_status_frames + 1]),
        "status frames exceed processing limit"
    );
}
