#!/usr/bin/env bash
# run_timed_starvation.sh: Run timed_starvation at depth=1 and depth=4
# for all 4 schedulers with consistent parameters.
# Results go to benchmarks/results/timed_starvation/
#
# Usage (from repo root):
#   bash benchmarks/run_timed_starvation.sh

set -euo pipefail

BINARY="./target/release/benchmarks"
RUNS="${RUNS:-10}"
DURATION=30
PAYLOAD=128
STEADY_DELAY=20
SCHEDULERS=(fifo rr mlfq cfs)
DEPTHS=(1 4)
OUT_DIR="benchmarks/results/timed_starvation"

die() { echo "ERROR: $*" >&2; exit 1; }

require_binaries() {
    [[ -x "$BINARY" ]]                 || die "benchmarks binary not found"
    [[ -x "./target/release/server" ]] || die "server binary not found"
}

kill_server() {
    pkill -f "target/release/server" 2>/dev/null || true
    sleep 0.3
}

run_one() {
    local sched=$1
    local depth=$2

    local notes="ts_d${depth}_${sched}"
    local src="benchmarks/results/${notes}_timed_starvation.csv"
    local dst="${OUT_DIR}/${sched}_d${depth}_timed_starvation.csv"

    kill_server
    rm -f vsfs.img

    echo "  $sched / depth=$depth  (runs=$RUNS duration=${DURATION}s)"
    "$BINARY" \
        --start-server \
        --scheduler       "$sched" \
        --notes           "$notes" \
        --runs            "$RUNS" \
        --duration-secs   "$DURATION" \
        --payload-size    "$PAYLOAD" \
        --pipeline-depth  "$depth" \
        --steady-delay-ms "$STEADY_DELAY" \
        timed-starvation 2>/dev/null \
    | grep --line-buffered "^\[timed_starvation" || true

    [[ -f "$src" ]] && mv "$src" "$dst"
}

require_binaries
mkdir -p "$OUT_DIR"

echo "============================================================"
echo " Timed Starvation (consistent parameters, all schedulers)"
echo " schedulers    : ${SCHEDULERS[*]}"
echo " depths        : ${DEPTHS[*]}"
echo " runs          : $RUNS  |  duration: ${DURATION}s  |  steady_delay: ${STEADY_DELAY}ms"
echo " output        : $OUT_DIR"
echo "============================================================"
echo ""

for depth in "${DEPTHS[@]}"; do
    echo "[ depth=$depth ]"
    for sched in "${SCHEDULERS[@]}"; do
        run_one "$sched" "$depth"
    done
    echo ""
done

kill_server
rm -f vsfs.img

echo "============================================================"
echo " Done. Results in $OUT_DIR/"
ls "$OUT_DIR"/*.csv | xargs -I{} basename {} | column
echo "============================================================"
