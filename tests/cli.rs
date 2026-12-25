use std::path::PathBuf;
use std::process::Command;

use clap::{Parser, error::ErrorKind};

#[test]
fn test_greeting() {
    assert_eq!(arkhe::greeting(), "arkhe m0");
}

#[test]
fn retired_exploratory_commands_are_not_available() {
    for command in [
        "explore-m4a",
        "census-m4b",
        "pilot-m4b",
        "explore-m4b",
        "explore-m5",
    ] {
        let error = arkhe::Cli::try_parse_from(["arkhe", command]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidSubcommand, "{command}");
    }
}

#[test]
fn documentation_relative_links_and_anchors_are_valid() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let script = manifest_dir.join("scripts").join("check_doc_links.py");
    let output = Command::new("python3")
        .arg(&script)
        .current_dir(&manifest_dir)
        .output()
        .expect("python3 must be available to run scripts/check_doc_links.py");
    assert!(
        output.status.success(),
        "documentation link/anchor check failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn legacy_seed_guard_apis_preserve_reserved_ranges() {
    use arkhe::stats::{
        HOLDOUT_BANKS, M4B_EXPLORATORY_BLOCKED_BANKS, check_m4b_exploratory_seed_range,
    };

    for check in [
        arkhe::verify_m2a::check_m2a_seed_range_holdout,
        arkhe::verify_m2b::check_m2b_seed_range_holdout,
        arkhe::verify_m3::check_m3_seed_range_holdout,
    ] {
        assert!(check(0, 1, false).is_ok());
        assert!(check(60_100, 1, true).is_err());
    }
    assert!(arkhe::verify_m4a::check_m4a_seed_range_holdout(60_100, 1, true).is_err());
    assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(20_200, 1).is_err());
    assert!(arkhe::verify_m4a::explore::check_explore_m4a_seed_range_holdout(20_200, 1).is_err());
    assert!(check_m4b_exploratory_seed_range("custom-m4b", 2_220, 1).is_err());
    assert!(check_m4b_exploratory_seed_range("custom-m4b", 0, 1).is_ok());
    assert_eq!(arkhe::verify_m4a::VERIFY_M4A_HOLDOUT_BANKS, HOLDOUT_BANKS);
    assert_eq!(
        arkhe::verify_m4b::verify::VERIFY_M4B_HOLDOUT_BANKS,
        HOLDOUT_BANKS
    );
    assert_eq!(arkhe::verify_m4c::VERIFY_M4C_HOLDOUT_BANKS, HOLDOUT_BANKS);
    assert_eq!(arkhe::verify_m5::VERIFY_M5_HOLDOUT_BANKS, HOLDOUT_BANKS);

    for (legacy_label, canonical_label) in [
        ("M4b_Confirmation_v1", "M4b_Conf_v1"),
        ("M4b_Confirmation_v2", "M4b_Conf_v2"),
        ("M4b_Confirmation", "M4b_Conf_v3"),
        ("M4b_ProposedHoldout", "M4b"),
    ] {
        let legacy = M4B_EXPLORATORY_BLOCKED_BANKS
            .iter()
            .find(|bank| bank.label == legacy_label)
            .expect("legacy exploratory bank remains registered");
        let canonical = HOLDOUT_BANKS
            .iter()
            .find(|bank| bank.label == canonical_label)
            .expect("canonical holdout remains registered");
        assert_eq!(
            (legacy.start, legacy.end_inclusive, legacy.allow_with_flag),
            (
                canonical.start,
                canonical.end_inclusive,
                canonical.allow_with_flag
            )
        );
    }
}

#[test]
fn all_holdout_guards_share_closed_boundaries_and_status() {
    use arkhe::stats::check_milestone_seed_range;

    let suites = [
        "verify-m2a",
        "verify-m2b",
        "verify-m3",
        "verify-m4a",
        "verify-m4b",
    ];
    for (start, end) in [
        (10_000, 10_019),
        (20_000, 20_079),
        (20_100, 20_899),
        (30_000, 30_019),
        (40_000, 40_019),
        (50_000, 50_019),
        (50_100, 50_199),
        (60_000, 60_399),
    ] {
        for suite in suites {
            // 60_400..=60_499 is the M6_Holdout bank, so the upper neighbour of the last
            // pre-M6 holdout row is 60_500 rather than end + 1. The sealed M6_Confirmation bank
            // (20_800..=20_899) is closed to all, so it ends the row that starts at 20_100.
            let upper_safe = match end {
                60_399 => 60_500,
                _ => end + 1,
            };
            for allow in [false, true] {
                assert!(check_milestone_seed_range(suite, start - 1, 1, allow).is_ok());
                assert!(check_milestone_seed_range(suite, upper_safe, 1, allow).is_ok());
                assert!(check_milestone_seed_range(suite, start - 1, 2, allow).is_err());
                assert!(check_milestone_seed_range(suite, end, 1, allow).is_err());
            }
        }
        assert!(check_milestone_seed_range("explore-m4a", start, 1, false).is_err());
        assert!(check_milestone_seed_range("explore-m4a", end, 1, false).is_err());
    }
    // M6_Holdout (60_400..=60_499) is closed to these suites regardless of --holdout.
    for suite in suites {
        for allow in [false, true] {
            assert!(check_milestone_seed_range(suite, 60_400, 1, allow).is_err());
            assert!(check_milestone_seed_range(suite, 60_499, 1, allow).is_err());
            assert!(check_milestone_seed_range(suite, 60_500, 1, allow).is_ok());
        }
    }
    assert!(check_milestone_seed_range("explore-m4a", 60_400, 1, false).is_err());
    assert!(check_milestone_seed_range("explore-m4a", 60_499, 1, false).is_err());
    assert!(check_milestone_seed_range("census-m4b", 60_400, 1, false).is_err());
    assert!(check_milestone_seed_range("census-m4b", 60_499, 1, false).is_err());
    assert!(arkhe::stats::check_study_seed_range("study", 60_400, 1, false).is_err());
    assert!(arkhe::stats::check_study_seed_range("study", 60_499, 1, false).is_err());
    // The bank is sealed (DR #71): verify-m6 gets neither a part nor the whole of it.
    assert!(check_milestone_seed_range("verify-m6", 60_400, 100, true).is_err());
    assert!(check_milestone_seed_range("verify-m6", 60_400, 1, true).is_err());
    assert!(check_milestone_seed_range("verify-m6", 60_499, 1, true).is_err());
    assert!(check_milestone_seed_range("verify-m6", 60_400, 100, false).is_err());
    for seed in [20_200, 20_299, 20_399, 20_400, 20_500] {
        assert!(check_milestone_seed_range("explore-m4a", seed, 1, false).is_err());
    }
    for seed in [20_200, 20_299] {
        assert!(check_milestone_seed_range("verify-m4a", seed, 1, false).is_err());
        assert!(check_milestone_seed_range("explore-m4a", seed, 1, true).is_err());
    }

    for suite in suites {
        for (seed, status) in [
            (50_100, "consumed at 2b62140; permanently closed"),
            (
                60_099,
                "consumed once at 0f62e2f under S3 #65 and permanently closed",
            ),
            (
                60_100,
                "consumed once at 65a6a2b under S3 #53 and permanently closed",
            ),
            (
                20_300,
                "consumed at d921621 (DR #54) and permanently closed",
            ),
            (
                20_400,
                "consumed at 5103353 (DR #56) and permanently closed",
            ),
            (
                20_500,
                "consumed at d80ff19 (DR #56) and permanently closed",
            ),
        ] {
            let error = check_milestone_seed_range(suite, seed, 1, true).unwrap_err();
            assert!(error.contains(status), "{suite}: {error}");
        }
    }

    let m4b_spec = arkhe::stats::HOLDOUT_BANKS
        .iter()
        .find(|b| b.label == "M4b")
        .expect("M4b holdout bank registered under DR #53");
    assert_eq!((m4b_spec.start, m4b_spec.end_inclusive), (60_100, 60_199));
    assert!(!m4b_spec.allow_with_flag);
    assert!(
        arkhe::stats::check_seed_range_holdouts(
            "verify-m4b",
            60_100,
            100,
            false,
            arkhe::stats::HOLDOUT_BANKS
        )
        .is_err()
    );
    assert!(
        arkhe::stats::check_seed_range_holdouts(
            "verify-m4b",
            60_100,
            100,
            true,
            arkhe::stats::HOLDOUT_BANKS
        )
        .is_err()
    );
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_100, 20, 5, false).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_100, 20, 5, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_100, 5, 1, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_090, 20, 1, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_000, 20, 1, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(20_300, 20, 5, false).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(20_300, 20, 5, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(20_400, 20, 5, false).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(20_400, 20, 5, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(20_500, 20, 5, false).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(20_500, 20, 5, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(2_220, 20, 10, false).is_ok());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(2_420, 20, 10, false).is_ok());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_200, 20, 1, false).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_200, 20, 5, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_300, 20, 1, false).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_300, 20, 5, true).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_400, 20, 1, false).is_err());
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_500, 20, 1, false).is_ok());

    let m4c_spec = arkhe::stats::HOLDOUT_BANKS
        .iter()
        .find(|b| b.label == "M4c")
        .expect("M4c holdout bank registered under DR #62");
    assert_eq!((m4c_spec.start, m4c_spec.end_inclusive), (60_200, 60_299));
    assert!(!m4c_spec.allow_with_flag);
    assert!(arkhe::verify_m4c::check_verify_m4c_seed_range(60_200, 20, 5, false).is_err());
    assert!(arkhe::verify_m4c::check_verify_m4c_seed_range(60_200, 20, 5, true).is_err());
    assert!(arkhe::verify_m4c::check_verify_m4c_seed_range(20_600, 20, 5, true).is_err());
    assert!(arkhe::verify_m4c::check_verify_m4c_seed_range(60_200, 20, 1, true).is_err());
    assert!(arkhe::verify_m4c::check_verify_m4c_seed_range(60_100, 20, 5, true).is_err());

    let m5_spec = arkhe::stats::HOLDOUT_BANKS
        .iter()
        .find(|b| b.label == "M5")
        .expect("M5 holdout bank registered under DR #67");
    assert_eq!((m5_spec.start, m5_spec.end_inclusive), (60_300, 60_399));
    assert!(!m5_spec.allow_with_flag);
    assert!(arkhe::verify_m5::check_verify_m5_seed_range(60_300, 20, 5, false).is_err());
    assert!(arkhe::verify_m5::check_verify_m5_seed_range(60_300, 20, 5, true).is_err());
    assert!(arkhe::verify_m5::check_verify_m5_seed_range(60_300, 20, 1, true).is_err());
    assert!(arkhe::verify_m5::check_verify_m5_seed_range(4_000, 20, 1, false).is_err());
    assert!(arkhe::verify_m5::check_verify_m5_seed_range(4_000, 20, 1, true).is_err());
    assert!(arkhe::verify_m5::check_verify_m5_seed_range(60_200, 20, 5, true).is_err());
}

#[test]
fn cli_verify_m2a_refuses_holdout_ranges() {
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "60000", "60050",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["verify-m2a", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe verify-m2a on holdout");
        assert!(
            !output.status.success(),
            "verify-m2a must refuse seed_offset={seed_offset} without --holdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("overlaps pre-registered") && stderr.contains("holdout range"),
            "stderr for {seed_offset} must mention holdout refusal, got: {stderr}"
        );
    }

    // M1, closed M2a (30000), closed M2b (40000), closed M3 v1 (50000), M3 v2 (50100),
    // and M4a (60000..=60099) are all unconditionally refused even with --holdout.
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "60000", "60050",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "verify-m2a",
                "--seed-offset",
                seed_offset,
                "--seeds",
                "20",
                "--holdout",
            ])
            .output()
            .expect("spawn arkhe verify-m2a --holdout on closed/forbidden holdout range");
        assert!(
            !output.status.success(),
            "verify-m2a --holdout must still refuse closed/forbidden holdout seed_offset={seed_offset}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("unconditionally forbidden under verify-m2a"),
            "stderr for {seed_offset} --holdout must mention unconditional refusal, got: {stderr}"
        );
    }
}

#[test]
fn cli_verify_m2b_refuses_holdout_ranges() {
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "60000", "60050",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["verify-m2b", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe verify-m2b on holdout");
        assert!(
            !output.status.success(),
            "verify-m2b must refuse seed_offset={seed_offset} without --holdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("overlaps pre-registered") && stderr.contains("holdout range"),
            "stderr for {seed_offset} must mention holdout refusal, got: {stderr}"
        );
    }

    // M1 (10000), closed M2a (30000), closed M2b (40000), closed M3 v1 (50000),
    // M3 v2 (50100), and M4a (60000..=60099) are all unconditionally forbidden even with --holdout.
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "60000", "60050",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "verify-m2b",
                "--seed-offset",
                seed_offset,
                "--seeds",
                "20",
                "--holdout",
            ])
            .output()
            .expect("spawn arkhe verify-m2b --holdout on closed/forbidden holdout range");
        assert!(
            !output.status.success(),
            "verify-m2b --holdout must still refuse closed/forbidden holdout seed_offset={seed_offset}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("unconditionally forbidden under verify-m2b"),
            "stderr for {seed_offset} --holdout must mention unconditional refusal, got: {stderr}"
        );
    }

    // Multi-bank overlap check against closed M2b holdout even with --holdout and M3 with --holdout.
    let bank_m2b = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m2b",
            "--banks",
            "5",
            "--seed-offset",
            "39920",
            "--seeds",
            "20",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe verify-m2b --banks overlapping M2b holdout");
    assert!(!bank_m2b.status.success());
    assert!(
        String::from_utf8_lossy(&bank_m2b.stderr)
            .contains("unconditionally forbidden under verify-m2b")
    );

    let bank_m3 = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m2b",
            "--banks",
            "5",
            "--seed-offset",
            "49920",
            "--seeds",
            "20",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe verify-m2b --banks overlapping M3 holdout");
    assert!(!bank_m3.status.success());
    assert!(
        String::from_utf8_lossy(&bank_m3.stderr)
            .contains("unconditionally forbidden under verify-m2b")
    );
}

#[test]
fn cli_verify_m3_refuses_holdout_ranges() {
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "60000", "60050",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["verify-m3", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe verify-m3 on holdout");
        assert!(
            !output.status.success(),
            "verify-m3 must refuse seed_offset={seed_offset} without --holdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("overlaps pre-registered") && stderr.contains("holdout range"),
            "stderr for {seed_offset} must mention holdout refusal, got: {stderr}"
        );
    }

    // M1 (10000), closed M2a (30000), closed M2b (40000), closed M3 v1 (50000),
    // closed M3 v2 (50100..=50199), and reserved M4a (60000..=60099) remain unconditionally
    // forbidden even with --holdout.
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "50150", "60000", "60050",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "verify-m3",
                "--seed-offset",
                seed_offset,
                "--seeds",
                "20",
                "--holdout",
            ])
            .output()
            .expect("spawn arkhe verify-m3 --holdout on closed/sibling holdout range");
        assert!(
            !output.status.success(),
            "verify-m3 --holdout must still refuse closed/sibling holdout seed_offset={seed_offset}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("unconditionally forbidden under verify-m3"),
            "stderr for {seed_offset} --holdout must mention unconditional refusal, got: {stderr}"
        );
    }

    let bank_m3_v2 = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m3",
            "--banks",
            "5",
            "--seed-offset",
            "50020",
            "--seeds",
            "20",
        ])
        .output()
        .expect("spawn arkhe verify-m3 --banks overlapping M3 v2 holdout without --holdout");
    assert!(!bank_m3_v2.status.success());
    assert!(String::from_utf8_lossy(&bank_m3_v2.stderr).contains("overlaps pre-registered"));

    let bank_m3_v2_holdout = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m3",
            "--banks",
            "5",
            "--seed-offset",
            "50020",
            "--seeds",
            "20",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe verify-m3 --banks overlapping closed M3 v2 holdout with --holdout");
    assert!(!bank_m3_v2_holdout.status.success());
    assert!(
        String::from_utf8_lossy(&bank_m3_v2_holdout.stderr)
            .contains("unconditionally forbidden under verify-m3")
    );

    let bank_m4a = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m3",
            "--banks",
            "5",
            "--seed-offset",
            "59920",
            "--seeds",
            "20",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe verify-m3 --banks overlapping M4a holdout");
    assert!(!bank_m4a.status.success());
    assert!(
        String::from_utf8_lossy(&bank_m4a.stderr)
            .contains("unconditionally forbidden under verify-m3")
    );
}

#[test]
fn cli_verify_m4a_refuses_holdout_ranges() {
    // 1. All 5 prior consumed holdouts (10000, 30000, 40000, 50000, 50100) AND consumed M4a
    //    (60000..=60099) are unconditionally refused without --holdout.
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "50150", "60000", "60050", "60099",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["verify-m4a", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe verify-m4a on holdout without --holdout");
        assert!(
            !output.status.success(),
            "verify-m4a must refuse seed_offset={seed_offset} without --holdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("overlaps pre-registered")
                && stderr.contains("holdout range")
                && stderr.contains("unconditionally forbidden under verify-m4a"),
            "stderr for verify-m4a seed_offset={seed_offset} must cite unconditional holdout refusal, got: {stderr}"
        );
    }

    // 2. All 6 consumed holdout ranges (including M4a 60000..=60099) MUST be refused EVEN WITH --holdout!
    for seed_offset in [
        "10000", "30000", "40000", "50000", "50100", "50150", "50199", "60000", "60050", "60099",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "verify-m4a",
                "--seed-offset",
                seed_offset,
                "--seeds",
                "20",
                "--holdout",
            ])
            .output()
            .expect("spawn arkhe verify-m4a --holdout on permanently closed holdout range");
        assert!(
            !output.status.success(),
            "verify-m4a --holdout must unconditionally refuse closed holdout seed_offset={seed_offset}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("unconditionally forbidden under verify-m4a"),
            "stderr for verify-m4a {seed_offset} --holdout must mention unconditional refusal, got: {stderr}"
        );
        if seed_offset.starts_with("600") {
            assert!(
                stderr.contains("consumed once at 0f62e2f under S3 #65 and permanently closed"),
                "stderr for verify-m4a {seed_offset} --holdout must cite M4a permanent closure, got: {stderr}"
            );
        }
    }

    // 3. Multi-bank & boundary overlaps into permanently closed 60000..=60099 and 50100..=50199
    //    must be unconditionally refused both without and with --holdout.
    for extra_flag in [None, Some("--holdout"), Some("--allow-holdout")] {
        let mut args = vec![
            "verify-m4a",
            "--banks",
            "5",
            "--seed-offset",
            "59920",
            "--seeds",
            "20",
        ];
        if let Some(flag) = extra_flag {
            args.push(flag);
        }
        let bank_m4a = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(&args)
            .output()
            .expect("spawn arkhe verify-m4a overlapping closed M4a holdout");
        assert!(!bank_m4a.status.success());
        let stderr = String::from_utf8_lossy(&bank_m4a.stderr);
        assert!(
            stderr.contains("overlaps pre-registered holdout range (M4a 60000..=60099")
                && stderr.contains("unconditionally forbidden under verify-m4a"),
            "unexpected stderr for {args:?}: {stderr}"
        );
    }

    let bank_m3_with_flag = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m4a",
            "--banks",
            "5",
            "--seed-offset",
            "50020",
            "--seeds",
            "20",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe verify-m4a --holdout overlapping M3 v2 holdout");
    assert!(!bank_m3_with_flag.status.success());
    assert!(
        String::from_utf8_lossy(&bank_m3_with_flag.stderr)
            .contains("unconditionally forbidden under verify-m4a")
    );

    // Zero-seed & alias --allow-holdout refusal check on permanently closed M4a and M3 v2 ranges.
    for extra_flag in [None, Some("--holdout"), Some("--allow-holdout")] {
        let mut args = vec!["verify-m4a", "--seed-offset", "60000", "--seeds", "0"];
        if let Some(flag) = extra_flag {
            args.push(flag);
        }
        let zero_seeds_m4a = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(&args)
            .output()
            .expect("spawn arkhe verify-m4a --seeds 0 on closed M4a holdout");
        assert!(!zero_seeds_m4a.status.success());
        assert!(
            String::from_utf8_lossy(&zero_seeds_m4a.stderr)
                .contains("unconditionally forbidden under verify-m4a")
        );
    }

    for seed_offset in ["50100", "60000"] {
        let allow_holdout = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "verify-m4a",
                "--seed-offset",
                seed_offset,
                "--seeds",
                "20",
                "--allow-holdout",
            ])
            .output()
            .expect("spawn arkhe verify-m4a --allow-holdout on closed holdout");
        assert!(!allow_holdout.status.success());
        assert!(
            String::from_utf8_lossy(&allow_holdout.stderr)
                .contains("unconditionally forbidden under verify-m4a")
        );
    }
}

#[test]
fn cli_verify_m4b_refuses_holdout_and_partial_ranges() {
    // 1. Without --holdout: refuse all 10 closed M1-M4b holdout and confirmation banks.
    for seed_offset in [
        "10000", "20300", "20350", "20399", "20400", "20450", "20499", "20500", "20550", "20599",
        "30000", "40000", "50000", "50100", "50150", "60000", "60050", "60099", "60100", "60150",
        "60199",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["verify-m4b", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe verify-m4b on closed holdout without --holdout");
        assert!(
            !output.status.success(),
            "verify-m4b must refuse seed_offset={seed_offset} without --holdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("overlaps pre-registered")
                && stderr.contains("unconditionally forbidden under verify-m4b"),
            "stderr for verify-m4b seed_offset={seed_offset} must cite unconditional refusal, got: {stderr}"
        );
    }

    // Boundary & multi-bank overlaps into closed 20300..=20599 / M4b 60100..=60199 (both without and with --holdout).
    for extra_flag in [None, Some("--holdout"), Some("--allow-holdout")] {
        for base_args in [
            vec!["verify-m4b", "--seed-offset", "20295", "--seeds", "10"],
            vec!["verify-m4b", "--seed-offset", "20395", "--seeds", "10"],
            vec!["verify-m4b", "--seed-offset", "20495", "--seeds", "10"],
            vec!["verify-m4b", "--seed-offset", "20595", "--seeds", "10"],
            vec!["verify-m4b", "--seed-offset", "60095", "--seeds", "10"],
            vec!["verify-m4b", "--seed-offset", "60195", "--seeds", "10"],
            vec![
                "verify-m4b",
                "--banks",
                "5",
                "--seed-offset",
                "60020",
                "--seeds",
                "20",
            ],
            vec![
                "verify-m4b",
                "--banks",
                "5",
                "--seed-offset",
                "60100",
                "--seeds",
                "20",
            ],
            vec![
                "verify-m4b",
                "--banks",
                "5",
                "--seed-offset",
                "20500",
                "--seeds",
                "20",
            ],
            vec!["verify-m4b", "--seed-offset", "60100", "--seeds", "0"],
            vec!["verify-m4b", "--seed-offset", "20500", "--seeds", "0"],
        ] {
            let mut args = base_args;
            if let Some(flag) = extra_flag {
                args.push(flag);
            }
            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args(&args)
                .output()
                .expect("spawn arkhe verify-m4b overlapping closed range");
            assert!(
                !output.status.success(),
                "verify-m4b must unconditionally reject {args:?}"
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("unconditionally forbidden under verify-m4b"),
                "stderr for {args:?} must cite unconditional refusal, got: {stderr}"
            );
        }
    }

    // 2. With --holdout / --allow-holdout: unconditionally refuse all 10 closed holdout/confirmation banks.
    for seed_offset in [
        "10000", "20300", "20350", "20399", "20400", "20450", "20499", "20500", "20550", "20599",
        "30000", "40000", "50000", "50100", "50150", "50199", "60000", "60050", "60099", "60100",
        "60150", "60199",
    ] {
        for flag in ["--holdout", "--allow-holdout"] {
            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args([
                    "verify-m4b",
                    "--seed-offset",
                    seed_offset,
                    "--seeds",
                    "20",
                    flag,
                ])
                .output()
                .expect("spawn arkhe verify-m4b --holdout on closed holdout");
            assert!(
                !output.status.success(),
                "verify-m4b {flag} must unconditionally refuse closed holdout {seed_offset}"
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("unconditionally forbidden under verify-m4b"),
                "stderr for verify-m4b {seed_offset} {flag} must cite unconditional refusal, got: {stderr}"
            );
        }
    }

    // Multi-bank overlap into M4a 60000..=60099 with --holdout.
    let overlap_m4a = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m4b",
            "--banks",
            "5",
            "--seed-offset",
            "59920",
            "--seeds",
            "20",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe verify-m4b --holdout overlapping M4a");
    assert!(!overlap_m4a.status.success());
    assert!(
        String::from_utf8_lossy(&overlap_m4a.stderr)
            .contains("unconditionally forbidden under verify-m4b")
    );

    // 3. With --holdout: reject any partial slice, shifted overlap, or non-holdout range.
    for args in [
        vec![
            "verify-m4b",
            "--seed-offset",
            "60100",
            "--seeds",
            "5",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60100",
            "--seeds",
            "20",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60100",
            "--seeds",
            "100",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60100",
            "--seeds",
            "25",
            "--banks",
            "4",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60100",
            "--seeds",
            "20",
            "--banks",
            "6",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60100",
            "--seeds",
            "0",
            "--banks",
            "5",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60090",
            "--seeds",
            "20",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60110",
            "--seeds",
            "20",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60190",
            "--seeds",
            "20",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "0",
            "--seeds",
            "20",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4b",
            "--seed-offset",
            "60100",
            "--seeds",
            "5",
            "--allow-holdout",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(&args)
            .output()
            .expect("spawn arkhe verify-m4b --holdout with non-exact or partial range");
        assert!(
            !output.status.success(),
            "verify-m4b --holdout must refuse partial/non-exact args {args:?}"
        );
    }
}

#[test]
fn cli_verify_m4c_refuses_holdout_and_partial_ranges() {
    // 1. Without --holdout: refuse all closed M1-M4c ranges.
    for seed_offset in [
        "10000", "20300", "20400", "20500", "20600", "30000", "40000", "50000", "50100", "60000",
        "60100", "60200", "60250", "60299",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["verify-m4c", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe verify-m4c on guarded range without --holdout");
        assert!(
            !output.status.success(),
            "verify-m4c must refuse seed_offset={seed_offset} without --holdout"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("overlaps pre-registered holdout range"),
            "stderr for verify-m4c seed_offset={seed_offset} must explain holdout overlap, got: {stderr}"
        );
    }

    // 2. With --holdout / --allow-holdout: unconditionally refuse all closed M1-M4c ranges,
    //    including the consumed M4c confirmation and single-shot holdout banks (DR #63).
    for seed_offset in [
        "10000", "20300", "20400", "20500", "20600", "30000", "40000", "50000", "50100", "60000",
        "60100", "60200",
    ] {
        for flag in ["--holdout", "--allow-holdout"] {
            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args([
                    "verify-m4c",
                    "--seed-offset",
                    seed_offset,
                    "--seeds",
                    "20",
                    flag,
                ])
                .output()
                .expect("spawn arkhe verify-m4c --holdout on closed holdout");
            assert!(
                !output.status.success(),
                "verify-m4c {flag} must unconditionally refuse closed holdout {seed_offset}"
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("unconditionally forbidden under verify-m4c"),
                "stderr for verify-m4c {seed_offset} {flag} must cite unconditional refusal, got: {stderr}"
            );
        }
    }

    // 3. With --holdout: reject any partial slice, shifted overlap, or non-60200 range.
    for args in [
        vec![
            "verify-m4c",
            "--seed-offset",
            "60200",
            "--seeds",
            "5",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60200",
            "--seeds",
            "20",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60200",
            "--seeds",
            "100",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60200",
            "--seeds",
            "25",
            "--banks",
            "4",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60200",
            "--seeds",
            "20",
            "--banks",
            "6",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60200",
            "--seeds",
            "0",
            "--banks",
            "5",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60190",
            "--seeds",
            "20",
            "--banks",
            "5",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60201",
            "--seeds",
            "20",
            "--banks",
            "5",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "0",
            "--seeds",
            "20",
            "--banks",
            "5",
            "--holdout",
        ],
        vec![
            "verify-m4c",
            "--seed-offset",
            "60200",
            "--seeds",
            "5",
            "--allow-holdout",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(&args)
            .output()
            .expect("spawn arkhe verify-m4c --holdout with non-exact or partial range");
        assert!(
            !output.status.success(),
            "verify-m4c --holdout must refuse partial/non-exact args {args:?}"
        );
    }
}

/// `R-G4` / DR #58: limit-relaxation study flags are refused on holdout banks for every suite.
#[test]
fn cli_study_overrides_refuse_holdout_on_all_suites() {
    for suite in [
        "verify-m2a",
        "verify-m2b",
        "verify-m3",
        "verify-m4a",
        "verify-m4b",
        "verify-m4c",
        "verify-m5",
    ] {
        for (flag, value) in [
            ("--study-candidate-feature-cap", "12"),
            ("--study-budget-scale", "2"),
        ] {
            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args([
                    suite,
                    "--seed-offset",
                    "0",
                    "--seeds",
                    "1",
                    "--holdout",
                    flag,
                    value,
                ])
                .output()
                .expect("spawn arkhe study run with --holdout");
            assert!(
                !output.status.success(),
                "{suite} {flag} must refuse --holdout"
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("study overrides are restricted to non-holdout banks"),
                "{suite} {flag} --holdout stderr: {stderr}"
            );

            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args([suite, "--seed-offset", "30000", "--seeds", "1", flag, value])
                .output()
                .expect("spawn arkhe study run on holdout range");
            assert!(
                !output.status.success(),
                "{suite} {flag} must refuse holdout range"
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("study overrides:"),
                "{suite} {flag} holdout-range stderr: {stderr}"
            );
        }
    }
}

#[test]
fn cli_verify_m5_refuses_holdout_and_partial_ranges() {
    for seed_offset in [
        "3400", "3500", "4000", "10000", "20600", "20700", "30000", "40000", "50000", "60000",
        "60200", "60300", "60350",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["verify-m5", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe verify-m5 on guarded range without --holdout");
        assert!(
            !output.status.success(),
            "verify-m5 must refuse seed_offset={seed_offset} without --holdout"
        );
    }

    for seed_offset in ["4000", "4200", "20700", "60200", "60300"] {
        for flag in ["--holdout", "--allow-holdout"] {
            let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
                .args([
                    "verify-m5",
                    "--seed-offset",
                    seed_offset,
                    "--seeds",
                    "20",
                    flag,
                ])
                .output()
                .expect("spawn arkhe verify-m5 --holdout on non-holdout/closed range");
            assert!(
                !output.status.success(),
                "verify-m5 {flag} must refuse {seed_offset}"
            );
        }
    }

    for args in [
        vec![
            "verify-m5",
            "--seed-offset",
            "60300",
            "--seeds",
            "5",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m5",
            "--seed-offset",
            "60300",
            "--seeds",
            "20",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m5",
            "--seed-offset",
            "60300",
            "--seeds",
            "100",
            "--banks",
            "1",
            "--holdout",
        ],
        vec![
            "verify-m5",
            "--seed-offset",
            "60301",
            "--seeds",
            "20",
            "--banks",
            "5",
            "--holdout",
        ],
        vec![
            "verify-m5",
            "--seed-offset",
            "0",
            "--seeds",
            "20",
            "--banks",
            "5",
            "--holdout",
        ],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(&args)
            .output()
            .expect("spawn arkhe verify-m5 --holdout with partial/non-exact args");
        assert!(
            !output.status.success(),
            "verify-m5 --holdout must refuse partial/non-exact args {args:?}"
        );
    }

    let tmp_dir = std::env::temp_dir();
    let json_out = tmp_dir.join("arkhe_cli_verify_m5_smoke_test.json");
    let witness_out = tmp_dir.join("arkhe_cli_verify_m5_witness_smoke.json");
    let trace_out = tmp_dir.join("arkhe_cli_verify_m5_smoke_test.jsonl");
    let _ = std::fs::remove_file(&json_out);
    let _ = std::fs::remove_file(&witness_out);
    let _ = std::fs::remove_file(&trace_out);

    let ok_output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "verify-m5",
            "--seed-offset",
            "0",
            "--seeds",
            "1",
            "--banks",
            "1",
            "--output",
            json_out.to_str().unwrap(),
            "--witness-out",
            witness_out.to_str().unwrap(),
            "--binding-trace",
            trace_out.to_str().unwrap(),
        ])
        .output()
        .expect("spawn arkhe verify-m5 1-seed smoke");
    assert!(
        ok_output.status.success(),
        "verify-m5 1-seed smoke failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&ok_output.stdout),
        String::from_utf8_lossy(&ok_output.stderr)
    );
    assert!(json_out.exists());
    assert!(witness_out.exists());
    assert!(trace_out.exists());
    let _ = std::fs::remove_file(&json_out);
    let _ = std::fs::remove_file(&witness_out);
    let _ = std::fs::remove_file(&trace_out);
}

#[test]
fn explore_m6_takes_promotion_safety_in_active_mode_only() {
    let run = |mode: &str| {
        Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "explore-m6",
                "--dry-run",
                "--promotion-safety",
                "--mode",
                mode,
            ])
            .output()
            .expect("arkhe runs")
    };
    assert!(run("active").status.success());
    let refused = run("feasibility");
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("--promotion-safety requires"), "{stderr}");
}

#[test]
fn verify_m6_refuses_an_empty_run_before_any_unit() {
    let refused = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args(["verify-m6", "--seed-offset", "0", "--seeds", "0"])
        .output()
        .expect("arkhe runs");
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains("seeds >= 1"), "{stderr}");
}
