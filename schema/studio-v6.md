<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Studio document v6

The v6 document schema. Spike S1 of the mb-studio
[universal editor plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/universal-editor-plan.md#103-spikes)
drafted it, and story E1-01 of the
[E1 stories](https://github.com/MakersBrain/mb-studio/blob/main/docs/stories/e1-v6-schema.md)
settled the review changes of their Appendix C with the decisions of
2026-12-21, so it is now the contract. Story E1-03 moved it here from
mb-studio's `docs/v6-schema/` at mb-studio commit `67a986b`, and this
repository is now its one owner. It moves on to `mb-studio-sdk` in phase 2.
Rust and TypeScript types are generated from it.

The v6 schema is not yet used by any Studio release, so it may change in a
minor version until epic E3 switches the editor to it (see `VERSIONING.md`).

- [studio-v6.schema.json](studio-v6.schema.json): JSON Schema 2020-12.
- [studio-output-profile.md](studio-output-profile.md): who checks each
  field of an output profile, and the printer models and media presets it
  may name.
- [fixtures/v6/valid/](../fixtures/v6/valid/): a thermal label, a two-page
  A5 leaflet, a price-tag batch with an A4 sheet profile, a print-and-cut
  sticker, and a two-page A6 shape sampler that uses what the others do not:
  an SVG, a triangle, a polygon, C and Q path commands, a spiral generator,
  preset and explicit imposition sheets, and an output limited to one page.
  Together they use every element type, paint, path command, generator and
  sheet, which `crates/mb-studio-render/tests/model.rs` checks. These are
  flat `.mbs.json` files. In a `.mbs` package the same JSON is
  `document.json`, without `dataBase64`, as
  [studio-package.md](studio-package.md) describes. The thermal label uses the
  built-in bitmap face, and the sampler has no text. The other three embed DejaVu
  Sans as a resource (W7). To keep them small, that resource is a printable-ASCII subset of
  Studio's bundled face (19,864 bytes), with the font's copyright and
  licence strings kept. Studio embeds the whole face. The leaflet has saved
  guides (W12), and the price-tag batch keeps an extension written by
  another program (W14). The thermal label sets its profile's page raster
  and registration marks, which a thermal output does not draw, names the
  M110's 50 × 30 mm media preset, and crops its logo. The sticker has a
  dip-pen path and the leaflet a 3D box path,
  with the editor's default generator values. On the leaflet the box sits
  in a group with an opacity and a zone, and takes the group's zone because
  it has none of its own.
- [fixtures/v6/invalid/](../fixtures/v6/invalid/): documents the schema must
  reject. Each one is a valid fixture with one change, so it tests only the
  constraint it is named after.
- [fixtures/v6/marked/user-data.json](../fixtures/v6/marked/user-data.json):
  a valid flat document whose every id, title, text, name, field key, field
  value, extension and resource byte holds the marker `USERDATA-7f3a`. Its
  resources are a few marked bytes, not a real font or picture, so it is not
  among the valid fixtures that renderers read.
- [fixtures/v6/invalid-semantic/](../fixtures/v6/invalid-semantic/):
  documents that pass the schema and break one of the rules below. Each one
  is the marked document with one change, named after the rule it breaks.
- [fixtures/v6/converted/](../fixtures/v6/converted/): the four known v5
  labels converted by `tools/convert-v5` (story E1-18), each with the
  converter's report and the thermal record of what it printed in v5, which
  E4 checks printing against. Its README says where they come from; they
  stay after the converter is deleted.
  `crates/mb-studio-render/tests/converted.rs` checks them against the schema
  and `model::validate`.

`crates/mb-studio-render/tests/schema.rs` checks on every CI run, with the
Rust `jsonschema` crate 0.33, that the schema passes the 2020-12 metaschema,
that every file in `fixtures/v6/valid/` validates and that every file in
`fixtures/v6/invalid/` is rejected. Its table `DERIVED` gives each invalid
fixture a row: the valid fixture it was derived from, and the JSON pointer
of its one change. The test fails when an invalid fixture has no row, when
its base does not validate, or when it differs from its base anywhere
outside that pointer. A new invalid fixture therefore needs a row, and a
change to a valid fixture must be made to the invalid fixtures derived from
it too.

The Rust types of `mb-studio-render` are generated from this schema by
`tools/generate-types` into `crates/mb-studio-render/src/model/generated.rs`.
After a change to the schema, copy it to the crate and run
`cargo run --manifest-path tools/generate-types/Cargo.toml` from the
repository root; CI fails while the generated file is out of date.

The crate tests its own copies, in `crates/mb-studio-render/schema/` and
`crates/mb-studio-render/fixtures/v6/`, and CI fails when they differ from
the files here. Before the move, on 2026-12-21, `check-jsonschema` 0.37.2
and `jsonschema` 0.33 agreed on all of it, and each invalid document was
rejected for the constraint it breaks. From the repository root:

```sh
nix shell nixpkgs#check-jsonschema -c check-jsonschema --schemafile schema/studio-v6.schema.json fixtures/v6/valid/*.json
```

## Principles

- **One definition.** The editor edits this document directly. Nothing is
  hidden in `extensions`: everything that `makersbrain.editor:state` carries
  today becomes an ordinary field.
- **Integers, as in v5.** Lengths are micrometres, including font sizes.
  Angles are millidegrees, ratios are permille. Path coordinates are the
  only exception (W5).
- **Intent only (D4).** Output profiles name a kind of output and optionally
  a printer model. Devices, routes and tokens never appear in a document.
- **Resources by hash.** Elements refer to a resource by its SHA-256. The
  bytes are in `resources/<sha256>` in a package, or in `dataBase64` in a flat
  file.
- **Prepared for flow mode.** Text lives in stories, and a text frame shows a
  story. `story.frames` is reserved for threading. Master pages and named
  styles are additive later.

## From today's model to v6

Every field of the SDK's `mb-label-v5.schema.json` and of the editor state
that v5 files carry in `makersbrain.editor:state` (`EditorMetadata` in
mb-studio's `packages/studio-editor/src/engine/editor-metadata.ts`) has a
row. The converter's exact rules and
notices are in Appendix C of the
[E1 stories](https://github.com/MakersBrain/mb-studio/blob/main/docs/stories/e1-v6-schema.md),
and the questions cited here are the decisions recorded there.

| Today (editor v4, SDK v5) | v6 |
| --- | --- |
| `version` 4 or 5 | `format: makersbrain.studio` and `version: 6` |
| `name` | `title`, cut to 256 characters |
| editor state `id`, `createdAt`, `modifiedAt` | `id`, kept when it matches the v6 id pattern and otherwise derived from the file, `createdAt`, `modifiedAt` |
| `media.width`, `media.height` (editor in mm, SDK in µm) | `pages[].size` in µm |
| `media.unit`, `coordinateSystem` `unit`, `origin`, `rounding`, `media.orientation` | dropped: the schema fixes micrometres and the top-left origin, and the size implies the orientation. Rounding half away from zero stays the converter's rule. |
| `media.dpi`, `media.printableBounds` | `outputs[].dpi`, `outputs[].media.printableBounds` |
| `media.shape: rectangle / round` | `pages[].trim.shape` (W1) |
| `media.shape: continuous` (SDK `media.continuous`), `continuousSettings` | `outputs[].media.continuous` |
| `media.bleedMm`, `safeArea`, `zones`, `background`, `paperColor` (editor state `mediaLayout` for bleed, safe area and paper colour) | the same fields on each page, `background` as a solid paint |
| media zone `id`, `bounds`, `cloneOf` | the same fields on the page's zone |
| `media.registrationMarks` (editor state `mediaLayout`) | `outputs[].marks.registration`. A thermal output draws no marks: only SVG export ever drew them (question 11). |
| `media.showCutLine` (editor state `mediaLayout`) | editor view state, no longer in the document |
| `view.manualGuides`, never saved today | `pages[].guides` in µm (W12) |
| `elements` with `zIndex` / `zOrder` | `pages[].elements` in paint order (W2) |
| `groupId`, group `childIds` (SDK `children`) | groups own `children`, and elements carry no `groupId` (W2) |
| element `id`, `type` | `id`, replaced with every reference when it does not match the v6 pattern; `type`, with `qr` as `qr-code` (W9) |
| element `name`, `visible`, `locked` (editor state for the SDK file) | `name`, cut to 256 characters; the element's own `visible` and `locked`. A hidden or locked group hides or locks its children (question 11). |
| `transform` `x`, `y`, `width`, `height` (editor in mm, SDK in µm), `rotation` in degrees (SDK `rotationMillidegrees`) | `transform` in µm, `rotation` in millidegrees |
| `opacity` from 0 to 1 (SDK `opacityPermille`) | `opacity` in permille. Opacities multiply down the chain of groups (question 11). |
| constraint kinds `aspect`, `zone`, `min-size`, `inside-media` (SDK `constraints` `preserveAspect`, `zone`) | `preserveAspect`, `zone`. `min-size` and `inside-media` are dropped (W8). A child without a zone takes its group's (question 11). |
| `TextElement` `text`, `runs` and character settings | a `story` (W3). The frame keeps the box, overflow, vertical alignment and text path. |
| text `fontSize`, `color`, `fontStyle`, `underline`, `letterSpacing` | story `defaults` `size` and `letterSpacing` in µm, `color` in hex, `italic` for an italic `fontStyle`, `underline` |
| text `verticalAlign`, `overflow` | the frame's `verticalAlign`, `overflow` |
| SDK text run `text`, `fontResource`, `fontSize`, `color`, `fontStyle`, `underline`, `letterSpacing` (editor state `runs`, with families) | story `runs[]` `text`, `font`, `size`, `color`, `italic`, `underline`, `letterSpacing` |
| text `horizontalAlign`, `lineHeight` on the box (SDK `lineHeightPermille`) | story `defaults` `align` and `lineHeight` in permille, overridable per paragraph |
| text `lineHeightPermille` left out | `lineHeight` left out: the v4 layout, lines one font size apart with the first baseline one font size below the top, so converted labels print the same. Studio writes `lineHeight` for new text, 1200 (question 3). |
| `fontFamily` + `fontWeight` + `fontResourceId` (SDK `fontResource`), editor state `fonts` | `fonts[]` and a font id |
| text with no embedded face (SDK `fontResource: null`) | a font with `builtin: bitmap-8x8`, the SDK's 8x8 face (W7) |
| `textPathId`, `textPathOffset` in percent | the frame's `path.element`, and `path.offset` in permille |
| `filled` (SDK `fill`), `fillColor`, `fillGradient`, `fillPattern` | `fill`: one paint (solid, linear, radial, pattern) |
| gradient stop `opacity` | the alpha of the stop's colour (`#RRGGBBAA`, W4) |
| `strokeWidth`, `strokeColor`, `strokeDash`, `strokeCap`, `strokeJoin` | `stroke` |
| editor state `paint` (colours, dash, caps, joins and `cornerRadius` of shapes the SDK carries only as a stroke width and a fill flag) | `fill`, `stroke`, rectangle `cornerRadius` in µm |
| polygon and star `sides`, `innerRadius`, `rounded`, `randomAmount`, `randomSeed` | the same fields, star `sides` as `points`, fractions in permille |
| shapes the SDK cannot draw, printed through mb-studio's `engine/thermal-svg.ts`, and their editor state `fallback` | ordinary elements, drawn natively by the renderer |
| path `commands` and `fillRule` (editor state `fallback` for the SDK file) | `commands` unchanged, as fractions of the element box (W5), and `fillRule` |
| `sourceText`, `sourceFontResourceId` on paths | `outlinedText` |
| path `generator`: spiral `turns`, `divergence`, `innerRadius`; box3d `vanishingX`, `vanishingY`, `secondVanishingX`, `secondVanishingY`, `depth`, `faceFills`; dipPen `widthMm`, `thinning` in percent, `angle`, `mass`, `fixation` in degrees, `pressureSensitive`, `minWidth`, `maxWidth` in mm | `generator` (question 11), every value an integer in its unit, rounded half away from zero: turns and divergence in thousandths, inner radius in permille; box `depth` in thousandths, from 50 to 2000 as in the editor; vanishing points in thousandths of the element box, from -1000 to 2000 since they may lie outside it; widths in µm; `thinning` in permille (the percentage times 10); `mass` in thousandths without the 1,000 cap; `angle` and `fixation` in millidegrees |
| document dither `makersbrain.render:dither` | the profile's `raster`, the page default of a monochrome output: the setting the editor's print path uses, or `auto` and 128 when the file has none (question 2) |
| image `dither` (editor state `dither`) | `rasterHint.dither` and `threshold`, which take precedence over the profile's `raster`, kept only where they printed: when they equal the profile's setting. Otherwise dropped, because v5 never printed them (question 2). |
| image `invert` (editor state `invert`, and `makersbrain.render:images` for the SDK) | `rasterHint.invert` |
| image `resourceId` (SDK `resource`), `fit` (editor state `fit`) | `resource` by SHA-256, `fit` |
| image `crop` | `crop` in permille of the source image, as the editor shows it. v5 files hold the editor's fractions times 1,000, which the SDK read as pixels (question 4). |
| svg `resourceId` (SDK `resource`) | `resource` by SHA-256 |
| barcode `value`, `showText`, `upca`, `color` (SDK `data`, `symbology`, `humanReadable`, `color`) | `data`, `symbology` with `upc-a`, `humanReadable`, written every time because v5 defaults to false and v6 to true, `color` in hex (W9) |
| `qr` element with `value`, `errorCorrection`, `quietZone`, `fitToBox` (editor state `fitToBox`), `color` (SDK `qr-code` with `data`) | `qr-code` with `data`, `errorCorrection`, `quietZone`, `fitToBox`, `color` in hex (W9) |
| `resources[]` with an `id`, `mediaType`, `sha256` and `dataBase64`; editor state `resourceNames`, `resourceOrigins` | keyed by `sha256` (W6), with `mediaType`, `byteLength`, `name`, `origin`, and `dataBase64` in a flat file |
| `template` (fields, labels, derived, quantity, records, current record; editor state `template`) and SDK `fields` with `key` and `label` | `data` with `fields` (`key`, `label`), `derived`, `quantityField`, `records` and `previewRecord` |
| `extensions` `makersbrain.editor:state`, `makersbrain.render:dither`, `makersbrain.render:images` | ordinary fields: the document dither becomes the profile's `raster`, and image dithers and inversion become `rasterHint`. Other programs' extensions are kept. The `makersbrain` namespace is reserved (W14). |

## Rules beyond JSON Schema

`mb_studio_render::model::validate` checks these after the schema, in the
`model` feature of `mb-studio-render`. It takes the document's bytes, the
container (a flat file or a package's `document.json`, for rule 7) and the
`DocumentLimits`, and returns the document as the generated types or a list
of errors. In order, it refuses an input over 16 MiB before parsing it
(saying, for a flat file, to save a package instead), parses it as I-JSON
(RFC 7493: no byte order mark, strict UTF-8, no lone surrogate, finite
numbers, and the last of members with the same name counts), reads every
number with a zero fraction, such as `6.0` or `5e4`, as an integer and
refuses any integer outside plus or minus 2^53 - 1, as rule P13 of the
package format does, checks the per-document limits (200 pages, 10,000
elements on all pages together, 1,000 resources, 50 MiB per resource;
records are not limited), validates against this schema with formats
checked, deserialises, and checks the rules. It stops after the first of
these steps that finds errors and returns at most 100. Each error has a
code such as `document.reference` or `document.group_cycle`, a fixed
message, and details limited to a page index and a field: a JSON pointer of
schema property names and array indices, cut at the keys of `extensions`
and of a record. No error carries an id, a value or anything else from the
document, as the architecture plan's wire error (8.2) requires. The parsing
is public as `parse_document_json`, and the steps after it as
`validate_value`, so that the package reader reads `document.json` the same
way.

The schema step is a small JSON Schema interpreter written for the keywords
this schema uses, so that the editor's wasm32 build validates as the native
one does without carrying the `jsonschema` crate. It checks each value once,
stops at 100 errors, and reports a `oneOf` that nothing matches inside the
one branch whose tags fit the value. `jsonschema` is native and test only:
feature `schema` exposes its verdict as `conforms_with_jsonschema`, and
`crates/mb-studio-render/tests/agreement.rs` requires both to accept or
refuse alike every fixture, about 26,000 one-node changes of the valid
fixtures, and the hostile documents of `tests/hostile.rs`, which checks
time and memory. The one difference known is a `jsonschema` 0.33 bug,
recorded there: it reads the bytes `:` to `?` as date digits.

`crates/mb-studio-render/tests/validate.rs` checks that every valid fixture
is accepted, as a flat file and, without `dataBase64`, as a package; that
every invalid fixture is refused by the schema, including the ten that serde
alone accepts; and, with its table `SEMANTIC`, that every file in
`fixtures/v6/invalid-semantic/` passes the schema, differs from the marked
document only under one pointer, and is refused with exactly the codes of
its row, none of which carries the marker. Every rule code has a row. The
limits are tested on documents the test builds from the marked one, because
files over a limit would be large.

The rules:

1. Element ids are unique across all pages. Page, story, font, swatch,
   profile and zone ids are unique within their kind. Resource hashes are
   unique within `resources` (W6).
2. Every reference resolves: a frame's `story`, a run's `font`, a colour's
   `swatch`, an image's `resource`, a font's `source.resource`, a group's
   `children` (on the same page), a frame's `path.element` (a path on the
   same page), `constraints.zone` (a zone of the same page), a zone's
   `cloneOf` (another zone of the same page, without a loop of clones),
   `outlinedText.font`, `defaultOutput`, a profile's `pages`, and
   `story.frames` (text frames). A resource's `mediaType` fits its use, as
   in v5: an image's is `image/png` or `image/jpeg`, an SVG's
   `image/svg+xml`, and a font's `font/` followed by a subtype.
3. An element belongs to at most one group, and groups do not form cycles.
4. A story's runs join to exactly its `text`, as in v5. `paragraphs` has no
   more entries than the text has paragraphs.
5. Until flow mode, a story is shown by exactly one frame and `frames` is
   rejected.
6. Gradient stop offsets do not decrease. When `lengthMode` is `fixed`,
   `fixedLength` is present. `minLength` is at most `maxLength`.
7. In a flat file every resource has `dataBase64`, in standard base64. In a
   package none does, and `resources/<sha256>` exists. Hashes and
   `byteLength` match the bytes. `validate` checks the document's part; the
   package reader checks the entries.
8. Field keys are unique, derived names do not repeat a field or each other,
   and `quantityField` names a field or a derived column. Every `{{...}}`
   expression in a story's text, a barcode's or QR code's data and a derived
   column parses: it is closed, and both template evaluators (mb-printer-core
   and the editor) accept each transform it names. A field that no record
   has is not an error here. A design printed without a record (none given
   to the print and none in `data.records`) prints its texts and its
   barcode and QR data unsubstituted, each `{{...}}` as written, as v5 printed them; the
   thermal records of `fixtures/v6/converted/`, which E4 checks against,
   rely on this.
9. Spot names are unique.
10. Printer models and media presets are checked by `mb-printer-core` when a
    job is prepared, not here (D4). See
    [studio-output-profile.md](studio-output-profile.md), which says who
    checks each field of a profile.
11. Zones lie inside their page, and a profile's `media.printableBounds`
    inside every page the profile outputs, as in v5. An imposition grid has
    at most 1,000 slots (`rows` times `columns`), the limit of an explicit
    sheet. A profile with `media.preset` names `printer.model`, which the
    preset belongs to.

Left for epic E2, which bounds what a document may cost:

- Memory before the schema. A 16 MiB input parses into a value that can
  take about 1.3 GB (many small objects or deeply nested arrays), and a
  document the schema accepts with many records about 1.5 GB once
  deserialised. A counting scan of the bytes before parsing is to refuse
  these. The schema step and the rules add at most a few bytes per input
  byte and keep at most 100 errors.
- Story length. The schema's `maxLength` of a story's `text`, 1,000,000,
  counts code points; `template.rs` of mb-printer-core refuses a template,
  or its expansion, over 1,000,000 bytes, and `evaluate.ts` of the editor
  counts UTF-16 units. One unit is to be chosen.

## Workshop questions

W1 to W5 and W11 were settled with the product owner on 2026-12-20. At the
product owner's request, an agent review decided W6 to W10 and W12 to W14
the same day from the code, not from the proposals. W7, W8 and W13 change
the proposal, and W14 keeps it with one addition. The product owner then
confirmed the four follow-ups from that review: DejaVu Sans for new text
and no font without its file (W7), a thermal profile for every converted
document (W10), and the reserved namespace (W14). The schema and fixtures
follow every decision.

The evidence below was gathered while the schema lived in mb-studio, and
apart from `printer-core/` its paths point into the mb-studio repository, not
this one. A path that starts with one of the editor's layer folders (`core/`,
`engine/`, `model/`, `output/`, `persistence/`, `sources/`, `ui/`) or is
`preferences.ts` is in mb-studio's `packages/studio-editor/src/`, and `pwa/`
is mb-studio's `apps/pwa/src/`. `printer-core/` is `crates/mb-printer-core/src/`
in this repository. Other paths start at the root of mb-studio. The paths and
line numbers were checked on 2026-12-21 against mb-studio at `828d308` and
mb-printer-sdk at `fc43cf6`.

| # | Question | Decision |
| --- | --- | --- |
| W1 | Where does the round shape belong? The plan moved `shape` to the profile. | **Decided.** The trim shape stays on the page, because a round sticker is round in a PDF too. Only continuous media moves to the profile. |
| W2 | Paint order and groups | **Decided.** Array order is paint order, and `zOrder` goes. Groups own an ordered `children` list, and elements carry no `groupId`. The index derives parents, as `indexDocument` does today. |
| W3 | Stories for every text box, even on a label? | **Decided.** Always a story. It costs one lookup per text box and avoids a format change for flow mode. |
| W4 | Colour values | **Decided.** A literal `#RRGGBB` or `#RRGGBBAA` (straight alpha), or a swatch reference. Swatches and paper colours stay opaque `#RRGGBB`. Gradient stops lose their separate opacity: transparency comes from the colour's alpha. The v5 converter turns today's free CSS colours into hex. Wide-gamut values can be added later as new value forms. |
| W5 | Path coordinates as fractions of the element box | **Decided.** Keep them, as the editor does today, so resizing a path changes only its transform. They are the only floating-point numbers in the format. |
| W6 | Resources keyed by SHA-256, with no separate id | **Decided (agent review, 2026-12-20).** Yes, as proposed: a resource has no id besides its hash, and the same bytes inserted twice share one entry, with the name and origin of the first insert. No code needs two entries for the same bytes: the only stated reason for separate ids is that references are by id (`core/commands.ts:1008-1010`), which hash references remove; fonts already merge by hash (`core/commands.ts:1023`), each use keeps its own element name (`sources/asset-placement.ts:36`), and origins are only carried through a save (`engine/editor-metadata.ts:212-226`). |
| W7 | Built-in fonts | **Decided (agent review, 2026-12-20).** Changed: `builtin` names the one face the SDK really has, its 8x8 ASCII bitmap face (`bitmap-8x8`), not DejaVu Sans. DejaVu Sans is embedded as a resource like Studio's other bundled fonts, and every story names its font. The SDK compiles in no outline font, only `font8x8` (`printer-core/render.rs:12`, `printer-core/render/runs.rs:187`), and DejaVu reaches the printer only as an embedded resource (`sources/fonts/bundled-fonts.ts:16-17`, `:124`). Today's text with `fontResource: null`, as in `integrations/google-sheets/example-label.json:60`, prints in the bitmap face, and thermal output must stay byte-identical for the bitmap face (plan 3.2, decided 2026-12-21), so converted labels need a way to name that face. **Confirmed by the product owner (2026-12-20):** a new text box embeds DejaVu Sans, so the canvas, PDF and print match; only converted v5 labels use `bitmap-8x8`. A font is never named without its file: picking a family Studio cannot load asks for the file or keeps the current font, and `applyFamily` (`sources/fonts/fonts.ts:139-142`) goes. |
| W8 | Constraint kinds | **Decided (agent review, 2026-12-20).** Changed: keep `preserveAspect` and `zone`, and drop `minWidth` and `minHeight` as well as `inside-media`. Only aspect and zone have behaviour: the canvas keeps the ratio on resize (`ui/canvas/interaction.svelte.ts:241`) and zones place elements (`core/geometry/zones.ts:39-41`, `ui/components/Inspector.svelte:52-60`), while `min-size`, like `inside-media`, appears only in the type and the decoder's list (`model/model.ts:85`, `engine/editor-metadata.ts:473`), and the SDK has neither (`printer-core/document.rs:112-117`). |
| W9 | Type and value names | **Decided (agent review, 2026-12-20).** Yes, as proposed: use the v5 names `qr-code`, `upc-a`, `data` and `humanReadable`. The SDK model already uses them (`printer-core/document.rs:220-235`, `:335`), as do the Sheets templates, and the editor's names exist only to be translated (`engine/sdk-document.ts:293-295`, `:504-516`); the rename touches about 68 lines in 20 editor and PWA files, in the change that replaces `model/model.ts` with types generated from the one schema (plan 3.1). |
| W10 | Must a document have an output profile? | **Decided (agent review, 2026-12-20).** Yes, as proposed: at least one. Home creates a `pdf` profile (sRGB, no DPI) for a blank design, and a `thermal` profile (mono, the form's DPI, and the printer model when the size came from a printer's stock) for a label. Blank designs carry no printer settings (`pwa/home/StudioHome.svelte:17`) and export instead of printing (`docs/mb-studio-ui-port-plan.md:45`), which is what `pdf` means; today v4 forces a placeholder DPI on them (`pwa/App.svelte:289`), and a `pdf` profile needs none. **Confirmed by the product owner (2026-12-20):** the v5 converter gives every converted document a thermal profile from its DPI and printer settings, without guessing; a converted blank design can add a `pdf` profile by hand. **Extended by the U1 to U6 review (2026-12-21, S10 of the E1 stories' Appendix C.3):** a new label sheet design gets a `label-sheet` profile. |
| W11 | Where does the cut path come from (workflow D)? | **Decided.** Both: elements painted with a `cut` spot swatch, as in the sticker fixture, and otherwise the page trim when a cut profile finds no such element. |
| W12 | Guides | **Decided (agent review, 2026-12-20).** Yes, as proposed: manual guides are saved on their page, in micrometres. Snapping guides stay view state. Today manual guides are not saved anywhere: they live in `ViewState.manualGuides` (`ui/store.svelte.ts:41`), the saved preferences keep the grid, rulers and snapping but no guides (`preferences.ts:10-20`, `pwa/App.svelte:121`), `mb-studio:view` only remembers Home or the editor (`viewKey` in `pwa/app/routes.svelte.ts:29`), and opening another design keeps the old guides (`ui/store.svelte.ts:118-123`) although their positions belong to the page they were placed on. |
| W13 | Records in the document | **Decided (agent review, 2026-12-20).** Changed: records are saved with the design whenever it holds them, and the schema has no 1,000 cap. Today a design's records go into every save and autosave (`engine/editor-metadata.ts:146`, `pwa/app/document-session.svelte.ts:25`, `:86-93`); only a data working copy asks (`pwa/App.svelte:72-78`, `:629-630`) and a Drive library save confirms (`pwa/integrations/google-drive/session.svelte.ts:252-263`), which stay app behaviour. The 1,000 limit counts labels per job, not stored rows (`output/print/quantities.ts:3`, `pwa/integrations/google-sheets/inventory.ts:88`, plan 10.6 X3). |
| W14 | Extensions | **Decided (agent review, 2026-12-20).** Yes, document level only and namespaced as in v5, and the `makersbrain` namespace is now reserved, so v5 keys cannot ride along. In v6 nothing writes an extension: the editor's three keys (`engine/sdk-document.ts:356-361`) become fields, the profile's `raster` and `rasterHint`, and the SDK's `makersbrain:legacy-v3` (`printer-core/importer.rs:60`) goes with the v3 import (D6). What remains is keeping other programs' keys (`engine/sdk-document.ts:549-555`), and even per-element data such as `makersbrain.render:images` sat at document level (`printer-core/render.rs:477`), so no element-level form is needed. **Confirmed by the product owner (2026-12-20):** the `makersbrain` namespace stays reserved; Studio data is always a schema field. |

Not in v6.0: master pages, named paragraph and character styles, tables,
form fields and signatures (E8), CMYK or ICC-tagged images (images are
treated as sRGB), embedded ICC profiles (bundled names only), duplex (D5)
and wide-gamut colours.

## After the workshop

1. Done on 2026-12-20: an agent review decided W6 to W10 and W12 to W14
   from the code, and the schema and fixtures follow. The product owner
   confirmed the follow-ups the same day. The editor work they imply
   (DejaVu Sans embedded for new text, no font without its file, saved
   guides, Home's profiles) belongs to phase 3 of the plan, and the
   thermal profile for converted documents to the v5 converter.
2. Done on 2026-12-21: story E1-01 applied the review changes S1 to S8 of
   the E1 stories' Appendix C, with the decisions on their questions 2 to 4
   and 11, and the schema is no longer a draft.
3. Done on 2026-12-21: story E1-03 moved the schema and fixtures from
   mb-studio into this repository, where CI validates them.
4. Generate the Rust and TypeScript types from the schema (plan 3.2).
5. Done on 2026-12-21: story E1-05 wrote the rule checks above and the
   document limits as `model::validate`.
6. Write the one-time v5 converter (D6).
7. Done on 2026-12-23: the schema follows S9 to S13 of the E1 stories'
   Appendix C.3 and C.4. Two bounds change: `printer.density` is 1 to 8, as
   `protocol::plan` of mb-printer-core accepts (S11), and a data field key,
   a derived column's name and `quantityField` may have 1,024 characters,
   as the editor's table headers do (S13). The descriptions of
   `colour.spots` (S9), `outputs` (S10) and `colour.icc` (S12) change.
