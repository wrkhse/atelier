//! Project policy: which checks run and which results decide the verdict.

use atelier_results::{ModuleResult, Results, Status};

/// The outcome of a set of results under a project check policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail,
}

/// Returns `Fail` when a required module reports `Fail`.
///
/// An empty `required` list means every module is required, matching
/// [`selected`], so any failed module fails the verdict.
#[must_use]
pub fn verdict(results: &Results, required: &[String]) -> Verdict {
    for result in &results.modules {
        if result.status == Status::Fail
            && (required.is_empty() || required.iter().any(|name| name == &result.name))
        {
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
