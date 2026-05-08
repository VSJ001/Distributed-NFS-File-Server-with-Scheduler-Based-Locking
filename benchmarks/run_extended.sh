#!/usr/bin/env bash
# =============================================================================
# run_extended.sh
#
# Extended benchmark suite for Sprint 4 features:
#   1. Scheduler / file locking: compares baseline vs scheduler JFI
#   2. Multi-client scalability: sweeps client count 1, 2, 4, 8
#   3. Persistence:              writes data, restarts server, verifies data
#
# Prerequisites:
#   cargo build --release -p server -p benchmarks -p client
#
# Usage:
#   ./benchmarks/run_extended.sh [--locking] [--scalability] [--persistence] [--all]
#
# Run from the repository root.
# =============================================================================

set -euo pipefail

# ---------------------------------------------------------------------------
# Config
# ---------------------------------------------------------------------------
SERVER_BIN="./target/release/server"
CLIENT_BIN="./target/release/client"
BENCH_BIN="./target/release/benchmarks"
RESULTS_DIR="benchmarks/results"
SERVER_LOG="/tmp/vsfs_server.log"

RUNS=5
OPS=1000
PAYLOAD=512          # bytes
SCALE_CLIENTS=(1 2 4 8)   # client counts for scalability sweep

# ---------------------------------------------------------------------------
# Colours
# ---------------------------------------------------------------------------
GREEN='\033[0;32m'
RED='\033[0;31m'
YELLOW='\033[1;33m'
NC='\033[0m'

pass() { echo -e "${GREEN}[PASS]${NC} $*"; }
fail() { echo -e "${RED}[FAIL]${NC} $*"; }
info() { echo -e "${YELLOW}[INFO]${NC} $*"; }

# ---------------------------------------------------------------------------
# Server lifecycle helpers
# ---------------------------------------------------------------------------
SERVER_PID=""

start_server() {
    info "Starting server..."
    if lsof -ti:7878 > /dev/null 2>&1; then
        info "Port 7878 already in use, killing existing process"
        kill "$(lsof -ti:7878)" 2>/dev/null || true
        sleep 1
    fi
    $SERVER_BIN > "$SERVER_LOG" 2>&1 &
    SERVER_PID=$!

    # Wait up to 5 seconds for server to accept connections
    local deadline=$((SECONDS + 5))
    while [ $SECONDS -lt $deadline ]; do
        if grep -q "listening" "$SERVER_LOG" 2>/dev/null; then
            info "Server up (PID $SERVER_PID)"
            return 0
        fi
        sleep 0.2
    done
    fail "Server did not start within 5 seconds"
    cat "$SERVER_LOG"
    exit 1
}

stop_server() {
    if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
        info "Stopping server (PID $SERVER_PID)"
        kill "$SERVER_PID" 2>/dev/null || true
        wait "$SERVER_PID" 2>/dev/null || true
        SERVER_PID=""
    fi
}

# Always clean up the server on exit
trap stop_server EXIT

# ---------------------------------------------------------------------------
# Client helper: pipes commands to the client binary and returns stdout
# ---------------------------------------------------------------------------
client_cmd() {
    # Usage: client_cmd "cmd1" "cmd2" ...
    # Each argument is one command line sent to the client REPL.
    # The client banner/prompt lines are stripped; only response lines returned.
    local cmds
    cmds=$(printf '%s\n' "$@"; echo "exit")
    echo "$cmds" | $CLIENT_BIN 2>/dev/null \
        | grep -v "^Team\|^Commands\|^Type\|^> \|^ -\|^$" || true
}

# ---------------------------------------------------------------------------
# Helper: require binary exists
# ---------------------------------------------------------------------------
require_bin() {
    if [ ! -x "$1" ]; then
        fail "$1 not found. Run: cargo build --release -p server -p benchmarks -p client"
        exit 1
    fi
}

# ===========================================================================
# SECTION 1: Scheduler / File Locking
# ===========================================================================
run_locking() {
    echo ""
    echo "==========================================================="
    echo " SECTION 1: Scheduler / File Locking Benchmark"
    echo " Compares baseline contended JFI vs post-scheduler JFI"
    echo "==========================================================="

    require_bin "$SERVER_BIN"
    require_bin "$BENCH_BIN"
    mkdir -p "$RESULTS_DIR"

    start_server

    info "Running scheduler benchmark, contended workload ($RUNS runs, $OPS ops, 4 clients)"
    $BENCH_BIN \
        --runs "$RUNS" \
        --ops "$OPS" \
        --clients 4 \
        --payload-size "$PAYLOAD" \
        --notes scheduler \
        contended

    info "Running scheduler benchmark, concurrent workload ($RUNS runs, $OPS ops, 4 clients)"
    $BENCH_BIN \
        --runs "$RUNS" \
        --ops "$OPS" \
        --clients 4 \
        --payload-size "$PAYLOAD" \
        --notes scheduler \
        concurrent

    stop_server

    # -----------------------------------------------------------------------
    # Compare JFI: baseline vs scheduler
    # -----------------------------------------------------------------------
    echo ""
    info "=== JFI Comparison (Jain's Fairness Index, closer to 1.0 = fairer) ==="

    local baseline_csv="$RESULTS_DIR/baseline_contended.csv"
    local scheduler_csv="$RESULTS_DIR/scheduler_contended.csv"

    if [ -f "$baseline_csv" ] && [ -f "$scheduler_csv" ]; then
        echo "Baseline contended JFI (mean across runs):"
        tail -n +2 "$baseline_csv" | awk -F',' '{sum+=$14; count++} END {printf "  %.4f\n", sum/count}'

        echo "Scheduler contended JFI (mean across runs):"
        tail -n +2 "$scheduler_csv" | awk -F',' '{sum+=$14; count++} END {printf "  %.4f\n", sum/count}'

        echo ""
        info "Per-client throughput details saved to:"
        echo "  $RESULTS_DIR/baseline_contended_per_client.csv"
        echo "  $RESULTS_DIR/scheduler_contended_per_client.csv"
    else
        info "One or both CSV files not found; run baseline first with --notes baseline"
    fi
}

# ===========================================================================
# SECTION 2: Multi-client Scalability Sweep
# ===========================================================================
run_scalability() {
    echo ""
    echo "==========================================================="
    echo " SECTION 2: Multi-client Scalability Sweep"
    echo " Client counts: ${SCALE_CLIENTS[*]}"
    echo "==========================================================="

    require_bin "$SERVER_BIN"
    require_bin "$BENCH_BIN"
    mkdir -p "$RESULTS_DIR"

    local NOTES="scale_baseline"
    info "Using notes label: $NOTES  (change NOTES variable above as needed)"

    start_server

    for n in "${SCALE_CLIENTS[@]}"; do
        info "--- $n client(s) ---"

        # Concurrent: each client owns its own file (no contention)
        $BENCH_BIN \
            --runs "$RUNS" \
            --ops "$OPS" \
            --clients "$n" \
            --payload-size "$PAYLOAD" \
            --notes "${NOTES}_c${n}" \
            concurrent

        # Contended: all clients share 2 files (resource contention)
        $BENCH_BIN \
            --runs "$RUNS" \
            --ops "$OPS" \
            --clients "$n" \
            --payload-size "$PAYLOAD" \
            --notes "${NOTES}_c${n}" \
            contended
    done

    stop_server

    # -----------------------------------------------------------------------
    # Print scalability summary
    # -----------------------------------------------------------------------
    echo ""
    info "=== Scalability Summary (concurrent, throughput ops/s, mean across runs) ==="
    printf "%-10s %-15s %-15s %-10s\n" "Clients" "Throughput(ops/s)" "Avg Lat(ms)" "JFI"
    for n in "${SCALE_CLIENTS[@]}"; do
        local csv="$RESULTS_DIR/${NOTES}_c${n}_concurrent.csv"
        if [ -f "$csv" ]; then
            tail -n +2 "$csv" | awk -F',' -v c="$n" \
                '{thr+=$7; lat+=$8; jfi+=$14; count++}
                 END {printf "%-10s %-15.1f %-15.4f %-10.4f\n", c, thr/count, lat/count, jfi/count}'
        else
            printf "%-10s %s\n" "$n" "(no data)"
        fi
    done

    echo ""
    info "=== Scalability Summary (contended, JFI, mean across runs) ==="
    printf "%-10s %-15s %-15s %-10s\n" "Clients" "Throughput(ops/s)" "Avg Lat(ms)" "JFI"
    for n in "${SCALE_CLIENTS[@]}"; do
        local csv="$RESULTS_DIR/${NOTES}_c${n}_contended.csv"
        if [ -f "$csv" ]; then
            tail -n +2 "$csv" | awk -F',' -v c="$n" \
                '{thr+=$7; lat+=$8; jfi+=$14; count++}
                 END {printf "%-10s %-15.1f %-15.4f %-10.4f\n", c, thr/count, lat/count, jfi/count}'
        else
            printf "%-10s %s\n" "$n" "(no data)"
        fi
    done
}

# ===========================================================================
# SECTION 3: Persistence Verification
# ===========================================================================
run_persistence() {
    echo ""
    echo "==========================================================="
    echo " SECTION 3: Persistence Test"
    echo " Writes files, restarts server, verifies data survives"
    echo "==========================================================="

    require_bin "$SERVER_BIN"
    require_bin "$CLIENT_BIN"

    local PERSIST_LOG="$RESULTS_DIR/persistence_test.txt"
    mkdir -p "$RESULTS_DIR"
    : > "$PERSIST_LOG"

    local PASS=0
    local FAIL=0

    log_result() {
        echo "$*" | tee -a "$PERSIST_LOG"
    }

    start_server
    sleep 0.5

    # -----------------------------------------------------------------------
    # Phase 1: Write known data to several files
    # -----------------------------------------------------------------------
    info "Phase 1: Writing test files..."

    local file_data=(
        "/persist_file_a hello_from_sprint4"
        "/persist_file_b the_scheduler_is_fair"
        "/persist_file_c data_survives_restart"
    )

    declare -A ino_map

    for entry in "${file_data[@]}"; do
        local path
        local data
        path=$(echo "$entry" | awk '{print $1}')
        data=$(echo "$entry" | awk '{print $2}')

        local out
        out=$(client_cmd "create $path" "exit" 2>/dev/null || true)
        local ino
        ino=$(echo "$out" | grep "^inode:" | awk '{print $2}' | head -1)

        if [ -z "$ino" ]; then
            fail "Could not create $path"
            log_result "FAIL: create $path, no inode returned"
            FAIL=$((FAIL + 1))
            continue
        fi

        # Write data using the inode
        local write_out
        write_out=$(client_cmd "write $ino $data" "exit" 2>/dev/null || true)
        if echo "$write_out" | grep -q "wrote"; then
            info "  Created $path (ino $ino), wrote '$data'"
            ino_map["$path"]="$ino:$data"
            log_result "WRITE $path ino=$ino data=$data OK"
        else
            fail "Write failed for $path (ino $ino)"
            log_result "FAIL: write $path ino=$ino, $write_out"
            FAIL=$((FAIL + 1))
        fi
    done

    # -----------------------------------------------------------------------
    # Phase 2: Restart the server (simulates process restart, disk survives)
    # -----------------------------------------------------------------------
    info "Phase 2: Restarting server..."
    stop_server
    sleep 1
    start_server
    sleep 0.5
    info "Server restarted; verifying data persists in vsfs.img"

    # -----------------------------------------------------------------------
    # Phase 3: Read back and verify
    # -----------------------------------------------------------------------
    info "Phase 3: Verifying data after restart..."

    for entry in "${file_data[@]}"; do
        local path
        local expected_data
        path=$(echo "$entry" | awk '{print $1}')
        expected_data=$(echo "$entry" | awk '{print $2}')

        # Look up the path to verify directory entry persisted
        local lookup_out
        lookup_out=$(client_cmd "lookup $path" "exit" 2>/dev/null || true)
        local ino
        ino=$(echo "$lookup_out" | grep "^inode:" | awk '{print $2}' | head -1)

        if [ -z "$ino" ]; then
            fail "lookup $path: file not found after restart"
            log_result "FAIL: lookup $path, not found after restart"
            FAIL=$((FAIL + 1))
            continue
        fi

        # Read back the data
        local read_out
        read_out=$(client_cmd "read $ino" "exit" 2>/dev/null || true)
        # Strip null bytes and whitespace that may trail the on-disk block
        local actual_data
        actual_data=$(echo "$read_out" | tr -d '\0' | tr -d '\n' | sed 's/[[:space:]]*$//')

        if echo "$actual_data" | grep -q "$expected_data"; then
            pass "  $path: data matches ('$expected_data')"
            log_result "PASS: $path ino=$ino data='$expected_data', verified after restart"
            PASS=$((PASS + 1))
        else
            fail "  $path: expected '$expected_data', got '$actual_data'"
            log_result "FAIL: $path ino=$ino expected='$expected_data' got='$actual_data'"
            FAIL=$((FAIL + 1))
        fi
    done

    # -----------------------------------------------------------------------
    # Phase 4: Measure cold-read latency (first reads after restart = no cache)
    # -----------------------------------------------------------------------
    info "Phase 4: Cold-read latency after restart (no OS page cache warmup)..."

    local COLD_READ_OPS=200
    local path_for_cold_read="/persist_file_a"
    local ino_after_restart
    ino_after_restart=$(client_cmd "lookup $path_for_cold_read" "exit" 2>/dev/null \
        | grep "^inode:" | awk '{print $2}' | head -1)

    if [ -n "$ino_after_restart" ]; then
        $BENCH_BIN \
            --runs 3 \
            --ops "$COLD_READ_OPS" \
            --payload-size "$PAYLOAD" \
            --notes cold_restart \
            read \
            || info "  (cold read benchmark skipped, file not compatible with payload size)"
        info "  Cold-read results saved to $RESULTS_DIR/cold_restart_read.csv"
    else
        info "  Skipping cold-read latency (file lookup failed)"
    fi

    stop_server

    # -----------------------------------------------------------------------
    # Summary
    # -----------------------------------------------------------------------
    echo ""
    info "=== Persistence Test Summary ==="
    echo "  Passed: $PASS"
    echo "  Failed: $FAIL"
    echo "  Full log: $PERSIST_LOG"

    if [ "$FAIL" -eq 0 ]; then
        pass "All persistence checks passed"
    else
        fail "$FAIL persistence check(s) failed; review $PERSIST_LOG"
        return 1
    fi
}

# ===========================================================================
# Argument parsing
# ===========================================================================
if [ $# -eq 0 ]; then
    echo "Usage: $0 [--locking] [--scalability] [--persistence] [--all]"
    echo ""
    echo "  --locking       Section 1: compare baseline vs scheduler JFI"
    echo "  --scalability   Section 2: sweep client count 1/2/4/8"
    echo "  --persistence   Section 3: restart server, verify data survives"
    echo "  --all           Run all three sections"
    exit 0
fi

require_bin "$SERVER_BIN"
require_bin "$BENCH_BIN"
require_bin "$CLIENT_BIN"

for arg in "$@"; do
    case $arg in
        --locking)      run_locking ;;
        --scalability)  run_scalability ;;
        --persistence)  run_persistence ;;
        --all)
            run_locking
            run_scalability
            run_persistence
            ;;
        *)
            echo "Unknown argument: $arg"
            echo "Usage: $0 [--locking] [--scalability] [--persistence] [--all]"
            exit 1
            ;;
    esac
done

echo ""
pass "run_extended.sh complete. Results in $RESULTS_DIR/"
