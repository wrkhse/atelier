//! Integration tests over the crate's public API.

use std::env;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};

use atelier_core::attach::{WORKFLOW_PATH, check_file, render, write_file};
use atelier_core::config::{CheckPolicy, parse};
use atelier_core::containment::verify_inspect;
use atelier_core::plan::affected;
use atelier_core::policy::{Verdict, verdict};
use atelier_core::preset::rust;
use atelier_core::run::{run_all, run_policy};
use atelier_core::{Module, ModuleError, RunContext, Stage};
use atelier_results::{ModuleResult, Results, Status};

const DIGEST: &str = concat!(
    "sha256:ade39a710ef85f3506cffcfec3e8a24ba090badef1dff2fb798f71d8",
    "78833fea"
);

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

fn unique_dir(label: &str) -> Result<PathBuf, std::io::Error> {
    let dir = env::temp_dir().join(format!("atelier-core-test-{}-{label}", process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn config_parses_the_example_and_names_an_unknown_key_and_short_digest() {
    let config = parse(PLAN_EXAMPLE).expect("example config parses");

    assert_eq!(config.version, 1);
    assert_eq!(config.preset, "rust");
    assert_eq!(config.targets, ["crates/core", "reporter"]);
    assert_eq!(config.pin, "v0.2.0-rc.2");
    assert_eq!(config.digest, DIGEST);
    let moon = config.modules.get("moon").expect("moon module");
    assert_eq!(moon.runner, "moon ci");

    let unknown = PLAN_EXAMPLE.replace("preset = \"rust\"", "bogus = \"rust\"");
    let error = parse(&unknown).expect_err("unknown key is refused");
    assert_eq!(
        error.to_string(),
        "invalid config: unknown key bogus in [atelier]"
    );

    let short = PLAN_EXAMPLE.replace(DIGEST, "sha256:abc");
    let error = parse(&short).expect_err("short digest is refused");
    assert_eq!(
        error.to_string(),
        "invalid config: digest must be sha256: followed by 64 hex digits"
    );
}

#[test]
fn attach_render_write_check_and_rejects_a_stale_file() {
    let dir = unique_dir("attach").expect("create temp dir");
    let content = render("v0.2.0-rc.2", DIGEST, "ci");

    assert!(content.contains("v0.2.0-rc.2"));
    assert!(content.contains(DIGEST));
    assert!(content.contains("./.atelier/atelier ci"));
    assert!(!content.contains("${PIN}"));
    assert!(!content.contains("${DIGEST}"));
    assert!(!content.contains("${COMMAND}"));

    for marker in [
        "on:",
        "permissions:",
        "contents: read",
        "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7.0.1",
        "persist-credentials: false",
        "mkdir -p .atelier",
        "sha256sum -c -",
        "${digest#sha256:}",
        "chmod +x .atelier/atelier",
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
fn attach_changed_digest_or_command_renders_differently() {
    let dir = unique_dir("attach-tokens").expect("create temp dir");
    let original = render("v0.2.0-rc.2", "sha256:abc", "ci");
    let changed_digest = render("v0.2.0-rc.2", "sha256:def", "ci");
    let changed_command = render("v0.2.0-rc.2", "sha256:abc", "lint");

    assert_ne!(original, changed_digest);
    assert_ne!(original, changed_command);
    assert!(changed_digest.contains("sha256:def"));
    assert!(changed_command.contains("./.atelier/atelier lint"));

    write_file(&dir, &original).expect("write original workflow");
    let path = dir.join(WORKFLOW_PATH);
    let error = check_file(&dir, &changed_digest).expect_err("changed digest fails");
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
fn affected_plan_returns_moon_for_a_rust_file() {
    let preset = rust();
    let changes = [PathBuf::from("crates/core/src/lib.rs")];

    assert_eq!(affected(&preset.modules, &changes), ["moon".to_owned()]);
}

#[test]
fn affected_plan_returns_moon_for_a_path_under_moon() {
    let preset = rust();
    let changes = [PathBuf::from("crates/core/.moon/tasks/rust.yml")];

    assert_eq!(affected(&preset.modules, &changes), ["moon".to_owned()]);
}

#[test]
fn affected_plan_returns_nothing_for_a_docs_only_path() {
    let preset = rust();
    let changes = [PathBuf::from("docs/GLOSSARY.md")];

    assert_eq!(affected(&preset.modules, &changes).len(), 0);
}

struct Quick;

impl Module for Quick {
    fn name(&self) -> &'static str {
        "quick"
    }

    fn stage(&self) -> Stage {
        Stage::Quick
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        true
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        Ok(ModuleResult {
            name: "wrong-name".to_owned(),
            check: "wrong-check".to_owned(),
            status: Status::Pass,
            elapsed_ms: 7,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: None,
        })
    }
}

struct Review;

impl Module for Review {
    fn name(&self) -> &'static str {
        "review"
    }

    fn stage(&self) -> Stage {
        Stage::Review
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        true
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        Ok(ModuleResult {
            name: "review".to_owned(),
            check: "wrong-check".to_owned(),
            status: Status::Pass,
            elapsed_ms: 3,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: None,
        })
    }
}

struct Untouched;

impl Module for Untouched {
    fn name(&self) -> &'static str {
        "untouched"
    }

    fn stage(&self) -> Stage {
        Stage::Checks
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        false
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        Ok(ModuleResult {
            name: "untouched".to_owned(),
            check: "untouched".to_owned(),
            status: Status::Pass,
            elapsed_ms: 1,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: None,
        })
    }
}

struct Broken;

impl Module for Broken {
    fn name(&self) -> &'static str {
        "broken"
    }

    fn stage(&self) -> Stage {
        Stage::Checks
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        true
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        Err(ModuleError::new("gate could not run"))
    }
}

fn context(dir: &Path) -> RunContext {
    RunContext {
        root: dir.to_path_buf(),
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "head".to_owned(),
        tasks: Vec::new(),
    }
}

#[test]
fn run_all_orders_stages_names_checks_and_skips_unaffected_modules() {
    let dir = unique_dir("run").expect("create temp dir");
    let ctx = context(&dir);
    let quick = Quick;
    let review = Review;
    let untouched = Untouched;
    let modules: Vec<&dyn Module> = vec![&review, &untouched, &quick];

    let results = run_all(&modules, &ctx, &[]);

    let names: Vec<&str> = results.iter().map(|result| result.name.as_str()).collect();
    assert_eq!(names, ["quick", "untouched", "review"]);

    let ran = results.first().expect("quick result");
    assert_eq!(ran.check, "quick");
    assert_eq!(ran.status, Status::Pass);
    assert_eq!(ran.elapsed_ms, 7);

    let skipped = results.get(1).expect("skipped result");
    assert_eq!(skipped.name, "untouched");
    assert_eq!(skipped.check, "untouched");
    assert_eq!(skipped.status, Status::Skipped);
    assert_eq!(skipped.elapsed_ms, 0);
    assert_eq!(skipped.findings.len(), 0);
    assert_eq!(skipped.measurements.len(), 0);

    let last = results.get(2).expect("review result");
    assert_eq!(last.check, "review");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn run_all_names_a_failed_module_in_one_finding() {
    let dir = unique_dir("run-error").expect("create temp dir");
    let ctx = context(&dir);
    let broken = Broken;
    let modules: Vec<&dyn Module> = vec![&broken];

    let results = run_all(&modules, &ctx, &[]);
    let result = results.first().expect("failed result");

    assert_eq!(result.name, "broken");
    assert_eq!(result.check, "broken");
    assert_eq!(result.status, Status::Fail);
    assert_eq!(result.findings, ["gate could not run".to_owned()]);
    fs::remove_dir_all(&dir).expect("remove test directory");
}

fn inspect_path(dir: &Path, label: &str, content: &str) -> Result<PathBuf, std::io::Error> {
    let path = dir.join(format!("{label}.json"));
    fs::write(&path, content)?;
    Ok(path)
}

fn assert_inspect_error(path: &Path, expected: &str) -> Result<(), String> {
    match verify_inspect(path) {
        Ok(()) => Err("mutated inspect unexpectedly passed".to_owned()),
        Err(error) => {
            let wanted = format!("invalid container inspect: {expected}");
            let actual = error.to_string();
            if actual == wanted {
                Ok(())
            } else {
                Err(format!("expected {wanted}, got {actual}"))
            }
        }
    }
}

#[test]
fn containment_accepts_the_real_inspect() {
    let dir = unique_dir("containment-real").expect("create temp dir");
    let path = inspect_path(&dir, "inspection", REAL_INSPECT).expect("write inspect");

    assert_eq!(verify_inspect(&path), Ok(()));
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_names_a_changed_user() {
    let dir = unique_dir("containment-user").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen("10001:10001", "0:0", 1);
    let path = inspect_path(&dir, "user", &mutated).expect("write inspect");

    assert_inspect_error(&path, "User is 0:0, expected 10001:10001").expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_names_zero_memory() {
    let dir = unique_dir("containment-memory").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen("14611906560", "0", 1);
    let path = inspect_path(&dir, "memory", &mutated).expect("write inspect");

    assert_inspect_error(&path, "Memory is 0, expected a positive limit").expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_names_zero_nano_cpus() {
    let dir = unique_dir("containment-cpus").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen("3000000000", "0", 1);
    let path = inspect_path(&dir, "cpus", &mutated).expect("write inspect");

    assert_inspect_error(&path, "NanoCpus is 0, expected a positive limit").expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_names_a_docker_socket_mount() {
    let dir = unique_dir("containment-socket").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen(
        "/home/runner/work/_temp/atelier-reports",
        "/var/run/docker.sock",
        2,
    );
    let path = inspect_path(&dir, "socket", &mutated).expect("write inspect");

    assert_inspect_error(&path, "Mounts[0].Source exposes a socket or credentials")
        .expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_names_a_credential_env_entry() {
    let dir = unique_dir("containment-env").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen(
        r#""Config": {"#,
        r#""Config": { "Env": ["GITHUB_TOKEN=abc"],"#,
        1,
    );
    let path = inspect_path(&dir, "env", &mutated).expect("write inspect");

    assert_inspect_error(&path, "Env[0] exposes credentials").expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_refuses_api_key_env_name() {
    let dir = unique_dir("containment-api-key").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen(
        r#""Config": {"#,
        r#""Config": { "Env": ["API_KEY=abc"],"#,
        1,
    );
    let path = inspect_path(&dir, "api-key", &mutated).expect("write inspect");

    assert_inspect_error(&path, "Env[0] exposes credentials").expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_refuses_unseparated_key_names() {
    let dir = unique_dir("containment-unseparated-key").expect("create temp dir");
    let mutated =
        REAL_INSPECT.replacen(r#""Config": {"#, r#""Config": { "Env": ["APIKEY=abc"],"#, 1);
    let path = inspect_path(&dir, "unseparated-key", &mutated).expect("write inspect");

    assert_inspect_error(&path, "Env[0] exposes credentials").expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_refuses_unpermitted_mount_source() {
    let dir = unique_dir("containment-mount-source").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen(
        "/home/runner/work/_temp/atelier-reports",
        "/home/runner/other/reports",
        2,
    );
    let path = inspect_path(&dir, "mount-source", &mutated).expect("write inspect");

    assert_inspect_error(&path, "Mounts[0].Source source is not permitted").expect("inspect error");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn containment_accepts_a_path_env_name() {
    let dir = unique_dir("containment-path-env").expect("create temp dir");
    let mutated = REAL_INSPECT.replacen(
        r#""Config": {"#,
        r#""Config": { "Env": ["PATH=/usr/bin"],"#,
        1,
    );
    let path = inspect_path(&dir, "path-env", &mutated).expect("write inspect");

    assert_eq!(verify_inspect(&path), Ok(()));
    fs::remove_dir_all(&dir).expect("remove test directory");
}

/// A module selected by the policy in the new tests.
struct Moon;

impl Module for Moon {
    fn name(&self) -> &'static str {
        "moon"
    }

    fn stage(&self) -> Stage {
        Stage::Checks
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        true
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        Ok(ModuleResult {
            name: "moon".to_owned(),
            check: "moon".to_owned(),
            status: Status::Pass,
            elapsed_ms: 1,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: None,
        })
    }
}

/// Records whether the runner ever called its `run` method.
struct CountedReview {
    ran: AtomicBool,
}

impl Module for CountedReview {
    fn name(&self) -> &'static str {
        "review"
    }

    fn stage(&self) -> Stage {
        Stage::Checks
    }

    fn affected(&self, _changes: &[PathBuf]) -> bool {
        true
    }

    fn run(&self, _ctx: &RunContext) -> Result<ModuleResult, ModuleError> {
        self.ran.store(true, Ordering::SeqCst);
        Ok(ModuleResult {
            name: "review".to_owned(),
            check: "review".to_owned(),
            status: Status::Pass,
            elapsed_ms: 1,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: None,
        })
    }
}

fn moon_policy() -> CheckPolicy {
    CheckPolicy {
        run: vec!["moon".to_owned()],
        required: vec!["moon".to_owned()],
    }
}

#[test]
fn config_parses_check_restriction_policy() {
    const CHECKS: &str = r#"
[checks]
run = ["moon"]
required = ["moon"]
"#;
    const UNKNOWN: &str = r#"
[checks]
bogus = ["moon"]
"#;

    let config =
        parse(&format!("{PLAN_EXAMPLE}{CHECKS}")).expect("check restriction config parses");

    assert_eq!(config.checks.run, ["moon".to_owned()]);
    assert_eq!(config.checks.required, ["moon".to_owned()]);

    let unknown = format!("{PLAN_EXAMPLE}{UNKNOWN}");
    let error = parse(&unknown).expect_err("unknown key is refused");
    assert_eq!(
        error.to_string(),
        "invalid config: unknown key bogus in [checks]"
    );
}

#[test]
fn run_policy_skips_unselected_modules_with_a_reason() {
    let dir = unique_dir("run-policy").expect("create temp dir");
    let ctx = context(&dir);
    let moon = Moon;
    let review = CountedReview {
        ran: AtomicBool::new(false),
    };
    let modules: Vec<&dyn Module> = vec![&moon, &review];
    let policy = moon_policy();

    let results = run_policy(&modules, &ctx, &[], &policy);

    let selected = results.iter().find(|r| r.name == "moon").expect("moon");
    assert_eq!(selected.check, "moon");
    assert_eq!(selected.status, Status::Pass);

    let skipped = results.iter().find(|r| r.name == "review").expect("review");
    assert_eq!(skipped.check, "review");
    assert_eq!(skipped.status, Status::Skipped);
    assert_eq!(
        skipped.reason.as_deref(),
        Some("not selected by the project check policy")
    );
    assert_eq!(skipped.findings.len(), 0);
    assert!(!review.ran.load(Ordering::SeqCst), "review must not run");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn verdict_ignores_checks_outside_the_required_set() {
    let results = Results {
        version: 1,
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "head".to_owned(),
        atelier_version: "0.2.0-rc.2".to_owned(),
        binary_digest: DIGEST.to_owned(),
        modules: vec![
            ModuleResult {
                name: "review".to_owned(),
                check: "review".to_owned(),
                status: Status::Fail,
                elapsed_ms: 2,
                findings: vec!["review failed".to_owned()],
                measurements: Vec::new(),
                reason: None,
            },
            ModuleResult {
                name: "moon".to_owned(),
                check: "moon".to_owned(),
                status: Status::Pass,
                elapsed_ms: 1,
                findings: Vec::new(),
                measurements: Vec::new(),
                reason: None,
            },
        ],
    };

    assert_eq!(verdict(&results, &["moon".to_owned()]), Verdict::Pass);
    assert_eq!(verdict(&results, &["review".to_owned()]), Verdict::Fail);

    let dir = unique_dir("verdict-policy").expect("create temp dir");
    let ctx = context(&dir);
    let moon = Moon;
    let review = CountedReview {
        ran: AtomicBool::new(false),
    };
    let modules: Vec<&dyn Module> = vec![&moon, &review];
    let recorded = Results {
        modules: run_policy(&modules, &ctx, &[], &moon_policy()),
        ..results
    };

    let skipped = recorded
        .modules
        .iter()
        .find(|r| r.name == "review")
        .expect("review result");
    assert_eq!(skipped.status, Status::Skipped);
    assert_eq!(
        skipped.reason.as_deref(),
        Some("not selected by the project check policy")
    );
    assert!(!review.ran.load(Ordering::SeqCst), "review must not run");
    fs::remove_dir_all(&dir).expect("remove test directory");
}

#[test]
fn verdict_with_empty_required_fails_on_any_failed_check() {
    let failed = Results {
        version: 1,
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "head".to_owned(),
        atelier_version: "0.2.0-rc.2".to_owned(),
        binary_digest: DIGEST.to_owned(),
        modules: vec![
            ModuleResult {
                name: "review".to_owned(),
                check: "review".to_owned(),
                status: Status::Fail,
                elapsed_ms: 2,
                findings: vec!["review failed".to_owned()],
                measurements: Vec::new(),
                reason: None,
            },
            ModuleResult {
                name: "moon".to_owned(),
                check: "moon".to_owned(),
                status: Status::Pass,
                elapsed_ms: 1,
                findings: Vec::new(),
                measurements: Vec::new(),
                reason: None,
            },
        ],
    };

    let passing = Results {
        modules: vec![ModuleResult {
            name: "moon".to_owned(),
            check: "moon".to_owned(),
            status: Status::Pass,
            elapsed_ms: 1,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: None,
        }],
        ..failed.clone()
    };

    assert_eq!(verdict(&failed, &[]), Verdict::Fail);
    assert_eq!(verdict(&passing, &[]), Verdict::Pass);
}

#[test]
fn verdict_fails_when_a_required_check_has_no_result() {
    let results = Results {
        version: 1,
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "head".to_owned(),
        atelier_version: "0.2.0-rc.2".to_owned(),
        binary_digest: DIGEST.to_owned(),
        modules: vec![ModuleResult {
            name: "moon".to_owned(),
            check: "moon".to_owned(),
            status: Status::Pass,
            elapsed_ms: 1,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: None,
        }],
    };

    assert_eq!(verdict(&results, &["moon".to_owned()]), Verdict::Pass);
    assert_eq!(verdict(&results, &["review".to_owned()]), Verdict::Fail);
}

#[test]
fn verdict_refuses_a_skipped_required_check() {
    let skipped = Results {
        version: 1,
        commit: "abc123".to_owned(),
        base: "main".to_owned(),
        target: "head".to_owned(),
        atelier_version: "0.2.0-rc.2".to_owned(),
        binary_digest: DIGEST.to_owned(),
        modules: vec![ModuleResult {
            name: "moon".to_owned(),
            check: "moon".to_owned(),
            status: Status::Skipped,
            elapsed_ms: 0,
            findings: Vec::new(),
            measurements: Vec::new(),
            reason: Some("not selected by the project check policy".to_owned()),
        }],
    };
    let missing = Results {
        modules: Vec::new(),
        ..skipped.clone()
    };

    assert_eq!(verdict(&skipped, &["moon".to_owned()]), Verdict::Fail);
    assert_eq!(verdict(&missing, &["moon".to_owned()]), Verdict::Fail);

    let passing = Results {
        modules: vec![ModuleResult {
            status: Status::Pass,
            ..skipped
                .modules
                .first()
                .expect("one module")
                .clone()
        }],
        ..skipped.clone()
    };
    assert_eq!(verdict(&passing, &["moon".to_owned()]), Verdict::Pass);
}

#[test]
fn config_accepts_explicit_empty_check_lists() {
    let config = parse(&format!(
        "{PLAN_EXAMPLE}\n[checks]\nrun = []\nrequired = []\n"
    ))
    .expect("empty check lists parse");

    assert_eq!(config.checks.run.len(), 0);
    assert_eq!(config.checks.required.len(), 0);
}

#[test]
fn config_refuses_unknown_module_in_check_policy() {
    let config = format!("{PLAN_EXAMPLE}\n[checks]\nrun = [\"moom\"]");
    let error = parse(&config).expect_err("unknown module is refused");

    assert_eq!(
        error.to_string(),
        "invalid config: unknown module moom in [checks]"
    );
}

#[test]
fn config_refuses_duplicate_sections() {
    const CHECKS: &str = "\n[checks]\nrun = [\"moon\"]\nrequired = [\"moon\"]\n";
    let atelier = format!("{PLAN_EXAMPLE}\n[atelier]\nversion = 1\n");
    let error = parse(&atelier).expect_err("duplicate section is refused");
    assert_eq!(
        error.to_string(),
        "invalid config: duplicate section [atelier]"
    );

    let checks = format!("{PLAN_EXAMPLE}{CHECKS}{CHECKS}");
    let error = parse(&checks).expect_err("duplicate section is refused");
    assert_eq!(
        error.to_string(),
        "invalid config: duplicate section [checks]"
    );
}
