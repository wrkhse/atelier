# atelier core

The nouns and commands the core works with.

## Language

**Target**:
Renders shims and reports **checks**.

**Module**:
A unit of work built into atelier.

**Plugin**:
A hook on a **module** result that only adds output or makes the result
stricter; it never turns a failure into a pass.

**Preset**:
A bundle of **modules**.

**Attach**:
The core command that renders template files and then checks that they are
current.

**Run**:
The core command that plans affected **modules**, executes them and writes the
**results file**.

**Results file**:
The versioned record of one **run**, written as `results/v1.json`.

**Check**:
One stable status per **module**, reported by a **target**.

**Custom module**:
A **module** written in Luau in a barn stall.

**Agent check**:
A **check** that calls the configured agent.

**Mode**:
One of advisory, ratchet or gate.

A **plugin** is not a **module**; it hooks only **module** results.
