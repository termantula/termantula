#!/usr/bin/env bash
# Drives the termantula viewer inside tmux, for agents.
# Run from the repository root. See SKILL.md for the commands.
set -u
SESSION=termantula
HERE=$(cd "$(dirname "$0")" && pwd)
BIN=./target/debug/termantula
# The page is on screen once the bottom row (the status bar) ends with the
# scroll position: Top, Bot, All or NN%. (The key help after it is dropped
# when the address is long, so it can't be relied on.)
READY='(Top|Bot|All|[0-9]+%)( |$)'

die() { echo "driver: $*" >&2; exit 1; }

on_screen() { # on_screen <text>: whether <text> is on screen
  tmux capture-pane -t $SESSION -p 2>/dev/null | grep -qF -- "$1"
}

ready() { # whether the status bar shows the scroll position
  tmux capture-pane -t $SESSION -p 2>/dev/null | sed '/^ *$/d' | tail -1 | grep -qE -- "$READY"
}

wait_for() { # wait_for <text> [seconds]: until <text> is on screen ("" for ready)
  local text=$1 limit=${2:-60} waited=0
  while if [ -n "$text" ]; then ! on_screen "$text"; else ! ready; fi; do
    # termantula exited (a bad address, say): show why, instead of waiting.
    if [ "$(tmux display-message -t $SESSION -p '#{pane_dead}' 2>/dev/null)" = 1 ]; then
      tmux capture-pane -t $SESSION -p -S - | sed '/^$/d' >&2
      die "termantula exited"
    fi
    [ "$waited" -ge $((limit * 5)) ] && die "timed out after ${limit}s waiting for: ${text:-the status bar}"
    sleep 0.2; waited=$((waited + 1))
  done
}

case "${1:-}" in
  start) # start <address> [columns] [rows] [extra termantula flags...]
    [ $# -ge 2 ] || die "usage: driver.sh start <url-or-file> [columns] [rows] [flags...]"
    address=$2; columns=${3:-100}; rows=${4:-36}; shift $(( $# < 4 ? $# : 4 ))
    [ -x "$BIN" ] || die "$BIN is missing: run cargo build first"
    tmux kill-session -t $SESSION 2>/dev/null
    # -f /dev/null: ignore any ~/.tmux.conf. Status bar off, so every row is
    # the app's. remain-on-exit keeps the pane (and any error) if it exits.
    tmux -f /dev/null new-session -d -s $SESSION -x "$columns" -y "$rows" \
      env COLORTERM=truecolor TERM=tmux-256color RUST_LIB_BACKTRACE=0 "$BIN" "$address" "$@" \
      \; set -g status off \; set -g remain-on-exit on \; set -ga terminal-overrides ",*:RGB"
    wait_for "" 60
    ;;
  keys) # keys <tmux key names...>   e.g. keys Space j Tab Enter
    shift; tmux send-keys -t $SESSION "$@"; sleep 0.3 ;;
  wait) # wait <text> [seconds]
    [ $# -ge 2 ] || die "usage: driver.sh wait <text> [seconds]"
    wait_for "$2" "${3:-30}" ;;
  page-to) # page-to <text> [max pages]: press Space until <text> is on screen
    [ $# -ge 2 ] || die "usage: driver.sh page-to <text> [max pages]"
    for _ in $(seq 1 "${3:-100}"); do
      tmux capture-pane -t $SESSION -p | grep -qF -- "$2" && exit 0
      tmux send-keys -t $SESSION Space; sleep 0.25
    done
    die "never saw: $2" ;;
  text) # text: the screen as plain text
    tmux capture-pane -t $SESSION -p ;;
  shot) # shot <out.png> [light]: the screen, with its colours, as a PNG.
    # Drawn on a dark terminal; pass `light` after starting with --light-background.
    [ $# -ge 2 ] || die "usage: driver.sh shot <out.png> [light]"
    out=$2; light=(); [ "${3:-}" = light ] && light=(--light)
    work=$(mktemp -d)
    tmux capture-pane -t $SESSION -e -p > "$work/screen.ansi"
    python3 -I "$HERE/ansi2html.py" "${light[@]}" < "$work/screen.ansi" > "$work/screen.html"
    # Find Playwright and its Chromium even in a shell without the
    # session's NODE_PATH / PLAYWRIGHT_BROWSERS_PATH.
    browsers=${PLAYWRIGHT_BROWSERS_PATH:-}
    [ -z "$browsers" ] && [ -d /opt/pw-browsers ] && browsers=/opt/pw-browsers
    env NODE_PATH="${NODE_PATH:-$(npm root -g)}" ${browsers:+PLAYWRIGHT_BROWSERS_PATH="$browsers"} \
      node "$HERE/png.js" "$work/screen.html" "$out" && echo "$out"
    rm -rf "$work" ;;
  stop)
    tmux send-keys -t $SESSION q 2>/dev/null; sleep 0.3
    tmux kill-session -t $SESSION 2>/dev/null; true ;;
  *) die "commands: start, keys, wait, page-to, text, shot, stop (see SKILL.md)" ;;
esac
