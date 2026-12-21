#!/usr/bin/env bash
# Fetches anomalyco/rune at the revision native pins, from the official repository, into
# native/vendor/rune and applies native/patches/rune-*.patch on top. Cargo.toml's
# [patch] section builds against that checkout. Re-run after changing a patch.
set -euo pipefail
REV=4cb7c47f8d022bcaab3841fe58145d2a527bc5c7
HERE="$(cd "$(dirname "$0")/.." && pwd)"
DEST="$HERE/vendor/rune"
if [ ! -d "$DEST/.git" ]; then
  git clone --quiet --filter=blob:none --no-checkout https://github.com/anomalyco/rune "$DEST"
fi
git -C "$DEST" fetch --quiet origin "$REV" 2>/dev/null || true
git -C "$DEST" checkout --quiet --force "$REV"
git -C "$DEST" clean --quiet -fd
for p in "$HERE"/patches/rune-*.patch; do
  [ -e "$p" ] || continue
  git -C "$DEST" apply --whitespace=nowarn "$p"
  echo "applied $(basename "$p")"
done
echo "rune at $(git -C "$DEST" rev-parse --short HEAD) with local patches in $DEST"
