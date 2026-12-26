//! M7a census code (C2, C3): smoke checks on seeds `0..=19` only.

use arkhe::harness::m7_census::check_explore_m7_seed_range;
use arkhe::harness::m7_census::curves::{self, Plan};
use arkhe::harness::m7_census::periods::{self, Arm, Grid};
use arkhe::substrate::Width;

#[test]
fn explore_m7_has_no_holdout_option_and_checks_seeds_first() {
    let run = |extra: &[&str]| {
        let base = [
            "arkhe",
            "explore-m7",
            "--part",
            "c2",
            "--output",
            "/nonexistent/x.json",
        ];
        arkhe::run_with_args(base.iter().chain(extra))
            .unwrap_err()
            .to_string()
    };
    assert!(run(&["--seed-offset", "0", "--holdout"]).contains("--holdout"));
    // Holdout, another owner's reservation and a closed bank.
    for seed in ["60600", "6200", "21000", "5000"] {
        assert!(run(&["--seed-offset", seed]).contains("refusing"), "{seed}");
    }
    assert!(check_explore_m7_seed_range(0, 20).is_ok());
    assert!(check_explore_m7_seed_range(6_000, 200).is_ok());
    assert!(check_explore_m7_seed_range(6_000, 201).is_err());
}

#[test]
fn motifs_are_balanced_primitive_and_seeded() {
    for period in periods::PERIODS {
        for k in periods::WIDTHS {
            let width = Width::new(k).unwrap();
            for seed in 0..20 {
                let motif = periods::balanced_motif(period, width, seed);
                assert_eq!(motif.len(), period);
                assert_eq!(periods::primitive_period(&motif), period);
                let counts: Vec<usize> = (0..1u64 << k)
                    .map(|s| motif.iter().filter(|&&x| x == s).count())
                    .collect();
                assert!(counts.iter().max().unwrap() - counts.iter().min().unwrap() <= 1);
                assert_eq!(motif, periods::balanced_motif(period, width, seed));
            }
        }
    }
}

#[test]
fn one_cell_runs_every_arm_and_the_hand_ring_locks() {
    let grid = Grid {
        periods: vec![5],
        widths: vec![2],
        seed_offset: 0,
        seeds: 1,
        horizon: 600,
    };
    let records = periods::run(&grid, 2).unwrap();
    assert_eq!(records, periods::run(&grid, 1).unwrap());
    assert_eq!(records.len(), 2 * Arm::ALL.len());
    for r in &records {
        assert_eq!(r.motif, records[0].motif);
    }
    let ring = records
        .iter()
        .find(|r| r.arm == Arm::HandRing && !r.noisy)
        .unwrap();
    assert!(ring.lock_tick.is_some(), "{ring:?}");
    assert_eq!(ring.tail_clean_errors, 0, "{ring:?}");
    assert!(ring.mechanism.starts_with("ring("), "{ring:?}");
    let summary = periods::summarise(&records);
    assert_eq!(summary.len(), records.len());
    assert!(summary.iter().all(|row| row.seeds == 1));
}

#[test]
fn every_census_circuit_builds_and_counts_follow_the_size() {
    let plan = Plan {
        repeats: 1,
        repeat_seconds: 0.0,
        ..Plan::census(0)
    };
    for sweep in &plan.sweeps {
        for &at in &sweep.sizes {
            assert_eq!(curves::build_circuit(at).unwrap().node_count(), at.n);
        }
    }
    let records = curves::run(&plan).unwrap();
    for r in &records {
        for (part, _) in curves::PARTS {
            assert!(r.cost[part].evals_per_tick > 0, "{part} {:?}", r.size);
        }
    }
    let summary = curves::summarise(&records);
    assert_eq!(summary.len(), 9);
    assert!(summary.iter().all(|row| row.axis != "k" || !row.flagged));

    // DR #75.2: six doubling points on the N axis; 120 and 136 enter no exponent and no flag.
    let sizes = |axis: &str| -> Vec<usize> {
        records
            .iter()
            .filter(|r| r.axis == axis)
            .map(|r| r.size.n)
            .collect()
    };
    assert_eq!(sizes("N"), [8, 16, 32, 64, 128, 256]);
    assert_eq!(sizes("probe"), [120, 136]);
    let without: Vec<curves::Record> = records
        .iter()
        .filter(|r| r.axis != "probe")
        .cloned()
        .collect();
    let same = curves::summarise(&without);
    for (with, without) in summary.iter().zip(&same) {
        assert_eq!(with.exponents, without.exponents);
        assert_eq!(with.flagged, without.flagged);
    }
    assert!(
        summary
            .iter()
            .filter(|row| row.axis == "N")
            .all(|row| row.exponents.len() == 5)
    );
}

#[test]
fn flag_needs_a_rising_exponent_above_the_degree() {
    assert!(curves::flagged(&[1.8, 2.1, 2.3], 2.0));
    assert!(!curves::flagged(&[2.4, 2.3, 2.5], 2.0));
    assert!(!curves::flagged(&[1.1, 1.5, 1.9], 2.0));
}
