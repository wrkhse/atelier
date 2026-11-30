//! Exercises the results contract through its public API, the boundary the
//! runner and gates use. Miri cannot do the file work, so it skips these.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};

use atelier_results::{
    ModuleResult, RESULTS_PATH, Results, ResultsError, Status, read, write,
};

/// One per process, so parallel tests never share a folder.
static NEXT: AtomicU64 = AtomicU64::new(0);

/// A fresh folder under the system temp dir, unique to this process and test.
fn scratch() -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = env::temp_dir().join(format!("atelier-results-{}-{n}", process::id()));

    fs::create_dir_all(&dir).expect("create scratch folder");

    dir
}

/// A run with no findings and no measurements: the common case, where both
/// optional fields are absent from the data the caller gathered.
fn sample() -> Results {
    Results {
        version: 1,
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "feature".to_owned(),
        atelier_version: "0.2.0-rc.2".to_owned(),
        binary_digest: "deadbeef".to_owned(),
        modules: vec![ModuleResult {
            name: "core".to_owned(),
            check: "rust/test".to_owned(),
            status: Status::Pass,
            elapsed_ms: 12,
            findings: Vec::new(),
            measurements: Vec::new(),
        }],
    }
}

#[test]
#[cfg_attr(miri, ignore)]
fn results_path_names_the_versioned_file() {
    assert_eq!(RESULTS_PATH, "results/v1.json");
}

#[test]
#[cfg_attr(miri, ignore)]
fn a_written_file_round_trips_with_one_trailing_newline() {
    let dir = scratch();
    let path = dir.join(RESULTS_PATH);
    let written = sample();

    write(&path, &written).expect("write results");

    let text = fs::read_to_string(&path).expect("read the written file");
    let value: serde_json::Value =
        serde_json::from_str(&text).expect("parse the file");

    assert!(text.ends_with('\n'));
    assert!(!text.ends_with("\n\n"));
    assert_eq!(value["modules"][0]["status"], "pass");
    assert_eq!(read(&path).expect("read results"), written);

    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
#[cfg_attr(miri, ignore)]
fn a_missing_measurements_field_defaults_to_empty() {
    let dir = scratch();
    let path = dir.join("v1.json");
    let raw = r#"{
  "version": 1,
  "commit": "abc123",
  "base": "main",
  "target": "feature",
  "atelier_version": "0.2.0-rc.2",
  "binary_digest": "deadbeef",
  "modules": [{
    "name": "core",
    "check": "rust/test",
    "status": "pass",
    "elapsed_ms": 12
  }]
}"#;

    fs::write(&path, raw).expect("write results without optional fields");

    let read_back = read(&path).expect("read results");

    assert_eq!(read_back, sample());
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
#[cfg_attr(miri, ignore)]
#[cfg(unix)]
fn read_refuses_a_symlink() {
    use std::os::unix::fs::symlink;

    let dir = scratch();
    let path = dir.join("v1.json");

    write(&path, &sample()).expect("write results");

    let link = dir.join("link.json");

    symlink(&path, &link).expect("create symlink");

    assert_eq!(read(&link), Err(ResultsError::NotRegular));
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
#[cfg_attr(miri, ignore)]
fn read_refuses_an_empty_file() {
    let dir = scratch();
    let path = dir.join("v1.json");

    fs::write(&path, "").expect("write empty file");

    assert_eq!(read(&path), Err(ResultsError::Empty));
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}

#[test]
#[cfg_attr(miri, ignore)]
fn read_refuses_malformed_json() {
    let dir = scratch();
    let path = dir.join("v1.json");

    fs::write(&path, "{").expect("write malformed json");

    assert!(matches!(read(&path), Err(ResultsError::Invalid(_))));
    fs::remove_dir_all(&dir).expect("remove scratch folder");
}
