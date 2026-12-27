#!/usr/bin/env bash
# The weekly mutation run of `main` (.github/workflows/mutants-full.yml), one slice of the mutants a
# week (TODO 36.21): every mutant at once no longer fits GitHub's 6 hours a job.
#   weekly-mutants.sh slice <list> [<k>|<k>/<n>]  choose the slice from `cargo mutants --list`'s
#                               output: this week's, or the one a manual run names. Prints the
#                               step outputs: slice, mutants, shards, skip, files and all
#   weekly-mutants.sh report    read the run's artifacts (mutants.out/, platforms/) and say what it
#                               proved, in the run's summary and, for a run on `main`, in the issue
#                               ci.sh `survivors` prints; exit 1 unless the run was clean
#
# How every mutant is covered, with no stored state:
#   - A file's slice is the checksum of its path modulo the number of slices, so a change to one
#     file never moves the mutants of another between slices, as numbering the mutants would. The
#     number of slices is the least whose largest slice fits CAPACITY: it grows with the code.
#   - The week's slice is the week number modulo the number of slices. Weeks are ISO weeks (from
#     Monday) counted without a restart at New Year, so consecutive weeks take consecutive slices.
#   - A rotation is clean when the latest runs, back to the first that was not clean, tested every
#     file that has mutants now. It is checked file by file, each run with the number of slices it
#     had, so a number that changed on the way cannot hide a file; and a run counts only for the
#     files that existed at its commit, so a new or renamed file waits for its own. What changes in
#     a file after its week was tested by the branch that changed it (mutants.yml).
# A run is clean when it succeeded, which needs every shard to have tested all of its mutants and
# none to have survived: anything else ends the rotation, an incomplete run too.
set -euo pipefail

SHARDS=17             # with the two macOS jobs and the Windows one, the free plan's 20 at once
SECONDS_PER_MUTANT=80 # measured 2026-12-26: 68 on average, 76 in the slowest shard
SHARD_MINUTES=240     # of the 360 GitHub allows
CAPACITY=$((SHARDS * SHARD_MINUTES * 60 / SECONDS_PER_MUTANT))
MOST_SLICES=52
MACOS_RUNS=4 # `cargo mutants` runs behind `platforms/macos`: two shards of two crates
WINDOWS_RUNS=1
HISTORY=60 # runs looked back at
TITLE="Weekly mutation testing: surviving mutants"

die() {
  echo "weekly-mutants.sh: $1" >&2
  exit "${2:-1}"
}

hash_of() { printf %s "$1" | cksum | cut -d' ' -f1; }

# "<hash> <mutants> <file>" for each file of a `cargo mutants --list` output.
sizes() {
  cut -d: -f1 "$1" | sort | uniq -c | while read -r count file; do
    echo "$(hash_of "$file") $count $file"
  done
}

# The number of slices for the `sizes` on stdin: the least with none empty and none over CAPACITY
# (over the largest file, when that alone is more).
slices() {
  awk -v cap="$CAPACITY" -v most="$MOST_SLICES" '
    { hash[NR] = $1; size[NR] = $2; if ($2 > cap) cap = $2 }
    END {
      for (n = 1; n <= most; n++) {
        split("", sum); used = 0; fits = 1
        for (i = 1; i <= NR; i++) {
          s = hash[i] % n
          if (!(s in sum)) used++
          sum[s] += size[i]
          if (sum[s] > cap) fits = 0
        }
        if (fits && used == n) { print n; exit }
      }
    }'
}

# The finished runs on `main` before this one, newest first: "<id> <commit> <conclusion>".
runs() {
  gh run list --workflow mutants-full.yml --branch main --limit "$HISTORY" \
    --json databaseId,headSha,status,conclusion \
    -q '.[] | select(.status == "completed") | "\(.databaseId) \(.headSha) \(.conclusion)"' |
    awk -v self="${GITHUB_RUN_ID:-}" '$1 != self'
}

# The slice a run tested to the end, from the name mutants-full.yml gives its jobs; nothing for a
# run that tested none (a week skipped).
slice_of() {
  gh api --paginate "repos/$GH_REPO/actions/runs/$1/jobs?per_page=100" \
    -q '.jobs[] | select(.conclusion == "success") | .name' |
    sed -n 's|^slice \([1-9][0-9]*/[1-9][0-9]*\) / gather$|\1|p'
}

# Of the files on stdin, those a clean run of slice $1 at commit $2 did not test.
not_tested_by() {
  local k=${1%/*} n=${1#*/} file
  while IFS= read -r file; do
    if [ $(($(hash_of "$file") % n + 1)) != "$k" ] ||
      ! git cat-file -e "$2:$file" 2>/dev/null </dev/null; then
      echo "$file"
    fi
  done
}

# Of the files $ALL, those no run of the rotation tested, this one ($SLICE, clean) included.
rotation_left() {
  local left past id sha conclusion slice
  left=$(not_tested_by "$SLICE" "$GITHUB_SHA" <<<"$ALL")
  past=$(runs) || return 1
  while read -r id sha conclusion; do
    [ -n "$left" ] && [ "$conclusion" = success ] || break
    slice=$(slice_of "$id") || return 1
    [ -n "$slice" ] || continue
    left=$(not_tested_by "$slice" "$sha" <<<"$left")
  done <<<"$past"
  printf %s "$left"
}

slice() {
  local list=$1 wanted=${2:-} n k chosen files skip=false past id sha conclusion
  [ -s "$list" ] || die "no mutants in $list"
  sizes "$list" >"$list.sizes"
  n=$(slices <"$list.sizes")
  [ -n "$n" ] || die "no number of slices up to $MOST_SLICES fits"
  if [ -z "$wanted" ]; then
    # 1970-01-01 was a Thursday: three days on, a week starts on Monday.
    k=$(((${WEEKLY_MUTANTS_NOW:-$(date +%s)} / 86400 + 3) / 7 % n + 1))
  else
    [[ $wanted =~ ^[1-9][0-9]{0,2}(/[1-9][0-9]{0,2})?$ ]] ||
      die "the slice is <k> or <k>/<n>, such as 2 or 7/100" 2
    k=${wanted%/*}
    [ "$k" = "$wanted" ] || n=${wanted#*/}
    [ "$k" -le "$n" ] || die "there are $n slices" 2
  fi
  chosen=$(awk -v k="$k" -v n="$n" '$1 % n + 1 == k' "$list.sizes")
  # Without files mutants.yml would test every mutant.
  [ -n "$chosen" ] || die "slice $k/$n holds no file"
  files=$(cut -d' ' -f3- <<<"$chosen")
  # Nothing new to test when `main` did not move since a clean run of this very slice (TODO 9.5).
  # A manual run always tests; when the runs cannot be read, so does the schedule.
  if [ "${GITHUB_EVENT_NAME:-}" = schedule ]; then
    past=$(runs) || past=""
    while read -r id sha conclusion; do
      [ "$sha" = "$GITHUB_SHA" ] && [ "$conclusion" = success ] || continue
      if [ "$(slice_of "$id" || true)" = "$k/$n" ]; then skip=true; fi
    done <<<"$past"
  fi
  echo "slice=$k/$n"
  echo "mutants=$(awk '{ n += $2 } END { print n }' <<<"$chosen")"
  echo "shards=$SHARDS"
  echo "skip=$skip"
  printf 'files<<END\n%s\nEND\n' "$files"
  printf 'all<<END\n%s\nEND\n' "$(cut -d' ' -f3- "$list.sizes")"
}

# "<cargo-mutants runs> <their mutants> <mutants tested> <seconds testing them>" under folder $1. A
# run cut short leaves an outcomes.json too, holding only what it had tested.
counted() {
  local runs=0 planned=0 tested=0 secs=0 list n
  while IFS= read -r list; do
    runs=$((runs + 1))
    planned=$((planned + $(jq length "$list")))
    n=$(jq -r '[.outcomes[] | select(.scenario != "Baseline")]
      | "\(length) \([.[].phase_results[].duration] | add // 0 | floor)"' \
      "${list%/*}/outcomes.json" 2>/dev/null) || n="0 0"
    tested=$((tested + ${n% *}))
    secs=$((secs + ${n#* }))
  done < <(find "$1" -name mutants.json 2>/dev/null)
  echo "$runs $planned $tested $secs"
}

# survivors <missed|timeout> <folder>…: the mutants listed there.
survivors() {
  local kind=$1
  shift
  find "$@" -name "$kind.txt" -exec cat {} + 2>/dev/null | tr -d '\r' || true
}

# verdict <job result> <complete: true|false> <folder>: clean, survivors, failed or incomplete.
verdict() {
  if [ "$2" != true ]; then
    echo incomplete
  elif [ -n "$(survivors missed "$3")$(survivors timeout "$3")" ]; then
    echo survivors
  elif [ "$1" = success ]; then
    echo clean
  else
    echo failed
  fi
}

report() {
  local runs planned tested secs complete one all_clean=true rotation=false left total open kind found
  : "${RUN:?}" "${GITHUB_SHA:?}" "${GH_REPO:?}"
  echo "Run: $RUN" >body.md
  echo >>body.md

  # The slice: as many mutants tested as `slice` counted, whatever the shards said of themselves.
  read -r runs planned tested secs < <(counted mutants.out/shards)
  complete=false
  if [ -n "${SLICE:-}" ] && [ "$tested" -gt 0 ] && [ "$tested" = "$MUTANTS" ]; then complete=true; fi
  one=$(verdict "${MUTANTS_RESULT:-}" "$complete" mutants.out/shards)
  [ "$one" = clean ] || all_clean=false
  if [ -z "${SLICE:-}" ]; then
    echo "- **Incomplete**: no slice was chosen, so nothing was tested." >>body.md
  else
    echo "- Slice $SLICE of the mutants at ${GITHUB_SHA:0:12}: $(say "$one" "$tested" "$MUTANTS")" >>body.md
    if [ "$tested" -gt 0 ]; then
      echo "  ($((secs / tested)) s a mutant; the slices are sized for $SECONDS_PER_MUTANT s)" >>body.md
    fi
  fi

  # The platforms' files, whole every week; a manual run of one slice leaves them out.
  platform macOS "${MACOS_RESULT:-}" "$MACOS_RUNS" platforms/macos
  platform Windows "${WINDOWS_RESULT:-}" "$WINDOWS_RUNS" platforms/windows

  if [ "$all_clean" = true ]; then
    total=$(wc -l <<<"$ALL" | tr -d ' ')
    if ! left=$(rotation_left); then
      echo "- Rotation: not known, the earlier runs could not be read." >>body.md
    elif [ -n "$left" ]; then
      echo "- Rotation: $(wc -l <<<"$left" | tr -d ' ') of $total files still to be tested by a clean run before this closes." >>body.md
    else
      echo "- Rotation: complete, all $total files tested with no survivor." >>body.md
      # Never closed by a run that left the platforms' files out.
      if [ "$MACOS_RESULT" = success ] && [ "$WINDOWS_RESULT" = success ]; then rotation=true; fi
    fi
  else
    echo "- Rotation: starts again, this run was not clean." >>body.md
    for kind in Missed Timeout; do
      found=$(survivors "$(tr '[:upper:]' '[:lower:]' <<<"$kind")" mutants.out/shards platforms)
      printf '\n%s:\n```\n%s\n```\n' "$kind" "${found:-(none among the mutants tested)}" >>body.md
    done
  fi
  cat body.md
  cat body.md >>"${GITHUB_STEP_SUMMARY:-/dev/null}"

  if [ "${GITHUB_REF:-}" != refs/heads/main ]; then
    echo "not on main: the issue is left as it is"
    [ "$all_clean" = true ]
    return
  fi
  open=$(gh issue list --state open --search "in:title \"$TITLE\"" --json number -q '.[0].number // empty')
  if [ -n "$open" ]; then
    gh issue comment "$open" --body-file body.md
    if [ "$rotation" = true ]; then gh issue close "$open"; fi
  elif [ "$all_clean" != true ]; then
    gh issue create --title "$TITLE" --body-file body.md
  fi
  [ "$all_clean" = true ]
}

# say <verdict> <tested> <planned>
say() {
  case $1 in
    clean) echo "no survivors, all $3 tested." ;;
    survivors) echo "survivors, listed below; all $3 tested." ;;
    failed) echo "all $3 tested and no survivor listed, but its job **failed**: see the run." ;;
    *) echo "**incomplete**, $2 of $3 tested. This says nothing about the others." ;;
  esac
}

# platform <name> <job result> <runs expected> <folder>: its line of the report.
platform() {
  local runs planned tested secs complete=false one
  if [ "$2" = skipped ] && [ -n "${ONE_SLICE:-}" ]; then
    echo "- $1's files: not in this run, which tested one slice by hand." >>body.md
    return
  fi
  read -r runs planned tested secs < <(counted "$4")
  if [ "$runs" = "$3" ] && [ "$tested" -gt 0 ] && [ "$tested" = "$planned" ]; then complete=true; fi
  one=$(verdict "$2" "$complete" "$4")
  [ "$one" = clean ] || all_clean=false
  echo "- $1's files: $(say "$one" "$tested" "$planned")" >>body.md
}

case "${1:-}" in
  slice) slice "${2:?list}" "${3:-}" ;;
  report) report ;;
  *) die "usage: weekly-mutants.sh slice <list> [<k>|<k>/<n>] | report" 2 ;;
esac
