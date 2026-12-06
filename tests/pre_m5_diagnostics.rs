use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use arkhe::config::CliffCountersSummary;
use arkhe::env::NoiseModelIdentity;
use arkhe::harness::pre_m5_diagnostics::{
    DiagnosticManifestProvenance, DiagnosticProvenance, DiagnosticSeedAllocation,
    PRE_M5_DIAGNOSTIC_MANIFEST, PRE_M5_NOISE_Q_POINTS, PreM5DiagnosticAllocation,
    PreM5DiagnosticReport, pre_m5_related_noisy_tasks, pre_m5_tasks_at_noise_q,
    symbol_epsilon_for_per_bit_q, validate_pre_m5_diagnostic_seed_range, validate_pre_m5_manifest,
    validate_pre_m5_output_path, write_pre_m5_output,
};
use arkhe::harness::t4_tasks::T4Family;
use arkhe::harness::transfer_runner::{
    AuditStatus, SourceAccountingAudit, SourceCacheKey, TargetEnvelopeFactor,
    audit_source_accounting, derive_frozen_target_envelope_caps, run_t4_seed_batch,
};

#[test]
fn cli_refuses_noncontained_and_wrong_owner_spans_before_any_run() {
    for (index, (allocation, seed_offset, seeds)) in [
        ("budget", "3399", "1"),
        ("budget", "3499", "2"),
        ("budget", "3500", "1"),
        ("noise", "3400", "1"),
        ("budget", "3400", "21"),
    ]
    .into_iter()
    .enumerate()
    {
        let output_path = unique_path(&format!("invalid_span_{index}"), false);
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "pre-m5-diagnostic",
                "--allocation",
                allocation,
                "--seed-offset",
                seed_offset,
                "--seeds",
                seeds,
                "--output",
                output_path.to_str().unwrap(),
            ])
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
        assert!(!output_path.exists(), "rejected span left {output_path:?}");
    }
}

#[test]
fn frozen_manifest_lists_exact_related_tasks_allocations_and_output_contract() {
    let first = serde_json::to_value(validate_pre_m5_manifest(PRE_M5_DIAGNOSTIC_MANIFEST).unwrap())
        .unwrap();
    let second =
        serde_json::to_value(validate_pre_m5_manifest(PRE_M5_DIAGNOSTIC_MANIFEST).unwrap())
            .unwrap();
    assert_eq!(first["provenance"], second["provenance"]);
    assert_eq!(first["provenance"]["fnv1a128"].as_str().unwrap().len(), 32);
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
fn registered_diagnostic_targets_derive_exact_per_port_driver_dependencies() {
    for task in pre_m5_related_noisy_tasks() {
        let dependencies = task.target.target_port_driver_dependencies().unwrap();
        let union = task.target.target_driver_dependency_union().unwrap();
        let expected = if task.family == T4Family::Level2Composite {
            (
                vec![(3, vec![0, 1]), (4, vec![1, 2]), (5, vec![2, 0])],
                vec![0, 1, 2],
            )
        } else {
            (vec![(2, vec![0, 1])], vec![0, 1])
        };
        assert_eq!(
            dependencies
                .into_iter()
                .map(|dependency| (dependency.target_port, dependency.driver_channels))
                .collect::<Vec<_>>(),
            expected.0,
            "{}",
            task.id
        );
        assert_eq!(union, expected.1, "{}", task.id);
    }
}

fn mutate_manifest(path: &str, replacement: serde_json::Value) -> String {
    let mut value: serde_json::Value =
        serde_json::from_str(PRE_M5_DIAGNOSTIC_MANIFEST).expect("frozen manifest parses");
    *value
        .pointer_mut(path)
        .unwrap_or_else(|| panic!("missing manifest pointer {path}")) = replacement;
    serde_json::to_string(&value).expect("mutated manifest serializes")
}

fn assert_manifest_mutation_rejected(path: &str, replacement: serde_json::Value, field: &str) {
    let error = validate_pre_m5_manifest(&mutate_manifest(path, replacement)).unwrap_err();
    assert!(
        error.contains(field),
        "mutation {path} produced refusal for the wrong field: {error}"
    );
}

#[test]
fn mutated_source_cache_noise_identity_is_rejected() {
    assert_manifest_mutation_rejected(
        "/source_cache_identity/noise_identity",
        serde_json::json!("unchecked noise identity"),
        "source_cache_identity.noise_identity",
    );
}

#[test]
fn mutated_source_cache_deduplication_is_rejected() {
    assert_manifest_mutation_rejected(
        "/source_cache_identity/deduplication",
        serde_json::json!("rerun all trajectories"),
        "source_cache_identity.deduplication",
    );
}

#[test]
fn mutated_expected_output_fields_are_rejected() {
    assert_manifest_mutation_rejected(
        "/expected_output_fields/0",
        serde_json::json!("unchecked_output"),
        "expected_output_fields",
    );
}

#[test]
fn mutated_audit_policy_is_rejected() {
    assert_manifest_mutation_rejected(
        "/audit_policy/max_node_binding",
        serde_json::json!("continue_analysis"),
        "audit_policy.max_node_binding",
    );
}

#[test]
fn mutated_runtime_manifest_elements_are_refused_not_decorative() {
    let mut mutations = Vec::new();
    let base: serde_json::Value = serde_json::from_str(PRE_M5_DIAGNOSTIC_MANIFEST).unwrap();
    for index in 0..8 {
        mutations.push((
            format!("/task_ids/{index}"),
            serde_json::json!(format!("mutated_task_{index}")),
        ));
    }
    for index in 0..3 {
        mutations.push((
            format!("/arms/{index}"),
            serde_json::json!(format!("arm_{index}_drift")),
        ));
    }
    mutations.extend([
        ("/schema_version".into(), serde_json::json!(2)),
        (
            "/allocations/budget/owner".into(),
            serde_json::json!("Noise"),
        ),
        (
            "/allocations/budget/seed_offset".into(),
            serde_json::json!(3401),
        ),
        ("/allocations/budget/seeds".into(), serde_json::json!(99)),
        (
            "/allocations/budget/first_inclusive".into(),
            serde_json::json!(3401),
        ),
        (
            "/allocations/budget/last_inclusive".into(),
            serde_json::json!(3498),
        ),
        ("/allocations/budget/factors".into(), serde_json::json!([1])),
        (
            "/allocations/budget/canonical_epsilon_symbol".into(),
            serde_json::json!(0.04),
        ),
        (
            "/allocations/budget/noise_model".into(),
            serde_json::json!("None"),
        ),
        (
            "/allocations/budget/channels".into(),
            serde_json::json!("some"),
        ),
        (
            "/allocations/budget/frozen_caps/B2".into(),
            serde_json::json!("raw_A1"),
        ),
        (
            "/allocations/noise/owner".into(),
            serde_json::json!("Budget"),
        ),
        (
            "/allocations/noise/seed_offset".into(),
            serde_json::json!(3501),
        ),
        ("/allocations/noise/seeds".into(), serde_json::json!(19)),
        (
            "/allocations/noise/first_inclusive".into(),
            serde_json::json!(3501),
        ),
        (
            "/allocations/noise/last_inclusive".into(),
            serde_json::json!(3518),
        ),
        (
            "/allocations/noise/factors".into(),
            serde_json::json!([1, 2]),
        ),
        (
            "/allocations/noise/noise_model".into(),
            serde_json::json!("None"),
        ),
        (
            "/allocations/noise/channels".into(),
            serde_json::json!("none"),
        ),
        (
            "/allocations/noise/zero_q_noise_model".into(),
            serde_json::json!("IndependentSubstitution"),
        ),
        (
            "/allocations/noise/symbol_mapping".into(),
            serde_json::json!("epsilon_symbol = q"),
        ),
        (
            "/allocations/noise/entropy_fields/0".into(),
            serde_json::json!("unknown_entropy"),
        ),
    ]);
    for index in 0..base["allocations"]["noise"]["per_bit_flip_probabilities_q"]
        .as_array()
        .unwrap()
        .len()
    {
        mutations.push((
            format!("/allocations/noise/per_bit_flip_probabilities_q/{index}"),
            serde_json::json!(0.1234),
        ));
        mutations.push((
            format!("/allocations/noise/symbol_epsilon_by_width/{index}/q"),
            serde_json::json!(0.1234),
        ));
        mutations.push((
            format!("/allocations/noise/symbol_epsilon_by_width/{index}/k1"),
            serde_json::json!(0.1234),
        ));
        mutations.push((
            format!("/allocations/noise/symbol_epsilon_by_width/{index}/k2"),
            serde_json::json!(0.1234),
        ));
    }
    for (path, replacement) in mutations {
        let error = validate_pre_m5_manifest(&mutate_manifest(&path, replacement)).unwrap_err();
        assert!(
            error.contains("drift") || error.contains("schema"),
            "mutation {path} produced unclear refusal: {error}"
        );
    }
    let mut unknown: serde_json::Value = serde_json::from_str(PRE_M5_DIAGNOSTIC_MANIFEST).unwrap();
    unknown["unexpected"] = serde_json::json!(true);
    let error = validate_pre_m5_manifest(&unknown.to_string()).unwrap_err();
    assert!(error.contains("schema"), "{error}");
}

fn unique_path(label: &str, outside_tmp: bool) -> PathBuf {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = if outside_tmp { "/var/tmp" } else { "/tmp" };
    Path::new(root).join(format!("arkhe_wp0b_{label}_{}_{}", std::process::id(), now))
}

fn validation_only_cli(path: &Path) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "pre-m5-diagnostic",
            "--allocation",
            "budget",
            "--seed-offset",
            "3400",
            "--seeds",
            "100",
            "--validation-only",
            "--output",
            path.to_str().unwrap(),
        ])
        .output()
        .expect("run validation-only diagnostic CLI")
}

#[cfg(target_os = "linux")]
#[test]
fn validation_only_cli_accepts_a_twenty_seed_in_allocation_subspan() {
    let output_path = unique_path("validation_only_subspan", false).with_extension("json");
    let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "pre-m5-diagnostic",
            "--allocation",
            "budget",
            "--seed-offset",
            "3480",
            "--seeds",
            "20",
            "--validation-only",
            "--output",
            output_path.to_str().unwrap(),
        ])
        .output()
        .expect("run validation-only diagnostic subspan");
    assert!(
        output.status.success(),
        "validation-only subspan failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&output_path).expect("JSON output exists")).unwrap();
    assert_eq!(value["validation_only"], true);
    assert_eq!(value["scientific_results"], false);
    assert_eq!(value["points"], serde_json::json!([]));
    assert_eq!(value["seeds"]["first_inclusive"], 3480);
    assert_eq!(value["seeds"]["last_inclusive"], 3499);
    std::fs::remove_file(output_path).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn validation_only_cli_emits_real_json_without_invoking_reserved_seeds() {
    let output_path = unique_path("validation_only", false).with_extension("json");
    let output = validation_only_cli(&output_path);
    assert!(
        output.status.success(),
        "validation-only CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&output_path).expect("JSON output exists")).unwrap();
    assert_eq!(value["validation_only"], true);
    assert_eq!(value["scientific_results"], false);
    assert_eq!(value["points"], serde_json::json!([]));
    assert_eq!(value["seeds"]["first_inclusive"], 3400);
    assert_eq!(value["seeds"]["last_inclusive"], 3499);
    assert_eq!(value["manifest"]["schema_version"], 1);
    assert_eq!(value["manifest"]["fnv1a128"].as_str().unwrap().len(), 32);
    assert!(
        value["provenance"]["argv"]
            .as_array()
            .unwrap()
            .iter()
            .any(|arg| arg == "--validation-only")
    );
    std::fs::remove_file(output_path).unwrap();
}

#[cfg(not(target_os = "linux"))]
#[test]
fn validation_only_cli_reports_unsupported_secure_output_without_creating_a_file() {
    let output_path = unique_path("validation_only_unsupported", false);
    let output = validation_only_cli(&output_path);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unsupported outside Linux"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output_path.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn validation_only_cli_refuses_each_unsafe_output_shape_without_overwrite() {
    use std::os::unix::fs::symlink;

    let nested_root = unique_path("cli_nested", false);
    let nested = nested_root.join("report.json");
    let nested_refusal = validation_only_cli(&nested);
    assert!(!nested_refusal.status.success());
    assert!(
        String::from_utf8_lossy(&nested_refusal.stderr).contains("one direct filename"),
        "{}",
        String::from_utf8_lossy(&nested_refusal.stderr)
    );
    assert!(!nested_root.exists());

    let outside = unique_path("cli_path_refusal_outside", true);
    std::fs::create_dir(&outside).unwrap();
    let traversal_file = outside.join("traversal.json");
    let traversal = Path::new("/tmp/../var/tmp")
        .join(outside.file_name().unwrap())
        .join("traversal.json");
    let traversal_refusal = validation_only_cli(&traversal);
    assert!(!traversal_refusal.status.success());
    assert!(
        String::from_utf8_lossy(&traversal_refusal.stderr).contains("without nesting or traversal"),
        "{}",
        String::from_utf8_lossy(&traversal_refusal.stderr)
    );
    assert!(!traversal_file.exists());

    let ancestor_link = unique_path("cli_ancestor_link", false);
    symlink(&outside, &ancestor_link).unwrap();
    let through_ancestor = ancestor_link.join("escaped.json");
    let ancestor_refusal = validation_only_cli(&through_ancestor);
    assert!(!ancestor_refusal.status.success());
    assert!(
        String::from_utf8_lossy(&ancestor_refusal.stderr).contains("one direct filename"),
        "{}",
        String::from_utf8_lossy(&ancestor_refusal.stderr)
    );
    assert!(!outside.join("escaped.json").exists());

    let outside_marker = outside.join("target.json");
    std::fs::write(&outside_marker, b"outside-marker").unwrap();
    let final_link = unique_path("cli_final_link", false);
    symlink(&outside_marker, &final_link).unwrap();
    let final_link_refusal = validation_only_cli(&final_link);
    assert!(!final_link_refusal.status.success());
    assert!(
        String::from_utf8_lossy(&final_link_refusal.stderr).contains("refusing to overwrite"),
        "{}",
        String::from_utf8_lossy(&final_link_refusal.stderr)
    );
    assert_eq!(std::fs::read(&outside_marker).unwrap(), b"outside-marker");

    let existing = unique_path("cli_existing", false);
    std::fs::write(&existing, b"existing-marker").unwrap();
    let existing_refusal = validation_only_cli(&existing);
    assert!(!existing_refusal.status.success());
    assert!(
        String::from_utf8_lossy(&existing_refusal.stderr).contains("refusing to overwrite"),
        "{}",
        String::from_utf8_lossy(&existing_refusal.stderr)
    );
    assert_eq!(std::fs::read(&existing).unwrap(), b"existing-marker");

    let non_tmp = outside.join("direct.json");
    let non_tmp_refusal = validation_only_cli(&non_tmp);
    assert!(!non_tmp_refusal.status.success());
    assert!(
        String::from_utf8_lossy(&non_tmp_refusal.stderr).contains("directly under /tmp"),
        "{}",
        String::from_utf8_lossy(&non_tmp_refusal.stderr)
    );
    assert!(!non_tmp.exists());

    std::fs::remove_file(existing).unwrap();
    std::fs::remove_file(final_link).unwrap();
    std::fs::remove_file(ancestor_link).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn output_writer_refuses_symlinks_traversal_nesting_and_overwrite() {
    use std::os::unix::fs::symlink;

    let normal = unique_path("output_writer_normal", false);
    write_pre_m5_output(&normal, br#"{"normal":true}"#).unwrap();
    assert_eq!(std::fs::read(&normal).unwrap(), br#"{"normal":true}"#);
    assert!(write_pre_m5_output(&normal, b"overwrite").is_err());
    assert_eq!(std::fs::read(&normal).unwrap(), br#"{"normal":true}"#);

    let outside = unique_path("outside", true);
    std::fs::create_dir(&outside).unwrap();
    let ancestor_link = unique_path("ancestor_link", false);
    symlink(&outside, &ancestor_link).unwrap();
    let escaped = ancestor_link.join("escaped.json");
    assert!(write_pre_m5_output(&escaped, b"escape").is_err());
    assert!(!outside.join("escaped.json").exists());

    let outside_file = outside.join("target.json");
    std::fs::write(&outside_file, b"outside-marker").unwrap();
    let final_link = unique_path("final_link", false);
    symlink(&outside_file, &final_link).unwrap();
    assert!(write_pre_m5_output(&final_link, b"escape").is_err());
    assert_eq!(std::fs::read(&outside_file).unwrap(), b"outside-marker");
    assert!(write_pre_m5_output(Path::new("/tmp/../var/tmp/escape.json"), b"x").is_err());

    let nested_root = unique_path("nested_root", false);
    assert!(write_pre_m5_output(&nested_root.join("report.json"), b"nested").is_err());
    assert!(!nested_root.exists());
    std::fs::remove_file(normal).unwrap();
    std::fs::remove_file(ancestor_link).unwrap();
    std::fs::remove_file(final_link).unwrap();
    std::fs::remove_dir_all(outside).unwrap();
}

#[test]
fn fixed_seed_zero_runner_and_secure_output_fixture_is_real_and_audited() {
    let task = arkhe::harness::t4_tasks::t4_task_registry()
        .into_iter()
        .find(|task| task.id == "T4:SpatialCA:k1:clean")
        .unwrap();
    let tasks = vec![task];
    let (cache, outcomes) = run_t4_seed_batch(&tasks, 0, 1, false);
    let audit = audit_source_accounting(&tasks, &cache, &outcomes);
    assert!(audit.require_complete_for_diagnostics().is_ok());
    assert_eq!(audit.source_totals.sprout_blocked_max_nodes, 0);
    for case in &audit.cases {
        assert!(case.target_guardrail_flags.iter().all(|bound| !bound));
    }
    let mut max_node_after_run = audit.clone();
    max_node_after_run.stop = true;
    max_node_after_run.status = AuditStatus::Excluded;
    assert!(
        max_node_after_run
            .require_complete_for_diagnostics()
            .is_err()
    );
    let mut incomplete_after_run = audit.clone();
    incomplete_after_run.telemetry_complete = false;
    incomplete_after_run.status = AuditStatus::Unknown;
    assert!(
        incomplete_after_run
            .require_complete_for_diagnostics()
            .is_err()
    );
    let evidence = serde_json::json!({
        "fixture": "ordinary fixed seed-0 real runner/output writer",
        "seed": 0,
        "task_id": tasks[0].id,
        "source_cache_entries": cache.len(),
        "case_count": outcomes.len(),
        "audit": audit
    });
    let output_path = unique_path("seed_zero_runner", false).with_extension("json");
    write_pre_m5_output(&output_path, &serde_json::to_vec_pretty(&evidence).unwrap()).unwrap();
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&output_path).unwrap()).unwrap();
    assert_eq!(written["seed"], 0);
    assert_eq!(written["case_count"], 1);
    assert_eq!(written["audit"]["telemetry_complete"], true);
    std::fs::remove_file(output_path).unwrap();
}

#[test]
fn raw_report_shape_is_machine_readable_without_executing_a_reserved_seed() {
    let report = PreM5DiagnosticReport {
        schema_version: 1,
        manifest_path: "docs/manifests/pre_m5_diagnostic_manifest.json".to_owned(),
        manifest: DiagnosticManifestProvenance {
            path: "docs/manifests/pre_m5_diagnostic_manifest.json".to_owned(),
            manifest_id: "fixture".to_owned(),
            schema_version: 1,
            fnv1a128: "fixture".to_owned(),
            byte_len: 0,
        },
        validation_only: true,
        scientific_results: false,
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
    assert!(validate_pre_m5_output_path(std::path::Path::new("/tmp/raw/report.json")).is_err());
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
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3479, 20).is_ok()
    );
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3479, 21).is_err()
    );
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, 3399, 1).is_err()
    );
    assert!(
        validate_pre_m5_diagnostic_seed_range(PreM5DiagnosticAllocation::Budget, u64::MAX, 2)
            .is_err()
    );
}
