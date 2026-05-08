#!/usr/bin/env bash
# run_scheduler_comparison.sh: Run all scheduler comparison benchmarks.
# Produces CSV files in benchmarks/results/ for FIFO, RR, MLFQ, and CFS
# across the asymmetric_flood, starvation, and contended workloads.
#
# Usage (from repo root):
#   bash benchmarks/run_scheduler_comparison.sh
#
# Optional env overrides:
#   RUNS=3 DURATION=20 PIPELINE_DEPTH=8 bash benchmarks/run_scheduler_comparison.sh

set -euo pipefail

BINARY="./target/release/benchmarks"
RUNS="${RUNS:-5}"
DURATION="${DURATION:-30}"
PIPELINE_DEPTH="${PIPELINE_DEPTH:-8}"
PAYLOAD=128
SCHEDULERS=(fifo rr mlfq cfs)

die() { echo "ERROR: $*" >&2; exit 1; }

require_binary() {
    [[ -x "$BINARY" ]] || die "Binary not found: $BINARY; run 'cargo build --release' first."
    [[ -x "./target/release/server" ]] || die "Server binary not found; run 'cargo build --release' first."
}

kill_server() {
    pkill -f "target/release/server" 2>/dev/null || true
    sleep 0.3
}

run_workload() {
    local scheduler=$1
    local workload=$2
    local extra_args="${3:-}"

    kill_server
    rm -f vsfs.img

    echo "  $scheduler / $workload"
    # shellcheck disable=SC2086
    "$BINARY" \
        --start-server \
        --scheduler "$scheduler" \
        --notes "$scheduler" \
        --runs "$RUNS" \
        --payload-size "$PAYLOAD" \
        $extra_args \
        "$workload" 2>/dev/null \
    | grep "^\[${workload//-/_}" || true
}

require_binary
mkdir -p benchmarks/results

echo "============================================================"
echo " Scheduler Comparison Benchmark Suite"
echo " schedulers : ${SCHEDULERS[*]}"
echo " runs       : $RUNS"
echo " duration   : ${DURATION}s  (timed workloads)"
echo " depth      : $PIPELINE_DEPTH  (aggressive pipeline depth)"
echo " payload    : ${PAYLOAD}B"
echo "============================================================"
echo ""

# asymmetric_flood
# All 4 clients at full rate; 1 pipelined aggressive vs 3 synchronous steady.

echo "[ 1/3 ] asymmetric_flood  (pipeline_depth=$PIPELINE_DEPTH, ${DURATION}s)"
for sched in "${SCHEDULERS[@]}"; do
    run_workload "$sched" "asymmetric-flood" \
        "--pipeline-depth $PIPELINE_DEPTH --duration-secs $DURATION"
done
echo ""

# starvation
# 1 pipelined aggressive vs 3 sleeping steady clients (20ms delay).

echo "[ 2/3 ] starvation  (pipeline_depth=$PIPELINE_DEPTH, 1000 ops/client)"
for sched in "${SCHEDULERS[@]}"; do
    run_workload "$sched" "starvation" \
        "--pipeline-depth $PIPELINE_DEPTH --ops 1000"
done
echo ""

# contended
# 4 symmetric clients sharing 2 files.

echo "[ 3/3 ] contended  (4 symmetric clients, 1000 ops/client)"
for sched in "${SCHEDULERS[@]}"; do
    run_workload "$sched" "contended" \
        "--ops 1000"
done
echo ""

kill_server
rm -f vsfs.img

echo "============================================================"
echo " Done. Results written to benchmarks/results/"
echo ""
echo " Key files:"
for sched in "${SCHEDULERS[@]}"; do
    echo "   benchmarks/results/${sched}_asymmetric_flood.csv"
done
echo "============================================================"
