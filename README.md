<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Makers' Brain printer SDK

Deterministic Rust foundations for thermal printer protocol execution: the
printer catalogue, fitting rendered pages to the print head, protocol plans,
status, IPP, discovery and the transports that execute plans. The workspace
has six crates with one-way dependency flow from contracts and portable domain
logic toward platform integration:

- `mb-printer-core` owns printer models, BLE profiles, the page boundary
  (head fitting and planning from pages) and protocol plans.
- `mb-printer-executor` owns the runtime-independent asynchronous transport
  contract and the single plan executor.
- `mb-printer-native` supplies Tokio-native BLE, TCP, USB, serial, and file
  transports plus an optional native-only blocking facade.
- `mb-printer-wasm` bridges JavaScript transports into that same Rust executor
  and is the npm package `@makersbrain/printer-sdk`; its TypeScript adapters
  contain browser I/O only. Its API, and what became of each function it
  exported, is in [`docs/printer-client-api.md`](docs/printer-client-api.md).
- `mb-printer-agent-proto` owns the versioned protobuf contract and its
  fail-closed request validation.
- `mb-printer-agent` is the native policy boundary that resolves published
  printers and delegates authorized operations to native transports.

The label documents live in
[mb-studio-sdk](https://github.com/MakersBrain/mb-studio-sdk): the Studio v6
and the v4 and v5 label schemas, `mb-studio-render` (validation, templates,
rendering, exports, sheets, La Poste extraction and PDF import) and the
Studio WebAssembly package `@makersbrain/studio-sdk`, whose `renderMonoPage`
renders the pages that `@makersbrain/printer-sdk` plans. They moved there from
this repository with their history (stories E2-11 to E2-13, deleted here by
E2-22; see `docs/studio-sdk-names.md`). No crate here may depend on one of
theirs (`scripts/check_crate_boundary.py`).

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

The portable raster slice uses integer micrometre-to-dot conversion,
deterministic bilevel dithering, packing, and raster rotation and head fitting
of rendered pages. `raster::prepare` turns colour, grey and one-bit pages
into the packed pages a plan takes: colour through v5's grey
(`fixtures/grey-vector.json` holds the conversion), each page dithered with
the output's raster settings and each of its regions with its own.

The browser and Node package is generated reproducibly with
`scripts/build_wasm_packages.sh`; headless Chromium and Node runtime equivalence
tests exercise the resulting bindings.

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
