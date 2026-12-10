#!/usr/bin/env bash
# Packs the release build into Luminescent-linux.tar.gz with the layout the 1.9.x downloads had
# (Luminescent/Luminescent at the top), so a 1.9.x copy can update itself to it.
#
#   cargo build --release --locked -p luminescent
#   tools/package.sh [out folder]          from luminescent-rs/; the default out folder is dist/
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-dist}
mkdir -p "$out"
rm -rf "$out/Luminescent" "$out/Luminescent-linux.tar.gz"
mkdir -p "$out/Luminescent"
install -m 755 target/release/luminescent "$out/Luminescent/Luminescent"
# changes that need root go through this one under pkexec; it has to sit next to the app
install -m 755 target/release/luminescent-helper "$out/Luminescent/luminescent-helper"
tar -czf "$out/Luminescent-linux.tar.gz" -C "$out" Luminescent
du -sh "$out/Luminescent" "$out/Luminescent-linux.tar.gz"
