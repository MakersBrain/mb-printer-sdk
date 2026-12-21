#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Does the CutContour line overprint (process inks kept under it) or knock out (inks removed)?
# Reads the tiffsep output of check.sh. Needs ImageMagick (media dev shell).
cd out/check || exit 1
for b in "$@"; do for p in 1 2; do
  m="$b/sep-$p(CutContour).tif"; y="$b/sep-$p(Yellow).tif"
  n=$(magick "$m" -negate -threshold 50% -format "%[fx:int(mean*w*h+0.5)]" info:)
  s=$(magick "$y" -negate \( "$m" -negate -threshold 50% \) -compose multiply -composite -format "%[fx:mean*w*h*255/$n]" info:)
  echo "$b page $p: $n CutContour pixels, mean Yellow under them $s/255"
done; done
echo "paper Yellow away from the line: $(magick "$1/sep-2(Yellow).tif" -negate -crop 20x20+10+580 -format '%[fx:mean*255]' info:)/255"
