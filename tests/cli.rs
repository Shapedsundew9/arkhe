use std::path::PathBuf;
use std::process::Command;

#[test]
fn test_greeting() {
    assert_eq!(arkhe::greeting(), "arkhe m0");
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
fn all_holdout_guards_share_closed_boundaries_and_status() {
    let checks = [
        arkhe::verify_m2a::check_m2a_seed_range_holdout,
        arkhe::verify_m2b::check_m2b_seed_range_holdout,
        arkhe::verify_m3::check_m3_seed_range_holdout,
    ];
    for (start, end) in [
        (10_000, 10_019),
        (20_300, 20_599),
        (30_000, 30_019),
        (40_000, 40_019),
        (50_000, 50_019),
        (50_100, 50_199),
        (60_000, 60_199),
    ] {
        for check in checks {
            let upper_safe = end + 1;
            for allow in [false, true] {
                assert!(check(start - 1, 1, allow).is_ok());
                assert!(check(upper_safe, 1, allow).is_ok());
                assert!(check(start - 1, 2, allow).is_err());
                assert!(check(end, 1, allow).is_err());
            }
        }
        let upper_safe = end + 1;
        for allow in [false, true] {
            assert!(
                arkhe::verify_m4a::check_m4a_seed_range_holdout(u64::from(start - 1), 1, allow)
                    .is_ok()
            );
            assert!(
                arkhe::verify_m4a::check_m4a_seed_range_holdout(u64::from(upper_safe), 1, allow)
                    .is_ok()
            );
            assert!(
                arkhe::verify_m4a::check_m4a_seed_range_holdout(u64::from(start - 1), 2, allow)
                    .is_err()
            );
            assert!(
                arkhe::verify_m4a::check_m4a_seed_range_holdout(u64::from(end), 1, allow).is_err()
            );
        }
        assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(start.into(), 1).is_err());
        assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(end.into(), 1).is_err());
    }
    assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(20_399, 1).is_err());
    assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(20_400, 1).is_err());
    assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(20_500, 1).is_err());
    assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(20_200, 1).is_err());
    assert!(arkhe::verify_m4a::check_explore_m4a_seed_range_holdout(20_299, 1).is_err());

    for check in checks {
        let error = check(50_100, 1, true).unwrap_err();
        assert!(error.contains("consumed at 2b62140; permanently closed"));
        let error = check(60_099, 1, true).unwrap_err();
        assert!(error.contains("consumed once at 0f62e2f under S3 #65 and permanently closed"));
        let error = check(60_100, 1, true).unwrap_err();
        assert!(error.contains("consumed once at 65a6a2b under S3 #53 and permanently closed"));
        let error = check(20_300, 1, true).unwrap_err();
        assert!(error.contains("consumed at d921621 (DR #54) and permanently closed"));
        let error = check(20_400, 1, true).unwrap_err();
        assert!(error.contains("consumed at 5103353 (DR #56) and permanently closed"));
        let error = check(20_500, 1, true).unwrap_err();
        assert!(error.contains("consumed at d80ff19 (DR #56) and permanently closed"));
    }
    let m4a_err_m3 = arkhe::verify_m4a::check_m4a_seed_range_holdout(50_100, 1, true).unwrap_err();
    assert!(m4a_err_m3.contains("consumed at 2b62140; permanently closed"));
    let m4a_err_m4a = arkhe::verify_m4a::check_m4a_seed_range_holdout(60_099, 1, true).unwrap_err();
    assert!(m4a_err_m4a.contains("consumed once at 0f62e2f under S3 #65 and permanently closed"));
    let m4a_err_m4b = arkhe::verify_m4a::check_m4a_seed_range_holdout(60_100, 1, true).unwrap_err();
    assert!(m4a_err_m4b.contains("consumed once at 65a6a2b under S3 #53 and permanently closed"));
    let m4a_err_conf =
        arkhe::verify_m4a::check_m4a_seed_range_holdout(20_300, 1, true).unwrap_err();
    assert!(m4a_err_conf.contains("consumed at d921621 (DR #54) and permanently closed"));
    let m4a_err_conf_v2 =
        arkhe::verify_m4a::check_m4a_seed_range_holdout(20_400, 1, true).unwrap_err();
    assert!(m4a_err_conf_v2.contains("consumed at 5103353 (DR #56) and permanently closed"));
    let m4a_err_conf_v3 =
        arkhe::verify_m4a::check_m4a_seed_range_holdout(20_500, 1, true).unwrap_err();
    assert!(m4a_err_conf_v3.contains("consumed at d80ff19 (DR #56) and permanently closed"));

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
    assert!(arkhe::verify_m4b::check_verify_m4b_seed_range(60_200, 20, 1, false).is_ok());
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
fn cli_explore_m4a_refuses_confirmation_and_holdout_ranges() {
    for seed_offset in [
        "10000", "20200", "20250", "20299", "30000", "40000", "50000", "50100", "60000", "60050",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(["explore-m4a", "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe explore-m4a on blocked range");
        assert!(
            !output.status.success(),
            "explore-m4a must unconditionally refuse seed_offset={seed_offset}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("unconditionally forbidden under explore-m4a"),
            "stderr for explore-m4a seed_offset={seed_offset} must cite unconditional refusal, got: {stderr}"
        );
    }

    // Boundary overlaps from below and --seeds 0 on blocked ranges must fail.
    for (seed_offset, seeds) in [
        ("20195", "10"),
        ("59990", "20"),
        ("20200", "0"),
        ("60000", "0"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([
                "explore-m4a",
                "--seed-offset",
                seed_offset,
                "--seeds",
                seeds,
            ])
            .output()
            .expect("spawn arkhe explore-m4a on boundary overlap");
        assert!(
            !output.status.success(),
            "explore-m4a must reject boundary overlap {seed_offset}..+{seeds}"
        );
    }

    // explore-m4a must not expose any --holdout override flag.
    let holdout_flag = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            "explore-m4a",
            "--seed-offset",
            "60000",
            "--seeds",
            "1",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe explore-m4a with --holdout");
    assert!(!holdout_flag.status.success());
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

fn assert_m4b_exploratory_subcommand_refuses_blocked_banks(subcmd: &str) {
    let expected_err = format!("unconditionally forbidden under {subcmd}");
    for seed_offset in [
        "10000", "2220", "2350", "2419", "2420", "2500", "2619", "20300", "20350", "20399",
        "20400", "20450", "20499", "20500", "20550", "20599", "30000", "40000", "50000", "50100",
        "60000", "60099", "60100", "60150", "60199",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args([subcmd, "--seed-offset", seed_offset, "--seeds", "20"])
            .output()
            .expect("spawn arkhe subcommand on blocked range");
        assert!(
            !output.status.success(),
            "{subcmd} must unconditionally refuse seed_offset={seed_offset}"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains(&expected_err),
            "stderr for {subcmd} seed_offset={seed_offset} must cite unconditional refusal, got: {stderr}"
        );
    }

    for args in [
        vec![subcmd, "--seed-offset", "2215", "--seeds", "10"],
        vec![
            subcmd,
            "--seed-offset",
            "2120",
            "--seeds",
            "20",
            "--banks",
            "6",
        ],
        vec![subcmd, "--seed-offset", "20295", "--seeds", "10"],
        vec![subcmd, "--seed-offset", "20395", "--seeds", "10"],
        vec![subcmd, "--seed-offset", "20495", "--seeds", "10"],
        vec![subcmd, "--seed-offset", "60095", "--seeds", "10"],
        vec![subcmd, "--seed-offset", "2220", "--seeds", "0"],
        vec![subcmd, "--seed-offset", "2420", "--seeds", "0"],
        vec![subcmd, "--seed-offset", "20400", "--seeds", "0"],
        vec![subcmd, "--seed-offset", "20500", "--seeds", "0"],
        vec![subcmd, "--seed-offset", "60100", "--seeds", "0"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_arkhe"))
            .args(&args)
            .output()
            .expect("spawn arkhe subcommand on boundary overlap");
        assert!(
            !output.status.success(),
            "{subcmd} must reject overlap {args:?}"
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(&expected_err),
            "missing unconditional refusal for {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let holdout_flag = Command::new(env!("CARGO_BIN_EXE_arkhe"))
        .args([
            subcmd,
            "--seed-offset",
            "60100",
            "--seeds",
            "1",
            "--holdout",
        ])
        .output()
        .expect("spawn arkhe subcommand with --holdout");
    assert!(!holdout_flag.status.success());
}

#[test]
fn cli_census_m4b_refuses_closed_holdouts_and_reserved_m4b_banks() {
    assert_m4b_exploratory_subcommand_refuses_blocked_banks("census-m4b");
}

#[test]
fn cli_pilot_m4b_refuses_closed_holdouts_and_reserved_m4b_banks() {
    assert_m4b_exploratory_subcommand_refuses_blocked_banks("pilot-m4b");
}

#[test]
fn cli_explore_m4b_refuses_closed_holdouts_and_reserved_m4b_banks() {
    assert_m4b_exploratory_subcommand_refuses_blocked_banks("explore-m4b");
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
