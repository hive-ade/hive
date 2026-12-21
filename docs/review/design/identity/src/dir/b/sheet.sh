#!/bin/sh
# contact sheet of direction B's pictures: sh sheet.sh <dark|light> <out.png> scene...
ap=$1; out=$2; shift 2
I=@ROOT@/identity/img/b
{ echo '<!doctype html><meta charset="utf-8"><style>body{margin:0;background:#777;display:grid;grid-template-columns:1fr 1fr;gap:6px;padding:6px}img{width:100%;display:block}</style>'
for s in "$@"; do echo "<img src=\"file://$I/$s-$ap.webp\">"; done; } > @ROOT@/identity-src/dir/b/_sheet.html
cd @WT@ && node @ROOT@/identity-src/tools/shot.mjs @ROOT@/identity-src/dir/b/_sheet.html "$out" 2000 1000 full 1 2>&1 | tail -1
