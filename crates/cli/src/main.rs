//! The atelier command-line entry point.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Preview and plan atelier runs.
#[derive(Debug, Parser)]
#[command(version, about)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

/// The actions atelier can take.
#[derive(Debug, Subcommand)]
enum Command {
    /// Preview attaching targets to a run.
    Attach,
    /// Preview running one module.
    Run {
        /// The module to run.
        module: String,
    },
    /// List the modules affected by changed paths.
    Plan {
        /// Paths changed since the last run.
        paths: Vec<PathBuf>,
    },
}

fn main() -> ExitCode {
    let args = Args::parse();

    match args.command {
        Command::Attach => {
            println!("target rendering arrives with the github target part");
            ExitCode::SUCCESS
        }
        Command::Run { module } => {
            println!("module: {module}");
            println!("execution arrives with the module part");
            ExitCode::SUCCESS
        }
        Command::Plan { paths } => plan(&paths),
    }
}

/// Parse the atelier.toml config and print affected module names as compact JSON.
fn plan(paths: &[PathBuf]) -> ExitCode {
    let metadata = match fs::metadata("atelier.toml") {
        Ok(metadata) => metadata,
        Err(error) => {
            eprintln!("could not stat atelier.toml: {error}");
            return ExitCode::FAILURE;
        }
    };
    if metadata.len() > 1024 * 4096 {
        eprintln!("atelier.toml exceeds 4194304 bytes");
        return ExitCode::FAILURE;
    }

    let text = match fs::read_to_string("atelier.toml") {
        Ok(text) => text,
        Err(error) => {
            eprintln!("could not read atelier.toml: {error}");
            return ExitCode::FAILURE;
        }
    };

    if let Err(error) = atelier_core::config::parse(&text) {
        eprintln!("{error}");
        return ExitCode::FAILURE;
    }

    let modules = atelier_core::preset::rust().modules;
    let names = atelier_core::plan::affected(&modules, paths);

    match serde_json::to_string(&names) {
        Ok(json) => {
            println!("{json}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("could not encode plan: {error}");
            ExitCode::FAILURE
        }
    }
}
