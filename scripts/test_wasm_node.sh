#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Runs the Node equivalence tests on the module the package ships, as
# build_wasm_packages.sh (npm run build) leaves it, like test_wasm_browser.sh.
set -eu
sdk_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
crate="$sdk_root/crates/mb-printer-wasm"
bindings="$crate/pkg/node/mb_printer_wasm.cjs"
if [ ! -f "$bindings" ]; then
  echo "test_wasm_node.sh: $bindings is missing; run npm run build first" >&2
  exit 1
fi
node "$crate/wasm-node-equivalence.cjs" "$bindings"
(cd "$crate" && npm run build:adapters >/dev/null && node browser-adapters-node.mjs "$bindings")
