//! Renders the pinned workflow shim and checks it byte for byte.

use std::fmt;
use std::fs;
use std::path::Path;

/// The workflow template, with `${PIN}`, `${DIGEST}` and `${COMMAND}` tokens.
const TEMPLATE: &str = include_str!("../../../templates/github/ci.yml");

/// Where the rendered workflow lives, relative to the workspace root.
pub const WORKFLOW_PATH: &str = ".github/workflows/ci.yml";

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
/// created or the workflow cannot be written. Writing the same content again
/// leaves the file unchanged.
pub fn write_file(root: &Path, content: &str) -> Result<(), AttachError> {
    let path = root.join(WORKFLOW_PATH);
    let Some(parent) = path.parent() else {
        return Err(failed(format!("no parent for {}", path.display())));
    };

    fs::create_dir_all(parent).map_err(|error| {
        failed(format!("cannot create {}: {error}", parent.display()))
    })?;
    fs::write(&path, content)
        .map_err(|error| failed(format!("cannot write {}: {error}", path.display())))
}

/// Checks that the workflow under `root` is exactly `content`.
///
/// # Errors
///
/// `AttachError` names the path and reason when the file cannot be read,
/// and names the path when its bytes differ from the template.
pub fn check_file(root: &Path, content: &str) -> Result<(), AttachError> {
    let path = root.join(WORKFLOW_PATH);
    let actual = fs::read_to_string(&path).map_err(|error| {
        failed(format!("cannot read {}: {error}", path.display()))
    })?;

    if actual == content {
        return Ok(());
    }

    Err(failed(format!(
        "{} differs from its template; run atelier attach to render it",
        path.display(),
    )))
}
