#!/bin/bash
# Re-assemble tests/golden/*.lms with LEGO's assembler.jar (from reference/, not committed)
# and store the .rbf next to the sources. Needs Java.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
java=${JAVA:-/opt/homebrew/opt/openjdk/bin/java}
work="$root/target/lmsasm-golden"
mkdir -p "$work"
cp "$root/reference/lms2012/lmsasm/"{assembler.jar,assembler.logo,fileread.logo,startup.logo} "$work/"
cp "$root/reference/lms2012/vm-source/"{bytecodes.h,bytecodes.c} "$work/"
for f in "$root"/tests/golden/*.lms; do
  n=$(basename "$f" .lms)
  cp "$f" "$work/$n.lms"
  (cd "$work" && "$java" -jar assembler.jar "$n" | tail -1)
  cp "$work/$n.rbf" "$root/tests/golden/$n.rbf"
done
