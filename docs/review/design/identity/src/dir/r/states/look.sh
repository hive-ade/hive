#!/bin/sh
# look.sh <out name> <zoom> <block>...   -> <out>.png : the blocks at 1x, enlarged with hard pixels
SRC=@ROOT@/identity-src; D=$SRC/dir/r/states; W=@WT@
out=$1; k=$2; shift 2
cd $D && python3 glyphs.py >/dev/null && python3 sheet.py strip "$@" && cd $W && node $SRC/tools/shot.mjs $D/strip.html $D/strip-1x.png 1400 400 "#s" 1 >/dev/null && cd $D && python3 - "$k" <<'PY'
import sys, base64, struct
k = int(sys.argv[1]); b = open("strip-1x.png", "rb").read(); w, h = struct.unpack(">II", b[16:24])
open("z.html", "w").write(f'<!DOCTYPE html><body style="margin:0"><img id="z" src="data:image/png;base64,{base64.b64encode(b).decode()}" width="{w*k}" height="{h*k}" style="image-rendering:pixelated;display:block">')
print(w, h)
PY
cd $W && node $SRC/tools/shot.mjs $D/z.html $D/$out.png 3000 2000 "#z" 1 >/dev/null && echo $D/$out.png
