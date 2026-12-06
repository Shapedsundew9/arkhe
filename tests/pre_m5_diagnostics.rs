use std::collections::BTreeSet;
use std::process::Command;

use arkhe::config::CliffCountersSummary;
use arkhe::env::NoiseModelIdentity;
use arkhe::harness::pre_m5_diagnostics::{
    DiagnosticProvenance, DiagnosticSeedAllocation, PRE_M5_DIAGNOSTIC_MANIFEST,
    PRE_M5_NOISE_Q_POINTS, PreM5DiagnosticAllocation, PreM5DiagnosticReport,
    pre_m5_related_noisy_tasks, pre_m5_tasks_at_noise_q, symbol_epsilon_for_per_bit_q,
    validate_pre_m5_diagnostic_seed_range, validate_pre_m5_output_path,
};
use arkhe::harness::transfer_runner::{
    AuditStatus, SourceAccountingAudit, SourceCacheKey, TargetEnvelopeFactor,
    derive_frozen_target_envelope_caps,
};

#[test]
fn cli_refuses_noncontained_and_wrong_owner_spans_before_any_run() {
    for args in [
        vec![
            "pre-m5-diagnostic",
            "--allocation",
            "budget",
            "--seed-offset",
            "3399",
            "--seeds",
            "1",
            "--output",
            "/tmp/pre_m5_invalid_budget.json",
        ],
        vec![
            "pre-m5-diagnostic",
            "--allocation",
            "budget",
            "--seed-offset",
            "3499",
            "--seeds",
            "2",
            "--output",
            "/tmp/pre_m5_invalid_budget.json",
        ],
        vec![
            "pre-m5-diagnostic",
            "--allocation",
            "budget",
            "--seed-offset",
            "3500",
            "--seeds",
            "1",
            "--output",
            "/tmp/pre_m5_invalid_budget.json",
        ],
        vec![
            "pre-m5-diagnostic",
            "--allocation",
            "noise",
            "--seed-offset",
            "3400",
            "--seeds",
            "1",
            "--output",
            "/tmp/pre_m5_invalid_noise.json",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(args)
            .output()
            .expect("spawn diagnostic refusal");
        assert!(
            !output.status.success(),
            "invalid diagnostic span must refuse"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("diagnostic") || stderr.contains("diagnostic reservation"),
            "refusal must name diagnostic ownership: {stderr}"
        );
    }
}

#[test]
fn frozen_manifest_lists_exact_related_tasks_allocations_and_output_contract() {
    let manifest: serde_json::Value =
        serde_json::from_str(PRE_M5_DIAGNOSTIC_MANIFEST).expect("manifest is valid JSON");
    let expected = pre_m5_related_noisy_tasks()
        .into_iter()
        .map(|task| task.id)
        .collect::<BTreeSet<_>>();
    let listed = manifest["task_ids"]
        .as_array()
        .expect("task_ids array")
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect::<BTreeSet<_>>();
    assert_eq!(expected, listed);
    assert_eq!(listed.len(), 8);
    assert_eq!(manifest["arms"], serde_json::json!(["A", "B", "C"]));
    assert_eq!(manifest["allocations"]["budget"]["seed_offset"], 3400);
    assert_eq!(manifest["allocations"]["budget"]["seeds"], 100);
    assert_eq!(
        manifest["allocations"]["budget"]["factors"],
        serde_json::json!([1, 2])
    );
    assert_eq!(manifest["allocations"]["noise"]["seed_offset"], 3500);
    assert_eq!(manifest["allocations"]["noise"]["seeds"], 20);
    assert_eq!(
        manifest["allocations"]["noise"]["per_bit_flip_probabilities_q"],
        serde_json::json!(PRE_M5_NOISE_Q_POINTS)
    );
    for point in manifest["allocations"]["noise"]["symbol_epsilon_by_width"]
        .as_array()
        .unwrap()
    {
        let q = point["q"].as_f64().unwrap();
        for (field, k) in [("k1", 1_u8), ("k2", 2)] {
            assert!(
                (point[field].as_f64().unwrap() - symbol_epsilon_for_per_bit_q(q, k).unwrap())
                    .abs()
                    < 1e-12
            );
        }
    }
    for field in [
        "provenance.source_commit",
        "points.source_cache_keys",
        "points.source_accounting_audit",
        "points.analysis_refusal",
        "output_path",
    ] {
        assert!(
            manifest["expected_output_fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v.as_str() == Some(field)),
            "missing output contract field {field}"
        );
    }

    assert!(
        manifest["source_cache_identity"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("noise"))
    );
    assert!(
        manifest["exact_commands"]["budget"]
            .as_str()
            .unwrap()
            .contains("--output /tmp/")
    );
    assert!(
        manifest["exact_commands"]["noise"]
            .as_str()
            .unwrap()
            .contains("--output /tmp/")
    );
}

#[test]
fn raw_report_shape_is_machine_readable_without_executing_a_reserved_seed() {
    let report = PreM5DiagnosticReport {
        schema_version: 1,
        manifest_path: "docs/manifests/pre_m5_diagnostic_manifest.json".to_owned(),
        provenance: DiagnosticProvenance {
            source_commit: "fixture".to_owned(),
            git_dirty: false,
            dirty_files: Vec::new(),
            argv: vec!["arkhe".to_owned(), "pre-m5-diagnostic".to_owned()],
            exact_command: "arkhe pre-m5-diagnostic".to_owned(),
        },
        seeds: DiagnosticSeedAllocation {
            owner: PreM5DiagnosticAllocation::Budget,
            seed_offset: 3400,
            seeds: 1,
            first_inclusive: 3400,
            end_exclusive: 3401,
            last_inclusive: 3400,
        },
        arms: vec!["A".to_owned(), "B".to_owned(), "C".to_owned()],
        source_cache_identity_fields: vec![
            "source_id".to_owned(),
            "width_bits".to_owned(),
            "regime".to_owned(),
            "noise".to_owned(),
            "seed".to_owned(),
        ],
        source_cache_identity_note: "fixture".to_owned(),
        points: Vec::new(),
        elapsed_seconds: 0.0,
        output_path: "/tmp/fixture.json".to_owned(),
    };
    let value = serde_json::to_value(report).unwrap();
    for field in [
        "schema_version",
        "manifest_path",
        "provenance",
        "seeds",
        "arms",
        "source_cache_identity_fields",
        "points",
        "elapsed_seconds",
        "output_path",
    ] {
        assert!(value.get(field).is_some(), "raw report missing {field}");
    }
}

#[test]
fn noise_point_identity_is_exact_and_q_zero_is_canonical_none() {
    let baseline = pre_m5_related_noisy_tasks();
    let q0 = pre_m5_tasks_at_noise_q(0.0).unwrap();
    let q_other = pre_m5_tasks_at_noise_q(0.0251).unwrap();
    assert_eq!(q0.len(), 8);
    for ((base, zero), altered) in baseline.iter().zip(&q0).zip(&q_other) {
        assert_eq!(base.id, zero.id);
        assert_eq!(base.id, altered.id);
        assert_eq!(zero.source_a.noise_identity(), NoiseModelIdentity::None);
        assert_ne!(
            zero.source_a.noise_identity(),
            altered.source_a.noise_identity()
        );
        let zero_key = SourceCacheKey::from_subtask(&zero.source_a, 0);
        let altered_key = SourceCacheKey::from_subtask(&altered.source_a, 0);
        assert_ne!(zero_key.noise, altered_key.noise);
        assert_eq!(
            altered.source_a.epsilon,
            symbol_epsilon_for_per_bit_q(0.0251, altered.width.bits()).unwrap()
        );
    }
}

#[test]
fn factor_one_defaults_preserve_frozen_references_and_output_stays_under_tmp() {
    let tasks = pre_m5_related_noisy_tasks();
    assert!(
        tasks
            .iter()
            .all(|task| task.source_a.epsilon == 0.05 && task.target.epsilon == 0.05)
    );
    let caps = derive_frozen_target_envelope_caps(7, 11, TargetEnvelopeFactor::Identity).unwrap();
    assert_eq!(caps.factor, 1);
    assert_eq!((caps.arm_b_cap, caps.arm_c_cap), (7, 11));
    assert!(validate_pre_m5_output_path(std::path::Path::new("/tmp/raw/report.json")).is_ok());
    assert!(validate_pre_m5_output_path(std::path::Path::new("/tmp/report.json")).is_ok());
    assert!(validate_pre_m5_output_path(std::path::Path::new("report.json")).is_err());
    assert!(validate_pre_m5_output_path(std::path::Path::new("/tmp/../report.json")).is_err());
}

#[test]
fn audit_refusal_distinguishes_missing_telemetry_max_node_and_non_guardrail_failure() {
    let base = SourceAccountingAudit {
        sources: Vec::new(),
        source_totals: CliffCountersSummary::default(),
        source_consolidation_budget_exhausted: 0,
        wake_reference_totals: Some(CliffCountersSummary::default()),
        target_totals: None,
        target_consolidation_budget_exhausted: None,
        cases: Vec::new(),
        coverage_complete: true,
        telemetry_complete: true,
        status: AuditStatus::Failed,
        stop: false,
    };
    assert!(
        base.require_complete_for_diagnostics().is_ok(),
        "non-guardrail bindings are failed cases, not analysis exclusions"
    );
    let incomplete = SourceAccountingAudit {
        telemetry_complete: false,
        status: AuditStatus::Unknown,
        ..base.clone()
    };
    assert!(incomplete.require_complete_for_diagnostics().is_err());
    let max_node = SourceAccountingAudit {
        status: AuditStatus::Excluded,
        stop: true,
        ..base
    };
    assert!(max_node.require_complete_for_diagnostics().is_err());
}

#[test]
fn direct_seed_validation_covers_exact_boundaries_without_executing_them() {
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3400, 100).is_ok()
    );
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Noise, 3500, 20).is_ok()
    );
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3400, 0).is_err()
    );
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Noise, 3519, 2).is_err()
    );
}
