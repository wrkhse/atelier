//! The core of atelier's slice-1 runner: config parsing, presets, module
//! selection, containment checks and the pinned workflow shim.

pub mod attach;
pub mod config;
pub mod containment;
pub mod module;
pub mod plan;
pub mod policy;
pub mod preset;
pub mod run;

pub use attach::AttachError;
pub use config::{Config, ConfigError, ModuleConfig};
pub use containment::ContainmentError;
pub use module::{Module, ModuleError, RunContext, Stage};
pub use policy::{Verdict, selected, skipped};
pub use preset::{ModuleSpec, Preset};
