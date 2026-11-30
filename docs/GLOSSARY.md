# atelier core

The nouns and commands the core works with.

## Language

**Target**:
A CI system a **preset** applies to, such as GitHub.

**Module**:
A unit of work built into atelier.

**Preset**:
A bundle of **modules**.

**Attach**:
A preview command that prints a placeholder message until targets render
shims.

**Run**:
A preview command that prints the module name and a placeholder message until
modules execute.

**Plan**:
The command that reads and validates `atelier.toml`, then prints the affected
**modules** as a compact JSON array. Validation includes the `[checks]` run and
required policy.

**Results file**:
The versioned record of one **run**, at `results/v1.json`.

**Check**:
One stable status per **module**, named after the module.

## Roadmap

Planned definitions that are not shipped yet.

**Plugin**:
A hook on a **module** result that only adds output or makes the result
stricter; it never turns a failure into a pass. A **plugin** is not a
**module**; it hooks only **module** results.

**Custom module**:
A **module** written in Luau in a barn stall.

**Agent check**:
A **check** that calls the configured agent.

**Mode**:
One of advisory, ratchet or gate.

**Full run**:
The command that plans affected **modules**, executes them and writes the
**results file** at `results/v1.json`.
