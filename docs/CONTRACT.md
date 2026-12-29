# Benchmark contract

Normative rules for reproducible benchmarking, as implemented by
`src/lib.rs` and exercised by `tests/model.rs` and `tests/impl.rs`.

## Guarantees

- **Seeded reproducibility.** `workload(seed, count, scale)` and `Lcg` are a
  fixed-state LCG: equal seeds produce byte-identical sample streams, so every
  benchmark replays exactly.
- **Bounded samples.** `Lcg::sample(scale)` always yields `0..scale` (with
  `scale` clamped to at least 1); no sample ever escapes its range.
- **Nearest-rank percentiles.** `percentile` uses nearest rank with no
  interpolation and no invented results; an empty sample set yields `None`,
  never a fabricated number.
- **Warmup exclusion.** `report` drops the first `warmup` samples before
  computing the percentile; warmup larger than the set yields `None`.
- **Order independence.** The report sorts internally: permutations of the
  same samples produce identical results.
- **Regression needs a baseline.** `verdict` returns `NoBaseline` without a
  recorded baseline; `Regressed` only when the current p99 exceeds baseline +
  tolerance, `Improved` only when it falls tolerance below, otherwise
  `Stable`. Exactly at the boundary is `Stable`.
- **Saturation is flagged, not reported.** `is_saturated` is true only when
  the queue depth is both non-zero at the end and growing — a saturated run's
  latency samples describe the queue, not the workload.
- **Hardware metadata is part of the run.** Two runs with identical samples
  but different hardware are different runs; their report keys never merge.

## Invariants

- `p50 <= p99` for any non-empty sample set.
- `report(samples, w, p) == percentile(sorted_after_warmup, p)` always.
- A `Regressed` verdict witnesses `current > baseline + tolerance`; an
  `Improved` verdict witnesses `current + tolerance < baseline`.
- `is_saturated(final, trend)` is monotone in both arguments.

## Test layers

- `tests/model.rs` — the contract model: seeded replay, percentile
  monotonicity and warmup exclusion, regression thresholds with boundary
  cases, and the saturation guard. Five tests, std-only.
- `tests/impl.rs` — the public API in `src/lib.rs`: the `Run`
  generate/p99/verdict pipeline, `Lcg::sample` bounds against the model
  formula, order independence of `report`, and a seeded op-trace of runs
  cross-checked against the guard rules. Four tests.
- `atto/` — declarative fixture (NOT_EXECUTED); see `docs/TESTING.md`.

`src/lib.rs` is the promoted form of the model with byte-identical logic
and std-only dependencies; `Cargo.toml` declares no dependencies.