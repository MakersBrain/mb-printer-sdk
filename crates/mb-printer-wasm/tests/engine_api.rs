// SPDX-License-Identifier: AGPL-3.0-or-later
//! `docs/printer-client-api.md` maps each function that
//! `src/wasm/bindings.rs` exports to the `PrinterClient` methods that replace
//! it, or says why it is dropped or stays outside the contract (story E1-09;
//! the file was the `PrinterClient` half of `docs/engine-api.md` until story
//! E2-22). This test keeps the two files in step: every export is in the
//! table once, the table lists nothing that is not exported, and every
//! method a row names is in the method table of the same file. It reads both
//! files from the repository, so it runs in the workspace, not from a
//! packaged crate.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

const DOC: &str = "docs/printer-client-api.md";
const SECTION: &str = "## Today's functions";
const CLIENT: &str = "PrinterClient.";
const OUTSIDE: [&str; 2] = ["**Dropped:**", "**Stays outside:**"];

fn read(relative: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
}

/// The JavaScript names of the functions a bindings file exports: each
/// `#[wasm_bindgen ...]` attribute at the start of a line, on a `pub fn` or a
/// `pub async fn`, named by its `js_name` or else by the function. An
/// exported item that is not a function fails, so that nothing is skipped
/// silently.
fn exports(source: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    let mut names = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !line.starts_with("#[wasm_bindgen") {
            continue;
        }
        let item = lines[index + 1..]
            .iter()
            .map(|line| line.trim_start())
            .find(|line| !line.starts_with("#[") && !line.starts_with("///"))
            .unwrap_or_else(|| panic!("line {}: an attribute on nothing", index + 1));
        let function = item
            .strip_prefix("pub fn ")
            .or_else(|| item.strip_prefix("pub async fn "))
            .unwrap_or_else(|| {
                panic!(
                    "line {}: an export that is not a function: {item}",
                    index + 1
                )
            });
        let name = match line.split_once("js_name") {
            Some((_, rest)) => rest.trim_start().trim_start_matches('=').trim_start(),
            None => function,
        };
        let end = name
            .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .unwrap_or(name.len());
        names.push(name[..end].to_owned());
    }
    names
}

/// The cells of the table rows in `text` whose first cell is code.
fn rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|line| line.starts_with("| `"))
        .map(|line| {
            line.trim_matches('|')
                .split('|')
                .map(|cell| cell.trim().to_owned())
                .collect()
        })
        .collect()
}

/// The mapping table, as function name and last cell, in file order.
fn mapping(doc: &str) -> Vec<(String, String)> {
    let start = doc
        .find(&format!("\n{SECTION}\n"))
        .unwrap_or_else(|| panic!("{DOC} has no section {SECTION:?}"));
    let section = &doc[start + 1 + SECTION.len()..];
    let section = section.split("\n## ").next().unwrap_or_default();
    rows(section)
        .into_iter()
        .map(|cells| {
            let name = cells[0].trim_matches('`').to_owned();
            (name, cells.last().cloned().unwrap_or_default())
        })
        .collect()
}

/// The methods the method table lists, outside the mapping section.
fn methods(doc: &str) -> BTreeSet<String> {
    let before = doc
        .split(&format!("\n{SECTION}\n"))
        .next()
        .unwrap_or_default();
    rows(before)
        .into_iter()
        .map(|cells| cells[0].trim_matches('`').to_owned())
        .filter(|name| name.starts_with(CLIENT))
        .collect()
}

/// The methods a mapping cell names, such as `PrinterClient.plan`.
fn named_methods(cell: &str) -> Vec<String> {
    cell.split('`')
        .skip(1)
        .step_by(2)
        .filter(|code| code.starts_with(CLIENT))
        .map(str::to_owned)
        .collect()
}

/// Everything wrong with `doc`'s mapping of the exports of `bindings`.
fn problems(bindings: &str, doc: &str) -> Vec<String> {
    let exported: BTreeSet<String> = exports(bindings).into_iter().collect();
    let methods = methods(doc);
    let mut problems = Vec::new();
    let mut counts = BTreeMap::<&str, usize>::new();
    let mapping = mapping(doc);
    for (name, target) in &mapping {
        *counts.entry(name).or_default() += 1;
        if !exported.contains(name) {
            problems.push(format!(
                "{name} is in the table but bindings.rs does not export it"
            ));
        }
        if let Some(prefix) = OUTSIDE.iter().find(|prefix| target.starts_with(**prefix)) {
            if target[prefix.len()..].trim().is_empty() {
                problems.push(format!("{name} gives no reason"));
            }
            continue;
        }
        let named = named_methods(target);
        if named.is_empty() {
            problems.push(format!(
                "{name} names no method and is not dropped: {target:?}"
            ));
        }
        for method in named {
            if !methods.contains(&method) {
                problems.push(format!(
                    "{name} names {method}, which the method table does not list"
                ));
            }
        }
    }
    for (name, count) in &counts {
        if *count > 1 {
            problems.push(format!("{name} is in the table {count} times"));
        }
    }
    for name in &exported {
        if !counts.contains_key(name.as_str()) {
            problems.push(format!("{name} is exported but not in the table"));
        }
    }
    let stated = format!("Each of the {} functions", exported.len());
    if !doc.contains(&stated) {
        problems.push(format!("the section does not say {stated:?}"));
    }
    problems
}

#[test]
fn printer_client_api_maps_every_wasm_export_once() {
    let bindings = read("src/wasm/bindings.rs");
    let doc = read(&format!("../../{DOC}"));
    assert!(
        !exports(&bindings).is_empty(),
        "no export found in bindings.rs"
    );
    let problems = problems(&bindings, &doc);
    assert!(problems.is_empty(), "{DOC}:\n{}", problems.join("\n"));
}

#[test]
fn reads_the_exports_of_a_bindings_file() {
    let source = "\
#[wasm_bindgen(js_name=printerCapabilities)]
pub fn printer_capabilities() -> String {}
/// Plain name.
#[wasm_bindgen]
pub fn plain() {}
#[wasm_bindgen(js_name = executePlan, unchecked_return_type = \"ExecutionResult\")]
pub async fn execute_plan(
    #[wasm_bindgen(unchecked_param_type = \"ReferenceTiming\")] timing: JsValue,
) {}
";
    assert_eq!(
        exports(source),
        ["printerCapabilities", "plain", "executePlan"]
    );
}

#[test]
#[should_panic(expected = "an export that is not a function")]
fn refuses_an_export_it_cannot_read() {
    exports("#[wasm_bindgen]\npub struct PrinterClient;\n");
}

#[test]
fn finds_a_missing_an_extra_and_a_repeated_row() {
    let bindings =
        "#[wasm_bindgen(js_name=a)]\npub fn a() {}\n#[wasm_bindgen(js_name=b)]\npub fn b() {}\n";
    let doc = "\
| `PrinterClient.run` | x |
| `Engine.walk` | x |

## Today's functions

Each of the 2 functions.

| `a` | editor | `PrinterClient.run` |
| `a` | editor | `Engine.walk` |
| `c` | nobody | **Dropped:** |
| `d` | nobody | something else |
";
    assert_eq!(
        problems(bindings, doc),
        [
            "a names no method and is not dropped: \"`Engine.walk`\"",
            "c is in the table but bindings.rs does not export it",
            "c gives no reason",
            "d is in the table but bindings.rs does not export it",
            "d names no method and is not dropped: \"something else\"",
            "a is in the table 2 times",
            "b is exported but not in the table",
        ]
    );
}
