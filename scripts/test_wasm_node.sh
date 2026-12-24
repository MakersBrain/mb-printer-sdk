#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Runs the Node equivalence tests of the package on the module it ships, as
# build_wasm_packages.sh (npm run build) leaves it, like test_wasm_browser.sh:
#   test_wasm_node.sh mb-printer-wasm
set -eu
sdk_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
usage="usage: test_wasm_node.sh mb-printer-wasm"
crate_name=${1:?$usage}
case "$crate_name" in
  mb-printer-wasm) ;;
  *) echo "test_wasm_node.sh: unknown crate $crate_name; $usage" >&2; exit 2 ;;
esac
crate="$sdk_root/crates/$crate_name"
lib=$(printf '%s' "$crate_name" | tr - _)
bindings="$crate/pkg/node/$lib.cjs"
if [ ! -f "$bindings" ]; then
  echo "test_wasm_node.sh: $bindings is missing; run npm run build first" >&2
  exit 1
fi
node "$crate/wasm-node-equivalence.cjs" "$bindings"
(cd "$crate" && npm run build:adapters >/dev/null && node browser-adapters-node.mjs "$bindings")
