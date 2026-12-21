#!/usr/bin/env bash
# Real-window QA for window state: opens the native app in Xvfb on a disposable
# library, moves and resizes its window, closes it as a window manager would,
# then reopens it and prints where it came back.
#   PY=/path/to/python-with-xlib native/qa/window-state.sh
set -euo pipefail
# Never start the repository's Python sidecar from QA: a stand-in that exits at once,
# and an address nothing listens on.
export QUILL_SIDECAR_BIN=/bin/false QUILL_API_URL=http://127.0.0.1:9
here="$(cd "$(dirname "$0")" && pwd)"
py="${PY:?python with python-xlib}"
data="$(mktemp -d)"
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
export DISPLAY=:94 WAYLAND_DISPLAY=
Xvfb :94 -screen 0 1600x1000x24 >/dev/null 2>&1 & xvfb=$!
app=""
trap 'kill $app $xvfb 2>/dev/null || true; rm -rf "$data"' EXIT
for _ in $(seq 50); do [ -e /tmp/.X11-unix/X94 ] && break; sleep 0.1; done

launch() {
  QUILL_DATA_DIR="$data" "$here/../target/debug/quill-native" >>"$data/app.log" 2>&1 & app=$!
  for _ in $(seq 150); do "$py" -I "$here/x11.py" windows 2>/dev/null | grep -q "'Quill'" && break; sleep 0.2; done
  sleep 2
}

launch
echo "opened at: $("$py" -I "$here/x11.py" geometry Quill)"
"$py" -I "$here/x11.py" place Quill 120 90 1100 720
sleep 1
echo "placed at: $("$py" -I "$here/x11.py" geometry Quill)"
"$py" -I "$here/x11.py" close Quill
for _ in $(seq 50); do kill -0 "$app" 2>/dev/null || break; sleep 0.1; done
echo "saved: $(cat "$data/window-state.json" 2>/dev/null | tr -d ' \n' || echo none)"

launch
echo "reopened at: $("$py" -I "$here/x11.py" geometry Quill)"
kill "$app"; wait "$app" 2>/dev/null || true
