//! The atelier command-line entry point.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

const MAX_CONFIG_BYTES: u64 = 1024 * 4096;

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

/// Read atelier.toml without following links and within a byte bound.
fn read_bounded_config(path: &Path) -> Result<String, String> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("could not stat atelier.toml: {error}"))?;
    if !metadata.file_type().is_file() {
        return Err("atelier.toml is not a regular file".to_owned());
    }

    let file = fs::File::open(path)
        .map_err(|error| format!("could not read atelier.toml: {error}"))?;
    let mut limited = file.take(MAX_CONFIG_BYTES.saturating_add(1));
    let mut raw = Vec::new();
    let count = limited
        .read_to_end(&mut raw)
        .map_err(|error| format!("could not read atelier.toml: {error}"))?;

    if u64::try_from(count).unwrap_or(u64::MAX) > MAX_CONFIG_BYTES {
        return Err("atelier.toml exceeds 4194304 bytes".to_owned());
    }

    String::from_utf8(raw)
        .map_err(|error| format!("atelier.toml is not utf8: {error}"))
}

/// Parse the atelier.toml config and print affected module names as compact JSON.
fn plan(paths: &[PathBuf]) -> ExitCode {
    let text = match read_bounded_config(Path::new("atelier.toml")) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("{error}");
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

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "atelier-config-{}-{label}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[cfg(unix)]
    #[test]
    fn config_symlink_to_device_is_refused() {
        use std::os::unix::fs::symlink;

        let dir = temp_dir("symlink");
        let path = dir.join("atelier.toml");
        symlink("/dev/zero", &path).expect("make symlink");

        assert_eq!(
            read_bounded_config(&path).unwrap_err(),
            "atelier.toml is not a regular file"
        );

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[cfg(unix)]
    #[test]
    fn config_fifo_is_refused() {
        let dir = temp_dir("fifo");
        let path = dir.join("atelier.toml");
        let status = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("make fifo");
        assert!(status.success());

        assert_eq!(
            read_bounded_config(&path).unwrap_err(),
            "atelier.toml is not a regular file"
        );

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn config_oversize_is_refused() {
        let dir = temp_dir("oversize");
        let path = dir.join("atelier.toml");
        let raw = vec![b'a'; MAX_CONFIG_BYTES as usize + 1];
        fs::write(&path, raw).expect("write config");

        assert_eq!(
            read_bounded_config(&path).unwrap_err(),
            "atelier.toml exceeds 4194304 bytes"
        );

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn config_regular_file_is_read() {
        let dir = temp_dir("regular");
        let path = dir.join("atelier.toml");
        let written = concat!(
            "[atelier]\n",
            "version = 1\n",
            "preset = \"rust\"\n",
            "targets = [\"crates/core\"]\n",
            "pin = \"v1\"\n",
            "digest = \"sha256:0123456789abcdef0123456789abcdef",
            "0123456789abcdef0123456789abcdef\"\n",
        );
        fs::write(&path, written).expect("write config");

        assert_eq!(read_bounded_config(&path).expect("read config"), written);

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }
}
