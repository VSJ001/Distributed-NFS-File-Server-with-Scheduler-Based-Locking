use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

pub type BenchError = Box<dyn std::error::Error + Send + Sync>;
pub type BenchResult<T> = Result<T, BenchError>;

pub const SERVER_ADDR: &str = "127.0.0.1:7878";
pub const RESULTS_DIR: &str = "benchmarks/results";

pub const DEFAULT_RUNS: usize = 5;
pub const DEFAULT_OPS: usize = 1000;
pub const DEFAULT_CLIENTS: usize = 4;
pub const DEFAULT_PAYLOAD_SIZE: usize = 128;

pub const DEFAULT_SOCKET_TIMEOUT_MS: u64 = 1000;
pub const DEFAULT_SERVER_STARTUP_TIMEOUT_MS: u64 = 5000;
pub const DEFAULT_SERVER_POLL_INTERVAL_MS: u64 = 100;

/// Number of ops to run before starting timers in each workload.
/// Eliminates cold-start noise (unwarmed OS page cache, connection setup).
pub const WARMUP_OPS: usize = 50;

/// Default delay (ms) between steady-client writes in the starvation workload.
pub const DEFAULT_STEADY_DELAY_MS: u64 = 20;

/// Number of shared files used by the contended workload.
/// Fewer files than clients forces resource contention at the server.
pub const CONTENDED_FILES: usize = 2;

static UNIQUE_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn default_server_bin() -> PathBuf {
    PathBuf::from("target/release/server")
}

/// Returns a unique suffix for file paths that is safe for concurrent use.
/// Uses a monotonically increasing atomic counter instead of a timestamp
/// modulo, which avoids collisions when multiple threads call this
/// simultaneously within the same microsecond.
pub fn unique_suffix() -> String {
    let n = UNIQUE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{:06}", n)
}
