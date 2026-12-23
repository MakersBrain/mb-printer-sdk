<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->

# Studio package (`.mbs`)

The native Studio file is a zip package with the media type
`application/vnd.makersbrain.studio+zip` and the extension `.mbs`, as section
5.1 of the mb-studio
[universal editor plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/universal-editor-plan.md#51-native-file-a-zip-package)
proposes. This file is its contract: what a writer writes, and what every
reader accepts, refuses and ignores, so that the editor (E3), a Drive
thumbnail service and the renderer agree on every file. Story E1-07 of the
[E1 stories](https://github.com/MakersBrain/mb-studio/blob/main/docs/stories/e1-v6-schema.md)
wrote it, with the answers to their question 8 decided on 2026-12-21. Like the
v6 schema ([studio-v6.md](studio-v6.md)), no Studio release uses it yet, so it
may change in a minor version until epic E3 ships (see `VERSIONING.md`), and it
moves to `mb-studio-sdk` in phase 2.

The words "must" and "may" are used as in RFC 2119. Sizes in KiB and MiB are
powers of 1,024; 500 MB is 500,000,000 bytes.

## How to check a reader

- [fixtures/package/valid/](../fixtures/package/valid/): packages every reader
  accepts, with the notices it reports. `label-thermal.mbs` and
  `leaflet-a5.mbs` are the flat fixtures `fixtures/v6/valid/label-thermal.json`
  and `leaflet-a5.json` as packages, written as P19 says, so `document.json` is
  the flat file without its `dataBase64` lines and each resource is in
  `resources/<sha256>`. The others are the thermal label package with what a
  reader must tolerate: entries it ignores, a package another zip tool
  re-saved with deflate, data descriptors, extra fields and a directory entry
  (`resaved-with-deflate.mbs`), an archive comment, JSON that other parsers
  read differently, and `meta.json` and thumbnails it ignores.
- [fixtures/package/invalid/](../fixtures/package/invalid/): one package for
  each way to break each refusal, each the thermal label package with one
  change, named after what it breaks. The entry names and contents the
  fixtures invent contain `USERDATA-7f3a`, and the test asserts that no error
  or notice repeats it.
- `crates/mb-studio-render/tests/package_contract.rs` holds the reference
  reader (`tests/package_support/reader.rs`), which applies every rule below
  in the reading order below and never panics. It is the oracle: another
  reader conforms when, for every fixture and every built case, it returns the
  same result: for a valid package the same notices (code and `details`), for
  an invalid one the same code and `details`. The test's tables `VALID` and
  `INVALID` list the expected results, so E3's TypeScript reader can run the
  same tables over the same files. Every package the reference reader accepts
  is also opened with the `zip` crate, which must see the same entries,
  offsets, sizes and bytes. Three valid fixtures,
  `ignored-entries-not-inflated.mbs`, `meta-and-thumbnail-crc.mbs` and
  `ratio-at-limit.mbs`, fail generic zip testers such as `unzip -t` and
  `7z t` by design: they hold entries whose data is corrupt or does not match
  its CRC-32, which a package reader never inflates or only reports as a
  notice.
- Seven cases are too large to commit. "Cases built by the test" below gives
  a recipe for each, so a reader's test can build them without a zip writer
  of its own.
- The test fails when a fixture has no row in a table, when a rule below or a
  code in the table of codes has no fixture or built case, or when the table
  of codes or of built cases and the test differ.
- `crates/mb-studio-render/examples/write_package_fixtures.rs` writes the
  fixtures, with fixed timestamps and its own deflate encoder, so the bytes
  depend on nothing but the code and `fixtures/v6/valid/`. The test builds
  them again and fails when a committed fixture differs, or when one copy of
  the fixtures reaches 200 KiB. After changing the generator or a flat
  fixture, run from the repository root:

  ```sh
  cargo run -p mb-studio-render --example write_package_fixtures
  ```

  The crate reads its own copy in `crates/mb-studio-render/fixtures/package/`,
  and CI fails when the copies differ. `.gitattributes` marks `*.mbs` as
  binary, so no line-ending conversion changes them.

## Layout

| Entry | Required | Compression | Contents |
| --- | --- | --- | --- |
| `mimetype` | yes, first | stored | `application/vnd.makersbrain.studio+zip`, no newline |
| `document.json` | yes | writer's choice (P19) | the v6 document, without `dataBase64` |
| `meta.json` | written always, read optionally | writer's choice (P19) | writer, schema version, times |
| `thumbnail.png` | no | stored | a preview for Drive and file managers |
| `resources/<sha256>` | one per document resource | stored | the resource's bytes |

Nothing else is defined. A reader ignores any other entry (P16).

## Rules

### P1. The zip container

A package is a zip file as the PKWARE APPNOTE describes it, within the subset
that P2 to P9 leave. Anything below that does not hold: `package.malformed`.

- The end-of-central-directory record is the signature `PK\5\6` at the
  offset where its comment length reaches exactly the end of the file. A
  reader searches for it from the end, over at most the last 22 + 65,535
  bytes, and takes the first it finds, even inside a comment. So nothing may
  follow the record and its comment. The comment itself is allowed and
  ignored.
- The central directory ends exactly where the end record starts and holds
  exactly the number of entries the record declares, with nothing left over.
- Every entry's local header lies where the central directory says, and its
  data, and its data descriptor if it has one (P9), end before the central
  directory.
- The entries follow each other with no byte between them, and the last one
  ends where the central directory starts, so nothing is hidden from a reader
  that reads the local headers in order. They do not overlap. An entry spans
  from its local header to the end of its data descriptor or data. What lies
  before the first entry is for P12.
- A deflate stream is readable, reaches its final block within the
  compressed bytes and uses all of them (P11).

The central directory is the authority for every entry's sizes, CRC-32 and
offset.

### P2. One disk

The disk numbers in the end record are 0, the entry count of this disk equals
the total, and every entry starts on disk 0. Otherwise:
`package.multiple_disks`.

### P3. No ZIP64

No Studio package needs ZIP64 (P10 keeps every size and count far below its
thresholds), so a ZIP64 end-record locator before the end record, a field of
the end record at its maximum (`0xFFFF` or `0xFFFFFFFF`), or an entry with a
size or offset of `0xFFFFFFFF` is refused: `package.zip64`.

### P4. No encryption

An entry with general-purpose flag bit 0 (encrypted) or bit 6 (strong
encryption) set, or with compression method 99 (AES), is refused:
`package.encrypted`.

### P5. Stored or deflate

Every entry uses compression method 0 (stored) or 8 (deflate). Readers accept
both for every entry, because another zip tool may re-save a package with
deflate; P12 and P19 restrict what a writer uses. Any other method:
`package.compression_method`.

### P6. Safe entry names

An entry's name is the name bytes of its header, compared byte for byte, and
nothing else changes it. A name is refused when it is empty, starts with
`/`, or contains `\`, `:` (drive letters and URL schemes), a NUL byte, or `..`
anywhere: `package.unsafe_name`. No defined name contains any of them, so the
rule costs nothing and needs no path normalisation. A name that is not UTF-8,
or one such as `./notes.txt`, is no defined name and is ignored (P16).

Some zip libraries replace the name with the one in an Info-ZIP Unicode Path
extra field (ID `0x7075`: a version byte, the CRC-32 of the header name, then
a name). An entry with such a field, in either header, whose name differs
from the header name is refused: `package.unsafe_name`. A record shorter than
5 bytes, too short for the version and the CRC-32, counts as giving a
different name. An extra field is a
run of records (ID, length, data, little-endian); a record that runs past the
end of the field ends the walk.

### P7. No symbolic links

An entry made on Unix (the high byte of "version made by" is 3) whose file
type, bits 12 to 15 of the upper 16 bits of the external attributes, is
`0o12` (`S_IFLNK`) is refused: `package.symlink`.

### P8. Unique names

No two entries have the same name, byte for byte (P6):
`package.duplicate_name`. Zip libraries usually keep one entry per name, so
which copy they read is not defined.

### P9. Local headers agree with the central directory

Each entry's local header has the same name, the same compression method and
the same general-purpose flag bits 0, 3 and 6 as its central-directory entry.
When bit 3 is clear, the local header's CRC-32 and sizes equal the central
directory's. When bit 3 is set, the local header's CRC-32 and sizes are not
read; a data descriptor follows the data, an optional signature `PK\7\8` then
the CRC-32 and the compressed and uncompressed sizes, four bytes each, and
those equal the central directory's. When the four bytes after the data are
`PK\7\8`, they are always read as the signature, so a descriptor without one
whose CRC-32 happens to equal that value is read one way only. Otherwise:
`package.local_header_mismatch`. A reader that reads the local headers and
one that reads the central directory then see the same entries. A Unicode
Path extra field in the local header is P6.

### P10. Limits

From the plan's X3 and X6, and checked before anything is inflated:

| Limit | Value | Refusal |
| --- | --- | --- |
| package size | 500,000,000 bytes | `package.too_large` |
| entries in the central directory | 1,004 (1,000 resources and the four fixed entries) | `package.too_many_entries` |
| `document.json`, declared uncompressed size | 16 MiB (16,777,216 bytes) | `package.entry_too_large` |
| an entry named `resources/` and 64 lowercase hex digits, declared uncompressed size | 50 MiB (52,428,800 bytes), the schema's `byteLength` maximum | `package.entry_too_large` |
| declared uncompressed sizes of all entries | 500,000,000 bytes in total | `package.total_too_large` |
| compression ratio of each entry | uncompressed size at most 100 times the compressed size | `package.compression_ratio` |

Every entry of the central directory counts toward the entry count and the
total, and has its ratio checked, the entries a reader ignores included.
`meta.json` and `thumbnail.png` have caps too (P17, P18), but exceeding them
only makes the reader ignore the entry. The ratio is checked again while
inflating, because declared sizes can lie: see P11. A package that another
tool re-saved with strong compression can exceed the ratio, for example a
large document of repeated elements, and is then refused; X6 accepts that.
Studio's own writer never exceeds it (P19).

### P11. Entry data: sizes and CRC-32

A stored entry's compressed and uncompressed sizes are equal; otherwise
`package.size_mismatch`, found from the central directory. When a reader
reads an entry, it takes the compressed bytes the central directory declares
and, for deflate:

1. inflates them, never producing more than the declared uncompressed size
   plus one byte; whatever would come after that byte is never examined;
2. refuses data that grows past the declared size: `package.size_mismatch`;
3. refuses a stream it cannot decode, one whose compressed bytes run out
   before its final block, and one that ends before the last compressed byte:
   `package.malformed`;
4. refuses data that ends before the declared size: `package.size_mismatch`.

Then, for both methods, the CRC-32 of the data equals the central
directory's: `package.crc_mismatch`. All of these carry the entry's index.
Since P10 holds the declared size to 100 times the compressed size, the bound
in step 1 is the ratio check while inflating: a declared size that lies
cannot make a reader inflate more than 100 bytes for each compressed byte.

A reader reads only the entries it needs (see the reading order), so these
refusals come only from `mimetype`, `document.json` and the resources the
document names; for `meta.json` and `thumbnail.png` they make the reader
ignore the entry, and other entries are never read.

### P12. `mimetype`

The first entry of the central directory is named `mimetype`, its local
header is at offset 0, it is stored, it has no extra field in either header,
general-purpose flag bit 3 (data descriptor) is clear, and its data is exactly
the 38 bytes `application/vnd.makersbrain.studio+zip`. So, as in EPUB and ODF,
the name is at offset 30 and the type at offset 38 of every package. A package
without a `mimetype` entry, or with one that breaks any of this, or with
bytes before its first local header: `package.mimetype`.

### P13. `document.json`

The package has an entry named `document.json`: `package.missing_document`.
Its bytes are JSON as I-JSON (RFC 7493) restricts it, read like this by
every reader:

- UTF-8 without a byte-order mark, decoded strictly: a byte sequence that is
  not UTF-8 is refused, not replaced;
- no escaped lone surrogate (`"\udc00"`);
- every number finite (`1e400` is refused, not read as infinity);
- a number with no fractional part is an integer (`6.0` is `6`), and every
  integer lies within -(2^53 - 1) to 2^53 - 1. "No fractional part" is about
  the number's value as an IEEE 754 double, not its text:
  `9007199254740992.5` reads as the double 9007199254740992, which is
  integral and outside that range, so it is refused;
- a member name that appears twice in an object keeps its last value, as
  JavaScript's `JSON.parse` does.

This reading is `model::parse_document_json` of `mb-studio-render`, and
`model::MAX_SAFE_INTEGER` is the bound.

The value read that way is a v6 document that passes validation for a
package. Validating `document.json` is `model::validate`'s job, not this
contract's: `model::validate(json, Container::Package, &DocumentLimits)`
decides, which checks the document limits, the schema and the rules of
[studio-v6.md](studio-v6.md). Anything it refuses:
`package.document_invalid`. The reference reader (`validate_document_json`)
calls its second half, `model::validate_value`, on the value above, not the
raw text, after the P14 check; a reader in another language agrees with it
by validating as `model::validate` does, which the v6 fixtures in
`fixtures/v6/` pin down. Its size is capped by P10, at
`model::MAX_DOCUMENT_BYTES`. A reader may pass the validation's own errors
on after this one.

### P14. No `dataBase64` in a package

No resource in `document.json`'s `resources` has a `dataBase64` member, with
any value, `null` included, because a package keeps the bytes in
`resources/<sha256>` (rule 7 of [studio-v6.md](studio-v6.md)). The reader
checks this on the value P13 reads, before validating, so the code does not
depend on the order of the validation rules: `package.data_base64`, with
`details.item` the resource's index.

### P15. `resources/<sha256>`

For each resource of `document.json`, in the document's order, the package
has an entry named `resources/` followed by the resource's `sha256`, 64
lowercase hex digits, with no extension: `package.missing_resource`. Its
declared uncompressed size is the resource's `byteLength`:
`package.resource_length`. Its bytes hash (SHA-256) to its name:
`package.resource_hash`. Each of these carries `details.item`, the resource's
index in `document.json`'s `resources`. A reader that loads resources lazily
reports these refusals when it reads the resource; the reference reader reads
them all when it opens the package, and a reader under test does the same.

### P16. Undefined entries and unreferenced resources

An entry whose name the layout does not define, including a directory entry
and a `resources/` name that is not 64 lowercase hex digits, is ignored and
reported as the notice `package.unknown_entry`. An entry named like a resource
that the document does not name is ignored and reported as
`package.unreferenced_resource`. Ignored entries are never inflated, so their
data and CRC-32 are not checked, and the next save drops them. They still
count toward the limits of P10, and P1 to P9 apply to them: an ignored entry
can still make a package refused.

### P17. `meta.json`

```json
{
  "generator": { "name": "MakersBrain Studio", "version": "1.0.0" },
  "schemaVersion": 6,
  "createdAt": "2026-12-20T10:00:00Z",
  "modifiedAt": "2026-12-20T10:00:00Z"
}
```

The writer's name and version, the document's `version`, and the
`createdAt` and `modifiedAt` of `document.json`, copied. Other members are
allowed and ignored. Writers always write it, so a file manager or a Drive
service can show the times without parsing the document; `document.json` is
the source. A reader that reads it ignores it, uses `document.json`, and
reports the notice `package.meta_ignored` when it is missing (without
`details`), larger than 64 KiB (65,536 bytes, then it is not inflated),
unreadable under P11, not JSON under the rules of P13, without the
generator's name and version as strings, or when `schemaVersion`,
`createdAt` or `modifiedAt` differs from the document's `version`,
`createdAt` or `modifiedAt`. Values are compared as JSON values read by P13:
numbers by value, so `6.0` equals `6`, and strings code point for code point,
with no Unicode normalisation. It never refuses the package.

### P18. `thumbnail.png`

Optional. A PNG (the eight-byte signature, then an `IHDR` chunk) whose width
and height are between 1 and 1,024 pixels, and whose entry is at most 512 KiB
(524,288 bytes). A reader that uses the thumbnail ignores one that breaks this,
or that is unreadable under P11, and reports the notice
`package.thumbnail_ignored`; one over 512 KiB is not inflated. It never
refuses the package. Writers store it, because PNG is already compressed.

### P19. Writers

A writer:

- writes the entries in this order: `mimetype`, `document.json`, `meta.json`,
  `thumbnail.png` if there is one, then one `resources/<sha256>` for each
  resource of the document, in hash order;
- writes no other entry, so a package it re-saves loses what P16 ignored;
- stores `mimetype`, `thumbnail.png` and every resource, so a resource can be
  read with HTTP range requests and is never recompressed;
- may deflate `document.json` and `meta.json`, which are text and always read
  whole, but stores an entry whose deflated form would be more than 100 times
  smaller than its data, so that its own packages never break P10's ratio (a
  pretty-printed batch document of 10,000 near-identical elements, indented
  by two spaces, deflates about 110 times with zlib at level 9);
- produces a package that the reference reader accepts with no notice.

`check_writer_rules` in the reference reader checks this, and the test runs
it on `label-thermal.mbs` and `leaflet-a5.mbs`.
`document-deflated-past-ratio.mbs` is what a writer that ignored the ratio
would write; the built case `a_document_stored_past_the_ratio_is_read` stores
the same document.

## Reading order

A reader applies the rules in this order and reports the first refusal. The
order makes the code of a package that breaks several rules the same for
every reader.

1. The file: P10's package size.
2. The end record: P1 (found), P3, P2, P10's entry count, then P1 (the
   central directory ends where the end record starts).
3. The central directory: P1's structure for all entries first, then each
   entry in order, with the first failing check of the first failing entry
   reported: P2 (its disk), P3 (its sizes and offset), P4, P5, P6 (its name,
   then its central Unicode Path field), P7, P8, P11 (stored sizes), P10 (its
   size cap, then its ratio).
4. P10's total of declared uncompressed sizes.
5. The local headers, each entry in order: P1 (signature and header inside,
   data before the central directory, then the data descriptor if bit 3 is
   set), P9 (name, method, flags, then CRC-32 and sizes), P6 (its local
   Unicode Path field). Then P1's check that the entries follow each other
   without gaps or overlaps up to the central directory.
6. P12, reading the `mimetype` data under P11.
7. P13 (present), reading `document.json` under P11, then P13 (JSON), P14,
   P13 (validation).
8. P15 for each resource of the document, in its order: present, length, then
   reading it under P11, then its hash.
9. The notices of P16, P17 and P18, which never refuse the package. A
   reader reports them sorted by `details.item` (a notice without `details`
   first), then by code.

Steps 1 to 5 inflate nothing. S7 of the plan picks the zip library for the
editor and checks these reads against Drive with HTTP range requests: the
central directory, then `document.json`, then each resource when it is needed.

## Cases built by the test

These are too large to commit. Each is a test of the same name in
`tests/package_contract.rs`. "The label" is
`fixtures/package/valid/label-thermal.mbs`, whose entries are `mimetype` (0),
`document.json` (1), `meta.json` (2), `thumbnail.png` (3) and the logo (4).
"Declared" means an entry with method 8 whose compressed bytes are any bytes
of the given length (never inflated) and whose central directory and local
header declare the given uncompressed size. Every entry is written without
extra fields or data descriptors.

| Case | Recipe | Result |
| --- | --- | --- |
| `case.package_size_limit` | 500,000,001 zero bytes; 500,000,000 zero bytes | `package.too_large`; `package.malformed` |
| `case.entry_count_limit` | the label plus empty stored entries `extra/0005` to `extra/1003` (1,004 entries); plus `extra/last` | 999 `package.unknown_entry` notices, items 5 to 1,003; `package.too_many_entries` |
| `case.resource_size_limit` | the label plus `resources/` and 64 `a`, declared 52,428,801 bytes, 16 compressed bytes; the label without thumbnail, its document naming one more resource of 52,428,800 bytes of `0x2E` (media type `application/octet-stream`), stored | `package.entry_too_large`, item 5; accepted |
| `case.document_size_limit` | the label with `document.json` declared 16,777,217 bytes, 16 compressed bytes | `package.entry_too_large`, item 1 |
| `case.total_uncompressed_limit` | the label plus `filler.bin`, declared so that all declared sizes total 500,000,000, with a hundredth of that (rounded up) in compressed bytes; the same with one more byte | `package.unknown_entry`, item 5; `package.total_too_large` |
| `case.meta_and_thumbnail_size_limits` | the label with `meta.json` stored and padded with spaces to 65,536 bytes, then 65,537; the label with a 100 by 100 PNG padded with zeros to 524,288 bytes, then 524,289 | accepted; `package.meta_ignored`, item 2; accepted; `package.thumbnail_ignored`, item 3 |
| `case.a_document_stored_past_the_ratio_is_read` | the label with `document.json` followed by 409,600 spaces, stored | accepted |

## Errors and notices

Refusals and notices use the safe wire error of section 8.2 of the
[architecture plan](https://github.com/MakersBrain/mb-studio/blob/main/docs/label-printing-editor-architecture-plan.md#82-errors):

```ts
interface SdkWireError {
  version: 1;
  code: string;
  message: string;
  details?: { item?: number; page?: number; action?: number; field?: string };
}
```

`message` is the fixed text below. `details.item` is the entry's index in the
central directory, except for `package.data_base64`, `package.missing_resource`,
`package.resource_length` and `package.resource_hash`, where it is the index in
`document.json`'s `resources` and `details.field` is `"resources"`. Refusals of
the whole package (steps 1, 2 and 4, P12, P13 and P1's structure checks) have
no `details`, except a deflate stream that cannot be read (P11), which names
its entry. Nothing else is reported: no entry name, path, size or byte of the
package.

| Code | Kind | Rules | Message |
| --- | --- | --- | --- |
| `package.too_large` | refusal | P10 | The package is larger than 500 MB. |
| `package.malformed` | refusal | P1, P11 | The package is not a readable zip file. |
| `package.zip64` | refusal | P3 | The package uses ZIP64, which Studio packages never need. |
| `package.multiple_disks` | refusal | P2 | The package is split across several disks. |
| `package.too_many_entries` | refusal | P10 | The package has more than 1,004 entries. |
| `package.encrypted` | refusal | P4 | The package has an encrypted entry. |
| `package.compression_method` | refusal | P5 | An entry uses a compression method other than stored or deflate. |
| `package.unsafe_name` | refusal | P6 | An entry name is absolute, could reach outside the package, or is changed by an extra field. |
| `package.symlink` | refusal | P7 | An entry is a symbolic link. |
| `package.duplicate_name` | refusal | P8 | Two entries have the same name. |
| `package.entry_too_large` | refusal | P10 | An entry is larger than its limit. |
| `package.compression_ratio` | refusal | P10 | An entry would inflate to more than 100 times its compressed size. |
| `package.total_too_large` | refusal | P10 | The entries inflate to more than 500 MB in total. |
| `package.local_header_mismatch` | refusal | P9 | A local header does not match the central directory. |
| `package.mimetype` | refusal | P12 | The package does not start with the Studio mimetype entry. |
| `package.missing_document` | refusal | P13 | The package has no document.json. |
| `package.document_invalid` | refusal | P13 | document.json is not a valid Studio v6 document. |
| `package.data_base64` | refusal | P14 | A resource in document.json carries dataBase64, which a package keeps in resources/. |
| `package.missing_resource` | refusal | P15 | A resource of the document has no entry in resources/. |
| `package.resource_length` | refusal | P15 | A resource entry's length is not the resource's byteLength. |
| `package.resource_hash` | refusal | P15 | A resource entry's bytes do not hash to its name. |
| `package.size_mismatch` | refusal | P11 | An entry's data is not the size the central directory declares. |
| `package.crc_mismatch` | refusal | P11 | An entry's data does not match its CRC-32. |
| `package.unknown_entry` | notice | P16 | An entry the package format does not define was ignored. |
| `package.unreferenced_resource` | notice | P16 | A resource entry the document does not name was ignored. |
| `package.meta_ignored` | notice | P17 | meta.json is missing, unreadable or disagrees with document.json, so document.json was used. |
| `package.thumbnail_ignored` | notice | P18 | thumbnail.png is not a PNG within the size limits and was ignored. |
