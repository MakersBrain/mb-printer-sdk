<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# @makersbrain/studio-sdk

Deterministic browser and Node bindings for Makers' Brain v4 and v5 label
documents: validation, templates, records and zone batches, rendering,
measurement, PNG and PDF export, label sheets, PDF import and La Poste stamps.
The npm package is built from the Rust crate `mb-studio-wasm`, which wraps the
v5 code of `mb-studio-render`.

These are the Studio functions of `@makersbrain/printer-sdk`, under the same
names and with the same results and error texts (story E2-12). The printer
package keeps them until story E2-22; built without its default `studio`
feature it holds only the printer functions. The two packages never depend on
each other.

Browser applications use the web export and initialise its WASM module:

```js
import init, { validateDocument, renderPacked } from "@makersbrain/studio-sdk/web";
await init();
const errors = JSON.parse(validateDocument(documentJson));
const bytes = renderPacked(documentJson);
```

CommonJS Node applications use the synchronous Node export:

```js
const sdk = require("@makersbrain/studio-sdk/node");
const errors = JSON.parse(sdk.validateDocument(documentJson));
```

## Exports

`validateDocument`, `evaluateTemplate`, `evaluateTemplateContext`,
`materializeRecord`, `planZoneBatch`, `materializeZoneBatch`, `renderPacked`,
`renderPng`, `measureDocument`, `renderPdf`, `renderBatchPdf`, `planSheet`,
`buildSheetPdf`, `normalizePdf`, `extractLaPostePdf`, `renderMonoPage` and
`buildInfo`. `docs/engine-api.md` maps each to the `Engine` method that
replaces it.

`renderMonoPage(documentJson)` returns the page a thermal print plans from, a
`MonoPage`: `kind: "mono"`, `width`, `height`, `dpi`, the dots packed most
significant bit first in a `Uint8Array` `pixels`, and the document's `media`
in micrometres. The printer package's `plan(modelId, pages, optionsJson)`
plans such pages.

The authoritative Draft 2020-12 document schema is published at
`@makersbrain/studio-sdk/schema.json` (v5, with `schema-v4.json` and
`schema-v5.json`); generated structural declarations are available from
`@makersbrain/studio-sdk/schema`.

Within this repository, tests may use the stable generated entrypoint
`mb-printer-sdk/crates/mb-studio-wasm/pkg/web/mb_studio_wasm.js` after running
`npm run build` in this package.

## Build identity

`buildInfo()` returns JSON describing the embedded module: `name`
(`mb-studio-wasm`), `version`, the full git `commit` it was compiled from and
whether the tree was `dirty`. It has no `protocolSourceCommit`: this module
plans nothing. `build.rs` reads the commit from git; set
`MB_STUDIO_SDK_GIT_COMMIT` (and optionally `MB_STUDIO_SDK_GIT_DIRTY=1`) when
building from an archive or container without a repository. They are not the
printer package's `MB_SDK_GIT_COMMIT` and `MB_SDK_GIT_DIRTY`, so one build can
stamp each package with its own commit.

## PDF limitations

PDF decoding uses the pinned memory-safe pure-Rust Hayro backend. Embedded PDF
fonts and Hayro's permissively licensed substitutes for the 14 standard PDF
fonts are supported. CJK fonts must be embedded by the PDF producer; there is no
portable implicit system-font lookup. Encrypted or password-protected PDFs are
unsupported and return a distinct rejection. Malformed PDFs and pages over the
configured raster limit are also rejected.

## Build

Generated bindings use `wasm-bindgen-cli 0.2.127`. The module is compiled with
the workspace's `wasm-release` profile (LTO, one codegen unit, `opt-level =
"s"`) and then optimised with `wasm-opt -Oz` from binaryen 129, which also
drops its name section. Package metadata records the generator, the optimiser
and the license, and the tarball includes the complete AGPL-3.0-or-later
license text. The package is not published to a registry: it is marked
`private` until the Studio SDK's own release decides otherwise.
