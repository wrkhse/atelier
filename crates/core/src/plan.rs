//! Chooses the modules whose watched files changed.

use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use crate::ModuleSpec;

/// Names the modules affected by `changes`, sorted and without duplicates.
///
/// A change affects a module when its path matches a watched pattern: a
/// `**/*.rs` pattern matches a path ending in `.rs`, a trailing-slash
/// pattern matches a path in that directory, and a plain name matches the
/// last path component. Modules with no matching change are absent; the
/// caller reports them as skipped.
#[must_use]
pub fn affected(modules: &[ModuleSpec], changes: &[PathBuf]) -> Vec<String> {
    let mut names = BTreeSet::new();

    for module in modules {
        if changes
            .iter()
            .any(|change| watches(module, change.as_path()))
        {
            names.insert(module.name.to_owned());
        }
    }

    names.into_iter().collect()
}

fn watches(module: &ModuleSpec, change: &Path) -> bool {
    let text = change.to_string_lossy();
    module
        .files
        .iter()
        .any(|pattern| match_pattern(pattern, text.as_ref()))
}

/// Matches one bounded pattern against a path without slicing either string.
fn match_pattern(pattern: &str, path: &str) -> bool {
    if let Some(rest) = pattern.strip_prefix("**/") {
        if let Some(suffix) = rest.strip_prefix('*') {
            return path.ends_with(suffix);
        }
        return path == rest || path.ends_with(&format!("/{rest}"));
    }

    if let Some(directory) = pattern.strip_suffix('/') {
        return path == directory
            || path.starts_with(&format!("{directory}/"))
            || path.contains(&format!("/{directory}/"));
    }

    path == pattern || path.ends_with(&format!("/{pattern}"))
}
