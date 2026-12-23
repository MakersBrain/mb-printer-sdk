<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Notices

Copyright 2026 Makers' Brain contributors.

This SDK is licensed under AGPL-3.0-or-later. The complete license is in
`LICENSE` and every published crate/package includes it. Protocol compatibility
fixtures were produced by executing the AGPL Python reference implementation;
their JSON metadata records source commit and capture method.

The Studio v6 fixtures in `fixtures/v6/` (mirrored in
`crates/mb-studio-render/fixtures/v6/`) embed a printable-ASCII subset of
DejaVu Sans 2.37 as base64 data, and the package fixture
`fixtures/package/valid/leaflet-a5.mbs` (mirrored in
`crates/mb-studio-render/fixtures/package/`) holds the same subset as a
resource. DejaVu Sans is under the Bitstream Vera Fonts
licence and the Arev Fonts licence (Tavmjong Bah), with the DejaVu changes in
the public domain; the subset keeps the font's copyright and licence strings.

Third-party components retain their own copyrights and licenses. The generated
inventory is in `THIRD_PARTY_LICENSES.md`; release artifacts additionally include
an SPDX JSON SBOM. Current dependencies declare permissive or weak-copyleft
licenses compatible with distribution of this AGPL work. No dependency license
is relicensed by this notice.

The WebAssembly packages are built with wasm-bindgen-cli 0.2.127 (MIT OR
Apache-2.0) and binaryen 129's wasm-opt (Apache-2.0), which
`scripts/build_wasm_packages.sh` installs into `.tools/`. They are build tools
that run in development and CI only; neither is shipped in a package.
