//! Chooses the modules whose watched files changed.

use std::collections::BTreeSet;
use std::path::Path;
use std::path::PathBuf;

use crate::ModuleSpec;

/// Names the modules affected by `changes`, sorted and without duplicates.
///
/// A change affects a module when its path equals a watched pattern or ends
/// with it, after a leading `**/` and a trailing `/` are stripped. Modules
/// with no matching change are absent; the caller reports them as skipped.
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
    let path = change.to_string_lossy();
    let text: &str = path.as_ref();

    module.files.iter().any(|pattern| {
        let watched = pattern.strip_prefix("**/").unwrap_or(pattern);
        let watched = watched.strip_suffix('/').unwrap_or(watched);

        text == watched || text.ends_with(watched)
    })
}
