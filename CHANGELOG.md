<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Changelog

All notable changes follow Keep a Changelog; versions follow Semantic Versioning.

## Unreleased

The first entry comes after the 0.2.0 release, which is tagged on
`bd9ccd0`, and breaks the JavaScript exports and the Rust API of
`mb-printer-wasm`, so the release that ships it is a new minor version
(`VERSIONING.md`).

- Pages prepared for a mono printer in the printer module (story E4-20).
  `mb-printer-core` gains `raster::prepare` and `prepare_page`, which turn
  a `PrinterPage` (an `RgbaRaster`, a `GrayRaster` or a packed one-bit page,
  with its dpi and media) into the packed `page::Page` a plan takes, with
  `RasterSettings` (`DitherAlgorithm` and `threshold`, as the Studio v6
  schema's output `raster` names them) and `RasterRegion`s, rectangles that
  dither with their own settings, in order, without changing a dot outside
  them. Colour prints as its grey over white paper, v5's `rec709_luma`
  (`raster::grey_of`) and `flatten_on_white` (`raster::grey_over_white`);
  the new shared vector `fixtures/grey-vector.json`, mirrored in the crate,
  holds 1,000 colours with their grey for this SDK and mb-studio-sdk.
  `GrayRaster` gains `from_pixels` and `dither_regions`, `RasterRegion`
  gains `dots_on`, and `RasterError` is now `Clone` and `Copy`. A region's
  setting is never `null`. Every dithering mode gives the same dots as
  before. `mb-printer-wasm` and `@makersbrain/printer-sdk` export
  `prepare(pages, raster)`, the 12th function, typed with `PrinterPage`
  (`RgbaPage`, `GreyPage`, `MonoPage`), `RasterSettings`, `RasterRegion` and
  `Dither`, which returns a `MonoPage` for each page; `plan` still takes mono
  pages only. A call takes at most 1,000 pages, 128 MiB of pixels, 100
  million pixels a page and 10,000 regions, whose dots are at most those of
  its grey and colour pages plus the largest page's, checked before any
  page is dithered. The raster settings and regions are read member by
  member, never through `JSON.stringify`. Two codes join the 29:
  `prepare.invalid_page` and `prepare.pages_too_large`, with 25 cases in
  `fixtures/printer-errors.json`. In Rust, `raster_settings`,
  `raster_region`, `check_prepare`, `prepare_pages`, `PREPARE_INPUT_BYTES`
  and `PREPARE_MAX_REGIONS` are new. For every plan record of story E2-02,
  the grey page v5 renders, prepared with the document's setting, is the
  recorded page; `fixtures/protocol/page-plans.json` gains a `prepared`
  list of three pages, checked natively, in Node and in Chromium, and its
  cases are unchanged. In a plain `npm run build`, the module grows from
  483,139 to 503,010 bytes raw and from 132,014 to 139,072 bytes brotli,
  mostly the dithering, which no export reached before (CI built d7d1a3b
  to 483,171 and 131,927 bytes; the commit stamped into the module moves
  its brotli size by up to a few hundred bytes).

- Typed errors and byte results from the printer module (story E2-37).
  Every export of `mb-printer-wasm` and `@makersbrain/printer-sdk` that can
  fail now throws, or for `executePlan` rejects with, the safe wire error of
  section 8.2 of the Studio architecture review plan: a plain object of
  `version` 1, a dotted lower-case `code`, the code's fixed English
  `message`, and `details` of indices and a field pointer. Before, they
  threw the Rust error's text as a string, which could quote the request,
  and `executePlan` rejected with an `Error` with a `code`
  (`invalid-plan-json`, `invalid-options` and `invalid-transport`, now
  `execute.invalid_plan`, `execute.invalid_timing` and
  `execute.invalid_transport`). What `executePlan` resolves to is
  unchanged. Every string, number and `Uint8Array` argument is now checked
  (`request.invalid_argument`), since wasm-bindgen does not check them in a
  release build, and `executePlan` with a transport that is not an object,
  or whose `payloadLimit` getter throws, now rejects with
  `execute.invalid_transport` instead of throwing an uncaught exception and
  never settling. The 29 codes and their messages are in the new
  `fixtures/printer-errors.json`, with a request that triggers each, the
  wire error and the text the export threw before; it runs natively
  (`tests/printer_errors.rs`), in Node and in Chromium, and
  `docs/printer-client-api.md` lists the codes.
  `plan` and `statusPlan` return the plan as an object instead of JSON
  text, each write's `bytes` a `Uint8Array` instead of an array of numbers;
  the package types them as `ProtocolPlan`, `StatusPlan` and
  `ProtocolPlanAction`, and the error as `PrinterError`. Written with each
  `Uint8Array` as an array of numbers, the plan is the JSON they returned
  before, byte for byte, which `executePlan` still takes, as it now takes
  the plan or status plan object itself and executes the same bytes (a
  status plan, which has no `source_commit`, gets the module's); every record of
  `fixtures/protocol/page-plans.json` is unchanged. `protocolPlan` still
  returns JSON text. In Rust, the functions of `mb-printer-wasm` return
  `PrinterError` (with `ErrorCode` and `ErrorDetails`) instead of `String`
  errors; `PrinterError::text` keeps the text of before. `plan_bytes` and
  `status_plan_bytes` return the new `PlanBytes`.

- `executePlan` reads a plan object without JSON (story E2-45b). Given the
  object of `plan` or `statusPlan`, it read it by writing it out as plan
  JSON, each `Uint8Array` as an array of numbers, and parsing that text; it
  now reads each action straight into its plan with `Reflect`, checks it by
  the same serde rules, and copies each write's `Uint8Array` once into
  WebAssembly. On one Brother batch of 255 labels the call's first task, up
  to the first transport write, falls from 273 ms to 35 ms at 4x CPU
  throttling. The bytes executed, the result and the refusals
  (`execute.invalid_plan`) are as before, with one exception: a write's
  bytes behind a proxy, which the module copied through the proxy's traps
  when it answered them all, are now refused, so that no code of the
  value's runs while a plan is read. Bytes in a transferred or shrunk
  buffer, a lone surrogate and actions of a huge sparse array are refused
  as before. Plan JSON is still taken, and a write of a plan object may
  still be an array of numbers. The module grows by about 4.5 to 5 KB
  brotli, from 127,368 bytes to 131,857 and 132,216 bytes in two builds of
  the same code (the commit stamped into the module moves its brotli size).
  `fixtures/printer-errors.json` gains five refused plan objects and one
  accepted, and the Node and Chromium tests execute every plan of
  `fixtures/protocol/page-plans.json` and the reference plan of each model
  in both forms. No export or type changes.

The rest of this section makes the 0.2.0 release (story E2-24 tags it).

- The SDK holds printers only (story E2-22). The Studio code moved to
  [mb-studio-sdk](https://github.com/MakersBrain/mb-studio-sdk), extracted
  with its history from `main` at
  `fb3c2e75cca1dab7671970ac9bef6485986e2df0` (story E2-13), and is deleted
  here. What moved:
  - the crate `mb-studio-render`: the v6 Studio document model and
    validation (`model`), and the v5 document code behind `v5` and
    `import-pdf` (documents, templates, materialization, rendering,
    PNG and PDF export, label sheets, resources, La Poste extraction and
    PDF import), with its tests;
  - the crate `mb-studio-wasm` and its npm package
    `@makersbrain/studio-sdk`;
  - the tools `convert-v5` and `generate-types`;
  - the schemas `schema/studio-v6.schema.json`, `studio-v6.md`,
    `studio-package.md`, `studio-output-profile.md`,
    `mb-label-v4.schema.json`, `mb-label-v5.schema.json` and
    `mb-label-v5.projection.json`, and `scripts/generate_schema_projection.py`;
  - the fixtures `fixtures/v4`, `v5`, `v6`, `package`, `template`, `wasm`
    (the WebAssembly goldens) and `thermal-plan` (the E2-02 document
    records);
  - the `Engine` half of `docs/engine-api.md`. The `PrinterClient` half is
    now `docs/printer-client-api.md`.

  `mb-printer-wasm` and `@makersbrain/printer-sdk` export the 11 printer
  functions only: `printerCapabilities`, `buildInfo`, `protocolPlan`,
  `mediaPresets`, `matchMedia`, `statusPlan`, `decodeIpp`, `encodeIpp`,
  `plan`, `parseStatus` and `executePlan`. Removed: the `studio` feature;
  the 16 Studio exports (`validateDocument`, `evaluateTemplate`,
  `evaluateTemplateContext`, `materializeRecord`, `planZoneBatch`,
  `materializeZoneBatch`, `extractLaPoste`, `renderPacked`, `renderPng`,
  `measureDocument`, `renderPdf`, `renderBatchPdf`, `planSheet`,
  `buildSheetPdf`, `normalizePdf` and `extractLaPostePdf`; all but
  `extractLaPoste` are in `@makersbrain/studio-sdk` under the same names)
  and `renderMonoPage`, also there; `renderProtocolPlan`,
  `renderProtocolPlanWithOptions` and `renderProtocolBatchPlanWithOptions`
  (render with `renderMonoPage`, then `plan`); `parseBrotherStatus` and
  `parsePhomemoStatus` (use `parseStatus`); the Rust functions behind the
  removed exports, `render_head_raster` among them; the package exports
  `./schema`, `./schema.json`, `./schema-v4.json` and `./schema-v5.json`
  and the label schemas in `dist/`. The npm script `test:schema` is now
  `test:hardware`; `build:printers` stays as another name for `build`, and
  `MB_WASM_FEATURES` is gone. `plan` and `parseStatus` give the same plans,
  statuses and error texts as before; `fixtures/protocol/page-plans.json`
  and the other protocol fixtures are unchanged.

  CI drops the Studio steps and the freeze of the Studio tree, and
  `scripts/check_crate_boundary.py` fails if any crate here depends on a
  crate of mb-studio-sdk. The version is 0.2.0 for every crate, the npm
  package and `VERSION`.

  `mb-printer-wasm` no longer depends on the unpublished `mb-studio-render`,
  so the packaging exception of story E2-11 is undone: the crate has no
  `publish = false`, CI and the release workflow package it, and a release
  attaches its archive and publishes it after `mb-printer-native`, as
  before E2-11.

- The Studio functions have a WebAssembly module and npm package of their
  own, beside the printer package (story E2-12): the crate
  `mb-studio-wasm` (`publish = false`) and the package
  `@makersbrain/studio-sdk` (private, not published) export the 17 Studio
  functions under today's names, with today's results and error texts:
  `validateDocument`, `evaluateTemplate`, `evaluateTemplateContext`,
  `materializeRecord`, `planZoneBatch`, `materializeZoneBatch`,
  `renderPacked`, `renderPng`, `measureDocument`, `renderPdf`,
  `renderBatchPdf`, `planSheet`, `buildSheetPdf`, `normalizePdf`,
  `extractLaPostePdf`, `renderMonoPage` and `buildInfo`, whose result names
  `mb-studio-wasm` and has no `protocolSourceCommit` (set
  `MB_STUDIO_SDK_GIT_COMMIT` where git is absent). `extractLaPoste` is not
  carried over. The package exports `.`, `./web`, `./node` and the label
  schemas and types, as the printer package does. `mb-printer-wasm` keeps
  every export until story E2-22, behind a new default feature `studio`
  for its Studio exports, the three render-and-plan calls and its
  dependency on `mb-studio-render`; built without it (`npm run
  build:printers`, or `MB_WASM_FEATURES=printers`) it is the printers-only
  module of 13 exports, which the editor ships from story E2-18 on. The
  default build, its exports, types, files and `PROVENANCE.json` are
  unchanged. `renderMonoPage` in the Studio module then `plan` in either
  printer module gives every recorded plan. The build and test scripts
  take the crate, and CI checks that the `wasm-bindgen-cli` the build
  installs is the locked `wasm-bindgen`. The E2-02 document records are
  checked from `mb-studio-render` (`tests/thermal_plan.rs`), and
  `fixtures/protocol/page-plans.json` from the printer side alone.

- `mb-printer-core` depends only on serde, serde_json, thiserror, sha2,
  uuid and lzokay-native (story E2-43): the rendering, image, font, barcode,
  QR, PDF and tracing crates went with the v5 code to `mb-studio-render`,
  and its description and keywords name printers, pages and protocols. The
  printer tests that E2-11 moved with the v5 tests are back in
  `mb-printer-core` (`tests/core.rs` and `tests/raster.rs`). No API, plan
  or render output changes.

- The v5 document code moved from `mb-printer-core` to `mb-studio-render`
  (story E2-11): `document`, `template`, `materialize`, `render`, `export`,
  `resources`, `sheet`, `laposte`, `schema_types_generated` and
  `pdf_import` are now `mb_studio_render::v5::*`, with `v5::Document` and
  `v5::ValidationError`, behind the new feature `v5`, and `pdf_import`
  behind `import-pdf` (`v5` plus hayro); `default` stays `["model"]`. The
  module has its own copies of `raster` and `limits`: `v5::limits` holds
  `WireLimits` and `ProcessingLimits` with the document fields only, without
  `max_copies`, `max_plan_actions` and `max_plan_bytes`. The tests, the
  v4, v5, template, wasm and materialize fixtures and the `mb-label-*`
  schemas moved with the code. `mb-printer-core` loses those modules,
  `ProcessingLimits`, `ProcessingLimits::plan_limits`,
  `protocol::plan_with_limits` and `protocol::plan_batch_with_limits`
  (use `plan_with` and `plan_batch_with` with `PlanLimits`), and
  `render::render_for_printer` and `render_for_printer_with_limits`, whose
  render, pack and `page::fit_to_head` `mb-printer-wasm` now composes in
  `render_head_raster`. `mb-printer-wasm` takes its document code from
  `mb-studio-render` with both features, so until story E2-22 it has
  `publish = false` and the release workflow neither packages nor
  publishes its crate; the npm package is unchanged. The CLI cannot follow
  this commit before story E2-21. No export, plan, head raster, render or
  error text changes.

- The WebAssembly package renders a document to a page and plans from
  pages, so that the editor can print in two steps while one package holds
  both halves (story E2-09). `renderMonoPage(documentJson)` returns the page
  the thermal print plans from, `{ kind: "mono", width, height, dpi, pixels,
  media: { widthUm, heightUm, continuous } }` (the TypeScript types
  `MonoPage` and `PageMedia`), with the pixels packed most significant bit
  first in a `Uint8Array`. `plan(model, pages, optionsJson)` plans those
  pages, each with its own media, with the print exports' options plus
  `batch`, and returns today's plan JSON. For every recorded plan,
  `renderMonoPage` then `plan` gives the plan text or the error text of
  `renderProtocolPlanWithOptions`, or with `"batch": true` of
  `renderProtocolBatchPlanWithOptions`, byte for byte. `plan` refuses
  `pages` that is not an array, a page that is not mono, not packed to its
  width and height, with a media size that is not a positive whole number of
  micrometres, or over the printer-side pixel limits, and it gives more than
  1,000 pages the job's count error without reading them. One limit is new:
  the packed pixels of all the pages of one `plan` call together are at most
  50 MB (`PlanLimits::max_total_pixels`), which the batch call that renders
  and plans in one go does not have; a batch of 255 labels of 62 x 200 mm at
  300 dpi reaches it. Each input stays within 16 MiB: each document in its
  own `renderMonoPage` call, the options in `plan`. Neither export lets a
  JavaScript exception from a getter, a proxy or a subclass cross
  WebAssembly. `parseStatus(model, frames)`
  takes the frames as `Uint8Array`s and returns the model's protocol, the
  Brother or Phomemo status and, for a Brother printer, the matched media
  preset, as the editor composes it today from `parseBrotherStatus`,
  `parsePhomemoStatus` and `matchMedia`; it refuses the TSPL printers, which
  have no status request, frames that are not an array, and more than
  100,000 frames before reading any (new for a Brother printer, whose
  status reads only the last frame). The Rust functions behind them are
  `render_mono_page`, `plan_json` and `parse_status_json`. Nothing that
  exists changes.

- `mb-printer-core` plans a job from pages (story E2-08).
  `page::plan_pages` takes the printer, mono pages that each carry their
  dpi and media, `page::JobOptions` and `PlanLimits`, fits each page to the
  head with its own media and plans as the print exports did from a
  document: one page with the TSPL label size and the Brother 62 x 29 mm
  inference, or with `batch` the Brother native batch. `JobOptions` reads
  the exports' options JSON plus `batch`. `PlanLimits` gains
  `max_batch_pages` (1,000), `PageError` the errors of the plan, with
  today's texts, and `protocol::PlanError` derives `Clone` and `Eq`.
  `renderProtocolPlanWithOptions` and `renderProtocolBatchPlanWithOptions`
  now render, pack and call `plan_pages`; every recorded plan and error
  text is unchanged. Both exports now accept a `batch` key and ignore its
  value: the export called decides. When an input has two faults, an error
  of the options JSON, and in a batch a render error, now comes before the
  checks of the pages; a batch to a printer that is not a Brother is still
  refused first, before any render. The batch call reads the options as
  the single call does: a `copies` that is not a whole number up to 65,535,
  or `null` options, are refused instead of read as one copy or as the
  defaults, and a boolean `continuous` is the protocol option. Options that
  are not an object no longer panic the batch call: `[]` plans with the
  defaults, as the single call already did, and the others are refused.

- The head fitting lives in the new module `mb_printer_core::page` (story
  E2-07). `page::fit_to_head` takes a mono page, the printer, a `MediaSpec`
  (the media's width and height in micrometres and whether it is
  continuous) and `PlanLimits`, and fails with a `PageError`; the module reads
  no document code. It also holds `Page`, a packed mono page with its dpi
  and media, and `PackedMonoRaster::unpack` gives the rows back one byte a
  pixel. `render::render_for_printer` and `render_for_printer_with_limits`
  keep their signatures and errors, now as a render followed by
  `fit_to_head`, until the document code leaves `mb-printer-core`. No plan,
  head raster or error text changes.

- The npm package's WebAssembly module is built small, as spike S3
  measured (story E2-05): `scripts/build_wasm_packages.sh` compiles the
  cdylib alone with the new `wasm-release` profile (LTO, one codegen unit,
  `opt-level = "s"`) and runs `wasm-opt -Oz` from binaryen 129, which it
  installs into `.tools/binaryen` from the release archive after a SHA-256
  check, and prints the module's raw and brotli sizes. The module goes from
  9,509,562 to 5,972,641 bytes (about 2.30 to 1.99 MB brotli) and no longer
  carries a name section; the API and every output are unchanged.
  Native release builds keep the `release` profile. `npm run test:wasm-node`
  now tests the module in `pkg/` and so needs `npm run build` first, as
  `npm run test:wasm-browser` does.
- The release workflow, which has not run yet, is fixed before its first tag
  (story E2-04). It publishes `mb-printer-executor` after core and before
  native and WASM, which require it, and `scripts/check_release_order.py`
  checks that order against `cargo metadata` in CI. `mb-printer-agent` and
  `mb-printer-agent-proto` have `publish = false` and are no longer
  packaged. The SBOM comes from Syft v1.42.3, installed with the allowed
  `anchore/sbom-action/download-syft`. The registry steps run only when the
  repository variable `PUBLISH_TO_REGISTRIES` is `true`, so a tag makes the
  GitHub release only. Nothing in the published crates or the npm package changes.
- The printer side has its own limits (story E2-06). `limits::PlanLimits`
  holds the copies, actions and owned bytes of a plan, the page and total
  pixels of the head fitting and the frames and bytes of a status reply,
  with the values `ProcessingLimits` has today. `protocol::plan_with` and
  `protocol::plan_batch_with` take it. `plan_with_limits` and
  `plan_batch_with_limits` keep their `&ProcessingLimits` signature, now
  through the new `ProcessingLimits::plan_limits`, until the document code
  leaves `mb-printer-core`, which deletes the three. The WebAssembly exports
  apply the same limits as before, and no plan, status or label changes.

- Add qualified, allowlisted SNMP writes for system contact and location with
  a pre-write read, a single no-retry `SET`, and read-back verification.

- The Studio v6 schema takes the follow-ups S9 to S13 of the E1 stories'
  Appendix C.3 and C.4. `printer.density` of an output profile is now 1 to
  8, the range `protocol::plan` accepts, instead of 1 to 15, whose 9 to 15
  passed the schema and failed the job. A data field's `key`, a derived
  column's `name` and `quantityField` may now have 1,024 characters instead
  of 128, as the editor's table headers do, and the v5 converter
  (unpublished) refuses only keys and names longer than that; v5 has no
  density, so the converter writes none. The descriptions of
  `colour.spots` (`process` prints ink spots with their fallback colour and
  leaves out the special roles), `outputs` (a new label sheet gets a
  `label-sheet` profile) and `colour.icc` (no longer "CMYK only") change,
  as do `schema/studio-v6.md`, `schema/studio-output-profile.md` and the
  generated Rust types of `mb-studio-render`. No fixture changes. Nothing in
  the label formats or the npm package changes.

- The v5 to v6 converter in `tools/convert-v5` (unpublished) is finished
  (story E1-18). It checks every document it makes with
  `mb_studio_render::model::validate` and refuses the file with the new
  `Refusal::InvalidV6` when the document fails, naming each error's code, v6
  field and v5 element, never a value: in practice a template expression
  that v6 rule 8 refuses (an unclosed `{{` or an unknown transform in a text,
  a barcode or QR code's data or a derived column), which v5 printed as typed
  only when the design had no records and no v6 text prints as v5 did both
  with and without records, or a document larger than the 16 MiB a flat file
  may be, which is then also checked as a package's `document.json` so its
  other errors are named too. `UNMAPPED` and the command's warning are
  removed. The converted
  document and report of every corpus file are committed in
  `tools/convert-v5/fixtures/expected/` and checked byte for byte by
  `tests/golden.rs` (`UPDATE_CONVERTED=1` rewrites them), with a check that
  no output holds a placeholder. The four known v5 labels, converted, with
  their reports and thermal records, are new fixtures in
  `fixtures/v6/converted/`, which stay after the converter is deleted and
  which mb-studio-render's `tests/converted.rs` checks against the schema and
  `validate`. Nothing in the label formats, the published crates or the npm
  package changes.

- The v5 to v6 converter in `tools/convert-v5` (unpublished) writes the
  paints, resources and extensions (story E1-15, rows M11, M12, M16 to M18,
  M20 and O7), as v5 printed them: fills, strokes, gradients, patterns and a
  3D box's face fills keep their alpha where the editor printed the shape as
  a drawing, read as resvg read them, and are opaque where the SDK printed it
  natively; a native rectangle's stroke has a mitre join, the SDK's square
  corners, and a 3D box with face fills a solid stroke; barcode and QR
  colours; an image's crop in permille of the source, its inversion, and its
  dither where the label printed with it; resources keyed by the SHA-256 of
  their bytes, a font of the editor state by the state's bytes, with the
  editor's names and portable origins and standard base64; other programs'
  extensions. It reports `colour.unparsed`, `image.crop_output_changes`,
  `image.dither_unused`, `resource.merged`, `resource.origin_dropped`,
  `extension.dropped`, and the new `paint.unused_dropped` and
  `resource.name_cut`, proposed for rows M11 and M17, and refuses a gradient
  of more than 32 stops. With E1-16 and E1-17, every area is mapped:
  `UNMAPPED` is empty, the command no longer warns, the marker swatch
  `convert-v5.unmapped-paint` is gone, and every converted document of the
  tests passes the whole `model::validate` with no placeholder. The
  converter depends on base64 0.22 and svgtypes 0.15, both already in the
  lock file for the SDK; the licence inventory does not change. Nothing in
  the label formats, the published crates or the npm package changes.

- The v5 to v6 converter in `tools/convert-v5` (unpublished) writes text
  (story E1-16, rows T1 to T9): each text frame shows a story of its own with
  the editor's normalised runs, and the document has a font for each face the
  text prints in, as the editor's print path sends it to the SDK, which a
  test checks for every text element of the corpus. Text without a font
  resource gets the font `bitmap-8x8` (`builtin: bitmap-8x8`), reported with
  `font.bitmap` when the editor showed it in another family than
  `sans-serif`; an embedded face is a font naming its resource by the
  SHA-256 the v5 file gives it (for a face only the editor state holds, the
  SHA-256 of the state's bytes), with the editor state's family, weight and
  style, or those of the font's `name`, `OS/2` and `head` tables. No font
  file is added: the four known files print in the bitmap face alone. Text
  colours are opaque, as the editor's print path sends them. Converted text
  always gets the line height the editor shows and sends to direct and v5
  local printing: the file's `lineHeightPermille`, else the editor state's
  `lineHeight`, else 1.2, in permille; one outside 100 to 10000 is refused.
  Cloud prints and local agents without document-v5 printed all text in the
  v4 stacked layout, because the downgrade drops the field from every
  element; the five test-fixture frames without it in the file
  (`product-label`, `sdk-v5-text`) now print as direct printing printed
  them. A text path on a path becomes the frame's `path`, in
  permille, and any other is dropped with `text_path.dropped`; outlined text
  names its font. Converted documents now fail validation only for the
  missing output profile, the resources E1-15 writes and the line stroke
  marker. The converter depends on `wuff` at the version mb-printer-core
  already uses, to read the names of WOFF and WOFF2 faces; the licence
  inventory does not change, and nothing in the label formats, the published
  crates or the npm package changes.

- The v5 to v6 converter in `tools/convert-v5` (unpublished) gives every
  converted document its output profile and its data (story E1-17, rows O1 to
  O6 and D1 to D4): one profile `thermal`, `kind: thermal`, mono, with the
  file's DPI, its printable bounds when they differ from the page, the
  continuous settings the editor prints with when the media are continuous,
  registration marks as `generic`, no printer model or density, and as
  `raster` the dither the editor prints with (`auto` and 128 for a file with
  none). It is named `Thermal <width> × <height> mm, <dpi> dpi`, sizes written
  as JavaScript writes the millimetres. `data` holds the editor's fields with
  their labels, derived columns, quantity field, records and the record the
  editor prints as `previewRecord`, the derived columns v5 flattened into the
  fields and records taken out again. A field label longer than 256
  characters is cut with the new notice `data.label_cut`, and a derived
  column's own label, which v6 cannot hold, is dropped with the new notice
  `data.label_dropped` (row D1). A DPI, continuous setting or other template
  value v6 cannot hold refuses the file with `Refusal::NotRepresentable`. Converted documents now pass the schema and fail
  `model::validate` only for the story, resource and line swatch references
  of E1-15 and E1-16. No dependency, feature or lock entry changes, and
  nothing in the label formats, the published crates or the npm package
  changes.

- The v5 to v6 converter in `tools/convert-v5` (unpublished) writes the page
  and the elements (story E1-14, rows M1 to M10, M13 to M15 and M19): one page
  with the media's size, round trim, bleed, safe area, background, paper
  colour and zones; the elements in a stable sort by `zIndex`, flat, with
  groups keeping their children and getting boxes computed from them as the
  editor fits them; transforms in micrometres and millidegrees with the
  editor's rounding, opacity in permille, aspect and zone constraints, names,
  each element's own visibility and locking, and the shape, path, generator,
  barcode and QR code fields, polygon and star values clamped to what the
  editor draws and prints, and generator values to the schema's range. Element
  and zone ids outside the v6 pattern are replaced in every reference, as the
  v6 types cannot hold them. It now reports `group.empty_dropped`,
  `view.dropped`, `constraint.dropped`, `generator.clamped`,
  `element.name_cut`, `id.replaced`, `colour.unparsed` for a paper colour, and
  the new `qr.quiet_zone_clamped` for a quiet zone above the 16 modules v6
  holds, proposed for row M15. Barcode or QR data longer than v6 allows, a
  length beyond its 100 m, or a path without commands refuses the file with
  the new `Refusal::NotRepresentable`. Fields of the later stories are left
  out or point at what those stories write (stories, resources, a marker
  swatch `convert-v5.unmapped-paint` for line strokes; an outlined text's font
  is left out), so converted documents still do not validate, for those
  references and the missing output profile only. No dependency, feature or
  lock entry changes, and nothing in the label formats, the published crates
  or the npm package changes.

- The v5 to v6 converter in `tools/convert-v5` (unpublished) reads a file
  as the editor reads it (story E1-13): `EditorView`, from the new
  `convert_v5::editor_view`, ports mb-studio's `decodeEditorMetadata` and
  `fromSdkDocument`, with each element's saved visibility and locking, shapes
  restored from their saved fallback, the `makersbrain.render:images` and
  `makersbrain.render:dither` extensions, and the dither the editor prints
  with. For all 18 corpus files it equals the editor's own reading. Numbers
  are read exactly, with `str::parse::<f64>`, by the converter's own JSON
  parser: `serde_json` misreads 47 path values of the corpus by one unit in
  the last place, and neither its `float_roundtrip` nor its `raw_value`
  feature is turned on, as both change how other crates in a workspace build
  parse JSON. A field of the editor state that the editor drops or clamps is
  dropped or clamped the same way, with the new notice
  `editor_state.field_invalid`. Nothing is mapped to v6 yet. No dependency,
  feature or lock entry changes, and nothing in the label formats, the
  published crates or the npm package changes.

- Start the one-time v5 to v6 converter in `tools/convert-v5` (unpublished):
  the `convert-v5` command converts a file (`-o`, `--report`) or a folder,
  offline and to the same bytes on every run; it never reads the clock, and a
  file without valid times in its editor state is refused unless
  `--converted-at` gives one. It reads a file with mb-printer-core's
  `Document::from_json` and `validate`, refuses anything but version 5 with a
  message naming the version found, and writes the v6 header: the editor's
  id, or `v5-` and 32 hex digits of the file's SHA-256, the name as a title
  cut to 256 characters, the times, `format` and `version`. The output is
  canonical, keys sorted by code point and numbers as `JSON.stringify`
  writes them, so mb-studio can write the same bytes, and a report lists
  every change with a stable code from the conversion rules, or
  `editor_state.ignored` for an editor state that is not an object. Pages,
  paints, text, the output profile and data follow in the next stories;
  until then converted documents do not validate, and the command says so.
  `mb-studio-render` exports `model::is_date_time`, the date-time check of
  its schema step. CI and releases no longer build a `convert-v5` archive:
  the tool now depends on `mb-studio-render`, which `publish = false` keeps
  out of `cargo package`'s local registry. Nothing in the label formats, the
  published crates or the npm package changes.

- Add `docs/engine-api.md`, the Rust side of the Studio engine contract
  (story E1-09): the function each `Engine` and `PrinterClient` method will
  be exported as, the resource store, the synchronous calls of the inline
  host, what crosses as bytes and the wire error. It maps each of the 31
  functions `mb-printer-wasm` exports today to the methods that replace it,
  or gives the reason it is dropped (`importV3`, `extractLaPoste`) or stays
  outside the contract (`decodeIpp`, `encodeIpp`).
  `crates/mb-printer-wasm/tests/engine_api.rs` fails when an export is
  missing from that table, listed twice or not exported. Nothing in the label
  formats, the crates' APIs or the npm package changes.

- Add the v5 corpus that the one-time v5 to v6 converter will be tested on:
  `tools/convert-v5/fixtures/v5/` holds eighteen v5 files, fourteen written by
  mb-studio's editor to cover every field of `mb-label-v5.schema.json` and of
  the editor state and the four known v5 files, each with the document the
  editor reads back and the document it prints. `tools/convert-v5` is a new,
  unpublished workspace crate, empty until the converter lands; its test
  `tests/thermal_records.rs` records what today's renderer prints for each
  file in `tools/convert-v5/fixtures/expected/` and fails when the output
  changes. Nothing in the label formats, the published crates or the npm
  package changes.

- `mb-studio-render` can now validate a Studio version 6 document:
  `model::validate(json, Container, &DocumentLimits)` refuses an input over
  16 MiB before parsing it, reads the JSON as I-JSON (RFC 7493) with every
  integral number an integer within plus or minus 2^53 - 1, checks the
  per-document limits (200 pages, 10,000 elements, 1,000 resources, 50 MiB
  per resource), validates against `schema/studio-v6.schema.json`,
  deserialises into the generated types and checks rules 1 to 9 and 11 of
  `schema/studio-v6.md`. Rule 7 differs between a flat file
  (`Container::Flat`) and a package's `document.json`
  (`Container::Package`). `model::parse_document_json` and
  `model::validate_value` are its two halves and `model::MAX_DOCUMENT_BYTES`
  its 16 MiB cap; the `.mbs` contract's reference reader now reads and
  validates `document.json` with them. Errors are `ModelError`s
  with a code such as `document.reference`, a fixed message and details
  limited to a page index and a field made of schema names and indices, so
  they never carry document data; at most 100 are returned, and hostile
  documents cost time and memory in proportion to their size. The schema is
  checked by an interpreter written for it (`model::check_schema`), so the
  wasm32 build validates without the `jsonschema` crate; `jsonschema` is
  native and test only, behind the new `schema` feature
  (`model::conforms_with_jsonschema`), and the tests require both to agree.
  The `model` feature adds base64 and sha2 for the resource checks.
  `fixtures/v6/invalid-semantic/` holds 47 schema-valid documents, each
  breaking one rule, derived from the marked document in `fixtures/v6/marked/`.
  Nothing in the label formats, the published crates' APIs or the npm
  package changes.

- Add `schema/studio-output-profile.md`, the output profile contract of
  Studio version 6 documents: for every profile field, whether the schema,
  the document rules or mb-printer-core when a job is prepared checks it, and
  the values the printer fields take (`printer.model` is an id from
  `crates/mb-printer-core/data/printers.json`, `media.preset` a preset that
  `media::presets_for` lists for that model). A new test in `mb-studio-render`
  checks every model and preset of the v6 fixtures against mb-printer-core's
  catalogue, which becomes a dev-dependency of `mb-studio-render` for tests
  only; the crate's archive leaves both the dependency and the test out. The
  thermal label fixture, and the invalid fixtures derived from it, now name
  the M110's `50x30` media preset. Nothing in the label formats, the
  published crates' APIs or the npm package changes.

- Add the `.mbs` package contract (`schema/studio-package.md`): the zip
  layout of a Studio v6 package, its limits, what a reader refuses with which
  `package.*` code, and what it ignores with a notice. Its fixtures are in
  `fixtures/package/`, written reproducibly by
  `cargo run -p mb-studio-render --example write_package_fixtures`, and
  `mb-studio-render`'s `tests/package_contract.rs` holds the reference reader
  that every Studio reader must agree with. The test adds `zip`, `flate2`,
  `crc32fast` and `sha2` as dev-dependencies of `mb-studio-render`. No Studio
  release reads or writes packages yet (see `VERSIONING.md`), and nothing in
  the label formats, the crates' APIs or the npm package changes.

- `mb-studio-render` now has Rust types for Studio version 6 documents in its
  `model` feature: `StudioDocument`, `Page`, `Element`, `Story`, `Font`,
  `Resource`, `Swatch` and `OutputProfile`, generated from
  `schema/studio-v6.schema.json` by the new, unpublished `tools/generate-types`
  with typify. The tool is a Cargo workspace of its own with its own
  `Cargo.lock`, so typify's dependencies stay out of the SDK's lockfile;
  `THIRD_PARTY_LICENSES.md` lists them as build tools, not shipped. CI fails
  when the generated file is out of date. Without the `model` feature the
  crate still has no dependencies. Nothing in the label formats, the
  published crates' APIs or the npm package changes.

- Add the Studio document version 6 schema
  (`schema/studio-v6.schema.json`, described in `schema/studio-v6.md`) with
  five valid and 23 invalid fixtures in `fixtures/v6/`, moved here from
  mb-studio, which no longer keeps a copy. `mb-studio-render` tests the schema
  against the JSON Schema 2020-12 metaschema and every fixture against the
  schema, and CI checks that the crate's copies match. No Studio release uses
  version 6 yet, so it may still change in a minor version (see
  `VERSIONING.md`). Nothing in the label formats, the crates' APIs or the npm
  package changes.

- Add label document version 5 (`schema/mb-label-v5.schema.json`), which is
  version 4 plus optional fields: `#RRGGBB` colours for text, barcodes, QR
  codes, line strokes and shape fills and outlines; `opacityPermille` on every
  element (groups multiply into their children); `letterSpacing` and
  `lineHeightPermille` on text; and `media.background`. Readers accept versions
  4 and 5. A version 4 document that sets a version 5 field is rejected. A
  filled version 5 shape may have `strokeWidth` 0, and only draws an outline
  when it is not filled or names a `strokeColor`.
- Colours print as their Rec. 709 grey and then go through the page's dither,
  as transparent images already did. A version 4 document, or a version 5 one
  without the new fields, renders to the same dots as before.
- Text with `lineHeightPermille` is laid out in CSS line boxes, as browsers
  draw it: each line is that tall, with the font's ascent and descent centred in
  it. Text without the field keeps the version 4 layout. Either way, a clipped
  box keeps every line whose baseline is inside it.
- Version 5 text may set `fontStyle` (`normal` or `italic`) and `underline`.
  Italic slants an upright face by 12 degrees, as browsers do, and leaves an
  italic face as it is; the underline uses the font's own position and
  thickness.
- Version 5 text may carry `runs`: styled pieces whose texts join to exactly
  `text`, each with its own optional `fontResource` (bold is a face of its own),
  `fontSize`, `color`, `fontStyle`, `underline` and `letterSpacing`, falling
  back to the element for what it leaves out. Alignment, line height and
  overflow stay on the element. Lines wrap across runs, runs share a baseline,
  a line is as tall as its largest run, and shrink-to-fit scales every run
  alike. Runs keep spaces as written and always break lines at `\n`. Readers
  that ignore runs still print the right characters from `text`.
- Data merge keeps runs in step: text outside an expression keeps its run, and
  an expression's value takes the style of the run holding its `{{`, so a
  placeholder styled across several runs still resolves.
- Barcodes and QR codes are never dithered: a colour darker than mid-grey
  prints solid black, a lighter one not at all.
- Measurement treats every ink as black and opaque, so white or faint elements
  still count towards a label's bounds.
- The npm package's `./schema.json` export is now the version 5 schema; the
  frozen version 4 schema stays available as `./schema-v4.json`. Generated
  types are `MbLabelV5Document` and `MbLabelV5Dto`.

- Preserve Brother status identity, raw error bytes, model-dependent byte 14,
  phase number, notification, extension, and tape fields, including turned-off
  status.
- Add explicit gap, continuous, and black-mark Phomemo media selection while
  retaining the legacy `continuous` option as the default selector.
- Reject unqualified LZO print plans; physical M110s evidence showed that the
  device misinterprets the compressed stream.
- Gate M110s WebBluetooth and native GATT writes on the printer's `01 <credits>`
  notifications, apply its `02 <limit-le16>` payload limit, and keep those
  control frames out of status responses.

### Removed

- The v3 import (story E2-03, decision D6). `mb_printer_core::importer` with
  `import_v3` and `ImportError`, the `importV3` export of `mb-printer-wasm`
  with the `import_v3_json` function it wrapped, the v3 fixtures
  (`fixtures/v3` and its copy in `mb-printer-core`) and their tests are
  gone. This breaks the Rust API and the JavaScript exports. The editor no
  longer calls `importV3`; the one-time v5 to v6 converter replaces the v3
  and v5 imports. `docs/engine-api.md` lists `importV3` under "Removed in
  E2" and maps the 30 exports that remain. `mb-printer-cli` calls
  `import_v3` until its story E2-19 lands, so it cannot pin this commit or a
  later one before then. Nothing in the v4 or v6 label formats, the plan
  bytes or the other exports changes.

- The page-plan record `defaults v5/media-round m04s-53` holds the Studio
  page the SDK's ellipse fix prints (mb-studio-sdk `fix/ellipse-outline`):
  the round label's unfilled ellipse now prints its outline as the canvas
  draws it. Its page raster, head raster and plan are re-recorded with
  `UPDATE_THERMAL_PLANS=1` in both copies of `page-plans.json`; the plan
  is 51,867 bytes where it was 50,129. No other case changes, and the
  printer side plans the same bytes from the same page as before.

- The page-plan record `defaults thermal-plan/tape-12mm p12` holds the
  Studio page the SDK's Code 39 fix prints (mb-studio-sdk #54, `933582d`):
  the label's Code 39 now starts and stops with the standard's `*`, where
  it printed `%`, so that scanners read it. The page differs only in the
  barcode's first and last 15 modules, 576 dots more. Its page raster, head
  raster and plan are re-recorded with `UPDATE_THERMAL_PLANS=1` in both
  copies of `page-plans.json`; the plan is 11,476 bytes where it was
  11,324, as mb-studio-sdk's `fixtures/thermal-plan/records.json` records
  it. No other case changes, and the printer side plans the same bytes from
  the same page as before.

## 0.1.0 - 2026-08-29

- Initial v4 document/schema, validation, v3 import, deterministic rendering,
  embedded resources/fonts, PNG/PDF, La Poste extraction, and template engine.
- Data-driven capabilities and typed plans for eight printer protocol families.
- Native executor plus browser/Node WASM packages and WebBluetooth/WebUSB adapters.
- Shared schema, semantic, Python protocol, native/WASM, Node, and Chromium fixtures.
- Release and browser CI use only organization-approved actions plus the Chrome
  installation already supplied by GitHub-hosted runners.
