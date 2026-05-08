use serde::Serialize;

/// Aggregate summary for one benchmark run, written to the main CSV.
#[derive(Debug, Clone, Serialize)]
pub struct BenchSummary {
    pub test_name: String,
    pub run: usize,
    pub clients: usize,
    pub operation: String,
    pub count: usize,
    pub total_time_ms: f64,
    pub throughput_ops_s: f64,
    /// Aggregate data throughput in MB/s (read + write bytes / wall time).
    /// 0.0 for metadata-only workloads such as lookup.
    pub throughput_mb_s: f64,
    pub avg_latency_ms: f64,
    pub stddev_latency_ms: f64,
    pub p50_latency_ms: f64,
    pub p95_latency_ms: f64,
    pub p99_latency_ms: f64,
    /// Jain's Fairness Index over per-client throughputs.
    /// 1.0 for single-client workloads; approaches 1.0 when all clients
    /// receive equal service, drops toward 0 under starvation.
    pub jains_fairness_index: f64,
    pub notes: String,
}

impl BenchSummary {
    pub fn from_latencies(
        test_name: impl Into<String>,
        run: usize,
        clients: usize,
        operation: impl Into<String>,
        count: usize,
        latencies_ms: &[f64],
        total_time_ms: f64,
        bytes_transferred: usize,
        jfi: f64,
        notes: impl Into<String>,
    ) -> Self {
        let avg_latency_ms = average(latencies_ms);
        let stddev_latency_ms = stddev(latencies_ms);
        let p50_latency_ms = percentile(latencies_ms, 50.0);
        let p95_latency_ms = percentile(latencies_ms, 95.0);
        let p99_latency_ms = percentile(latencies_ms, 99.0);
        let throughput_ops_s = if total_time_ms > 0.0 {
            (count as f64) / (total_time_ms / 1000.0)
        } else {
            0.0
        };
        let throughput_mb_s = if total_time_ms > 0.0 {
            (bytes_transferred as f64) / (total_time_ms / 1000.0) / (1024.0 * 1024.0)
        } else {
            0.0
        };

        Self {
            test_name: test_name.into(),
            run,
            clients,
            operation: operation.into(),
            count,
            total_time_ms,
            throughput_ops_s,
            throughput_mb_s,
            avg_latency_ms,
            stddev_latency_ms,
            p50_latency_ms,
            p95_latency_ms,
            p99_latency_ms,
            jains_fairness_index: jfi,
            notes: notes.into(),
        }
    }
}

/// Per-client row written alongside each concurrent / contended run.
/// Used to compute Jain's Fairness Index and inspect per-client variance.
#[derive(Debug, Clone, Serialize)]
pub struct ClientSummary {
    pub test_name: String,
    pub run: usize,
    pub client_id: usize,
    pub ops: usize,
    pub total_time_ms: f64,
    pub throughput_ops_s: f64,
    pub avg_latency_ms: f64,
    pub p99_latency_ms: f64,
}

pub fn average(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

/// Population standard deviation of latency samples.
pub fn stddev(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let mean = average(values);
    let variance =
        values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / values.len() as f64;
    variance.sqrt()
}

pub fn percentile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }

    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let rank = ((p / 100.0) * (sorted.len() as f64 - 1.0)).round() as usize;
    sorted[rank]
}

/// Jain's Fairness Index: JFI = (Σ xᵢ)² / (n × Σ xᵢ²)
/// where xᵢ is per-client throughput.
/// Returns 1.0 (perfectly fair) for empty input or when all throughputs are 0.
pub fn jains_fairness_index(throughputs: &[f64]) -> f64 {
    if throughputs.is_empty() {
        return 1.0;
    }
    let n = throughputs.len() as f64;
    let sum: f64 = throughputs.iter().sum();
    let sum_sq: f64 = throughputs.iter().map(|x| x * x).sum();
    if sum_sq == 0.0 {
        return 1.0;
    }
    (sum * sum) / (n * sum_sq)
}
