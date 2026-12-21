// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes the `.mbs` package fixtures of `schema/studio-package.md` to
//! `fixtures/package/` at the repository root and to this crate's copy.
//!
//! ```sh
//! cargo run -p mb-studio-render --example write_package_fixtures
//! ```
//!
//! The bytes depend only on `fixtures/v6/valid/` and on the code in
//! `tests/package_support/`: no clock, no compressor library. Running it
//! twice gives identical files, and `tests/package_contract.rs` fails when a
//! committed fixture is not what this writes.

use std::fs;
use std::path::Path;

#[allow(dead_code)]
#[path = "../tests/package_support/writer.rs"]
mod writer;

#[allow(dead_code)]
#[path = "../tests/package_support/fixtures.rs"]
mod fixtures;

fn main() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixtures = fixtures::all(crate_dir);
    for root in [
        crate_dir.join("../../fixtures/package"),
        crate_dir.join("fixtures/package"),
    ] {
        // Start from empty folders, so a fixture that is no longer generated
        // does not linger.
        for kind in ["valid", "invalid"] {
            let folder = root.join(kind);
            if folder.exists() {
                fs::remove_dir_all(&folder).expect("remove the old fixtures");
            }
            fs::create_dir_all(&folder).expect("create the fixture folder");
        }
        for (name, bytes) in &fixtures {
            fs::write(root.join(name), bytes).expect("write a fixture");
        }
    }
    let total: usize = fixtures.iter().map(|(_, bytes)| bytes.len()).sum();
    println!("wrote {} package fixtures, {total} bytes", fixtures.len());
}
