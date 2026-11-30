//! Parses the bounded TOML subset of `atelier.toml`.
//!
//! A config names the preset, the targets it applies to, the pinned release
//! and its digest, plus one runner per module. Unknown sections, unknown keys,
//! duplicate entries and malformed values fail closed: a config that cannot be
//! read exactly is not a config at all.

use std::collections::BTreeMap;
use std::fmt;

/// The most lines a config may have.
const MAX_LINES: usize = 1024;
/// The most bytes one config line may have.
const MAX_LINE_BYTES: usize = 4096;

/// A preset applied to targets, with a pinned binary and per-module runners.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub version: u32,
    pub preset: String,
    pub targets: Vec<String>,
    pub pin: String,
    pub digest: String,
    pub modules: BTreeMap<String, ModuleConfig>,
    pub checks: CheckPolicy,
}

/// How one named module runs its checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleConfig {
    pub runner: String,
}

/// Restricts which checks run and which results decide the verdict.
///
/// An empty list means no restriction: `run` selects which modules execute,
/// and `required` selects which results affect the verdict.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckPolicy {
    pub run: Vec<String>,
    pub required: Vec<String>,
}

/// Why a config was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = &self.0;
        write!(f, "invalid config: {reason}")
    }
}

impl std::error::Error for ConfigError {}

fn invalid(reason: impl Into<String>) -> ConfigError {
    ConfigError(reason.into())
}

/// Reads a config from `text`, refusing anything outside the bounded subset.
/// Recognizes `[atelier]`, `[modules.NAME]` and `[checks]` sections.
///
/// # Errors
///
/// `ConfigError` names the first problem: too many lines or bytes on a line,
/// an unknown section or key, a malformed or duplicate value, a missing
/// required field, a version other than `1`, a digest without the `sha256:`
/// prefix, no targets, or a module without a runner.
pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let mut draft = Draft::default();
    let mut section: Option<Section> = None;

    for (number, raw) in text.lines().enumerate() {
        if number >= MAX_LINES {
            return Err(invalid("too many lines"));
        }
        if raw.len() > MAX_LINE_BYTES {
            return Err(invalid("line exceeds 4096 bytes"));
        }

        let line = strip_comment(raw);
        let line = line.trim();

        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            section = Some(read_section(header, &mut draft)?);
            continue;
        }

        let current = section
            .as_ref()
            .ok_or_else(|| invalid("key outside a section"))?;
        let (key, raw_value) = split_key(line)?;
        let value = Value::parse(raw_value)?;

        apply(&mut draft, current, key, value)?;
    }

    finish(draft)
}

/// Cuts a line at the first `#` outside a quoted string.
///
/// Building the prefix rather than slicing the input keeps the parser away
/// from byte offsets inside UTF-8 text.
fn strip_comment(line: &str) -> String {
    let mut quoted = false;
    let mut kept = String::new();

    for character in line.chars() {
        if character == '"' {
            quoted = !quoted;
        } else if character == '#' && !quoted {
            break;
        }

        kept.push(character);
    }

    kept
}

/// Splits on a delimiter outside a quoted string, keeping the quotes.
fn split_unquoted(text: &str, delimiter: char) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut quoted = false;

    for character in text.chars() {
        if character == '"' {
            quoted = !quoted;
        } else if character == delimiter && !quoted {
            parts.push(String::new());
            continue;
        }

        if let Some(part) = parts.last_mut() {
            part.push(character);
        }
    }

    parts
}

/// Reads a section header, creating a module draft when it names a module.
fn read_section(header: &str, draft: &mut Draft) -> Result<Section, ConfigError> {
    let name = header
        .strip_suffix(']')
        .ok_or_else(|| invalid("malformed section"))?;

    if name.contains('[') {
        return Err(invalid("malformed section"));
    }
    if name == "atelier" {
        if draft.atelier_seen {
            return Err(invalid("duplicate section [atelier]"));
        }

        draft.atelier_seen = true;
        return Ok(Section::Atelier);
    }

    if name == "checks" {
        if draft.checks_seen {
            return Err(invalid("duplicate section [checks]"));
        }

        draft.checks_seen = true;
        return Ok(Section::Checks);
    }

    let module = name
        .strip_prefix("modules.")
        .ok_or_else(|| invalid(format!("unknown section [{name}]")))?;

    if module.is_empty() || module.contains('.') {
        return Err(invalid("malformed module section"));
    }
    if draft.modules.contains_key(module) {
        return Err(invalid(format!("duplicate module {module}")));
    }

    draft
        .modules
        .insert(module.to_owned(), ModuleDraft::default());
    Ok(Section::Module(module.to_owned()))
}

/// Splits one `key = value` line at its first equals sign.
fn split_key(line: &str) -> Result<(&str, &str), ConfigError> {
    let (key, value) = line
        .split_once('=')
        .ok_or_else(|| invalid("expected key = value"))?;
    let key = key.trim();

    if key.is_empty() {
        return Err(invalid("empty key"));
    }

    Ok((key, value.trim()))
}

/// The three value shapes the subset accepts.
enum Value {
    Text(String),
    Number(u32),
    List(Vec<String>),
}

impl Value {
    fn parse(raw: &str) -> Result<Self, ConfigError> {
        if raw.is_empty() {
            return Err(invalid("empty value"));
        }
        if let Some(inner) = raw.strip_prefix('"') {
            return unquote(inner).map(Self::Text);
        }
        if let Some(inner) = raw.strip_prefix('[') {
            return list(inner).map(Self::List);
        }

        raw.parse::<u32>()
            .map(Self::Number)
            .map_err(|_| invalid("malformed value"))
    }
}

/// Reads the inside of a quoted string, including its closing quote.
fn unquote(inner: &str) -> Result<String, ConfigError> {
    let text = inner
        .strip_suffix('"')
        .ok_or_else(|| invalid("unterminated string"))?;

    if text.contains('"') {
        return Err(invalid("malformed string"));
    }
    if text.is_empty() {
        return Err(invalid("empty value"));
    }

    Ok(text.to_owned())
}

/// Reads the inside of an array of quoted strings, including its bracket.
fn list(inner: &str) -> Result<Vec<String>, ConfigError> {
    let body = inner
        .strip_suffix(']')
        .ok_or_else(|| invalid("unterminated array"))?;
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }

    let mut items = Vec::new();

    for part in split_unquoted(body, ',') {
        let item = part.trim();
        let quoted = item
            .strip_prefix('"')
            .ok_or_else(|| invalid("malformed array"))?;
        items.push(unquote(quoted)?);
    }

    Ok(items)
}

#[derive(Default)]
struct Draft {
    atelier_seen: bool,
    checks_seen: bool,
    checks_run: Option<Vec<String>>,
    checks_required: Option<Vec<String>>,
    version: Option<u32>,
    preset: Option<String>,
    targets: Option<Vec<String>>,
    pin: Option<String>,
    digest: Option<String>,
    modules: BTreeMap<String, ModuleDraft>,
}

#[derive(Default)]
struct ModuleDraft {
    runner: Option<String>,
}

enum Section {
    Atelier,
    Checks,
    Module(String),
}

fn apply(draft: &mut Draft, section: &Section, key: &str, value: Value) -> Result<(), ConfigError> {
    match section {
        Section::Atelier => atelier(draft, key, value),
        Section::Checks => checks(draft, key, value),
        Section::Module(name) => module(draft, name, key, value),
    }
}

fn atelier(draft: &mut Draft, key: &str, value: Value) -> Result<(), ConfigError> {
    match key {
        "version" => number(&mut draft.version, key, &value),
        "preset" => text(&mut draft.preset, key, value),
        "targets" => list_slot(&mut draft.targets, key, value),
        "pin" => text(&mut draft.pin, key, value),
        "digest" => text(&mut draft.digest, key, value),
        _ => Err(invalid(format!("unknown key {key} in [atelier]"))),
    }
}

fn checks(draft: &mut Draft, key: &str, value: Value) -> Result<(), ConfigError> {
    match key {
        "run" => list_slot(&mut draft.checks_run, key, value),
        "required" => list_slot(&mut draft.checks_required, key, value),
        _ => Err(invalid(format!("unknown key {key} in [checks]"))),
    }
}

fn module(draft: &mut Draft, name: &str, key: &str, value: Value) -> Result<(), ConfigError> {
    if key != "runner" {
        return Err(invalid(format!("unknown key {key} in [modules.{name}]")));
    }

    let Some(entry) = draft.modules.get_mut(name) else {
        return Err(invalid(format!("unknown module {name}")));
    };

    text(&mut entry.runner, key, value)
}

fn number(slot: &mut Option<u32>, key: &str, value: &Value) -> Result<(), ConfigError> {
    if slot.is_some() {
        return Err(invalid(format!("duplicate key {key}")));
    }
    let Value::Number(parsed) = *value else {
        return Err(invalid(format!("{key} must be an integer")));
    };

    *slot = Some(parsed);
    Ok(())
}

fn text(slot: &mut Option<String>, key: &str, value: Value) -> Result<(), ConfigError> {
    if slot.is_some() {
        return Err(invalid(format!("duplicate key {key}")));
    }
    let Value::Text(parsed) = value else {
        return Err(invalid(format!("{key} must be a string")));
    };

    *slot = Some(parsed);
    Ok(())
}

fn list_slot(slot: &mut Option<Vec<String>>, key: &str, value: Value) -> Result<(), ConfigError> {
    if slot.is_some() {
        return Err(invalid(format!("duplicate key {key}")));
    }
    let Value::List(parsed) = value else {
        return Err(invalid(format!("{key} must be an array")));
    };

    *slot = Some(parsed);
    Ok(())
}

/// Checks that a digest has a `sha256:` prefix followed by 64 hex digits.
fn valid_digest(digest: &str) -> bool {
    let Some(hex) = digest.strip_prefix("sha256:") else {
        return false;
    };

    hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn finish(draft: Draft) -> Result<Config, ConfigError> {
    let version = draft.version.ok_or_else(|| invalid("missing version"))?;
    if version != 1 {
        return Err(invalid("version must be 1"));
    }

    let preset = draft.preset.ok_or_else(|| invalid("missing preset"))?;
    let pin = draft.pin.ok_or_else(|| invalid("missing pin"))?;
    let digest = draft.digest.ok_or_else(|| invalid("missing digest"))?;

    if !valid_digest(&digest) {
        return Err(invalid("digest must be sha256: followed by 64 hex digits"));
    }
    if preset != "rust" {
        return Err(invalid("unsupported preset"));
    }

    let targets = draft.targets.ok_or_else(|| invalid("missing targets"))?;
    if targets.is_empty() {
        return Err(invalid("no targets"));
    }

    let mut modules = BTreeMap::new();
    for (name, entry) in draft.modules {
        let runner = entry
            .runner
            .ok_or_else(|| invalid(format!("missing runner for {name}")))?;
        modules.insert(name, ModuleConfig { runner });
    }

    let checks = CheckPolicy {
        run: draft.checks_run.unwrap_or_default(),
        required: draft.checks_required.unwrap_or_default(),
    };
    for name in checks.run.iter().chain(checks.required.iter()) {
        if !modules.contains_key(name) {
            return Err(invalid(format!("unknown module {name} in [checks]")));
        }
    }

    Ok(Config {
        version,
        preset,
        targets,
        pin,
        digest,
        modules,
        checks,
    })
}
