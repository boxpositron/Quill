#!/usr/bin/env bash
# Builds the two programs the native app ships beside itself, the way the Tauri
# app ships them: the writing pipeline (`quill-sidecar`) and the local search
# server (`quill-searxng`). Both land in `native/target/tools` (or the folder
# given as the first argument), named with the Rust target triple, where
# `native/scripts/bundle.sh` picks them up.
#
# Needs uv and network access the first time: the Python dependencies, the
# embedding model and the pinned SearXNG source are downloaded once and cached.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
out=${1:-$root/native/target/tools}
mkdir -p "$out"
cd "$root"

uv sync --frozen --extra ocr
uv run --frozen python gui/scripts/build-sidecar.py --out "$out"
uv run --frozen python gui/scripts/build-searxng.py --out "$out"
ls -l "$out"
