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
today's 12 WebAssembly functions. Section 3.3 of the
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
| `PrinterClient` | `mb-printer-wasm`, `@makersbrain/printer-sdk` | `plan` and `prepare` on the page or in the engine worker; `execute` and the other methods on the page, where `execute` reaches the transports (Web Bluetooth, WebUSB, Web Serial, the local agent) |

The printer module reads no document: the Studio module renders each page,
and the printer module fits, plans and executes it.

## PrinterClient

Each method of `PrinterClient` with the function `mb-printer-wasm` exports for
it. Nine of the exports exist today: seven under the method's name, and
`definitions` and `execute` under today's `printerCapabilities` and
`executePlan`. `plan` and `parseStatus` exist in a first form since story
E2-09, and `prepare` since story E4-20 (below).

| Method | Rust export | Wraps |
| --- | --- | --- |
| `PrinterClient.buildInfo` | `build_info() -> String` (exists) | `BUILD_INFO` |
| `PrinterClient.definitions` | `printer_capabilities() -> String` (exists, `printerCapabilities`) | `capabilities::bundled` |
| `PrinterClient.mediaPresets` | `media_presets(model: &str)` (exists) | `media::presets_for` |
| `PrinterClient.matchMedia` | `match_media(model: &str, width_mm: f64, height_mm: f64)` (exists) | `media::match_media` |
| `PrinterClient.prepare` | `prepare(pages, raster) -> Result<JsValue, JsValue>` (exists since story E4-20; takes `PrinterPage`s and the raster settings as an object, resolves to `MonoPage`s, throws a `PrinterError`) | `raster::prepare`, through `mb_printer_wasm::raster_settings` and `prepare_pages` (below) |
| `PrinterClient.plan` | `plan(model, pages, options_json) -> Result<JsValue, JsValue>` (exists for mono pages; resolves to a `ProtocolPlan`, throws a `PrinterError`) | `language::PageLanguage::plan` of the model's page language, of mono pages only: a grey or colour page goes through `prepare` first (`protocol::plan_with`, within `limits::PlanLimits`). `options_json` carries the operator's extra feed of a continuous job (`extraFeedBeforeUm`, `extraFeedAfterUm`, as `page::ContinuousJobOptions` requires today), which the model's `continuousMedia` bounds (`minimum_extra_feed_mm`, `maximum_extra_feed_mm`) |
| `PrinterClient.statusPlan` | `status_plan(model) -> Result<JsValue, JsValue>` (exists; resolves to a `StatusPlan`, throws a `PrinterError`) | `PageLanguage::status_plan` (`protocol::status_plan`) |
| `PrinterClient.parseStatus` | `parse_status(model, frames) -> Result<String, JsValue>` (exists; status JSON, throws a `PrinterError`) | `PageLanguage::parse_status` (`protocol::brother_parse_status`, `protocol::phomemo_parse_status`), then `media::match_media` to name the media |
| `PrinterClient.execute` | `execute_plan(plan, transport, timing, signal, on_progress)` (exists, `executePlan`; takes plan JSON or a `ProtocolPlan`, which it reads without JSON (story E2-45b), rejects with a `PrinterError`) | `mb_printer_executor::execute_with_options` |

A page in `pages` is an object with `kind`, `width`, `height`, `dpi`, its
`media` and a `Uint8Array` of pixels (or of PDF bytes), as `PrinterPage` in
`engine.ts` describes, and a grey or colour page of `prepare` its `regions`;
the bindings read each `Uint8Array` without going through JSON.
`plan` returns the plan with each write's bytes as a `Uint8Array`, which the
editor's `ProtocolPlan` already holds (story E2-37, below).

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
  read as `page::JobOptions::from_json` reads it. It returns their plan, the
  writes as `Uint8Array`s since story E2-37 (below). It refuses `pages` that
  is not an array, and a page
  that is not `mono`, whose `pixels` is not a `Uint8Array` packed to its
  width and height, or whose media size is not a positive whole number of
  micrometres. More than 1,000 pages get the job's count error, as the batch
  call gave it, without being read. The options are held to 16 MiB. The
  packed pixels of all the pages of one `plan` call together are at most
  50 MB (`PlanLimits::max_total_pixels`, 400 million dots), so that the
  bindings never copy more out of JavaScript. A batch of 255 long labels,
  62 x 200 mm at 300 dpi, reaches it. It wraps `mb_printer_wasm::plan_bytes`,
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
Chromium), and mb-studio-sdk keeps the document records. Since story E2-37
the plan is checked as the plan JSON it writes, each write as a JSON array
of numbers, and an error as the wire error that
`fixtures/printer-errors.json` gives for the recorded text (below), so the
records are unchanged.

### Preparing pages

`prepare(pages, raster)` (story E4-20) turns the pages the Studio module
renders into the packed mono pages `plan` takes, one for each page, in order,
each a `MonoPage` of the page's `dpi` and `media`: an object of `kind`
(`"mono"`), `width`, `height`, `dpi`, `pixels` (a `Uint8Array`, packed eight
dots to a byte, most significant bit first) and `media`, in that order. The
package types the pages as `PrinterPage`, one of:

- `GreyPage`, `{ kind: "grey", width, height, dpi, pixels, media, regions? }`:
  one byte a dot, 0 black to 255 white, rows top to bottom;
- `RgbaPage`, `{ kind: "rgba", ... }` the same with four bytes a dot,
  straight-alpha sRGB as `ImageData` holds them. A dot prints as its grey
  over white paper: `(2126 R + 7152 G + 722 B) / 10000`, truncated, which is
  v5's `rec709_luma` (`raster::grey_of`), then
  `(grey * A + 255 * (255 - A) + 127) / 255` for its alpha, which is v5's
  `flatten_on_white` (`raster::grey_over_white`). The shared vector
  `fixtures/grey-vector.json` holds 1,000 colours with their grey, for this
  SDK and mb-studio-sdk;
- `MonoPage`, which comes back as it is.

`raster` is an output profile's `raster` in the Studio v6 schema, typed as
`RasterSettings`: `dither`, one of `"auto"`, `"threshold"`, `"bayer"`,
`"floyd-steinberg"` and `"atkinson"` (`Dither`), and `threshold`, a whole
number from 0 to 255, which `"threshold"` alone reads (a dot wherever the
grey is below it). Left out, they are the schema's defaults, `"auto"` and
128. The algorithms are v5's: `"auto"` and `"bayer"` the 4 x 4 ordered
matrix, `"threshold"` v5's threshold, `"floyd-steinberg"` and `"atkinson"`
its error diffusion. A grey page prepared with the setting v5 maps from a
document (`threshold` 128 when the document names none) is the page v5
prints for it.

`regions`, on a grey or colour page, lists `RasterRegion`s, `{ x, y, width,
height, dither?, threshold? }`, rectangles in whole dots from the page's
top-left corner that dither with their own settings: an image whose
`rasterHint` differs from the output's `raster`, which the render module
fills from the scene (story E4-17). A setting a region leaves out is the
call's; a setting is never `null`, as in the schema's `rasterHint`. The page
is dithered with `raster` first, as a whole: its error diffusion runs across
the regions' rectangles as if they were not there. Then each region is
dithered in order inside its rectangle, clipped to the page, so a later
region wins where two overlap, and no region changes a dot outside its
rectangle. Ordered dithering keeps the page's matrix phase in a region, so a
region of the page's own setting changes nothing; error diffusion starts at
the region's corner and drops the error that would leave it. The hint's
`invert` is not a setting here: the render applies it to the image's grey. A
mono page's `regions` are not read.

A call has caps, which `mb_printer_wasm::check_prepare` checks before any
page is dithered, and the bindings before they copy what passes one out of
JavaScript:

- at most 1,000 pages (`PlanLimits::max_batch_pages`), refused before any
  is read;
- at most 128 MiB of pixel bytes together
  (`mb_printer_wasm::PREPARE_INPUT_BYTES`), counted before each page is
  copied: about 134 million grey dots or 33 million colour dots, against the
  400 million packed dots of one `plan` call, so a long batch is prepared a
  page or a few at a time and planned in one call;
- at most 100 million pixels a page (`PlanLimits::max_page_pixels`);
- at most 10,000 regions together (`mb_printer_wasm::PREPARE_MAX_REGIONS`),
  each array's length counted before its regions are read. One cap for the
  call bounds each page too, and refuses a request with one code however
  its regions are spread;
- regions that dither at most as many dots as the call's grey and colour
  pages hold together, plus those of the largest: twice the page for a call
  of one page, as E4-21 makes them, and a page more for a longer call. A
  region's dots are the part of its rectangle on its page
  (`RasterRegion::dots_on`). Two images of their own setting that each fill
  the page are taken; a third is not. Without this cap, regions could
  dither each page thousands of times over.

A cap of the call is `prepare.pages_too_large`; a cap of the regions has
`details.page`, the page at which the call passes it, and `details.field`
`/regions`. The bindings check `pages` is an array, then `raster`, then the
page count. Each page is read as `plan` reads its pages, with its own code: a
page that is not an object of a known `kind`, whose `pixels` is not a
`Uint8Array` of its width and height, over the page pixels, whose `dpi` or
media is not in range, or whose `regions` is not an array of regions of the
schema's members is `prepare.invalid_page`, with `details.page`,
`details.field` and, for a region, its index in `details.item`; a `regions`
getter or proxy trap that throws is one. `raster` that is not an object, or
not of the schema (another member, another algorithm, a threshold out of
range), is `request.invalid_argument`. The raster settings and each region
are read member by member with `Reflect`, never through `JSON.stringify`, so
nothing larger than their members need is copied into WebAssembly: a member
name over 32 characters, or a string over 64 (the longest the schema allows
is `"floyd-steinberg"`), is refused without being copied, a member left
`undefined` is left out, and a getter or proxy trap that throws is refused.
In Rust, `mb_printer_wasm::raster_settings` and `raster_region` read the
settings and a region from JSON, `prepare_pages` checks the caps and wraps
`raster::prepare`, and `raster::prepare_page` prepares one page.

For every plan record of story E2-02 (397 records), the grey page v5 renders
for the document, prepared with the document's setting, is the page the
record holds, byte for byte. Story E4-20 checked it with a copy of
mb-studio-sdk's `crates/mb-studio-render/tests/thermal_plan.rs` whose pages
were made by `render_gray_with_limits` and `raster::prepare` instead of v5's
dithering, against `fixtures/thermal-plan/records.json` there; mb-studio-sdk
keeps v5's dithering until its v5 code goes. The list `prepared` of
`fixtures/protocol/page-plans.json` keeps the grey page of
`v5/product-label`, which prepares to that document's page in the cases and
plans to its plan, a colour page, and a grey page with two regions, each with
the packed page `prepare` returns
(`crates/mb-printer-wasm/tests/thermal_plan_records.rs` natively,
`wasm-node-equivalence.cjs` in Node and `browser-equivalence.html` in
Chromium). `crates/mb-printer-wasm/tests/prepare_limits.rs` holds each cap
on both sides.

### Plans as bytes

Since story E2-37, `plan` and `statusPlan` return the plan as an object, not
as JSON text: the keys of the plan JSON in its order (`protocol`,
`source_commit` and `actions` for `plan`; `actions` and `protocol` for
`statusPlan`), each action as the plan JSON names it, and the `bytes` of each
`command-write` and `raster-write` a `Uint8Array` instead of an array of
numbers. The package types them as `ProtocolPlan` and `StatusPlan`, with
`ProtocolPlanAction`. Written with each `Uint8Array` as an array of numbers,

```js
JSON.stringify(plan, (_key, value) => value instanceof Uint8Array ? Array.from(value) : value)
```

gives the plan JSON they returned before, byte for byte, which is also what
`executePlan` takes. In Rust, `mb_printer_wasm::plan_bytes` and
`status_plan_bytes` return a `PlanBytes`: the plan JSON with each write's
`bytes` empty and the writes in the order of the actions, which the bindings
turn into the object; `PlanBytes::to_json` puts the writes back, and
`plan_json` and `status_plan_json` still give the text. The plan keeps the
output cap of the JSON it had: a plan whose JSON would be over 128 MiB is
refused with `plan.too_large`, as before. `protocolPlan`, which only the
equivalence tests call, still returns JSON text.

`executePlan` takes either form: plan JSON, or the object itself, which the
bindings read straight into the module's plan without JSON text (story
E2-45b). Each action is read member by member with `Reflect` and checked by
the same serde rules as an action of plan JSON (`mb_printer_core::protocol::Action`:
its tag, its members and no other, their types). A string, boolean, number
below 2^53 or `null` is read without text; a number from 2^53 on, and any
other value, as serde reads the text `JSON.stringify` writes for it, so a
member reads as it does in plan JSON (a lone surrogate is refused, as serde
refuses it). The `Uint8Array` of each write's `bytes` is copied once into
WebAssembly, from a plain view over its buffer that the intrinsic
`%TypedArray%.prototype` getters give, so no code of the value's runs while
a plan is read. A write's bytes may also be an array of numbers, as
`JSON.parse` of plan JSON gives them, which serde reads from its JSON text.
So
`executePlan(plan(...), transport)` executes the same bytes as `executePlan`
of its JSON, without writing out and parsing the JSON (6 MB for a batch of
255 labels): the first task of `executePlan` on such a batch, from the call
to the first transport write, went from 273 ms to 35 ms at 4x CPU
throttling (the E2-42 harness, median of 7 runs). A `statusPlan` object has no
`source_commit`, which a plan to execute names; the bindings give an object
without one the module's (`mb_printer_core::protocol::SOURCE_COMMIT`), so it
executes too. Any other value, or an object the bindings cannot read (a
member whose getter or proxy trap throws, a write's bytes behind a proxy, in
another typed array, or in a buffer that was transferred or shrank under its
view, an unknown member), is refused with `execute.invalid_plan`. Before
story E2-45b, bytes behind a proxy that answered every trap were copied
through the proxy and executed; they are now refused. The `accepted` list of
`fixtures/printer-errors.json` checks this in Node and Chromium, and
`wasm-node-equivalence.cjs` executes every plan of
`fixtures/protocol/page-plans.json` and the reference plan of each model in
both forms and compares the writes.

## What crosses as bytes

Following section 8.3 of the
[architecture review plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/label-printing-editor-architecture-plan.md#83-binary-boundaries),
bulk data crosses as `Uint8Array` and never as JSON arrays of numbers. The
small requests and results cross as JSON text.

| Bytes | Direction | Today |
| --- | --- | --- |
| a rendered page (`PrinterPage`) | page to printer module | the packed mono page of `plan` is already `Uint8Array` |
| status frames (`parseStatus`) | page to printer module | `Uint8Array`s since story E2-09 |
| plan writes (`plan`, `statusPlan`) | printer module to page | `Uint8Array`s since story E2-37 |

`execute` stays on the page with its transport; it takes an `AbortSignal` and
a progress callback, as `executePlan` does today.

## Errors

Since story E2-37 every fault the printer module detects makes the export
reject (or, synchronously, throw) with the wire error of section 8.2 of the
architecture review plan,
built by the bindings as a plain object: `version` 1, a dotted lower-case
`code`, the code's fixed English `message`, and `details` when they help,
which hold only indices (`item`, a status frame; `page`, a page of `plan`)
and a JSON pointer within the page (`field`, such as `/media/widthUm`):

```json
{ "version": 1, "code": "page.invalid", "message": "A page is not a packed one-bit page of its size, resolution and media.", "details": { "page": 0, "field": "/pixels" } }
```

No error holds a value from the request: not the model name, an options
field, an IPP field or a printer frame. `EngineError` and `isEngineError` in
`engine.ts` are its TypeScript type and guard; the package types it as
`PrinterError`. Before story E2-37 the exports threw the Rust error's text as
a string, which could quote the request (`unknown model: <id>`, the options
parser's text), and `executePlan` rejected with an `Error` with a `code`
(`invalid-plan-json`, `invalid-options`, `invalid-transport`). What
`executePlan` resolves to is unchanged: a result with a `status`, and for a
failed or cancelled run an `errorCode` and `error`.

The faults the module detects are the request faults of the table below: an
argument of another type than the export's (every string, number and
`Uint8Array` argument is taken as a `JsValue` and checked, because
wasm-bindgen does not check them in a release build), a value out of range,
JSON that does not parse, and what the printer cannot do. A byte argument (IPP
data, a page's `pixels`, a status frame) must be a `Uint8Array` of the
module's own realm: a Node `Buffer` is one, but a `Uint8Array` from another
realm, such as an iframe, fails the `instanceof` check. A number or string
argument is not coerced from another type: `"62"` for a number, or `62` for a
model, is refused with `request.invalid_argument`. For `executePlan`
they are a plan that is neither plan JSON nor a plan object, a timing
override that is not valid, and a transport that is not an object, whose
`payloadLimit` or `commandPayloadLimit` getter throws, or whose limits are
not positive whole numbers. Not detected: a transport method that is missing
or not a function, which fails the run (an `ExecutionResult` with an
`errorCode`), not the call; and a module that traps (it stops for good, as
any WebAssembly module does).

`fixtures/printer-errors.json` holds every code with its message, and cases
that each give an export a request that fails with one of them, with the
wire error and the text the export threw before. In Rust the error is
`mb_printer_wasm::PrinterError`: its `code()`, `message()`, `details()`, its
`wire_json()`, and `text()`, the text of before, which the plan and status
records hold and which never crosses into JavaScript. The codes:

| Code | When |
| --- | --- |
| `request.too_large` | a JSON argument, or the status frames together, over the 16 MiB encoded input limit |
| `request.invalid_json` | a JSON argument that does not parse, or not as the export reads it (an unknown options field) |
| `request.invalid_argument` | an argument of another type than the export's (a model or options that are not a string, IPP data that is not a `Uint8Array`, a size or limit that is not a whole number in range), pages or frames that are not an array, a frame that is not a `Uint8Array` (`details.item`), IPP limits below the header, raster settings of `prepare` that are not an object of the schema |
| `printer.unknown_model` | a model id the catalogue does not hold |
| `printer.status_unsupported` | the status plan or status of a printer without one (TSPL) |
| `page.invalid` | a page of `plan` that is not a packed mono page of its size, dpi and media (`details.page`, `details.field`), or a raster of `protocolPlan` that does not match its size |
| `prepare.invalid_page` | a page of `prepare` that is not a colour, grey or packed mono page of its size, dpi and media, or whose regions are not regions of the schema (`details.page`, `details.field`, `details.item` for a region) |
| `prepare.pages_too_large` | more than 1,000 pages in one `prepare` call, pixels over 128 MiB together, more than 10,000 regions together, or regions over the dots of the pages plus the largest page (`details.page` and `details.field` for the regions) |
| `plan.page_too_large` | a page too large for the printer's head or the page pixels |
| `plan.pages_too_large` | the pages of one `plan` call over 400 million dots together |
| `plan.media_dependent_head` | a printer whose head width depends on the media loaded |
| `plan.single_page_count` | a job that is not a batch, of no page or more than one |
| `plan.batch_page_count` | a batch of no page or more than 1,000 |
| `plan.batch_unsupported` | a batch for a printer without native batches |
| `plan.batch_mixed` | a batch of pages that differ in roll width, dpi or media mode |
| `plan.batch_label_count` | a batch of more than 255 labels, copies included |
| `plan.continuous_unsupported` | a continuous page for a printer without qualified continuous media |
| `plan.continuous_length` | a continuous page shorter or longer than the printer feeds |
| `plan.continuous_options` | continuous options for a page that is not on a continuous roll |
| `plan.extra_feed_range` | an extra feed outside the printer's range |
| `plan.copy_count_range` | more than 255 copies to cut after the job |
| `plan.out_of_range` | a protocol value, such as the density, or a media size outside the protocol's range |
| `plan.unsupported` | an operation the protocol does not support (LZO), or a cut mode or chained copies the printer cannot do |
| `plan.too_large` | a plan over the processing limits (copies, actions, bytes) or the output cap |
| `status.too_large` | more status frames or bytes than a reply holds |
| `status.invalid_reply` | a Brother reply that is not 32 bytes of the status header |
| `ipp.invalid` | an IPP message that cannot be decoded or encoded |
| `ipp.too_large` | an IPP message over its limits |
| `execute.invalid_plan` | a plan that is neither plan JSON nor a plan object, or that `executePlan` cannot read |
| `execute.invalid_timing` | a timing override that is not valid |
| `execute.invalid_transport` | a transport that is not an object, whose limit getter throws, or whose payload limits are invalid |

`crates/mb-printer-wasm/tests/printer_errors.rs` checks the codes and
messages against `ErrorCode`, runs the cases that reach a Rust function
natively, and checks that every code has a case, that no text stands for two
codes, that every error text of the page-plan and status records is a case's
text, that every request holds the marker string where request data could
reach a message except the cases it names in `UNMARKED`, and that no error
holds that marker. `wasm-node-equivalence.cjs` runs every
case in Node and `browser-equivalence.html` in Chromium, and both read the
recorded error texts of `page-plans.json` and `status-frames.json` as the
wire error the fixture gives for each.

## Open for E2 and E4

- **Raster hints.** Closed by story E4-20: a grey or RGBA `PrinterPage` of
  `prepare` takes `regions`, each with its own `dither` and `threshold`,
  which the render module fills from each image's `rasterHint` (story
  E4-17); the render applies the hint's `invert` to the image itself
  ("Preparing pages", above).
- **Printing on the page.** `prepare` and `plan` run on the page with the
  printer module. Measure a 1,000-record batch; if it stalls the page, run the
  printer module in the worker too and keep only `execute` on the page.

## Today's functions

Each of the 12 functions that `crates/mb-printer-wasm/src/wasm/bindings.rs`
exports today (`executePlan` at `bindings.rs:1143`), in the order of that
file, and the methods that replace it. A row whose last column starts with
**Dropped:** or **Stays outside:** gives the reason. 11 of the 12 wrap a
plain function of `crates/mb-printer-wasm/src/lib.rs`; `executePlan` calls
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
| `prepare` | equivalence; the editor from story E4-21 | `PrinterClient.prepare` |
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
