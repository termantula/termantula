#!/usr/bin/env bash
# Runs the termantula viewer in a real kitty terminal on a virtual X display
# (Xvfb), for checking what only a real terminal shows, such as images.
# Run from the repository root. See SKILL.md for the commands.
set -u
BIN=${TERMANTULA_BIN:-./target/debug/termantula}
SOCKET=${TMPDIR:-/tmp}/termantula-kitty.sock
DISPLAY_NUMBER=:99
export DISPLAY=$DISPLAY_NUMBER
# No GPU in the container: kitty draws with Mesa's software OpenGL.
export LIBGL_ALWAYS_SOFTWARE=1
READY='(Top|Bot|All|[0-9]+%)( |$)'

die() { echo "kitty.sh: $*" >&2; exit 1; }
remote() { kitty @ --to "unix:$SOCKET" "$@"; }
screen_text() { remote get-text 2>/dev/null; }

wait_for() { # wait_for <text> [seconds]: until <text> is on screen ("" for ready)
  local text=$1 limit=${2:-60} waited=0
  while true; do
    if [ -n "$text" ]; then
      screen_text | grep -qF -- "$text" && return 0
    else
      screen_text | sed '/^ *$/d' | tail -1 | grep -qE -- "$READY" && return 0
    fi
    pgrep -f "kitty .*--listen-on unix:$SOCKET" >/dev/null || die "kitty exited (see ${TMPDIR:-/tmp}/termantula-kitty.log)"
    [ "$waited" -ge $((limit * 5)) ] && die "timed out after ${limit}s waiting for: ${text:-the status bar}"
    sleep 0.2; waited=$((waited + 1))
  done
}

stop() {
  pkill -f "kitty .*--listen-on unix:$SOCKET" 2>/dev/null
  pkill -f "Xvfb $DISPLAY_NUMBER" 2>/dev/null
  rm -f "$SOCKET"
  # Wait for them to go, so a new start can have the display.
  for _ in $(seq 1 25); do
    pgrep -f "Xvfb $DISPLAY_NUMBER|kitty .*--listen-on unix:$SOCKET" >/dev/null || return 0
    sleep 0.2
  done
}

case "${1:-}" in
  start) # start <address> [width] [height] [extra termantula flags...]: sizes in pixels
    [ $# -ge 2 ] || die "usage: kitty.sh start <url-or-file> [width] [height] [flags...]"
    address=$2; width=${3:-1000}; height=${4:-600}; shift $(( $# < 4 ? $# : 4 ))
    command -v kitty >/dev/null || die "kitty is not installed (apt-get install -y kitty libgl1-mesa-dri xvfb)"
    [ -x "$BIN" ] || die "$BIN is missing: run cargo build first"
    stop; sleep 0.5
    # The display is the window's size, so a screenshot of it is the window.
    Xvfb $DISPLAY_NUMBER -screen 0 "${width}x${height}x24" >/dev/null 2>&1 &
    sleep 1
    kitty --config NONE -o remember_window_size=no \
      -o initial_window_width="$width" -o initial_window_height="$height" \
      -o allow_remote_control=yes --listen-on "unix:$SOCKET" \
      env RUST_LIB_BACKTRACE=0 "$BIN" "$address" "$@" \
      > "${TMPDIR:-/tmp}/termantula-kitty.log" 2>&1 &
    wait_for "" 60
    ;;
  keys) # keys <kitty key names...>   e.g. keys tab shift+tab enter escape ctrl+c
    shift; remote send-key "$@"; sleep 0.3 ;;
  type) # type <text>: types characters, e.g. viewer keys (type G) or an address
    shift; remote send-text -- "$*"; sleep 0.3 ;;
  wait) # wait <text> [seconds]
    [ $# -ge 2 ] || die "usage: kitty.sh wait <text> [seconds]"
    wait_for "$2" "${3:-30}" ;;
  text) # the screen as plain text
    screen_text ;;
  shot) # shot <out.png>: a real screenshot of the kitty window
    [ $# -ge 2 ] || die "usage: kitty.sh shot <out.png>"
    sleep 0.5  # let kitty finish drawing
    import -window root "$2" || die "screenshot failed" ;;
  stop)
    stop ;;
  *)
    die "usage: kitty.sh start|keys|type|wait|text|shot|stop (see SKILL.md)" ;;
esac
