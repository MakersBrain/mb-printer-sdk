<!-- SPDX-License-Identifier: AGPL-3.0-or-later -->
# Versioning and release policy

The four published Cargo crates, `mb-printer-core`, `mb-printer-executor`,
`mb-printer-native` and `mb-printer-wasm`, and `@makersbrain/printer-sdk` use one
lockstep SemVer version recorded in the workspace manifest, npm manifest, and
`VERSION`. Release tags are exactly `v<version>`; CI rejects mismatches before
packaging or publishing. `mb-printer-agent` and `mb-printer-agent-proto` share the
workspace version but have `publish = false` and are never released.

From story E2-11 until story E2-22, `mb-printer-wasm` takes the v5 document
code from `mb-studio-render`, which is not published, so cargo cannot package
it: it has `publish = false` too, and the release workflow neither packages
nor publishes it. `@makersbrain/printer-sdk` is built from it as before and
keeps the lockstep version.

Breaking Rust APIs, JavaScript exports, or protocol-plan contracts require a
major version. Backward-compatible additions require a minor
version. Fixes that preserve public contracts use a patch version. Prereleases
use standard SemVer suffixes and are published under a matching npm dist-tag.

Before 1.0.0, Cargo and npm treat a new minor version as breaking, so a
breaking change takes a minor version: 0.2.0 removes the Studio code
(`CHANGELOG.md`), which mb-studio-sdk versions on a line of its own.

Cargo crates publish in dependency order: core, executor, native, then WASM;
`scripts/check_release_order.py` checks in CI that the release workflow follows
the order of `cargo metadata`. The npm package is built from the same commit and
release WASM. Every release attaches checksums, an SPDX SBOM, and GitHub artifact
provenance. A tag makes the GitHub release; the release workflow publishes to
crates.io and npm only when the repository variable `PUBLISH_TO_REGISTRIES` is
`true`, which the owner sets once the SDK goes to the registries.
