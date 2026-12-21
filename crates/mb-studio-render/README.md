<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# mb-studio-render

The Studio document crate: the v6 document model now, the renderer later. The
`model` feature, on by default, holds the types generated from the v6 schema
and `model::validate`, which accepts or refuses a document against the
schema, the rules of `schema/studio-v6.md` and the document limits, with
errors that carry no document data. A consumer that only
validates documents builds with `default-features = false, features =
["model"]` and does not compile the renderer once it exists. Without `model`
the crate has no dependencies.

The types are in `src/model/generated.rs`, written by `tools/generate-types`
from `schema/studio-v6.schema.json` at the repository root. Do not edit that
file: change the schema, run
`cargo run --manifest-path tools/generate-types/Cargo.toml` from the
repository root and commit both. CI runs the generator with `--check` and fails when the
file differs from what the schema generates. The `model` module re-exports the
types under fixed names (`StudioDocument`, `Page`, `Element`, `Story`, `Font`,
`Resource`, `Swatch`, `OutputProfile`); the generated module itself is
private.

The crate lives in mb-printer-sdk only until phase 2 of the universal editor
plan, which moves it to the `mb-studio-sdk` repository with its history. It is
never published to crates.io (`publish = false`) and is outside the lockstep
release of `VERSIONING.md`. Until phase 2 it carries the workspace version, and
the GitHub release attaches its `.crate` archive as a build artifact, as it
does for the other unpublished crates. It depends on no other crate of this workspace, and no crate of
this workspace depends on it. The names are recorded in
`docs/studio-sdk-names.md`.

It builds for native Rust and `wasm32-unknown-unknown`. On wasm32 the
`model` feature turns on getrandom's `wasm_js` backend for jsonschema's
hashing, so the module imports `crypto.getRandomValues` through
wasm-bindgen.

Licensed under AGPL-3.0-or-later; see `LICENSE` at the repository root.
