#!/bin/bash
# drive.sh PAGE STEP... : runs the test build out of sight. shot:NAME saves to $OUT/NAME.png
cd "$(dirname "$0")/../test-app"; page=$1; shift; s=""; for a in "$@"; do case $a in shot:*) a="shot:$OUT/${a#shot:}.ppm";; esac; s="$s${s:+ }$a"; done
timeout 40 ./test.exe --page=$page "--drive=$s close" 2>/dev/null; echo "exit $?"
python -c "import sys,glob,os
from PIL import Image
for f in glob.glob(sys.argv[1]+'/*.ppm'): Image.open(f).save(f[:-3]+'png'); os.remove(f)" "$OUT"
