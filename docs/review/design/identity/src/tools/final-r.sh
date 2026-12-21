#!/bin/sh
# The director's last step for R: compose the sheet from every layer, capture every scene with it, then refresh the
# figures that are drawn from the final glyphs and the final font.
#   final-r.sh <worktree> [port]
set -e
SRC=$(cd "$(dirname "$0")/.." && pwd)
ROOT=$(cd "$SRC/.." && pwd)
WT=$1; PORT=${2:-1879}
python3 "$SRC/dir/r/make.py" r
cd "$WT"
E2E_PORT=$PORT ID_KEY=r bunx playwright test -c e2e/inventory.config.ts --workers=3 inventory/identity.inv.ts inventory/identity-k1.inv.ts inventory/identity-k2.inv.ts 2>&1 | tail -2
# the theme scenes: R under its own pair, the built-in pair and the sample user theme (the "t type" scenes are not re-run:
# their pictures and numbers use D's cells and today's row on purpose)
for mode in own builtin user; do
  E2E_PORT=$PORT ID_KEY=r ID_THEME=$mode ID_OUT="$ROOT/identity/img/r" bunx playwright test -c e2e/inventory.config.ts --workers=3 inventory/identity-t.inv.ts -g "t themes" 2>&1 | tail -1
done
# the tab fix (the human, 2026-12-20): the same three scenes after (r), before (every layer but 60-tabs) and today
# (62-forms.css, the side panel's and Settings' plain header, is in r and not in rtb: its "before" pictures are the
# kept img/r/forms-before-*.webp, captured before that layer existed)
python3 "$SRC/dir/r/make.py" rtb 05-tokens 10-states 20-k1 30-k2 40-type 45-fallback 50-mark
for key in r rtb today; do
  E2E_PORT=$PORT ID_KEY=$key ID_OUT="$ROOT/identity/img/r" bunx playwright test -c e2e/inventory.config.ts --workers=3 inventory/identity-tabs.inv.ts 2>&1 | tail -1
done
# the alternative that was not chosen (Favo's icons, one colour per state), on the same final layers
python3 "$SRC/dir/r/colours/make7.py" > /dev/null
for k in a b c d; do
  E2E_PORT=$PORT ID_KEY=r7$k ID_OUT="$ROOT/identity/img/r/c7$k" bunx playwright test -c e2e/inventory.config.ts --workers=3 inventory/identity.inv.ts -g "main \\(|states \\(" 2>&1 | tail -1
done
cd "$SRC"
python3 dir/r/states/figs.py crops
python3 gen_logo.py && sh logo/raster2.sh && python3 gen_logo.py
python3 build.py
