# Gate accounting for scripts/gates.sh, sourced (and tested by scripts/test-scripts.sh with a fake
# `cargo` and `ps`). Needs $out (the log folder). Each gate prints one line; `failures` counts the
# failed ones.
failures=0

# run <name> <command…>: one gate, logged to $out/<name>.log.
run() {
  local name=$1; shift
  if "$@" >"$out/$name.log" 2>&1; then
    echo "ok    $name"
  else
    echo "FAIL  $name ($out/$name.log)"
    failures=$((failures + 1))
  fi
}

# fseventsd_note: macOS' file-event service's CPU, with a warning above 50% (R31.1.20). A
# saturated fseventsd delivers watch events late, so the watch tests (files::, registry::,
# theme::folder, session_watch) fail on such a host while the code is fine. Silent where there is
# no fseventsd (Linux). Never counts as a failure.
fseventsd_note() {
  local cpu
  cpu=$(ps -A -o %cpu= -o comm= | awk '$2 ~ /(^|\/)fseventsd$/ { print $1; exit }')
  [ -n "$cpu" ] || return 0
  if awk -v cpu="$cpu" 'BEGIN { exit !(cpu > 50) }'; then
    echo "WARN  fseventsd at ${cpu}% CPU: watch events come late, so a failing watch test may be"
    echo "      this host, not the code (R31.1.20; a reboot or \`sudo killall fseventsd\` resets it)"
  else
    echo "note  fseventsd at ${cpu}% CPU"
  fi
}

# mutants_verdict <name> <cargo-mutants status> <memwatch status>: its line, and the count.
# cargo-mutants exits 2 for missed mutants, 3 for timeouts, 4 when the unmutated tree fails;
# memwatch exits 3 when it stopped cargo-mutants (low memory), 1 when it could not read memory.
mutants_verdict() {
  local name=$1 status=$2 watch=$3 reason
  if [ "$watch" != 0 ]; then
    reason="stopped by the memory watchdog"
  else
    case $status in
      0) echo "ok    $name"; return 0 ;;
      2) reason="missed mutants" ;;
      3) reason="timeouts" ;;
      4) reason="baseline failed" ;;
      *) reason="cargo-mutants exited $status" ;;
    esac
  fi
  echo "FAIL  $name ($reason, $out/$name.log)"
  failures=$((failures + 1))
}

# mutants <name> <cargo mutants args…>: one cargo-mutants run, logged to $out/<name>.log, with the
# memory watchdog (scripts/memwatch.sh): a runaway mutant must not take the machine down.
mutants() {
  local name=$1 log=$out/$1.log watch=$out/$1-memwatch.log status run watcher watch_status; shift
  # In a process group of its own (`set -m`), which the watchdog stops by this pid: never another
  # agent's cargo-mutants, nor this script. Its stdin is not the terminal's, whose group it left.
  set -m
  TMPDIR=/var/tmp/hive-mutants cargo mutants --gitignore true -j "${MUTANTS_JOBS:-1}" "$@" \
    </dev/null >"$log" 2>&1 &
  run=$!
  set +m
  # Its own log: cargo-mutants writes at its own offset and would overwrite a line appended to its.
  scripts/memwatch.sh --pid "$run" "${GATES_MEM_MIN_KIB:-1500000}" "$watch" &
  watcher=$!
  # A Ctrl-C reaches only the terminal's group: pass it on to the run's group.
  trap "kill -TERM -- -$run $watcher 2>/dev/null; exit 130" INT TERM
  wait "$run"
  status=$?
  wait "$watcher"
  watch_status=$?
  trap - INT TERM
  mutants_verdict "$name" "$status" "$watch_status"
  sed 's/^/      /' "$watch" 2>/dev/null
  grep -E '^(MISSED|TIMEOUT|ERROR)|mutants tested' "$log" | sed 's/^/      /'
}
