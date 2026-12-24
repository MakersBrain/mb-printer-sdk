#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Runs the Node equivalence tests of one package on the module it ships, as
# build_wasm_packages.sh (npm run build) leaves it, like test_wasm_browser.sh:
#   test_wasm_node.sh mb-printer-wasm|mb-studio-wasm
# The printer package's tests check whichever build is there, the full one or
# the printers-only one. MB_PRINTER_SDK_NODE, the Node bindings of a built
# printer package, makes the Studio package's tests also plan every E2-02
# record from the Studio pages in that printer module.
set -eu
sdk_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
usage="usage: test_wasm_node.sh mb-printer-wasm|mb-studio-wasm"
crate_name=${1:?$usage}
case "$crate_name" in
  mb-printer-wasm | mb-studio-wasm) ;;
  *) echo "test_wasm_node.sh: unknown crate $crate_name; $usage" >&2; exit 2 ;;
esac
crate="$sdk_root/crates/$crate_name"
lib=$(printf '%s' "$crate_name" | tr - _)
bindings="$crate/pkg/node/$lib.cjs"
if [ ! -f "$bindings" ]; then
  echo "test_wasm_node.sh: $bindings is missing; run npm run build first" >&2
  exit 1
fi
case "$crate_name" in
  mb-printer-wasm)
    node "$crate/wasm-node-equivalence.cjs" "$bindings"
    (cd "$crate" && npm run build:adapters >/dev/null && node browser-adapters-node.mjs "$bindings") ;;
  mb-studio-wasm)
    # shellcheck disable=SC2086
    node "$crate/wasm-node-equivalence.cjs" "$bindings" ${MB_PRINTER_SDK_NODE:+"$MB_PRINTER_SDK_NODE"} ;;
esac
