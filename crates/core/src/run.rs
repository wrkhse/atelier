//! Runs affected modules in stage order and collects their results.

use std::path::PathBuf;

use atelier_results::{ModuleResult, Status};

use crate::{Module, RunContext};

/// Runs `modules` allowed by `policy` in stage order, skipping those
/// unaffected by `changes` or not selected by the project check policy.
///
/// Every result's `name` and `check` is the module's name. An affected
/// module that fails to produce a result becomes one `Fail` finding with
/// its error text.
#[must_use]
pub fn run_policy(
    modules: &[&dyn Module],
    ctx: &RunContext,
    changes: &[PathBuf],
    policy: &crate::config::CheckPolicy,
) -> Vec<ModuleResult> {
    let ordered = stage_order(modules);
    let mut results = Vec::with_capacity(ordered.len());

    for module in ordered {
        let name = module.name();

        if !crate::policy::selected(&policy.run, name) {
            results.push(crate::policy::skipped(
                name,
                "not selected by the project check policy",
            ));
            continue;
        }

        if !module.affected(changes) {
            results.push(skipped(name));
            continue;
        }

        match module.run(ctx) {
            Ok(mut result) => {
                name.clone_into(&mut result.name);
                name.clone_into(&mut result.check);
                results.push(result);
            }
            Err(error) => results.push(failed(name, &error.to_string())),
        }
    }

    results
}

/// Runs `modules` in stage order with no project check policy restriction.
///
/// Every result's `check` is the module's name. An affected module that
/// fails to produce a result becomes one `Fail` finding with its error text.
#[must_use]
pub fn run_all(
    modules: &[&dyn Module],
    ctx: &RunContext,
    changes: &[PathBuf],
) -> Vec<ModuleResult> {
    run_policy(
        modules,
        ctx,
        changes,
        &crate::config::CheckPolicy::default(),
    )
}

/// Inserts modules into a stage-ordered list; ties keep their input order.
fn stage_order<'a>(modules: &'a [&'a dyn Module]) -> Vec<&'a dyn Module> {
    let mut ordered: Vec<&dyn Module> = Vec::with_capacity(modules.len());

    for module in modules {
        let stage = module.stage();
        let mut position = 0;

        while ordered
            .get(position)
            .is_some_and(|earlier| earlier.stage() <= stage)
        {
            position = position.saturating_add(1);
        }

        ordered.insert(position, *module);
    }

    ordered
}

fn skipped(name: &str) -> ModuleResult {
    ModuleResult {
        name: name.to_owned(),
        check: name.to_owned(),
        status: Status::Skipped,
        elapsed_ms: 0,
        findings: Vec::new(),
        measurements: Vec::new(),
        reason: None,
    }
}

fn failed(name: &str, reason: &str) -> ModuleResult {
    ModuleResult {
        name: name.to_owned(),
        check: name.to_owned(),
        status: Status::Fail,
        elapsed_ms: 0,
        findings: vec![reason.to_owned()],
        measurements: Vec::new(),
        reason: None,
    }
}
