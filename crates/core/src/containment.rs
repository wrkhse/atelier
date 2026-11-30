//! Verifies a Docker inspect file against the required containment rules.

use std::fmt;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Component;
use std::path::Path;

use serde_json::{Map, Value};

/// The largest inspect file read, in bytes.
const MAX_BYTES: u64 = 1_048_576;

/// Why an inspect file was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainmentError(String);

impl fmt::Display for ContainmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = &self.0;
        write!(f, "invalid container inspect: {reason}")
    }
}

impl std::error::Error for ContainmentError {}

fn invalid(reason: impl Into<String>) -> ContainmentError {
    ContainmentError(reason.into())
}

/// Checks that `path` is a bounded regular JSON inspect of one contained
/// container.
///
/// # Errors
///
/// `ContainmentError` names the reason when the path is not a regular file,
/// the file is unreadable, oversized or malformed, it is not an array of one
/// object, or a field differs from its required value.
pub fn verify_inspect(path: &Path) -> Result<(), ContainmentError> {
    let text = read_bounded(path)?;
    let value: Value =
        serde_json::from_str(&text).map_err(|error| invalid(format!("malformed json: {error}")))?;

    let entries = value
        .as_array()
        .ok_or_else(|| invalid("inspect is not an array"))?;
    if entries.len() != 1 {
        let count = entries.len();
        return Err(invalid(format!("inspect has {count} entries, expected 1")));
    }

    let entry = entries
        .first()
        .ok_or_else(|| invalid("inspect has no entries"))?;
    let object = entry
        .as_object()
        .ok_or_else(|| invalid("inspect entry is not an object"))?;

    check(object)
}

/// Reads a bounded regular file, refusing links and directories.
fn read_bounded(path: &Path) -> Result<String, ContainmentError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| invalid("inspect is not a regular file"))?;
    if !metadata.file_type().is_file() {
        return Err(invalid("inspect is not a regular file"));
    }

    let file = fs::File::open(path).map_err(|_| invalid("unreadable inspect"))?;
    let mut limited = file.take(MAX_BYTES.saturating_add(1));
    let mut raw = Vec::new();

    limited
        .read_to_end(&mut raw)
        .map_err(|error| invalid(format!("unreadable inspect: {error}")))?;

    let size = u64::try_from(raw.len()).map_err(|_| invalid("oversized inspect"))?;
    if size > MAX_BYTES {
        return Err(invalid("oversized inspect"));
    }

    String::from_utf8(raw).map_err(|_| invalid("inspect is not utf8"))
}

fn check(root: &Map<String, Value>) -> Result<(), ContainmentError> {
    let config = expect_object(root, "Config")?;
    check_str(config, "User", "10001:10001")?;
    check_env(config)?;

    let host = expect_object(root, "HostConfig")?;
    check_null(host, "CapAdd")?;
    check_null(host, "Binds")?;
    check_null(host, "VolumesFrom")?;
    check_empty_array(host, "Devices")?;
    check_one_str(host, "CapDrop", "ALL")?;
    check_one_str(host, "SecurityOpt", "no-new-privileges")?;
    check_bool(host, "Privileged", false)?;
    check_str(host, "PidMode", "")?;
    check_str(host, "IpcMode", "private")?;
    check_str(host, "NetworkMode", "none")?;
    check_u64(host, "PidsLimit", 4096)?;

    check_memory(host)?;
    check_cpu(host)?;
    check_mounts(root)
}

/// Refuses credentials passed through environment variables.
fn check_env(object: &Map<String, Value>) -> Result<(), ContainmentError> {
    let Some(value) = object.get("Env") else {
        return Ok(());
    };

    let values = value
        .as_array()
        .ok_or_else(|| invalid("Env is not an array"))?;

    for (index, entry) in values.iter().enumerate() {
        let text = entry
            .as_str()
            .ok_or_else(|| invalid(format!("Env[{index}] is not a string")))?;
        let name = text
            .split_once('=')
            .map_or(text, |(name, _)| name)
            .to_ascii_uppercase();

        if ["TOKEN", "SECRET", "PASSWORD", "CREDENTIAL", "SOCK", "KEY"]
            .iter()
            .any(|&needle| name.contains(needle))
            || (name.contains("PAT") && name != "PATH")
        {
            return Err(invalid(format!("Env[{index}] exposes credentials")));
        }
    }

    Ok(())
}

/// Memory must be a positive limit that matches its swap ceiling.
fn check_memory(host: &Map<String, Value>) -> Result<(), ContainmentError> {
    let memory = expect_u64(host, "Memory")?;
    let swap = expect_u64(host, "MemorySwap")?;

    if memory == 0 {
        return Err(invalid("Memory is 0, expected a positive limit"));
    }
    if memory != swap {
        return Err(invalid(format!("Memory is {memory}, expected {swap}")));
    }

    Ok(())
}

/// CPU limits must be positive; a present but zero quota or period is refused.
fn check_cpu(host: &Map<String, Value>) -> Result<(), ContainmentError> {
    let nano_cpus = expect_u64(host, "NanoCpus")?;
    if nano_cpus == 0 {
        return Err(invalid("NanoCpus is 0, expected a positive limit"));
    }

    for field in ["CpuQuota", "CpuPeriod"] {
        if optional_u64(host, field)? == Some(0) {
            return Err(invalid(format!("{field} is 0, expected a positive limit")));
        }
    }

    Ok(())
}

/// Checks the mounts reported at the top level of the inspect.
fn check_mounts(root: &Map<String, Value>) -> Result<(), ContainmentError> {
    let mounts = expect_array(root, "Mounts")?;

    for (index, mount) in mounts.iter().enumerate() {
        let entry = mount
            .as_object()
            .ok_or_else(|| invalid(format!("Mounts[{index}] is not an object")))?;

        if expect_bool(entry, "RW")? {
            return Err(invalid(format!(
                "Mounts[{index}].RW is true, expected false"
            )));
        }

        for field in ["Source", "Destination"] {
            let path = expect_str(entry, field)?;

            if exposes_secret(path) {
                return Err(invalid(format!(
                    "Mounts[{index}].{field} exposes a socket or credentials"
                )));
            }
            if protected_root(path) {
                return Err(invalid(format!(
                    "Mounts[{index}].{field} is a protected root"
                )));
            }
            if has_parent_component(path) {
                return Err(invalid(format!("Mounts[{index}].{field} escapes its root")));
            }

            if field == "Source" {
                if !permitted_source(path, "/home/runner/work/") {
                    return Err(invalid(format!(
                        "Mounts[{index}].{field} source is not permitted"
                    )));
                }
            } else if !["/reports", "/binary", "/source", "/head-in"].contains(&path) {
                return Err(invalid(format!(
                    "Mounts[{index}].{field} destination is not permitted"
                )));
            }
        }
    }

    Ok(())
}

fn exposes_secret(path: &str) -> bool {
    ["docker.sock", "credentials", ".ssh"]
        .iter()
        .any(|&needle| path.contains(needle))
        || path.ends_with("/token")
        || path.ends_with("/tokens")
}

fn protected_root(path: &str) -> bool {
    [
        "/", "/root", "/home", "/var/run", "/etc", "/proc", "/sys", "/dev",
    ]
    .contains(&path)
}

/// True when any path component steps above its parent.
fn has_parent_component(path: &str) -> bool {
    Path::new(path)
        .components()
        .any(|component| component == Component::ParentDir)
}

/// A source must resolve under `root` without stepping above its parent.
///
/// Every existing ancestor is resolved and must stay under `root`, so a
/// symlink in an intermediate component cannot escape. The first absent
/// component ends the walk: nothing below it can exist, so the remaining
/// components are accepted lexically. Every other resolution error is
/// denied.
fn permitted_source(source: &str, root: &str) -> bool {
    if !source.starts_with(root) || has_parent_component(source) {
        return false;
    }

    let Some(tail) = source.strip_prefix(root) else {
        return false;
    };
    let mut prefix = root.to_owned();

    for part in tail.split('/') {
        if part.is_empty() {
            continue;
        }
        prefix.push('/');
        prefix.push_str(part);

        match fs::canonicalize(&prefix) {
            Ok(canonical) => {
                if !canonical.to_string_lossy().starts_with(root) {
                    return false;
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return true;
            }
            Err(_) => return false,
        }
    }

    true
}

fn expect_object<'a>(
    object: &'a Map<String, Value>,
    field: &str,
) -> Result<&'a Map<String, Value>, ContainmentError> {
    let value = object
        .get(field)
        .ok_or_else(|| invalid(format!("missing {field}")))?;

    value
        .as_object()
        .ok_or_else(|| invalid(format!("{field} is not an object")))
}

fn expect_str<'a>(
    object: &'a Map<String, Value>,
    field: &str,
) -> Result<&'a str, ContainmentError> {
    let value = object
        .get(field)
        .ok_or_else(|| invalid(format!("missing {field}")))?;

    value
        .as_str()
        .ok_or_else(|| invalid(format!("{field} is not a string")))
}

fn expect_bool(object: &Map<String, Value>, field: &str) -> Result<bool, ContainmentError> {
    let value = object
        .get(field)
        .ok_or_else(|| invalid(format!("missing {field}")))?;

    value
        .as_bool()
        .ok_or_else(|| invalid(format!("{field} is not a boolean")))
}

fn expect_u64(object: &Map<String, Value>, field: &str) -> Result<u64, ContainmentError> {
    let value = object
        .get(field)
        .ok_or_else(|| invalid(format!("missing {field}")))?;

    value
        .as_u64()
        .ok_or_else(|| invalid(format!("{field} is not an unsigned integer")))
}

/// Reads an unsigned field only when the inspect contains it.
fn optional_u64(object: &Map<String, Value>, field: &str) -> Result<Option<u64>, ContainmentError> {
    let Some(value) = object.get(field) else {
        return Ok(None);
    };

    let number = value
        .as_u64()
        .ok_or_else(|| invalid(format!("{field} is not an unsigned integer")))?;

    Ok(Some(number))
}

fn expect_array<'a>(
    object: &'a Map<String, Value>,
    field: &str,
) -> Result<&'a [Value], ContainmentError> {
    let value = object
        .get(field)
        .ok_or_else(|| invalid(format!("missing {field}")))?;

    let values = value
        .as_array()
        .ok_or_else(|| invalid(format!("{field} is not an array")))?;

    Ok(values)
}

fn check_null(object: &Map<String, Value>, field: &str) -> Result<(), ContainmentError> {
    let value = object
        .get(field)
        .ok_or_else(|| invalid(format!("missing {field}")))?;

    if value.is_null() {
        return Ok(());
    }

    Err(invalid(format!("{field} is {value}, expected null")))
}

fn check_empty_array(object: &Map<String, Value>, field: &str) -> Result<(), ContainmentError> {
    let values = expect_array(object, field)?;

    if values.is_empty() {
        return Ok(());
    }

    Err(invalid(format!("{field} is not empty, expected []")))
}

fn check_str(
    object: &Map<String, Value>,
    field: &str,
    expected: &str,
) -> Result<(), ContainmentError> {
    let actual = expect_str(object, field)?;

    if actual == expected {
        return Ok(());
    }

    Err(invalid(format!("{field} is {actual}, expected {expected}")))
}

fn check_bool(
    object: &Map<String, Value>,
    field: &str,
    expected: bool,
) -> Result<(), ContainmentError> {
    let actual = expect_bool(object, field)?;

    if actual == expected {
        return Ok(());
    }

    Err(invalid(format!("{field} is {actual}, expected {expected}")))
}

fn check_u64(
    object: &Map<String, Value>,
    field: &str,
    expected: u64,
) -> Result<(), ContainmentError> {
    let actual = expect_u64(object, field)?;

    if actual == expected {
        return Ok(());
    }

    Err(invalid(format!("{field} is {actual}, expected {expected}")))
}

fn check_one_str(
    object: &Map<String, Value>,
    field: &str,
    expected: &str,
) -> Result<(), ContainmentError> {
    let values = expect_array(object, field)?;

    if values.len() != 1 {
        let count = values.len();
        return Err(invalid(format!("{field} has {count} entries, expected 1")));
    }

    let Some(value) = values.first() else {
        return Err(invalid(format!("{field} is empty")));
    };
    let actual = value
        .as_str()
        .ok_or_else(|| invalid(format!("{field}[0] is not a string")))?;

    if actual == expected {
        return Ok(());
    }

    Err(invalid(format!(
        "{field}[0] is {actual}, expected {expected}"
    )))
}

#[cfg(test)]
mod tests {
    use std::env;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use std::process;

    use super::*;

    #[test]
    fn source_rejects_parent_components() {
        let dir = env::temp_dir().join(format!("atelier-containment-parent-{}", process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");

        assert!(has_parent_component("/home/runner/work/../../etc"));
        assert!(!permitted_source(
            "/home/runner/work/../../etc",
            "/home/runner/work/"
        ));

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    #[cfg(unix)]
    fn source_rejects_symlink_escape() {
        let root = env::temp_dir().join(format!("atelier-containment-symlink-{}", process::id()));
        let inside = root.join("inside");
        fs::create_dir_all(&inside).expect("create inside dir");
        symlink("/etc", root.join("link")).expect("create symlink");

        let canonical = fs::canonicalize(&root).expect("canonical root");
        let root_arg = format!("{}/", canonical.display());
        assert!(!permitted_source(&format!("{root_arg}link"), &root_arg));
        assert!(permitted_source(&format!("{root_arg}inside"), &root_arg));

        fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    #[cfg(unix)]
    fn source_rejects_escaping_intermediate_symlink() {
        let root = env::temp_dir().join(format!(
            "atelier-containment-escape-{}",
            process::id()
        ));
        fs::create_dir_all(&root).expect("create temp dir");
        symlink("/etc", root.join("escape")).expect("create symlink");

        let canonical = fs::canonicalize(&root).expect("canonical root");
        let root_arg = format!("{}/", canonical.display());
        assert!(!permitted_source(
            &format!("{root_arg}escape/leaf"),
            &root_arg
        ));

        fs::remove_dir_all(&root).expect("remove temp dir");
    }

    #[test]
    fn source_accepts_a_workspace_path() {
        let dir = env::temp_dir().join(format!("atelier-containment-workspace-{}", process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");

        assert!(!has_parent_component(
            "/home/runner/work/_temp/atelier-reports"
        ));
        assert!(permitted_source(
            "/home/runner/work/_temp/atelier-reports",
            "/home/runner/work/",
        ));

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    #[cfg(unix)]
    fn source_denies_canonicalize_errors() {
        use std::os::unix::fs::PermissionsExt;

        let dir = env::temp_dir().join(format!(
            "atelier-containment-canonicalize-{}",
            process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        let root_arg = format!("{}/", dir.display());

        // A file used as a directory component gives NotADirectory.
        fs::write(dir.join("not-a-directory"), b"file").expect("create file");
        assert!(!permitted_source(
            &format!("{root_arg}not-a-directory/child"),
            &root_arg
        ));

        // A directory the process cannot enter gives a permission error.
        let blocked = dir.join("blocked");
        fs::create_dir_all(&blocked).expect("create blocked dir");
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000))
            .expect("remove traversal permission");
        assert!(!permitted_source(
            &format!("{root_arg}blocked/child"),
            &root_arg
        ));

        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o700))
            .expect("restore traversal permission");
        fs::remove_dir_all(&dir).expect("remove temp dir");
    }

    #[test]
    fn source_accepts_a_missing_path_lexically() {
        let dir = env::temp_dir().join(format!("atelier-containment-missing-{}", process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        let root_arg = format!("{}/", dir.display());
        let missing = format!("{root_arg}not-created");

        // A missing leaf cannot hold a symlink, so lexical checks decide.
        assert!(permitted_source(&missing, &root_arg));

        fs::remove_dir_all(&dir).expect("remove temp dir");
    }
}
