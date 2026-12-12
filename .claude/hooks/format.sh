#!/usr/bin/env bash
# PostToolUse: format the file Claude just edited, so the fmt/biome gates stay green. Formats only
# that file (R31.1.19): rustfmt with its crate's edition (and, as rustfmt does, the modules the
# file declares), and biome's formatter, never its lint fixes (the gates run `biome check`).
# Runs from the file's own checkout, so worktrees use their own config. Never fails the edit.
export PATH=$HOME/.cargo/bin:$HOME/.bun/bin:$PATH
f=$(python3 -c 'import json,sys; print(json.load(sys.stdin).get("tool_input", {}).get("file_path", ""))')
[ -f "$f" ] || exit 0
cd "$(dirname "$f")" || exit 0
case "$f" in
  *.rs)
    # The edition of the nearest Cargo.toml that names one (the crate's), as `cargo fmt` passes it;
    # bounded by the folder depth.
    dir=$PWD edition=
    while [ -z "$edition" ] && [ "$dir" != / ]; do
      [ -f "$dir/Cargo.toml" ] &&
        edition=$(sed -n 's/^edition *= *"\([0-9]*\)".*/\1/p' "$dir/Cargo.toml" | head -n 1)
      dir=$(dirname "$dir")
    done
    if [ -n "$edition" ]; then
      rustfmt --edition "$edition" "$f" >/dev/null 2>&1
    else
      cargo fmt --all >/dev/null 2>&1  # no crate edition found: cargo picks each crate's
    fi ;;
  *.ts|*.tsx|*.json|*.css)
    root=$(git rev-parse --show-toplevel 2>/dev/null) || exit 0
    biome="$root/node_modules/.bin/biome"
    [ -x "$biome" ] || biome="$CLAUDE_PROJECT_DIR/node_modules/.bin/biome"
    (cd "$root" && "$biome" format --write --no-errors-on-unmatched "$f" >/dev/null 2>&1) ;;
esac
exit 0
