# Testing

This repo is qualified by a Rust contract model plus an Atto fixture, per
the mandatory language policy in README.md: Rust and Atto are the only
implementation and testing languages, negative cases are required, skipped
cases never count as passing, and runs record exact revisions and outcomes.

## How to run

```bash
cargo test --all-targets
```

The CI contract workflow (`.github/workflows/contract.yml`) runs the same
command on every push and pull request.

## Rust contract model — `tests/model.rs`

A std-only model of performance qualification: seeded workload replay,
percentile discipline, regression verdicts, saturation flagging and
hardware metadata. Each rule carries a positive and a negative case:

- `seeded_workloads_replay_exactly` — the same seed replays the same
  workload and produces the same numbers.
- `percentiles_are_monotonic_and_warmup_is_excluded` — percentile ranks
  are monotonic; warmup samples never enter the distribution.
- `regression_needs_a_baseline_and_a_threshold` — no baseline or no
  threshold means no verdict.
- `saturated_runs_are_flagged_not_reported_as_latency` — a saturated run
  is flagged as saturated, not reported as a latency figure.
- `hardware_metadata_is_part_of_the_run` — a run without hardware
  metadata is not comparable.

Seeded tests use a deterministic LCG so a failure is replayable from the
same seed.

## Atto fixture — `atto/cluster_benchmarks.atto` (executed)

The same rules expressed in Atto. `atto/run.atto` drives every contract
function in the fixture — one positive and one negative case per function —
each scoring a bit (1, 2, 4, … 128); the exported `main` returns the sum of
passing-case bits. `tests/atto.rs` compiles the fixture with the Atto
compiler (`atto-compiler-browser`, dev-dependency pinned to
`atto-lang/atto-source.rs` rev `a034f20bbf1821848e59a424dc2b8dbd0a371860`)
via `compile_with_imports` rooted at `atto/`, instantiates the result in
Wasmtime 29, and asserts the score.

Outcome: **passed** — score 255 (all 8 cases: 1+2+4+8+16+32+64+128), on
branch `cluster/fixture-exec`. Skipped cases never count as passing; this
run executes every case.

## Qualification areas

README.md names performance qualification for the distributed platform.
Covered today by the replay, percentile and regression cases; the
remaining gaps (cross-hardware comparability, budget enforcement) are
tracked as issues in this repo.
