//! Tests of the versioned results contract through its file boundary.
//!
//! Each test owns a fresh folder under the system temp dir and removes it
//! when done, so parallel and repeated runs never share files.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use atelier_results::{ModuleResult, RESULTS_PATH, Results, ResultsError, Status, read, write};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// A fresh folder unique to this process and test, removed by the caller.
fn scratch(label: &str) -> Result<PathBuf, std::io::Error> {
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("atelier-results-{}-{label}-{serial}", process::id());
    let dir = env::temp_dir().join(name);

    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A valid version-1 run with one passing module and one measurement.
fn sample() -> Results {
    Results {
        version: 1,
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "topic".to_owned(),
        atelier_version: "0.2.0-rc.2".to_owned(),
        binary_digest: "sha256:0123456789abcdef".to_owned(),
        modules: vec![ModuleResult {
            name: "core".to_owned(),
            check: "rust/test".to_owned(),
            status: Status::Pass,
            elapsed_ms: 1234,
            findings: vec!["one finding".to_owned()],
            measurements: vec![serde_json::json!({"ir": 42})],
            reason: None,
        }],
    }
}

/// Writes `contents` to `name` in `dir`.
fn written(
    dir: &Path,
    name: &str,
    contents: &str,
) -> Result<PathBuf, std::io::Error> {
    let path = dir.join(name);
    fs::write(&path, contents)?;
    Ok(path)
}

#[test]
fn write_then_read_round_trips() {
    let dir = scratch("roundtrip").expect("scratch folder");
    let path = dir.join("results/v1.json");
    let original = sample();

    write(&path, &original).expect("write results");
    let stored = fs::read_to_string(&path).expect("read stored results");

    assert!(stored.ends_with('\n') && !stored.ends_with("\n\n"));
    assert!(stored.contains("\"status\": \"pass\""));
    assert_eq!(read(&path), Ok(original));

    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn omitted_measurements_and_findings_default_to_empty() {
    let dir = scratch("defaults").expect("scratch folder");
    let json = r#"{
        "version": 1,
        "commit": "abc123",
        "base": "main",
        "target": "topic",
        "atelier_version": "0.2.0-rc.2",
        "binary_digest": "sha256:0123456789abcdef",
        "modules": [{
            "name": "core",
            "check": "rust/test",
            "status": "skipped",
            "elapsed_ms": 0
        }]
    }"#;
    let path = written(&dir, "v1.json", json).expect("write file");

    let results = read(&path).expect("valid results");
    let module = results.modules.first().expect("one module");

    assert_eq!(module.status, Status::Skipped);
    assert_eq!(module.findings, Vec::<String>::new());
    assert_eq!(module.measurements, Vec::<serde_json::Value>::new());

    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn skipped_module_with_reason_round_trips() {
    let dir = scratch("skip-reason").expect("scratch folder");
    let path = dir.join("results/v1.json");
    let mut results = sample();
    let module = results.modules.first_mut().expect("one module");
    module.status = Status::Skipped;
    module.reason = Some("not selected by the project check policy".to_owned());

    write(&path, &results).expect("write results");

    assert_eq!(read(&path), Ok(results));

    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn a_module_without_a_reason_omits_the_key() {
    let dir = scratch("no-reason").expect("scratch folder");
    let path = dir.join("results/v1.json");

    write(&path, &sample()).expect("write results");
    let stored = fs::read_to_string(&path).expect("read stored results");
    let value: serde_json::Value = serde_json::from_str(&stored).expect("valid json");
    let module = &value["modules"][0];

    assert!(module.get("reason").is_none());

    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[cfg(unix)]
#[test]
fn a_symlink_is_not_a_regular_file() {
    let dir = scratch("symlink").expect("scratch folder");
    let target = written(&dir, "target.json", "{}").expect("write file");
    let link = dir.join("link.json");
    std::os::unix::fs::symlink(&target, &link).expect("make symlink");

    let refused = read(&link);

    assert_eq!(refused.err(), Some(ResultsError::NotRegular));
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn an_empty_file_is_refused() {
    let dir = scratch("empty").expect("scratch folder");
    let path = written(&dir, "v1.json", "").expect("write file");

    assert_eq!(read(&path).err(), Some(ResultsError::Empty));

    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn malformed_json_is_invalid() {
    let dir = scratch("malformed").expect("scratch folder");
    let path = written(&dir, "v1.json", "{x}").expect("write file");

    let refused = read(&path).err();

    assert!(matches!(refused, Some(ResultsError::Invalid(_))));
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn a_newer_version_is_invalid() {
    let dir = scratch("version").expect("scratch folder");
    let path = dir.join("v1.json");
    let mut results = sample();
    results.version = 2;

    write(&path, &results).expect("write results");
    let refused = read(&path).err();

    let expected = ResultsError::Invalid("unsupported results version".to_owned());
    assert_eq!(refused, Some(expected));
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn a_run_without_modules_is_invalid() {
    let dir = scratch("no-modules").expect("scratch folder");
    let path = dir.join("v1.json");
    let mut results = sample();
    results.modules.clear();

    write(&path, &results).expect("write results");
    let refused = read(&path).err();

    let expected = ResultsError::Invalid("results have no modules".to_owned());
    assert_eq!(refused, Some(expected));
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn read_refuses_duplicate_module_names() {
    let dir = scratch("duplicate-names").expect("scratch folder");
    let path = dir.join("v1.json");
    let mut results = sample();
    let duplicate = results.modules[0].clone();
    results.modules.push(duplicate);

    write(&path, &results).expect("write results");
    let refused = read(&path).err();

    assert!(matches!(
        &refused,
        Some(ResultsError::Invalid(reason)) if reason.contains("duplicate module")
    ));

    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
fn results_path_is_the_versioned_contract() {
    assert_eq!(RESULTS_PATH, "results/v1.json");
}
