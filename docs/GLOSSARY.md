# Glossary

The words atelier uses for its core, targets, modules and plugins.

- **target.** A place that runs rendered shims and reports checks: github or
  local.
- **module.** A check built into atelier, such as moon, precommit, review or
  measure.
- **plugin.** Hooks a module result: adds output or makes it stricter.
- **preset.** A bundle of modules, such as the rust preset.
- **attach.** Render template files for a target, then check they are current.
- **run.** Plan affected modules, execute them on a target and write results.
- **results file.** `results/v1.json`, the versioned record of one run.
- **check.** One stable status reported per module on the pull request.
- **custom module.** A Luau module in a barn stall producing a result and a
  check.
- **agent check.** A custom module calling the configured agent to apply a code
  rule.
- **mode.** Earning rule for an agent check: advisory, ratchet or gate.

A module is built into atelier and a plugin hooks a module result. A plugin
only adds output or makes a result stricter; it never turns a failure into a
pass.
