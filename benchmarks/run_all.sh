#!/usr/bin/env bash
# run_all.sh: Master script to reproduce all benchmark results for the paper.
# Runs all five benchmark suites in sequence.
#
# Total runtime: ~2.5 hours
#   run_full_comparison    ~15 min   (4 schedulers × 8 workloads, 5 runs × 1k ops)
#   run_scheduler_comparison ~10 min (asymmetric_flood + starvation@depth8 + contended)
#   run_highconf           ~55 min   (4 schedulers × 4 workloads, 20 runs × 5k ops)
#   run_timed_starvation   ~40 min   (4 schedulers × depth=1 and depth=4, 10 runs × 30s)
#   run_server_load        ~40 min   (4 schedulers × 4 workloads with CPU/memory sampling)
#
# Usage (from repo root):
#   bash benchmarks/run_all.sh
#
# Requires release binaries; build first:
#   cargo build --release

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

die() { echo "ERROR: $*" >&2; exit 1; }

[[ -x "./target/release/benchmarks" ]] || die "benchmarks binary not found; run 'cargo build --release'"
[[ -x "./target/release/server" ]]     || die "server binary not found; run 'cargo build --release'"

echo "============================================================"
echo " Full Benchmark Suite"
echo " Started: $(date)"
echo "============================================================"
echo ""

run_suite() {
    local name=$1
    local script=$2
    echo "------------------------------------------------------------"
    echo " Running: $name"
    echo " Script : $script"
    echo " Time   : $(date)"
    echo "------------------------------------------------------------"
    bash "$script"
    echo ""
}

run_suite "Full Comparison (4×8 workloads)"        benchmarks/run_full_comparison.sh
run_suite "Scheduler Comparison (asymmetric+depth8)" benchmarks/run_scheduler_comparison.sh
run_suite "High-Confidence (20 runs × 5k ops)"     benchmarks/run_highconf.sh
run_suite "Timed Starvation (depth=1 and depth=4)" benchmarks/run_timed_starvation.sh
run_suite "Server Load (CPU + memory)"             benchmarks/run_server_load.sh

echo "============================================================"
echo " All suites complete. Results in benchmarks/results/"
echo " Finished: $(date)"
echo "============================================================"
