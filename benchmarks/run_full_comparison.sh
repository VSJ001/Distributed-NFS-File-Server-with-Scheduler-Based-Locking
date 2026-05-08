#!/usr/bin/env bash
# run_full_comparison.sh: Run all 8 baseline workloads for all 4 schedulers.
# Results are written to benchmarks/results/comparison/ (separate from baseline/).
#
# Usage (from repo root):
#   bash benchmarks/run_full_comparison.sh
#
# Env overrides:
#   RUNS=3 bash benchmarks/run_full_comparison.sh

set -euo pipefail

BINARY="./target/release/benchmarks"
RUNS="${RUNS:-5}"
OPS=1000
CLIENTS=4
PAYLOAD=128
PIPELINE_DEPTH=1
STEADY_DELAY=20
SCHEDULERS=(fifo rr mlfq cfs)
OUT_DIR="benchmarks/results/comparison"

die() { echo "ERROR: $*" >&2; exit 1; }

require_binaries() {
    [[ -x "$BINARY" ]]                   || die "benchmarks binary not found; run 'cargo build --release'"
    [[ -x "./target/release/server" ]]   || die "server binary not found; run 'cargo build --release'"
}

kill_server() {
    pkill -f "target/release/server" 2>/dev/null || true
    sleep 0.3
}

# Run one workload for one scheduler.
# The binary writes to benchmarks/results/{notes}_{workload}.csv.
# We use notes="cmp_{sched}" so files don't collide with existing data,
# then move the result into OUT_DIR as {sched}_{workload}.csv.
run_one() {
    local sched=$1
    local workload=$2        # CLI subcommand  e.g. "heavy-light"
    local workload_file=$3   # filename stem   e.g. "heavy_light"
    local extra="${4:-}"

    local notes="cmp_${sched}"
    local src="benchmarks/results/${notes}_${workload_file}.csv"
    local dst="${OUT_DIR}/${sched}_${workload_file}.csv"

    kill_server
    rm -f vsfs.img

    echo "  $sched / $workload"
    # shellcheck disable=SC2086
    "$BINARY" \
        --start-server \
        --scheduler  "$sched" \
        --notes      "$notes" \
        --runs       "$RUNS" \
        --ops        "$OPS" \
        --clients    "$CLIENTS" \
        --payload-size "$PAYLOAD" \
        --pipeline-depth "$PIPELINE_DEPTH" \
        --steady-delay-ms "$STEADY_DELAY" \
        $extra \
        "$workload" 2>/dev/null \
    | grep "^\[${workload_file}" || true

    [[ -f "$src" ]] && mv "$src" "$dst"
}

require_binaries
mkdir -p "$OUT_DIR"

echo "============================================================"
echo " Full Scheduler Comparison (all baseline workloads)"
echo " schedulers : ${SCHEDULERS[*]}"
echo " runs       : $RUNS  |  ops: $OPS  |  payload: ${PAYLOAD}B"
echo " output     : $OUT_DIR"
echo "============================================================"
echo ""

for sched in "${SCHEDULERS[@]}"; do
    echo "[ $sched ]"

    run_one "$sched" lookup        lookup
    run_one "$sched" read          read
    run_one "$sched" write         write
    run_one "$sched" mixed         mixed
    run_one "$sched" concurrent    concurrent
    run_one "$sched" contended     contended
    run_one "$sched" starvation    starvation
    run_one "$sched" heavy-light   heavy_light

    echo ""
done

kill_server
rm -f vsfs.img

echo "============================================================"
echo " Done. Results in $OUT_DIR/"
echo ""
echo " Files written:"
ls "$OUT_DIR"/*.csv | xargs -I{} basename {} | column
echo "============================================================"
