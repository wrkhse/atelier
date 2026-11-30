# core = attach + run; plugins through tack/barn

## Status

Accepted.

## Context

The core owns containment, ordering, affected-module planning and the results
file. Presets bundle modules, and a project attaches a target that runs thin
shims calling a pinned atelier binary. Plugins and custom modules run as Luau
in barn stalls through the tack SDK. The owner approved this shape on
2026-11-28.

## Decision

The core exposes `attach` and `run` only. A target renders thin shims that call
a pinned binary. Plugins hook module results through the tack SDK. The core
refuses any hook that softens a result.

## Consequences

There is one versioned results file and stable check names, and no plugin can
turn a failure into a pass. Plugin hooks arrive in slice #137 and are not part
of slice 1.
