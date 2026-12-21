#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Build each crate for wasm32 on its own (one cargo invocation per crate, so cargo does not unify
# features across them), for the release (opt-level s), release-z and release-names profiles.
set -euo pipefail
for p in release release-z release-names; do
  for c in s4-baseline s4-krilla s4-pdf-writer; do
    cargo reapi -- build --target wasm32-unknown-unknown --profile $p -p $c --lib 2>&1 | grep -E "^(error|warning)" -A5 || true
    n=${c//-/_}; cp target/wasm32-unknown-unknown/$p/$n.wasm out/wasm/$n.$p.raw.wasm
  done
done
