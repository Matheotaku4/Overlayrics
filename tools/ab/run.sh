#!/usr/bin/env bash
# A/B harness: Overlayrics offscreen render vs pinned Better Lyrics DOM engine
# (@braccato/core 1.22.0 in headless Chrome).
#
#   tools/ab/run.sh [--snapshots-only | --video-only]
#
# Requirements:
# - Node >= 22 (built-in WebSocket) and the dependencies in tools/ab
#   (`cd tools/ab && npm ci`).
# - A Chrome/Chromium binary (CHROME=/path/to/chrome-headless-shell), with its
#   shared libraries reachable through LD_LIBRARY_PATH when the VM lacks them.
# - The built overlayrics binary (OVERLAYRICKS_BIN, else target/release then
#   target/debug), able to reach a Vulkan device (llvmpipe works:
#   VK_ICD_FILENAMES + VK_DRIVER_FILES pointing at the lavapipe ICD).
# - The Satoshi font extracted from Better Lyrics in tools/ab/fonts/ (never
#   committed: the ITF Free Font License forbids redistribution) and in the
#   user font directory (~/.local/share/fonts/Satoshi-Variable.ttf) for the
#   Rust font stack.
#
# Outputs go to out/ab/ (gitignored): rust_<t>.png, ref_<t>.png, diff_<t>.png,
# snapshot metrics, video frames and mp4s, REPORT.md.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$ROOT"

MODE="${1:-all}"
OUT="${AB_OUT:-$ROOT/out/ab}"
TIMES="${AB_TIMES:-1560 4200 5460 9000 11300 12500 15900 16850 17600 20600 25400 28700 31800}"
VIDEO_FROM="${AB_VIDEO_FROM:-13000}"
VIDEO_TO="${AB_VIDEO_TO:-17150}"
VIDEO_FPS="${AB_VIDEO_FPS:-120}"
CHROME_BIN="${CHROME:-/tmp/chrome/chrome-headless-shell-linux64/chrome-headless-shell}"

if [ -n "${OVERLAYRICKS_BIN:-}" ]; then
  BIN="$OVERLAYRICKS_BIN"
elif [ -x target/release/overlayrics ]; then
  BIN="$ROOT/target/release/overlayrics"
else
  BIN="$ROOT/target/debug/overlayrics"
fi
if [ ! -x "$BIN" ]; then
  echo "overlayrics binary not found (build it or set OVERLAYRICKS_BIN)" >&2
  exit 1
fi
if [ ! -x "$CHROME_BIN" ]; then
  echo "Chrome not found: set CHROME=/path/to/chrome-headless-shell" >&2
  exit 1
fi
if [ ! -d tools/ab/node_modules/@braccato/core ]; then
  echo "run 'cd tools/ab && npm ci' first" >&2
  exit 1
fi
if [ ! -f tools/ab/fonts/Satoshi-Variable.woff2 ]; then
  echo "missing tools/ab/fonts/Satoshi-Variable.woff2 (extract it from Better Lyrics; see docs/ANIMATION_REFERENCE.md)" >&2
  exit 1
fi

export CHROME="$CHROME_BIN"
DIFF_BIN="$ROOT/target/release/examples/ab_diff"
if [ ! -x "$DIFF_BIN" ]; then
  DIFF_BIN="$ROOT/target/debug/examples/ab_diff"
fi
if [ ! -x "$DIFF_BIN" ]; then
  export PATH="$HOME/.cargo/bin:$PATH"
  cargo build --locked -j 2 -p overlayrics-render --example ab_diff
  DIFF_BIN="$ROOT/target/debug/examples/ab_diff"
fi

mkdir -p "$OUT"
RENDER_COMMON=(
  --lyrics tools/ab/fixture.ttml
  --font-family Satoshi --font-size 48 --line-height 1.333
  --width 760 --height 440 --scale 1
  --no-background --no-outline --no-credit --no-track-info --no-cover
)

run_snapshots() {
  echo "== snapshots: $TIMES"
  rm -f "$OUT"/rust_*.png "$OUT"/ref_*.png "$OUT"/diff_*.png
  local csv
  csv="$(printf '%s' "$TIMES" | tr ' ' ',')"
  node tools/ab/capture.mjs --out "$OUT" --times "$csv" --reset-each > "$OUT/ref.log" 2>&1

  : > "$OUT/snapshots.tsv"
  printf 't_ms\tmae\tssim\n' >> "$OUT/snapshots.tsv"
  for t in $TIMES; do
    "$BIN" render "${RENDER_COMMON[@]}" --time "$t" --preroll 2500 --out "$OUT/rust_$t.png" >/dev/null 2>&1
    local json
    json="$("$DIFF_BIN" --a "$OUT/rust_$t.png" --b "$OUT/ref_$t.png" --out "$OUT/diff_$t.png" --json)"
    echo "$json" > "$OUT/diff_$t.json"
    printf '%s\t%s\t%s\n' "$t" \
      "$(printf '%s' "$json" | sed -E 's/.*"mae":([0-9.]+).*/\1/')" \
      "$(printf '%s' "$json" | sed -E 's/.*"ssim":([0-9.]+).*/\1/')" >> "$OUT/snapshots.tsv"
    printf '  t=%-6s %s\n' "$t" "$json"
  done
}

run_video() {
  echo "== video: ${VIDEO_FROM}-${VIDEO_TO} ms @ ${VIDEO_FPS} fps"
  rm -rf "$OUT/video"
  mkdir -p "$OUT/video/rust" "$OUT/video/ref"
  "$BIN" render "${RENDER_COMMON[@]}" --time "${VIDEO_FROM}" \
    --sequence "${VIDEO_FROM}:${VIDEO_TO}:${VIDEO_FPS}" --out "$OUT/video/rust" > "$OUT/video/rust.log" 2>&1
  node tools/ab/capture.mjs --out "$OUT/video/ref" --fps "$VIDEO_FPS" \
    --from "$VIDEO_FROM" --to "$VIDEO_TO" > "$OUT/video/ref.log" 2>&1

  : > "$OUT/video/frames.tsv"
  printf 'frame\tt_ms\tmae\tssim\n' >> "$OUT/video/frames.tsv"
  local count
  count="$(ls "$OUT/video/rust"/rust_*.png | wc -l)"
  local i=0
  while [ "$i" -lt "$count" ]; do
    local n t json tsv
    n="$(printf '%04d' "$i")"
    t="$(( VIDEO_FROM + (i * 1000 + VIDEO_FPS / 2) / VIDEO_FPS ))"
    json="$("$DIFF_BIN" --a "$OUT/video/rust/rust_$n.png" --b "$OUT/video/ref/ref_$n.png" \
      --out "$OUT/video/diff_$n.png" --json)"
    printf '%s\t%s\t%s\t%s\n' "$i" "$t" \
      "$(printf '%s' "$json" | sed -E 's/.*"mae":([0-9.]+).*/\1/')" \
      "$(printf '%s' "$json" | sed -E 's/.*"ssim":([0-9.]+).*/\1/')" >> "$OUT/video/frames.tsv"
    if [ $((i % 30)) -eq 0 ]; then
      echo "  frame $i/$count t=$t $json"
    fi
    i=$((i + 1))
  done

  # Optional: assemble the three videos (dark background, H.264).
  if command -v ffmpeg >/dev/null 2>&1; then
    for kind in rust ref; do
      ffmpeg -loglevel error -y \
        -f lavfi -i "color=c=0x101016:s=760x440:r=${VIDEO_FPS}" \
        -framerate "$VIDEO_FPS" -i "$OUT/video/$kind/${kind}_%04d.png" \
        -filter_complex "[0][1]overlay=format=auto,format=yuv420p" \
        -frames:v "$count" -c:v libx264 -preset veryfast -crf 16 "$OUT/video/$kind.mp4"
    done
  fi
}

case "$MODE" in
  --snapshots-only) run_snapshots ;;
  --video-only) run_video ;;
  all) run_snapshots; run_video ;;
  *) echo "usage: $0 [--snapshots-only|--video-only]" >&2; exit 2 ;;
esac

echo "== summary"
if [ -f "$OUT/snapshots.tsv" ] && [ -f "$OUT/video/frames.tsv" ]; then
  python3 - "$OUT" <<'PY'
import sys, os
out = sys.argv[1]
def stats(path, mae_idx, ssim_idx):
    if not os.path.exists(path): return None
    rows = [l.strip().split("\t") for l in open(path)][1:]
    if not rows: return None
    mae = [float(r[mae_idx]) for r in rows]
    ssim = [float(r[ssim_idx]) for r in rows]
    return (len(rows), min(mae), sum(mae)/len(mae), max(mae),
            min(ssim), sum(ssim)/len(ssim), max(ssim))
s = stats(f"{out}/snapshots.tsv", 1, 2)
if s:
    print(f"snapshots: {s[0]} timestamps, MAE min={s[1]:.4f} mean={s[2]:.4f} max={s[3]:.4f}, SSIM min={s[4]:.4f} mean={s[5]:.4f} max={s[6]:.4f}")
v = stats(f"{out}/video/frames.tsv", 2, 3)
if v:
    print(f"video: {v[0]} frames, MAE min={v[1]:.4f} mean={v[2]:.4f} max={v[3]:.4f}, SSIM min={v[4]:.4f} mean={v[5]:.4f} max={v[6]:.4f}")
PY
fi
