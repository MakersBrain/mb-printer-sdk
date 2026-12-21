<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# mb-studio-render

The Studio document crate: the v6 document model now, the renderer later. The
`model` feature, on by default, holds the types generated from
`schema/studio-v6.schema.json`, their validation and the document limits. A
consumer that only validates documents builds with `default-features = false,
features = ["model"]` and does not compile the renderer once it exists.

The crate lives in mb-printer-sdk only until phase 2 of the universal editor
plan, which moves it to the `mb-studio-sdk` repository with its history. It is
not published (`publish = false`) and is outside the lockstep release of
`VERSIONING.md`. It depends on no other crate of this workspace, and no crate of
this workspace depends on it. The names are recorded in
`docs/studio-sdk-names.md`.

It builds for native Rust and `wasm32-unknown-unknown`.

Licensed under AGPL-3.0-or-later; see `LICENSE` at the repository root.
