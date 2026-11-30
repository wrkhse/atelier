//! Project policy: which checks run and which results decide the verdict.

use atelier_results::{ModuleResult, Results, Status};

/// The outcome of a set of results under a project check policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
}

/// Returns `Fail` unless every required check has a passing result.
///
/// With an empty `required` list, any module reporting `Fail` fails the
/// verdict. With a non-empty list, every named module must have a result
/// whose status is exactly `Status::Pass`: a missing, `Status::Skipped`
/// or `Status::Fail` result for a required name fails the verdict.
/// `Skipped` means the project did not select that check, so it can
/// never satisfy a required entry.
#[must_use]
pub fn verdict(results: &Results, required: &[String]) -> Verdict {
    if required.is_empty() {
        let failed = results
            .modules
            .iter()
            .any(|result| result.status == Status::Fail);

        if failed {
            return Verdict::Fail;
        }
        return Verdict::Pass;
    }

    for name in required {
        let passes = results
            .modules
            .iter()
            .any(|result| name == &result.name && result.status == Status::Pass);
        if !passes {
            return Verdict::Fail;
        }
    }

    Verdict::Pass
}

/// Builds a `Skipped` result for `name`, recording why it was skipped.
#[must_use]
pub fn skipped(name: &str, reason: &str) -> ModuleResult {
    ModuleResult {
        name: name.to_owned(),
        check: name.to_owned(),
        status: Status::Skipped,
        elapsed_ms: 0,
        findings: Vec::new(),
        measurements: Vec::new(),
        reason: Some(reason.to_owned()),
    }
}

/// Whether `name` is selected by `names`; an empty list selects everything.
#[must_use]
pub fn selected(names: &[String], name: &str) -> bool {
    names.is_empty() || names.iter().any(|entry| entry.as_str() == name)
}
