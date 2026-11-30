//! Reads and writes the versioned `results/v1.json` contract.
//!
//! Each run records its module checks in [`RESULTS_PATH`]: the schema
//! version, the commit and the two revisions compared, the atelier version
//! and the digest of the binary that ran, plus one result per module. Only
//! version 1 with at least one module is valid. [`read`] refuses a file it
//! cannot trust: a symlink or a directory, an empty or oversized file,
//! invalid UTF-8 or JSON, an unknown version, or a run with no modules.
//! [`write()`] emits pretty JSON with one trailing newline.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The path, relative to the run's root, of the recorded results.
pub const RESULTS_PATH: &str = "results/v1.json";

/// The largest results file read, in bytes.
const MAX_RESULTS_BYTES: u64 = 8_388_608;

/// The outcome of one check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Skipped,
}

/// One module's recorded check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleResult {
    pub name: String,
    pub check: String,
    pub status: Status,
    pub elapsed_ms: u64,
    #[serde(default)]
    pub findings: Vec<String>,
    #[serde(default)]
    pub measurements: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// A versioned run of checks, as recorded at [`RESULTS_PATH`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Results {
    pub version: u32,
    pub commit: String,
    pub base: String,
    pub target: String,
    pub atelier_version: String,
    pub binary_digest: String,
    pub modules: Vec<ModuleResult>,
}

/// Why results could not be read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultsError {
    /// The path could not be inspected or opened: absent or unreadable.
    Missing,
    /// The path is not a regular file: absent, a directory or a symlink.
    NotRegular,
    Empty,
    TooLarge,
    Invalid(String),
    Write(String),
}

impl fmt::Display for ResultsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("missing results"),
            Self::NotRegular => f.write_str("not a regular file"),
            Self::Empty => f.write_str("empty results"),
            Self::TooLarge => f.write_str("oversized results"),
            Self::Invalid(reason) => write!(f, "invalid results: {reason}"),
            Self::Write(reason) => write!(f, "cannot write results: {reason}"),
        }
    }
}

impl std::error::Error for ResultsError {}

/// Reads the results at `path`, refusing anything it cannot trust.
///
/// # Errors
///
/// `Missing` when `symlink_metadata` fails or the file cannot be opened,
/// `NotRegular` for anything but a regular file (a symlink is refused, as
/// `symlink_metadata` does not follow it), `Empty` for zero bytes,
/// `TooLarge` past `MAX_RESULTS_BYTES`, and `Invalid` for bad UTF-8,
/// malformed JSON, a version other than 1, or a run with no modules.
pub fn read(path: &Path) -> Result<Results, ResultsError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| ResultsError::Missing)?;

    if !metadata.is_file() {
        return Err(ResultsError::NotRegular);
    }

    parse(&read_bounded(path)?)
}

/// Reads at most one byte past `MAX_RESULTS_BYTES`, so an oversized file
/// is never held in memory whole.
fn read_bounded(path: &Path) -> Result<Vec<u8>, ResultsError> {
    let file = File::open(path).map_err(|_| ResultsError::Missing)?;
    let mut raw = Vec::new();

    file.take(MAX_RESULTS_BYTES.saturating_add(1))
        .read_to_end(&mut raw)
        .map_err(|error| ResultsError::Invalid(format!("unreadable results: {error}")))?;

    let size = u64::try_from(raw.len()).map_err(|_| ResultsError::TooLarge)?;

    if size > MAX_RESULTS_BYTES {
        return Err(ResultsError::TooLarge);
    }

    Ok(raw)
}

/// Decodes UTF-8 and JSON, then checks the version and module contract.
fn parse(raw: &[u8]) -> Result<Results, ResultsError> {
    if raw.is_empty() {
        return Err(ResultsError::Empty);
    }

    let text =
        std::str::from_utf8(raw).map_err(|_| ResultsError::Invalid("invalid utf-8".to_owned()))?;
    let results: Results = serde_json::from_str(text)
        .map_err(|error| ResultsError::Invalid(format!("invalid json: {error}")))?;

    if results.version != 1 {
        return Err(ResultsError::Invalid(
            "unsupported results version".to_owned(),
        ));
    }

    if results.modules.is_empty() {
        return Err(ResultsError::Invalid("results have no modules".to_owned()));
    }

    let mut names = HashSet::new();
    for module in &results.modules {
        if !names.insert(&module.name) {
            return Err(ResultsError::Invalid(format!(
                "duplicate module {}",
                module.name
            )));
        }
    }

    Ok(results)
}

/// Writes `results` to `path` as pretty JSON with one trailing newline,
/// creating the parent folder when it is named.
///
/// # Errors
///
/// `Write` when `path` cannot be inspected or is not a regular file, a
/// folder cannot be created, the JSON cannot be encoded, or the file cannot
/// be written.
pub fn write(path: &Path, results: &Results) -> Result<(), ResultsError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.file_type().is_file() => {
            return Err(ResultsError::Write(
                "results path is not a regular file".to_owned(),
            ));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(ResultsError::Write(format!(
                "cannot inspect results path: {error}"
            )));
        }
    }

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());

    if let Some(parent) = parent {
        fs::create_dir_all(parent).map_err(|error| ResultsError::Write(error.to_string()))?;
    }

    let mut encoded = serde_json::to_string_pretty(results)
        .map_err(|error| ResultsError::Write(error.to_string()))?;
    encoded.push('\n');

    fs::write(path, encoded).map_err(|error| ResultsError::Write(error.to_string()))
}
