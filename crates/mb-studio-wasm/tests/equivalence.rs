// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Studio exports against the v5 code they wrap, as the printer module's
//! own tests hold its Studio exports (story E2-12).
use mb_studio_render::v5::{Document, limits::WireLimits, render};
use std::collections::BTreeMap;
const DOC: &str = r#"{"version":4,"name":"eq","media":{"width":10000,"height":10000,"unit":"micrometre","dpi":203,"orientation":"portrait","printableBounds":{"x":0,"y":0,"width":10000,"height":10000},"shape":"rectangle"},"coordinateSystem":{"unit":"micrometre","origin":"top-left","rounding":"half-away-from-zero"},"elements":[{"type":"rectangle","id":"r","transform":{"x":1000,"y":1000,"width":8000,"height":8000},"zOrder":0,"strokeWidth":250,"fill":false}],"resources":[],"fields":[],"extensions":{}}"#;

#[test]
fn wasm_facade_and_native_render_are_identical() {
    let doc = Document::from_json(DOC).unwrap();
    let native = render::render(&doc, Default::default())
        .unwrap()
        .pack_msb()
        .unwrap();
    assert_eq!(mb_studio_wasm::render_packed(DOC).unwrap(), native);
    assert_eq!(mb_studio_wasm::validate_document_json(DOC), "[]");
}

#[test]
fn measurement_reports_versioned_physical_ink_bounds() {
    let encoded = mb_studio_wasm::measure_document_json(DOC).unwrap();
    let value: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(value["layoutVersion"], "mb-printer-layout-v1");
    assert_eq!(value["elements"][0]["instanceId"], "r");
    assert_eq!(value["elements"][0]["sourceElementId"], "r");
    let bounds = &value["contentBounds"];
    assert!(bounds["x"].as_i64().unwrap() <= 1_000);
    assert!(bounds["y"].as_i64().unwrap() <= 1_000);
    assert!(bounds["width"].as_i64().unwrap() >= 8_000);
    assert!(bounds["height"].as_i64().unwrap() >= 8_000);
}

#[test]
fn exports_render_png_and_pdf() {
    assert!(
        mb_studio_wasm::render_png(DOC)
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
    assert!(
        mb_studio_wasm::render_pdf(DOC)
            .unwrap()
            .starts_with(b"%PDF-1.4")
    );
    let batch = mb_studio_wasm::render_batch_pdf(&format!("[{DOC},{DOC}]")).unwrap();
    let pages: serde_json::Value =
        serde_json::from_str(&mb_studio_wasm::normalize_pdf_json(batch, 254, false).unwrap())
            .unwrap();
    assert_eq!(pages.as_array().unwrap().len(), 2);
    assert_eq!(pages[1]["sourcePage"], 2);
    assert!(mb_studio_wasm::normalize_pdf_json(vec![1, 2, 3], 72, true).is_err());
}

#[test]
fn templates_evaluate_with_and_without_a_context() {
    assert_eq!(
        mb_studio_wasm::evaluate_template_json("{{name|trim|upper}}", r#"{"name":" mb "}"#)
            .unwrap(),
        "MB"
    );
    assert_eq!(
        mb_studio_wasm::evaluate_template_context_json(
            "{{name}}",
            r#"{"name":"mb"}"#,
            "fr",
            "2026-12-24"
        )
        .unwrap(),
        "mb"
    );
}

#[test]
fn sheet_facade_plans_and_exports_with_structured_errors() {
    let definition = r#"{"kind":"grid","id":"one","paperWidthUm":30000,"paperHeightUm":20000,"rows":1,"columns":1,"labelWidthUm":10000,"labelHeightUm":10000,"marginLeftUm":5000,"marginTopUm":5000,"gapXUm":0,"gapYUm":0,"fillOrder":"row-major"}"#;
    let options = r#"{"firstSlot":0,"dpi":100}"#;
    let plan = mb_studio_wasm::plan_sheet_json(
        r#"{"itemCount":1,"labelWidthUm":10000,"labelHeightUm":10000}"#,
        definition,
        options,
    )
    .unwrap();
    let value: serde_json::Value = serde_json::from_str(&plan).unwrap();
    assert_eq!(value["pageCount"], 1);
    assert_eq!(value["layout"]["slots"][0]["xUm"], 5_000);

    let pdf =
        mb_studio_wasm::build_sheet_pdf_json(&format!("[{DOC}]"), definition, options).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.4"));

    let error = mb_studio_wasm::plan_sheet_json(
        r#"{"itemCount":1,"labelWidthUm":10000,"labelHeightUm":10000}"#,
        definition,
        r#"{"firstSlot":0,"dpi":0}"#,
    )
    .unwrap_err();
    assert_eq!(error.code, "sheet.invalid_dpi");

    let unknown_layout =
        definition.replace("\"kind\":\"grid\"", "\"kind\":\"grid\",\"bogus\":true");
    let error = mb_studio_wasm::plan_sheet_json(
        r#"{"itemCount":1,"labelWidthUm":10000,"labelHeightUm":10000}"#,
        &unknown_layout,
        options,
    )
    .unwrap_err();
    assert_eq!(error.code, "request.invalid_json");
}

#[test]
fn materialization_facade_matches_the_v5_code_and_preserves_structured_errors() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../mb-studio-render/fixtures/materialize/parity.json"
    ))
    .unwrap();
    let document_json = serde_json::to_string(&fixture["document"]).unwrap();
    let record_json = serde_json::to_string(&fixture["records"][0]).unwrap();
    let options_json = serde_json::to_string(&fixture["options"]).unwrap();
    let document: Document = serde_json::from_str(&document_json).unwrap();
    let record: BTreeMap<String, String> = serde_json::from_str(&record_json).unwrap();
    let native = mb_studio_render::v5::materialize::materialize_record(
        &document,
        &record,
        mb_studio_render::v5::materialize::MaterializeOptions {
            locale: fixture["options"]["locale"].as_str().unwrap(),
            current_date: fixture["options"]["currentDate"].as_str().unwrap(),
        },
    )
    .unwrap();
    let wasm: Document = serde_json::from_str(
        &mb_studio_wasm::materialize_record_json(&document_json, &record_json, &options_json)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(wasm).unwrap(),
        serde_json::to_value(native).unwrap()
    );

    let zone_ids = fixture["zoneIds"].clone();
    let input = serde_json::json!({ "recordCount": 3, "zoneIds": zone_ids });
    let plan: serde_json::Value = serde_json::from_str(
        &mb_studio_wasm::plan_zone_batch_json(&document_json, &input.to_string()).unwrap(),
    )
    .unwrap();
    assert_eq!(plan, fixture["expected"]["plan"]);

    let batch_options = serde_json::json!({
        "zoneIds": fixture["zoneIds"],
        "locale": fixture["options"]["locale"],
        "currentDate": fixture["options"]["currentDate"]
    });
    let pages: Vec<Document> = serde_json::from_str(
        &mb_studio_wasm::materialize_zone_batch_json(
            &document_json,
            &fixture["records"].to_string(),
            &batch_options.to_string(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(pages.len(), 2);
    pages.iter().for_each(|page| page.validate().unwrap());

    let error = mb_studio_wasm::plan_zone_batch_json(
        &document_json,
        r#"{"recordCount":1,"zoneIds":["missing"]}"#,
    )
    .unwrap_err();
    assert_eq!(error.version, 1);
    assert_eq!(error.code, "batch.unknown_zone");
    assert_eq!(error.details, serde_json::json!({ "index": 0 }));
    assert!(!error.message.contains("missing"));
}

#[test]
fn materialization_facade_rejects_record_counts_above_the_wire_limit() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../mb-studio-render/fixtures/materialize/parity.json"
    ))
    .unwrap();
    let document_json = fixture["document"].to_string();
    let records = vec![BTreeMap::<String, String>::new(); 1_001];
    let error = mb_studio_wasm::materialize_zone_batch_json(
        &document_json,
        &serde_json::to_string(&records).unwrap(),
        r#"{"zoneIds":["left"]}"#,
    )
    .unwrap_err();
    assert_eq!(error.code, "request.too_many_documents");
    let error = mb_studio_wasm::plan_zone_batch_json(
        &document_json,
        r#"{"recordCount":1001,"zoneIds":["left"]}"#,
    )
    .unwrap_err();
    assert_eq!(error.code, "request.too_many_documents");
}

#[test]
fn wasm_facade_rejects_oversized_wire_and_batch_requests() {
    let oversized = " ".repeat(WireLimits::default().max_input_bytes + 1);
    let validation: Vec<String> =
        serde_json::from_str(&mb_studio_wasm::validate_document_json(&oversized)).unwrap();
    assert!(validation[0].contains("encoded input limit"));
    assert_eq!(
        mb_studio_wasm::render_mono_page(&oversized).unwrap_err(),
        "request exceeds encoded input limit"
    );

    let documents = format!(
        "[{}]",
        std::iter::repeat_n(DOC, 101).collect::<Vec<_>>().join(",")
    );
    assert!(
        mb_studio_wasm::render_batch_pdf(&documents)
            .unwrap_err()
            .contains("document count")
    );
}

#[test]
fn wasm_build_info_reports_package_and_commit_without_a_protocol() {
    let info: serde_json::Value = serde_json::from_str(&mb_studio_wasm::build_info_json()).unwrap();
    assert_eq!(info["name"], "mb-studio-wasm");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
    let commit = info["commit"].as_str().unwrap();
    assert!(
        commit == "unknown" || commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
        "{commit}"
    );
    assert!(info["dirty"].is_boolean());
    assert_eq!(
        info.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["commit", "dirty", "name", "version"]
    );
}

#[test]
fn render_mono_page_is_the_dithered_render_packed_with_its_media() {
    let page = mb_studio_wasm::render_mono_page(DOC).unwrap();
    assert_eq!(
        page.raster.bytes(),
        mb_studio_wasm::render_packed(DOC).unwrap()
    );
    assert_eq!((page.raster.width(), page.raster.height()), (80, 80));
    assert_eq!(page.dpi, 203);
    assert_eq!(
        page.media,
        mb_studio_wasm::PageMedia {
            width_um: 10_000,
            height_um: 10_000,
            continuous: false,
        }
    );
    assert_eq!(
        serde_json::to_value(page.media).unwrap(),
        serde_json::json!({"widthUm": 10_000, "heightUm": 10_000, "continuous": false})
    );
    assert_eq!(
        mb_studio_wasm::render_mono_page("{").unwrap_err(),
        mb_studio_wasm::render_packed("{").unwrap_err()
    );
}
