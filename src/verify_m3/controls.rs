//! Gates `G3.2`, `G3.3`, `G3.4`, `G3.5`: Injection excision, comparator preservation,
//! ablation controls, spontaneous free-rider resistance, and analytical `Split` pricing.

use super::*;

// ---------------------------------------------------------------------------
// G3.2, G3.3, G3.5(a): Injection excision, comparator preservation & ablation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(super) struct InjCaseResult {
    pub(super) settled: bool,
    pub(super) tph_non_autonomous_skipped: bool,
    pub(super) excised_within_w_obs: bool,
    pub(super) excised_within_3w_obs: bool,
    pub(super) collapsed: bool,
    pub(super) excise_dt: Option<u64>,
    pub(super) final_total_code_bits: f64,
    pub(super) primary_restored: bool,
    pub(super) comparator_preserved: bool,
    pub(super) post_excision_clean_mismatches: u64,
    pub(super) post_excision_kt_excess: f64,
    pub(super) post_excision_paired_kt_diff: f64,
    pub(super) post_inj_clean_mismatches: u64,
    pub(super) post_inj_kt_excess: f64,
    pub(super) post_inj_paired_kt_diff: f64,
    pub(super) cliff: CliffCountersSummary,
    pub(super) detail: Option<String>,
    pub(super) events: EventRun,
}

#[derive(Clone)]
pub(super) struct SettledSnapshot {
    pub(super) env: NoisyEnvironment<TierGenerator>,
    pub(super) oracle: M3BayesOracle,
    pub(super) tph_auto_probe: Option<(crate::substrate::CompiledCircuit, ScalarState)>,
    pub(super) learner: ArkheLearner,
    pub(super) budget: TickBudget,
    pub(super) clean: Vec<u64>,
    pub(super) obs: Vec<u64>,
    pub(super) settled: bool,
    pub(super) split_code_tax: bool,
    pub(super) w_obs: u64,
    pub(super) target_ch: usize,
    pub(super) pre_inj_primary_nodes: usize,
    pub(super) pre_inj_dead_nodes: usize,
    pub(super) pre_inj_primary_code_bits: f64,
    pub(super) pre_inj_total_code_bits: f64,
    pub(super) pre_inj_disagree_prunes: u64,
    pub(super) pre_inj_handoffs: u64,
    pub(super) pre_inj_rings: u64,
    pub(super) pre_driven: bool,
    pub(super) is_tph_autonomous: bool,
}

pub(super) fn step_settled_pair(
    env: &mut NoisyEnvironment<TierGenerator>,
    tph_probe: &mut Option<(crate::substrate::CompiledCircuit, ScalarState)>,
    clean_buf: &mut [u64],
    obs_buf: &mut [u64],
) {
    if let Some((compiled, state)) = tph_probe.as_mut() {
        state
            .step(compiled, &[0], clean_buf)
            .expect("tph clean step");
        obs_buf[0] = clean_buf[0];
    } else {
        env.step_frame(clean_buf, obs_buf);
    }
}

pub(super) fn settle_injection_snapshot(
    task: &TaskSpec,
    wire_delay: WireDelayMode,
    epsilon: f64,
    excision_mode: ExcisionMode,
    split_code_tax: bool,
    seed: u64,
) -> SettledSnapshot {
    let econ_cfg = EconomyConfig {
        split_code_tax,
        ..EconomyConfig::default()
    };
    let growth_cfg = GrowthConfig {
        excision_mode,
        ..GrowthConfig::default()
    };
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;
    let gen_cfg = match wire_delay {
        WireDelayMode::Combinational => &task.comb_cfg,
        WireDelayMode::TicksPerHop => task.tph_cfg.as_ref().unwrap_or(&task.comb_cfg),
    };
    let noise = build_noise(epsilon, &task.noise_channels);
    let sb = SeedBank::new(seed);
    let generator = gen_cfg.build(task.width).expect("valid M3 task");
    let channels = usize::from(generator.channels());
    let target_ch = usize::from(task.target_port);

    let mut env = NoisyEnvironment::new(generator, noise, sb).expect("valid env");
    let mut oracle = M3BayesOracle::from_task(task, gen_cfg, channels);
    let mut tph_auto_probe: Option<(crate::substrate::CompiledCircuit, ScalarState)> = None;
    let mut learner = if wire_delay == WireDelayMode::TicksPerHop && task.is_autonomous_t1 {
        let motif = task
            .tph_ring_motif
            .expect("autonomous T1 task must define tph_ring_motif");
        let base_ed = build_autonomous_ring_tph_editable(task.width, motif, econ_cfg, &growth_cfg);
        let probe_compiled = base_ed.compiled().clone();
        let mut probe_state = ScalarState::new(&probe_compiled);
        probe_state
            .set_registers(&probe_compiled, base_ed.state().registers())
            .expect("set probe registers");
        tph_auto_probe = Some((probe_compiled, probe_state));
        ArkheLearner::from_editable(base_ed, growth_cfg, sb).expect("valid tph ring learner")
    } else if task.is_multiview && wire_delay == WireDelayMode::TicksPerHop {
        let base_ed = build_causal_split_tph_editable(task.width, econ_cfg, &growth_cfg);
        ArkheLearner::from_editable(base_ed, growth_cfg, sb).expect("valid tph split learner")
    } else {
        ArkheLearner::new_with_config(
            task.width,
            channels as u16,
            wire_delay,
            econ_cfg,
            growth_cfg,
            sb,
        )
        .expect("valid learner")
    };
    let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(
        M3_INJECTION_TICK_BUDGET,
    ));
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];

    let mut settled = false;
    if tph_auto_probe.is_some() {
        for _ in 0..w_obs {
            step_settled_pair(&mut env, &mut tph_auto_probe, &mut clean, &mut obs);
            let _ = learner.predict(&mut budget);
            learner.observe(&obs, &mut budget);
            oracle.observe(&obs);
        }
        settled = true;
    } else if epsilon == 0.0 {
        let mut last_sig = target_cone_signature(
            learner.editable().circuit(),
            learner.editable().economy(),
            task.target_port,
        );
        let mut cached_sig_epoch = learner.editable().structure_epoch();
        let mut cached_sig_comps = learner.editable().economy().comparators().len();
        let mut cached_driven = port_is_driven(learner.editable().circuit(), task.target_port);
        let mut last_sig_change_tick = 0u64;
        let mut clean_window: VecDeque<bool> = VecDeque::with_capacity(w_obs as usize);
        for t in 0..M3_MAX_SETTLE_TICKS {
            step_settled_pair(&mut env, &mut tph_auto_probe, &mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            let is_clean_match = task.width.normalize(pred[target_ch]) == clean[target_ch];
            if clean_window.len() == w_obs as usize {
                clean_window.pop_front();
            }
            clean_window.push_back(is_clean_match);
            learner.observe(&obs, &mut budget);
            oracle.observe(&obs);

            let epoch_now = learner.editable().structure_epoch();
            let comps_now = learner.editable().economy().comparators().len();
            if epoch_now != cached_sig_epoch || comps_now != cached_sig_comps {
                cached_sig_epoch = epoch_now;
                cached_sig_comps = comps_now;
                cached_driven = port_is_driven(learner.editable().circuit(), task.target_port);
                let curr_sig = target_cone_signature(
                    learner.editable().circuit(),
                    learner.editable().economy(),
                    task.target_port,
                );
                if curr_sig != last_sig {
                    last_sig = curr_sig;
                    last_sig_change_tick = t + 1;
                }
            }
            let stable_ticks = (t + 1).saturating_sub(last_sig_change_tick);
            let all_mature = learner
                .editable()
                .economy()
                .nodes()
                .iter()
                .all(|n| n.juvenile_ticks == 0)
                || target_cone_all_mature(
                    learner.editable().circuit(),
                    learner.editable().economy(),
                    task.target_port,
                );
            let driven = cached_driven;
            let comp_ok = !task.is_multiview || learner.active_comparator_count() >= 1;
            let window_matches = clean_window.iter().filter(|&&ok| ok).count();
            if t + 1 >= w_obs
                && stable_ticks >= w_obs
                && all_mature
                && driven
                && comp_ok
                && clean_window.len() == w_obs as usize
                && window_matches == w_obs as usize
            {
                settled = true;
                break;
            }
        }
    } else {
        let mut last_sig = target_cone_signature(
            learner.editable().circuit(),
            learner.editable().economy(),
            task.target_port,
        );
        let mut cached_sig_epoch = learner.editable().structure_epoch();
        let mut cached_sig_comps = learner.editable().economy().comparators().len();
        let mut cached_driven = port_is_driven(learner.editable().circuit(), task.target_port);
        let mut last_sig_change_tick = 0u64;
        let mut clean_window: VecDeque<bool> = VecDeque::with_capacity(w_obs as usize);
        let mut locked = false;
        for t in 0..M3_MAX_SETTLE_TICKS {
            step_settled_pair(&mut env, &mut tph_auto_probe, &mut clean, &mut obs);
            let pred = learner.predict(&mut budget);
            let is_clean_match = task.width.normalize(pred[target_ch]) == clean[target_ch];
            if clean_window.len() == w_obs as usize {
                clean_window.pop_front();
            }
            clean_window.push_back(is_clean_match);
            learner.observe(&clean, &mut budget);
            oracle.observe(&clean);

            let epoch_now = learner.editable().structure_epoch();
            let comps_now = learner.editable().economy().comparators().len();
            if epoch_now != cached_sig_epoch || comps_now != cached_sig_comps {
                cached_sig_epoch = epoch_now;
                cached_sig_comps = comps_now;
                cached_driven = port_is_driven(learner.editable().circuit(), task.target_port);
                let curr_sig = target_cone_signature(
                    learner.editable().circuit(),
                    learner.editable().economy(),
                    task.target_port,
                );
                if curr_sig != last_sig {
                    last_sig = curr_sig;
                    last_sig_change_tick = t + 1;
                }
            }
            let stable_ticks = (t + 1).saturating_sub(last_sig_change_tick);
            let all_mature = learner
                .editable()
                .economy()
                .nodes()
                .iter()
                .all(|n| n.juvenile_ticks == 0)
                || target_cone_all_mature(
                    learner.editable().circuit(),
                    learner.editable().economy(),
                    task.target_port,
                );
            let driven = cached_driven;
            let comp_ok = !task.is_multiview || learner.active_comparator_count() >= 1;
            let window_matches = clean_window.iter().filter(|&&ok| ok).count();
            if t + 1 >= w_obs
                && stable_ticks >= w_obs
                && all_mature
                && driven
                && comp_ok
                && clean_window.len() == w_obs as usize
                && window_matches == w_obs as usize
            {
                locked = true;
                break;
            }
        }
        if locked {
            for _ in 0..w_obs {
                step_settled_pair(&mut env, &mut tph_auto_probe, &mut clean, &mut obs);
                let _ = learner.predict(&mut budget);
                learner.observe(&obs, &mut budget);
                oracle.observe(&obs);
            }
            settled = true;
        }
    }

    let pre_circuit = learner.editable().circuit();
    let pre_econ = learner.editable().economy();
    let (pre_inj_primary_nodes, pre_inj_dead_nodes, pre_inj_primary_code_bits) =
        target_primary_and_dead_counts(pre_circuit, pre_econ, task.target_port, split_code_tax);
    let pre_inj_total_code_bits = circuit_code_bits_with_tax(pre_circuit, 0, split_code_tax);
    let pre_inj_disagree_prunes = learner.disagreement_prune_events();
    let pre_inj_handoffs = learner.driver_handoff_events();
    let pre_inj_rings = learner.ring_closure_events();
    let pre_driven = port_is_driven(pre_circuit, task.target_port);
    let is_tph_autonomous = pre_circuit
        .edges()
        .iter()
        .find(|e| e.dst == SignalSink::BoundaryOut(task.target_port))
        .map(|e| e.src)
        .is_some_and(|src| {
            cone_channel_mask(pre_circuit, src) == 0 && source_has_cycle(pre_circuit, src)
        });

    SettledSnapshot {
        env,
        oracle,
        tph_auto_probe,
        learner,
        budget,
        clean,
        obs,
        settled,
        split_code_tax,
        w_obs,
        target_ch,
        pre_inj_primary_nodes,
        pre_inj_dead_nodes,
        pre_inj_primary_code_bits,
        pre_inj_total_code_bits,
        pre_inj_disagree_prunes,
        pre_inj_handoffs,
        pre_inj_rings,
        pre_driven,
        is_tph_autonomous,
    }
}

/// Extends an already-settled clean Combinational `SettledSnapshot` (`0..t_lock`) with its
/// post-lock `W_obs` noisy phase (`eps > 0.0`), fast-forwarding only the cheap noise RNG stream.
pub(super) fn settle_noisy_from_clean_prefix(
    clean_snap: &SettledSnapshot,
    task: &TaskSpec,
    epsilon: f64,
    seed: u64,
) -> SettledSnapshot {
    if !clean_snap.settled {
        return settle_injection_snapshot(
            task,
            WireDelayMode::Combinational,
            epsilon,
            ExcisionMode::VerifiedLocalExcision,
            clean_snap.split_code_tax,
            seed,
        );
    }

    let mut snap = clean_snap.clone();
    let generator = task.comb_cfg.build(task.width).expect("valid M3 task");
    let noise = build_noise(epsilon, &task.noise_channels);
    let mut noisy_env =
        NoisyEnvironment::new(generator, noise, SeedBank::new(seed)).expect("valid noisy env");
    let prefix_ticks = clean_snap.env.tick();
    let mut tmp_clean = vec![0u64; snap.clean.len()];
    let mut tmp_obs = vec![0u64; snap.obs.len()];
    for _ in 0..prefix_ticks {
        noisy_env.step_frame(&mut tmp_clean, &mut tmp_obs);
    }
    snap.env = noisy_env;

    for _ in 0..snap.w_obs {
        step_settled_pair(
            &mut snap.env,
            &mut snap.tph_auto_probe,
            &mut snap.clean,
            &mut snap.obs,
        );
        let _ = snap.learner.predict(&mut snap.budget);
        snap.learner.observe(&snap.obs, &mut snap.budget);
        snap.oracle.observe(&snap.obs);
    }

    let pre_circuit = snap.learner.editable().circuit();
    let pre_econ = snap.learner.editable().economy();
    let (pre_inj_primary_nodes, pre_inj_dead_nodes, pre_inj_primary_code_bits) =
        target_primary_and_dead_counts(
            pre_circuit,
            pre_econ,
            task.target_port,
            snap.split_code_tax,
        );
    snap.pre_inj_primary_nodes = pre_inj_primary_nodes;
    snap.pre_inj_dead_nodes = pre_inj_dead_nodes;
    snap.pre_inj_primary_code_bits = pre_inj_primary_code_bits;
    snap.pre_inj_total_code_bits = circuit_code_bits_with_tax(pre_circuit, 0, snap.split_code_tax);
    snap.pre_inj_disagree_prunes = snap.learner.disagreement_prune_events();
    snap.pre_inj_handoffs = snap.learner.driver_handoff_events();
    snap.pre_inj_rings = snap.learner.ring_closure_events();
    snap.pre_driven = port_is_driven(pre_circuit, task.target_port);
    snap.is_tph_autonomous = pre_circuit
        .edges()
        .iter()
        .find(|e| e.dst == SignalSink::BoundaryOut(task.target_port))
        .map(|e| e.src)
        .is_some_and(|src| {
            cone_channel_mask(pre_circuit, src) == 0 && source_has_cycle(pre_circuit, src)
        });
    snap
}

pub(super) fn run_detour_from_settled(
    mut snap: SettledSnapshot,
    task: &TaskSpec,
    wire_delay: WireDelayMode,
    injection_mode: InjectionMode,
    detour_class: DetourClass,
) -> InjCaseResult {
    if !snap.settled {
        let tel = snap.learner.telemetry();
        return InjCaseResult {
            settled: false,
            tph_non_autonomous_skipped: false,
            excised_within_w_obs: false,
            excised_within_3w_obs: false,
            collapsed: false,
            excise_dt: None,
            final_total_code_bits: snap.pre_inj_total_code_bits,
            primary_restored: false,
            comparator_preserved: false,
            post_excision_clean_mismatches: 0,
            post_excision_kt_excess: 0.0,
            post_excision_paired_kt_diff: 0.0,
            post_inj_clean_mismatches: 0,
            post_inj_kt_excess: 0.0,
            post_inj_paired_kt_diff: 0.0,
            cliff: CliffCountersSummary::from(&tel),
            events: EventRun::of(&snap.learner, || generator_periods(snap.env.generator())),
            detail: Some("did not settle within MAX_SETTLE_TICKS".to_owned()),
        };
    }

    if wire_delay == WireDelayMode::TicksPerHop
        && detour_class.tph_series_hop_delta() > 0
        && !snap.is_tph_autonomous
    {
        let tel = snap.learner.telemetry();
        return InjCaseResult {
            settled: true,
            tph_non_autonomous_skipped: true,
            excised_within_w_obs: false,
            excised_within_3w_obs: false,
            collapsed: false,
            excise_dt: None,
            final_total_code_bits: snap.pre_inj_total_code_bits,
            primary_restored: true,
            comparator_preserved: true,
            post_excision_clean_mismatches: 0,
            post_excision_kt_excess: 0.0,
            post_excision_paired_kt_diff: 0.0,
            post_inj_clean_mismatches: 0,
            post_inj_kt_excess: 0.0,
            post_inj_paired_kt_diff: 0.0,
            cliff: CliffCountersSummary::from(&tel),
            events: EventRun::of(&snap.learner, || generator_periods(snap.env.generator())),
            detail: None,
        };
    }

    let edit = build_detour_edit(snap.learner.editable(), task.target_port, detour_class)
        .expect("build_detour_edit succeeds on settled circuit");
    edit.apply_to_learner(&mut snap.learner, injection_mode)
        .expect("apply detour edit");

    let post_horizon = 4 * snap.w_obs;
    let is_multiview_oracle = matches!(snap.oracle.mode, M3OracleMode::MultiView { .. });
    let mut post_inj_clean_mismatches = 0u64;
    let mut post_inj_obs_mismatches = 0u64;
    let mut post_inj_oracle_obs_mismatches = 0u64;
    let mut post_inj_oracle_v1_obs_mismatches = 0u64;
    let mut post_excision_clean_mismatches = 0u64;
    let mut post_excision_obs_mismatches = 0u64;
    let mut post_excision_oracle_obs_mismatches = 0u64;
    let mut post_excision_oracle_v1_obs_mismatches = 0u64;
    let mut post_excision_ticks = 0u64;
    let mut collapsed = false;
    let mut excise_dt: Option<u64> = None;
    let mut cached_epoch = u64::MAX;
    let mut cached_comp_len = usize::MAX;
    let mut cached_juv_zero = usize::MAX;
    let mut curr_driven = snap.pre_driven;
    let mut curr_pri = snap.pre_inj_primary_nodes;
    let mut curr_dead = snap.pre_inj_dead_nodes;
    let mut curr_pri_bits = snap.pre_inj_primary_code_bits;

    for dt in 1..=post_horizon {
        step_settled_pair(
            &mut snap.env,
            &mut snap.tph_auto_probe,
            &mut snap.clean,
            &mut snap.obs,
        );
        let (oracle_v0_pred, oracle_v1_pred) = snap.oracle.predict_target_views(&snap.clean);
        let pred = snap.learner.predict(&mut snap.budget);
        let p_norm = task.width.normalize(pred[snap.target_ch]);
        let truth_obs = snap.obs[snap.target_ch];
        let clean_mis = u64::from(p_norm != snap.clean[snap.target_ch]);
        let obs_mis = u64::from(p_norm != truth_obs);
        let oracle_v0_obs_mis = u64::from(oracle_v0_pred != truth_obs);
        let oracle_v1_obs_mis = oracle_v1_pred.map_or(0, |p1| u64::from(p1 != truth_obs));
        post_inj_clean_mismatches += clean_mis;
        post_inj_obs_mismatches += obs_mis;
        post_inj_oracle_obs_mismatches += oracle_v0_obs_mis;
        post_inj_oracle_v1_obs_mismatches += oracle_v1_obs_mis;
        if excise_dt.is_some() {
            post_excision_ticks += 1;
            post_excision_clean_mismatches += clean_mis;
            post_excision_obs_mismatches += obs_mis;
            post_excision_oracle_obs_mismatches += oracle_v0_obs_mis;
            post_excision_oracle_v1_obs_mismatches += oracle_v1_obs_mis;
        }
        snap.learner.observe(&snap.obs, &mut snap.budget);
        snap.oracle.observe(&snap.obs);

        let epoch_now = snap.learner.editable().structure_epoch();
        let e_now = snap.learner.editable().economy();
        let comp_len_now = e_now.comparators().len();
        let juv_zero_now = e_now
            .nodes()
            .iter()
            .filter(|n| n.juvenile_ticks == 0)
            .count();
        if epoch_now != cached_epoch
            || comp_len_now != cached_comp_len
            || juv_zero_now != cached_juv_zero
        {
            let c_now = snap.learner.editable().circuit();
            curr_driven = port_is_driven(c_now, task.target_port);
            (curr_pri, curr_dead, curr_pri_bits) =
                target_primary_and_dead_counts(c_now, e_now, task.target_port, snap.split_code_tax);
            cached_epoch = epoch_now;
            cached_comp_len = comp_len_now;
            cached_juv_zero = juv_zero_now;
        }
        let endogenous_primary_swap = snap.learner.driver_handoff_events() > snap.pre_inj_handoffs
            || snap.learner.ring_closure_events() > snap.pre_inj_rings;
        let size_and_mdl_restored = curr_pri <= snap.pre_inj_primary_nodes
            && curr_pri_bits <= snap.pre_inj_primary_code_bits + 1e-9;
        let iso_mdl_improved = curr_pri <= snap.pre_inj_primary_nodes
            && curr_pri_bits + 1e-9 < snap.pre_inj_primary_code_bits;
        let restored_now = curr_dead <= snap.pre_inj_dead_nodes
            && ((snap.learner.surviving_injected_detour_nodes() == 0
                && (size_and_mdl_restored || endogenous_primary_swap))
                || iso_mdl_improved);

        if (snap.pre_driven && !curr_driven) || (snap.pre_inj_primary_nodes > 0 && curr_pri == 0) {
            collapsed = true;
        }
        if !collapsed
            && excise_dt.is_none()
            && restored_now
            && (!snap.pre_driven
                || (curr_driven && (snap.pre_inj_primary_nodes == 0 || curr_pri > 0)))
        {
            excise_dt = Some(dt);
        }
    }

    let final_circuit = snap.learner.editable().circuit();
    let final_econ = snap.learner.editable().economy();
    let (final_primary_nodes, final_dead_nodes, final_primary_code_bits) =
        target_primary_and_dead_counts(
            final_circuit,
            final_econ,
            task.target_port,
            snap.split_code_tax,
        );
    let final_total_code_bits = circuit_code_bits_with_tax(final_circuit, 0, snap.split_code_tax);
    let endogenous_primary_swap = snap.learner.driver_handoff_events() > snap.pre_inj_handoffs
        || snap.learner.ring_closure_events() > snap.pre_inj_rings;
    let final_size_and_mdl_restored = final_primary_nodes <= snap.pre_inj_primary_nodes
        && final_primary_code_bits <= snap.pre_inj_primary_code_bits + 1e-9;
    let final_iso_mdl_improved = final_primary_nodes <= snap.pre_inj_primary_nodes
        && final_primary_code_bits + 1e-9 < snap.pre_inj_primary_code_bits;
    let primary_restored = final_dead_nodes <= snap.pre_inj_dead_nodes
        && ((snap.learner.surviving_injected_detour_nodes() == 0
            && (final_size_and_mdl_restored || endogenous_primary_swap))
            || final_iso_mdl_improved);

    let excised_by_end = !collapsed && primary_restored && excise_dt.is_some();
    let excised_within_w_obs = excised_by_end && excise_dt.is_some_and(|dt| dt <= snap.w_obs);
    let excised_within_3w_obs = excised_by_end && excise_dt.is_some_and(|dt| dt <= 3 * snap.w_obs);

    let (post_inj_kt_excess, post_inj_paired_kt_diff) = paired_oracle_kt_diff(
        task.width,
        post_horizon,
        post_inj_obs_mismatches,
        post_inj_oracle_obs_mismatches,
        is_multiview_oracle.then_some(post_inj_oracle_v1_obs_mismatches),
    );
    let (post_excision_kt_excess, post_excision_paired_kt_diff) = paired_oracle_kt_diff(
        task.width,
        post_excision_ticks,
        post_excision_obs_mismatches,
        post_excision_oracle_obs_mismatches,
        is_multiview_oracle.then_some(post_excision_oracle_v1_obs_mismatches),
    );

    let tel = snap.learner.telemetry();
    let comparator_preserved = !task.is_multiview
        || (tel.active_comparator_count >= 1
            && tel.disagreement_prune_events == snap.pre_inj_disagree_prunes);

    let detail = if !excised_by_end || collapsed || !comparator_preserved {
        Some(format!(
            "excise_dt={excise_dt:?}, collapsed={collapsed}, pri=({final_primary_nodes}/{}), bits=({final_primary_code_bits:.2}/{:.2}), comp_ok={comparator_preserved}, post_exc_clean_mis={post_excision_clean_mismatches}, post_exc_kt={post_excision_kt_excess:.5}, paired_kt_diff={post_excision_paired_kt_diff:.5}",
            snap.pre_inj_primary_nodes, snap.pre_inj_primary_code_bits
        ))
    } else {
        None
    };

    InjCaseResult {
        settled: true,
        tph_non_autonomous_skipped: false,
        excised_within_w_obs,
        excised_within_3w_obs,
        collapsed,
        excise_dt,
        final_total_code_bits,
        primary_restored,
        comparator_preserved,
        post_excision_clean_mismatches,
        post_excision_kt_excess,
        post_excision_paired_kt_diff,
        post_inj_clean_mismatches,
        post_inj_kt_excess,
        post_inj_paired_kt_diff,
        cliff: CliffCountersSummary::from(&tel),
        events: EventRun::of(&snap.learner, || generator_periods(snap.env.generator())),
        detail,
    }
}

pub(super) fn paired_oracle_kt_diff(
    width: Width,
    ticks: u64,
    learner_mis: u64,
    oracle_v0_mis: u64,
    oracle_v1_mis: Option<u64>,
) -> (f64, f64) {
    if ticks == 0 {
        return (f64::INFINITY, f64::INFINITY);
    }
    let l_kt = facts_code_bits(width, ticks, learner_mis) / (ticks as f64);
    let o_kt_v0 = facts_code_bits(width, ticks, oracle_v0_mis) / (ticks as f64);
    let paired_diff = if let Some(v1_mis) = oracle_v1_mis {
        let o_kt_v1 = facts_code_bits(width, ticks, v1_mis) / (ticks as f64);
        let view_regret = o_kt_v0.max(o_kt_v1);
        l_kt - view_regret
    } else {
        (l_kt - o_kt_v0).abs()
    };
    (l_kt, paired_diff)
}

/// `G3.4` primary-cone node set for `port_idx`, excluding a `Primitive::Split` node iff it is
/// genuinely shared across multiple ports (`DR #66d`: distinct live downstream output branches reach
/// `BoundaryOut(port_idx)` and an active output/target belonging to some port `q != port_idx`).
pub(super) fn g34_primary_cone_nodes(
    circuit: &Circuit,
    economy: &EconomyState,
    port_idx: u16,
) -> BTreeSet<NodeId> {
    let mut cone = primary_cone_nodes_without_comparator_taps(circuit, economy, port_idx);
    let n = circuit.node_count();
    if n == 0
        || !cone
            .iter()
            .any(|&nid| circuit.nodes()[nid.index()] == Primitive::Split)
    {
        return cone;
    }

    let mut rev_adj: Vec<Vec<NodeId>> = vec![Vec::new(); n];
    let mut out_edges: Vec<Vec<SignalSink>> = vec![Vec::new(); n];
    let mut reaches_target = vec![false; n];
    let mut reaches_other = vec![false; n];
    let mut target_stack = Vec::new();
    let mut other_stack = Vec::new();

    for edge in circuit.edges() {
        if let SignalSource::NodeOut { node: src, .. } = edge.src {
            out_edges[src.index()].push(edge.dst);
            match edge.dst {
                SignalSink::NodeIn { node: dst, .. } => {
                    rev_adj[dst.index()].push(src);
                }
                SignalSink::BoundaryOut(out_p) => {
                    let (seen, stack) = if out_p == port_idx {
                        (&mut reaches_target[src.index()], &mut target_stack)
                    } else {
                        (&mut reaches_other[src.index()], &mut other_stack)
                    };
                    if !*seen {
                        *seen = true;
                        stack.push(src);
                    }
                }
            }
        }
    }
    for comp in economy.comparators() {
        if comp.target_port != port_idx {
            for root in [comp.sub_node, comp.eqz_node] {
                if !reaches_other[root.index()] {
                    reaches_other[root.index()] = true;
                    other_stack.push(root);
                }
            }
        }
    }

    let propagate_reach = |reaches: &mut [bool], mut stack: Vec<NodeId>| {
        while let Some(node) = stack.pop() {
            for &src in &rev_adj[node.index()] {
                if !reaches[src.index()] {
                    reaches[src.index()] = true;
                    stack.push(src);
                }
            }
        }
    };
    propagate_reach(&mut reaches_target, target_stack);
    propagate_reach(&mut reaches_other, other_stack);

    cone.retain(|&nid| {
        if circuit.nodes()[nid.index()] != Primitive::Split {
            return true;
        }
        let branches = &out_edges[nid.index()];
        let edge_to_target = |dst: &SignalSink| match *dst {
            SignalSink::BoundaryOut(p) => p == port_idx,
            SignalSink::NodeIn { node, .. } => reaches_target[node.index()],
        };
        let edge_to_other = |dst: &SignalSink| match *dst {
            SignalSink::BoundaryOut(p) => p != port_idx,
            SignalSink::NodeIn { node, .. } => reaches_other[node.index()],
        };
        !branches.iter().enumerate().any(|(i, bi)| {
            edge_to_target(bi)
                && branches
                    .iter()
                    .enumerate()
                    .any(|(j, bj)| i != j && edge_to_other(bj))
        })
    });
    cone
}

// ---------------------------------------------------------------------------
// G3.4 & G3.5(b): Spontaneous long-horizon discipline & SPLIT-tax ablation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub(super) struct SpontCaseResult {
    pub(super) locked: bool,
    pub(super) t_lock: Option<u64>,
    pub(super) t_settle: u64,
    pub(super) n_primary_at_settle: usize,
    pub(super) n_primary_2000: usize,
    pub(super) n_primary_8000: usize,
    pub(super) max_comp_per_port_8000: usize,
    pub(super) final_split_count: usize,
    pub(super) final_code_bits: f64,
    pub(super) analytical_split_tax_delta: Option<f64>,
    pub(super) clean_locked_8000: bool,
    pub(super) cliff: CliffCountersSummary,
    pub(super) events: EventRun,
}

pub(super) fn analytical_split_tax_delta_for_circuit(circuit: &Circuit) -> Option<f64> {
    let split_nodes = circuit
        .nodes()
        .iter()
        .filter(|&&p| p == Primitive::Split)
        .count();
    if split_nodes == 0 {
        return None;
    }
    let port1_edges = circuit
        .edges()
        .iter()
        .filter(|e| {
            matches!(e.src, SignalSource::NodeOut { node, port: 1 } if circuit.nodes()[node.index()] == Primitive::Split)
        })
        .count();
    if port1_edges == 0 {
        return None;
    }
    let with_tax = circuit_code_bits_with_tax(circuit, 0, true);
    let without_tax = circuit_code_bits_with_tax(circuit, 0, false);
    Some(with_tax - without_tax)
}

pub(super) fn run_spontaneous_case(
    spec: &SpontaneousSpec,
    split_code_tax: bool,
    seed: u64,
) -> SpontCaseResult {
    let econ_cfg = EconomyConfig {
        split_code_tax,
        ..EconomyConfig::default()
    };
    let growth_cfg = GrowthConfig::default();
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;
    let noise = build_noise(spec.epsilon, &spec.noise_channels);
    let sb = SeedBank::new(seed);
    let generator = spec
        .gen_cfg
        .build(spec.width)
        .expect("valid spontaneous generator");
    let channels = usize::from(generator.channels());
    let target_ch = usize::from(spec.target_port);

    let mut env = NoisyEnvironment::new(generator, noise, sb).expect("valid env");
    let mut learner =
        if spec.wire_delay == WireDelayMode::TicksPerHop && spec.tier == "T2_MultiViewCoupled" {
            let base_ed = build_causal_split_tph_editable(spec.width, econ_cfg, &growth_cfg);
            ArkheLearner::from_editable(base_ed, growth_cfg, sb).expect("valid tph split learner")
        } else {
            ArkheLearner::new_with_config(
                spec.width,
                channels as u16,
                spec.wire_delay,
                econ_cfg,
                growth_cfg,
                sb,
            )
            .expect("valid learner")
        };
    let mut budget = TickBudget::new(crate::harness::study::scaled_tick_total(
        M3_SPONTANEOUS_BUDGET_T8000,
    ));
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];

    let is_noisy_constant =
        matches!(spec.gen_cfg, GeneratorConfig::T1_Constant { .. }) && spec.epsilon > 0.0;
    let mut clean_window: VecDeque<bool> = VecDeque::with_capacity(w_obs as usize);
    let mut last_sig = target_cone_signature_without_comparator_taps(
        learner.editable().circuit(),
        learner.editable().economy(),
        spec.target_port,
    );
    let mut cached_sig_epoch = learner.editable().structure_epoch();
    let mut cached_sig_comps = learner.editable().economy().comparators().len();
    let mut last_sig_change_tick = 0u64;
    let mut t_lock: Option<u64> = None;
    let mut raw_t_settle: Option<u64> = None;
    let mut n_primary_at_settle: Option<usize> = None;
    let mut n_primary_2000 = 0usize;
    let mut tail_clean_mis_8000 = 0u64;

    for t in 0..M3_SPONTANEOUS_T8000 {
        env.step_frame(&mut clean, &mut obs);
        let pred = learner.predict(&mut budget);
        let p_norm = spec.width.normalize(pred[target_ch]);
        let clean_ok = p_norm == clean[target_ch];
        if clean_window.len() == w_obs as usize {
            clean_window.pop_front();
        }
        clean_window.push_back(clean_ok);
        if t + w_obs >= M3_SPONTANEOUS_T8000 && !clean_ok {
            tail_clean_mis_8000 += 1;
        }
        learner.observe(&obs, &mut budget);

        let epoch_now = learner.editable().structure_epoch();
        let comps_now = learner.editable().economy().comparators().len();
        if epoch_now != cached_sig_epoch || comps_now != cached_sig_comps {
            cached_sig_epoch = epoch_now;
            cached_sig_comps = comps_now;
            let curr_sig = target_cone_signature_without_comparator_taps(
                learner.editable().circuit(),
                learner.editable().economy(),
                spec.target_port,
            );
            if curr_sig != last_sig {
                last_sig = curr_sig;
                last_sig_change_tick = t + 1;
            }
        }
        if raw_t_settle.is_none() && learner.is_developmental_settled() {
            raw_t_settle = Some(t + 1);
            if t < M3_SPONTANEOUS_T2000 {
                n_primary_at_settle = Some(
                    g34_primary_cone_nodes(
                        learner.editable().circuit(),
                        learner.editable().economy(),
                        spec.target_port,
                    )
                    .len(),
                );
            }
        }
        if t_lock.is_none() && t + 1 >= w_obs {
            let all_mature = learner
                .editable()
                .economy()
                .nodes()
                .iter()
                .all(|n| n.juvenile_ticks == 0)
                || target_cone_all_mature(
                    learner.editable().circuit(),
                    learner.editable().economy(),
                    spec.target_port,
                );
            let stable_ticks = (t + 1).saturating_sub(last_sig_change_tick);
            let matches = clean_window.iter().filter(|&&ok| ok).count();
            let is_locked = if is_noisy_constant {
                stable_ticks >= w_obs
                    && all_mature
                    && learner.editable().circuit().node_count() == 0
            } else if spec.epsilon == 0.0 {
                clean_window.len() == w_obs as usize && matches == w_obs as usize && all_mature
            } else {
                stable_ticks >= w_obs && all_mature && (matches as f64) / (w_obs as f64) >= 0.80
            };
            if is_locked {
                t_lock = Some(t + 1);
            }
        }
        if t + 1 == M3_SPONTANEOUS_T2000 {
            n_primary_2000 = g34_primary_cone_nodes(
                learner.editable().circuit(),
                learner.editable().economy(),
                spec.target_port,
            )
            .len();
            if n_primary_at_settle.is_none() {
                n_primary_at_settle = Some(n_primary_2000);
            }
        }
    }

    let final_circuit = learner.editable().circuit();
    let final_econ = learner.editable().economy();
    let n_primary_8000 = g34_primary_cone_nodes(final_circuit, final_econ, spec.target_port).len();
    let max_comp_per_port_8000 = max_comparators_on_any_port(final_circuit, final_econ);
    let tel = learner.telemetry();
    let final_code_bits = circuit_code_bits_with_tax(final_circuit, 0, split_code_tax);
    let analytical_split_tax_delta = analytical_split_tax_delta_for_circuit(final_circuit);
    let clean_locked_8000 = if is_noisy_constant {
        n_primary_8000 == 0
    } else if spec.epsilon == 0.0 {
        tail_clean_mis_8000 == 0
    } else {
        t_lock.is_some()
    };
    let t_settle = raw_t_settle
        .unwrap_or(M3_SPONTANEOUS_T2000)
        .min(M3_SPONTANEOUS_T2000);
    let n_primary_at_settle = n_primary_at_settle.unwrap_or(n_primary_2000);

    SpontCaseResult {
        locked: t_lock.is_some(),
        t_lock,
        t_settle,
        n_primary_at_settle,
        n_primary_2000,
        n_primary_8000,
        max_comp_per_port_8000,
        final_split_count: tel.final_split_count,
        final_code_bits,
        analytical_split_tax_delta,
        clean_locked_8000,
        cliff: CliffCountersSummary::from(&tel),
        events: EventRun::of(&learner, || generator_periods(env.generator())),
    }
}

pub(super) fn compute_certified_n_min(spec: &SpontaneousSpec) -> Option<usize> {
    let Ok(mut generator) = spec.gen_cfg.build(spec.width) else {
        return None;
    };
    let channels = generator.channels();
    if channels > 2 {
        return None;
    }
    let spec_opt = generator.to_finite_state_spec().ok();
    let stationary = spec_opt
        .as_ref()
        .filter(|s| s.scope == EpsilonMachineScope::StationaryProcess);
    let mut clean_trace = Vec::with_capacity(256);
    let mut frame = vec![0u64; usize::from(channels)];
    for _ in 0..256 {
        generator.next_clean_frame(&mut frame);
        clean_trace.push(frame.clone());
    }
    let max_nodes = if channels == 1 { 4 } else { 3 };
    let (circ_opt, status) = exact_synthesize_certified_circuit(
        spec.width,
        channels,
        spec.wire_delay,
        stationary,
        &clean_trace,
        max_nodes,
        DEFAULT_MAX_CERTIFY_JOINT_STEPS,
    );
    match status {
        SynthesisCertStatus::CertifiedExact { .. } => circ_opt.map(|c| c.node_count()),
        _ => None,
    }
}

/// Analytical `Split` pricing theorem verifier for `G3.5(b)`.
///
/// Confirms `circuit_code_bits_with_tax(c, 0, true) - circuit_code_bits_with_tax(c, 0, false)`
/// equals `log2(PALETTE_SIZE) + log2(N_src * N_dst) >= 6.58` bits on every `Primitive::Split`
/// fan-out edge.
#[must_use]
pub fn verify_analytical_split_pricing_theorem(circuit: &Circuit) -> Option<f64> {
    let split_nodes = circuit
        .nodes()
        .iter()
        .filter(|&&p| p == Primitive::Split)
        .count();
    let port1_edges = circuit
        .edges()
        .iter()
        .filter(|e| {
            matches!(e.src, SignalSource::NodeOut { node, port: 1 } if circuit.nodes()[node.index()] == Primitive::Split)
        })
        .count();
    if split_nodes == 0 || port1_edges != split_nodes {
        return None;
    }
    let src_ports = usize::from(circuit.num_inputs())
        + circuit
            .nodes()
            .iter()
            .map(|p| usize::from(p.output_arity()))
            .sum::<usize>();
    let dst_ports = usize::from(circuit.num_outputs())
        + circuit
            .nodes()
            .iter()
            .map(|p| usize::from(p.input_arity()))
            .sum::<usize>();
    let expected_per_split = (Primitive::PALETTE_SIZE as f64).log2()
        + ((src_ports.max(1) * dst_ports.max(1)) as f64).log2();
    let observed = circuit_code_bits_with_tax(circuit, 0, true)
        - circuit_code_bits_with_tax(circuit, 0, false);
    if (observed - (split_nodes as f64) * expected_per_split).abs() <= 1e-11 {
        Some(expected_per_split)
    } else {
        None
    }
}
