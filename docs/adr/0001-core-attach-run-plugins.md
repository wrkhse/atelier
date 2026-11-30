# core = attach + run; plugins through tack/barn

## Status

Accepted, owner decision 2026-11-28.

## Context

The core owns containment, ordering, affected-module planning and one
versioned results file. Presets bundle built-in modules. Custom modules and
plugins run as Luau in barn stalls through the tack SDK.

## Decision

The core exposes `attach`, `run` and `plan`; `plan` only reports
affected modules and validates config. Target rendering and module
execution arrive in part 2. Targets render thin shims calling a
pinned binary. GitHub is the first target. Plugin hooks make results stricter
or add output, and the core refuses any hook that softens a result. Plugin
hooks arrive in slice #137 and are not part of #133.

## Consequences

- One versioned results file.
- Stable check names.
- No plugin can turn a failure into a pass.
