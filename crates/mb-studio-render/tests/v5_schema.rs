// SPDX-License-Identifier: AGPL-3.0-or-later
use mb_studio_render::v5::Document;
#[test]
fn shared_corpus_matches_json_schema_and_serde() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/mb-label-v4.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let valid = include_str!("../fixtures/v4/valid/all-elements.json");
    let value: serde_json::Value = serde_json::from_str(valid).unwrap();
    assert!(validator.is_valid(&value));
    Document::from_json(valid).unwrap().validate().unwrap();
    let invalid = include_str!("../fixtures/v4/invalid/unknown-element-field.json");
    let value: serde_json::Value = serde_json::from_str(invalid).unwrap();
    assert!(!validator.is_valid(&value));
    assert!(Document::from_json(invalid).is_err());
    for (name, semantic_invalid) in [
        (
            "zone-cycle",
            include_str!("../fixtures/v4/invalid-semantic/zone-cycle.json"),
        ),
        (
            "group-cycle",
            include_str!("../fixtures/v4/invalid-semantic/group-cycle.json"),
        ),
        (
            "constraint-zone",
            include_str!("../fixtures/v4/invalid-semantic/constraint-zone.json"),
        ),
        (
            "missing-resource",
            include_str!("../fixtures/v4/invalid-semantic/missing-resource.json"),
        ),
        (
            "resource-hash",
            include_str!("../fixtures/v4/invalid-semantic/resource-hash.json"),
        ),
        (
            "zone-missing-clone",
            include_str!("../fixtures/v4/invalid-semantic/zone-missing-clone.json"),
        ),
        (
            "group-missing-parent",
            include_str!("../fixtures/v4/invalid-semantic/group-missing-parent.json"),
        ),
        (
            "resource-type",
            include_str!("../fixtures/v4/invalid-semantic/resource-type.json"),
        ),
    ] {
        let value: serde_json::Value = serde_json::from_str(semantic_invalid).unwrap();
        assert!(
            validator.is_valid(&value),
            "{name} must remain schema-valid"
        );
        let document = Document::from_json(semantic_invalid).unwrap();
        assert!(document.validate().is_err(), "{name} must fail semantics");
    }
}

#[test]
fn version_5_schema_accepts_v4_and_v5_and_agrees_with_serde() {
    let v5: serde_json::Value =
        serde_json::from_str(include_str!("../schema/mb-label-v5.schema.json")).unwrap();
    let v4: serde_json::Value =
        serde_json::from_str(include_str!("../schema/mb-label-v4.schema.json")).unwrap();
    let validator = jsonschema::validator_for(&v5).unwrap();
    let v4_validator = jsonschema::validator_for(&v4).unwrap();
    let old = include_str!("../fixtures/v4/valid/all-elements.json");
    assert!(validator.is_valid(&serde_json::from_str(old).unwrap()));
    let new = include_str!("../fixtures/v5/valid/all-elements.json");
    let value: serde_json::Value = serde_json::from_str(new).unwrap();
    assert!(validator.is_valid(&value));
    assert!(
        !v4_validator.is_valid(&value),
        "the frozen v4 schema must still reject v5 fields"
    );
    let document = Document::from_json(new).unwrap();
    document.validate().unwrap();
    // Writing fills v4 defaults (visible, locked, null group) but must keep every v5 field.
    let written = serde_json::to_value(&document).unwrap();
    assert_eq!(written["media"]["background"], value["media"]["background"]);
    for (index, element) in value["elements"].as_array().unwrap().iter().enumerate() {
        for field in [
            "color",
            "fillColor",
            "strokeColor",
            "opacityPermille",
            "letterSpacing",
            "lineHeightPermille",
            "fontStyle",
            "underline",
            "runs",
        ] {
            assert_eq!(written["elements"][index][field], element[field], "{field}");
        }
    }
    assert!(validator.is_valid(&written));
    let mixed = include_str!("../fixtures/v5/invalid-semantic/v4-uses-v5-field.json");
    assert!(validator.is_valid(&serde_json::from_str(mixed).unwrap()));
    assert!(Document::from_json(mixed).unwrap().validate().is_err());
    let runs = include_str!("../fixtures/v5/invalid-semantic/text-runs-mismatch.json");
    assert!(validator.is_valid(&serde_json::from_str(runs).unwrap()));
    assert!(
        Document::from_json(runs)
            .unwrap()
            .validate()
            .unwrap_err()
            .iter()
            .any(|error| matches!(error, mb_studio_render::v5::ValidationError::TextRuns(_)))
    );
}
