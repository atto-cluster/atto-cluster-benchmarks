//! Reproducible benchmarking, promoted from the contract model in
//! `tests/model.rs` with byte-identical logic and std-only dependencies.
//!
//! The normative rules live in README.md and docs/IMPLEMENTATION.md; this
//! crate is their executable surface: seeded sample generation, warmup
//! exclusion, nearest-rank percentiles, and regression verdicts against a
//! recorded baseline.

/// Deterministic LCG: the same seed always replays the same workload, which
/// is what makes a benchmark reproducible.
#[derive(Debug, Clone)]
pub struct Lcg(u64);

impl Lcg {
    /// Creates a generator from a seed.
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Advances the stream and returns the next value.
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    /// Returns the next sample in `0..scale` (scale clamped to at least 1).
    pub fn sample(&mut self, scale: u64) -> u64 {
        self.next() % scale.max(1)
    }
}

/// Generates a deterministic workload of `count` samples in `0..scale`.
pub fn workload(seed: u64, count: usize, scale: u64) -> Vec<u64> {
    let mut rng = Lcg(seed);
    (0..count).map(|_| rng.sample(scale)).collect()
}

/// Nearest-rank percentile, matching the documented reporting style: no
/// interpolation, no invented results.
pub fn percentile(sorted: &[u64], pct: u64) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    assert!(pct <= 100);
    let rank = (sorted.len() as u64 * pct).div_ceil(100).max(1) as usize;
    sorted.get(rank - 1).copied()
}

/// Warmup exclusion: the first `warmup` samples never enter the report.
pub fn report(samples: &[u64], warmup: usize, pct: u64) -> Option<u64> {
    let mut kept: Vec<u64> = samples.iter().skip(warmup.min(samples.len())).copied().collect();
    kept.sort_unstable();
    percentile(&kept, pct)
}

/// Regression verdict of a current p99 against a recorded baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Improved,
    Stable,
    Regressed,
    NoBaseline,
}

/// Regression threshold: a new p99 regresses only when it exceeds the baseline
/// by more than the tolerance. Without a baseline there is no verdict.
pub fn verdict(baseline: Option<u64>, current: u64, tolerance: u64) -> Verdict {
    match baseline {
        None => Verdict::NoBaseline,
        Some(b) => {
            if current > b + tolerance {
                Verdict::Regressed
            } else if current + tolerance < b {
                Verdict::Improved
            } else {
                Verdict::Stable
            }
        }
    }
}

/// Saturation guard: a run whose queue depth grew monotonically to the end is
/// saturated, and its latency samples describe the queue, not the workload.
pub fn is_saturated(final_depth: usize, depth_trend_increasing: bool) -> bool {
    final_depth > 0 && depth_trend_increasing
}

/// A recorded benchmark run: the seed, the samples it produced, and the
/// hardware metadata the report key must include. Two runs with identical
/// samples but different hardware are different runs and must never silently
/// merge.
#[derive(Debug, Clone)]
pub struct Run {
    pub seed: u64,
    pub samples: Vec<u64>,
    pub hardware: String,
}

impl Run {
    /// Generates the run's samples from its seed.
    pub fn generate(seed: u64, count: usize, scale: u64, hardware: impl Into<String>) -> Self {
        Self { seed, samples: workload(seed, count, scale), hardware: hardware.into() }
    }

    /// The p99 of this run after excluding `warmup` samples.
    pub fn p99(&self, warmup: usize) -> Option<u64> {
        report(&self.samples, warmup, 99)
    }

    /// The regression verdict of this run against `baseline`.
    pub fn verdict(&self, baseline: Option<u64>, tolerance: u64) -> Verdict {
        verdict(baseline, self.p99(0).unwrap_or(0), tolerance)
    }
}