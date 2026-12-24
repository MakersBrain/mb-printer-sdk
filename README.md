<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Makers' Brain printer SDK

Deterministic Rust foundations for `.mb-label.json` v4 documents and thermal
printer protocol execution. The workspace has seven crates with one-way
dependency flow from contracts and portable domain logic toward platform
integration:

- `mb-printer-core` owns printer models, BLE profiles, the page boundary
  (head fitting and planning from pages) and protocol plans.
- `mb-printer-executor` owns the runtime-independent asynchronous transport
  contract and the single plan executor.
- `mb-printer-native` supplies Tokio-native BLE, TCP, USB, serial, and file
  transports plus an optional native-only blocking facade.
- `mb-printer-wasm` bridges JavaScript transports into that same Rust executor;
  its TypeScript adapters contain browser I/O only.
- `mb-printer-agent-proto` owns the versioned protobuf contract and its
  fail-closed request validation.
- `mb-printer-agent` is the native policy boundary that resolves published
  printers and delegates authorized operations to native transports.
- `mb-studio-render` holds the v6 Studio document model and, behind its `v5`
  and `import-pdf` features, the v5 document code the editor prints today:
  documents, templates, rendering, exports, sheets, La Poste extraction and
  PDF import, moved from `mb-printer-core` by story E2-11. It depends on no
  other crate here, is not published, and moves to `mb-studio-sdk` in phase 2
  (see `docs/studio-sdk-names.md`); `mb-printer-wasm` takes the v5 code from
  it until story E2-22, behind its default feature `studio`.
- `mb-studio-wasm` is the Studio WebAssembly module, the npm package
  `@makersbrain/studio-sdk`: the Studio functions of `mb-printer-wasm`
  under the same names, over `mb-studio-render` alone (story E2-12). It is
  not published, and moves to `mb-studio-sdk` with `mb-studio-render`. Its schema is
  [`schema/studio-v6.schema.json`](schema/studio-v6.schema.json), described in
  [`schema/studio-v6.md`](schema/studio-v6.md), with fixtures in
  [`fixtures/v6/`](fixtures/v6/). Its Rust types are generated from the schema
  by `tools/generate-types`
  (`cargo run --manifest-path tools/generate-types/Cargo.toml`), a build tool
  that is not published either. It is a Cargo workspace of its own with its
  own `Cargo.lock`, excluded from this one, so its typify dependencies change
  nothing in the crates the SDK ships; `THIRD_PARTY_LICENSES.md` lists them
  apart. The `.mbs` package that carries a v6 document is described in
  [`schema/studio-package.md`](schema/studio-package.md), with fixtures in
  [`fixtures/package/`](fixtures/package/). The API that the Studio and
  printer WebAssembly modules will offer the editor, and what becomes of each
  function `mb-printer-wasm` exports today, is in
  [`docs/engine-api.md`](docs/engine-api.md). The one-time converter of v5
  label files to v6, [`tools/convert-v5`](tools/convert-v5/), is not
  published either and is deleted once the team's files are converted; the
  four known v5 labels it converted stay in
  [`fixtures/v6/converted/`](fixtures/v6/converted/).

`mb-printer-core` has no dependency on an async runtime or platform transport.
Both native and WebAssembly adapters depend on the shared executor; the executor
depends only on portable core plans. The agent depends on the protocol contract,
core policy types, and native integration layer.

Async execution is canonical. Applications own the Tokio runtime and call
`mb_printer_executor::execute(&plan, &mut transport).await`; the SDK never
creates a hidden or nested runtime. The optional blocking facade instead owns
one dedicated worker runtime. Cancellation never retries a write or a plan:
reconnect and retry decisions always belong to the caller.

Catalogue models own their BLE GATT profile. BLE uses the declared FF02
characteristic with write-without-response only; an FF03 notification
characteristic declared optional may be absent without making connection fail.
The hardware-qualified M110s profile requires FF03 and gates every write on its
credit notifications; flow-control frames are never exposed as status replies.

The portable rendering slice uses integer micrometre-to-dot conversion,
deterministic bilevel dithering, raster rotation/head fitting, shapes, bitmap
text, Code 128, Code 39, EAN-13, UPC-A and QR encoding, and byte-stable
one-page PNG/PDF export.

Browser and Node packages are generated reproducibly with
`scripts/build_wasm_packages.sh`; headless Chromium and Node runtime equivalence
tests exercise the resulting bindings. PDF normalization uses pure-Rust Hayro.
Embedded fonts and deterministic permissively licensed substitutes for PDF's 14
required standard fonts are supported. Non-embedded CJK fonts remain unsupported
and must be embedded by the PDF producer. Encrypted or
password-protected PDFs are unsupported and return a distinct error.

```sh
cargo test --workspace
```

Licensed under AGPL-3.0-or-later. Protocol compatibility behavior is derived
from the frozen Python implementation and the documented Phomymo reference at
commit `1f58d3f0e7f941b9143277cda828380149e56855`.

Physical qualification is tracked by the machine-readable
[`fixtures/hardware/matrix.json`](fixtures/hardware/matrix.json) contract. The
three historical successful prints remain provisional until complete signed
reports satisfy the bundled schema; synthetic tests never claim hardware
acceptance.
