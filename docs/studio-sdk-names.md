<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Studio SDK names

Phase 2 of the universal editor plan moves the Studio document code out of
this repository into a second SDK. Its names were decided on 2026-12-21
(contract C1, first part):

| What | Name |
| --- | --- |
| Repository | `mb-studio-sdk` |
| Render crate | `mb-studio-render`, with the `model` feature for the types, validation and limits |
| WASM crate | `mb-studio-wasm` |
| npm package of the WASM crate | `@makersbrain/studio-sdk` |

`crates/mb-studio-render` is created here first, under its final name, so the
v6 types, validation and converter have a home that phase 2 moves with
`git filter-repo` without renaming. It has `publish = false`, depends on no
other crate of this workspace, and is not part of the lockstep release of
`VERSIONING.md`: crates.io never receives it. Until phase 2 it carries the
workspace version, and the GitHub release attaches its `.crate` archive as a
build artifact, as it does for the other unpublished crates. Story E2-12
adds `crates/mb-studio-wasm`, also with `publish = false`, and its npm package
`@makersbrain/studio-sdk`, which is private and not published until the
Studio SDK's own release.

The two SDKs never depend on each other: `mb-printer-sdk` keeps the printers,
`mb-studio-sdk` the documents.

The rest of C1 is left to epic E2: creating the `mb-studio-sdk` repository
and its submodule in the root repository, and the second SDK pin in the editor
(`mb-studio`) and in `mb-printer-cli`.
