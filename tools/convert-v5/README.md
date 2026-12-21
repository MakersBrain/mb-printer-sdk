<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# convert-v5

The one-time converter of v5 label documents to Studio v6 documents (stories
E1-11 to E1-18 in mb-studio's `docs/stories/e1-v6-schema.md`). Not published;
it moves to mb-studio-sdk in phase 2 and is deleted once E3 has converted the
team's files. E1-12 adds the converter itself.

## The v5 corpus

`fixtures/v5/` holds the files the converter is tested on. They are written
by mb-studio's `tools/convert-v5-corpus` with the editor's own code, and must
not be edited here: change the script there, run

```sh
npm run generate:v5-corpus -- --out ../mb-printer-sdk/tools/convert-v5/fixtures/v5
```

in mb-studio and commit the result here. mb-studio's CI
(`npm run check:v5-corpus`) regenerates the corpus and fails when this copy,
at the commit mb-studio pins, differs. For each corpus file `<name>`:

- `<name>.mbs.json`, the v5 file: a synthetic document saved by the editor,
  or one of the four known v5 files copied as it is (`atelier-products`,
  `example-label`, `product-label`, `sdk-v5-text`);
- `<name>.editor.json`, the document the editor reads back from it, without
  the id and times the editor invents for a file that has none;
- `<name>.thermal-input.json`, the document the editor sends to the SDK to
  print it.

## Thermal records

`fixtures/expected/<name>.thermal.json` records what today's renderer prints
for each corpus file, so that E4 can check that converted labels print the
same dots. `tests/thermal_records.rs` renders each file with
`render::options_for_document` and `render::render` and records the dither
used and the raster's width, height, black dots and SHA-256 (packed eight dots
to a byte, most significant bit first):

- `editor`, the render of `<name>.thermal-input.json`: what users print today,
  and the baseline E4 compares against;
- `saved`, the render of `<name>.mbs.json` as the SDK alone reads it, for
  information. A file without `makersbrain.render:dither` prints with `Auto`
  through the editor and with `Threshold(128)` from the saved file, and a QR
  code with `fitToBox` prints as the editor's SVG drawing only through the
  editor;
- `editorDrawings`, the elements that print through an SVG drawing the editor
  made, which E4 draws natively: shapes the SDK cannot draw (`drawnIn: saved
  file and print`) and fitted QR codes (`drawnIn: print only`).

For a templated file (one with `fields`: the four known files and
`template`) both renders are of the unsubstituted design, placeholders such as
`{{reference}}` included. That is not what users print once there is data:
printing materialises the current record first (mb-studio's `output/output-preparation.ts:97-106`, used
by the editor's print action), and Sheets templates print one label per row
(`output/sheets/job.ts:19`). These records are a renderer-parity baseline for
the same input; they do not cover record substitution.

A label the renderer refuses records the error instead: `image-crop-small`,
whose crop lies past the image's pixels, fails today with `canvas is too
large`.

The test compares the records with today's renders. After an intended change
to the corpus or the renderer, rewrite them with

```sh
UPDATE_THERMAL_RECORDS=1 cargo test -p convert-v5
```

## Lifetime

The crate, the synthetic corpus and its records, `editorDrawings` included,
are deleted with the converter once E3 has converted the team's files (D6).
Only the four known files stay: E1-18 copies their converted outputs and
thermal records to `fixtures/v6/converted/`.
