<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# mb-printer-core

Portable deterministic printer capabilities, the page boundary (preparing
colour and grey pages into packed one-bit pages with `raster::prepare`,
fitting a rendered page to the print head and planning a job from pages),
protocol action plans, IPP, SNMP and discovery. The v5 label documents, their
validation, rendering, PDF import and export and La Poste extraction moved to
`mb-studio-render` (story E2-11), which lives in
[mb-studio-sdk](https://github.com/MakersBrain/mb-studio-sdk). The crate is
filesystem- and transport-independent and builds for native Rust and
`wasm32-unknown-unknown`.

Printer catalogue entries also own their transport capabilities. Call
`PrinterDefinition::ble_gatt()` to obtain a model's reviewed GATT profile;
callers do not supply FF02 or FF03 UUIDs separately. A `None` result means the
model is explicitly unsupported for BLE.

Licensed under AGPL-3.0-or-later; the complete text is included as `LICENSE`.
