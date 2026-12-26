/// Port 1 follows `BoundaryIn(0)` at lag 6, beyond `max_reactive_lag = 3`; with `near_every > 0`
/// every such tick follows lag 1 instead, so that the growth criterion is met.
fn deep_lag_fixture(near_every: usize) -> (ObservationWindow, DiagnosticBuffer) {
    let mut obs = ObservationWindow::new(2, 192);
    let mut diag = DiagnosticBuffer::new(64);
    let mut hist = Vec::new();
    let mut state = 0x1234_5678_9abc_def0u64;
    for t in 0..128usize {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = (state >> 62) % 4;
        hist.push(x);
        let at = |lag: usize| if t >= lag { hist[t - lag] } else { 0 };
        let truth = if near_every > 0 && t % near_every == 0 {
            at(1)
        } else {
            at(6)
        };
        let frame = [x, truth];
        let prev = if t == 0 {
            [0, 0]
        } else {
            [hist[t - 1], if t > 6 { hist[t - 7] } else { 0 }]
        };
        obs.push_frame(&frame);
        if t >= 64 {
            diag.push_frame(&prev, &frame, &[0, 0], &frame, &[], &[]);
        }
    }
    (obs, diag)
}

/// Runs the first lag band on the fixture and expects no proposal.
fn run_lag_site(
    near_every: usize,
    replay_budget: u64,
    compute_lag_bound: bool,
) -> (SproutTelemetry, Option<DeferredLagSite>) {
    let (obs, diag) = deep_lag_fixture(near_every);
    let econ = EconomyConfig::default();
    let growth = GrowthConfig {
        diagnostic_window: 64,
        min_match_gain: 4,
        mi_threshold_bits: 0.0,
        max_reactive_lag: 3,
        candidate_feature_cap: 1,
        ..GrowthConfig::default()
    };
    let circuit = Circuit::new(Width::BITS_2, 2, 2, WireDelayMode::Combinational);
    let editable = EditableCircuit::new(circuit, econ).unwrap();
    let mut telemetry = SproutTelemetry::default();
    let (proposal, pending) = sprout::propose_sprout_band_scored_internal_audited(
        &editable,
        &obs,
        &diag,
        &growth,
        &econ,
        &mut TickBudget::new(replay_budget),
        1,
        1,
        growth.max_reactive_lag,
        &mut telemetry,
        compute_lag_bound,
        &mut GrowthEvalAudit::default(),
    )
    .unwrap();
    assert!(proposal.is_none());
    assert_eq!(telemetry.sites.lag_total(), telemetry.lag_horizon_bound);
    (telemetry, pending)
}

#[test]
fn lag_bound_is_attributed_to_the_unmet_growth_criterion() {
    let (telemetry, pending) = run_lag_site(0, 100_000, true);
    assert_eq!(telemetry.sites.lag_bound_no_growth, 1);
    assert_eq!(telemetry.lag_horizon_bound, 1);
    assert_eq!(pending, None);

    let (telemetry, pending) = run_lag_site(0, 100_000, false);
    assert_eq!(telemetry.lag_horizon_bound, 0);
    assert_eq!(pending, Some(DeferredLagSite::NoGrowth));
}

#[test]
fn lag_bound_is_attributed_to_the_missing_winner() {
    // A zero replay budget leaves every candidate unevaluated.
    let (telemetry, pending) = run_lag_site(2, 0, true);
    assert_eq!(telemetry.sites.lag_bound_no_winner, 1);
    assert_eq!(telemetry.lag_horizon_bound, 1);
    assert_eq!(pending, None);

    let (telemetry, pending) = run_lag_site(2, 0, false);
    assert_eq!(telemetry.lag_horizon_bound, 0);
    assert_eq!(pending, Some(DeferredLagSite::NoWinner));
}

#[test]
fn site_counters_sum_across_observations_and_deferred_sites() {
    // `lag_bound_no_motif` has no fixture: every diagnosed feature yields an identity motif that
    // passes the width and band filters, so no input reaches the empty-candidate branch.
    let mut total = SiteCounters {
        lag_bound_no_motif: 1,
        max_nodes_block_masked: 7,
        ..SiteCounters::default()
    };
    total.record_deferred(DeferredLagSite::NoGrowth);
    total.record_deferred(DeferredLagSite::NoWinner);
    total.record_deferred(DeferredLagSite::NoWinner);
    assert_eq!(total.lag_bound_deferred_no_growth, 1);
    assert_eq!(total.lag_bound_deferred_no_winner, 2);
    assert_eq!(total.lag_total(), 4);

    let mut sum = run_lag_site(0, 100_000, true).0;
    sum.add_observations(&run_lag_site(2, 0, true).0);
    sum.sites.add(&total);
    assert_eq!(sum.sites.lag_total(), sum.lag_horizon_bound + 4);
    assert_eq!(sum.sites.max_nodes_block_masked, 7);
    assert_eq!(sum.sites.max(&total).max_nodes_block_masked, 7);
    assert_eq!(total.lag_total(), 4);
}
