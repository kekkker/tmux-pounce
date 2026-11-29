#!/usr/bin/env bash
# Compares seek mode with the bidirectional f motion of tmux-easy-motion, the
# way a user experiences it: keys go through a real tmux client. After prefix
# and s open the prompt, the time is taken from typing e until the hints are
# on screen.
#
#   bench/seek.sh EASY_MOTION_DIR POUNCE_BINARY [RUNS]
#
# EASY_MOTION_DIR is a clone of https://github.com/IngoMeyer441/tmux-easy-motion.
# Prints the median of RUNS (default 30) for each, minus the latency of the
# measurement itself (a key press echoed in the pane).
set -euo pipefail

EASY_MOTION=$(realpath "$1")
POUNCE=$(realpath "$2")
RUNS=${3:-30}
OUTER="seek-bench-$$"
INNER="seek-bench-inner-$$"
STATE=$(mktemp -d)
FIXTURE="$STATE/fixture.txt"
# Both tools draw hints in this style, so they are detected the same way.
HINT_STYLE="fg=green,bold"
HINT_SEQ=$'\e[1m\e[32m'

outer() { tmux -L "$OUTER" "$@"; }
inner() { tmux -L "$INNER" "$@"; }
stop_servers() {
  local socket path
  for socket in "$INNER" "$OUTER"; do
    path=$(tmux -L "$socket" display-message -p '#{socket_path}' 2>/dev/null || true)
    tmux -L "$socket" kill-server 2>/dev/null || true
    [[ -n "$path" ]] && rm -f "$path"
  done
  return 0
}
cleanup() {
  stop_servers
  rm -rf "$STATE"
}
trap cleanup EXIT

# 28 lines of prose, a little over 200 e's: two letter hints for both.
for i in $(seq 1 28); do
  printf 'line %02d: the quick brown fox jumps over the lazy dog, then sleeps\n' "$i"
done >"$FIXTURE"

cat >"$STATE/common.conf" <<EOF
set -g default-terminal tmux-256color
set -g status off
EOF
cat >"$STATE/pounce.conf" <<EOF
source-file $STATE/common.conf
set -g @pounce-hint-style '$HINT_STYLE'
set -g @pounce-seek-key s
run-shell "'$POUNCE' load-config"
EOF
cat >"$STATE/easy-motion.conf" <<EOF
source-file $STATE/common.conf
set -g @easy-motion-prefix s
set -g @easy-motion-default-motion bd-f
set -g @easy-motion-highlight-style '$HINT_STYLE'
set -g @easy-motion-highlight-2-first-style '$HINT_STYLE'
set -g @easy-motion-highlight-2-second-style '$HINT_STYLE'
run-shell '$EASY_MOTION/easy_motion.tmux'
EOF

now_us() { echo $(($(date +%s%N) / 1000)); }
median() { sort -n | awk '{ a[NR] = $1 } END { print a[int((NR + 1) / 2)] }'; }
wait_until() {
  local deadline=$((SECONDS + 10))
  until "$@"; do
    ((SECONDS < deadline)) || { echo "timed out waiting for: $*" >&2; exit 1; }
  done
}

screen() { outer capture-pane -p -e; }
hinted() { [[ $(screen) == *"$HINT_SEQ"* ]]; }
shows_fixture() { [[ $(screen) == *"line 28"* ]]; }
restored() {
  ! hinted && [[ $(inner list-windows | wc -l) == 1 ]] \
    && [[ $(inner display-message -p '#{client_key_table}') == root ]] \
    && [[ $(inner show-options -gv prefix) == C-b ]]
}
not_in_mode() { [[ $(inner display-message -p '#{pane_in_mode}') == 0 ]]; }
echoed() { [[ $(outer capture-pane -p) == *"$1"* ]]; }
# The prompt shows on the last line, which is otherwise empty.
prompting() { [[ -n $(outer capture-pane -p | tail -1) ]]; }

# An inner tmux configured with $1, attached in a pane of an outer tmux, so
# keys sent to the outer pane go through the inner client's key bindings.
start() {
  stop_servers
  outer -f /dev/null new-session -d -x 120 -y 31 \
    "env -u TMUX XDG_STATE_HOME=$STATE tmux -L $INNER -f $1 new-session 'cat $FIXTURE; exec cat'"
  wait_until shows_fixture
  sleep 1
}

measure_seek() {
  local start
  for run in $(seq 0 "$RUNS"); do
    outer send-keys C-b s
    wait_until prompting
    start=$(now_us)
    outer send-keys e
    wait_until hinted
    # The first run warms up caches, it is not counted.
    ((run > 0)) && echo $(($(now_us) - start))
    outer send-keys Escape
    wait_until restored
    # easy-motion leaves the pane in copy mode, start every run outside it.
    inner send-keys -X cancel 2>/dev/null || true
    wait_until not_in_mode
  done | median
}

# A key typed into the pane and echoed back: tmux, the tty and the polling.
measure_echo() {
  local start
  for run in $(seq 1 "$RUNS"); do
    start=$(now_us)
    outer send-keys "x$run"
    wait_until echoed "x$run"
    echo $(($(now_us) - start))
  done | median
}

start "$STATE/common.conf"
echo_latency=$(measure_echo)
start "$STATE/pounce.conf"
pounce=$(measure_seek)
start "$STATE/easy-motion.conf"
easy_motion=$(measure_seek)

pounce=$((pounce - echo_latency))
easy_motion=$((easy_motion - echo_latency))
awk -v e="$easy_motion" -v p="$pounce" -v l="$echo_latency" 'BEGIN {
  printf "%-12s %9.1f ms\n%-12s %9.1f ms\n%-12s %8.1fx\n(measurement latency %.1f ms subtracted)\n",
    "easy-motion", e / 1000, "tmux-pounce", p / 1000, "speedup", e / p, l / 1000
}'
