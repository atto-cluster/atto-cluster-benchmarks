//! Implementation tests: complementary to `tests/model.rs`, exercising the
//! public API in `src/lib.rs` along the paths the model tests do not.
use atto_cluster_benchmarks::{is_saturated, percentile, report, Lcg, Run, Verdict};

#[test]
fn run_p99_and_verdict_use_the_promoted_pipeline() {
    let run = Run::generate(7, 200, 500, "aarch64");
    // The p99 of the full sample set equals the report with zero warmup.
    let mut sorted = run.samples.clone();
    sorted.sort_unstable();
    assert_eq!(run.p99(0), percentile(&sorted, 99));
    // Warmup shifts the reported p99 or leaves it None, never fabricates one.
    assert_eq!(run.p99(10_000), None);
    // No baseline means no verdict, even for a run with samples.
    assert_eq!(run.verdict(None, 10), Verdict::NoBaseline);
    // A baseline equal to the run's own p99 is Stable, by definition.
    let own = run.p99(0).unwrap();
    assert_eq!(run.verdict(Some(own), 0), Verdict::Stable);
    assert_eq!(run.verdict(Some(own / 4), 0), Verdict::Regressed);
    assert_eq!(run.verdict(Some(own * 4), 0), Verdict::Improved);
}

#[test]
fn lcg_sample_is_bounded_by_scale_for_any_scale() {
    let mut rng = Lcg::new(1);
    for scale in [0u64, 1, 2, 7, 1000] {
        for _ in 0..32 {
            let v = rng.sample(scale);
            assert!(v < scale.max(1));
        }
    }
    // The promoted sample() must match the model formula: next() % scale.max(1).
    let mut a = Lcg::new(99);
    let mut b = Lcg::new(99);
    for _ in 0..16 {
        assert_eq!(a.sample(100), b.next() % 100);
    }
}

#[test]
fn report_is_independent_of_input_order() {
    // report() sorts the kept samples internally, so any permutation of the
    // kept set must yield an identical result. Warmup exclusion is positional,
    // so the warmup prefix stays identical and only the measured tail is
    // permuted.
    let base: Vec<u64> = (0..64).collect();
    let (warm, measured) = base.split_at(10);
    let mut shuffled = warm.to_vec();
    let mut tail = measured.to_vec();
    tail.reverse();
    shuffled.extend(tail);
    assert_eq!(report(&base, 10, 50), report(&shuffled, 10, 50));
    // 54 kept samples 10..=63; nearest-rank p50 = rank 27 -> value 36.
    assert_eq!(report(&base, 10, 50), Some(36));
}

#[test]
fn seeded_op_trace_of_runs_stays_within_thresholds() {
    // Seeded op-trace: generate runs, record verdicts, and assert the
    // saturation flag and verdict agree with the guard rules end to end.
    let mut rng = Lcg::new(0xb3c0);
    for gen in 0..8u64 {
        let hw = if gen % 2 == 0 { "x86_64" } else { "aarch64" };
        let count = 16 + rng.sample(64) as usize;
        let run = Run::generate(gen, count, 100, hw);
        let baseline = if gen % 3 == 0 { None } else { Some(42u64) };
        let v = run.verdict(baseline, 10);
        match v {
            Verdict::NoBaseline => assert!(baseline.is_none()),
            Verdict::Stable => {}
            Verdict::Regressed => {
                let p99 = run.p99(0).unwrap();
                assert!(p99 > baseline.unwrap() + 10);
            }
            Verdict::Improved => {
                let p99 = run.p99(0).unwrap();
                assert!(p99 + 10 < baseline.unwrap());
            }
        }
        // Saturation guard is a pure function of the recorded trend.
        let growing = run.samples.len() % 3 == 0;
        assert_eq!(is_saturated(run.samples.len(), growing), growing);
    }
}