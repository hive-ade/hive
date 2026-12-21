#!/bin/sh
# cut.sh <png> <piece height>: writes <png>-N.png pieces to read
f=$1; ph=$2; h=$(sips -g pixelHeight "$f" | tail -1 | awk '{print $2}'); w=$(sips -g pixelWidth "$f" | tail -1 | awk '{print $2}'); i=0; y=0
while [ $y -lt $h ]; do c=$ph; [ $((y+c)) -gt $h ] && c=$((h-y)); sips -c $c $w --cropOffset $y 0 "$f" --out "${f%.png}-$i.png" >/dev/null 2>&1; i=$((i+1)); y=$((y+ph)); done; echo "$i pieces"
