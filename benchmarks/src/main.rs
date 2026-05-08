mod client_cmd;
mod config;
mod csv_writer;
mod metrics;
mod runner;
mod workloads;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::config::{
    default_server_bin, BenchResult, DEFAULT_CLIENTS, DEFAULT_OPS, DEFAULT_PAYLOAD_SIZE,
    DEFAULT_RUNS, DEFAULT_STEADY_DELAY_MS, RESULTS_DIR,
};
use crate::runner::{execute_runs, ManagedServer};
use crate::workloads::{
    contended_workload, concurrent_workload, heavy_light_workload, lookup_workload, mixed_workload,
    read_workload, starvation_workload, write_workload,
};

#[derive(Parser, Debug)]
#[command(name = "benchmarks")]
#[command(about = "Benchmark harness for the Rust distributed file server")]
struct Cli {
    #[command(subcommand)]
    command: BenchCommand,

    #[arg(long, default_value_t = DEFAULT_RUNS)]
    runs: usize,

    #[arg(long, default_value_t = DEFAULT_OPS)]
    ops: usize,

    #[arg(long, default_value_t = DEFAULT_CLIENTS)]
    clients: usize,

    #[arg(long, default_value_t = DEFAULT_PAYLOAD_SIZE)]
    payload_size: usize,

    #[arg(long)]
    start_server: bool,

    #[arg(long)]
    server_bin: Option<PathBuf>,

    #[arg(long, default_value_t = DEFAULT_STEADY_DELAY_MS)]
    steady_delay_ms: u64,

    #[arg(long, default_value = "baseline")]
    notes: String,
}

#[derive(Subcommand, Debug)]
enum BenchCommand {
    Lookup,
    Read,
    Write,
    Mixed,
    Concurrent,
    Contended,
    Starvation,
    HeavyLight,
    All,
}

fn main() -> BenchResult<()> {
    let cli = Cli::parse();

    let _server = if cli.start_server {
        Some(ManagedServer::start(
            cli.server_bin.or_else(|| Some(default_server_bin())),
        )?)
    } else {
        None
    };

    let notes = &cli.notes;
    match cli.command {
        BenchCommand::Lookup => {
            let out = format!("{RESULTS_DIR}/{notes}_lookup.csv");
            execute_runs(cli.runs, &out, |run| lookup_workload(run, cli.ops, notes))?;
        }
        BenchCommand::Read => {
            let out = format!("{RESULTS_DIR}/{notes}_read.csv");
            execute_runs(cli.runs, &out, |run| {
                read_workload(run, cli.ops, cli.payload_size, notes)
            })?;
        }
        BenchCommand::Write => {
            let out = format!("{RESULTS_DIR}/{notes}_write.csv");
            execute_runs(cli.runs, &out, |run| {
                write_workload(run, cli.ops, cli.payload_size, notes)
            })?;
        }
        BenchCommand::Mixed => {
            let out = format!("{RESULTS_DIR}/{notes}_mixed.csv");
            execute_runs(cli.runs, &out, |run| {
                mixed_workload(run, cli.ops, cli.payload_size, notes)
            })?;
        }
        BenchCommand::Concurrent => {
            let out = format!("{RESULTS_DIR}/{notes}_concurrent.csv");
            execute_runs(cli.runs, &out, |run| {
                concurrent_workload(run, cli.clients, cli.ops, cli.payload_size, notes)
            })?;
        }
        BenchCommand::Contended => {
            let out = format!("{RESULTS_DIR}/{notes}_contended.csv");
            execute_runs(cli.runs, &out, |run| {
                contended_workload(run, cli.clients, cli.ops, cli.payload_size, notes)
            })?;
        }
        BenchCommand::Starvation => {
            let out = format!("{RESULTS_DIR}/{notes}_starvation.csv");
            execute_runs(cli.runs, &out, |run| {
                starvation_workload(run, cli.ops, cli.payload_size, cli.steady_delay_ms, notes)
            })?;
        }
        BenchCommand::HeavyLight => {
            let out = format!("{RESULTS_DIR}/{notes}_heavy_light.csv");
            execute_runs(cli.runs, &out, |run| {
                heavy_light_workload(run, cli.ops, notes)
            })?;
        }
        BenchCommand::All => {
            execute_runs(cli.runs, &format!("{RESULTS_DIR}/{notes}_lookup.csv"), |run| {
                lookup_workload(run, cli.ops, notes)
            })?;

            execute_runs(cli.runs, &format!("{RESULTS_DIR}/{notes}_read.csv"), |run| {
                read_workload(run, cli.ops, cli.payload_size, notes)
            })?;

            execute_runs(cli.runs, &format!("{RESULTS_DIR}/{notes}_write.csv"), |run| {
                write_workload(run, cli.ops, cli.payload_size, notes)
            })?;

            execute_runs(cli.runs, &format!("{RESULTS_DIR}/{notes}_mixed.csv"), |run| {
                mixed_workload(run, cli.ops, cli.payload_size, notes)
            })?;

            execute_runs(
                cli.runs,
                &format!("{RESULTS_DIR}/{notes}_concurrent.csv"),
                |run| concurrent_workload(run, cli.clients, cli.ops, cli.payload_size, notes),
            )?;

            execute_runs(
                cli.runs,
                &format!("{RESULTS_DIR}/{notes}_contended.csv"),
                |run| contended_workload(run, cli.clients, cli.ops, cli.payload_size, notes),
            )?;

            execute_runs(
                cli.runs,
                &format!("{RESULTS_DIR}/{notes}_starvation.csv"),
                |run| starvation_workload(run, cli.ops, cli.payload_size, cli.steady_delay_ms, notes),
            )?;

            execute_runs(
                cli.runs,
                &format!("{RESULTS_DIR}/{notes}_heavy_light.csv"),
                |run| heavy_light_workload(run, cli.ops, notes),
            )?;
        }
    }

    Ok(())
}
