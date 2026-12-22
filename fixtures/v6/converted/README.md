<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Converted v5 labels

The four known v5 files of mb-studio (Appendix A of mb-studio's
`docs/stories/e1-v6-schema.md`), converted to v6 by `tools/convert-v5`
(story E1-18), with what each printed before the conversion. They are the
labels that E4 must keep printing as they did.

| Name | The v5 file in mb-studio | What it is |
| --- | --- | --- |
| `atelier-products` | `integrations/google-sheets/atelier-products.mbs.json` | Sheets template: three texts and a fitted QR code |
| `example-label` | `integrations/google-sheets/example-label.json` | Sheets example: four texts and a QR code |
| `product-label` | `tests/fixtures/product-label.mbs.json` | Browser-suite fixture: four texts, an image and a QR code, no editor state |
| `sdk-v5-text` | `packages/studio-editor/tests/fixtures/sdk-v5-text.mbs.json` | Unit fixture: one text, no editor state, another program's extension |

For each name:

- `<name>.mbs.json`: the converted document, a flat v6 file in the
  converter's canonical form. `crates/mb-studio-render/tests/converted.rs`
  checks that it passes the schema and `model::validate`.
- `<name>.report.json`: the converter's report of every value it dropped or
  interpreted. The two Sheets templates report one `font.bitmap` for each of
  their texts (3 and 4): the editor showed them in DejaVu Sans, but they
  have no font resource and printed in the SDK's built-in 8x8 bitmap face,
  which the converted documents name. `product-label` and `sdk-v5-text`,
  which have no editor state, report a derived id (`document.id_derived`)
  and the `--converted-at` time for `createdAt` and `modifiedAt`
  (`document.time_assumed`).
- `<name>.thermal.json`: the thermal record of the v5 file, made by
  `tools/convert-v5/tests/thermal_records.rs` with today's renderer:
  `editor`, the raster of the document the editor sends to print, which is
  what users print today; `saved`, the raster of the saved file as the SDK
  alone reads it, for information; and `editorDrawings`, the elements that
  print through an SVG the editor drew. Each raster is given by its dither,
  width, height, black dots and the SHA-256 of its dots packed eight to a
  byte, most significant bit first.

## Where they come from

The v5 inputs are `tools/convert-v5/fixtures/v5/<name>.mbs.json`, byte
copies of the mb-studio files made by mb-studio's `tools/convert-v5-corpus`.
The documents and reports are what the converter writes for them with
`--converted-at 2026-12-21T12:00:00Z`, which only `product-label` and
`sdk-v5-text` use; the thermal records are copies of
`tools/convert-v5/fixtures/expected/<name>.thermal.json`. While the converter
exists, `tools/convert-v5/tests/golden.rs` checks that every file here is
what it writes, and rewrites them with

```sh
UPDATE_CONVERTED=1 cargo test -p convert-v5 --test golden
```

`crates/mb-studio-render/fixtures/v6/converted/` is the crate's copy of this
folder, which CI keeps identical, like the rest of `fixtures/v6/`.

## After the converter

The converter, its corpus and `tools/convert-v5/fixtures/expected/` are
deleted once E3 has converted the team's files (decision D6). This folder
stays: it is the record of what the known labels became and of what they
printed before. Nothing regenerates it then. A schema change that these
documents no longer pass changes them by hand, in the same commit, like the
other fixtures; the thermal records never change, because they record v5.

## Printing them in E4

E4 checks printing against the `editor` records: rendering
`<name>.mbs.json` for its thermal output profile must give the `editor`
raster, the same width, height, black dots and SHA-256. The records are of
the unsubstituted design, with its `{{field}}` text as it is: all four files
have fields but no records, and a design printed with no record prints its
text unsubstituted (rule 8 of `schema/studio-v6.md`). They do not cover
printing a record. Three things to know:

- `atelier-products` has a fitted QR code (`fitToBox`) that v5 printed
  through the editor's SVG drawing (`editorDrawings`). E4 draws it natively,
  and must draw the same modules for the label to print the same dots.
- `product-label` and `sdk-v5-text` have no dither setting. The editor
  printed them with `Auto` and the SDK alone with `Threshold(128)`; the
  converted profiles have `raster: {dither: auto, threshold: 128}`, so the
  `editor` record is the reference, not `saved`.
- All the text prints in the bitmap face, which stays byte-identical
  (finding P14 of the E1 stories, decided on 2026-12-21); only outline-font
  text is re-baselined in E4, and none of these labels has any. The texts of
  `product-label` and `sdk-v5-text` have no line height in the v5 file and
  get 1200, the line height the editor sent to print.
