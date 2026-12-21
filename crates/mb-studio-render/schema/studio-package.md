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
  accepts. `label-thermal.mbs` and `leaflet-a5.mbs` are the flat fixtures
  `fixtures/v6/valid/label-thermal.json` and `leaflet-a5.json` as packages,
  written as P19 says, so `document.json` is the flat file without its
  `dataBase64` lines and each resource is in `resources/<sha256>`. The others
  add what a reader must tolerate: entries it ignores
  (`unknown-entries.mbs`), a package another zip tool re-saved with deflate,
  data descriptors, extra fields and a directory entry
  (`resaved-with-deflate.mbs`), and a `meta.json` and a thumbnail it ignores
  (`meta-and-thumbnail-ignored.mbs`).
- [fixtures/package/invalid/](../fixtures/package/invalid/): one package for
  each refusal, each the thermal label package with one change, named after
  what it breaks. The entry names and contents the fixtures invent contain
  `USERDATA-7f3a`, and the test asserts that no error or notice repeats it.
- `crates/mb-studio-render/tests/package_contract.rs` holds the reference
  reader (`tests/package_support/reader.rs`), which applies every rule below
  in the reading order below. It is the oracle: another reader conforms when,
  for every fixture and every case the test builds, it returns the same
  result: for a valid package the same notices (code and `details`), for an
  invalid one the same code and `details`. The test's tables `VALID` and
  `INVALID` list the expected results, so E3's TypeScript reader can run the
  same table over the same files. The cases too large to commit (the limits,
  a lying declared size, broken structures) are built by the test, and a
  conforming reader's test builds them the same way.
- The test fails when a fixture has no row in a table, when a rule below or a
  code in the table of codes has no fixture or built case, or when the table
  of codes and the reader's codes or messages differ.
- `crates/mb-studio-render/examples/write_package_fixtures.rs` writes the
  fixtures, with fixed timestamps and its own deflate encoder, so the bytes
  depend on nothing but the code and `fixtures/v6/valid/`. The test builds
  them again and fails when a committed fixture differs. After changing the
  generator or a flat fixture, run from the repository root:

  ```sh
  cargo run -p mb-studio-render --example write_package_fixtures
  ```

  The crate reads its own copy in `crates/mb-studio-render/fixtures/package/`,
  and CI fails when the copies differ.

## Layout

| Entry | Required | Compression | Contents |
| --- | --- | --- | --- |
| `mimetype` | yes, first | stored | `application/vnd.makersbrain.studio+zip`, no newline |
| `document.json` | yes | writer's choice | the v6 document, without `dataBase64` |
| `meta.json` | written always, read optionally | writer's choice | writer, schema version, times |
| `thumbnail.png` | no | stored | a preview for Drive and file managers |
| `resources/<sha256>` | one per document resource | stored | the resource's bytes |

Nothing else is defined. A reader ignores any other entry (P16).

## Rules

### P1. The zip container

A package is a zip file as the PKWARE APPNOTE describes it, within the subset
that P2 to P9 leave. The end-of-central-directory record is the signature
`PK\5\6` at the offset where its comment length reaches exactly the end of the
file; a reader searches for it from the end, over at most the last
22 + 65,535 bytes. The central directory lies inside the file before that
record and holds exactly the number of entries the record declares, with
nothing left over. Every entry's local header lies where the central directory
says, before the central directory, and its data ends before the central
directory. No two entries overlap, counting from the start of the local header
to the end of the data. A deflate stream that cannot be inflated is also
malformed. Anything else: `package.malformed`. Bytes between entries, data
descriptors and an archive comment are allowed. The central directory is the
authority for every entry's sizes, CRC-32 and offset; a reader uses the local
header only to find the data and for P9.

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

Names are compared as bytes. A name is refused when it is empty, starts with
`/`, or contains `\`, `:` (drive letters and URL schemes), a NUL byte, or `..`
anywhere: `package.unsafe_name`. No defined name contains any of them, so the
rule costs nothing and needs no path normalisation.

### P7. No symbolic links

An entry made on Unix (the high byte of "version made by" is 3) whose file
type, bits 12 to 15 of the upper 16 bits of the external attributes, is
`0o12` (`S_IFLNK`) is refused: `package.symlink`.

### P8. Unique names

No two entries have the same name, byte for byte: `package.duplicate_name`.
Zip libraries usually keep one entry per name, so which copy they read is not
defined.

### P9. Local headers agree with the central directory

Each entry's local header has the same name and the same compression method as
its central-directory entry: `package.local_header_mismatch`. A reader that
reads the local header and one that reads the central directory then see the
same entry.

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
inflating, because declared sizes can lie: see P11.

### P11. Entry data: sizes and CRC-32

A stored entry's compressed and uncompressed sizes are equal; otherwise
`package.size_mismatch`, found from the central directory. When a reader
reads an entry, it inflates at most one byte more than the declared
uncompressed size and stops there. Data that grows past the declared size, or
ends before it, is refused: `package.size_mismatch`. Since P10 holds the
declared size to 100 times the compressed size, this bound is the ratio check
while inflating: a declared size that lies cannot make a reader inflate more
than 100 bytes for each compressed byte. The CRC-32 of the data equals the
central directory's: `package.crc_mismatch`. The size is checked before the
CRC. A reader reads only the entries it needs (see the reading order), so
these refusals come only from `mimetype`, `document.json` and the resources
the document names; for `meta.json` and `thumbnail.png` they make the reader
ignore the entry.

### P12. `mimetype`

The first entry of the central directory is named `mimetype`, its local
header is at offset 0, it is stored, it has no extra field in either header,
general-purpose flag bit 3 (data descriptor) is clear, and its data is exactly
the 38 bytes `application/vnd.makersbrain.studio+zip`. So, as in EPUB and ODF,
the name is at offset 30 and the type at offset 38 of every package. A package
without a `mimetype` entry, or with one that breaks any of this:
`package.mimetype`.

### P13. `document.json`

The package has an entry named `document.json`: `package.missing_document`.
It is UTF-8 JSON without a byte-order mark, a v6 document that passes validation for a package, that is
`model::validate(json, Container::Package, &DocumentLimits)` of
`mb-studio-render` (story E1-05), which checks the schema and rules 1 to 9 of
[studio-v6.md](studio-v6.md). Otherwise: `package.document_invalid`. Until
E1-05 lands, the reference reader checks the schema only, with the Rust
`jsonschema` crate 0.33 (`validate_document_json` in the reader); E1-05
replaces that function's body. Its size is capped by P10. A reader may pass
the validation's own errors on after this one.

### P14. No `dataBase64` in a package

No resource in `document.json`'s `resources` has `dataBase64`, because a
package keeps the bytes in `resources/<sha256>` (rule 7 of
[studio-v6.md](studio-v6.md)). The reader checks this on the parsed JSON
before validating, so the code does not depend on the order of the validation
rules: `package.data_base64`, with `details.item` the resource's index.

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
unreadable under P11, not JSON, without the generator's name and version as
strings, or when `schemaVersion`, `createdAt` or `modifiedAt` differs from
`document.json`. It never refuses the package.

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
  read with HTTP range requests and is never recompressed, and may deflate
  `document.json` and `meta.json`, which are text and always read whole;
- produces a package that the reference reader accepts with no notice.

`check_writer_rules` in the reference reader checks this, and the test runs
it on `label-thermal.mbs` and `leaflet-a5.mbs`.

## Reading order

A reader applies the rules in this order and reports the first refusal. The
order makes the code of a package that breaks several rules the same for
every reader.

1. The file: P10's package size.
2. The end record: P1 (found, then the central directory inside the file,
   checked after the next three), P3, P2, P10's entry count.
3. The central directory: P1's structure for all entries first, then each
   entry in order, with the first failing check of the first failing entry
   reported: P2 (its disk), P3 (its sizes and offset), P4, P5, P6, P7, P8,
   P11 (stored sizes), P10 (its size cap, then its ratio).
4. P10's total of declared uncompressed sizes.
5. The local headers, each entry in order: P1 (signature, then data before the
   central directory), then P9. Then P1's overlap check.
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
no `details`, except a deflate stream that cannot be inflated, which names its
entry. Nothing else is reported: no entry name, path, size or byte of the
package.

| Code | Kind | Rules | Message |
| --- | --- | --- | --- |
| `package.too_large` | refusal | P10 | The package is larger than 500 MB. |
| `package.malformed` | refusal | P1 | The package is not a readable zip file. |
| `package.zip64` | refusal | P3 | The package uses ZIP64, which Studio packages never need. |
| `package.multiple_disks` | refusal | P2 | The package is split across several disks. |
| `package.too_many_entries` | refusal | P10 | The package has more than 1,004 entries. |
| `package.encrypted` | refusal | P4 | The package has an encrypted entry. |
| `package.compression_method` | refusal | P5 | An entry uses a compression method other than stored or deflate. |
| `package.unsafe_name` | refusal | P6 | An entry name is absolute or could reach outside the package. |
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
