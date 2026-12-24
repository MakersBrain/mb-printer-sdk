<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Studio SDK names

The Studio document code lives in
[mb-studio-sdk](https://github.com/MakersBrain/mb-studio-sdk), not here.
Its names were decided on 2026-12-21 (contract C1, first part):

| What | Name |
| --- | --- |
| Repository | `mb-studio-sdk` |
| Render crate | `mb-studio-render`, with the `model` feature for the types, validation and limits, `v5` for the v5 document code and `import-pdf` for the PDF import |
| WASM crate | `mb-studio-wasm` |
| npm package of the WASM crate | `@makersbrain/studio-sdk` |

`mb-studio-render` was created in this repository first, under its final
name, and the v5 document code moved into it from `mb-printer-core` (story
E2-11), beside `mb-studio-wasm` (story E2-12). Story E2-13 extracted them
with their history into mb-studio-sdk with `git filter-repo`, from this
repository's `main` at commit `fb3c2e75cca1dab7671970ac9bef6485986e2df0`,
together with `tools/convert-v5`, `tools/generate-types`, the Studio v6 and
the v4 and v5 label schemas, their fixtures, the WebAssembly goldens and the
E2-02 document records. Story E2-22 deleted them here; the history before
that commit stays in both repositories.

The two SDKs never depend on each other: `mb-printer-sdk` keeps the printers,
`mb-studio-sdk` the documents. `scripts/check_crate_boundary.py`, run in CI,
fails if any crate of this workspace depends on an `mb-studio-*` crate or on
any crate of the mb-studio-sdk repository; mb-studio-sdk's own check lets its
crates depend on `mb-printer-core` for their tests only.
