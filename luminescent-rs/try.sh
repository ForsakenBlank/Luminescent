#!/usr/bin/env bash
# Try the current code on your own desktop, from any folder and any shell:
#
#   ./try.sh            build it and start it on a copy of your data (your real data is never touched)
#   ./try.sh ctl ping   talk to that copy (ping, status, overlay, palette, settings, theme next, notify Hi | there)
#   ./try.sh log        follow its log
#   ./try.sh stop       stop it
#   ./try.sh fresh      the same as starting it, with a new copy of your data
#
# It builds with the `try` profile: nearly as quick as a release, but a rebuild takes seconds, not minutes.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"
# rustup puts cargo in ~/.cargo/bin, which not every terminal has on its PATH
command -v cargo >/dev/null || PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"

home="${XDG_CACHE_HOME:-$HOME/.cache}/luminescent-try"
real="${LUMINESCENT_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/Luminescent}"
bin="${CARGO_TARGET_DIR:-target}/try/luminescent"
log="$home/run.log"

running() { [ "$(LUMINESCENT_HOME="$home" "$bin" ctl ping 2>/dev/null)" = pong ]; }

stop() {
    [ -x "$bin" ] && running || return 0
    LUMINESCENT_HOME="$home" "$bin" ctl quit >/dev/null
    for _ in $(seq 50); do running || return 0; sleep 0.1; done
    echo "The test copy did not stop." >&2
    return 1
}

case "${1:-start}" in
    ctl)
        shift
        [ -x "$bin" ] || { echo "Nothing is built yet. Run ./try.sh first." >&2; exit 1; }
        LUMINESCENT_HOME="$home" exec "$bin" ctl "$@"
        ;;
    log) exec tail -n 40 -f "$home/data/launcher.log" ;;
    stop) stop ;;
    start | fresh)
        cargo build --profile try -p luminescent
        if LUMINESCENT_HOME="$real" "$bin" ctl ping >/dev/null 2>&1; then
            echo "Your installed Luminescent is running, and both would fight over the same hotkeys." >&2
            echo "Quit it first (tray icon, Quit everything), then run this again." >&2
            exit 1
        fi
        stop
        [ "${1:-start}" = fresh ] && rm -rf "$home"
        if [ ! -d "$home/data" ]; then
            mkdir -p "$home"
            [ -d "$real" ] && cp -r "$real/." "$home/"
            rm -f "$home/data/instance.lock"
        fi
        LUMINESCENT_HOME="$home" setsid "$bin" >"$log" 2>&1 </dev/null &
        for _ in $(seq 100); do running && break; sleep 0.1; done
        running || { echo "It did not start:" >&2; tail -n 20 "$log" >&2; exit 1; }
        echo "Running on a copy of your data in $home. Stop it with ./try.sh stop"
        ;;
    *) sed -n '2,11p' "$0" ; exit 1 ;;
esac
