#!/usr/bin/env bash
# run_highconf.sh: High-confidence re-run of the 4 key multi-client workloads.
# Uses RUNS=20 and OPS=5000 to tighten confidence intervals.
# Starvation uses OPS=1000 (rate-limited by 20ms sleep; higher ops take too long).
#
# Results go to benchmarks/results/highconf/ (separate from comparison/).
#
# Usage (from repo root):
#   bash benchmarks/run_highconf.sh
#
# Env overrides:
#   RUNS=10 bash benchmarks/run_highconf.sh

set -euo pipefail

BINARY="./target/release/benchmarks"
RUNS="${RUNS:-20}"
OPS_FAST=5000         # concurrent, contended, heavy_light
OPS_SLOW=1000         # starvation (rate-limited by 20ms sleep)
CLIENTS=4
PAYLOAD=128
PIPELINE_DEPTH=1
STEADY_DELAY=20
SCHEDULERS=(fifo rr mlfq cfs)
OUT_DIR="benchmarks/results/highconf"

die() { echo "ERROR: $*" >&2; exit 1; }

require_binaries() {
    [[ -x "$BINARY" ]]                 || die "benchmarks binary not found; run 'cargo build --release'"
    [[ -x "./target/release/server" ]] || die "server binary not found; run 'cargo build --release'"
}

kill_server() {
    pkill -f "target/release/server" 2>/dev/null || true
    sleep 0.3
}

run_one() {
    local sched=$1
    local workload=$2       # CLI subcommand  e.g. "heavy-light"
    local workload_file=$3  # filename stem   e.g. "heavy_light"
    local ops=$4
    local extra="${5:-}"

    local notes="hc_${sched}"
    local src="benchmarks/results/${notes}_${workload_file}.csv"
    local dst="${OUT_DIR}/${sched}_${workload_file}.csv"

    kill_server
    rm -f vsfs.img

    echo "  $sched / $workload  (runs=$RUNS ops=$ops)"
    # shellcheck disable=SC2086
    "$BINARY" \
        --start-server \
        --scheduler       "$sched" \
        --notes           "$notes" \
        --runs            "$RUNS" \
        --ops             "$ops" \
        --clients         "$CLIENTS" \
        --payload-size    "$PAYLOAD" \
        --pipeline-depth  "$PIPELINE_DEPTH" \
        --steady-delay-ms "$STEADY_DELAY" \
        $extra \
        "$workload" 2>/dev/null \
    | grep --line-buffered "^\[${workload_file}" || true

    [[ -f "$src" ]] && mv "$src" "$dst"
}

require_binaries
mkdir -p "$OUT_DIR"

echo "============================================================"
echo " High-Confidence Scheduler Comparison (key workloads only)"
echo " schedulers : ${SCHEDULERS[*]}"
echo " runs       : $RUNS"
echo " ops (fast) : $OPS_FAST  (concurrent / contended / heavy_light)"
echo " ops (slow) : $OPS_SLOW  (starvation, rate-limited by 20ms sleep)"
echo " output     : $OUT_DIR"
echo "============================================================"
echo ""

for sched in "${SCHEDULERS[@]}"; do
    echo "[ $sched ]"
    run_one "$sched" concurrent  concurrent  "$OPS_FAST"
    run_one "$sched" contended   contended   "$OPS_FAST"
    run_one "$sched" starvation  starvation  "$OPS_SLOW"
    run_one "$sched" heavy-light heavy_light "$OPS_FAST"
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
