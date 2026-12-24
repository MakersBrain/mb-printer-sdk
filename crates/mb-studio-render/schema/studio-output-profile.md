<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Studio output profiles

An output profile says where a Studio v6 design goes: a thermal printer, a
label sheet, an office printer, a PDF, an image or a cutter. It is the
`outputProfile` definition of [studio-v6.schema.json](studio-v6.schema.json),
and a document has at least one, in `outputs`. A profile holds the intent
only (decision D4 of the mb-studio
[universal editor plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/universal-editor-plan.md#9-decisions)):
the kind of output, its colour space, resolution, marks, sheet and media,
and optionally a printer model. The printer, the route to it, its pairing
and any token stay on the device, in mb-studio's `OutputBinding`
(`packages/studio-editor/src/output/output-binding.ts`), keyed by the
document and the profile. A shared file therefore never names a device.

Story E1-08 of the
[E1 stories](https://github.com/MakersBrain/mb-studio/blob/main/docs/stories/e1-v6-schema.md)
wrote this contract. It says, for every field of a profile, who checks it,
and which values the printer fields take. The code it cites was checked on
2026-12-21 against this repository at `1bc71e8` and mb-studio at `8800c60`.
Like the schema, this file moves to `mb-studio-sdk` in phase 2.

## Who checks what

Three checks run, in this order:

- **Schema.** `studio-v6.schema.json`, checked by
  `mb_studio_render::model::validate` before anything else (and by
  `jsonschema` in the crate's tests). It fixes the shape: closed objects,
  required fields, enumerations, ranges and the three `if`/`then` rules of
  the kind.
- **Rules.** The rules of [studio-v6.md](studio-v6.md#rules-beyond-json-schema),
  which `model::validate` checks after the schema (E1-05). Rule 10 leaves
  printer models and media presets to the job; rule 11 checks printable
  bounds, grid sizes and that a preset comes with a model.
- **Job.** What the printer side checks when a job is prepared, from the
  catalogue and capabilities of mb-printer-core (plan 3.2: "the document owns
  the profile, the printer owns its meaning"). No v6 job exists yet: the job
  glue that renders a profile's pages and hands them to mb-printer-core
  comes with the scene and backends (plan phase 4) and the outputs (E6a). The
  table names the code that makes each check for v5 labels today, which that
  glue is to keep.

A field the table marks "nothing beyond the schema" is a value the schema
bounds and the renderer or backend uses as it is.

The functions cited are `capabilities::by_id`
(`crates/mb-printer-core/src/capabilities.rs:180`), `media::presets_for`
(`crates/mb-printer-core/src/media.rs:89`), `protocol::plan`
(`crates/mb-printer-core/src/protocol.rs:202`) and `sheet::plan`
(`crates/mb-studio-render/src/v5/sheet.rs:354`), and in mb-studio's
`packages/studio-editor/src/`, `output/print/current-label.ts` and
`output/continuous-media.ts`.

| Field | Schema | Rules | Job |
| --- | --- | --- | --- |
| the profile object | closed (`additionalProperties: false`), so a device field such as `printer.transport` is refused (fixture `invalid/device-in-profile.json`); requires `id`, `name`, `kind`, `colour` | | |
| `outputs` (document) | an array of at least one profile (W10). Home creates a `pdf` profile for a blank design, a `thermal` profile for a label and a `label-sheet` profile for a label sheet (S10 of the stories' Appendix C.3) | | |
| `defaultOutput` (document) | an id | rule 2: names a profile | |
| `id` | the id pattern | rule 1: unique among the document's profiles; rule 2: what `defaultOutput` names | |
| `name` | 1 to 128 characters | | |
| `kind` | `thermal`, `label-sheet`, `page-print`, `pdf`, `image` or `cut`. `thermal` requires `dpi` and `colour.space: mono`; `label-sheet` requires `imposition`; `image` requires `dpi` | | the job's route must suit the kind (E6a) |
| `pages` | at least one id, no repeats; absent means every page | rule 2: each names a page of the document | `sheet::plan` refuses a page whose size is not the slot's (`sheet.label_size_mismatch`). That a label sheet prints exactly one page (U4) is the editor's to keep (E6a, E7) |
| `colour`, `raster`, `marks`, `media`, `media.continuous` | closed objects; `colour` is required | | |
| `colour.space` | `mono`, `grey`, `srgb` or `cmyk`; `mono` for `thermal` | | |
| `colour.icc` | a string of at most 128 characters, on any colour space (S12 of the stories' Appendix C.4: grey profiles and RGB output intents exist) | | nothing yet: there is no bundled profile list; CMYK and output intents are epic E9, which decides what the name may be |
| `colour.spots` | `separate`, `process` (the default) or `omit`. `process` prints each ink spot with its fallback colour, the swatch's `cmyk` on a `cmyk` output when it has one, and its `color` otherwise, and leaves out the spots of the special roles `cut`, `white`, `varnish`, `foil`, `score`, `perforation` and `engrave` (S9 of the stories' Appendix C.3) | | nothing beyond the schema |
| `dpi` | an integer from 72 to 2,400; required for `thermal` and `image` | | with a model, it should be the model's `dpi` in `printers.json`, but little checks this today. mb-printer-core has no check of the DPI against the model: it refuses only a DPI of 0 when it exports (`ExportError::InvalidDpi`, `export.rs:154-155`). The editor refuses a DPI that differs from the printer's (`current-label.ts:20-21`) only on a `web-*` route, for a label that is not continuous, and when the printer states `printableWidthDots`: `current-label.ts:17` hands every other job to its route unchecked |
| `raster.dither` | `auto`, `threshold`, `bayer`, `floyd-steinberg` or `atkinson`; default `auto` | | nothing beyond the schema: the job maps it to `raster::Dither` for `mono` outputs; other spaces ignore it, and an image's `rasterHint` overrides it |
| `raster.threshold` | an integer from 0 to 255; default 128 | | as `raster.dither` |
| `marks.crop`, `marks.bleed` | booleans, default false | | nothing beyond the schema. A thermal output draws no marks |
| `marks.registration` | `none`, `generic` or `silhouette`; default `none` | | nothing beyond the schema; a thermal output draws none (converted labels keep `generic`, which only SVG export drew) |
| `imposition` | requires `sheet`; required for `label-sheet` | | |
| `imposition.sheet` | exactly one of a preset, a grid or an explicit sheet | rule 11: a grid has at most 1,000 slots (`document.sheet_slots`) | `sheet::plan` normalises and validates the layout: slots inside the paper and not overlapping, at most 1,000 slots (`ProcessingLimits::max_sheet_slots`, `limits.rs:54`), while the schema allows a 200 × 200 grid and 1,000 explicit slots |
| `imposition.sheet.preset` | a string of 1 to 128 characters | | **nothing.** mb-printer-core has no sheet preset catalogue. mb-studio's is `packages/studio-editor/assets/sheet-layouts.json` (three presets today), and the fixture's `a4-4up-a6` is not one of them. The catalogue and its checker are for E6a and E7 to decide |
| grid sheet: `kind`, `paperWidth`, `paperHeight`, `rows`, `columns`, `labelWidth`, `labelHeight`, `marginLeft`, `marginTop`, `gapX`, `gapY` | all required; lengths are positive or non-negative micrometres, rows and columns 1 to 200 | | `sheet::plan`: the grid fits the paper (`sheet.invalid_grid`, `sheet.slot_outside_paper`) |
| explicit sheet: `kind`, `paperWidth`, `paperHeight`, `slots` (each `x`, `y`, `width`, `height`) | all required; 1 to 1,000 slots | | `sheet::plan`: slots inside the paper and not overlapping |
| `imposition.firstSlot` | an integer of at least 0, default 0 | | `sheet::plan`: below the number of slots (`sheet.invalid_first_slot`) |
| `imposition.fillOrder` | `row-major` or `column-major`, default `row-major` | | |
| `media.preset` | a string of at most 128 characters | rule 10: the id is not checked here; rule 11: requires `printer.model` (`document.media_preset`) | a preset id that `printer.model` can carry: `media::presets_for(&by_id(model))` lists them. See "Allowed values" |
| `media.printableBounds` (`x`, `y`, `width`, `height`) | all required; `x` and `y` any micrometre value, sizes positive | rule 11: `x` and `y` at least 0, and the bounds inside every page the profile outputs, as v5 refused bounds outside the media (`Document::validate`, `crates/mb-studio-render/src/v5/document.rs:519-529`); `document.bounds` | |
| `media.continuous.lengthMode` | `fixed` or `fit-content`, required | | |
| `media.continuous.fixedLength` | positive micrometres | rule 6: present when `lengthMode` is `fixed` | the model's length limits: its `continuousMedia` in `printers.json`, which only the QL models state, or else its media height range. The editor checks them today (`continuousLimitsForPrinter` and `validateContinuousMedia`, `output/continuous-media.ts:42` and `:137`) |
| `media.continuous.minLength`, `maxLength` | positive micrometres | rule 6: `minLength` at most `maxLength` | as `fixedLength` |
| `media.continuous.leadingMargin`, `trailingMargin` | non-negative micrometres, default 0 | | as `fixedLength` |
| `media.continuous.batchLength` | `per-record` or `uniform-longest`, default `per-record` | | |
| `printer` | closed: only `model` and `density`, "a printer model, never a device" | | |
| `printer.model` | a string of 1 to 64 characters | rule 10: not checked here | an id that `capabilities::by_id` finds. See "Allowed values" |
| `printer.density` | an integer from 1 to 8 (S11 of the stories' Appendix C.4; it was 1 to 15, which let 9 to 15 pass the schema and fail the job) | | `protocol::plan` accepts the same 1 to 8 (`protocol.rs:280-281`, `PlanError::Range("density")`) and maps them onto each protocol's own density or heat setting; P12 and Brother printers ignore it. The editor sets no density today, and the SDK's default is 6 (`protocol.rs:135`) |

## Allowed values of the printer fields

`printer.model` is the `id` of a printer definition in
`crates/mb-printer-core/data/printers.json`, read through
`capabilities::bundled` and `capabilities::by_id`. There are 21 today:
`p12`, `a30`, `m02`, `m02-pro`, `m03`, `t02`, `m04s-53`, `m04s-80`,
`m04s-110`, `m110`, `m110s`, `m200`, `m250`, `m220`, `m221`, `m260`, `pm241`,
`d-series`, `ql-1110nwb`, `ql-1115nwb` and `ql-1100`. The editor's printer
list comes from the same catalogue (`printerDefinitions` in
`engine/printer-sdk-adapter.ts:324`, which reads `capabilities::bundled`
through mb-printer-wasm), so a model the editor takes from it is one of
them.

`media.preset` is the `id` of a `MediaPreset` that `media::presets_for`
returns for the profile's model. Preset ids belong to a model, not to the
catalogue as a whole: `presets_for` reads `data/brother-media.json` for the
three QL models (`labelPresets: dk`) and `data/phomemo-media.json` for the
others, keeping the Phomemo stock no wider than the model accepts. Today it
returns 25 presets for the QL-1100 and QL-1110NWB and 27 for the QL-1115NWB
(DK rolls and die-cut labels such as `62`, `62x29` and `d24`), 10 for the
M110 and M110S, 14 for the M200, M220, M221, M250 and M260 (such as `50x30`),
26 for the A30, 19 for the D series and 4 for the P12 (tape stock such as
`40x12`), and none for the other seven models, 69 different ids in all.
Studio writes `media.preset` only together with `printer.model`.

Two Phomemo ids are not unique within a model: `30x15` names both a
continuous and a die-cut 30 × 15 mm stock for the A30, the D series and the
P12 (the P12's filter drops both), and `30x12` both kinds for the A30. A
profile that names one of them does not say which stock it means. The
catalogue is mb-printer-core's, so this is recorded here and left to it.

`crates/mb-studio-render/tests/catalogue.rs` checks that every printer model
and media preset in `fixtures/v6/valid/` is in the catalogue, through the
public API above, and that the check reports an unknown model, an unknown
preset, a preset of another model and a preset without a model. The check
itself is `unknown_catalogue_ids` in `tests/support/catalogue.rs`, a file of
its own so that the v5 converter's tests (E1-12 to E1-18) can run it on the
converter's output. mb-printer-core is a dev-dependency of
`mb-studio-render`, for this test only, as plan 3.2 allows; neither crate
depends on the other otherwise.

## A thermal profile with no model

A thermal profile may leave out `printer.model`. The editor offers this as
**No model** (U4 in mb-studio's `docs/mb-studio-redesign-handoff.md`), and
it is what every converted v5 label gets (E1-17, rows O1 to O6 of the
stories' Appendix C): a v5 file stores no printer model or density, because
they live in the device's preferences, and the converter guesses neither.

Without a model, these fields apply: `kind: thermal`, `colour.space: mono`,
`dpi`, which is entered (a converted label keeps its v5 `media.dpi`),
`raster`, `media.printableBounds` and `media.continuous`, `pages`, and
`marks`, which are kept but not drawn. These do not: `printer.density`,
which stays with the printer, and `media.preset`, whose ids belong to a
model. A profile with no model therefore has neither.

When such a profile is printed, the printer comes from the device's
binding for the document and profile, and its model supplies what the
profile left out: the job is to check the profile's `dpi` against that
model's and its continuous settings against that model's limits, as for a
profile with a model. Today only part of that is checked (see the `dpi`
and `media.continuous` rows).
