use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::client_cmd::BenchClient;
use crate::config::{
    default_server_bin, BenchResult, DEFAULT_SERVER_POLL_INTERVAL_MS,
    DEFAULT_SERVER_STARTUP_TIMEOUT_MS,
};
use crate::csv_writer::append_summary;
use crate::metrics::BenchSummary;

pub struct ManagedServer {
    child: Child,
}

impl ManagedServer {
    pub fn start(server_bin: Option<PathBuf>) -> BenchResult<Self> {
        let bin = server_bin.unwrap_or_else(default_server_bin);

        if !bin.exists() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "server binary not found at '{}'. Build it first with `cargo build --release -p server`.",
                    bin.display()
                ),
            )
            .into());
        }

        let child = Command::new(bin)
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()?;

        wait_for_server(DEFAULT_SERVER_STARTUP_TIMEOUT_MS)?;
        Ok(Self { child })
    }
}

impl Drop for ManagedServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn wait_for_server(timeout_ms: u64) -> BenchResult<()> {
    let deadline = Instant::now() + Duration::from_millis(timeout_ms);

    loop {
        if Instant::now() >= deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "timed out waiting for server",
            )
            .into());
        }

        if let Ok(client) = BenchClient::connect_with_timeout(200) {
            if client.lookup("/").is_ok() {
                return Ok(());
            }
        }

        thread::sleep(Duration::from_millis(DEFAULT_SERVER_POLL_INTERVAL_MS));
    }
}

pub fn execute_runs<F>(runs: usize, output_csv: &str, mut workload: F) -> BenchResult<()>
where
    F: FnMut(usize) -> BenchResult<BenchSummary>,
{
    for run in 1..=runs {
        let summary = workload(run)?;
        println!(
            "[{} run {}] count={} total_ms={:.3} throughput={:.3} avg_ms={:.6} p95_ms={:.6} p99_ms={:.6} jfi={:.4}",
            summary.test_name,
            summary.run,
            summary.count,
            summary.total_time_ms,
            summary.throughput_ops_s,
            summary.avg_latency_ms,
            summary.p95_latency_ms,
            summary.p99_latency_ms,
            summary.jains_fairness_index,
        );
        append_summary(output_csv, &summary)?;
    }
    Ok(())
}
