use std::thread;
use std::time::{Duration, Instant};

use crate::client_cmd::BenchClient;
use crate::config::{unique_suffix, BenchResult, CONTENDED_FILES, WARMUP_OPS};
use crate::metrics::{jains_fairness_index, BenchSummary};

pub fn lookup_workload(run: usize, ops: usize, notes: &str) -> BenchResult<BenchSummary> {
    let client = BenchClient::connect()?;

    for _ in 0..WARMUP_OPS {
        let _ = client.lookup("/")?;
    }

    let mut latencies_ms = Vec::with_capacity(ops);
    let total_start = Instant::now();
    for _ in 0..ops {
        let t0 = Instant::now();
        let _ = client.lookup("/")?;
        latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;

    Ok(BenchSummary::from_latencies(
        "lookup",
        run,
        1,
        "lookup",
        ops,
        &latencies_ms,
        total_time_ms,
        0,   // metadata-only: no data bytes transferred
        1.0, // single client: perfectly fair by definition
        notes,
    ))
}

pub fn read_workload(
    run: usize,
    ops: usize,
    payload_size: usize,
    notes: &str,
) -> BenchResult<BenchSummary> {
    let client = BenchClient::connect()?;
    let path = format!("/bench_read_{}_{}", run, unique_suffix());
    let ino = client.create(&path)?;

    let payload = vec![b'R'; payload_size];
    let _ = client.write(ino, &payload)?;

    for _ in 0..WARMUP_OPS {
        let _ = client.read(ino, payload_size as u32)?;
    }

    let mut latencies_ms = Vec::with_capacity(ops);
    let total_start = Instant::now();
    for _ in 0..ops {
        let t0 = Instant::now();
        let _ = client.read(ino, payload_size as u32)?;
        latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    let _ = client.rm(&path);

    Ok(BenchSummary::from_latencies(
        "read",
        run,
        1,
        "read",
        ops,
        &latencies_ms,
        total_time_ms,
        ops * payload_size,
        1.0,
        notes,
    ))
}

pub fn write_workload(
    run: usize,
    ops: usize,
    payload_size: usize,
    notes: &str,
) -> BenchResult<BenchSummary> {
    let client = BenchClient::connect()?;
    let path = format!("/bench_write_{}_{}", run, unique_suffix());
    let ino = client.create(&path)?;

    let payload = vec![b'W'; payload_size];

    for _ in 0..WARMUP_OPS {
        let _ = client.write(ino, &payload)?;
    }

    let mut latencies_ms = Vec::with_capacity(ops);
    let total_start = Instant::now();
    for _ in 0..ops {
        let t0 = Instant::now();
        let _ = client.write(ino, &payload)?;
        latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    let _ = client.rm(&path);

    Ok(BenchSummary::from_latencies(
        "write",
        run,
        1,
        "write",
        ops,
        &latencies_ms,
        total_time_ms,
        ops * payload_size,
        1.0,
        notes,
    ))
}

pub fn mixed_workload(
    run: usize,
    ops: usize,
    payload_size: usize,
    notes: &str,
) -> BenchResult<BenchSummary> {
    let client = BenchClient::connect()?;

    let base_dir = format!("/bench_mixed_dir_{}_{}", run, unique_suffix());
    let _ = client.mkdir(&base_dir);
    let file_path = format!("{base_dir}/file");
    let file_ino = client.create(&file_path)?;
    let payload = vec![b'M'; payload_size];
    let _ = client.write(file_ino, &payload)?;

    // Warmup — mirrors the main loop mix
    for i in 0..WARMUP_OPS {
        match i % 10 {
            0..=3 => { let _ = client.lookup(&file_path)?; }
            4..=6 => { let _ = client.read(file_ino, payload_size as u32)?; }
            7..=8 => { let _ = client.write(file_ino, &payload)?; }
            _ => {
                let temp = format!("{base_dir}/warmup_temp_{i}");
                let _ = client.create(&temp)?;
                let _ = client.rm(&temp);
            }
        }
    }

    let mut latencies_ms = Vec::with_capacity(ops);
    let mut bytes_transferred = 0usize;
    let total_start = Instant::now();

    for i in 0..ops {
        let t0 = Instant::now();
        match i % 10 {
            0..=3 => {
                let _ = client.lookup(&file_path)?;
            }
            4..=6 => {
                let _ = client.read(file_ino, payload_size as u32)?;
                bytes_transferred += payload_size;
            }
            7..=8 => {
                let _ = client.write(file_ino, &payload)?;
                bytes_transferred += payload_size;
            }
            _ => {
                let temp_path = format!("{base_dir}/temp_{i}");
                let _ = client.create(&temp_path)?;
                let _ = client.rm(&temp_path);
            }
        }
        latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }

    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    let _ = client.rm(&file_path);

    Ok(BenchSummary::from_latencies(
        "mixed",
        run,
        1,
        "lookup/read/write/metadata",
        ops,
        &latencies_ms,
        total_time_ms,
        bytes_transferred,
        1.0,
        notes,
    ))
}

/// N clients compete for write locks spread across CONTENDED_FILES shared files.
/// Each client round-robins across the shared files so contention is distributed
/// rather than funnelled through a single inode.
pub fn contended_workload(
    run: usize,
    clients: usize,
    ops_per_client: usize,
    payload_size: usize,
    notes: &str,
) -> BenchResult<BenchSummary> {
    let setup_client = BenchClient::connect()?;
    let payload = vec![b'X'; payload_size];

    // Create CONTENDED_FILES shared files and seed each with initial content.
    let mut paths = Vec::with_capacity(CONTENDED_FILES);
    let mut inodes: Vec<u32> = Vec::with_capacity(CONTENDED_FILES);
    for i in 0..CONTENDED_FILES {
        let path = format!("/bench_contended_{}_{}_{}", run, i, unique_suffix());
        let ino = setup_client.create(&path)?;
        setup_client.write(ino, &payload)?;
        paths.push(path);
        inodes.push(ino);
    }

    let total_start = Instant::now();

    let mut handles = Vec::with_capacity(clients);
    for _ in 0..clients {
        let payload = payload.clone();
        let inodes = inodes.clone();
        handles.push(thread::spawn(move || -> BenchResult<(Vec<f64>, f64)> {
            // Longer timeout: writes may queue behind other clients holding the lock.
            let client = BenchClient::connect_with_timeout(10_000)?;

            for i in 0..WARMUP_OPS {
                let ino = inodes[i % CONTENDED_FILES];
                let _ = client.write(ino, &payload)?;
            }

            let mut latencies_ms = Vec::with_capacity(ops_per_client);
            let client_start = Instant::now();
            for i in 0..ops_per_client {
                let ino = inodes[i % CONTENDED_FILES];
                let t0 = Instant::now();
                let _ = client.write(ino, &payload)?;
                latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            let client_time_ms = client_start.elapsed().as_secs_f64() * 1000.0;
            Ok((latencies_ms, client_time_ms))
        }));
    }

    let mut all_latencies = Vec::new();
    let mut per_client_throughputs = Vec::with_capacity(clients);
    for handle in handles {
        let (latencies, client_time_ms) = handle
            .join()
            .map_err(|_| std::io::Error::other("contended worker panicked"))??;
        let throughput = if client_time_ms > 0.0 {
            (latencies.len() as f64) / (client_time_ms / 1000.0)
        } else {
            0.0
        };
        per_client_throughputs.push(throughput);
        all_latencies.extend(latencies);
    }

    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    let total_ops = clients * ops_per_client;
    let jfi = jains_fairness_index(&per_client_throughputs);
    for path in &paths {
        let _ = setup_client.rm(path);
    }

    Ok(BenchSummary::from_latencies(
        "contended",
        run,
        clients,
        "write",
        total_ops,
        &all_latencies,
        total_time_ms,
        total_ops * payload_size,
        jfi,
        notes,
    ))
}

/// 1 aggressive client (tight loop, no delay) vs N steady clients (delay between writes).
/// Demonstrates write starvation: aggressive client floods the FIFO queue,
/// starving steady clients of turns. JFI drops significantly.
pub fn starvation_workload(
    run: usize,
    ops_per_client: usize,
    payload_size: usize,
    steady_delay_ms: u64,
    notes: &str,
) -> BenchResult<BenchSummary> {
    let setup_client = BenchClient::connect()?;
    let path = format!("/bench_starvation_{}_{}", run, unique_suffix());
    let ino = setup_client.create(&path)?;
    let payload = vec![b'S'; payload_size];
    setup_client.write(ino, &payload)?;

    let total_start = Instant::now();

    // Thread 0: aggressive — no sleep, hammers as fast as possible
    // Threads 1-3: steady — sleep between writes
    let mut handles = Vec::new();
    for client_id in 0..4 {
        let payload = payload.clone();
        let is_aggressive = client_id == 0;
        handles.push(thread::spawn(move || -> BenchResult<(Vec<f64>, f64, usize)> {
            let client = BenchClient::connect_with_timeout(30_000)?;

            // warmup
            for _ in 0..WARMUP_OPS {
                let _ = client.write(ino, &payload)?;
            }

            let mut latencies_ms = Vec::with_capacity(ops_per_client);
            let client_start = Instant::now();

            for _ in 0..ops_per_client {
                let t0 = Instant::now();
                let _ = client.write(ino, &payload)?;
                latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

                if !is_aggressive {
                    thread::sleep(Duration::from_millis(steady_delay_ms));
                }
            }

            let client_time_ms = client_start.elapsed().as_secs_f64() * 1000.0;
            Ok((latencies_ms, client_time_ms, client_id))
        }));
    }

    let mut all_latencies = Vec::new();
    let mut per_client_throughputs = Vec::new();
    for handle in handles {
        let (latencies, client_time_ms, _id) = handle
            .join()
            .map_err(|_| std::io::Error::other("worker panicked"))??;
        let throughput = if client_time_ms > 0.0 {
            latencies.len() as f64 / (client_time_ms / 1000.0)
        } else {
            0.0
        };
        per_client_throughputs.push(throughput);
        all_latencies.extend(latencies);
    }

    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    let total_ops = 4 * ops_per_client;
    let jfi = jains_fairness_index(&per_client_throughputs);
    let _ = setup_client.rm(&path);

    Ok(BenchSummary::from_latencies(
        "starvation",
        run,
        4,
        "write",
        total_ops,
        &all_latencies,
        total_time_ms,
        total_ops * payload_size,
        jfi,
        notes,
    ))
}

/// 1 heavy client (large payload ~40KB) vs 3 light clients (128 bytes).
/// With FIFO, all clients get equal ops/s turns, but heavy client gets
/// 320x more bytes per turn — massive MB/s imbalance.
pub fn heavy_light_workload(
    run: usize,
    ops_per_client: usize,
    notes: &str,
) -> BenchResult<BenchSummary> {
    let setup_client = BenchClient::connect()?;
    let path = format!("/bench_heavylight_{}_{}", run, unique_suffix());
    let ino = setup_client.create(&path)?;

    let heavy_payload = vec![b'H'; 40960]; // ~40KB (close to 48KB max)
    let light_payload = vec![b'L'; 128];   // 128 bytes
    setup_client.write(ino, &heavy_payload)?;

    let total_start = Instant::now();
    let mut handles = Vec::new();

    for client_id in 0..4 {
        let is_heavy = client_id == 0;
        let payload = if is_heavy { heavy_payload.clone() } else { light_payload.clone() };

        handles.push(thread::spawn(move || -> BenchResult<(Vec<f64>, f64, usize)> {
            let client = BenchClient::connect_with_timeout(30_000)?;

            for _ in 0..WARMUP_OPS {
                let _ = client.write(ino, &payload)?;
            }

            let mut latencies_ms = Vec::with_capacity(ops_per_client);
            let client_start = Instant::now();
            for _ in 0..ops_per_client {
                let t0 = Instant::now();
                let _ = client.write(ino, &payload)?;
                latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
            }
            let client_time_ms = client_start.elapsed().as_secs_f64() * 1000.0;
            Ok((latencies_ms, client_time_ms, client_id))
        }));
    }

    let mut all_latencies = Vec::new();
    let mut per_client_throughputs = Vec::new();
    for handle in handles {
        let (latencies, client_time_ms, _) = handle
            .join()
            .map_err(|_| std::io::Error::other("worker panicked"))??;
        let throughput = if client_time_ms > 0.0 {
            latencies.len() as f64 / (client_time_ms / 1000.0)
        } else {
            0.0
        };
        per_client_throughputs.push(throughput);
        all_latencies.extend(latencies);
    }

    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    let total_ops = 4 * ops_per_client;
    let jfi = jains_fairness_index(&per_client_throughputs);
    let _ = setup_client.rm(&path);

    Ok(BenchSummary::from_latencies(
        "heavy_light",
        run,
        4,
        "write",
        total_ops,
        &all_latencies,
        total_time_ms,
        total_ops * 128, // note: this underreports heavy client — intentional
        jfi,
        notes,
    ))
}

/// N clients each own their own file — no lock contention.
pub fn concurrent_workload(
    run: usize,
    clients: usize,
    ops_per_client: usize,
    payload_size: usize,
    notes: &str,
) -> BenchResult<BenchSummary> {
    let setup_client = BenchClient::connect()?;
    let payload = vec![b'C'; payload_size];

    let mut inos = Vec::with_capacity(clients);
    for client_idx in 0..clients {
        let path = format!(
            "/bench_concurrent_{}_{}_{}",
            run,
            client_idx,
            unique_suffix()
        );
        let ino = setup_client.create(&path)?;
        let _ = setup_client.write(ino, &payload)?;
        inos.push(ino);
    }

    let total_start = Instant::now();

    let mut handles = Vec::with_capacity(clients);
    for ino in inos {
        let payload = payload.clone();
        handles.push(thread::spawn(move || -> BenchResult<(Vec<f64>, f64)> {
            let client = BenchClient::connect()?;

            for _ in 0..WARMUP_OPS {
                let _ = client.lookup("/")?;
                let _ = client.write(ino, &payload)?;
                let _ = client.read(ino, payload.len() as u32)?;
            }

            let mut latencies_ms = Vec::with_capacity(ops_per_client * 3);
            let client_start = Instant::now();
            for _ in 0..ops_per_client {
                let t0 = Instant::now();
                let _ = client.lookup("/")?;
                latencies_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

                let t1 = Instant::now();
                let _ = client.write(ino, &payload)?;
                latencies_ms.push(t1.elapsed().as_secs_f64() * 1000.0);

                let t2 = Instant::now();
                let _ = client.read(ino, payload.len() as u32)?;
                latencies_ms.push(t2.elapsed().as_secs_f64() * 1000.0);
            }
            let client_time_ms = client_start.elapsed().as_secs_f64() * 1000.0;
            Ok((latencies_ms, client_time_ms))
        }));
    }

    let mut all_latencies = Vec::new();
    let mut per_client_throughputs = Vec::with_capacity(clients);
    for handle in handles {
        let (latencies, client_time_ms) = handle
            .join()
            .map_err(|_| std::io::Error::other("concurrent worker panicked"))??;
        let throughput = if client_time_ms > 0.0 {
            (latencies.len() as f64) / (client_time_ms / 1000.0)
        } else {
            0.0
        };
        per_client_throughputs.push(throughput);
        all_latencies.extend(latencies);
    }

    let total_time_ms = total_start.elapsed().as_secs_f64() * 1000.0;
    let total_ops = clients * ops_per_client * 3;
    let jfi = jains_fairness_index(&per_client_throughputs);
    // Each iteration: 1 write + 1 read = 2 * payload_size bytes per client per op
    let bytes_transferred = clients * ops_per_client * 2 * payload_size;

    Ok(BenchSummary::from_latencies(
        "concurrent",
        run,
        clients,
        "lookup+write+read",
        total_ops,
        &all_latencies,
        total_time_ms,
        bytes_transferred,
        jfi,
        notes,
    ))
}
