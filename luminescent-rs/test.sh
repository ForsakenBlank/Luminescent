#!/usr/bin/env bash
# Every test, with the test programs run side by side: the same tests as `cargo test --workspace`, which runs
# them one after another. Works from any folder.
#
#   ./test.sh            all of them
#   ./test.sh lum-ui     only one crate's
set -uo pipefail
cd "$(dirname "$(readlink -f "$0")")"
# rustup puts cargo in ~/.cargo/bin, which not every terminal has on its PATH
command -v cargo >/dev/null || PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"

# No desktop, as in CI: with one, tests copied text to your real clipboard and read what was on it.
unset WAYLAND_DISPLAY DISPLAY HYPRLAND_INSTANCE_SIGNATURE

# Draw the snapshots with Mesa, as CI does. NVIDIA's Vulkan driver locks up when many tests open it at once: one
# thread spins for ever and the rest wait for it.
if [ -z "${VK_DRIVER_FILES:-}" ]; then
    for name in lvp radeon intel; do
        for icd in /usr/share/vulkan/icd.d/"$name"_icd*.json; do
            [ -e "$icd" ] && { export VK_DRIVER_FILES=$icd; break 2; }
        done
    done
fi

pick=(--workspace)
[ $# -gt 0 ] && pick=(-p "$1")
out=$(mktemp -d)
trap 'rm -r "$out"' EXIT

cargo test "${pick[@]}" --no-run --message-format=json-render-diagnostics >"$out/built.json" || exit 1
python3 -c '
import json, os, sys
for line in open(sys.argv[1]):
    m = json.loads(line)
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["profile"]["test"]:
        print(os.path.dirname(m["manifest_path"]) + "\t" + m["executable"])
' "$out/built.json" >"$out/list"

one() {
    local dir=${1%%$'\t'*} exe=${1#*$'\t'}
    local name; name=$(basename "$exe")
    (cd "$dir" && CARGO_MANIFEST_DIR="$dir" "$exe" --color never) >"$2/$name.log" 2>&1 || echo "$name" >>"$2/failed"
}
export -f one
# A few threads for each: some tests wait a second for a background thread, and with every core taken twice over
# it did not get its turn in time.
export RUST_TEST_THREADS=${RUST_TEST_THREADS:-4}
tr '\n' '\0' <"$out/list" | xargs -0 -P "$(($(nproc) / 4 + 1))" -I{} bash -c 'one "$1" "$2"' _ {} "$out"

# Some tests measure speed, and a neighbour can take the processor away at the wrong moment: one more try, alone.
if [ -s "$out/failed" ]; then
    mv "$out/failed" "$out/again"
    while IFS= read -r line; do
        name=$(basename "${line#*$'\t'}")
        grep -qx "$name" "$out/again" || continue
        echo "$name failed beside the others, trying it alone:"
        grep -E '^test .* \.\.\. FAILED$' "$out/$name.log"
        one "$line" "$out"
    done <"$out/list"
fi

passed=$(cat "$out"/*.log | grep -cE '^test .* \.\.\. ok$')
if [ -s "$out/failed" ]; then
    while read -r name; do sed -n '/^failures:$/,$p' "$out/$name.log"; done <"$out/failed"
    grep -hE '^test .* \.\.\. FAILED$' "$out"/*.log
    echo "$passed passed, $(grep -hE '^test .* \.\.\. FAILED$' "$out"/*.log | wc -l) failed"
    exit 1
fi
echo "$passed tests passed"
