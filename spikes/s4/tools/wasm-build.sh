#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Build each crate for wasm32 as a cdylib only (`cargo rustc --crate-type cdylib`): with the
# manifest's ["rlib", "cdylib"], cargo passes no `-C lto` and the size is not an LTO build.
# One cargo invocation per crate, so cargo does not unify features across them. Profiles:
# release (opt-level s), release-z and release-names (names kept for twiggy).
set -euo pipefail
mkdir -p out/wasm
build() { # <package> <output name> [cargo args...]
  local pkg=$1 name=$2; shift 2
  cargo reapi -- rustc -q --target wasm32-unknown-unknown --profile "$p" -p "$pkg" --lib --crate-type cdylib "$@"
  cp "target/wasm32-unknown-unknown/$p/${pkg//-/_}.wasm" "out/wasm/$name.$p.raw.wasm"
}
for p in release release-z release-names; do
  build s4-baseline s4_baseline
  build s4-krilla s4_krilla
  build s4-krilla s4_krilla_pdf --features pdf
  build s4-pdf-writer s4_pdf_writer
done
