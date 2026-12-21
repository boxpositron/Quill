#!/usr/bin/env bash
# Real-window QA: runs the native app in Xvfb on a disposable, seeded library,
# opens a document, types through XTest, and captures the screen.
#   PY=/path/to/python-with-xlib native/qa/window-session.sh OUT_DIR
set -euo pipefail
# Never start the repository's Python sidecar from QA: a stand-in that exits at once,
# and an address nothing listens on.
export QUILL_SIDECAR_BIN=/bin/false QUILL_API_URL=http://127.0.0.1:9
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:?output directory}"
py="${PY:?python with python-xlib}"
data="$(mktemp -d)"
mkdir -p "$out"
export VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json
export DISPLAY=:93 WAYLAND_DISPLAY=
Xvfb :93 -screen 0 1280x840x24 >/dev/null 2>&1 & xvfb=$!
trap 'kill $app $xvfb 2>/dev/null || true' EXIT
for _ in $(seq 50); do [ -e /tmp/.X11-unix/X93 ] && break; sleep 0.1; done

QUILL_DATA_DIR="$data" "$here/../target/debug/quill-native" --seed-demo >"$out/app.log" 2>&1 & app=$!
for _ in $(seq 100); do "$py" -I "$here/x11.py" windows | grep -q "'Quill'" && break; sleep 0.2; done
"$py" -I "$here/x11.py" windows | tee "$out/windows.txt"
"$py" -I "$here/x11.py" focus Quill
sleep 2
"$py" -I "$here/x11.py" shot "$out/window-library.png"

"$py" -I "$here/x11.py" click "${TILE_X:-600}" "${TILE_Y:-520}"
sleep 3
"$py" -I "$here/x11.py" click "${END_X:-900}" "${END_Y:-830}"
"$py" -I "$here/x11.py" key End
"$py" -I "$here/x11.py" type " Typed in a real window."
sleep 3
"$py" -I "$here/x11.py" shot "$out/window-editor.png"

kill "$app"; wait "$app" 2>/dev/null || true
echo "data: $data"
echo "$data" >"$out/data-dir.txt"
