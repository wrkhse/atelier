//! Integration tests over the crate's public API.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;

use atelier_core::attach::{WORKFLOW_PATH, check_file, render, write_file};
use atelier_core::config::parse;
use atelier_core::containment::verify_inspect;
use atelier_core::plan::affected;
use atelier_core::preset::rust;
use atelier_core::run::run_all;
use atelier_core::{Module, ModuleError, RunContext, Stage};
use atelier_results::{ModuleResult, Status};

/// The plan's example config: two targets, one module and a pinned digest.
const PLAN_EXAMPLE: &str = r#"
# The plan's example config.
[atelier]
version = 1
preset = "rust"
targets = ["crates/core", "reporter"]
pin = "v0.2.0-rc.2"
digest = "sha256:ade39a710ef85f3506cffcfec3e8a24ba090badef1dff2fb798f71d878833fea"

[modules.moon]
runner = "moon ci"
"#;

const REAL_INSPECT: &str = include_str!("../../../.github/ci/inspection.json");

fn unique_dir(label: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("atelier-core-test-{}-{label}", process::id(),));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create test directory");
    dir
}

#[test]
fn config_parses_the_plan_example_and_rejects_an_unknown_key() {
    let config = parse(PLAN_EXAMPLE).expect("plan example parses");

    assert_eq!(config.version, 1);
    assert_eq!(config.preset, "rust");
    assert_eq!(config.targets, ["crates/core", "reporter"]);
    assert_eq!(config.pin, "v0.2.0-rc.2");
    assert!(config.digest.starts_with("sha256:"));

    let moon = config.modules.get("moon").expect("moon module");
    assert_eq!(moon.runner, "moon ci");

    let bad = PLAN_EXAMPLE.replace("preset = \"rust\"", "bogus = \"rust\"");
    let error = parse(&bad).expect_err("unknown key is refused");

    assert_eq!(
        error.to_string(),
        "invalid config: unknown key bogus in [atelier]"
    );
}

#[test]
fn attach_render_write_check_and_rejects_a_stale_file() {
    let dir = unique_dir("attach");
    let digest = "sha256:abc";
    let command = "ci";
    let content = render("v0.2.0-rc.2", digest, command);

    assert!(content.contains("v0.2.0-rc.2"));
    assert!(!content.contains("${PIN}"));
    assert!(content.contains(digest));
    assert!(content.contains(command));
    assert!(!content.contains("${DIGEST}"));
    assert!(!content.contains("${COMMAND}"));

    for marker in [
        "on:",
        "permissions:",
        "contents: read",
        "actions/checkout@",
        "persist-credentials: false",
        "chmod +x .atelier/atelier",
        "sha256sum -c -",
        "${digest#sha256:}",
        command,
    ] {
        assert!(content.contains(marker), "missing marker: {marker}");
    }

    write_file(&dir, &content).expect("write workflow");
    check_file(&dir, &content).expect("workflow matches its template");

    let path = dir.join(WORKFLOW_PATH);
    let before = fs::read(&path).expect("read workflow");
    write_file(&dir, &content).expect("write workflow again");
    let after = fs::read(&path).expect("read workflow again");

    assert_eq!(before, after);

    fs::write(&path, format!("{content}\n# stale")).expect("edit workflow");
    let error = check_file(&dir, &content).expect_err("stale workflow fails");

    assert_eq!(
        error.to_string(),
        format!(
            "{} differs from its template; run atelier attach to render it",
            path.display()
        )
    );
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn attach_stale_detection_covers_a_changed_digest_and_command() {
    let dir = unique_dir("attach-changed-tokens");
    let original = render("v0.2.0-rc.2", "sha256:abc", "ci");
    let changed = render("v0.2.0-rc.2", "sha256:def", "lint");

    assert_ne!(original, changed);
    assert!(changed.contains("sha256:def"));
    assert!(changed.contains("lint"));
    assert!(!changed.contains("sha256:abc"));
    assert!(!changed.contains("${DIGEST}"));
    assert!(!changed.contains("${COMMAND}"));

    write_file(&dir, &original).expect("write original workflow");
    let error = check_file(&dir, &changed).expect_err("changed tokens fail");

    let path = dir.join(WORKFLOW_PATH);
    assert_eq!(
        error.to_string(),
        format!(
            "{} differs from its template; run atelier attach to render it",
            path.display()
        )
    );
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn affected_plan_returns_only_moon_for_a_rust_file() {
    let preset = rust();
    let changes = [PathBuf::from("crates/core/src/lib.rs")];

    let names = affected(&preset.modules, &changes);

    assert_eq!(names, ["moon".to_owned()]);
}

#[test]
fn affected_plan_returns_moon_for_a_path_under_moon() {
    let preset = rust();
    let changes = [PathBuf::from("crates/core/.moon/tasks.toml")];

    let names = affected(&preset.modules, &changes);

    assert_eq!(names, ["moon".to_owned()]);
}

#[test]
fn affected_plan_returns_no_modules_for_a_docs_only_path() {
    let preset = rust();
    let changes = [PathBuf::from("docs/GLOSSARY.md")];

    let names = affected(&preset.modules, &changes);

    assert!(names.is_empty());
}

struct Passing;

impl Module for Passing {
    fn name(&self) -> &'static str {
        "moon"
    }

    fn stage(&self) -> Stage {
        Stage::Quick
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        true
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        Ok(ModuleResult {
            name: "moon".to_owned(),
            check: "not-the-name".to_owned(),
            status: Status::Pass,
            elapsed_ms: 1,
            findings: Vec::new(),
            measurements: Vec::new(),
        })
    }
}

struct Untouched;

impl Module for Untouched {
    fn name(&self) -> &'static str {
        "other"
    }

    fn stage(&self) -> Stage {
        Stage::Review
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        false
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        Ok(ModuleResult {
            name: "other".to_owned(),
            check: "other".to_owned(),
            status: Status::Fail,
            elapsed_ms: 0,
            findings: Vec::new(),
            measurements: Vec::new(),
        })
    }
}

#[test]
fn run_all_skips_unaffected_modules_and_names_each_check() {
    let dir = unique_dir("run");
    let ctx = RunContext {
        root: dir.clone(),
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "head".to_owned(),
        tasks: Vec::new(),
    };
    let passing = Passing;
    let untouched = Untouched;
    let modules: Vec<&dyn Module> = vec![&passing, &untouched];

    let results = run_all(&modules, &ctx, &[]);

    let ran = results.first().expect("first result");
    assert_eq!(ran.name, "moon");
    assert_eq!(ran.check, "moon");
    assert_eq!(ran.status, Status::Pass);

    let skipped = results.get(1).expect("second result");
    assert_eq!(skipped.name, "other");
    assert_eq!(skipped.status, Status::Skipped);
    assert_eq!(skipped.elapsed_ms, 0);
    assert!(skipped.findings.is_empty());
    assert!(skipped.measurements.is_empty());

    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_accepts_the_real_inspect_and_names_a_changed_user() {
    let dir = unique_dir("containment");
    let path = dir.join("inspection.json");

    fs::write(&path, REAL_INSPECT).expect("write inspect");
    verify_inspect(&path).expect("real inspect passes");

    let mutated = REAL_INSPECT.replacen("10001:10001", "0:0", 1);
    fs::write(&path, mutated).expect("write mutated inspect");
    let error = verify_inspect(&path).expect_err("mutated inspect fails");

    assert_eq!(
        error.to_string(),
        "invalid container inspect: User is 0:0, expected 10001:10001"
    );
    fs::remove_dir_all(&dir).expect("remove test directory");
}
