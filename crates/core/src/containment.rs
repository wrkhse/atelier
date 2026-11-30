//! Verifies a Docker inspect file against the required containment rules.

use std::fmt;
use std::fs;
use std::io::Read;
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

    let memory = expect_u64(host, "Memory")?;
    let swap = expect_u64(host, "MemorySwap")?;
    if memory == 0 {
        return Err(invalid("Memory is 0, expected a positive limit"));
    }
    if memory != swap {
        return Err(invalid(format!("Memory is {memory}, expected {swap}")));
    }

    let nano_cpus = expect_u64(host, "NanoCpus")?;
    if nano_cpus == 0 {
        return Err(invalid("NanoCpus is 0, expected a positive limit"));
    }
    for field in ["CpuQuota", "CpuPeriod"] {
        if optional_u64(host, field)? == Some(0) {
            return Err(invalid(format!("{field} is 0, expected a positive limit")));
        }
    }

    let mounts = expect_array(root, "Mounts")?;
    for (index, mount) in mounts.iter().enumerate() {
        let entry = mount
            .as_object()
            .ok_or_else(|| invalid(format!("Mounts[{index}] is not an object")))?;
        let writable = expect_bool(entry, "RW")?;

        if writable {
            return Err(invalid(format!(
                "Mounts[{index}].RW is true, expected false",
            )));
        }

        let source = expect_str(entry, "Source")?;
        let destination = expect_str(entry, "Destination")?;
        if exposes_secret(source) || exposes_secret(destination) {
            return Err(invalid(format!(
                "Mounts[{index}] exposes a socket or credentials"
            )));
        }
    }

    Ok(())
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
        let upper = text.to_ascii_uppercase();

        if ["TOKEN", "SECRET", "PASSWORD", "CREDENTIAL"]
            .iter()
            .any(|needle| upper.contains(needle))
        {
            return Err(invalid(format!("Env[{index}] exposes credentials")));
        }
    }

    Ok(())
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

fn exposes_secret(path: &str) -> bool {
    ["docker.sock", "credentials", ".ssh"]
        .iter()
        .any(|needle| path.contains(needle))
        || path.ends_with("/token")
        || path.ends_with("/tokens")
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
    use std::fs;
    use std::path::PathBuf;
    use std::process;

    use super::verify_inspect;

    const REAL: &str = include_str!("../../../.github/ci/inspection.json");

    fn written(label: &str, content: &str) -> PathBuf {
        let path = env::temp_dir().join(format!(
            "atelier-core-inspect-{}-{label}.json",
            process::id(),
        ));
        fs::write(&path, content).expect("write inspect");
        path
    }

    #[test]
    fn the_real_inspect_passes() {
        let path = written("real", REAL);

        let checked = verify_inspect(&path);

        assert_eq!(checked, Ok(()));
        fs::remove_file(&path).expect("remove inspect");
    }

    #[test]
    fn a_changed_user_fails_by_name() {
        let mutated = REAL.replacen("10001:10001", "0:0", 1);
        let path = written("user", &mutated);

        let error = verify_inspect(&path).expect_err("a changed User fails");

        assert_eq!(
            error.to_string(),
            "invalid container inspect: User is 0:0, expected 10001:10001"
        );
        fs::remove_file(&path).expect("remove inspect");
    }

    #[test]
    fn zero_nano_cpus_fails_by_name() {
        let mutated = REAL.replacen("\"NanoCpus\": 3000000000", "\"NanoCpus\": 0", 1);
        let path = written("nano-cpus", &mutated);

        let error = verify_inspect(&path).expect_err("zero NanoCpus fails");

        assert_eq!(
            error.to_string(),
            "invalid container inspect: NanoCpus is 0, expected a positive limit"
        );
        fs::remove_file(&path).expect("remove inspect");
    }

    #[test]
    fn zero_memory_fails_by_name() {
        let mutated = REAL.replacen("\"Memory\": 14611906560", "\"Memory\": 0", 1);
        let path = written("memory", &mutated);

        let error = verify_inspect(&path).expect_err("zero Memory fails");

        assert_eq!(
            error.to_string(),
            "invalid container inspect: Memory is 0, expected a positive limit"
        );
        fs::remove_file(&path).expect("remove inspect");
    }

    #[test]
    fn a_docker_socket_mount_fails_by_name() {
        let mutated = REAL
            .replacen(
                "        }\n      ],",
                r#"        },
        {
          "Type": "bind",
          "Source": "/var/run/docker.sock",
          "Target": "/var/run/docker.sock",
          "ReadOnly": true
        }
      ],"#,
                1,
            )
            .replacen(
                "      }\n    ]",
                r#"      },
      {
        "Type": "bind",
        "Source": "/var/run/docker.sock",
        "Destination": "/var/run/docker.sock",
        "RW": false,
        "Propagation": "rprivate"
      }
    ]"#,
                1,
            );
        let path = written("socket-mount", &mutated);

        let error = verify_inspect(&path).expect_err("a docker.sock mount fails");

        assert_eq!(
            error.to_string(),
            "invalid container inspect: Mounts[1] exposes a socket or credentials"
        );
        fs::remove_file(&path).expect("remove inspect");
    }

    #[test]
    fn a_credential_env_fails_by_name() {
        let mutated = REAL.replacen(
            "\"User\": \"10001:10001\"",
            r#""User": "10001:10001",
      "Env": [
        "GITHUB_TOKEN=abc"
      ]"#,
            1,
        );
        let path = written("env", &mutated);

        let error = verify_inspect(&path).expect_err("a credential Env fails");

        assert_eq!(
            error.to_string(),
            "invalid container inspect: Env[0] exposes credentials"
        );
        fs::remove_file(&path).expect("remove inspect");
    }

    #[test]
    fn non_null_binds_fails_by_name() {
        let mutated = REAL.replacen(
            "\"Binds\": null",
            r#""Binds": [
        "/host:/container"
      ]"#,
            1,
        );
        let path = written("binds", &mutated);

        let error = verify_inspect(&path).expect_err("non-null Binds fails");

        assert_eq!(
            error.to_string(),
            "invalid container inspect: Binds is [\"/host:/container\"], expected null"
        );
        fs::remove_file(&path).expect("remove inspect");
    }
}
