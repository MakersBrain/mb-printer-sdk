#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-or-later
# Runs the package's browser-equivalence.html in headless Chromium on the
# module it ships:
#   test_wasm_browser.sh mb-printer-wasm
set -eu
sdk_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
usage="usage: test_wasm_browser.sh mb-printer-wasm"
crate_name=${1:?$usage}
case "$crate_name" in
  mb-printer-wasm) ;;
  *) echo "test_wasm_browser.sh: unknown crate $crate_name; $usage" >&2; exit 2 ;;
esac
port=18765
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$sdk_root" >"/tmp/$crate_name-http.log" 2>&1 &
server_pid=$!
trap 'kill "$server_pid" 2>/dev/null || true' EXIT INT TERM
chromium_bin=${CHROMIUM_BIN:-chromium}
output=$("$chromium_bin" --headless=new --no-sandbox --disable-gpu --disable-dev-shm-usage \
  --virtual-time-budget=30000 --dump-dom \
  "http://127.0.0.1:$port/crates/$crate_name/browser-equivalence.html" 2>/dev/null)
# The dumped DOM holds the page's script, whose text names the pass marker
# too, so only the result element with the marker alone is a pass.
case "$output" in
  *'<pre id="result">MB_WASM_BROWSER_PASS</pre>'*) echo "Chromium/WASM shared fixture equivalence passed ($crate_name)" ;;
  *) echo "$output"; exit 1 ;;
esac
