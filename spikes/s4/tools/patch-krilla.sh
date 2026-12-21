#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Copy krilla 0.8.2 from the cargo registry into vendor/ and apply the overprint patch, for the
# krilla-op workspace. Run from spikes/s4 after a build has downloaded krilla 0.8.2.
set -euo pipefail
src=$(ls -d "$HOME"/.cargo/registry/src/*/krilla-0.8.2 | head -1)
rm -rf vendor/krilla-0.8.2-op
mkdir -p vendor
cp -r "$src" vendor/krilla-0.8.2-op
chmod -R u+w vendor/krilla-0.8.2-op
patch -d vendor/krilla-0.8.2-op -p1 < patches/krilla-0.8.2-overprint.diff
