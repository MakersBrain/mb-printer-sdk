<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# mb-studio-render

The Studio document crate: the v6 document model now, the renderer later. The
`model` feature, on by default, will hold the types generated from the v6
schema, their validation and the document limits; it is empty until epic E1
generates them. A
consumer that only validates documents builds with `default-features = false,
features = ["model"]` and does not compile the renderer once it exists.

The crate lives in mb-printer-sdk only until phase 2 of the universal editor
plan, which moves it to the `mb-studio-sdk` repository with its history. It is
never published to crates.io (`publish = false`) and is outside the lockstep
release of `VERSIONING.md`. Until phase 2 it carries the workspace version, and
the GitHub release attaches its `.crate` archive as a build artifact, as it
does for the other unpublished crates. It depends on no other crate of this workspace, and no crate of
this workspace depends on it. The names are recorded in
`docs/studio-sdk-names.md`.

It builds for native Rust and `wasm32-unknown-unknown`.

Its tests check the v6 schema and fixtures (`tests/schema.rs`) and hold the
reference reader of the `.mbs` package contract, `schema/studio-package.md`
(`tests/package_contract.rs`), whose fixtures
`examples/write_package_fixtures.rs` writes.

Licensed under AGPL-3.0-or-later; see `LICENSE` at the repository root.
