#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Does the CutContour line overprint (process inks kept under it) or knock out (inks removed)?
# For each page, the mean of each process plate (0-255) under the CutContour pixels. Page 1 has
# cut lines over the photo and the gradient; page 2 only over near-white paper.
# Reads the tiffsep output of check.sh. Needs ImageMagick (media dev shell).
cd out/check || exit 1
for b in "$@"; do for p in 1 2; do
  m="$b/sep-$p(CutContour).tif"
  n=$(magick "$m" -negate -threshold 50% -format "%[fx:int(mean*w*h+0.5)]" info:)
  line="$b page $p: $n CutContour px; mean ink under them:"
  for plate in Cyan Magenta Yellow Black; do
    v=$(magick "$b/sep-$p($plate).tif" -negate \( "$m" -negate -threshold 50% \) -compose multiply -composite -format "%[fx:mean*w*h*255/$n]" info:)
    line="$line $plate $(printf '%.1f' "$v")"
  done
  echo "$line"
done; done
