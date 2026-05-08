#!/usr/bin/env bash
# run_server_load.sh: Measure server CPU and memory usage during key workloads.
# Samples /proc/<pid>/stat and /proc/<pid>/status every 200ms while benchmark runs.
# Results go to benchmarks/results/server_load/
#
# Usage (from repo root):
#   bash benchmarks/run_server_load.sh

set -euo pipefail

BINARY="./target/release/benchmarks"
RUNS=5
OPS=5000
PAYLOAD=128
PIPELINE_DEPTH=1
STEADY_DELAY=20
SCHEDULERS=(fifo rr mlfq cfs)
WORKLOADS=(concurrent contended starvation heavy_light)
OUT_DIR="benchmarks/results/server_load"

die() { echo "ERROR: $*" >&2; exit 1; }

require_binaries() {
    [[ -x "$BINARY" ]]                 || die "benchmarks binary not found"
    [[ -x "./target/release/server" ]] || die "server binary not found"
}

kill_server() {
    pkill -f "target/release/server" 2>/dev/null || true
    sleep 0.3
}

# Sample CPU% and RSS for a PID at 200ms intervals, write to file
# Usage: sample_pid <pid> <outfile>
sample_pid() {
    local pid=$1
    local outfile=$2
    local prev_utime=0 prev_stime=0 prev_wall=0
    local hz
    hz=$(getconf CLK_TCK 2>/dev/null || echo 100)

    echo "timestamp_s,cpu_pct,rss_kb" > "$outfile"

    while kill -0 "$pid" 2>/dev/null; do
        local stat rss wall utime stime cpu_pct
        stat=$(cat "/proc/$pid/stat" 2>/dev/null) || break
        rss=$(awk '/VmRSS/{print $2}' "/proc/$pid/status" 2>/dev/null || echo 0)
        wall=$(date +%s%3N)  # ms

        # Fields 14 (utime) and 15 (stime) are 0-indexed from split
        utime=$(echo "$stat" | awk '{print $14}')
        stime=$(echo "$stat" | awk '{print $15}')

        if [[ $prev_wall -gt 0 ]]; then
            local d_cpu d_wall
            d_cpu=$(( (utime + stime) - (prev_utime + prev_stime) ))
            d_wall=$(( wall - prev_wall ))
            if [[ $d_wall -gt 0 ]]; then
                cpu_pct=$(awk "BEGIN{printf \"%.1f\", ($d_cpu * 1000.0 / $hz) / $d_wall * 100}")
            else
                cpu_pct=0
            fi
            echo "$(awk "BEGIN{printf \"%.3f\", $wall/1000}"),$cpu_pct,$rss" >> "$outfile"
        fi

        prev_utime=$utime
        prev_stime=$stime
        prev_wall=$wall
        sleep 0.2
    done
}

run_one() {
    local sched=$1
    local workload=$2
    local workload_file=$3

    local notes="sl_${sched}"
    local csv_src="benchmarks/results/${notes}_${workload_file}.csv"
    local csv_dst="${OUT_DIR}/${sched}_${workload_file}_perf.csv"
    local load_dst="${OUT_DIR}/${sched}_${workload_file}_load.csv"

    kill_server
    rm -f vsfs.img

    echo "  $sched / $workload"

    # Start benchmark (which starts the server internally)
    "$BINARY" \
        --start-server \
        --scheduler       "$sched" \
        --notes           "$notes" \
        --runs            "$RUNS" \
        --ops             "$OPS" \
        --payload-size    "$PAYLOAD" \
        --pipeline-depth  "$PIPELINE_DEPTH" \
        --steady-delay-ms "$STEADY_DELAY" \
        "$workload" 2>/dev/null \
    | grep --line-buffered "^\[${workload_file}" &
    local bench_pid=$!

    # Wait for server to appear then start sampling
    local server_pid=""
    for i in $(seq 1 20); do
        server_pid=$(pgrep -f "target/release/server" 2>/dev/null | head -1 || true)
        [[ -n "$server_pid" ]] && break
        sleep 0.1
    done

    if [[ -n "$server_pid" ]]; then
        sample_pid "$server_pid" "$load_dst" &
        local sampler_pid=$!
    fi

    wait "$bench_pid" || true
    [[ -n "${sampler_pid:-}" ]] && kill "$sampler_pid" 2>/dev/null || true

    [[ -f "$csv_src" ]] && mv "$csv_src" "$csv_dst"

    # Summarise load file
    if [[ -f "$load_dst" ]]; then
        local avg_cpu peak_cpu avg_rss peak_rss
        avg_cpu=$(awk  -F, 'NR>1 {s+=$2; n++} END {if(n>0) printf "%.1f", s/n; else print "N/A"}' "$load_dst")
        peak_cpu=$(awk -F, 'NR>1 && $2>m {m=$2} END {if(m!="") printf "%.1f", m; else print "N/A"}' "$load_dst")
        avg_rss=$(awk  -F, 'NR>1 {s+=$3; n++} END {if(n>0) printf "%.0f", s/n; else print "N/A"}' "$load_dst")
        peak_rss=$(awk -F, 'NR>1 && $3>m {m=$3} END {if(m!="") printf "%.0f", m; else print "N/A"}' "$load_dst")
        echo "     cpu: avg=${avg_cpu}%  peak=${peak_cpu}%  |  rss: avg=${avg_rss}KB  peak=${peak_rss}KB"
    fi
}

require_binaries
mkdir -p "$OUT_DIR"

echo "============================================================"
echo " Server Load Measurement"
echo " schedulers : ${SCHEDULERS[*]}"
echo " workloads  : ${WORKLOADS[*]}"
echo " runs       : $RUNS  |  ops: $OPS"
echo " output     : $OUT_DIR"
echo "============================================================"
echo ""

for sched in "${SCHEDULERS[@]}"; do
    echo "[ $sched ]"
    run_one "$sched" concurrent  concurrent
    run_one "$sched" contended   contended
    run_one "$sched" starvation  starvation
    run_one "$sched" heavy-light heavy_light
    echo ""
done

kill_server
rm -f vsfs.img

echo "============================================================"
echo " Done. Results in $OUT_DIR/"
echo "============================================================"
