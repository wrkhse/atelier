//! The module interface a gate runner drives.

use std::fmt;
use std::path::PathBuf;

use atelier_results::ModuleResult;

/// The order in which modules run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd)]
pub enum Stage {
    Quick,
    Checks,
    Review,
}

/// What a run knows about the change it checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunContext {
    pub root: PathBuf,
    pub commit: String,
    pub base: String,
    pub target: String,
    pub tasks: Vec<String>,
}

/// Why a module could not produce its result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleError(String);

impl ModuleError {
    /// Names the reason a module could not produce a result.
    #[must_use]
    pub fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

impl fmt::Display for ModuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ModuleError {}

/// One checkable module of a preset.
pub trait Module {
    /// The module's name, such as `moon`.
    #[must_use]
    fn name(&self) -> &'static str;

    /// The stage this module belongs to.
    #[must_use]
    fn stage(&self) -> Stage;

    /// Whether a changed path makes this module run.
    #[must_use]
    fn affected(&self, changes: &[PathBuf]) -> bool;

    /// Runs the module's gates against `ctx`.
    ///
    /// # Errors
    ///
    /// `ModuleError` names the reason the module could not produce a result.
    fn run(&self, ctx: &RunContext) -> Result<ModuleResult, ModuleError>;
}
