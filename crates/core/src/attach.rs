//! Renders the pinned workflow shim and checks it byte for byte.

use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// The workflow template, with `${PIN}`, `${DIGEST}` and `${COMMAND}` tokens.
const TEMPLATE: &str = include_str!("../../../templates/github/ci.yml");

/// Where the rendered workflow lives, relative to the workspace root.
pub const WORKFLOW_PATH: &str = ".github/workflows/ci.yml";

/// The largest workflow file checked, in bytes.
const MAX_WORKFLOW_BYTES: u64 = 1024 * 4096;

/// Why a workflow could not be written or checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachError(String);

impl fmt::Display for AttachError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for AttachError {}

fn failed(reason: impl Into<String>) -> AttachError {
    AttachError(reason.into())
}

/// Fills the template's `${PIN}`, `${DIGEST}` and `${COMMAND}` tokens.
#[must_use]
pub fn render(pin: &str, digest: &str, command: &str) -> String {
    TEMPLATE
        .replace("${PIN}", pin)
        .replace("${DIGEST}", digest)
        .replace("${COMMAND}", command)
}

/// Writes exactly `content` to the workflow path under `root`.
///
/// # Errors
///
/// `AttachError` names the path and reason when a parent folder cannot be
/// created, the existing workflow cannot be inspected or is not a regular
/// file, or the workflow cannot be written. Writing the same content again
/// leaves the file unchanged.
pub fn write_file(root: &Path, content: &str) -> Result<(), AttachError> {
    let path = root.join(WORKFLOW_PATH);
    let Some(parent) = path.parent() else {
        return Err(failed(format!("no parent for {}", path.display())));
    };

    fs::create_dir_all(parent)
        .map_err(|error| failed(format!("cannot create {}: {error}", parent.display())))?;

    match fs::symlink_metadata(&path) {
        Ok(metadata) if !metadata.file_type().is_file() => {
            return Err(failed(format!("{} is not a regular file", path.display())));
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => {
            return Err(failed(format!(
                "cannot inspect {}: {error}",
                path.display()
            )));
        }
    }

    fs::write(&path, content)
        .map_err(|error| failed(format!("cannot write {}: {error}", path.display())))
}

/// Checks that the workflow under `root` is exactly `content`.
///
/// # Errors
///
/// `AttachError` names the path and reason when the file cannot be
/// inspected or read, is not a regular file, or exceeds the size limit;
/// it names the path when the bytes differ from the template.
pub fn check_file(root: &Path, content: &str) -> Result<(), AttachError> {
    let path = root.join(WORKFLOW_PATH);
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| failed(format!("cannot inspect {}: {error}", path.display())))?;
    if !metadata.file_type().is_file() {
        return Err(failed(format!("{} is not a regular file", path.display())));
    }
    if metadata.len() > MAX_WORKFLOW_BYTES {
        return Err(failed(format!("{} is too large", path.display())));
    }

    let actual = fs::read_to_string(&path)
        .map_err(|error| failed(format!("cannot read {}: {error}", path.display())))?;

    if actual == content {
        return Ok(());
    }

    Err(failed(format!(
        "{} differs from its template; run atelier attach to render it",
        path.display(),
    )))
}
