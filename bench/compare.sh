#!/usr/bin/env bash
# Compares two binaries on a private tmux server, typically upstream
# tmux-fingers (OLD) against tmux-pounce (NEW).
#
#   bench/compare.sh OLD_BINARY NEW_BINARY [RUNS]
#
# Reports the median of RUNS (default 30) for:
#   hints     time from `start` until the hints are on screen (benchmark mode)
#   config    one `load-config`, run on every tmux.conf reload
#   startup   one process start, paid on every key press in pounce mode
set -euo pipefail

OLD=$(realpath "$1")
NEW=$(realpath "$2")
RUNS=${3:-30}
SOCKET="pounce-bench-$$"
STATE=$(mktemp -d)
FIXTURE="$STATE/fixture.txt"

tmux_() { tmux -L "$SOCKET" "$@"; }
cleanup() {
  local path
  path=$(tmux_ display-message -p '#{socket_path}' 2>/dev/null || true)
  tmux_ kill-server 2>/dev/null || true
  [[ -n "$path" ]] && rm -f "$path"
  rm -rf "$STATE"
}
trap cleanup EXIT

# 16 lines of paths and SHAs, 80 matches.
for i in $(seq 0 15); do
  printf '/srv/app%d/f0.log %016x /srv/app%d/f2.log %016x /srv/app%d/f4.log\n' \
    "$i" "$((RANDOM * RANDOM * RANDOM))" "$i" "$((RANDOM * RANDOM))" "$i"
done >"$FIXTURE"

tmux_ -f /dev/null new-session -d -x 120 -y 30
tmux_ set-environment -g XDG_STATE_HOME "$STATE"
# Options for both, upstream reads @fingers-*.
for prefix in fingers pounce; do
  tmux_ set -g "@$prefix-use-system-clipboard" 0
  tmux_ set -g "@$prefix-benchmark-mode" 1
done

now_us() { echo $(($(date +%s%N) / 1000)); }

# Prints the median of the numbers on stdin.
median() { sort -n | awk '{ a[NR] = $1 } END { print a[int((NR + 1) / 2)] }'; }

measure() {
  local bin=$1 metric=$2 start
  for _ in $(seq "$RUNS"); do
    case $metric in
      hints)
        local pane
        pane=$(tmux_ new-window -d -P -F '#{pane_id}' "cat $FIXTURE; exec sleep 1000")
        sleep 0.1
        start=$(now_us)
        tmux_ run-shell "$bin start $pane"
        ;;
      config)
        start=$(now_us)
        tmux_ run-shell "$bin load-config"
        ;;
      startup)
        start=$(now_us)
        "$bin" version >/dev/null
        ;;
    esac
    echo $(($(now_us) - start))
  done | median
}

# Overhead of the measurement itself (run-shell, spawning a process, the
# timer), subtracted so only the binaries' own time remains.
overhead() {
  for _ in $(seq "$RUNS"); do
    start=$(now_us)
    "$@" >/dev/null
    echo $(($(now_us) - start))
  done | median
}
tmux_overhead=$(overhead tmux_ run-shell true)
process_overhead=$(overhead /usr/bin/true)

printf '%-8s %12s %12s %8s\n' metric old new speedup
for metric in hints config startup; do
  tmux_ run-shell "$OLD load-config"
  old=$(measure "$OLD" $metric)
  tmux_ run-shell "$NEW load-config"
  new=$(measure "$NEW" $metric)
  base=$tmux_overhead
  [[ $metric == startup ]] && base=$process_overhead
  old=$((old - base))
  new=$((new - base))
  awk -v m="$metric" -v o="$old" -v n="$new" \
    'BEGIN { printf "%-8s %9.1f ms %9.1f ms %7.1fx\n", m, o / 1000, n / 1000, o / n }'
done
