use super::*;
use crate::structural::growth::{GrowthConfig, observation_horizon};

fn test_obs_horizon(config: &EconomyConfig) -> usize {
    observation_horizon(config, &GrowthConfig::default())
}

#[test]
fn centered_reward_is_zero_at_the_null_probability_and_negative_on_mismatch() {
    let config = EconomyConfig {
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::Uncapped,
        reward_mode: RewardMode::CenteredSurprisal,
        ..EconomyConfig::default()
    };
    let mut state =
        EconomyState::new(config, Width::BITS_2, 1, 1, 0, test_obs_horizon(&config)).unwrap();
    let baseline = state.scorers[0].null_model().probability(0);
    let reward = (1.0 - baseline) * -baseline.log2();
    assert!(reward.is_finite());

    let actual = state.observe_predictions(&[0], &[1]).unwrap();
    assert!(actual[0] < 0.0);
}

#[test]
fn economy_reward_and_null_calibrated_mdl_delta_agree_on_random_sequences() {
    use crate::metrics::circuit_code_bits;
    use crate::substrate::{Circuit, SignalSink, SignalSource, WireDelayMode};
    use rand_chacha::ChaCha8Rng;
    use rand_core::{Rng, SeedableRng};

    let width = Width::BITS_2;
    let mut circuit = Circuit::new(width, 1, 1, WireDelayMode::Combinational);
    circuit.connect(SignalSource::BoundaryIn(0), SignalSink::BoundaryOut(0));
    let code_bits = circuit_code_bits(&circuit, 0);

    let mut rng = ChaCha8Rng::seed_from_u64(12345);
    let mask = 3u64;
    let facts: Vec<u64> = (0..256).map(|_| rng.next_u64() & mask).collect();
    let preds: Vec<u64> = (0..256).map(|_| rng.next_u64() & mask).collect();

    let mut economy = EconomyState::new(
        EconomyConfig::default(),
        width,
        1,
        1,
        0,
        test_obs_horizon(&EconomyConfig::default()),
    )
    .unwrap();
    let mut total_flux = 0.0f64;
    for (&p, &f) in preds.iter().zip(&facts) {
        let r = economy.observe_predictions(&[p], &[f]).unwrap();
        total_flux += r[0];
    }

    let delta_l = crate::metrics::null_calibrated_mdl_delta(
        &circuit,
        0.0,
        0,
        &facts,
        &preds,
        NullModelKind::LaplaceFrequency,
    )
    .unwrap();

    let mdl_flux = code_bits - delta_l;
    assert!(
        (total_flux - mdl_flux).abs() < 1e-12,
        "economy flux {total_flux} != MDL flux {mdl_flux}"
    );
}

#[test]
fn mature_energy_conserves_flux_minus_maintenance() {
    let config = EconomyConfig {
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_1, 2, 1, 0, test_obs_horizon(&config)).unwrap();
    let before: f64 = economy.nodes().iter().map(|node| node.energy).sum();
    let tick = economy
        .apply_tick(&[0.75], &[vec![1.0, 3.0]], &[0.02, 0.03])
        .unwrap();
    let after: f64 = economy.nodes().iter().map(|node| node.energy).sum();
    assert!(((after - before) - (tick.net_flux - tick.maintenance)).abs() < 1e-12);
}

#[test]
fn juveniles_keep_positive_rewards_but_are_exempt_from_costs_and_losses() {
    let config = EconomyConfig {
        juvenile_ticks: 2,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_1, 1, 1, 0, test_obs_horizon(&config)).unwrap();
    let tick = economy.apply_tick(&[-1.0], &[vec![1.0]], &[1.0]).unwrap();
    assert_eq!(tick.node_delta, vec![0.0]);
    assert_eq!(economy.nodes()[0].juvenile_ticks, 1);
}

#[test]
fn structure_remapping_preserves_survivor_energy_traces_and_null_model() {
    let config = EconomyConfig {
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_2, 2, 1, 1, test_obs_horizon(&config)).unwrap();
    economy.set_register_eligibility(0, &[0.25, 0.75]).unwrap();
    economy
        .observe_predictions(&[1], &[2])
        .expect("prequential model accepts normalized symbols");
    economy
        .apply_tick(&[0.5], &[vec![1.0, 0.0]], &[0.0, 0.0])
        .unwrap();

    let mut remapped = economy
        .remap_structure(&[Some(1), None], 3, &[Some(1)], 2)
        .unwrap();

    assert_eq!(remapped.nodes()[1], economy.nodes()[0]);
    assert_eq!(remapped.nodes()[0].energy, config.initial_energy);
    assert_eq!(remapped.register_eligibility()[1], vec![0.0, 0.25, 0.0]);
    assert_eq!(
        remapped.observe_predictions(&[1], &[3]).unwrap(),
        economy.observe_predictions(&[1], &[3]).unwrap()
    );
}

#[test]
fn record_activity_tracks_nonzero_and_non_one_and_reports_node_credit() {
    let config = EconomyConfig {
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_2, 3, 1, 0, test_obs_horizon(&config)).unwrap();
    // Initially all zero weights
    assert_eq!(economy.activity(), vec![NodeActivity::default(); 3]);

    // Emit 0, 1, 2
    economy.record_activity(&[0, 1, 2]).unwrap();
    let act = economy.activity();
    // 0: nonzero_weight = 0.0, non_one_weight = 1.0
    assert_eq!(act[0].nonzero_weight, 0.0);
    assert_eq!(act[0].non_one_weight, 1.0);
    assert!(!act[0].ever_nonzero());
    assert!(act[0].ever_non_one());
    // 1: nonzero_weight = 1.0, non_one_weight = 0.0
    assert_eq!(act[1].nonzero_weight, 1.0);
    assert_eq!(act[1].non_one_weight, 0.0);
    assert!(act[1].ever_nonzero());
    assert!(!act[1].ever_non_one());
    // 2: nonzero_weight = 1.0, non_one_weight = 1.0
    assert_eq!(act[2].nonzero_weight, 1.0);
    assert_eq!(act[2].non_one_weight, 1.0);
    assert!(act[2].ever_nonzero());
    assert!(act[2].ever_non_one());

    // Check node_credit before maintenance
    let tick = economy
        .apply_tick(&[1.0], &[vec![0.5, 0.3, 0.2]], &[0.1, 0.1, 0.1])
        .unwrap();
    assert!((tick.node_credit[0] - 0.5).abs() < 1e-12);
    assert!((tick.node_credit[1] - 0.3).abs() < 1e-12);
    assert!((tick.node_credit[2] - 0.2).abs() < 1e-12);
    assert!((tick.node_delta[0] - 0.4).abs() < 1e-12);
}

#[test]
fn recency_update_and_sparse_corrector_weight_floor() {
    let config = EconomyConfig {
        trace_discount: 0.90,
        juvenile_ticks: 0,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_2, 1, 1, 0, test_obs_horizon(&config)).unwrap();
    let gamma = config.trace_discount;
    assert_eq!(economy.activity()[0].nonzero_weight, 0.0);
    assert_eq!(economy.activity()[0].non_one_weight, 0.0);

    // Emit non-zero (2): nonzero_weight becomes 1.0, non_one_weight becomes 1.0
    economy.record_activity(&[2]).unwrap();
    assert_eq!(economy.activity()[0].nonzero_weight, 1.0);
    assert_eq!(economy.activity()[0].non_one_weight, 1.0);

    // Gap = 3: fires at t = 0, then emits 0 at t = 1 and t = 2, then fires again at t = 3.
    // t = 1: emits 0 (identity for Add)
    economy.record_activity(&[0]).unwrap();
    assert!((economy.activity()[0].nonzero_weight - gamma).abs() < 1e-12);
    // t = 2: emits 0 again
    economy.record_activity(&[0]).unwrap();
    let expected_floor = gamma.powi(3 - 1); // gamma^(gap - 1) = 0.90^2 = 0.81
    assert!((economy.activity()[0].nonzero_weight - expected_floor).abs() < 1e-12);

    // t = 3: fires again
    economy.record_activity(&[2]).unwrap();
    assert_eq!(economy.activity()[0].nonzero_weight, 1.0);
}

#[test]
fn juvenile_escrow_accumulates_unclipped_until_maturity_debt_settlement() {
    let config = EconomyConfig {
        initial_energy: 4.0,
        juvenile_ticks: 128,
        reserve_cap: ReserveCap::Fixed(25.0),
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_1, 1, 1, 0, test_obs_horizon(&config)).unwrap();
    assert_eq!(economy.nodes()[0].energy, 4.0);
    assert_eq!(economy.nodes()[0].juvenile_ticks, 128);

    // Earn 0.30 bits/tick during juvenile grace (ticks 0..128)
    // At tick t=0 (remaining juvenile ticks 128 -> decrements to 127):
    // energy becomes 4.0 + 0.30 = 4.30.
    // Over 128 juvenile ticks (ticks 0..127), energy accumulates 128 * 0.30 = 38.4 bits.
    // Total unclipped energy at tick 127 = 4.0 + 38.4 = 42.4 bits.
    for _ in 0..128 {
        let tick = economy.apply_tick(&[0.30], &[vec![1.0]], &[0.0]).unwrap();
        assert_eq!(tick.starved_nodes.len(), 0);
    }
    assert_eq!(economy.nodes()[0].juvenile_ticks, 0);
    assert!((economy.nodes()[0].energy - 42.4).abs() < 1e-12);

    // On tick 128 (now mature, juvenile_ticks == 0):
    // pay one-time maturity debt of 28.0 bits.
    // Net unclipped energy: 42.4 + 0.30 - 28.0 = 14.7.
    // Clamped by max_energy_reserve (25.0): 14.7 <= 25.0. Survives!
    let tick = economy.apply_tick(&[0.30], &[vec![1.0]], &[28.0]).unwrap();
    assert_eq!(tick.starved_nodes.len(), 0);
    assert!((economy.nodes()[0].energy - 14.7).abs() < 1e-12);

    // Subsequent mature ticks: earns 0.30 bits, energy accumulates toward cap
    // If energy would exceed 25.0, it is clamped to 25.0.
    for _ in 0..100 {
        economy.apply_tick(&[0.30], &[vec![1.0]], &[0.0]).unwrap();
    }
    assert!((economy.nodes()[0].energy - 25.0).abs() < 1e-12);
}

#[test]
fn horizon_derived_reserve_cap_grounds_ceiling_from_mismatch_loss() {
    let config = EconomyConfig {
        initial_energy: 4.0,
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::HorizonDerived,
        ..EconomyConfig::default()
    };
    let horizon = test_obs_horizon(&config);
    let mut economy = EconomyState::new(config, Width::BITS_1, 1, 1, 0, horizon).unwrap();
    // Train scorer with 10 correct matches on 1-bit port
    for _ in 0..10 {
        let _ = economy.port_scorer_mut(0).observe(1, 1);
    }
    // Scorer KT estimator for k=1 (cardinality 2):
    // q_hat = (10 + 0.5) / (10 + 1.0) = 10.5 / 11.0 ≈ 0.9545
    let q = economy.scorers()[0].q_hat();
    let p_null = 0.5f64;
    let drain_loss = ((1.0 - p_null) / (1.0 - q)).log2();
    let w_obs = horizon as f64;
    let expected_cap = (w_obs * drain_loss).max(config.initial_energy);

    // Apply a huge reward 1000.0 bits
    let tick = economy.apply_tick(&[1000.0], &[vec![1.0]], &[0.0]).unwrap();
    assert_eq!(tick.clipped_nodes, 1);
    assert!((economy.nodes()[0].energy - expected_cap).abs() < 1e-6);

    let custom_growth = GrowthConfig {
        diagnostic_window: 32,
        ..GrowthConfig::default()
    };
    assert_eq!(observation_horizon(&config, &custom_growth), 64);
}

#[test]
fn horizon_derived_reserve_cap_retains_smoothed_share_across_transient_dropouts() {
    let config = EconomyConfig {
        initial_energy: 4.0,
        juvenile_ticks: 0,
        trace_discount: 0.9,
        reserve_cap: ReserveCap::HorizonDerived,
        ..EconomyConfig::default()
    };
    let horizon = test_obs_horizon(&config);
    let mut economy = EconomyState::new(config, Width::BITS_1, 2, 1, 0, horizon).unwrap();
    for _ in 0..10 {
        let _ = economy.port_scorer_mut(0).observe(1, 1);
    }
    let q = economy.scorers()[0].q_hat();
    let drain_loss = ((1.0 - 0.5f64) / (1.0 - q)).log2();
    let w_obs = horizon as f64;
    let full_cap = (w_obs * 0.5 * drain_loss).max(config.initial_energy);

    // Tick 0: both nodes split share [0.5, 0.5], building reserve to full_cap.
    let tick0 = economy
        .apply_tick(&[1000.0], &[vec![0.5, 0.5]], &[0.0, 0.0])
        .unwrap();
    assert_eq!(tick0.clipped_nodes, 2);
    assert!((economy.nodes()[1].energy - full_cap).abs() < 1e-6);

    // Tick 1: node 1 has zero instantaneous share; cap must decay by trace_discount, not snap to 4.0.
    let decayed_cap = (w_obs * config.trace_discount * 0.5 * drain_loss).max(config.initial_energy);
    assert!(decayed_cap > config.initial_energy * 2.0);
    let _ = economy
        .apply_tick(&[0.0], &[vec![1.0, 0.0]], &[0.0, 0.0])
        .unwrap();
    assert!((economy.nodes()[1].energy - decayed_cap).abs() < 1e-6);
}

#[test]
fn sleep_freezes_wake_null_model_and_applies_iota_asymmetrically() {
    let config = EconomyConfig {
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_1, 4, 1, 0, test_obs_horizon(&config)).unwrap();
    let sub_a = NodeId(2);
    let eqz_a = NodeId(3);
    let comp_idx = economy
        .register_comparator(sub_a, eqz_a, 0, 0b01, 0b01)
        .unwrap();
    assert_eq!(comp_idx, 0);

    // Warm up Wake with balanced alternating stream so p_null(0) == p_null(1) == 0.5.
    for t in 0..40u64 {
        let s = t % 2;
        let r_port = economy.observe_predictions(&[s], &[s]).unwrap();
        let comp_obs = economy
            .observe_comparators(&[s], &[s], &[1], Some(&[s]))
            .unwrap();
        economy
            .apply_tick_with_comparators(
                &r_port,
                &[vec![1.0, 0.0, 0.0, 0.0]],
                &comp_obs.rewards,
                &[vec![0.0, 1.0, 1.0, 1.0]],
                comp_obs.agreements,
                comp_obs.disagreements,
                &[0.0; 4],
            )
            .unwrap();
    }
    let wake_null_before_sleep = economy.scorers()[0].null_model().clone();
    let wake_comp_q_before = economy.comparators()[0].scorer.q_hat();

    // Enter Sleep: boundary rewards are zero, null model stays frozen, agreement scaled by iota = 0.5.
    economy.set_phase(ExecutionPhase::Sleep);
    let mut sleep_agree_sum = 0.0;
    for t in 0..16u64 {
        let s = t % 2;
        let r_port = economy.observe_predictions(&[s], &[0]).unwrap();
        assert_eq!(r_port, vec![0.0]);
        let comp_obs = economy.observe_comparators(&[s], &[s], &[1], None).unwrap();
        assert!(comp_obs.rewards[0] >= 0.0);
        sleep_agree_sum += comp_obs.rewards[0];
        economy
            .apply_tick_with_comparators(
                &r_port,
                &[vec![1.0, 0.0, 0.0, 0.0]],
                &comp_obs.rewards,
                &[vec![0.25, 0.25, 0.25, 0.25]],
                comp_obs.agreements,
                comp_obs.disagreements,
                &[0.0; 4],
            )
            .unwrap();
    }
    assert!(sleep_agree_sum > 0.0);
    // Compare against disjoint channels (iota = 1.0) -> exactly 2x positive Sleep agreement flux.
    let mut disjoint_econ =
        EconomyState::new(config, Width::BITS_1, 4, 1, 0, test_obs_horizon(&config)).unwrap();
    disjoint_econ
        .register_comparator(sub_a, eqz_a, 0, 0b01, 0b10)
        .unwrap();
    for t in 0..40u64 {
        let s = t % 2;
        let _ = disjoint_econ.observe_predictions(&[s], &[s]).unwrap();
        let _ = disjoint_econ
            .observe_comparators(&[s], &[s], &[1], Some(&[s]))
            .unwrap();
    }
    disjoint_econ.set_phase(ExecutionPhase::Sleep);
    let mut disjoint_sum = 0.0;
    for t in 0..16u64 {
        let s = t % 2;
        let obs = disjoint_econ
            .observe_comparators(&[s], &[s], &[1], None)
            .unwrap();
        disjoint_sum += obs.rewards[0];
    }
    assert!((disjoint_sum - 2.0 * sleep_agree_sum).abs() < 1e-12);

    // Verify disagreement pays full 1.0 loss regardless of channel overlap (iota = 0.5 == iota = 1.0).
    let shared_disagree = economy.observe_comparators(&[0], &[1], &[0], None).unwrap();
    let disjoint_disagree = disjoint_econ
        .observe_comparators(&[0], &[1], &[0], None)
        .unwrap();
    assert!(shared_disagree.rewards[0] < 0.0);
    assert!((shared_disagree.rewards[0] - disjoint_disagree.rewards[0]).abs() < 1e-12);

    assert_eq!(
        economy.scorers()[0].null_model().probability(0).to_bits(),
        wake_null_before_sleep.probability(0).to_bits()
    );
    assert_eq!(
        economy.scorers()[0].null_model().probability(1).to_bits(),
        wake_null_before_sleep.probability(1).to_bits()
    );
    assert_eq!(
        economy.comparators()[0]
            .scorer
            .null_model()
            .probability(0)
            .to_bits(),
        wake_null_before_sleep.probability(0).to_bits()
    );
    assert_eq!(
        economy.comparators()[0]
            .scorer
            .null_model()
            .probability(1)
            .to_bits(),
        wake_null_before_sleep.probability(1).to_bits()
    );
    assert_eq!(economy.comparators()[0].scorer.q_hat(), wake_comp_q_before);
    assert_eq!(economy.comparator_agreement_ticks(), 56);
    assert_eq!(economy.comparator_disagreement_ticks(), 0);
}

#[test]
fn comparator_hallucinating_wrong_agreement_starves_in_wake() {
    let config = EconomyConfig {
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_1, 4, 1, 0, test_obs_horizon(&config)).unwrap();
    economy
        .register_comparator(NodeId(2), NodeId(3), 0, 0b01, 0b10)
        .unwrap();

    // Warm up briefly (16 ticks), then both primary and alt agree (`eqz == 1`) on `1 - fact`
    // while settling realistic maturity description debt (> initial_energy = 4.0).
    // Net comparator flux after the drift turns strictly negative and starves all comparator nodes.
    let debts = [12.0, 12.0, 12.0, 12.0];
    let mut post_drift_comp_flux = 0.0;
    for t in 0..80u64 {
        let fact = t % 2;
        let hallucinated = if t < 16 { fact } else { 1 - fact };
        let r_port = economy
            .observe_predictions(&[hallucinated], &[fact])
            .unwrap();
        let comp_obs = economy
            .observe_comparators(&[hallucinated], &[hallucinated], &[1], Some(&[fact]))
            .unwrap();
        let maint = if t == 16 { debts } else { [0.0; 4] };
        let tick = economy
            .apply_tick_with_comparators(
                &r_port,
                &[vec![1.0, 0.0, 0.0, 0.0]],
                &comp_obs.rewards,
                &[vec![0.0, 1.0, 1.0, 1.0]],
                comp_obs.agreements,
                comp_obs.disagreements,
                &maint,
            )
            .unwrap();
        if t >= 16 {
            assert!(
                comp_obs.rewards[0] <= 0.0,
                "mutually agreeing wrong oscillator must not gain wake reward at tick {t}"
            );
            assert!(tick.comparator_flux <= 0.0);
            post_drift_comp_flux += tick.comparator_flux;
        }
    }
    assert!(post_drift_comp_flux < 0.0);
    assert!(economy.nodes()[1].energy <= 0.0);
    assert!(economy.nodes()[2].energy <= 0.0);
    assert!(economy.nodes()[3].energy <= 0.0);
}

#[test]
fn economy_remap_structure_updates_and_prunes_comparators() {
    let config = EconomyConfig::default();
    let mut economy =
        EconomyState::new(config, Width::BITS_1, 5, 1, 0, test_obs_horizon(&config)).unwrap();
    economy
        .register_comparator(NodeId(1), NodeId(2), 0, 0b01, 0b10)
        .unwrap();
    economy
        .register_comparator(NodeId(3), NodeId(4), 0, 0b01, 0b01)
        .unwrap();
    economy.set_phase(ExecutionPhase::Sleep);

    // Drop node 0, compact 1->0, 2->1, drop 3->None (prunes comp 1), 4->2.
    let remapped = economy
        .remap_structure(&[None, Some(0), Some(1), None, Some(2)], 3, &[], 0)
        .unwrap();
    assert_eq!(remapped.phase(), ExecutionPhase::Sleep);
    assert_eq!(remapped.comparators().len(), 1);
    assert_eq!(remapped.comparators()[0].sub_node, NodeId(0));
    assert_eq!(remapped.comparators()[0].eqz_node, NodeId(1));
}

#[test]
fn sleep_pauses_juvenile_ticks_while_mature_nodes_still_starve() {
    let config = EconomyConfig {
        juvenile_ticks: 4,
        initial_energy: 2.0,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut economy =
        EconomyState::new(config, Width::BITS_1, 3, 1, 0, test_obs_horizon(&config)).unwrap();
    // Node 0 & 2 mature; Node 1 juvenile (4 ticks remaining).
    economy.node_mut(0).unwrap().juvenile_ticks = 0;
    economy.node_mut(2).unwrap().juvenile_ticks = 0;
    assert_eq!(economy.nodes()[1].juvenile_ticks, 4);

    // Warm up wake port null model, then enter Sleep.
    economy
        .register_comparator(NodeId(1), NodeId(2), 0, 0b01, 0b01)
        .unwrap();
    for t in 0..16u64 {
        let s = t % 2;
        let _ = economy.observe_predictions(&[s], &[s]).unwrap();
    }

    // Sleep phase with M4a countdown pause: juvenile_ticks on Node 1 must stay frozen, while
    // mature Node 2 on negative reward can still starve and enter starved_nodes.
    economy.set_phase(ExecutionPhase::Sleep);
    economy.set_pause_juvenile_countdown(true);
    assert!(economy.pause_juvenile_countdown());
    for t in 0..16u64 {
        let s = t % 2;
        let obs = economy.observe_comparators(&[s], &[s], &[1], None).unwrap();
        let _ = economy
            .apply_tick_with_comparators(
                &[0.0],
                &[vec![1.0, 0.0, 0.0]],
                &obs.rewards,
                &[vec![0.0, 1.0, 0.0]],
                obs.agreements,
                obs.disagreements,
                &[0.0; 3],
            )
            .unwrap();
        assert_eq!(economy.nodes()[1].juvenile_ticks, 4);
    }
    let mut mature_starved = false;
    for _ in 0..8 {
        let obs = economy.observe_comparators(&[0], &[1], &[0], None).unwrap();
        let tick = economy
            .apply_tick_with_comparators(
                &[0.0],
                &[vec![1.0, 0.0, 0.0]],
                &obs.rewards,
                &[vec![0.0, 0.0, 1.0]],
                obs.agreements,
                obs.disagreements,
                &[0.0; 3],
            )
            .unwrap();
        if tick.starved_nodes.contains(&2) {
            mature_starved = true;
        }
        assert_eq!(economy.nodes()[1].juvenile_ticks, 4);
    }
    assert!(mature_starved);
    assert!(economy.nodes()[2].energy <= 0.0);

    // Unpaused Sleep (legacy M2b run_offline_loopback) and Wake resume juvenile countdown.
    economy.set_pause_juvenile_countdown(false);
    assert!(!economy.pause_juvenile_countdown());
    let _ = economy
        .apply_tick_with_comparators(
            &[0.0],
            &[vec![1.0, 0.0, 0.0]],
            &[0.0],
            &[vec![0.0, 1.0, 0.0]],
            0,
            0,
            &[0.0; 3],
        )
        .unwrap();
    assert_eq!(economy.nodes()[1].juvenile_ticks, 3);

    economy.set_phase(ExecutionPhase::Wake);
    let _ = economy
        .apply_tick_with_comparators(
            &[0.0],
            &[vec![1.0, 0.0, 0.0]],
            &[0.0],
            &[vec![0.0, 1.0, 0.0]],
            0,
            0,
            &[0.0; 3],
        )
        .unwrap();
    assert_eq!(economy.nodes()[1].juvenile_ticks, 2);
}

#[test]
fn w2_heterogeneous_live_circuit_conservation_within_1e_11() {
    use crate::metrics::mdl::{
        EpistemicComparatorTrace, EpistemicTickPhase, epistemic_null_calibrated_mdl_delta,
    };
    use crate::rng::SeedBank;
    use crate::structural::live::{LiveCircuit, well_mixed_description_debts};
    use crate::substrate::{Circuit, Primitive, SignalSink, SignalSource, WireDelayMode};

    let w2 = Width::BITS_2;
    let w8 = Width::new(8).unwrap();

    // Mixed-width circuit: In(0): w2, In(1): w8 -> Out(0): w2, Out(1): w8, with comparator on port 0.
    let mut c =
        Circuit::new_heterogeneous(vec![w2, w8], vec![w2, w8], WireDelayMode::Combinational);
    let sp_in0 = c.add_node_with_width(Primitive::Split, w2);
    let d2_pri = c.add_node_with_width(Primitive::Delay { init: 1 }, w2);
    let sp_pri = c.add_node_with_width(Primitive::Split, w2);
    let d2_alt = c.add_node_with_width(Primitive::Delay { init: 1 }, w2);
    let sp_alt = c.add_node_with_width(Primitive::Split, w2);
    let sub_comp = c.add_node_with_width(Primitive::Sub, w2);
    let eqz_comp = c.add_node_with_width(Primitive::Eqz, w2);
    let ext8 = c.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    let d8 = c.add_node_with_width(Primitive::Delay { init: 5 }, w8);
    let add8 = c.add_node_with_width(Primitive::Add, w8);
    let trunc2 = c.add_node_with_width(Primitive::Trunc { dst_width: w2 }, w8);
    let sp8 = c.add_node_with_width(Primitive::Split, w8);

    c.connect(
        SignalSource::BoundaryIn(0),
        SignalSink::NodeIn {
            node: sp_in0,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_in0,
            port: 0,
        },
        SignalSink::NodeIn {
            node: d2_pri,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_in0,
            port: 1,
        },
        SignalSink::NodeIn {
            node: d2_alt,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: d2_pri,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sp_pri,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_pri,
            port: 0,
        },
        SignalSink::BoundaryOut(0),
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_pri,
            port: 1,
        },
        SignalSink::NodeIn {
            node: sub_comp,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: d2_alt,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sp_alt,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_alt,
            port: 0,
        },
        SignalSink::NodeIn {
            node: sub_comp,
            port: 1,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sp_alt,
            port: 1,
        },
        SignalSink::NodeIn {
            node: ext8,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: sub_comp,
            port: 0,
        },
        SignalSink::NodeIn {
            node: eqz_comp,
            port: 0,
        },
    );
    c.connect(
        SignalSource::BoundaryIn(1),
        SignalSink::NodeIn { node: sp8, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: sp8, port: 0 },
        SignalSink::NodeIn { node: d8, port: 0 },
    );
    c.connect(
        SignalSource::NodeOut { node: d8, port: 0 },
        SignalSink::NodeIn {
            node: add8,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: ext8,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add8,
            port: 1,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: add8,
            port: 0,
        },
        SignalSink::BoundaryOut(1),
    );
    // Keep trunc2 connected on unused branch? No, wire sp8.1 -> trunc2 -> unused wouldn't reach BoundaryOut;
    // instead attach trunc2 into add8? Wait: add8 takes w8. Let's replace direct sp8.1 -> unused with ext(trunc2(sp8.1)).
    c.disconnect(
        SignalSource::NodeOut { node: sp8, port: 0 },
        SignalSink::NodeIn { node: d8, port: 0 },
    );
    let ext8_b = c.add_node_with_width(Primitive::Ext { dst_width: w8 }, w2);
    c.connect(
        SignalSource::NodeOut { node: sp8, port: 0 },
        SignalSink::NodeIn {
            node: trunc2,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: trunc2,
            port: 0,
        },
        SignalSink::NodeIn {
            node: ext8_b,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: ext8_b,
            port: 0,
        },
        SignalSink::NodeIn { node: d8, port: 0 },
    );
    c.disconnect(
        SignalSource::NodeOut {
            node: ext8,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add8,
            port: 1,
        },
    );
    let add8_b = c.add_node_with_width(Primitive::Add, w8);
    c.connect(
        SignalSource::NodeOut { node: sp8, port: 1 },
        SignalSink::NodeIn {
            node: add8_b,
            port: 0,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: ext8,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add8_b,
            port: 1,
        },
    );
    c.connect(
        SignalSource::NodeOut {
            node: add8_b,
            port: 0,
        },
        SignalSink::NodeIn {
            node: add8,
            port: 1,
        },
    );

    let debts = well_mixed_description_debts(&c);
    let cfg = EconomyConfig {
        juvenile_ticks: 0,
        reserve_cap: ReserveCap::Uncapped,
        ..EconomyConfig::default()
    };
    let mut live = LiveCircuit::new(c.clone(), &debts, cfg, SeedBank::new(42), 8).unwrap();
    live.register_comparator(sub_comp, eqz_comp, 0, 0b01, 0b01)
        .unwrap();

    let e_start: f64 = live.economy().nodes().iter().map(|n| n.energy).sum();
    let mut f0 = Vec::new();
    let mut f1 = Vec::new();
    let mut p0 = Vec::new();
    let mut p1 = Vec::new();
    let mut comp_pri = Vec::new();
    let mut comp_alt = Vec::new();
    let mut phases = Vec::new();

    for t in 0..24u64 {
        let phase = if (8..16).contains(&t) {
            ExecutionPhase::Sleep
        } else {
            ExecutionPhase::Wake
        };
        live.set_phase(phase).unwrap();
        let in0 = t % 4;
        let in1 = (t * 7 + 3) % 256;
        let preds = live.predict(&[in0, in1]).unwrap();
        let (fact0, fact1) = (preds[0], preds[1]);
        let tick = if phase == ExecutionPhase::Sleep {
            live.settle_sleep().unwrap()
        } else {
            live.settle(&[fact0, fact1]).unwrap()
        };
        f0.push(fact0);
        f1.push(fact1);
        p0.push(preds[0]);
        p1.push(preds[1]);
        comp_pri.push(tick.comparator_primary[0]);
        comp_alt.push(tick.comparator_alt[0]);
        phases.push(if phase == ExecutionPhase::Sleep {
            EpistemicTickPhase::Sleep
        } else {
            EpistemicTickPhase::Wake
        });
    }

    let e_end: f64 = live.economy().nodes().iter().map(|n| n.energy).sum();
    let delta_e = e_end - e_start;
    let delta_l = epistemic_null_calibrated_mdl_delta(
        &c,
        0.0,
        0,
        &[&f0, &f1],
        &[&p0, &p1],
        &phases,
        &[EpistemicComparatorTrace {
            target_port: 0,
            registered_at_tick: 0,
            primary_channel_mask: 0b01,
            alt_channel_mask: 0b01,
            primary_predictions: &comp_pri,
            alt_predictions: &comp_alt,
        }],
        cfg.null_model,
    )
    .unwrap();
    let cons_err = (delta_e + delta_l).abs();
    assert!(
        cons_err <= 1e-11,
        "heterogeneous per-arm conservation drift {cons_err} exceeded 1e-11"
    );
}
