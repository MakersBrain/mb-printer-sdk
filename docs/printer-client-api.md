<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# PrinterClient API

The contract between the Studio editor and the printer module,
`mb-printer-wasm` and its npm package `@makersbrain/printer-sdk`: the
`PrinterClient` half of the engine API that story E1-09 of the mb-studio
[E1 stories](https://github.com/MakersBrain/mb-studio/blob/main/docs/stories/e1-v6-schema.md)
wrote as `docs/engine-api.md`. Story E2-22 split that file: the `Engine` half,
for the Studio module `mb-studio-wasm` (`@makersbrain/studio-sdk`), lives on in
[mb-studio-sdk](https://github.com/MakersBrain/mb-studio-sdk/blob/main/docs/engine-api.md).
The TypeScript side is
[`packages/studio-editor/src/engine/engine.ts`](https://github.com/MakersBrain/mb-studio/blob/main/packages/studio-editor/src/engine/engine.ts)
in mb-studio: `PrinterClient`, its request and result types and
`EngineError`. This file is the Rust side: the function the printer module
exports for each method, what crosses as bytes, and what becomes of each of
today's 11 WebAssembly functions. Section 3.3 of the
[universal editor plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/universal-editor-plan.md#33-engine-api-across-wasm)
shows the API. It may change until E2 ships it.

`crates/mb-printer-wasm/tests/engine_api.rs` reads the table of today's
functions and the `#[wasm_bindgen]` exports of
`crates/mb-printer-wasm/src/wasm/bindings.rs`, and fails when a function is
missing from the table, listed twice, or listed without being exported, or
when a row names a method that the method table below does not list.

## Where the printer module runs

| Client | WASM crate, npm package | Runs |
| --- | --- | --- |
| `Engine` | `mb-studio-wasm`, `@makersbrain/studio-sdk`, in mb-studio-sdk | inline on the page and in a worker |
| `PrinterClient` | `mb-printer-wasm`, `@makersbrain/printer-sdk` | on the page, where `execute` reaches the transports (Web Bluetooth, WebUSB, Web Serial, the local agent) |

The printer module reads no document: the Studio module renders each page,
and the printer module fits, plans and executes it.

## PrinterClient

Each method of `PrinterClient` with the function `mb-printer-wasm` exports for
it. Eight of the exports exist today: six under the method's name, and
`definitions` and `execute` under today's `printerCapabilities` and
`executePlan`. `plan` and `parseStatus` exist in a first form since story
E2-09 (below); `prepare` is new.

| Method | Rust export | Wraps |
| --- | --- | --- |
| `PrinterClient.buildInfo` | `build_info() -> String` (exists) | `BUILD_INFO` |
| `PrinterClient.definitions` | `printer_capabilities() -> String` (exists, `printerCapabilities`) | `capabilities::bundled` |
| `PrinterClient.mediaPresets` | `media_presets(model: &str)` (exists) | `media::presets_for` |
| `PrinterClient.matchMedia` | `match_media(model: &str, width_mm: f64, height_mm: f64)` (exists) | `media::match_media` |
| `PrinterClient.prepare` | `prepare(pages: js_sys::Array, raster_json: &str) -> Result<js_sys::Array, JsValue>` | `raster::prepare` (dithering moves there in phase 4, plan 3.2) |
| `PrinterClient.plan` | `plan(model: &str, pages: js_sys::Array, media_json: &str, options_json: &str) -> Result<JsValue, JsValue>` | `raster::prepare` for grey and colour pages, then `language::PageLanguage::plan` of the model's page language (`protocol::plan_with`, within `limits::PlanLimits`). `options_json` carries the operator's extra feed of a continuous job (`extraFeedBeforeUm`, `extraFeedAfterUm`, as `page::ContinuousJobOptions` requires today), which the model's `continuousMedia` bounds (`minimum_extra_feed_mm`, `maximum_extra_feed_mm`) |
| `PrinterClient.statusPlan` | `status_plan(model: &str)` (exists) | `PageLanguage::status_plan` (`protocol::status_plan`) |
| `PrinterClient.parseStatus` | `parse_status(model: &str, frames: js_sys::Array) -> Result<String, JsValue>` | `PageLanguage::parse_status` (`protocol::brother_parse_status`, `protocol::phomemo_parse_status`), then `media::match_media` to name the media |
| `PrinterClient.execute` | `execute_plan(plan, transport, timing, signal, on_progress)` (exists, `executePlan`) | `mb_printer_executor::execute_with_options` |

A page in `pages` is an object with `kind`, `width`, `height`, `dpi` and a
`Uint8Array` of pixels (or of PDF bytes), as `PrinterPage` in `engine.ts`
describes; the bindings read each `Uint8Array` without going through JSON.
`plan` returns the plan with each write's bytes as a `Uint8Array`, which the
editor's `ProtocolPlan` already holds; today `plan` writes them as JSON arrays
of numbers.

The first form of `plan` and `parseStatus` let the editor print in two steps,
the page rendered by the Studio module's `renderMonoPage` and then planned
here (story E2-09):

- `plan(model, pages, optionsJson)` takes `MonoPage`s, `{ kind: "mono",
  width, height, dpi, pixels, media: { widthUm, heightUm, continuous } }`
  (`MonoPage` and `PageMedia` in the package's types), as `renderMonoPage`
  returns them, each with its own media in micrometres, instead of one
  `media_json` for the job: the head fitting, the batch checks and the
  continuous length check read each page's media, which rows at a dpi cannot
  give back exactly. `optionsJson` is the options JSON of the print exports
  that rendered and planned in one call until story E2-22, plus `batch`,
  read as `page::JobOptions::from_json` reads it. It returns their plan
  JSON, the writes as JSON arrays of numbers, until story E2-37 turns them
  into `Uint8Array`s. It refuses `pages` that is not an array, and a page
  that is not `mono`, whose `pixels` is not a `Uint8Array` packed to its
  width and height, or whose media size is not a positive whole number of
  micrometres. More than 1,000 pages get the job's count error, as the batch
  call gave it, without being read. The options are held to 16 MiB. The
  packed pixels of all the pages of one `plan` call together are at most
  50 MB (`PlanLimits::max_total_pixels`, 400 million dots), so that the
  bindings never copy more out of JavaScript. A batch of 255 long labels,
  62 x 200 mm at 300 dpi, reaches it. It wraps `mb_printer_wasm::plan_json`,
  which calls `page::plan_pages`.
- `parseStatus(model, frames)` takes the frames as `Uint8Array`s and returns
  JSON: the model's `protocol`, the status (`protocol::brother_parse_status`
  of the last frame for a Brother printer, `protocol::phomemo_parse_status`
  of all the frames for the Phomemo families) and, for a Brother printer, the
  `media` preset that `media::match_media` names, left out when none
  matches. It refuses the printers that `statusPlan` refuses, frames that are
  not an array, and more than `max_status_frames` (100,000) frames before
  reading any, a Brother printer included. It wraps
  `mb_printer_wasm::parse_status_json`.

For every plan record of story E2-02, `plan` of the `renderMonoPage` pages
gave the plan text, or the error text, of `renderProtocolPlanWithOptions` or,
with `"batch": true`, of `renderProtocolBatchPlanWithOptions`, byte for byte,
before story E2-22 deleted those two exports. The records of page to plan,
`fixtures/protocol/page-plans.json`, keep that here
(`crates/mb-printer-wasm/tests/thermal_plan_records.rs` natively,
`wasm-node-equivalence.cjs` in Node and `browser-equivalence.html` in
Chromium), and mb-studio-sdk keeps the document records.

## What crosses as bytes

Following section 8.3 of the
[architecture review plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/label-printing-editor-architecture-plan.md#83-binary-boundaries),
bulk data crosses as `Uint8Array` and never as JSON arrays of numbers. The
small requests and results cross as JSON text.

| Bytes | Direction | Today |
| --- | --- | --- |
| a rendered page (`PrinterPage`) | page to printer module | the packed mono page of `plan` is already `Uint8Array` |
| status frames (`parseStatus`) | page to printer module | already `Uint8Array`s |
| plan writes (`plan`) | printer module to page | JSON arrays of numbers |

`execute` stays on the page with its transport; it takes an `AbortSignal` and
a progress callback, as `executePlan` does today.

## Errors

Every export returns `Result<_, JsValue>` whose error is to be the wire error
of section 8.2 of the architecture review plan, built by the bindings as a
plain object with `version` 1, a dotted lower-case `code`, a fixed `message`
and `details` (`item`, `page`, `action`, `field`). `EngineError` and
`isEngineError` in `engine.ts` are its TypeScript type and guard. Today `executePlan` resolves to a result with an `errorCode`, or
rejects with an `Error` that has a `code`; the other exports throw the Rust
error's text as a string. Story E2-37 replaces those with codes and gives
`plan` its byte results.

## Open for E2 and E4

- **Raster hints.** An image's `rasterHint` (`dither`, `threshold`,
  `invert`) overrides the profile's `raster` for that image, but `prepare`
  and `plan` take one setting per call, so the hint cannot reach the
  dithering in `mb-printer-core`. The fuller fix is an optional list of
  regions on grey and RGBA `PrinterPage`s, each with its own setting, which
  the render module fills from the scene.
- **Printing on the page.** `prepare` and `plan` run on the page with the
  printer module. Measure a 1,000-record batch; if it stalls the page, run the
  printer module in the worker too and keep only `execute` on the page.
- **Error fixtures.** As section 8.2 of the architecture review plan asks,
  contract fixtures cover every error code the exports return.

## Today's functions

Each of the 11 functions that `crates/mb-printer-wasm/src/wasm/bindings.rs`
exports today (`executePlan` at line 376), in the order of that file, and the
methods that replace it. A row whose last column starts with **Dropped:** or
**Stays outside:** gives the reason. 10 of the 11 wrap a plain function of
`crates/mb-printer-wasm/src/lib.rs`; `executePlan` calls
`mb_printer_executor` itself. "Equivalence" is the SDK's
`wasm-node-equivalence.cjs` and `browser-equivalence.html`, which CI runs.

| Function | Called today by | Becomes |
| --- | --- | --- |
| `printerCapabilities` | editor | `PrinterClient.definitions` |
| `buildInfo` | editor | `PrinterClient.buildInfo`; the Studio module has its own |
| `protocolPlan` | equivalence | `PrinterClient.plan` with one mono page, without today's fixed 62 x 29 mm Brother media |
| `mediaPresets` | editor | `PrinterClient.mediaPresets` |
| `matchMedia` | editor | `PrinterClient.matchMedia` |
| `statusPlan` | editor | `PrinterClient.statusPlan` |
| `decodeIpp` | SDK adapters | **Stays outside:** the IPP codec of `@makersbrain/printer-sdk/adapters` (`browser-adapters.ts`), which no Studio code calls |
| `encodeIpp` | SDK adapters | **Stays outside:** the IPP codec of `@makersbrain/printer-sdk/adapters`, as `decodeIpp` |
| `plan` | editor, equivalence | `PrinterClient.plan` |
| `parseStatus` | editor, equivalence | `PrinterClient.parseStatus` |
| `executePlan` | editor | `PrinterClient.execute` |

### Removed in E2

Functions that `bindings.rs` exported before E2 and no longer does:

- `importV3`, removed by story E2-03 with `mb_printer_core::importer` and the
  v3 fixtures: decision D6 replaces the v3 and v5 imports with the one-time
  converter.
- The Studio functions, removed by story E2-22: `validateDocument`,
  `evaluateTemplate`, `evaluateTemplateContext`, `materializeRecord`,
  `planZoneBatch`, `materializeZoneBatch`, `renderPacked`, `renderPng`,
  `measureDocument`, `renderPdf`, `renderBatchPdf`, `planSheet`,
  `buildSheetPdf`, `normalizePdf`, `extractLaPostePdf` and `renderMonoPage`.
  The Studio module `mb-studio-wasm` of mb-studio-sdk exports them under the
  same names (story E2-12). `extractLaPoste` went with them and was not
  carried over: nobody called it.
- `renderProtocolPlan`, `renderProtocolPlanWithOptions` and
  `renderProtocolBatchPlanWithOptions`, removed by story E2-22: the editor
  renders each page with the Studio module's `renderMonoPage` and plans them
  with `plan` (stories E2-09 and E2-10).
- `parseBrotherStatus` and `parsePhomemoStatus`, removed by story E2-22:
  `parseStatus` replaced them (stories E2-09 and E2-18). Their Rust
  functions, `parse_brother_status_json` and `parse_phomemo_status_json`,
  stay for the tests, which compare `parse_status_json` with them.
