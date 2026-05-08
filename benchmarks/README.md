# Benchmarks

Automated performance measurement rig for the distributed file server.
All benchmarks are external black-box clients — they communicate with the
server over UDP exactly as a real client would, and measure it purely from
the outside.

## Prerequisites

1. Build the server in release mode:
   ```
   cargo build --release -p server
   ```

2. The server writes to `vsfs.img` in the working directory. Run benchmarks
   from the repository root so the image path resolves correctly.

## Running the benchmarks

Start the server manually in one terminal, then run benchmarks in another:

```bash
# Terminal 1 — start the server
./target/release/server

# Terminal 2 — run all workloads (5 runs each, default settings)
cargo run --release -p benchmarks -- all

# Or start the server automatically and run everything
cargo run --release -p benchmarks -- --start-server all
```

### Subcommands

| Subcommand   | What it measures |
|---|---|
| `lookup`     | Metadata performance — repeated `LOOKUP /` |
| `read`       | Read throughput — repeated reads of the same file |
| `write`      | Write throughput — repeated overwrites of the same file |
| `mixed`      | Realistic mixed workload (40% lookup / 30% read / 20% write / 10% create+rm) |
| `concurrent` | N independent clients each owning their own file (no contention) |
| `contended`  | N clients sharing 2 files — forces server-side resource contention |
| `starvation` | 1 aggressive client (tight loop) vs 3 steady clients (delay between writes) — demonstrates write starvation under FIFO |
| `heavy_light`| 1 heavy client (40KB payload) vs 3 light clients (128B) — shows per-client throughput imbalance |
| `all`        | Runs all eight workloads in sequence |

### Key flags

| Flag | Default | Description |
|---|---|---|
| `--runs N` | 5 | Number of timed runs per workload |
| `--ops N` | 1000 | Operations per run (per client for concurrent/contended/starvation) |
| `--clients N` | 4 | Number of concurrent clients |
| `--payload-size N` | 128 | Read/write payload size in bytes |
| `--steady-delay-ms N` | 20 | Delay (ms) between writes for steady clients in the starvation workload |
| `--notes LABEL` | `baseline` | Label written to every CSV row and used as the output filename prefix |
| `--start-server` | off | Spawn the release server binary automatically |

### Starvation workload configuration

Use `--steady-delay-ms` to control the imbalance between the aggressive and steady clients:

```bash
# Default: steady clients wait 20ms between writes
cargo run --release -p benchmarks -- --notes baseline starvation

# Mild imbalance: steady clients wait 10ms
cargo run --release -p benchmarks -- --notes baseline --steady-delay-ms 10 starvation

# Strong imbalance: steady clients wait 50ms
cargo run --release -p benchmarks -- --notes baseline --steady-delay-ms 50 starvation
```

## Output files

All CSV files are written to `benchmarks/results/`. The directory is created
automatically if it does not exist.

| File | Contents |
|---|---|
| `{notes}_lookup.csv` | Aggregate per-run summary for lookup workload |
| `{notes}_read.csv` | Aggregate per-run summary for read workload |
| `{notes}_write.csv` | Aggregate per-run summary for write workload |
| `{notes}_mixed.csv` | Aggregate per-run summary for mixed workload |
| `{notes}_concurrent.csv` | Aggregate per-run summary for concurrent workload |
| `{notes}_contended.csv` | Aggregate per-run summary for contended workload |
| `{notes}_starvation.csv` | Aggregate per-run summary for starvation workload |
| `{notes}_heavy_light.csv` | Aggregate per-run summary for heavy/light payload workload |

### Aggregate CSV columns

| Column | Unit | Description |
|---|---|---|
| `test_name` | — | Workload name |
| `run` | — | Run index (1-based) |
| `clients` | count | Number of concurrent clients |
| `operation` | — | Operation(s) performed |
| `count` | ops | Total operations timed |
| `total_time_ms` | ms | Wall-clock time for the measured run |
| `throughput_ops_s` | ops/s | Operations per second |
| `throughput_mb_s` | MB/s | Data throughput (read+write bytes / wall time); 0 for lookup |
| `avg_latency_ms` | ms | Mean per-operation latency |
| `stddev_latency_ms` | ms | Population standard deviation of latency |
| `p50_latency_ms` | ms | Median latency |
| `p95_latency_ms` | ms | 95th-percentile latency |
| `p99_latency_ms` | ms | 99th-percentile (tail) latency |
| `jains_fairness_index` | 0–1 | JFI over per-client throughputs; 1.0 for single-client workloads |
| `jains_fairness_index_latency` | 0–1 | JFI over per-client average latencies; a low value means one client is being systematically delayed |
| `notes` | — | Label passed via `--notes` |

## Methodology

- **Warmup:** Each workload performs 50 un-timed operations before the clock
  starts to eliminate cold-start noise (unwarmed OS page cache, socket setup).
- **Multiple runs:** 5 runs per configuration by default. Use the mean and
  stddev across runs for paper tables.
- **Independent variables:** payload size (`--payload-size`), client count
  (`--clients`), workload type (subcommand).
- **Dependent variables:** ops/s, MB/s, latency percentiles, JFI.
- **Controlled environment:** run on the same machine with no other significant
  load; document VM specs alongside the results.
- **Raw data:** all individual run rows are kept in the CSV files —
  nothing is discarded.

## Jain's Fairness Index

JFI = (Σ xᵢ)² / (n × Σ xᵢ²) where xᵢ is the throughput of client i.

- **1.0** — all clients received exactly equal service (perfectly fair)
- **1/n** — one client received all the service (completely unfair)

The `jains_fairness_index` column in each CSV reports JFI over per-client
throughputs for that run. For single-client workloads (lookup, read, write,
mixed) this is always 1.0. For multi-client workloads (concurrent, contended,
starvation, heavy_light) it reflects real fairness - a value close to 1.0
means all clients received equal service; a low value indicates starvation.

## Extended scheduler comparison

The extended benchmark sweep runs with 4 clients and 128-byte payloads,
testing all four schedulers (FIFO, RR, MLFQ, CFS) across an expanded
workload set.

### Additional workloads

| Subcommand | What it measures |
|---|---|
| `timed_starvation` | Same 1-aggressive + 3-steady setup as `starvation`, but runs for a fixed 30-second window instead of a fixed op count. Total ops completed is the dependent variable. |
| `asymmetric_flood` | 1 client writing at 10x the rate of the other 3. Measures how schedulers handle severe throughput asymmetry. JFI around 0.5 is expected given the 1:3 ratio. |
| `p4_starvation` | All 4 clients in tight loops with no steady-client delay. Removes the aggressive/steady asymmetry to measure the raw contention throughput ceiling. |

### Result subdirectories

#### `results/comparison/`

Side-by-side runs of all four schedulers across all 8 standard workloads.
32 CSVs total (4 schedulers x 8 workloads). Notes field: `cmp_{scheduler}`.

File naming: `{scheduler}_{workload}.csv`

Use this directory for apples-to-apples scheduler comparisons on the same
workload. Each file contains 5 runs; compute mean and stddev for report tables.

#### `results/highconf/`

Repeat runs with a higher run count to tighten confidence intervals. Same
schema and workload mix as `comparison/`, covering concurrent, contended,
heavy_light, and starvation. Notes field: `hc_{scheduler}`.

#### `results/server_load/`

Server-side resource profiling captured in parallel with benchmark runs.
Each test produces two files:

| File | Columns | Description |
|---|---|---|
| `{scheduler}_{workload}_load.csv` | `timestamp_s, cpu_pct, rss_kb` | CPU and RSS sampled every ~270ms during the run |
| `{scheduler}_{workload}_perf.csv` | standard benchmark columns | Matching performance data for the same run. Notes: `sl_{scheduler}` |

Covers 4 schedulers x 4 workloads (concurrent, contended, heavy_light,
starvation) = 32 files. Use `_load.csv` to correlate throughput fluctuations
with CPU spikes or memory growth.

#### `results/timed_starvation/`

30-second timed starvation runs across two steady-client delay variants:

| Suffix | Steady-client delay | Notes field |
|---|---|---|
| `d1` | 1ms - mild imbalance | `ts_d1_{scheduler}` |
| `d4` | 4ms - stronger imbalance | `ts_d4_{scheduler}` |

File naming: `{scheduler}_d{delay}_timed_starvation.csv`

Higher aggregate throughput under d4 vs d1 reflects the aggressive client
filling idle time left by slower steady clients, which is a marker of
starvation severity rather than scheduler efficiency.

### Notes field key

| Notes value | Source |
|---|---|
| `cmp_{scheduler}` | `results/comparison/` |
| `hc_{scheduler}` | `results/highconf/` |
| `sl_{scheduler}` | `results/server_load/*_perf.csv` |
| `ts_d1_{scheduler}` | `results/timed_starvation/` with 1ms delay |
| `ts_d4_{scheduler}` | `results/timed_starvation/` with 4ms delay |
| `{scheduler}_p4` | root-level 4-persistent-client runs |
| `{scheduler}` (bare) | root-level early baseline runs |
