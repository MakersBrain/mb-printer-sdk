<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Engine API

The contract between the Studio editor and the two WebAssembly modules that
epic E2 builds, written by story E1-09 of the mb-studio
[E1 stories](https://github.com/MakersBrain/mb-studio/blob/main/docs/stories/e1-v6-schema.md).
The TypeScript side is
[`packages/studio-editor/src/engine/engine.ts`](https://github.com/MakersBrain/mb-studio/blob/main/packages/studio-editor/src/engine/engine.ts)
in mb-studio: `Engine`, `PrinterClient`, their request and result types, the
worker message envelope and `EngineError`. This file is the Rust side: the
function E2 exports for each method, the resource store, which calls are
synchronous, what crosses as bytes, and what becomes of each of today's 33
WebAssembly functions. Section 3.3 of the
[universal editor plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/universal-editor-plan.md#33-engine-api-across-wasm)
shows the API. Nothing implements it yet, and it may change until E2 ships it.
It moves to `mb-studio-sdk` in phase 2, with the Studio crates.

`crates/mb-printer-wasm/tests/engine_api.rs` reads the table of today's
functions and the `#[wasm_bindgen]` exports of
`crates/mb-printer-wasm/src/wasm/bindings.rs`, and fails when a function is
missing from the table, listed twice, or listed without being exported, or
when a row names a method that the method tables below do not list.
`crates/mb-studio-wasm/tests/engine_api.rs` does the same for the Studio
module, `mb-studio-wasm` (story E2-12), with the last table of this file,
whose rows name `Engine` methods only.

## Two modules, three places

| Client | WASM crate, npm package | Runs |
| --- | --- | --- |
| `Engine` | `mb-studio-wasm`, `@makersbrain/studio-sdk` (C1, `docs/studio-sdk-names.md`) | inline on the page for `evaluate` and `measureText`; in a worker for everything else |
| `Engine`, PDF import | a second module of `mb-studio-wasm`, built with the `import-pdf` feature of `mb-studio-render` | in the worker only, loaded when the user first imports a PDF |
| `PrinterClient` | `mb-printer-wasm`, `@makersbrain/printer-sdk` | on the page, where `execute` reaches the transports (Web Bluetooth, WebUSB, Web Serial, the local agent) |

The Studio module is one module with two hosts (spike S3 in mb-studio's
`docs/spikes/s3-wasm-size.md`). The worker compiles it with
`compileStreaming`, instantiates it, makes each inline call once so that V8
has compiled those functions, and posts the compiled `WebAssembly.Module` to
the page in its `ready` message. The page only instantiates it. The page never
compiles the module, and its first inline call does not stall. Posting a
compiled module is proven only in Chromium (S3 follow-up 2): until Firefox and
Safari are, `ready` may come without the module, and the inline host then
compiles the module itself. PDF import
(hayro) is 59 % of the module after brotli, so it is a separate module that
only the worker loads. The WASM crates have no `jsonschema` dependency: in
WASM, `validate` checks the schema with the model's own checks (product owner,
2026-12-21).

## Engine

Each method of `Engine` with the function `mb-studio-wasm` exports for it
(`js_name` in camelCase, as today), and the `mb-studio-render` function that
the export wraps. Story E1-05 adds `mb_studio_render::model::validate`,
with `Container`, `DocumentLimits`, `parse_document_json` and `validate_value`;
the other `mb-studio-render` paths are the modules of plan 3.2, which phase 2
fills with today's v5 code, which story E2-11 moved from `mb-printer-core` to
`mb_studio_render::v5` (named in brackets), and phase 4 extends.

| Method | Host | Rust export | Wraps |
| --- | --- | --- | --- |
| `Engine.buildInfo` | both | `build_info() -> String` | the crate's `BUILD_INFO`, as `mb-printer-wasm` has today; read once when the engine starts |
| `Engine.putResource` | both | `put_resource(sha256: &str, media_type: &str, bytes: &[u8]) -> Result<(), JsValue>` | `model::ResourceStore::put` (new in E2) |
| `Engine.evaluate` | inline | `evaluate(source: &str, context_json: &str) -> Result<String, JsValue>` | `template::evaluate` (`mb_studio_render::v5::template::evaluate_with_context`) |
| `Engine.measureText` | inline | `measure_text(document_json: &str, frame: &str) -> Result<String, JsValue>` | `layout::layout_frame` (new: parley, spike S2) |
| `Engine.validate` | worker | `validate(json: &[u8], container: &str) -> Result<String, JsValue>` | `model::validate(json, container, &DocumentLimits::default())`, `container` being `Container::Flat` or `Container::Package` (E1-05) |
| `Engine.measure` | worker | `measure(document_json: &str, options_json: &str) -> Result<String, JsValue>` | `layout::measure` (`mb_studio_render::v5::render::measure_with_limits`) |
| `Engine.renderPage` | worker | `render_page(document_json: &str, page: &str, options_json: &str) -> Result<JsValue, JsValue>` | `scene` then `backend::raster` (`mb_studio_render::v5::render::render_with_limits`) |
| `Engine.export` | worker | `export_document(document_json: &str, request_json: &str) -> Result<Vec<u8>, JsValue>`, `js_name = exportDocument`; the worker maps `Engine.export` to it (wasm-bindgen renames any JavaScript keyword, `js_name` included, so `export` would become `_export`) | `template::materialize`, `scene`, `impose` for a label sheet, then `backend::pdf`, `svg`, `raster` or `cut` (`export::pdf_pages_physical_with_limits`, `sheet::pdf`, `export::png_with_limits`) |
| `Engine.materialize` | worker | `materialize(document_json: &str, request_json: &str) -> Result<String, JsValue>` | `template::materialize_record` (`mb_studio_render::v5::materialize::materialize_record`) |
| `Engine.planZoneBatch` | worker | `plan_zone_batch(document_json: &str, request_json: &str) -> Result<String, JsValue>` | `template::plan_zone_batch` (`mb_studio_render::v5::materialize::plan_zone_batch`) |
| `Engine.materializeZoneBatch` | worker | `materialize_zone_batch(document_json: &str, request_json: &str) -> Result<String, JsValue>` | `template::materialize_zone_batch` (`mb_studio_render::v5::materialize::materialize_zone_batch`) |
| `Engine.planSheet` | worker | `plan_sheet(request_json: &str) -> Result<String, JsValue>` | `impose::plan` (`mb_studio_render::v5::sheet::plan`) |
| `Engine.importPdf` | worker, PDF module | `import_pdf(bytes: &[u8], options_json: &str) -> Result<JsValue, JsValue>` | `import::pdf::import` (`mb_studio_render::v5::pdf_import::normalize_with_limits`) |
| `Engine.importLaPoste` | worker, PDF module | `import_laposte(bytes: &[u8], options_json: &str) -> Result<JsValue, JsValue>` | `import::laposte::extract` after `import::pdf` (`mb_studio_render::v5::laposte::extract`) |

A `Result<String, JsValue>` returns JSON text that holds no bulk bytes. A
result with bytes is a `Vec<u8>` (a fresh `Uint8Array` in JavaScript), or a
`JsValue` object whose metadata is plain values and whose bytes are
`Uint8Array`s: `renderPage` returns the pixels with the width, height and dpi
set on the object by the bindings, and the imports return each resource's
bytes beside its JSON metadata. The worker wraps each export in the method's
promise and posts the result.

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
editor's `ProtocolPlan` already holds; today `renderProtocolPlanWithOptions`
writes them as JSON arrays of numbers.

The first form of `plan` and `parseStatus`, and `renderMonoPage` on the
Studio side, let the editor print in two steps while one package holds both
halves (story E2-09):

- `renderMonoPage(documentJson)` renders a v5 document to the page its
  thermal print plans from: `{ kind: "mono", width, height, dpi, pixels,
  media: { widthUm, heightUm, continuous } }` (`MonoPage` and `PageMedia` in
  the package's types), the render dithered with the document's own setting
  and packed most significant bit first. It wraps
  `mb_printer_wasm::render_mono_page`. E3 replaces it with
  `Engine.renderPage`.
- `plan(model, pages, optionsJson)` takes those pages, each with its own
  media in micrometres, instead of one `media_json` for the job: the head
  fitting, the batch checks and the continuous length check read each page's
  media, which rows at a dpi cannot give back exactly. `optionsJson` is the
  options JSON of the print exports plus `batch`, read as
  `page::JobOptions::from_json` reads it. It returns today's plan JSON, the
  writes as JSON arrays of numbers, until story E2-37 turns them into
  `Uint8Array`s. It refuses `pages` that is not an array, and a page that
  is not `mono`, whose `pixels` is not a `Uint8Array` packed to its width and
  height, or whose media size is not a positive whole number of micrometres.
  More than 1,000 pages get the job's count error, as the batch call gave
  it, without being read. Each input is held to 16 MiB as before: each
  document in its own `renderMonoPage` call, the options in `plan`. One
  limit is new, which the batch call that renders and plans in one go does
  not have: the packed pixels of all the pages of one `plan` call together
  are at most 50 MB (`PlanLimits::max_total_pixels`, 400 million dots), so
  that the bindings never copy more out of JavaScript. A batch of 255 long
  labels, 62 x 200 mm at 300 dpi, reaches it. It wraps
  `mb_printer_wasm::plan_json`, which calls `page::plan_pages`.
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
gives the plan text, or the error text, of `renderProtocolPlanWithOptions`
or, with `"batch": true`, of `renderProtocolBatchPlanWithOptions`, byte for
byte (`tests/thermal_plan_records.rs` natively and
`wasm-node-equivalence.cjs` in Node).

## Resource store

- `putResource(sha256, mediaType, bytes)` stores the bytes of one resource
  under their SHA-256, written as 64 lower-case hex digits. It hashes the
  bytes and refuses a mismatch with `resource.hash_mismatch`; it refuses more
  than the 50 MiB of a resource (`DocumentLimits::max_resource_bytes`, which
  E1-05 adds) with `resource.too_large`. Storing the same hash again does nothing and succeeds,
  so callers may put a resource whenever they are unsure.
- A method that reads a resource the store does not hold rejects with
  `resource.missing` and the field of the element that names it. The engine
  never fetches resources.
- Each host keeps its own store, in its own instance's memory. The inline host
  keeps only what its calls read, the fonts: the resources whose `mediaType`,
  which `putResource` is given, is `font/*`. The worker
  keeps every resource. `Engine.putResource` copies a font into the inline
  store first, then transfers the buffer to the worker, so the caller's
  `Uint8Array` is detached by the call.
- The stores live as long as the engine. Evicting resources that no open
  document uses, and a cap on the store's total size, are E2's to measure
  against X2 (a 20-page document with 50 MB of images on a mid-range phone).

## Synchronous calls on the inline host

`evaluate` and `measureText` are the only synchronous methods. They run in the
page's instance, return directly and throw an `EngineError`. They exist for
the canvas while the user types: a template preview and the layout of one text
frame, in the 16 ms budget of a keystroke (spike S2). `measureText` is a
layout call with parley, never a raster measure: today's `measureDocument`
rasterises every element and costs 55 ms per call at 4x CPU throttling (S3).
`buildInfo` is a property, read once when the engine starts. Every other
method, `putResource` included, returns a promise, because it runs in the
worker or in both hosts.

## What crosses as bytes

Following section 8.3 of the
[architecture review plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/label-printing-editor-architecture-plan.md#83-binary-boundaries),
bulk data crosses as `Uint8Array`, transferred between the page and the
worker, and never as JSON arrays of numbers. The document structure and the
small requests and results cross as JSON text into WASM, and as plain objects
(structured clone) between the page and the worker.

| Bytes | Direction | Today |
| --- | --- | --- |
| a resource (`putResource`) | page to both hosts | inline base64 in the document JSON |
| the document file (`validate`) | page to worker | a JSON string |
| a rendered page (`renderPage`, `PrinterPage`) | worker to page, page to printer module | PNG bytes, or a JSON array of grey pixels (`normalizePdf`); the packed mono page of `renderMonoPage` and `plan` is already `Uint8Array` |
| an export (`export`) | worker to page | already `Uint8Array` |
| a PDF to import, and the imported resources (`importPdf`, `importLaPoste`) | page to worker, worker to page | in: `Uint8Array`; out: JSON arrays of grey pixels |
| status frames (`parseStatus`) | page to printer module | Brother: `Uint8Array`; Phomemo: a JSON array of arrays (`parsePhomemoStatus`); `parseStatus` already takes `Uint8Array`s |
| plan writes (`plan`) | printer module to page | JSON arrays of numbers |

The sender of a worker message transfers the buffer of every `Uint8Array` it
gives up (`postMessage(message, transfer)`); the type `IsStructuredClone` in
`engine.ts` and its type test check that every message is structured-clone
data. The `EngineCall` options of a method, an `AbortSignal` and a progress
callback, stay on the page: the envelope carries `cancel` and `progress`
messages instead. A call in the worker can only stop between WASM calls, so E2
splits long calls (an export per batch of records, for example) or passes a
cancellation check into Rust, as `executePlan` takes an `AbortSignal` today.

## Errors

Every export returns `Result<_, JsValue>` whose error is the wire error of
section 8.2 of the architecture review plan, built by the bindings as a plain
object:

```json
{ "version": 1, "code": "document.reference", "message": "A reference names nothing of the kind it must name.", "details": { "page": 0, "field": "/pages/0/elements/3/resource" } }
```

`EngineError` and `isEngineError` in `engine.ts` are its TypeScript type and
guard: version 1, no other key, a dotted lower-case code of at most 64
characters, a message of at most 1,024, and details limited to `item`, `page`
and `action` (non-negative integers) and `field` (a JSON pointer of at most
256 characters). `mb_studio_render::model::ModelError`, which E1-05 adds,
has this shape (`code`, a fixed `message`, `details.page` and
`details.field`). Today only
five functions return structured errors (`materializeRecord`, `planZoneBatch`,
`materializeZoneBatch`, `planSheet`, `buildSheetPdf`) and `executePlan` an
`Error` with a `code`; 24 throw the Rust error's text as a string, which can
hold document data. E2 replaces those. Codes the contract itself uses:
`resource.hash_mismatch`, `resource.too_large`, `resource.missing`, and
`engine.cancelled` for a call whose `AbortSignal` fired. The page reports a
value that fails the guard as an unknown error and never shows or logs it as
is.

## Open for E2 and E4

- **Raster hints.** An image's `rasterHint` (`dither`, `threshold`,
  `invert`) overrides the profile's `raster` for that image, but `prepare`
  and `plan` take one setting per call, so the hint cannot reach the
  dithering in `mb-printer-core`. The fuller fix is an optional list of
  regions on grey and RGBA `PrinterPage`s, each with its own setting, which
  the render module fills from the scene.
- **`measureText` per keystroke.** It runs inline and synchronously and, as
  written, sends the whole document as JSON on each call. Measure it on a
  200-page document against the 16 ms keystroke budget, or narrow it to the
  story, the frame and the fonts and styles they use.
- **Printing on the page.** `prepare` and `plan` run on the page with the
  printer module. Measure a 1,000-record batch; if it stalls the page, run the
  printer module in the worker too and keep only `execute` on the page.
- **Error fixtures.** As section 8.2 of the architecture review plan asks,
  contract fixtures cover every error code the exports return.
- **`EvaluationContext`.** `engine.ts` takes it from mb-studio's
  `core/template/evaluate.ts`, the TypeScript evaluator that E3 deletes; the
  type moves before that file goes.

## Today's functions

Each of the 33 functions that `crates/mb-printer-wasm/src/wasm/bindings.rs`
exports today (`executePlan` at line 591), in the order of that file, and the
methods that replace it. A row whose last column starts with **Dropped:** or
**Stays outside:** gives the reason. 32 of the 33 wrap a plain function of
`crates/mb-printer-wasm/src/lib.rs`; `executePlan` calls
`mb_printer_executor` itself. The editor calls 21 of them through
`PrinterSdkWasm` (mb-studio `packages/studio-editor/src/engine/printer-sdk-adapter.ts:43`).
"Equivalence" is the SDK's `wasm-node-equivalence.cjs` and
`browser-equivalence.html`, which CI runs; "wasm-smoke" is mb-studio's
`tests/fixtures/wasm-smoke.cjs`, run by its browser suite.

| Function | Called today by | Becomes |
| --- | --- | --- |
| `validateDocument` | editor | `Engine.validate` |
| `printerCapabilities` | editor | `PrinterClient.definitions` |
| `buildInfo` | editor | `Engine.buildInfo` and `PrinterClient.buildInfo`, one per module |
| `evaluateTemplate` | equivalence | `Engine.evaluate`, with a context of the record only |
| `evaluateTemplateContext` | equivalence | `Engine.evaluate`; the editor evaluates in TypeScript today (`core/template/evaluate.ts`), which E3 deletes |
| `materializeRecord` | editor | `Engine.materialize` |
| `planZoneBatch` | editor | `Engine.planZoneBatch` |
| `materializeZoneBatch` | editor | `Engine.materializeZoneBatch` |
| `extractLaPoste` | nobody | **Dropped:** no repository calls it; `Engine.importLaPoste` reads the PDF itself, as `extractLaPostePdf` does |
| `protocolPlan` | equivalence | `PrinterClient.plan` with one mono page, without today's fixed 62 x 29 mm Brother media |
| `renderPacked` | equivalence, wasm-smoke | `Engine.renderPage`, then `PrinterClient.prepare` for the packed dots |
| `renderPng` | editor | `Engine.renderPage` for previews and `Engine.export` with format `png` |
| `measureDocument` | editor | `Engine.measure`, which fit-content continuous labels use |
| `renderPdf` | equivalence, wasm-smoke | `Engine.export` with format `pdf` and one page |
| `renderBatchPdf` | editor | `Engine.export` with format `pdf` and records |
| `planSheet` | editor | `Engine.planSheet` |
| `buildSheetPdf` | editor | `Engine.export` with format `pdf` and a `label-sheet` profile |
| `normalizePdf` | editor | `Engine.importPdf` |
| `extractLaPostePdf` | editor | `Engine.importLaPoste` |
| `mediaPresets` | editor | `PrinterClient.mediaPresets` |
| `matchMedia` | editor | `PrinterClient.matchMedia` |
| `statusPlan` | editor | `PrinterClient.statusPlan` |
| `parsePhomemoStatus` | editor | `PrinterClient.parseStatus` |
| `parseBrotherStatus` | editor | `PrinterClient.parseStatus` |
| `decodeIpp` | SDK adapters | **Stays outside:** the IPP codec of `@makersbrain/printer-sdk/adapters` (`browser-adapters.ts`), which no Studio code calls; it stays in `mb-printer-wasm` |
| `encodeIpp` | SDK adapters | **Stays outside:** the IPP codec of `@makersbrain/printer-sdk/adapters`, as `decodeIpp` |
| `renderProtocolPlan` | equivalence | `Engine.renderPage`, then `PrinterClient.plan` |
| `renderProtocolPlanWithOptions` | editor | `Engine.renderPage`, then `PrinterClient.plan` |
| `renderProtocolBatchPlanWithOptions` | editor | `Engine.renderPage` for each page, then one `PrinterClient.plan` |
| `renderMonoPage` | equivalence; the editor from E2-10 | `Engine.renderPage`, which E3 makes of it for v6 |
| `plan` | equivalence; the editor from E2-10 | `PrinterClient.plan` |
| `parseStatus` | equivalence; the editor from E2-18 | `PrinterClient.parseStatus` |
| `executePlan` | editor | `PrinterClient.execute` |

### Removed in E2

Functions that `bindings.rs` exported before E2 and no longer does:

- `importV3`, removed by story E2-03 with `mb_printer_core::importer` and the
  v3 fixtures: decision D6 replaces the v3 and v5 imports with the one-time
  converter, the editor no longer calls it, and phase 2 leaves `import_v3`
  out of both repositories (plan 8, phase 2).

## The Studio module's functions

Each of the 17 functions that `crates/mb-studio-wasm/src/wasm/bindings.rs`
exports (story E2-12), in the order of that file, and the `Engine` methods
that replace it. They are the Studio functions of the table above, under the
same names, with the same results and error texts, in the package
`@makersbrain/studio-sdk`, whose `buildInfo` names `mb-studio-wasm` and has no
`protocolSourceCommit`. `renderMonoPage` returns the `MonoPage` that the
printer module's `plan` takes. `extractLaPoste` is not carried over: nobody
calls it. Until story E2-22 the printer module keeps these functions too,
behind its default feature `studio`; built without it, the printer module
exports the 11 printer functions of the table above and `parseBrotherStatus`
and `parsePhomemoStatus`, which the editor ships from story E2-18 on.

| Function | Becomes |
| --- | --- |
| `validateDocument` | `Engine.validate` |
| `buildInfo` | `Engine.buildInfo` |
| `evaluateTemplate` | `Engine.evaluate`, with a context of the record only |
| `evaluateTemplateContext` | `Engine.evaluate` |
| `materializeRecord` | `Engine.materialize` |
| `planZoneBatch` | `Engine.planZoneBatch` |
| `materializeZoneBatch` | `Engine.materializeZoneBatch` |
| `renderPacked` | `Engine.renderPage` |
| `renderPng` | `Engine.renderPage` for previews and `Engine.export` with format `png` |
| `measureDocument` | `Engine.measure` |
| `renderPdf` | `Engine.export` with format `pdf` and one page |
| `renderBatchPdf` | `Engine.export` with format `pdf` and records |
| `planSheet` | `Engine.planSheet` |
| `buildSheetPdf` | `Engine.export` with format `pdf` and a `label-sheet` profile |
| `normalizePdf` | `Engine.importPdf` |
| `extractLaPostePdf` | `Engine.importLaPoste` |
| `renderMonoPage` | `Engine.renderPage`, which E3 makes of it for v6 |
