#!/bin/sh
# Shoots raster2.html's blocks at 1x and 2x into identity/img/logo/ (headless Chromium).
SRC=@ROOT@/identity-src
OUT=@ROOT@/identity/img/logo
cd @WT@ || exit 1
for id in sizes-d sizes-l spin-d spin-l mb-d mb-l mbv-d mbv-l dock-dkd dock-dkk cells-d cells-l; do
  node $SRC/tools/shot.mjs $SRC/logo/raster2.html $OUT/anel2-$id.png 1400 900 "#$id" 1 >/dev/null || echo "fail $id"
  case $id in sizes-*|spin-*|mb-*|mbv-*|cells-*) node $SRC/tools/shot.mjs $SRC/logo/raster2.html $OUT/anel2-$id@2x.png 1400 900 "#$id" 2 >/dev/null || echo "fail $id 2x";; esac
done
ls $OUT | grep anel2 | wc -l
