#!/usr/bin/env bash
# R-G4 study batch (DR #58): non-holdout standard-tier banks from docs/retained_baselines.json.
set -u
cd "$(dirname "$0")/.."
B=target/release/arkhe
OUT=${OUT:-target/rg4}
mkdir -p "$OUT"
std_args() {
  case $1 in
    m4b) echo "--banks 5 --seed-offset 2420 --seeds 20" ;;
    *) echo "--banks 5 --seed-offset 20 --seeds 20" ;;
  esac
}
run() { # name suite extra...
  local name=$1 suite=$2; shift 2
  local st=$(date +%s)
  $B verify-$suite $(std_args $suite) "$@" --binding-trace "$OUT/$name.jsonl" \
    > "$OUT/$name.json" 2> "$OUT/$name.err"
  echo "$name rc=$? $(( $(date +%s)-st ))s" | tee -a "$OUT/timing.txt"
}
for s in m2a m2b m3 m4a m4b; do run "base_$s" $s; done
for s in m2a m3; do
  run "cap12_$s" $s --study-candidate-feature-cap 12
  run "cap24_$s" $s --study-candidate-feature-cap 24
  run "iter_$s" $s --study-candidate-iterative-deepening
  run "budget2_$s" $s --study-budget-scale 2
done
for s in m4a m4b; do
  run "budget2_$s" $s --study-budget-scale 2
done
echo ALL_DONE | tee -a "$OUT/timing.txt"
