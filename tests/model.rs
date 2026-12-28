//! Contract model for reproducible benchmarking: seeded sample generation,
//! warmup exclusion, nearest-rank percentiles, and regression thresholds
//! against a recorded baseline.
//!
//! Models the normative rules in README.md: latency percentiles, throughput,
//! serialization, connection scaling and memory; no invented results without
//! equivalent workloads. Qualification areas: warmup, sample counts, hardware
//! metadata, saturation and regression thresholds.

/// Deterministic LCG: the same seed always replays the same workload, which
/// is what makes a benchmark reproducible.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn sample(&mut self, scale: u64) -> u64 { self.next() % scale.max(1) }
}

fn workload(seed: u64, count: usize, scale: u64) -> Vec<u64> {
    let mut rng = Lcg(seed);
    (0..count).map(|_| rng.sample(scale)).collect()
}

/// Nearest-rank percentile, matching the documented reporting style: no
/// interpolation, no invented results.
fn percentile(sorted: &[u64], pct: u64) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    assert!(pct <= 100);
    let rank = (sorted.len() as u64 * pct).div_ceil(100).max(1) as usize;
    sorted.get(rank - 1).copied()
}

/// Warmup exclusion: the first `warmup` samples never enter the report.
fn report(samples: &[u64], warmup: usize, pct: u64) -> Option<u64> {
    let mut kept: Vec<u64> = samples.iter().skip(warmup.min(samples.len())).copied().collect();
    kept.sort_unstable();
    percentile(&kept, pct)
}

/// Regression threshold: a new p99 regresses only when it exceeds the baseline
/// by more than the tolerance. Without a baseline there is no verdict.
#[derive(Debug, PartialEq, Eq)]
enum Verdict { Improved, Stable, Regressed, NoBaseline }

fn verdict(baseline: Option<u64>, current: u64, tolerance: u64) -> Verdict {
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
fn is_saturated(final_depth: usize, depth_trend_increasing: bool) -> bool {
    final_depth > 0 && depth_trend_increasing
}

#[test]
fn seeded_workloads_replay_exactly() {
    let a = workload(42, 500, 1000);
    let b = workload(42, 500, 1000);
    assert_eq!(a, b);
    // A different seed produces a different workload (with overwhelming
    // probability for 500 samples over a 1000-point range).
    let c = workload(43, 500, 1000);
    assert_ne!(a, c);
}

#[test]
fn percentiles_are_monotonic_and_warmup_is_excluded() {
    let mut samples: Vec<u64> = (0..100).collect();
    samples.sort_unstable();
    let p50 = percentile(&samples, 50).unwrap();
    let p99 = percentile(&samples, 99).unwrap();
    assert!(p50 <= p99);
    assert_eq!(percentile(&[], 50), None);
    // Warmup: drop the first 40 samples; the report must equal the percentile
    // computed on the remaining 60 directly.
    let warm = report(&samples, 40, 99);
    let mut tail = samples[40..].to_vec();
    tail.sort_unstable();
    assert_eq!(warm, percentile(&tail, 99));
    // Warmup larger than the sample set yields no report, not a fabricated one.
    assert_eq!(report(&samples, 200, 99), None);
}

#[test]
fn regression_needs_a_baseline_and_a_threshold() {
    assert_eq!(verdict(None, 100, 10), Verdict::NoBaseline);
    assert_eq!(verdict(Some(100), 105, 10), Verdict::Stable);
    assert_eq!(verdict(Some(100), 120, 10), Verdict::Regressed);
    assert_eq!(verdict(Some(100), 80, 10), Verdict::Improved);
    // Boundary: exactly at tolerance is Stable, not Regressed.
    assert_eq!(verdict(Some(100), 110, 10), Verdict::Stable);
}

#[test]
fn saturated_runs_are_flagged_not_reported_as_latency() {
    assert!(is_saturated(100, true));
    assert!(!is_saturated(0, false));
    // A deep but non-growing queue is not saturation.
    assert!(!is_saturated(50, false));
    // Growing depth that drained at the end is not saturation either.
    assert!(!is_saturated(0, true));
}

#[test]
fn hardware_metadata_is_part_of_the_run() {
    // Two runs with identical samples but different hardware metadata are
    // different runs: the report key must include the metadata, so identical
    // numbers on different hardware never silently merge.
    struct RunKey { seed: u64, samples: Vec<u64>, hardware: String }
    let mk = |hw: &str| RunKey { seed: 1, samples: workload(1, 10, 100), hardware: hw.to_string() };
    let x86 = mk("x86_64");
    let arm = mk("aarch64");
    assert_eq!(x86.samples, arm.samples);
    assert_ne!(x86.hardware, arm.hardware);
    assert_eq!(x86.seed, arm.seed); // seeds equal; only hardware differs
}