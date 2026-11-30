//! Presets name the modules, files and tasks a gate runner applies.

/// One module of a preset and the paths that make it run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSpec {
    pub name: &'static str,
    pub files: Vec<&'static str>,
    pub tasks: Vec<&'static str>,
}

/// A named collection of modules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preset {
    pub name: &'static str,
    pub modules: Vec<ModuleSpec>,
}

/// The Rust preset: one `moon` module and its seven gates.
#[must_use]
pub fn rust() -> Preset {
    Preset {
        name: "rust",
        modules: vec![ModuleSpec {
            name: "moon",
            files: vec!["**/*.rs", "Cargo.toml", "Cargo.lock", ".moon/"],
            tasks: vec![
                "fmt", "clippy", "nextest", "msrv", "deny", "mutants", "doc",
            ],
        }],
    }
}
