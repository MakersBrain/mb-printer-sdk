<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# @makersbrain/printer-sdk

Deterministic browser and Node bindings for Makers' Brain v4 label validation,
rendering, PDF import/export, La Poste sheet extraction, printer capabilities,
and typed protocol plans.

Browser applications use the web export and initialize its WASM module:

```js
import init, { validateDocument, renderPacked } from "@makersbrain/printer-sdk/web";
await init();
const errors = JSON.parse(validateDocument(documentJson));
const bytes = renderPacked(documentJson);
```

`renderProtocolPlanWithOptions(documentJson, modelId, optionsJson)` accepts the
strict camel-case protocol option object, including `copies`, `density`, feed,
speed, offsets, TSPL media dimensions, and Brother cut/compression settings.
Unknown option fields and unsafe zero copy/cut cadence values are rejected.
`renderProtocolPlan` remains the deterministic default-options shorthand.

The same plan can be made in two steps. `renderMonoPage(documentJson)` returns
the page the print plans from, a `MonoPage`: `kind: "mono"`, `width`, `height`,
`dpi`, the dots packed most significant bit first in a `Uint8Array` `pixels`,
and the document's `media` in micrometres. `plan(modelId, pages, optionsJson)`
plans such pages, each with its own media, with the same options plus `batch`
for a Brother native batch, and returns the same plan JSON.
`parseStatus(modelId, frames)` decodes the `Uint8Array` status replies of a
`statusPlan` and names the matched media of a Brother printer.

The authoritative Draft 2020-12 document schema is published at
`@makersbrain/printer-sdk/schema.json`; generated structural declarations remain
available from `@makersbrain/printer-sdk/schema`.

CommonJS Node applications use the synchronous Node export:

```js
const sdk = require("@makersbrain/printer-sdk/node");
const errors = JSON.parse(sdk.validateDocument(documentJson));
```

`@makersbrain/printer-sdk/adapters` exports thin `WebBluetoothTransport`,
`WebUsbTransport`, and `WebSerialTransport` I/O wrappers. Plan execution is the
Promise-based `executePlan(planJson, transport, timing, signal, onProgress)`
export from the WebAssembly package and uses the same Rust executor as native
clients. Device discovery, permission prompts, opening, and interface claiming
remain application responsibilities. WebUSB exposes independent atomic-command
and physical-raster limits so a bulk endpoint can retain complete commands while
chunking raster data to its qualified packet size. Web Bluetooth requires
write-without-response and treats the notification characteristic as optional.
For a capability whose `flowControl` is `phomemo-credit`, construct
`WebBluetoothTransport` with `"phomemo-credit"` as its fourth argument. The
adapter then consumes limit/credit frames internally and gates every write;
the M110s capability marks its FF03 notification characteristic as required.

Within this repository, editor integration tests may use the stable generated
entrypoint `mb-printer-sdk/crates/mb-printer-wasm/pkg/web/mb_printer_wasm.js`
after running `npm run build` in this package.

## The printers-only build

The Studio functions (validation, templates, rendering, exports, sheets and
PDF import) and the three calls that render and plan in one step
(`renderProtocolPlan`, `renderProtocolPlanWithOptions` and
`renderProtocolBatchPlanWithOptions`) sit behind the crate's default feature
`studio` until story E2-22 removes them; the Studio package
`@makersbrain/studio-sdk` (`crates/mb-studio-wasm`) has the Studio functions
under the same names. `npm run build:printers` builds the crate without it
into the same `pkg/` and `dist/`: a module of the 13 printer functions
(`printerCapabilities`, `buildInfo`, `protocolPlan`, `mediaPresets`,
`matchMedia`, `statusPlan`, `parsePhomemoStatus`, `parseBrotherStatus`,
`decodeIpp`, `encodeIpp`, `plan`, `parseStatus` and `executePlan`), whose
`PROVENANCE.json` names the features. It plans the `MonoPage` that the Studio
package's `renderMonoPage` returns. `npm run build` makes the full module
again.

## Build identity

`buildInfo()` returns JSON describing the embedded module: `name`, `version`,
the full git `commit` it was compiled from, whether the tree was `dirty`, and
the `protocolSourceCommit` stamped into plans. `build.rs` reads the commit from
git; set `MB_SDK_GIT_COMMIT` (and optionally `MB_SDK_GIT_DIRTY=1`) when building
from an archive or container without a repository.

## PDF limitations

PDF decoding uses the pinned memory-safe pure-Rust Hayro backend. Embedded PDF
fonts and Hayro's permissively licensed substitutes for the 14 standard PDF
fonts are supported. CJK fonts must be embedded by the PDF producer; there is no
portable implicit system-font lookup. Encrypted or password-protected PDFs are
unsupported and return a distinct rejection. Malformed PDFs and pages over the
configured raster limit are also rejected.

Generated bindings use `wasm-bindgen-cli 0.2.127`. The module is compiled with
the workspace's `wasm-release` profile (LTO, one codegen unit, `opt-level =
"s"`) and then optimised with `wasm-opt -Oz` from binaryen 129, which also
drops its name section. Package metadata records the generator, the optimiser
and the license, and the tarball includes the complete AGPL-3.0-or-later
license text.
