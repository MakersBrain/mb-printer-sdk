<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# convert-v5

The one-time converter of v5 label documents to Studio v6 documents (stories
E1-11 to E1-18 in mb-studio's `docs/stories/e1-v6-schema.md`). Not published;
it moves to mb-studio-sdk in phase 2 and is deleted once E3 has converted the
team's files. Its rules are the rows of Appendix C there, each implemented
by the story the row names.

## Status

E1-12 added the command, the canonical read, the document header (rows H1 to
H5), the canonical form (H6) and the report. E1-13 added the editor state's
decoder and `EditorView`, the file as the editor reads it (rows H7 and H8).
E1-14 added the page, the elements and their geometry (rows M1 to M10, M13 to
M15 and M19, and the element and zone ids of M18). E1-15 added the paints,
resources and extensions (rows M11, M12, M16 to M18, M20 and O7), E1-16 the
stories, the fonts and the bitmap face (rows T1 to T9), and E1-17 the thermal
output profile and the data (rows O1 to O6 and D1 to D4). Every area is
mapped, and E1-18 finished the converter: it checks every document it makes
with `model::validate` and refuses the file when the document fails (see
"The output is valid v6" below), and its output for every corpus file is
committed and checked byte for byte (see "Golden outputs"). The list of
areas not yet mapped (`UNMAPPED`) and the command's warning while it was not
empty are gone.

A converted file passes the whole `model::validate`, the schema and the
rules, with nothing invented to make it.

## Running it

```sh
cargo run -p convert-v5 -- <input.mbs.json> -o <output.mbs.json> \
    [--report <report.json>] [--converted-at <date-time>]
cargo run -p convert-v5 -- <input-folder> -o <output-folder> [--converted-at <date-time>]
```

Given a folder, it converts every `*.mbs.json` file directly in it (not in
subfolders), in byte order of their names, and writes `<name>.mbs.json` and
`<name>.report.json` into the output folder, which it creates. A refused
file is reported on stderr and the others are still converted. The exit
status is 0 when every file converted, 1 when one was refused or could not be
read or written, and 2 for a wrong command line, including an output that
would overwrite the input, or the output and the report the same file,
however the paths are spelled. The command line is read with `std::env`
alone; the tool adds no dependency.

Existing outputs are overwritten without asking. A folder run writes nothing
for a file it refuses, so the output folder keeps what an earlier run wrote
for that file; the exit status 1 and the message on stderr flag it.

It runs offline and never reads the clock: `tests/no_clock.rs` fails when the
source names one or the crate depends on a time crate, and `tests/cli.rs`
runs the command twice, more than a second apart, under different time zones
and locales, and compares every byte.

## Reading a v5 file

The file is read as the SDK reads it, with `mb_printer_core::Document::from_json`
and `validate`. Before that, its `version` must be the number 5; otherwise it
is refused with a message that names what it found: `version 4`, `version 6`
(adding that its format is `makersbrain.studio` for a v6 document),
`no version`, or a value that is not a number. A file that is not JSON, that
mb-printer-core cannot read, or that its `validate` refuses is refused with
its reason.

Every number is also read exactly (see below), into an ordered JSON tree,
`json::Json`, that the editor state and the extensions are read from.

## The editor state and the view (H7, H8)

The editor state, `extensions["makersbrain.editor:state"]`, is decoded by
`src/editor_state.rs`, a port of mb-studio's `decodeEditorMetadata`
(`packages/studio-editor/src/engine/editor-metadata.ts:267-480`, with the
helpers in `core/document-settings.ts:52-98` and `core/resources.ts:41-45`).
`EditorView::read` in `src/editor_view.rs` then ports `fromSdkDocument`
(`engine/sdk-document.ts:414-608`): it gives the document the editor reads
from the file, every number in millimetres as an `f64`, with the visibility
and locking each element saves, a shape the SDK cannot draw restored from its
saved `fallback`, and `makersbrain.render:images` and
`makersbrain.render:dither` read into images and the print dither. A value
the editor saved wins only while the file still prints it the same way
(`lossless`, `sdk-document.ts:392-397`); a file changed by another program
keeps its own value. `convert_v5::editor_view(bytes)` returns the view with
the report.

`EditorView` serialises with serde to the editor's own JSON, so
`tests/editor_view.rs` compares it with each corpus file's `.editor.json`:
for all 18 files they are the same, path values bit for bit and every other
number within 1e-9 mm (all 2214 numbers are in fact exact). The id and times
the editor invents for a file without them stay absent. The view also
carries `print_dither`, the dither the editor prints with (`mergeDither` of
the saved render dither and the images' preferred dither,
`sdk-document.ts:223-229` and `635-638`, then read as the SDK's
`options_for_document` reads it), which `tests/editor_view.rs` checks against
`fixtures/expected/`, and `print_dither_extension`, the merged extension
itself, for E1-15 and E1-17.

A state that is not an object is ignored, as the editor ignores it, with the
notice `editor_state.ignored` (row H7):

> The editor state (extension makersbrain.editor:state) is a string, not an
> object; it is ignored, as the editor ignores it.

The message names the JSON type found (null, a boolean, a number, a string or
an array), nothing of the value. In an object, a field the decoder refuses is
dropped on its own, so the file reads exactly as without it, and a number out
of range is clamped, each as the editor does, with one
`editor_state.field_invalid` notice naming the field (row H8, which E1-13
proposes for Appendix C), on the element the field belongs to:

> The editor state's elements["cover"].fit is not valid; it is ignored, as
> the editor ignores it.
>
> The editor state's elements["on-path"].opacity is out of range (0 to 1); it
> is read as the nearest value in range, as the editor reads it.

`tests/editor_state.rs` checks each case the editor's decoder handles. They
were also read with the editor's own `fromSdkDocument`, bundled from
mb-studio's source, which gave the same document except where the port keeps
less, as the module documentation of `editor_state` lists: a key no editor
type has is not kept, a saved `fallback` must be complete, and a field the
editor accepts only through `String()`, such as a `lengthMode` of
`["fixed"]`, is refused (an image's `fit` keeps the editor's reading). An
editor id that is the empty string is read; the editor refuses to open such
a file, and the converter derives an id for it (H1).

Only what the editor goes on to use is reported. It decodes every entry of
`elements`, `resourceNames` and `resourceOrigins` but reads an entry only
for an element or resource of the file with that id, so an entry for any
other id is not reported. It reads a `fallback` only for an SVG element: on
any other element, a fallback the editor's own check refuses is reported as
ignored, and nothing the port's stricter check finds is reported. A field of
the file that is `null`, which mb-printer-core reads as no value, is still a
field the file has, so the editor's saved value for it goes, as `lossless`
decides (`null !== undefined`).

The stricter check of `fallback` leaves one risk: files saved by older
Studio versions may carry fallbacks that the editor opened but this check
refuses, and such an element would convert as its SVG drawing rather than
as an editable shape. Before E3 converts the team's files, run the converter
over all of them and look for `editor_state.field_invalid` notices whose
path ends in `.fallback` or names a field inside one.

## The header (H1 to H5)

- `id`: the editor id when it matches the v6 id pattern
  `^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$`. Otherwise, or without one, `v5-`
  followed by the first 32 hexadecimal digits, lower case, of the SHA-256 of
  the file's bytes as read (35 characters, inside the pattern), with the
  notice `document.id_derived`. Its message says that a Sheets template
  referring to the document must be picked again: to the old id, or, for a
  file without one, to the random id the editor invented each time it opened
  the file.
- `title`: `name`, cut to its first 256 characters (code points, as the
  schema's `maxLength` counts them), with `document.title_cut` when cut. A v5
  name is never empty: `Document::validate` refuses that.
- `createdAt` and `modifiedAt`: the editor's values when they are RFC 3339
  date-times as the schema's `format: date-time` reads them
  (`mb_studio_render::model::is_date_time`, the check `validate` itself
  uses); otherwise the `--converted-at` time, with one
  `document.time_assumed` per field. A file that needs a time is refused
  when `--converted-at` is not given, and the message says so. The converter
  never invents a time, as the editor does when it opens such a file. Of the
  corpus, `product-label` and `sdk-v5-text` have no editor state.
- `format: makersbrain.studio` and `version: 6`; no `display`, which means
  millimetres, the unit the editor always shows.

## Pages, geometry and groups (M1 to M10, M13 to M15, M19)

`src/pages.rs` writes one page, `page-1`, from the `EditorView`, with the
editor's own arithmetic: lengths from millimetres to micrometres half away
from zero (the editor's `mm`), so a length the file holds comes back
exactly; rotations to millidegrees and opacities to permille with
`Math.round`.

- M1 to M5, the page: `size` is the media's. A round label has
  `trim: {shape: round}`; other media have no trim, and continuous media
  settings are the output profile's (E1-17). `bleed`, `safeArea`,
  `background` (a solid colour) and `paperColor` come from the editor's media
  layout; a paper colour `sdkColour` cannot read is left out with
  `colour.unparsed`. Zones keep their bounds and `cloneOf`; v6 zones have no
  name. Orientation and the coordinate system have no v6 field, and nothing
  is lost: the editor's elements are already where it draws them. A cut line
  shown (`showCutLine`) is view state, dropped with `view.dropped`; hidden is
  the editor's default, and nothing is reported.
- M6, paint order: `pages[0].elements` is flat, in a stable sort by `zIndex`,
  as the SDK and the editor paint. A group's children keep their place in
  paint order, wherever they are.
- M7, groups: `childIds` become `children`. A group without children is
  dropped with `group.empty_dropped`, and so is a group whose children are
  all dropped groups. Group boxes are computed from the children as the
  editor's `fitGroupsToChildren` does, deepest first and relative to the
  group's zone; v5 writes every group at 0, 0. One difference: the editor
  counts a child group without children as a box of 0 by 0 at its stale
  position (0, 0 in a v5 file), and such a group is dropped here, so it does
  not count. A group's opacity, visibility, locking and zone stay on the
  group: the schema says they apply to its children (S8).
- M8 and M9: `transform` in micrometres and millidegrees, and `opacity` in
  permille, 1000 when the file has none. v5 lengths have no limit; a
  position, size or bleed outside the schema's 100 m refuses the file
  (`Refusal::NotRepresentable`), as no other value prints the same.
- M10, constraints: `aspect` becomes `preserveAspect: true` and the first
  zone `zone`. `min-size` and `inside-media` are dropped (W8), one
  `constraint.dropped` per element naming both, and so is a zone the page
  does not have. The editor stops at the first zone named, even a missing
  one, and places the element relative to the page; when v6 then gives it a
  group's zone (S8), its position is moved into that zone, so it prints
  where it did.
- M13, shapes, paths and generators: polygon `sides`, star `points` and
  `innerRadius`, `rounded`, `randomAmount` and `randomSeed`, a rectangle's
  `cornerRadius`, a path's `commands` exactly as the editor holds them (each
  value bit for bit), `fillRule`, `outlinedText` and the spiral, 3D box and
  dip pen generators, in their v6 units. Each value is rounded half away from
  zero. Polygon and star values are clamped to what the editor draws and
  prints (`shapeVertices`, used by the canvas and by thermal printing): 3 to
  24 sides or points, `rounded` and `randomAmount` 0 to 450 permille, a
  star's `innerRadius` 100 to 900; the seed is written as `>>> 0` makes it
  (whole, wrapped modulo 2^32), 1 when there is none, as v6 has no default.
  Generator values, whose drawing is the path's commands (W5), are clamped
  to the schema's range. Each change is reported with `generator.clamped`,
  the code of M13. A polygon or star without `sides`, or a star without
  `innerRadius`, gets what the editor draws it with: 6 sides, 5 points,
  0.45. A one-point 3D box keeps both vanishing points, as the editor does.
  A path without commands, which the editor never makes, refuses the file.
- Decorative lengths that the drawing bounds anyway, a rectangle's
  `cornerRadius` (drawn at most half the shorter side, and kept as it is
  inside the schema) and dip pen widths, are clamped to the schema's range;
  positions, sizes and code data that v6 cannot hold refuse the file.
- M14 and M15: barcodes keep `data` and their symbology (`upc-a` for UPC-A)
  and always write `humanReadable`, whose v5 default differs; QR codes keep
  `data`, `errorCorrection`, `fitToBox` and `quietZone`. v6 holds a quiet
  zone of at most 16 modules: above, it is 16 with `qr.quiet_zone_clamped`.
  The SDK printed an unfitted code with 16 anyway; the editor printed a
  fitted code with the whole quiet zone, so it now prints larger in its
  box. The editor's inspector and imports never set more than 16. Data
  longer than the schema's 4096 characters refuses the file
  (`Refusal::NotRepresentable`): a shorter code prints something else.
- M19: `name` is the editor's, cut to 256 characters with
  `element.name_cut`, and left out for an element without an editor entry,
  for which the editor shows its v5 type, a default rather than a name
  anyone gave it. `visible` and `locked` are the
  element's own, not the values with its groups' applied that v5 writes.

An element or zone id that does not match the v6 id pattern is replaced here,
in every reference to it, with `id.replaced`: `v5-` and the first 32
hexadecimal digits of the SHA-256 of the id, then `-2`, `-3` if that is
taken. This is the id part of M18 (E1-15), done here because the generated
v6 types cannot hold such an id.

Fields of later stories are left to them, and where the schema requires
one, the element gets the least that invents nothing: a text frame shows the
story with its own id, which E1-16 writes, and keeps `overflow` and
`verticalAlign` (T7); an image or SVG names its resource by the file's
SHA-256 (M16) and an image keeps its `fit`. Fills, strokes, barcode and QR
colours, a 3D box's `faceFills`, and an image's `crop` and `rasterHint` are
E1-15's (`paints`, below), which `pages` calls for each element; an outlined
text's `font` is E1-16's, from the font resource the converter's `Placement`
records for the element (see below).
`tests/pages.rs` has an assertion for every row, on the corpus where it has
the case and on an edited corpus file where it does not.

## Paints, resources and extensions (M11, M12, M16 to M18, M20, O7)

`src/paints.rs` paints each element as v5 printed it: the thermal output is
the truth, and the editor's print input (`<name>.thermal-input.json`) shows
what it sent. The editor prints a shape one of two ways (`printsAsSvg`,
`thermal-svg.ts:13-23`), and the paints follow the way it took:

- A drawn shape (any polygon, star or path, and a rectangle, ellipse,
  triangle or line with a pattern, a gradient of two or more stops, a dash,
  rounded corners or a cap other than butt) is printed as an SVG that resvg
  rasterises with the editor's own CSS colours. Its paints are read as resvg
  read them, with svgtypes at the version resvg uses (0.15), and keep their
  alpha (W4): fill `fillColor`, black without one, none for `none`; stroke
  `strokeColor`, black without one, none for `none` or a width of 0 without
  a colour. So `lightgray` or `hsl(0, 0%, 90%)`, which `sdkColour` does not
  read, are the colours resvg printed. A colour svgtypes cannot read is
  black in a fill, a gradient stop or a face, and leaves a stroke out, as
  usvg 0.45 does (`parser/style.rs:127-150`, `parser/paint_server.rs:275-300`);
  a line, which v6 always strokes, gets a transparent stroke instead. Each is
  `colour.unparsed`. A `url()` names nothing in the drawing and paints its
  fallback, if any; `currentColor` is black; exactly `inherit` is black in a
  fill and nothing in a stroke, and a padded ` inherit` is nothing in both,
  as usvg resolves only the exact value (`parser/svgtree/parse.rs:429`).
- A native shape is printed by the SDK from the fields `sdkColour` gives it,
  which drop the alpha, so its paints are opaque. A filled shape is filled
  with the colour, or black when `sdkColour` cannot read it (the SDK's
  default), and outlined only when it has a stroke colour `sdkColour` reads
  (`render.rs:928-935`). The canvas strokes a filled shape without one in
  black and shows the alpha; the converter follows the print. Each colour
  `sdkColour` cannot read is `colour.unparsed`.

A gradient's stops are permille offsets, made non-decreasing as SVG reads
them, with the stop's opacity multiplied into its colour's alpha; a linear
gradient keeps its angle in millidegrees, less whole turns. More than 32
stops refuses the file (`Refusal::NotRepresentable`). A pattern keeps its
kind, colours and scale (clamped to 0.5 to 20, as the drawing clamps it, in
permille). A gradient or pattern that never painted, on a shape that is not
filled or a gradient beside the pattern that fills the shape, is dropped
with `paint.unused_dropped`, which E1-15 proposes for row M11; settings no
paint has (a gradient of fewer than two stops, a radial gradient's angle, an
unfilled shape's `fillColor`) are dropped without one. A stroke keeps the
editor's dash, cap and join, but a native rectangle's join is `miter`: the
SDK outlines it as a band with square outer corners (`rect`,
`render.rs:1370-1385`), so it prints the same. A native ellipse or triangle
keeps the editor's join, which the SDK's outline did not follow either. A 3D
box keeps the face fills the box drew, `none` as transparent, and a solid
stroke, as the drawing stroked its faces without a dash
(`thermal-svg.ts:51-55`); missing entries are unfilled faces. The opacity of
a shape printed as a drawing, a 3D box with face fills among them, is
written as the editor holds it (E1-14), though the print path left it out of
the element it sent (`sdk-document.ts:233-236`), and a 3D box's face paths
were drawn without it; the stories record this as a P14 print change, which
E4 re-baselines. Barcode and QR colours are the file's hex, in lower case
(M20); v5 validation refuses any other colour there, so `colour.unparsed`
cannot occur for them.

An image's crop is in permille of the source image, as the editor shows it
(Q4); v5 printed it as pixels (`crop_source`, `render.rs:1278-1294`). When the
two show other pixels of the image, as for any crop of an image wider or
higher than 1000 pixels or one past its pixels, the crop is kept with
`image.crop_output_changes`. `rasterHint.invert` is the image's inversion.
v5 printed the whole label with one dither, the view's `print_dither`, which
E1-17 keeps in the output profile: an image's own dither is kept as
`rasterHint` only when it is that one (O7), and is otherwise dropped with
`image.dither_unused`.

Resources are keyed by the SHA-256 of their bytes (W6), with the media type,
length, name and origin the editor kept and the data as standard base64
(M17). They are the file's resources the editor holds (not the drawings it
printed shapes with, which are native again) and its state's fonts. A font
of the state is the bytes the state holds, which the editor printed and
saved (`sdk-document.ts:215` and `:597-599`), decoded as the SDK decodes a
resource, or the file's bytes for that id when the state's do not decode;
E1-16 names the font by the same hash. Its media type is the state's, or
the file's when v6 cannot hold the state's. Resources with the same bytes
are one, with the name and origin of the first and `resource.merged`. An
origin key loses its account part first, as the editor saves it
(`portableOrigin`, `core/resources.ts:13-20`); an origin whose source v6
does not know, or whose key is still longer than 512 characters, is dropped
with `resource.origin_dropped`. A name longer than 256 characters is cut to
its first 256 code points with `resource.name_cut`, which E1-15 proposes for
row M17.

A v6 resource has no id, so no resource id needs replacing (M18); extension
keys pass the same `namespace:name` pattern in v5 validation. Other programs'
extensions are kept as they are. The editor's three keys
(`makersbrain.editor:state`, `makersbrain.render:dither`,
`makersbrain.render:images`) are mapped and dropped without a notice; any
other key in the `makersbrain` namespace, which v6 reserves, is dropped with
`extension.dropped`.

`tests/paints.rs` has an assertion for every row, on the corpus where it has
the case and on an edited corpus file where it does not, and checks every
native shape, barcode and QR code of the corpus against the thermal input.

## The output profile and data (O1 to O6, D1 to D4)

`src/output.rs` gives every converted file one output profile and, when the
editor has a template, its data, both read from the `EditorView`.

- O1: one profile, id `thermal`, `kind: thermal`, `colour.space: mono`.
  `defaultOutput` is left out, which means the first and only profile. The
  generated types write `colour.spots` with its default, `process`.
- O2: `dpi` is the v5 `media.dpi`. A DPI outside v6's 72 to 2,400 refuses the
  file (`Refusal::NotRepresentable`). `media.printableBounds`, in
  micrometres, is written only when it differs from the page (x and y 0 and
  the page's size); in the corpus only `media-rectangle` has it.
- O3: continuous media, which the page holds as a rectangle (M2), get
  `media.continuous` from the settings the editor prints with: the editor
  state's `continuousSettings`, or without them the editor's
  `defaultContinuousSettings` (a fixed length of the media height, margins
  of 2 mm, a length per record). `lengthMode`, `fixedLength`,
  `leadingMargin`, `trailingMargin`, `minLength` and `maxLength` (from the
  preferred minimum and maximum) and `batchLength`, lengths in micrometres
  half away from zero, a positive length under half a micrometre written
  as 1. A fixed length of 0 is left out in fit-content mode, where nothing
  uses it; in fixed mode it refuses the file, as does a preferred minimum
  above the maximum: the editor refuses to print both, and v6 cannot hold
  them. Settings saved for media that are not continuous are not written.
- O4: `raster` is the dither the editor prints with, `EditorView::print_dither`
  (`mergeDither` of `makersbrain.render:dither` and the preferred image
  dither, as the SDK reads it), with the algorithm and the threshold both
  written. A file with neither gets `auto` and 128, as the editor prints it,
  where the SDK alone would print `Threshold(128)` (`render.rs:42`):
  `product-label` is such a file, and its `editor` thermal record says
  `Auto`. `tests/output.rs` checks every corpus file's raster against its
  `editor` thermal record. Image dithers are E1-15's (O7), which compares
  them with the same `print_dither`.
- O5: registration marks shown become `marks.registration: generic`. A
  thermal output draws no marks (S5); only SVG export ever drew them.
- O6: no `printer`, as the file holds no printer model or density, so
  neither is guessed; the catalogue check of E1-08
  (`unknown_catalogue_ids`) has nothing to report on any output. v5 has no
  density field at all, neither in the file (the v5 schema's root is closed)
  nor in the editor state, so no v5 density can reach `printer.density`,
  whose maximum is 8 since S11, and a density another program left in the
  editor state is ignored with the state's other unknown fields.

The profile's name is `Thermal <width> × <height> mm, <dpi> dpi`, for
example `Thermal 50 × 30 mm, 203 dpi`, English copy (D7) and the only text
the converter writes that users see. The width and height are the page's,
in millimetres as JavaScript's `String(number)` writes them, so a size that
is not whole millimetres keeps every digit it has: `Thermal 63.5 × 33.9 mm,
203 dpi` for `sdk-v5-text`, `63.25` for 63,250 micrometres. That is how the
editor writes a label size in its library, its source details and the Sheets
review (`${media.width} × ${media.height} mm`); the status bar's one decimal
is not used, as it gives different sizes the same name. For continuous media
the height is the page's, the design height, whatever the length mode.

The data come from the template as the editor reads it (`fromSdkDocument`):
the file's `fields` and their labels over the saved template's, and the
derived columns that v5 flattened into the fields and records taken out
again, as `restoreTemplate` does.

- D1: `data.fields`, in order, each with the editor's label when it has one.
  A key listed twice is written once, where it first appears; labels and
  record values are keyed by the key, so nothing is lost. A label longer
  than v6's 256 characters (code points) keeps its first 256, with
  `data.label_cut`: labels never print, and the editor shows them only in
  its quantity review. The label of a derived column is not written, as v6
  derived columns have no label; when it differs from the column's name,
  which v5 writes as the label of a column without one, its loss is
  reported with `data.label_dropped` (the `template` corpus file's
  "Caption" for `caption`).
- D2: `data.derived`, in order.
- D3: `data.quantityField` and `data.records`, the records without the
  derived values v5 flattened in.
- D4: `data.previewRecord` is `currentRecord` as the editor's print path
  reads it, at least 0 and at most the last record; the editor never saves
  another value.

A file without a template has no `data`. A template value v6 cannot hold
refuses the file, with indices and lengths in the message and never the
value: more than 512 fields, a key or derived name that is empty or longer
than 1,024 characters, an empty expression or one longer than 4,096, a
derived name used twice, a quantity field that names no field and no
derived column (another program changed the fields), or a record value
longer than 65,536 characters. None of these can be cut or dropped without
changing the data the label prints.

Derived expressions, like texts and barcode and QR data, are checked by
`model::validate` at the end (rule 8 of `studio-v6.md`: both template
evaluators must accept every expression); one that fails refuses the file
with `Refusal::InvalidV6` (see "The output is valid v6"). No corpus file has
one.

`tests/output.rs` has an assertion for every row, on the corpus and on
edited corpus files for the cases it does not have.

## Text and fonts (T1 to T9)

`src/text.rs` gives each text frame its story and the document a font for
each face its text prints in. It reads the `EditorView` and writes what the
editor's print path sends to the SDK (`toThermalDocument`,
`sdk-document.ts:240-257`), the document behind the `editor` thermal record:
`tests/text.rs` checks every text element of the corpus against
`<name>.thermal-input.json`, its text, runs, faces, sizes, colours, styles,
spacing, alignment and line height (40 frames, 16 runs).

- T1: a story with the frame's v6 id, shown by that frame alone (no
  `frames`), in the frames' paint order.
- T2: the element's text and the editor's runs, normalised as
  `normalizeRuns` does (`core/text/text-runs.ts:96-142`): runs that join to
  the text, none empty, each setting only what differs from the element,
  neighbours of one style merged, none when none sets anything. One v6 run
  for each, so a story has runs exactly when the editor printed runs.
- T3, T4 and T9, the faces: the editor prints an element in `textFontId`
  and a run in `runFontId` (`core/document-settings.ts:18-50`), a font
  resource or `null`, which the SDK prints in its built-in 8x8 bitmap face.
  The bitmap face is the font `bitmap-8x8`, family `Built-in 8x8`, weight
  400, `source: {builtin: bitmap-8x8}`, whatever family the editor showed.
  When the editor showed another family than `sans-serif`, its own name for
  the built-in face (new text, and runs whose `fontResource` is `null`), the
  frame gets `font.bitmap`:

  > Text of this frame has no font resource, so it prints in the SDK's
  > built-in 8x8 bitmap face, but the editor showed it in "DejaVu Sans"; it
  > gets the font bitmap-8x8, the face it prints in, which the editor will
  > show too.

  A font resource is a font whose `source.resource` is the SHA-256 of the
  bytes the editor state's `fonts` holds for it, which the editor printed and
  saved (`sdk-document.ts:215` and `:597-599`), whatever the state's `sha256`
  or the file says; when the state has no bytes that decode, it is the
  SHA-256 the v5 file gives it. E1-15 writes `resources` with the same
  bytes. Its id is the
  resource's id (or one made as for ids outside the v6 pattern). Its family,
  weight and style are those of the editor state's `fonts` entry, or else
  those the font file gives: the `name` table's typographic family or
  family, `OS/2` weight and italic bit, `head` style bits without `OS/2`
  (`src/text/sfnt.rs`, which reads TrueType, OpenType, the first face of a
  collection, and WOFF and WOFF2 through `wuff`, the SDK's own decoder at the
  SDK's version). A family the file does not give is the resource's name
  without its extension, as the editor names a font file it imports
  (`formats/imports.ts:343`), or else its id. Fonts with the same bytes,
  family, weight and style are one font. The story's default font is the
  element's face; a run whose face differs names its own. The converter
  never adds a font file, DejaVu Sans included: the four known files come
  out with the bitmap face alone.
- T5: story defaults `size` and `letterSpacing` in micrometres, `color` as
  `sdkColour` writes it for the SDK, `italic`, `underline`; on a run, what
  it sets differently. Text colours are opaque `#rrggbb`: the alpha of an
  `rgba()` text or run colour is dropped, as the editor's print path drops
  it, so it never printed.
- T6: `align` and `lineHeight` always. `lineHeight` is the line height the
  editor shows and sends to direct and v5 local printing, in permille as
  `sdkDocument` writes it (`sdk-document.ts:83`, `:255`): the file's
  `lineHeightPermille`, else the editor state's `lineHeight`, else 1.2,
  times 1000, rounded half up as `Math.round` rounds. One outside the v6
  range, 100 to 10000, is refused. Cloud prints and local agents without
  document-v5 got the document downgraded to v4 without the field
  (`downgradeSdkDocument`, `sdk-document.ts:122-132`, `:160`), so they
  printed all text in the v4 stacked layout, because the downgrade drops
  the field from every element. Of the corpus, the five frames of
  `product-label` and `sdk-v5-text` have no line height in the file; they
  get 1200 and now print as direct printing printed them.
- T7: `overflow` and `verticalAlign` stay on the frame (written by `pages`).
- T8: a text path naming a path of the page becomes the frame's `path`, with
  the path's v6 id and the offset from percent to permille, half away from
  zero. A path naming anything else is dropped with `text_path.dropped`; an
  empty id names nothing, for the editor too, and is not reported:

  > The text path names "frame", which is a rectangle, not a path of the
  > page; it is dropped. The editor showed and exported this text straight,
  > as it shows text without a path, and thermal printing never set text on
  > a path.

  Thermal printing never set text on a path (`sdk-document.ts:250`), so a
  kept path changes what prints once a renderer draws it (P14).

An outlined text's `outlinedText.font` is the font of the resource that
`Placement` records for the path, made as above; it is left out when neither
the file nor the editor state holds that resource, as the path prints from
its commands anyway.

A text longer than a story holds (1,000,000 characters), or a size or letter
spacing beyond v6's 100 m, refuses the file (`Refusal::NotRepresentable`),
and so does a face whose bytes neither the file nor its editor state has,
which no file the SDK validates can reach.

## The output is valid v6

Last, `convert` writes the document in the canonical form and checks those
bytes with `mb_studio_render::model::validate` (story E1-05), the schema and
the rules, as a flat file with the default limits. When it fails, the file is
refused with `Refusal::InvalidV6` and nothing is written. The message lists
each error with its code, the v6 field as a JSON pointer of schema names and
indices, the index of the v5 element it is on when there is one (for a story,
the text frame that shows it), and the error's fixed sentence; never a value
of the file:

> the converted document is not a valid v6 document, so it is not written:
> document.data_expression at /stories/1/text (v5 element 1): A {{...}}
> expression does not parse.

Every value v6 cannot hold that the converter can see is refused earlier,
with `Refusal::NotRepresentable` and a reason, or changed with a notice; this
check is what is left. A v5 file reaches it in two ways:

- A template expression that v6 rule 8 refuses, in a text, a barcode or QR
  code's data, or a derived column: an unclosed `{{`, or a transform one of
  the two evaluators does not know (`{{price | bogus}}`). v5 printed such a
  text or code as typed only when the design had no records; with records it
  could not print any of them (`core/template/evaluate.ts` throws "unclosed
  expression" or "unknown transform", and `resolveRecord` throws when it
  prints), and its previews showed the error in place of a bad derived
  column. A v6 text that prints the braces with a record, such as
  `{{|default:{{}}`, which prints `{{`, prints itself unsubstituted without
  one, so no v6 text prints as v5 did both with and without records, and
  dropping or changing the text would change the label. The file is
  refused: open it in today's Studio, close or remove the braces, save, and
  convert it again.
  `tests/output.rs` checks both cases on edited corpus files, and barcode and
  QR data, which E1-14 left unchecked, the same way.
- A document larger than the 16 MiB a flat file may be
  (`document.too_large`), which only large images or fonts can make. `validate`
  stops at that, so the document is checked again as a package's
  `document.json`, without the resources' `dataBase64`, and every other
  error is listed too. The message says that a flat `.mbs.json` may be at
  most 16 MiB, that the converter writes flat files only, and that E3 writes
  such a document as a `.mbs` package.

`tests/support/mod.rs` (`assert_valid`) still checks every output of the
tests from outside, on the bytes as written.

## Golden outputs

`fixtures/expected/<name>.mbs.json` and `<name>.report.json` are what the
command writes for every corpus file:

```sh
cargo run -p convert-v5 -- tools/convert-v5/fixtures/v5 -o <folder> \
    --converted-at 2026-12-21T12:00:00Z
```

`tests/golden.rs` runs that twice, and fails unless both runs and the
committed files are the same bytes, naming the first line that differs and
the `diff -u` command that shows the rest. It also checks that every golden
document passes `model::validate` in the canonical form, that no output holds
a marker such as `convert-v5.unmapped-paint` or another placeholder, and the
exact notices of the four known files (below). After an intended change to
the converter or the corpus, rewrite the goldens, with the copies in
`fixtures/v6/converted/`, with

```sh
UPDATE_CONVERTED=1 cargo test -p convert-v5 --test golden
```

and review the diff: every changed byte is a change to what E3 writes.

The reports of the four known files list every step that loses or
interprets something:

- `atelier-products` and `example-label`, the two Sheets templates: one
  `font.bitmap` for each text, 3 and 4 (elements 1 to 3 and 1 to 4), as the
  editor showed them in DejaVu Sans and they printed in the bitmap face.
  Nothing else: they show no cut line, so no view state is dropped
  (`view.dropped`), and their ids, times, data, QR codes and dither map
  without loss.
- `product-label` and `sdk-v5-text`, which have no editor state:
  `document.id_derived` (`v5-ee2236027210eaa83227a4cd6ab5ce05` and
  `v5-9d6165846154cd0b54435510ad5ff43b`) and two `document.time_assumed`
  for `createdAt` and `modifiedAt`.

Four changes have no notice, by the rows that decide them:

- T6 (question 3): the texts of `product-label` and `sdk-v5-text` get the
  line height 1200 that the editor sent to direct printing, where cloud
  prints had the v4 layout.
- P14: the fitted QR code of `atelier-products`, which v5 printed through
  the editor's SVG drawing, is a `qr-code` that E4 draws.
- O4: `product-label` and `sdk-v5-text`, which have no dither setting, get
  the `auto` dither the editor printed them with, where the SDK reading the
  saved file alone used `Threshold(128)`.
- M5: `orientation` and `coordinateSystem` are dropped from all four, as
  nothing reads them: the elements are already where the editor drew them.

## The canonical form (H6)

The document is serialised from the generated types into a
`serde_json::Value` and written out by `src/canonical.rs`, which defines the
form; E3's TypeScript writer must produce the same bytes. Keys are sorted by
code point at every level (`serde_json`'s map is a `BTreeMap` while its
`preserve_order` feature is off, which `tests/canonical.rs` checks), with a
two-space indent, LF line ends, a final newline, and UTF-8 without escaping
non-ASCII. That is `JSON.stringify(value, null, 2) + "\n"` over keys sorted by
code point, including numbers: the floating-point numbers of path commands
are written as ECMAScript writes them (`1`, not `1.0`; `0.000001`, not
`1e-6`; `1e+21`), because `serde_json` writes `1.0`, `-0.0`, `1e-6` and
`1e+16` where `JSON.stringify` does not. Its digits are `serde_json`'s (Ryu),
which break ties to even as ECMAScript does; Rust's own float formatting
rounds them up. A Node.js run over three million random numbers, the five
valid v6 fixtures and the converted corpus found no byte that differs. The
one difference left for E3: JavaScript's default sort compares UTF-16 code
units, so E3 sorts keys with a code point comparison.

The report is written in the same form.

### Reading numbers exactly

`serde_json` reads decimals without its `float_roundtrip` feature, which the
workspace leaves off (see the root `Cargo.toml`), and then reads some of
them one unit in the last place away from the exact number, the number
JavaScript reads: 21.9% of random fractions in [0, 1) whose shortest form
has 17 digits, about one in ten over all random fractions in [0, 1). The
corpus has them: 47 of the path values of `shapes-drawn.mbs.json`, for
example `0.44636330497794835`, which `serde_json` reads as
`0.4463633049779483`. Written back out, such a value would end in a
different digit than the file holds, and E3's writer, reading the same file
in JavaScript, would write different bytes.

So the converter reads the file a second time with its own parser,
`src/json.rs`, which checks each number against the JSON grammar and reads
its text with `str::parse::<f64>`, which is correctly rounded. `serde_json`
only unescapes its strings. `tests/exact_read.rs` checks that `serde_json`
misreads exactly those 47 numbers, each by one unit in the last place, and
that the exact read gives each the value JavaScript reads, which writes
back as the file's own digits.

Neither `serde_json` feature is turned on. `float_roundtrip` would change how
every crate built with the converter parses numbers, and feature unification
makes that differ between a workspace build, a `-p` build and the wasm32
build. `raw_value` is not harmless either: with it, `serde_json::Value`
reads an object whose first key is `$serde_json::private::RawValue` as the
JSON text in that key's string (`value/de.rs`, `visit_map`), so a v5
extension holding that key would parse differently in mb-printer-core when
built in the workspace. The converter's
own parser needs no feature and no new dependency; `Cargo.lock` and the
licence inventory are unchanged.

## The report

```json
{
  "notices": [
    {
      "code": "document.id_derived",
      "message": "The file has no editor id; the id is v5-..., from the SHA-256 of ..."
    },
    {
      "code": "group.empty_dropped",
      "element": 4,
      "message": "...",
      "page": 0
    }
  ]
}
```

`Report` and `Notice` in `src/report.rs` are the Rust type, with serde. Each
notice has a stable `code`, the index of the v6 `page` and of the `element`
in the v5 file's `elements` array, both left out for a notice about the
whole document, and an English `message`. Notices are in document order:
the document's first, then each page's own, then its elements' by index, and
notices about the same place in the order the converter made them. A file
with nothing to report has `{"notices": []}`. `NoticeCode` lists the 18 codes
of Appendix C, each with its row, `editor_state.ignored` (H7) among them,
`editor_state.field_invalid`, which E1-13 proposes as row H8,
`qr.quiet_zone_clamped`, which E1-14 proposes for row M15,
`data.label_cut` and `data.label_dropped`, which E1-17 adds to row D1, and
`paint.unused_dropped` and `resource.name_cut`, which E1-15 adds to rows M11
and M17.

A message may quote a short value that the conversion changed or refused,
such as an id or a time that does not fit v6, written as a JSON string and
cut to 64 characters, because the person reviewing the conversion needs it
to find and judge the change. It never quotes text, names, titles, field
values or resource bytes; for those it gives counts and indices. The rule of
`model::validate`'s errors, no document data at all, is for wire errors that
leave the device; the report is written next to the converted file for the
team reviewing its own files (D6), and the converter sends it nowhere.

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

The crate, the synthetic corpus, its records and goldens, `editorDrawings`
included, are deleted with the converter once E3 has converted the team's
files (D6). Only the four known files stay: their converted documents,
reports and thermal records are copied to the repository's
`fixtures/v6/converted/`, whose README says what they are and how E4 checks
printing against their `editor` records. mb-studio's
`docs/v6-schema/README.md` holds the runbook E3 follows to convert them and
the team's own Drive files.
