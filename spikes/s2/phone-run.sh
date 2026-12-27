#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# S2 phone gate: runs the bench (web/run-phone.mjs) on an Android phone's Chrome over adb, RUNS times, at each
# CPU throttling rate in RATES, with a pause between runs, and logs the battery level and temperature around each.
#   ADB_DEVICE=<host:port> nix develop "path:$HOME/projects-caddy/nix-dev-shells/android" -c ./phone-run.sh
# Wireless debugging must be on, the phone unlocked and Chrome allowed to run in front. The script sets the screen
# timeout to 30 minutes for the run and puts the old value back, then removes its adb forwards.
# Writes data/phone-pixel9pro-<run>.json (S2_TAG_PREFIX to rename) and data/phone-runs.txt.
set -u
cd "$(dirname "$0")"
D=${ADB_DEVICE:?set ADB_DEVICE to the phone adb device}
adb -s "$D" forward tcp:9222 localabstract:chrome_devtools_remote
adb -s "$D" reverse tcp:47322 tcp:47322
old=$(adb -s "$D" shell settings get system screen_off_timeout | tr -d '\r')
adb -s "$D" shell settings put system screen_off_timeout 1800000
adb -s "$D" shell am start -n com.android.chrome/com.google.android.apps.chrome.Main -d about:blank >/dev/null
sleep 5
temp() { adb -s "$D" shell dumpsys battery | tr -d '\r' | awk -F': ' '/temperature/{print $2/10 " C"} /^ *level:/{print "battery " $2 "%"}' | paste -sd' '; }
log=data/phone-runs.txt
for run in ${RUNS:-1 2 3 4 5}; do
  echo "== run $run start $(date +%T) $(temp)" | tee -a $log
  (cd web && S2_CDP=http://127.0.0.1:9222 S2_TAG=${S2_TAG_PREFIX:-phone-pixel9pro}-$run \
    S2_ENGINES=${S2_ENGINES:-parley:svgpiece,parley-o3:svgpiece,html} \
    nix develop --no-write-lock-file "path:$HOME/projects-caddy/nix-dev-shells/web" -c node run-phone.mjs ${RATES:-1 2 4}) \
    > "phone-run-$run.log" 2>&1
  echo "   exit $? end $(date +%T) $(temp)" | tee -a $log
  grep -E "^x" "phone-run-$run.log" | tee -a $log
  rm -f "phone-run-$run.log"
  sleep ${PAUSE:-45}
done
adb -s "$D" shell settings put system screen_off_timeout "$old"
adb -s "$D" forward --remove tcp:9222
adb -s "$D" reverse --remove tcp:47322
