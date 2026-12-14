use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

use arkhe::harness::t4_tasks::{T4Family, T4Regime, t4_task_registry};
use arkhe::harness::transfer_runner::{
    M4C_CONSERVATION_TOL, PairedTransferCaseOutcome, T4TaskCharSummary,
    derived_active_target_eval_floor, run_t4_seed_batch, summarize_and_trace,
    target_envelope_growth_config,
};
use arkhe::stats::{
    HOLDOUT_BANKS, M4C_EXPLORATORY_BLOCKED_BANKS, check_m4c_exploratory_seed_range,
    check_milestone_seed_range,
};
use arkhe::structural::DiagnosticLaw;
use serde::Serialize;

#[derive(Serialize)]
struct Phase3CharReport {
    seed_offset: u64,
    seeds: usize,
    wall_clock_seconds: f64,
    projected_200_seed_seconds: f64,
    total_excluded_cases: usize,
    total_cert_failures: u64,
    total_atomic_mismatches: u64,
    total_dag_violations: u64,
    total_aliasing_violations: u64,
    max_conservation_err: f64,
    summaries: Vec<T4TaskCharSummary>,
    cases: Vec<PairedTransferCaseOutcome>,
}

#[test]
fn m4c_transfer_single_seed_smoke_and_seed_range_guard() {
    assert!(check_m4c_exploratory_seed_range("m4c_p3", 0, 20).is_ok());
    assert!(check_milestone_seed_range("m4c_p3", 0, 20, false).is_ok());
    assert!(check_m4c_exploratory_seed_range("m4c_p3", 3_000, 200).is_ok());
    assert!(check_milestone_seed_range("m4c_p3", 3_000, 200, false).is_ok());
    for spec in M4C_EXPLORATORY_BLOCKED_BANKS {
        assert!(
            check_m4c_exploratory_seed_range("m4c_p3", spec.start, 1).is_err(),
            "exploratory runner must block {:?}",
            spec
        );
    }
    for spec in HOLDOUT_BANKS {
        assert!(
            check_milestone_seed_range("m4c_p3", spec.start, 1, false).is_err(),
            "exploratory runner must block holdout {:?}",
            spec
        );
    }

    let tasks = t4_task_registry();
    let sample_tasks: Vec<_> = tasks
        .into_iter()
        .filter(|t| {
            t.width.bits() == 1
                && t.regime == T4Regime::Clean
                && matches!(t.family, T4Family::SpatialCa | T4Family::UnrelatedControl)
        })
        .collect();
    assert_eq!(sample_tasks.len(), 2);

    // Both tasks share `spatial_ca_kernel` as source_a, while UnrelatedControl selects
    // a disjoint unrelated library for Arm B if present in source_cache.
    let (source_cache, outcomes) = run_t4_seed_batch(&sample_tasks, 0, 1, false);
    assert_eq!(source_cache.len(), 1);
    assert_eq!(outcomes.len(), 2);

    let growth_target = target_envelope_growth_config();
    for (task, ep) in sample_tasks.iter().zip(&outcomes) {
        assert_eq!(ep.max_tick_diff, 0);
        assert_eq!(ep.arm_a.ticks_total, ep.horizon);
        assert_eq!(ep.arm_b.ticks_total, ep.horizon);
        assert_eq!(ep.arm_c.ticks_total, ep.horizon);
        assert!(ep.zero_subsidy_contained);
        let e_floor = match growth_target.diagnostic_law {
            DiagnosticLaw::PrequentialKt => {
                derived_active_target_eval_floor(&task.target, &growth_target)
            }
            DiagnosticLaw::LegacyFixedScaffolding => 0,
        };
        let ref_ab = ep
            .arm_a
            .raw_total_node_evals
            .max(ep.arm_b.raw_total_node_evals)
            .max(e_floor);
        assert!(ep.arm_c.raw_total_node_evals <= ref_ab);
        assert!(ep.arm_a.conservation_err <= M4C_CONSERVATION_TOL);
        assert!(ep.arm_b.conservation_err <= M4C_CONSERVATION_TOL);
        assert!(ep.arm_c.conservation_err <= M4C_CONSERVATION_TOL);
        assert_eq!(ep.arm_a.atomic_vs_expanded_mismatches, 0);
        assert_eq!(ep.arm_b.atomic_vs_expanded_mismatches, 0);
        assert_eq!(ep.arm_c.atomic_vs_expanded_mismatches, 0);
        assert_eq!(ep.arm_b.cert_failures, 0);
        assert_eq!(ep.arm_c.cert_failures, 0);
        assert_eq!(ep.arm_b.dag_violations, 0);
        assert_eq!(ep.arm_c.dag_violations, 0);
        assert_eq!(ep.arm_b.register_aliasing_violations, 0);
        assert_eq!(ep.arm_c.register_aliasing_violations, 0);
        assert!(ep.common_stream_digest_identical);
        assert!(ep.target_kt_regret_ca.is_finite());
        assert!(ep.delta_l_ac.is_finite());
        assert_eq!(
            ep.arm_a.cliff.sprout_blocked_max_nodes, 0,
            "task={}",
            ep.task_id
        );
        assert_eq!(
            ep.arm_b.cliff.sprout_blocked_max_nodes, 0,
            "task={}",
            ep.task_id
        );
        assert_eq!(
            ep.arm_c.cliff.sprout_blocked_max_nodes,
            0,
            "task={} m4c={:?} t_lock={:?} A_maxN={} A_t_lock={:?}",
            ep.task_id,
            ep.arm_c.m4c,
            ep.arm_c.t_lock,
            ep.arm_a.cliff.sprout_blocked_max_nodes,
            ep.arm_a.t_lock
        );
    }

    let (summaries, traces) = summarize_and_trace("m4c_p3_smoke", &outcomes);
    assert_eq!(summaries.len(), 2);
    assert_eq!(traces.len(), 6);
    for s in &summaries {
        assert!(s.tail_metrics.values().all(|v| v.is_finite()));
    }
}

#[test]
#[ignore = "Phase 3 release characterisation sweep (run with --release -- --ignored --nocapture)"]
fn m4c_phase3_characterisation() {
    let seed_offset: u64 = std::env::var("M4C_CHAR_SEED_OFFSET")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let seeds: usize = std::env::var("M4C_CHAR_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);
    let out_path = PathBuf::from(
        std::env::var("M4C_CHAR_OUT").unwrap_or_else(|_| "/tmp/m4c_p3_char.json".to_owned()),
    );
    let trace_path = PathBuf::from(
        std::env::var("M4C_CHAR_TRACE_OUT")
            .unwrap_or_else(|_| "/tmp/m4c_p3_trace.jsonl".to_owned()),
    );

    check_m4c_exploratory_seed_range("m4c_phase3_characterisation", seed_offset, seeds as u64)
        .expect("M4C exploratory seed range check failed");
    check_milestone_seed_range(
        "m4c_phase3_characterisation",
        seed_offset,
        seeds as u64,
        false,
    )
    .expect("M4C holdout range check failed");

    let tasks = t4_task_registry();
    let t0 = Instant::now();
    let (source_cache, outcomes) = run_t4_seed_batch(&tasks, seed_offset, seeds, true);
    let elapsed = t0.elapsed().as_secs_f64();
    let projected_200 = elapsed * (200.0 / seeds.max(1) as f64);

    let (summaries, traces) = summarize_and_trace("m4c_p3", &outcomes);

    let mut total_excluded_cases = 0usize;
    let mut total_cert_failures = 0u64;
    let mut total_atomic_mismatches = 0u64;
    let mut total_dag_violations = 0u64;
    let mut total_aliasing_violations = 0u64;
    let mut max_conservation_err = 0.0f64;

    println!(
        "\nM4c Phase 3 Transfer Characterisation: seeds={}..={} (N={}), hoisted_sources={}, wall={:.2}s, proj_200={:.1}m",
        seed_offset,
        seed_offset + seeds as u64 - 1,
        seeds,
        source_cache.len(),
        elapsed,
        projected_200 / 60.0
    );
    println!(
        "{:<34} | {:>4} | {:>4} | {:>8} | {:>4} | {:>11} | {:>7} | {:>7} | {:>6}",
        "Task", "G4C1", "G4C2", "A/B/C Lk", "Beat", "Spd AC/BC", "L2 C/P", "Ret B/C", "MaxN"
    );
    println!("{}", "-".repeat(110));

    for s in &summaries {
        total_excluded_cases += s.excluded_cases;
        let cert = s.tail_metrics["g4c2_max_cert_failures"] as u64;
        let atom = s.tail_metrics["g4c2_max_atomic_mismatches"] as u64;
        let dag = s.tail_metrics["g4c2_max_dag_violations"] as u64;
        let alias = s.tail_metrics["g4c2_max_register_aliasing_violations"] as u64;
        let cons = s.tail_metrics["g4c1_max_conservation_err"];
        total_cert_failures = total_cert_failures.max(cert);
        total_atomic_mismatches = total_atomic_mismatches.max(atom);
        total_dag_violations = total_dag_violations.max(dag);
        total_aliasing_violations = total_aliasing_violations.max(alias);
        max_conservation_err = max_conservation_err.max(cons);

        let ac_med = s.tail_metrics["g4c3_speedup_ac_median_ticks"];
        let bc_med = s.tail_metrics["g4c3_speedup_bc_median_ticks"];
        println!(
            "{:<34} | {:>2}/{:<1} | {:>2}/{:<1} | {:>2}/{:>2}/{:>2} | {:>2}/{:<1} | {:>5.0}/{:<5.0} | {:>3}/{:<3} | {:>3}/{:<3} | {:>6}",
            s.task_id,
            s.g4c1_pass_count,
            s.seeds,
            s.g4c2_pass_count,
            s.seeds,
            s.arm_a_locked_count,
            s.arm_b_locked_count,
            s.arm_c_locked_count,
            s.strict_beat_ab_count,
            s.seeds,
            ac_med,
            bc_med,
            s.two_family_composed_episodes,
            s.level2_promoted_episodes,
            s.arm_b_unrelated_retired_count,
            s.arm_c_unrelated_retired_count,
            s.dr58_totals.sprout_blocked_max_nodes,
        );
    }

    let report = Phase3CharReport {
        seed_offset,
        seeds,
        wall_clock_seconds: elapsed,
        projected_200_seed_seconds: projected_200,
        total_excluded_cases,
        total_cert_failures,
        total_atomic_mismatches,
        total_dag_violations,
        total_aliasing_violations,
        max_conservation_err,
        summaries,
        cases: outcomes,
    };

    let out_file = File::create(&out_path).expect("create Phase 3 char JSON");
    serde_json::to_writer_pretty(out_file, &report).expect("write Phase 3 char JSON");

    let trace_file = File::create(&trace_path).expect("create Phase 3 trace JSONL");
    let mut writer = BufWriter::new(trace_file);
    for rec in &traces {
        serde_json::to_writer(&mut writer, rec).expect("serialize trace record");
        writeln!(writer).expect("newline");
    }
    writer.flush().expect("flush trace");

    println!(
        "Summary: excluded={total_excluded_cases}, cert_fail={total_cert_failures}, atomic_mis={total_atomic_mismatches}, dag_viol={total_dag_violations}, alias_viol={total_aliasing_violations}, max_i4={max_conservation_err:.3e}"
    );
    println!("Wrote {} and {}", out_path.display(), trace_path.display());
}
