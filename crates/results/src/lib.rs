//! The versioned `results/v1.json` contract shared by the runner and its
//! gates. One file records a run: the versions and binary that produced it,
//! and the outcome of each module's check. Reads fail closed, so a missing,
//! oversized or malformed file never passes as a green run.

use std::fmt;
use std::fs;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The path, relative to the workspace root, where a run writes its results.
pub const RESULTS_PATH: &str = "results/v1.json";

/// The largest results file read, in bytes.
const MAX_RESULTS_BYTES: u64 = 8_388_608;

/// The outcome of one module's check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pass,
    Fail,
    Skipped,
}

/// One module's outcome, with the evidence gathered while checking it.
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
}

/// One recorded run. `version` is the contract version of this file.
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

/// Why a results file was refused or could not be written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultsError {
    /// The path could not be inspected.
    Missing,
    /// The path is a directory or a symlink, not a regular file.
    NotRegular,
    /// The file has no bytes.
    Empty,
    /// The file is larger than `MAX_RESULTS_BYTES`.
    TooLarge,
    /// The file could not be read or parsed.
    Invalid(String),
    /// A parent folder, the serialization or the write failed.
    Write(String),
}

impl fmt::Display for ResultsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing => f.write_str("missing results"),
            Self::NotRegular => f.write_str("results are not a regular file"),
            Self::Empty => f.write_str("empty results"),
            Self::TooLarge => f.write_str("oversized results"),
            Self::Invalid(reason) => write!(f, "invalid results: {reason}"),
            Self::Write(reason) => write!(f, "write failed: {reason}"),
        }
    }
}

impl std::error::Error for ResultsError {}

/// Reads the results file at `path`, refusing input it cannot trust.
///
/// # Errors
///
/// `Missing` when `symlink_metadata` fails, `NotRegular` when the path is
/// a directory or symlink, `Empty` for a zero-byte file, `TooLarge` past
/// `MAX_RESULTS_BYTES`, and `Invalid` for an unreadable or malformed file.
pub fn read(path: &Path) -> Result<Results, ResultsError> {
    let metadata = fs::symlink_metadata(path).map_err(|_| ResultsError::Missing)?;

    if !metadata.file_type().is_file() {
        return Err(ResultsError::NotRegular);
    }

    let text = read_bounded(path)?;

    let results: Results = serde_json::from_str(&text)
        .map_err(|error| ResultsError::Invalid(format!("invalid json: {error}")))?;

    if results.version != 1 {
        return Err(ResultsError::Invalid("unsupported results version".to_owned()));
    }

    Ok(results)
}

/// Reads at most one byte past the limit, so an oversized file is refused
/// without loading all of it into memory.
fn read_bounded(path: &Path) -> Result<String, ResultsError> {
    let file = fs::File::open(path)
        .map_err(|error| ResultsError::Invalid(format!("unreadable: {error}")))?;
    let mut limited = file.take(MAX_RESULTS_BYTES.saturating_add(1));
    let mut raw = Vec::new();

    limited
        .read_to_end(&mut raw)
        .map_err(|error| ResultsError::Invalid(format!("unreadable: {error}")))?;

    let size = u64::try_from(raw.len()).map_err(|_| ResultsError::TooLarge)?;

    if size == 0 {
        return Err(ResultsError::Empty);
    }

    if size > MAX_RESULTS_BYTES {
        return Err(ResultsError::TooLarge);
    }

    String::from_utf8(raw).map_err(|_| ResultsError::Invalid("not utf8".to_owned()))
}

/// Writes `results` to `path` as pretty JSON with exactly one trailing
/// newline, creating the parent folders when they do not exist.
///
/// # Errors
///
/// `Write` naming the reason when a parent folder, the serialization or
/// the file write fails.
pub fn write(path: &Path, results: &Results) -> Result<(), ResultsError> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());

    if let Some(parent) = parent {
        fs::create_dir_all(parent)
            .map_err(|error| ResultsError::Write(format!("create: {error}")))?;
    }

    let mut text = serde_json::to_string_pretty(results)
        .map_err(|error| ResultsError::Write(format!("serialize: {error}")))?;

    text.push('\n');

    fs::write(path, text).map_err(|error| ResultsError::Write(format!("write: {error}")))
}
