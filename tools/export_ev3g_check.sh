#!/bin/bash
# Export every example and the EV3-G probe set into out/ev3g-check/ (gitignored) for opening in
# real EV3-G 1.4.5, and build the .rbf files for the brick into out/brick/.
set -e
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
cargo build -q -p ev3s
ev3s="$root/target/debug/ev3s"
mkdir -p out/ev3g-check out/brick
for f in examples/*.ev3s; do
  n=$(basename "$f" .ev3s)
  "$ev3s" export-ev3 "$f" -o "out/ev3g-check/$n.ev3"
  "$ev3s" build "$f" -o "out/brick/$n.rbf"
done
"$ev3s" probes out/ev3g-check/probes
