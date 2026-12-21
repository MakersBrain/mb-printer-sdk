#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Run both backends natively on the same inputs. Run inside the default dev shell, from spikes/s4.
set -euo pipefail
profile=${1:-debug}
F=${FONT:-/home/rick/projects-caddy/makersbrain/mb-studio/packages/studio-editor/assets/fonts/dejavu-sans-400.ttf}
I=inputs
args="$I/photo.jpg $I/badge.png $I/spring-workshop.mbs $I/sRGB-v4.icc"
python3 -I tools/restrict_font.py "$F" out/dejavu-restricted.ttf 0x0002 >/dev/null
for b in krilla pdf-writer; do
  ./target/$profile/s4-$b "$F" $args out/$b.pdf
  ./target/$profile/s4-$b out/dejavu-restricted.ttf $args out/$b-restricted.pdf
done
./target/$profile/krilla-pdfa3 "$F" $args out/krilla-pdfa3.pdf
