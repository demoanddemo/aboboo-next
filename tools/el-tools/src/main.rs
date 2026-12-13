//! `EchoLoop` developer CLI tools (fixtures, dict builder, model verifier).

pub mod fixtures;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(name = "el-tools", about = "EchoLoop developer utilities")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Generate deterministic synthetic audio fixtures into `fixtures/synthetic/`.
    Fixtures {
        /// Output directory for generated WAV and JSON sidecar files.
        #[arg(long, default_value = "fixtures/synthetic")]
        out_dir: PathBuf,
        /// Deterministic PRNG seed.
        #[arg(long, default_value_t = 20_261_213)]
        seed: u64,
        /// Output sample rate in Hz.
        #[arg(long, default_value_t = 44_100)]
        sample_rate: u32,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::Fixtures {
            out_dir,
            seed,
            sample_rate,
        } => match fixtures::generate_all(&out_dir, seed, sample_rate) {
            Ok(files) => {
                println!(
                    "generated {} synthetic fixture(s) in {}",
                    files.len(),
                    out_dir.display()
                );
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("fixture generation failed: {err}");
                ExitCode::FAILURE
            }
        },
    }
}
