<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Notices

Copyright 2026 Makers' Brain contributors.

This SDK is licensed under AGPL-3.0-or-later. The complete license is in
`LICENSE` and every published crate/package includes it. Protocol compatibility
fixtures were produced by executing the AGPL Python reference implementation;
their JSON metadata records source commit and capture method.

Third-party components retain their own copyrights and licenses. The generated
inventory is in `THIRD_PARTY_LICENSES.md`; release artifacts additionally include
an SPDX JSON SBOM. Current dependencies declare permissive or weak-copyleft
licenses compatible with distribution of this AGPL work. No dependency license
is relicensed by this notice.

The WebAssembly package is built with wasm-bindgen-cli 0.2.127 (MIT OR
Apache-2.0) and binaryen 129's wasm-opt (Apache-2.0), which
`scripts/build_wasm_packages.sh` installs into `.tools/`. They are build tools
that run in development and CI only; neither is shipped in a package.
