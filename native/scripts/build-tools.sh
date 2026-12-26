#!/usr/bin/env bash
# Builds the two programs the native app ships beside itself, the way the Tauri
# app ships them: the writing pipeline (`quill-sidecar`) and the local search
# server (`quill-searxng`). Both land in `native/target/tools` (or the folder
# given as the first argument), named with the Rust target triple, where
# `native/scripts/bundle.sh` picks them up.
#
# It also places the sentence-embedding model (all-MiniLM-L6-v2, the ONNX export
# fastembed runs) in `native/target/tools/minilm/`, where the native app's own
# embedder (native/src/embed.rs) finds it once `bundle.sh` ships the folder.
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

# The embedding model: three files of a pinned revision of the Hugging Face repo
# fastembed loads. The sidecar build above leaves that repo in build/fastembed-cache,
# so the files are copied from there when the cache holds this revision; otherwise they
# are downloaded. Either way every file is checked against its SHA-256.
model_repo=Qdrant/all-MiniLM-L6-v2-onnx
model_rev=d13954661f83248295ba75c1ed411eef3b7b936e
model_files=(
  "model.onnx bbd7b466f6d58e646fdc2bd5fd67b2f5e93c0b687011bd4548c420f7bd46f0c5"
  "tokenizer.json 851ca67100d372ca3ae031a6abd168f53489eebfd7d89523f35c5c9b4d372c3c"
  "tokenizer_config.json abda01c8c14c5151ae498aceb30db406d6b91242c394fd88d3b6fd5a63a101e6"
)
cache=build/fastembed-cache/models--Qdrant--all-MiniLM-L6-v2-onnx/snapshots/$model_rev

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi
}

mkdir -p "$out/minilm"
for entry in "${model_files[@]}"; do
  read -r name sum <<<"$entry"
  target=$out/minilm/$name
  if [ -f "$target" ] && [ "$(sha256_of "$target")" = "$sum" ]; then
    continue
  fi
  if [ -f "$cache/$name" ]; then
    cp -L "$cache/$name" "$target"
  else
    echo "==> embedding model: downloading $name"
    curl -fsSL --retry 3 -o "$target.part" "https://huggingface.co/$model_repo/resolve/$model_rev/$name"
    mv "$target.part" "$target"
  fi
  if [ "$(sha256_of "$target")" != "$sum" ]; then
    rm -f "$target"
    echo "build-tools.sh: $name does not match its pinned SHA-256" >&2
    exit 1
  fi
done
ls -l "$out"
