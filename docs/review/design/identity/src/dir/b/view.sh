#!/bin/sh
# view.sh <png> <y> <h> <out.png>: a window of a tall picture, to read it
B=@ROOT@/identity-src/dir/b
printf '<!doctype html><style>body{margin:0}div{height:%spx;overflow:hidden}img{display:block;margin-top:-%spx}</style><div><img src="file://%s"></div>' "$3" "$2" "$1" > $B/_v.html
cd @WT@ && node @ROOT@/identity-src/tools/shot.mjs $B/_v.html "$4" 1440 "$3" "" 1 2>&1 | tail -1
