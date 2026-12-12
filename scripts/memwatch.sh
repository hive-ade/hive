#!/usr/bin/env bash
# Memory watchdog for scripts/gates.sh: stops the process <pid> when the available memory falls
# below <min-kib>, and appends why to <log>. Exits once that process is gone. It stops the
# process' group when the process leads one of its own (gates-lib.sh starts each cargo-mutants run
# so), or else the process alone: never another agent's run, nor its own group (the gates script).
# Checks every MEMWATCH_INTERVAL seconds (default 2). Exits 0 when the process ended by itself, 3
# when it stopped it for low memory, 1 when it stopped it because memory could not be read.
#   memwatch.sh --pid <pid> <min-kib> <log>
#   memwatch.sh --available        prints the available memory in KiB
# Linux: MemAvailable from /proc/meminfo. macOS: free, inactive and speculative pages from vm_stat
# (what can be reused without swapping; purgeable pages are left out, so it errs low).
set -u

available_kib() {
  case $(uname -s) in
    Darwin)
      vm_stat | awk '
        /page size of/ { size = $8 }
        /^Pages (free|inactive|speculative):/ { sub(/\.$/, "", $NF); pages += $NF }
        END { if (size > 0 && pages > 0) printf "%d\n", pages * size / 1024 }' ;;
    *) awk '/^MemAvailable:/ { print $2 }' /proc/meminfo ;;
  esac
}

if [ "${1:-}" = --available ]; then
  kib=$(available_kib)
  [[ $kib =~ ^[0-9]+$ ]] || { echo "memwatch: cannot read the available memory" >&2; exit 1; }
  echo "$kib"
  exit 0
fi

usage="usage: $0 --pid <pid> <min-kib> <log> | --available"
[ $# = 4 ] && [ "$1" = --pid ] || { echo "$usage" >&2; exit 2; }
pid=$2 min=$3 log=$4
# A positive pid only: `kill -- -0` or `-1` would reach far more than one run.
[[ $pid =~ ^[1-9][0-9]*$ && $min =~ ^[0-9]+$ ]] || { echo "$usage" >&2; exit 2; }

# stop: SIGTERM to the process' group when it leads one, else to the process alone.
stop() {
  if [ "$(ps -o pgid= -p "$pid" | tr -d ' ')" = "$pid" ]; then
    kill -TERM -- "-$pid" 2>/dev/null
  else
    kill -TERM "$pid" 2>/dev/null
  fi
}

while sleep "${MEMWATCH_INTERVAL:-2}"; do
  kill -0 "$pid" 2>/dev/null || exit 0
  kib=$(available_kib)
  if ! [[ $kib =~ ^[0-9]+$ ]]; then
    # Never fail silently (it used to error every 2 s on macOS, where /proc does not exist).
    echo "gates: memory watchdog cannot read the available memory, process $pid stopped" >>"$log"
    stop
    exit 1
  fi
  if [ "$kib" -lt "$min" ]; then
    echo "gates: memory low (${kib} KiB available), process $pid stopped" >>"$log"
    stop
    exit 3
  fi
done
