# atelier

**Problem.** A coding agent can write a feature in minutes; knowing whether
the code works is the hard part. The CI that would tell you takes real
expertise to set up: formatting, linting, tests, mutation testing, proofs,
fuzzing, fault injection. Most projects don't have it. The agent passes the
few tests that exist, and you're left either reading every line or trusting it
blindly.

**How atelier solves it.** Best-practice CI for your repository from one
config file. You choose the kinds of confidence you want (unit tests,
end-to-end, formal proofs, simulation, fuzzing, fault injection). atelier sets
up the checks, runs each in a sealed container on every change, and shows each
as its own pass or fail on the PR. It also writes one results file that the
agent reads to fix its own failures. You review what passed, not how it was
written.

**Beyond CI.** Every run is planned, contained and recorded, so atelier can
run more than checks. Connect an event feed and an incoming issue can start an
agent that does the work inside the same container, judged by the same checks.

Designed in [#132](https://github.com/wrkhse/atelier/issues/132); not built
yet.

## How it works

A project keeps one `atelier.toml`. `atelier attach` renders thin shims that
call a pinned atelier binary; a stale rendered file fails its check.

`atelier run` plans the affected modules, fans them out to the target and
writes one versioned results file with one check per gate. The results file
lives at `results/v1.json` and records each module's status, timing and
findings. Modules run in a locked-down container: non-root, bounded,
read-only source and no network unless a module declares it.

Designed in [#132](https://github.com/wrkhse/atelier/issues/132); not built
yet.

## Confidence strategies

A confidence strategy names how a check earns trust. There are six. A strategy
is a tag on a check:

- unit
- e2e
- formal
- simulation
- fuzz
- fault

A project selects strategies in `atelier.toml` by environment, each with a
budget. When a project selects a strategy and nothing implements it,
`results/v1.json` records the strategy as skipped with a reason, so a missing
strategy is never silent. Mode alone decides whether a failure blocks:
advisory, ratchet or gate. Enabling a strategy neither adds nor weakens a
required check.

Designed in [#132](https://github.com/wrkhse/atelier/issues/132); not built
yet.

## Runner

Modules declare a runner. The GitHub target renders `runs-on` from it. The
default is GitHub-hosted; heavy modules select a Ubicloud tag or a Blacksmith
label.

Designed in [#132](https://github.com/wrkhse/atelier/issues/132); not built
yet.

## Status

The core is on main, but not yet released on this design. `attach` and `run`
are preview commands today (they print placeholders); full runs,
`results/v1.json` and the strategy layer arrive with the first release. Slice
1, core attach and run, is in progress:
[#133](https://github.com/wrkhse/atelier/issues/133). The master design issue
is [#132](https://github.com/wrkhse/atelier/issues/132).

## Roadmap

Planned work lives in open issues:

- [#132](https://github.com/wrkhse/atelier/issues/132) master design
- [#133](https://github.com/wrkhse/atelier/issues/133) core attach and run
  (in progress)
- [#125](https://github.com/wrkhse/atelier/issues/125) builder app

## Install

```sh
brew install wrkhse/tap/atelier
```

It arrives with the first release.

## More

- The design: [docs/plans/README.md](docs/plans/README.md)
- Working on atelier: [AGENTS.md](AGENTS.md)
- Every page as a site: https://atelier-docs.stevenjpx2.workers.dev
