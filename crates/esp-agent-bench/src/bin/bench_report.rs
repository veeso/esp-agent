//! Prints the criterion results of the last benchmark run as a Markdown table.
//!
//! Usage: `bench_report [DIR]`, where `DIR` defaults to `target/criterion`.

use std::path::PathBuf;
use std::process::ExitCode;

use esp_agent_bench::{MODELS, report};

fn print_report() -> std::io::Result<()> {
    let dir = std::env::args()
        .nth(1)
        .map_or_else(|| PathBuf::from("target/criterion"), PathBuf::from);
    let benchmarks = report::Results::read(&dir)?;
    for bench in &MODELS {
        let name = bench.spec.name;
        let table = benchmarks.markdown(name)?;
        print!("### {name}\n\n{table}\n");
    }
    Ok(())
}

fn main() -> ExitCode {
    if let Err(error) = print_report() {
        eprintln!("bench_report: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
