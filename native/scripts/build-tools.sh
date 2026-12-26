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
# And the OCR models (PaddleOCR's PP-OCRv6 detector and recogniser and the text
# direction classifier, the ONNX files RapidOCR runs) in `native/target/tools/ocr/`,
# where the native app's own OCR engine (native/src/ocr.rs) finds them.
#
# Needs uv and network access the first time: the Python dependencies, the
# embedding model, the OCR models and the pinned SearXNG source are downloaded
# once and cached.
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

# The OCR models: the three files of RapidOCR 3.10.0 (its default_models.yaml pins
# their URLs and SHA-256). The sidecar build above installed that package with the
# models inside, so the files are copied from it when they match; otherwise they
# are downloaded from the same pinned location. Every file is checked.
ocr_base=https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx
ocr_files=(
  "PP-OCRv6_det_small.onnx PP-OCRv6/det/PP-OCRv6_det_small.onnx 090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f"
  "PP-OCRv6_rec_small.onnx PP-OCRv6/rec/PP-OCRv6_rec_small.onnx 6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884"
  "ch_ppocr_mobile_v2.0_cls_mobile.onnx PP-OCRv4/cls/ch_ppocr_mobile_v2.0_cls_mobile.onnx e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c"
)
rapidocr_dir=$(uv run --frozen python -I -c 'import pathlib, rapidocr; print(pathlib.Path(rapidocr.__file__).parent)' 2>/dev/null || true)

mkdir -p "$out/ocr"
for entry in "${ocr_files[@]}"; do
  read -r name remote sum <<<"$entry"
  target=$out/ocr/$name
  if [ -f "$target" ] && [ "$(sha256_of "$target")" = "$sum" ]; then
    continue
  fi
  if [ -n "$rapidocr_dir" ] && [ -f "$rapidocr_dir/models/$name" ] && [ "$(sha256_of "$rapidocr_dir/models/$name")" = "$sum" ]; then
    cp -L "$rapidocr_dir/models/$name" "$target"
  else
    echo "==> OCR model: downloading $name"
    curl -fsSL --retry 3 -o "$target.part" "$ocr_base/$remote"
    mv "$target.part" "$target"
  fi
  if [ "$(sha256_of "$target")" != "$sum" ]; then
    rm -f "$target"
    echo "build-tools.sh: $name does not match its pinned SHA-256" >&2
    exit 1
  fi
done
# The models' licence record travels with them (Apache-2.0, Baidu and the PaddleOCR authors).
for licence in "$rapidocr_dir"/../rapidocr-*.dist-info/licenses/MODEL_LICENSES.md; do
  [ -f "$licence" ] && cp -L "$licence" "$out/ocr/MODEL_LICENSES.md"
done
ls -l "$out"
