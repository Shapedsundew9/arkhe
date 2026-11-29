//! Paired wake/sleep episode and evaluation machinery used by the retained M4a verifier.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use rand_core::Rng;

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::config::CliffCountersSummary;
use crate::env::{FiniteStateGenerator, FiniteStateSpec, NoisyEnvironment};
use crate::metrics::{PointForecastScorer, circuit_code_bits_with_tax, facts_code_bits};
use crate::rng::{SeedBank, StreamDomain};
use crate::stats::{HOLDOUT_BANKS, HoldoutRangeSpec, check_seed_range_holdouts};
use crate::structural::surgery::register_mapping;
use crate::structural::{
    ArkheLearner, EconomyConfig, GrowthConfig, SleepSchedule, SleepSegmentReport, SleepTelemetry,
    cone_channel_mask, derived_wake_sleep_windows, excise_comparator_branch, observation_horizon,
    verify_epistemic_mdl_conservation,
};
use crate::substrate::{Circuit, NodeId, ScalarState, SignalSink, SignalSource};
use crate::verify_m4a::oracle::{
    CircuitOracleLabels, PortLanguageOracle, audit_sleep_segment_oracle, detect_loopback_attractor,
    extract_derivation_circuit, label_learner_oracle,
};
use crate::verify_m4a::planted::{inject_pl1_short_cycle_alt, inject_pl2_rare_context_alt};
use crate::verify_m4a::tasks::{M4aRegime, M4aTaskFamily, M4aTaskKind, M4aTaskSpec, PlantedSpec};

const MAX_PL_SETTLE_TICKS: u64 = 2_000;
const PL_SETTLE_BUDGET: u64 = 200_000;
#[cfg(test)]
const CONSERVATION_TOL: f64 = 1e-11;
const DREAM_LANE_COUNT: u32 = 8;
const DREAM_LANE_MAX_STEPS: usize = 4_096;
const SENSITIVITY_SLEEP_WINDOWS: [u64; 3] = [64, 128, 256];

const M4A_CONFIRMATION_BANKS: &[HoldoutRangeSpec] = &[HoldoutRangeSpec {
    label: "M4a_Confirmation",
    start: 20_200,
    end_inclusive: 20_299,
    allow_with_flag: false,
    status_note: "reserved M4a confirmation bank; unconditionally blocked in explore-m4a",
}];

/// Unconditionally rejects any seed range `[seed_offset, seed_offset + seeds)` overlapping
/// pre-registered milestone holdout banks (`HOLDOUT_BANKS`) or the M4a confirmation bank
/// (`20200..=20299`).
///
/// # Errors
///
/// Returns a descriptive error string if any overlap is detected.
pub fn check_explore_m4a_seed_range_holdout(seed_offset: u64, seeds: usize) -> Result<(), String> {
    let span = u64::try_from(seeds.max(1)).unwrap_or(u64::MAX);
    check_seed_range_holdouts("explore-m4a", seed_offset, span, false, HOLDOUT_BANKS)?;
    check_seed_range_holdouts(
        "explore-m4a",
        seed_offset,
        span,
        false,
        M4A_CONFIRMATION_BANKS,
    )
}

#[derive(Clone, Debug)]
pub(crate) struct FrozenEvalMetrics {
    pub(crate) eval_kt_all_ch: f64,
    pub(crate) eval_kt_target: f64,
    pub(crate) eval_l_epistemic_bits: f64,
}

#[derive(Clone, Debug)]
// Checkpoint payloads are compared by the trajectory-sharing regression test.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct CheckpointSnapshot {
    pub(crate) cumulative_net_flux: f64,
    pub(crate) frozen: FrozenEvalMetrics,
}

#[derive(Clone, Debug)]
pub(crate) struct DreamProbeCounts {
    pub(crate) alt_cones_probed: usize,
    pub(crate) alt_single_live_spurious: usize,
    pub(crate) alt_perturbed_8lanes_spurious: usize,
    pub(crate) alt_perturbed_only_reveals: usize,
    pub(crate) primary_cones_probed: usize,
    pub(crate) primary_single_live_spurious: usize,
    pub(crate) primary_perturbed_8lanes_spurious: usize,
    pub(crate) primary_perturbed_only_reveals: usize,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct ArmRunOutcome {
    pub(crate) pl_settled: bool,
    pub(crate) episode_ticks: u64,
    pub(crate) env_steps: u64,
    pub(crate) facts_forgone: u64,
    pub(crate) wake_preds_prefix: Vec<Vec<u64>>,
    pub(crate) wake_obs_prefix: Vec<Vec<u64>>,
    pub(crate) final_circuit_code_bits: f64,
    pub(crate) final_node_count: usize,
    pub(crate) cumulative_net_flux: f64,
    pub(crate) cumulative_delta_l_epistemic_bits: f64,
    pub(crate) cumulative_delta_l_epistemic_per_tick: f64,
    pub(crate) frozen: FrozenEvalMetrics,
    pub(crate) final_port_oracle_correct: bool,
    pub(crate) final_active_comparators: usize,
    pub(crate) epistemic_mdl_err: f64,
    pub(crate) episode_total_node_evals: u64,
    pub(crate) episode_live_step_node_evals: u64,
    pub(crate) episode_candidate_replay_node_evals: u64,
    pub(crate) episode_sensitivity_node_evals: u64,
    pub(crate) cliff: CliffCountersSummary,
    pub(crate) sleep_telemetry: SleepTelemetry,
    pub(crate) first_onset_wake_tick: Option<u64>,
    pub(crate) onset_has_incorrect_comp: bool,
    pub(crate) onset_wrong_primary: bool,
    pub(crate) onset_wrong_alt: bool,
    pub(crate) any_segment_has_incorrect_comp: bool,
    pub(crate) recoverable_bits_at_onset: f64,
    pub(crate) recoverable_bits_at_end: f64,
    pub(crate) wrongful_excisions: usize,
    pub(crate) oracle_correct_port_locks_lost: usize,
    pub(crate) i6_ok: bool,
    pub(crate) i7_ok: bool,
    pub(crate) pl_excised: bool,
    pub(crate) pl_spurious_extinguished: bool,
    pub(crate) pl_spurious_survival_segments: u64,
    pub(crate) pl_segments_to_excise: Option<u64>,
    pub(crate) pl_refutation_wake_ticks: Option<u64>,
    pub(crate) pl_refutation_substrate_ticks: Option<u64>,
    pub(crate) spontaneous_incorrect_born: usize,
    pub(crate) spontaneous_incorrect_refuted: usize,
    pub(crate) spontaneous_refutation_latencies: Vec<u64>,
    pub(crate) checkpoints_by_wake_step: BTreeMap<u64, CheckpointSnapshot>,
    pub(crate) dream_probe: Option<DreamProbeCounts>,
}

pub(crate) fn family_name(family: M4aTaskFamily) -> &'static str {
    match family {
        M4aTaskFamily::Sp => "SP",
        M4aTaskFamily::Pl => "PL",
        M4aTaskFamily::Ct => "CT",
    }
}

pub(crate) fn regime_name(regime: M4aRegime) -> &'static str {
    match regime {
        M4aRegime::Clean => "clean",
        M4aRegime::Noisy => "noisy",
    }
}

pub(crate) fn kind_name(kind: M4aTaskKind) -> &'static str {
    match kind {
        M4aTaskKind::SpMultiViewPeriodic => "SpMultiViewPeriodic",
        M4aTaskKind::SpMultiViewLfsr => "SpMultiViewLfsr",
        M4aTaskKind::SpPeriod6LagRedundancy => "SpPeriod6LagRedundancy",
        M4aTaskKind::SpChannelFault => "SpChannelFault",
        M4aTaskKind::Pl1ShortCycle => "Pl1ShortCycle",
        M4aTaskKind::Pl2RareContext => "Pl2RareContext",
        M4aTaskKind::Ct1ExogenousLfsr => "Ct1ExogenousLfsr",
        M4aTaskKind::Ct2RareEventCorrect => "Ct2RareEventCorrect",
        M4aTaskKind::Ct3NoComparator => "Ct3NoComparator",
    }
}

fn find_port_driver_edge(circuit: &Circuit, target_port: u16) -> Option<(SignalSource, u16)> {
    circuit
        .edges()
        .iter()
        .find(|e| e.dst == SignalSink::BoundaryOut(target_port))
        .map(|e| (e.src, e.hops))
}

fn find_node_input_edge(circuit: &Circuit, node: NodeId, port: u8) -> Option<(SignalSource, u16)> {
    circuit
        .edges()
        .iter()
        .find(|e| e.dst == SignalSink::NodeIn { node, port })
        .map(|e| (e.src, e.hops))
}

fn target_port_is_driven(circuit: &Circuit, target_port: u16) -> bool {
    find_port_driver_edge(circuit, target_port).is_some()
}

fn target_cone_all_mature(learner: &ArkheLearner, target_port: u16) -> bool {
    let circuit = learner.editable().circuit();
    let economy = learner.editable().economy();
    let mut nodes = crate::structural::surgery::primary_cone_nodes(circuit, economy, target_port);
    for comp in economy.comparators() {
        if comp.target_port == target_port {
            nodes.insert(comp.sub_node);
            nodes.insert(comp.eqz_node);
            let mut stack = vec![comp.sub_node, comp.eqz_node];
            let mut seen = BTreeSet::new();
            while let Some(cur) = stack.pop() {
                if !seen.insert(cur) {
                    continue;
                }
                nodes.insert(cur);
                for edge in circuit.edges() {
                    if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                        && dst == cur
                        && let SignalSource::NodeOut { node: src, .. } = edge.src
                    {
                        stack.push(src);
                    }
                }
            }
        }
    }
    let econ_nodes = economy.nodes();
    nodes.iter().all(|id| {
        econ_nodes
            .get(id.index())
            .is_none_or(|ne| ne.juvenile_ticks == 0)
    })
}

fn target_cone_signature(learner: &ArkheLearner, target_port: u16) -> (Vec<(NodeId, u8)>, usize) {
    let circuit = learner.editable().circuit();
    let economy = learner.editable().economy();
    let nodes = crate::structural::surgery::primary_cone_nodes(circuit, economy, target_port);
    let mut sig: Vec<(NodeId, u8)> = nodes
        .into_iter()
        .filter_map(|id| {
            circuit
                .nodes()
                .get(id.index())
                .map(|p| (id, p.input_arity()))
        })
        .collect();
    sig.sort_by_key(|(id, _)| id.index());
    let comp_count = economy
        .comparators()
        .iter()
        .filter(|c| c.target_port == target_port)
        .count();
    (sig, comp_count)
}

/// Computes code length bits held by oracle-incorrect comparator derivations (`L(C) - L(C_pruned)`).
#[must_use]
pub fn compute_recoverable_comparator_bits(
    circuit: &Circuit,
    economy_comps: &[crate::structural::ComparatorSite],
    labels: &CircuitOracleLabels,
    split_code_tax: bool,
) -> f64 {
    if economy_comps.is_empty() || labels.comparators.is_empty() {
        return 0.0;
    }
    let initial_bits = circuit_code_bits_with_tax(circuit, 0, split_code_tax);
    let mut cur_circ = circuit.clone();
    let mut active: Vec<(NodeId, NodeId, u16, bool, bool)> = economy_comps
        .iter()
        .zip(labels.comparators.iter())
        .map(|(c, l)| {
            (
                c.sub_node,
                c.eqz_node,
                c.target_port,
                l.primary_oracle_correct,
                l.alt_oracle_correct,
            )
        })
        .collect();

    while let Some(pos) = active
        .iter()
        .position(|&(_, _, _, pri_ok, alt_ok)| !pri_ok || !alt_ok)
    {
        let (sub_node, eqz_node, target_port, pri_ok, alt_ok) = active[pos];
        // Excise the wrong arm (or alt arm if both wrong so the port remains driven).
        let prune_primary = !pri_ok && alt_ok;
        let target_port_subs: Vec<NodeId> = active
            .iter()
            .filter(|c| c.2 == target_port)
            .map(|c| c.0)
            .collect();
        let surviving_comp_nodes: Vec<(NodeId, NodeId)> = active
            .iter()
            .enumerate()
            .filter_map(|(i, c)| (i != pos).then_some((c.0, c.1)))
            .collect();
        let Some((next_circ, old_to_new)) = excise_comparator_branch(
            &cur_circ,
            sub_node,
            eqz_node,
            target_port,
            prune_primary,
            &target_port_subs,
            &surviving_comp_nodes,
        ) else {
            break;
        };
        cur_circ = next_circ;
        active.remove(pos);
        let mut remapped = Vec::with_capacity(active.len());
        for (s, e, tp, pok, aok) in active {
            if let (Some(ns), Some(ne)) = (
                old_to_new.get(s.index()).copied().flatten(),
                old_to_new.get(e.index()).copied().flatten(),
            ) {
                remapped.push((ns, ne, tp, pok, aok));
            }
        }
        active = remapped;
    }

    let reduced_bits = circuit_code_bits_with_tax(&cur_circ, 0, split_code_tax);
    (initial_bits - reduced_bits).max(0.0)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_frozen_window_state(
    circuit: &Circuit,
    compiled: &crate::substrate::CompiledCircuit,
    registers: &[u64],
    prev_observed_frame: &[u64],
    env: &NoisyEnvironment<crate::env::TierGenerator>,
    target_port: u16,
    w_eval: u64,
    split_code_tax: bool,
) -> FrozenEvalMetrics {
    let width = circuit.width();
    let num_in = usize::from(circuit.num_inputs());
    let num_out = usize::from(circuit.num_outputs());
    let channels = usize::from(env.generator().channels());

    let mut state = ScalarState::new(compiled);
    state
        .set_registers(compiled, registers)
        .expect("valid live registers for frozen evaluation");
    let mut eval_env = env.clone();

    let mut curr_input = prev_observed_frame.to_vec();
    curr_input.resize(num_in, 0);
    let mut preds = vec![0u64; num_out];
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];

    let mut obs_mismatches = vec![0u64; num_out];
    let target_idx = usize::from(target_port);

    for _ in 0..w_eval {
        state
            .step(compiled, &curr_input, &mut preds)
            .expect("frozen step");
        eval_env.step_frame(&mut clean, &mut obs);
        for ch in 0..num_out {
            let p = width.normalize(preds[ch]);
            let o = width.normalize(obs[ch]);
            if p != o {
                obs_mismatches[ch] += 1;
            }
        }
        for (dst, &v) in curr_input.iter_mut().zip(obs.iter()) {
            *dst = width.normalize(v);
        }
    }

    let w_f64 = w_eval.max(1) as f64;
    let mut sum_facts_all_ch = 0.0f64;
    for &mis in &obs_mismatches {
        sum_facts_all_ch += facts_code_bits(width, w_eval, mis);
    }
    let facts_target = facts_code_bits(width, w_eval, obs_mismatches[target_idx]);
    let eval_kt_all_ch = sum_facts_all_ch / (w_f64 * (num_out.max(1) as f64));
    let eval_kt_target = facts_target / w_f64;
    let l_c = circuit_code_bits_with_tax(circuit, 0, split_code_tax);

    FrozenEvalMetrics {
        eval_kt_all_ch,
        eval_kt_target,
        eval_l_epistemic_bits: l_c + sum_facts_all_ch,
    }
}

fn evaluate_frozen_window(
    learner: &ArkheLearner,
    env: &NoisyEnvironment<crate::env::TierGenerator>,
    target_port: u16,
    w_eval: u64,
    split_code_tax: bool,
) -> FrozenEvalMetrics {
    evaluate_frozen_window_state(
        learner.editable().circuit(),
        learner.editable().compiled(),
        learner.editable().state().registers(),
        learner.prev_observed_frame(),
        env,
        target_port,
        w_eval,
        split_code_tax,
    )
}

type ScorerSnap = (u64, u64, u64, Vec<u64>);

fn snapshot_single_scorer(s: &PointForecastScorer, card: usize) -> ScorerSnap {
    let nm = s.null_model();
    let probs = (0..card)
        .map(|sym| nm.probability(sym as u64).to_bits())
        .collect();
    (s.ticks(), s.matches(), s.q_hat().to_bits(), probs)
}

fn snapshot_port_and_comp_scorers(
    learner: &ArkheLearner,
) -> (Vec<ScorerSnap>, Vec<(u16, ScorerSnap)>) {
    let card = 1usize << learner.editable().circuit().width().bits().min(6);
    let ports = learner
        .editable()
        .economy()
        .scorers()
        .iter()
        .map(|s| snapshot_single_scorer(s, card))
        .collect();
    let comps = learner
        .editable()
        .economy()
        .comparators()
        .iter()
        .map(|c| (c.target_port, snapshot_single_scorer(&c.scorer, card)))
        .collect();
    (ports, comps)
}

fn learner_grounded_mask(learner: &ArkheLearner) -> u64 {
    let k = usize::from(
        learner
            .editable()
            .circuit()
            .num_inputs()
            .max(learner.editable().circuit().num_outputs()),
    )
    .min(64);
    let mut mask = 0u64;
    for ch in 0..k {
        if learner.channel_is_grounded(ch) {
            mask |= 1u64 << ch;
        }
    }
    mask
}

fn build_cone_loopback_circuit(
    circuit: &Circuit,
    target_port: u16,
    root_src: SignalSource,
    root_hops: u16,
    grounded_mask: u64,
) -> Option<(Circuit, Vec<Option<NodeId>>, u64)> {
    let cone_mask = cone_channel_mask(circuit, root_src);
    if cone_mask == 0 {
        let (ext, map) =
            extract_derivation_circuit(circuit, root_src, target_port, Some(root_hops))?;
        let mask = if target_port < 64 {
            1u64 << target_port
        } else {
            0
        };
        return Some((ext, map, mask));
    }
    if (cone_mask & !grounded_mask) != 0 {
        return None;
    }

    let collect_cone = |src: SignalSource, out: &mut BTreeSet<NodeId>| {
        let mut stack = Vec::new();
        if let SignalSource::NodeOut { node, .. } = src {
            stack.push(node);
        }
        while let Some(node) = stack.pop() {
            if !out.insert(node) {
                continue;
            }
            for edge in circuit.edges() {
                if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst == node
                    && let SignalSource::NodeOut { node: s, .. } = edge.src
                {
                    stack.push(s);
                }
            }
        }
    };

    let mut keep_nodes = BTreeSet::new();
    collect_cone(root_src, &mut keep_nodes);
    let mut port_drivers = vec![(target_port, root_src, root_hops)];

    for p in 0..usize::from(circuit.num_outputs()) {
        let p_u16 = p as u16;
        if p_u16 == target_port || (p < 64 && (grounded_mask & (1u64 << p)) == 0) {
            continue;
        }
        if let Some((drv_src, drv_hops)) = find_port_driver_edge(circuit, p_u16) {
            collect_cone(drv_src, &mut keep_nodes);
            port_drivers.push((p_u16, drv_src, drv_hops));
        }
    }

    let mut test_circ = Circuit::new(
        circuit.width(),
        circuit.num_inputs(),
        circuit.num_outputs(),
        circuit.wire_delay(),
    );
    let mut old_to_new = vec![None; circuit.node_count()];
    for &orig in &keep_nodes {
        let prim = circuit.nodes().get(orig.index()).copied()?;
        let new_id = test_circ.add_node(prim);
        old_to_new[orig.index()] = Some(new_id);
    }
    let remap_src = |src: SignalSource| -> Option<SignalSource> {
        match src {
            SignalSource::BoundaryIn(c) => Some(SignalSource::BoundaryIn(c)),
            SignalSource::NodeOut { node, port } => Some(SignalSource::NodeOut {
                node: old_to_new.get(node.index()).copied().flatten()?,
                port,
            }),
        }
    };
    for edge in circuit.edges() {
        if let SignalSink::NodeIn { node: dst, port } = edge.dst
            && keep_nodes.contains(&dst)
        {
            let mapped_dst = SignalSink::NodeIn {
                node: old_to_new[dst.index()]?,
                port,
            };
            let mapped_src = remap_src(edge.src)?;
            test_circ.connect_hops(mapped_src, mapped_dst, edge.hops);
        }
    }
    for (p_u16, drv_src, drv_hops) in port_drivers {
        let mapped_src = remap_src(drv_src)?;
        test_circ.connect_hops(mapped_src, SignalSink::BoundaryOut(p_u16), drv_hops);
    }
    test_circ.compile().ok()?;
    Some((test_circ, old_to_new, grounded_mask))
}

#[derive(Clone, Copy)]
struct DreamConeTarget {
    target_port: u16,
    root_src: SignalSource,
    root_hops: u16,
    grounded_mask: u64,
}

fn probe_cone_dream_lanes(
    learner: &ArkheLearner,
    oracle: &PortLanguageOracle,
    cone: DreamConeTarget,
    seed: u64,
    probe_salt: u32,
) -> Option<(bool, bool)> {
    let circuit = learner.editable().circuit();
    let compiled = learner.editable().compiled();
    let live_regs = learner.editable().state().registers();
    let prev_frame = learner.prev_observed_frame();
    let (test_circ, old_to_new, test_mask) = build_cone_loopback_circuit(
        circuit,
        cone.target_port,
        cone.root_src,
        cone.root_hops,
        cone.grounded_mask,
    )?;
    let test_compiled = test_circ.compile().ok()?;
    if test_compiled.total_registers() == 0 {
        return None;
    }
    let reg_map = register_mapping(circuit, &test_circ, compiled, &test_compiled, &old_to_new);
    let mut test_regs = ScalarState::new(&test_compiled).registers().to_vec();
    for (old_r, mapped) in reg_map.into_iter().enumerate() {
        if let Some(new_r) = mapped
            && old_r < live_regs.len()
            && new_r < test_regs.len()
        {
            test_regs[new_r] = live_regs[old_r];
        }
    }

    let single_spurious = detect_loopback_attractor(
        &test_compiled,
        oracle,
        &test_regs,
        prev_frame,
        test_mask,
        Some(DREAM_LANE_MAX_STEPS),
    )
    .ok()
    .is_some_and(|rep| rep.closed && rep.spurious_ports.contains(&cone.target_port));

    let width_mask = test_circ.width().mask();
    let sb = SeedBank::new(seed);
    let mut perturbed_spurious = false;
    for lane in 0..DREAM_LANE_COUNT {
        let mut rng = sb.stream(StreamDomain::BasinPerturbation {
            probe: probe_salt.saturating_mul(16).saturating_add(lane),
        });
        let mut pert_regs = test_regs.clone();
        for reg in &mut pert_regs {
            *reg = rng.next_u64() & width_mask;
        }
        if pert_regs == test_regs && !pert_regs.is_empty() {
            pert_regs[0] ^= 1 & width_mask;
        }
        if let Ok(rep) = detect_loopback_attractor(
            &test_compiled,
            oracle,
            &pert_regs,
            prev_frame,
            test_mask,
            Some(DREAM_LANE_MAX_STEPS),
        ) && rep.closed
            && rep.spurious_ports.contains(&cone.target_port)
        {
            perturbed_spurious = true;
            break;
        }
    }

    Some((single_spurious, perturbed_spurious))
}

fn run_perturbed_dream_probe(
    learner: &ArkheLearner,
    oracle: &PortLanguageOracle,
    target_port: u16,
    seed: u64,
    probe_salt: u32,
) -> DreamProbeCounts {
    let mut counts = DreamProbeCounts {
        alt_cones_probed: 0,
        alt_single_live_spurious: 0,
        alt_perturbed_8lanes_spurious: 0,
        alt_perturbed_only_reveals: 0,
        primary_cones_probed: 0,
        primary_single_live_spurious: 0,
        primary_perturbed_8lanes_spurious: 0,
        primary_perturbed_only_reveals: 0,
    };
    let circuit = learner.editable().circuit();
    let grounded_mask = learner_grounded_mask(learner);
    if usize::from(target_port) >= usize::from(oracle.channels())
        || (target_port < 64 && (grounded_mask & (1u64 << target_port)) == 0)
    {
        return counts;
    }

    if let Some((pri_src, pri_hops)) = find_port_driver_edge(circuit, target_port)
        && let Some((single_s, pert_s)) = probe_cone_dream_lanes(
            learner,
            oracle,
            DreamConeTarget {
                target_port,
                root_src: pri_src,
                root_hops: pri_hops,
                grounded_mask,
            },
            seed,
            probe_salt,
        )
    {
        counts.primary_cones_probed += 1;
        if single_s {
            counts.primary_single_live_spurious += 1;
        }
        if pert_s {
            counts.primary_perturbed_8lanes_spurious += 1;
        }
        if !single_s && pert_s {
            counts.primary_perturbed_only_reveals += 1;
        }
    }

    let out_hops = find_port_driver_edge(circuit, target_port).map(|(_, h)| h);
    for (ci, comp) in learner
        .editable()
        .economy()
        .comparators()
        .iter()
        .enumerate()
    {
        if comp.target_port != target_port {
            continue;
        }
        if let Some((alt_src, alt_hops)) = find_node_input_edge(circuit, comp.sub_node, 1)
            && let Some((single_s, pert_s)) = probe_cone_dream_lanes(
                learner,
                oracle,
                DreamConeTarget {
                    target_port: comp.target_port,
                    root_src: alt_src,
                    root_hops: out_hops.unwrap_or(alt_hops),
                    grounded_mask,
                },
                seed,
                probe_salt.saturating_add((ci as u32) + 1),
            )
        {
            counts.alt_cones_probed += 1;
            if single_s {
                counts.alt_single_live_spurious += 1;
            }
            if pert_s {
                counts.alt_perturbed_8lanes_spurious += 1;
            }
            if !single_s && pert_s {
                counts.alt_perturbed_only_reveals += 1;
            }
        }
    }

    counts
}

fn scoreable_comparator_incorrect_flags(
    learner: &ArkheLearner,
    labels: &CircuitOracleLabels,
    schedule: SleepSchedule,
) -> (bool, bool, bool) {
    let mut any_incorrect = false;
    let mut wrong_primary = false;
    let mut wrong_alt = false;
    for (comp, lbl) in learner
        .editable()
        .economy()
        .comparators()
        .iter()
        .zip(labels.comparators.iter())
    {
        if learner.comparator_is_scoreable_for_sleep(comp, schedule) {
            if !lbl.primary_oracle_correct {
                wrong_primary = true;
                any_incorrect = true;
            }
            if !lbl.alt_oracle_correct {
                wrong_alt = true;
                any_incorrect = true;
            }
        }
    }
    (any_incorrect, wrong_primary, wrong_alt)
}

fn planted_spurious_still_present(labels: &CircuitOracleLabels, target_port: u16) -> bool {
    labels
        .comparators
        .iter()
        .any(|c| c.target_port == target_port && !c.alt_oracle_correct)
}

fn planted_spurious_cycle_present(labels: &CircuitOracleLabels, target_port: u16) -> bool {
    labels
        .comparators
        .iter()
        .any(|c| c.target_port == target_port && c.alt_is_spurious_cycle)
}

fn settle_pl_prefix(
    task: &M4aTaskSpec,
    learner: &mut ArkheLearner,
    env: &mut NoisyEnvironment<crate::env::TierGenerator>,
    budget: &mut TickBudget,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
) -> bool {
    let w_obs = observation_horizon(learner.economy_config(), learner.growth_config()) as u64;
    let channels = usize::from(env.generator().channels());
    let target_ch = usize::from(task.target_port);
    let mut clean = vec![0u64; channels];
    let mut obs = vec![0u64; channels];
    let mut clean_window: VecDeque<bool> = VecDeque::with_capacity(w_obs as usize);
    let mut last_sig = target_cone_signature(learner, task.target_port);
    let mut last_sig_change = 0u64;
    let mut locked = false;

    for t in 0..MAX_PL_SETTLE_TICKS {
        let pred = learner.predict(budget);
        env.step_frame(&mut clean, &mut obs);
        let is_clean_match = task.width.normalize(pred[target_ch]) == clean[target_ch];
        if clean_window.len() == w_obs as usize {
            clean_window.pop_front();
        }
        clean_window.push_back(is_clean_match);
        // Settle cleanly first on Noisy PL tasks so primary locks cleanly before noise warmup.
        let feed = if task.epsilon > 0.0 { &clean } else { &obs };
        let _ = learner.observe(feed, budget);

        let cur_sig = target_cone_signature(learner, task.target_port);
        if cur_sig != last_sig {
            last_sig = cur_sig;
            last_sig_change = t + 1;
        }
        let stable_ticks = (t + 1).saturating_sub(last_sig_change);
        let window_matches = clean_window.iter().filter(|&&ok| ok).count();
        if t + 1 >= w_obs
            && stable_ticks >= w_obs
            && clean_window.len() == w_obs as usize
            && window_matches == w_obs as usize
            && target_port_is_driven(learner.editable().circuit(), task.target_port)
            && target_cone_all_mature(learner, task.target_port)
        {
            let lbl = label_learner_oracle(learner, spec, oracle);
            if lbl.oracle_correct_ports[target_ch] {
                locked = true;
                break;
            }
        }
    }

    if !locked {
        return false;
    }

    if task.epsilon > 0.0 {
        for _ in 0..w_obs {
            let _ = learner.predict(budget);
            env.step_frame(&mut clean, &mut obs);
            let _ = learner.observe(&obs, budget);
        }
        let lbl = label_learner_oracle(learner, spec, oracle);
        if !lbl.oracle_correct_ports[target_ch]
            || !target_port_is_driven(learner.editable().circuit(), task.target_port)
        {
            return false;
        }
    }
    true
}

#[derive(Clone)]
struct PreOnsetForkState {
    learner: ArkheLearner,
    env: NoisyEnvironment<crate::env::TierGenerator>,
    budget: TickBudget,
    start_ledger: crate::structural::ComputeLedger,
    start_ticks: u64,
    env_steps: u64,
    skipped_sleep_segments: u64,
    cached_epoch: u64,
    cached_labels: Option<CircuitOracleLabels>,
    pl_excised: bool,
    pl_spurious_extinguished: bool,
    pl_refutation_wake_ticks: Option<u64>,
    pl_refutation_substrate_ticks: Option<u64>,
    tracked_incorrect: BTreeMap<NodeId, u64>,
    spontaneous_incorrect_born: usize,
    spontaneous_incorrect_refuted: usize,
    spontaneous_refutation_latencies: Vec<u64>,
    wake_preds_prefix: Vec<Vec<u64>>,
    wake_obs_prefix: Vec<Vec<u64>>,
}

struct WakeStepState {
    cumulative_net_flux: f64,
    prev_observed_frame: Vec<u64>,
    registers: Vec<u64>,
    structure_epoch: u64,
}

struct WakeTrajectoryRecord {
    base_env: NoisyEnvironment<crate::env::TierGenerator>,
    circuits_by_epoch: BTreeMap<u64, Arc<Circuit>>,
    states_by_step: Vec<WakeStepState>,
    sa_fork: Option<PreOnsetForkState>,
    sb_fork: Option<PreOnsetForkState>,
    sa_skipped: u64,
    sb_skipped: u64,
}

impl WakeTrajectoryRecord {
    fn resolve_checkpoints(
        &self,
        checkpoint_steps: &[u64],
        econ_cfg: EconomyConfig,
        target_port: u16,
        w_obs: u64,
    ) -> BTreeMap<u64, CheckpointSnapshot> {
        let limit = self.states_by_step.len() as u64;
        let mut sorted: Vec<u64> = checkpoint_steps
            .iter()
            .copied()
            .filter(|&s| s > 0 && s < limit)
            .collect();
        sorted.sort_unstable();
        sorted.dedup();
        let mut out = BTreeMap::new();
        if sorted.is_empty() {
            return out;
        }
        let mut eval_env = self.base_env.clone();
        let ch_usize = usize::from(eval_env.generator().channels());
        let mut clean = vec![0u64; ch_usize];
        let mut obs = vec![0u64; ch_usize];
        let mut cur_step = 0u64;
        for step in sorted {
            while cur_step < step {
                eval_env.step_frame(&mut clean, &mut obs);
                cur_step += 1;
            }
            let st = &self.states_by_step[(step - 1) as usize];
            if let Some(circ) = self.circuits_by_epoch.get(&st.structure_epoch)
                && let Ok(compiled) = circ.compile()
            {
                let frozen = evaluate_frozen_window_state(
                    circ,
                    &compiled,
                    &st.registers,
                    &st.prev_observed_frame,
                    &eval_env,
                    target_port,
                    w_obs,
                    econ_cfg.split_code_tax,
                );
                out.insert(
                    step,
                    CheckpointSnapshot {
                        cumulative_net_flux: st.cumulative_net_flux,
                        frozen,
                    },
                );
            }
        }
        out
    }
}

fn learner_has_scoreable_for_schedule(learner: &ArkheLearner, schedule: SleepSchedule) -> bool {
    schedule != SleepSchedule::None
        && learner
            .editable()
            .economy()
            .comparators()
            .iter()
            .any(|comp| learner.comparator_is_scoreable_for_sleep(comp, schedule))
}

#[allow(clippy::too_many_arguments)]
fn run_arm_episode(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    schedule: SleepSchedule,
    sleep_window_override: Option<u64>,
    checkpoint_wake_steps: &[u64],
    record_wake_prefix_len: Option<usize>,
    run_dream_probe: bool,
    wake_node_eval_cap: Option<u64>,
) -> ArmRunOutcome {
    run_arm_episode_core(
        task,
        spec,
        oracle,
        seed,
        schedule,
        sleep_window_override,
        checkpoint_wake_steps,
        record_wake_prefix_len,
        run_dream_probe,
        wake_node_eval_cap,
        None,
        false,
    )
    .0
}

#[allow(clippy::too_many_arguments)]
fn run_arm_episode_core(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    schedule: SleepSchedule,
    sleep_window_override: Option<u64>,
    checkpoint_wake_steps: &[u64],
    record_wake_prefix_len: Option<usize>,
    run_dream_probe: bool,
    wake_node_eval_cap: Option<u64>,
    resume_fork: Option<PreOnsetForkState>,
    capture_wake_trajectory: bool,
) -> (ArmRunOutcome, Option<WakeTrajectoryRecord>) {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: schedule,
        sleep_window_override,
        ..GrowthConfig::default()
    };
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);

    let (
        pl_settled,
        mut learner,
        mut env,
        mut budget,
        start_ledger,
        start_ticks,
        mut env_steps,
        mut wake_in_segment,
        mut cached_epoch,
        mut cached_labels,
        mut pl_excised,
        mut pl_spurious_extinguished,
        mut pl_refutation_wake_ticks,
        mut pl_refutation_substrate_ticks,
        mut tracked_incorrect,
        mut spontaneous_incorrect_born,
        mut spontaneous_incorrect_refuted,
        mut spontaneous_refutation_latencies,
        mut wake_preds_prefix,
        mut wake_obs_prefix,
        mut enter_sleep_immediately,
    ) = if let Some(mut fork) = resume_fork {
        fork.learner.set_sleep_schedule_for_fork(schedule);
        fork.learner
            .add_skipped_sleep_segments(fork.skipped_sleep_segments);
        (
            true,
            fork.learner,
            fork.env,
            fork.budget,
            fork.start_ledger,
            fork.start_ticks,
            fork.env_steps,
            0u64,
            fork.cached_epoch,
            fork.cached_labels,
            fork.pl_excised,
            fork.pl_spurious_extinguished,
            fork.pl_refutation_wake_ticks,
            fork.pl_refutation_substrate_ticks,
            fork.tracked_incorrect,
            fork.spontaneous_incorrect_born,
            fork.spontaneous_incorrect_refuted,
            fork.spontaneous_refutation_latencies,
            fork.wake_preds_prefix,
            fork.wake_obs_prefix,
            true,
        )
    } else {
        let sb = SeedBank::new(seed);
        let mut env = task.build_environment(sb).expect("valid M4a environment");
        let channels = env.generator().channels();
        let mut learner = ArkheLearner::new_with_config(
            task.width,
            channels,
            task.wire_delay,
            econ_cfg,
            growth_cfg,
            sb,
        )
        .expect("valid ArkheLearner");

        let mut pl_settled = true;
        if let Some(planted) = &task.planted {
            let mut settle_budget = TickBudget::new(PL_SETTLE_BUDGET);
            pl_settled = settle_pl_prefix(
                task,
                &mut learner,
                &mut env,
                &mut settle_budget,
                spec,
                oracle,
            );
            if pl_settled {
                learner.enable_epistemic_audit();
                let phase_tick = learner.tick();
                match planted {
                    PlantedSpec::Pl1 { short_motif } => {
                        inject_pl1_short_cycle_alt(
                            &mut learner,
                            task.target_port,
                            short_motif,
                            phase_tick,
                            crate::structural::learner::InjectionMode::Established,
                        )
                        .expect("PL1 injection after clean settlement");
                    }
                    PlantedSpec::Pl2 { clauses } => {
                        inject_pl2_rare_context_alt(
                            &mut learner,
                            task.target_port,
                            clauses,
                            crate::structural::learner::InjectionMode::Established,
                        )
                        .expect("PL2 injection after clean settlement");
                    }
                }
            }
        } else {
            learner.enable_epistemic_audit();
        }

        if task.planted.is_some() && !pl_settled {
            let tel = learner.telemetry();
            let ledger = learner.compute_ledger();
            let frozen = evaluate_frozen_window(
                &learner,
                &env,
                task.target_port,
                w_obs,
                econ_cfg.split_code_tax,
            );
            return (
                ArmRunOutcome {
                    pl_settled: false,
                    episode_ticks: 0,
                    env_steps: 0,
                    facts_forgone: 0,
                    wake_preds_prefix: Vec::new(),
                    wake_obs_prefix: Vec::new(),
                    final_circuit_code_bits: circuit_code_bits_with_tax(
                        learner.editable().circuit(),
                        0,
                        econ_cfg.split_code_tax,
                    ),
                    final_node_count: tel.final_node_count,
                    cumulative_net_flux: tel.cumulative_net_flux,
                    cumulative_delta_l_epistemic_bits: tel.null_calibrated_mdl_delta_bits,
                    cumulative_delta_l_epistemic_per_tick: 0.0,
                    frozen,
                    final_port_oracle_correct: false,
                    final_active_comparators: tel.active_comparator_count,
                    epistemic_mdl_err: 0.0,
                    episode_total_node_evals: ledger.total_node_evals(),
                    episode_live_step_node_evals: ledger.live_step_node_evals,
                    episode_candidate_replay_node_evals: ledger.candidate_replay_node_evals,
                    episode_sensitivity_node_evals: ledger.sensitivity_node_evals,
                    cliff: CliffCountersSummary::from(&tel),
                    sleep_telemetry: learner.sleep_telemetry(),
                    first_onset_wake_tick: None,
                    onset_has_incorrect_comp: false,
                    onset_wrong_primary: false,
                    onset_wrong_alt: false,
                    any_segment_has_incorrect_comp: false,
                    recoverable_bits_at_onset: 0.0,
                    recoverable_bits_at_end: 0.0,
                    wrongful_excisions: 0,
                    oracle_correct_port_locks_lost: 0,
                    i6_ok: true,
                    i7_ok: true,
                    pl_excised: false,
                    pl_spurious_extinguished: false,
                    pl_spurious_survival_segments: 0,
                    pl_segments_to_excise: None,
                    pl_refutation_wake_ticks: None,
                    pl_refutation_substrate_ticks: None,
                    spontaneous_incorrect_born: 0,
                    spontaneous_incorrect_refuted: 0,
                    spontaneous_refutation_latencies: Vec::new(),
                    checkpoints_by_wake_step: BTreeMap::new(),
                    dream_probe: None,
                },
                None,
            );
        }

        let total_budget = task.horizon.saturating_mul(100);
        let budget = TickBudget::new(total_budget);
        let start_ledger = learner.compute_ledger();
        let start_ticks = start_ledger.total_substrate_ticks();
        let mut cached_epoch = u64::MAX;
        let mut cached_labels = None;
        if task.planted.is_some() {
            let lbl = label_learner_oracle(&learner, spec, oracle);
            cached_epoch = learner.editable().structure_epoch();
            cached_labels = Some(lbl);
        }
        (
            pl_settled,
            learner,
            env,
            budget,
            start_ledger,
            start_ticks,
            0u64,
            0u64,
            cached_epoch,
            cached_labels,
            false,
            false,
            None,
            None,
            BTreeMap::new(),
            0usize,
            0usize,
            Vec::new(),
            Vec::with_capacity(record_wake_prefix_len.unwrap_or(0)),
            Vec::with_capacity(record_wake_prefix_len.unwrap_or(0)),
            false,
        )
    };

    let ch_usize = usize::from(env.generator().channels());
    let mut clean = vec![0u64; ch_usize];
    let mut obs = vec![0u64; ch_usize];

    let checkpoint_set: BTreeSet<u64> = checkpoint_wake_steps
        .iter()
        .copied()
        .filter(|&step| step > 0 && step < task.horizon)
        .collect();
    let mut checkpoints_by_wake_step = BTreeMap::new();

    let mut onset_captured = false;
    let mut first_onset_wake_tick = None;
    let mut onset_has_incorrect_comp = false;
    let mut onset_wrong_primary = false;
    let mut onset_wrong_alt = false;
    let mut any_segment_has_incorrect_comp = false;
    let mut recoverable_bits_at_onset = 0.0f64;
    let mut wrongful_excisions = 0usize;
    let mut oracle_correct_port_locks_lost = 0usize;
    let mut i6_ok = true;
    let mut i7_ok = true;
    let mut dream_probe: Option<DreamProbeCounts> = None;
    let mut pl_spurious_survival_segments = 0u64;
    let mut pl_segments_to_excise: Option<u64> = None;
    let mut executed_segments = 0u64;
    let mut wake_envelope_armed = false;

    let mut traj = if capture_wake_trajectory && schedule == SleepSchedule::None {
        let mut circuits_by_epoch = BTreeMap::new();
        circuits_by_epoch.insert(
            learner.editable().structure_epoch(),
            Arc::new(learner.editable().circuit().clone()),
        );
        Some(WakeTrajectoryRecord {
            base_env: env.clone(),
            circuits_by_epoch,
            states_by_step: Vec::with_capacity(task.horizon as usize),
            sa_fork: None,
            sb_fork: None,
            sa_skipped: 0,
            sb_skipped: 0,
        })
    } else {
        None
    };

    let get_or_refresh_labels = |learner: &ArkheLearner,
                                 cached_epoch: &mut u64,
                                 cached_labels: &mut Option<CircuitOracleLabels>,
                                 force: bool|
     -> CircuitOracleLabels {
        let cur_epoch = learner.editable().structure_epoch();
        if force || *cached_epoch != cur_epoch || cached_labels.is_none() {
            let lbl = label_learner_oracle(learner, spec, oracle);
            *cached_epoch = cur_epoch;
            *cached_labels = Some(lbl.clone());
            lbl
        } else {
            cached_labels
                .as_ref()
                .expect("cached labels present")
                .clone()
        }
    };

    loop {
        if !enter_sleep_immediately {
            let elapsed_before = learner
                .compute_ledger()
                .total_substrate_ticks()
                .saturating_sub(start_ticks);
            if elapsed_before >= task.horizon {
                break;
            }
            let pre_wake_epoch = learner.editable().structure_epoch();
            let pred = learner.predict(&mut budget);
            env.step_frame(&mut clean, &mut obs);
            let _ = learner.observe(&obs, &mut budget);

            if record_wake_prefix_len.is_some_and(|cap| wake_preds_prefix.len() < cap) {
                wake_preds_prefix.push(pred);
                wake_obs_prefix.push(obs.clone());
            }
            env_steps += 1;
            wake_in_segment += 1;

            let post_wake_epoch = learner.editable().structure_epoch();
            if post_wake_epoch != pre_wake_epoch {
                let had_tracked = !tracked_incorrect.is_empty();
                let has_comps = learner.active_comparator_count() > 0;
                if has_comps || had_tracked || task.planted.is_some() {
                    let lbl = get_or_refresh_labels(
                        &learner,
                        &mut cached_epoch,
                        &mut cached_labels,
                        true,
                    );
                    let elapsed_now = learner
                        .compute_ledger()
                        .total_substrate_ticks()
                        .saturating_sub(start_ticks);
                    if task.planted.is_some()
                        && !pl_excised
                        && !planted_spurious_still_present(&lbl, task.target_port)
                    {
                        pl_excised = true;
                        pl_refutation_wake_ticks = Some(env_steps);
                        pl_refutation_substrate_ticks = Some(elapsed_now);
                        if !planted_spurious_cycle_present(&lbl, task.target_port) {
                            pl_spurious_extinguished = true;
                        }
                    }
                    if task.planted.is_none() {
                        let mut still_incorrect = BTreeSet::new();
                        for c_lbl in &lbl.comparators {
                            if !c_lbl.primary_oracle_correct || !c_lbl.alt_oracle_correct {
                                still_incorrect.insert(c_lbl.sub_node);
                                if let std::collections::btree_map::Entry::Vacant(e) =
                                    tracked_incorrect.entry(c_lbl.sub_node)
                                {
                                    e.insert(elapsed_now);
                                    spontaneous_incorrect_born += 1;
                                }
                            }
                        }
                        let gone: Vec<NodeId> = tracked_incorrect
                            .keys()
                            .filter(|id| !still_incorrect.contains(id))
                            .copied()
                            .collect();
                        for id in gone {
                            if let Some(born_at) = tracked_incorrect.remove(&id) {
                                spontaneous_incorrect_refuted += 1;
                                spontaneous_refutation_latencies
                                    .push(elapsed_now.saturating_sub(born_at));
                            }
                        }
                    }
                }
            }

            if let Some(ref mut tr) = traj {
                tr.circuits_by_epoch
                    .entry(post_wake_epoch)
                    .or_insert_with(|| Arc::new(learner.editable().circuit().clone()));
                tr.states_by_step.push(WakeStepState {
                    cumulative_net_flux: learner.cumulative_net_flux(),
                    prev_observed_frame: learner.prev_observed_frame().to_vec(),
                    registers: learner.editable().state().registers().to_vec(),
                    structure_epoch: post_wake_epoch,
                });
            }

            if checkpoint_set.contains(&env_steps) {
                let tel_cp = learner.telemetry();
                let frozen_cp = evaluate_frozen_window(
                    &learner,
                    &env,
                    task.target_port,
                    w_obs,
                    econ_cfg.split_code_tax,
                );
                checkpoints_by_wake_step.insert(
                    env_steps,
                    CheckpointSnapshot {
                        cumulative_net_flux: tel_cp.cumulative_net_flux,
                        frozen: frozen_cp,
                    },
                );
            }
        }
        let resumed_this_tick = enter_sleep_immediately;
        enter_sleep_immediately = false;

        let elapsed = learner
            .compute_ledger()
            .total_substrate_ticks()
            .saturating_sub(start_ticks);
        let remaining = task.horizon.saturating_sub(elapsed);
        if remaining == 0 {
            break;
        }

        if resumed_this_tick || wake_in_segment >= w_wake {
            wake_in_segment = 0;
            if schedule == SleepSchedule::None {
                if let Some(ref mut tr) = traj {
                    let build_fork = |skipped: u64| PreOnsetForkState {
                        learner: learner.clone(),
                        env: env.clone(),
                        budget,
                        start_ledger,
                        start_ticks,
                        env_steps,
                        skipped_sleep_segments: skipped,
                        cached_epoch,
                        cached_labels: cached_labels.clone(),
                        pl_excised,
                        pl_spurious_extinguished,
                        pl_refutation_wake_ticks,
                        pl_refutation_substrate_ticks,
                        tracked_incorrect: tracked_incorrect.clone(),
                        spontaneous_incorrect_born,
                        spontaneous_incorrect_refuted,
                        spontaneous_refutation_latencies: spontaneous_refutation_latencies.clone(),
                        wake_preds_prefix: wake_preds_prefix.clone(),
                        wake_obs_prefix: wake_obs_prefix.clone(),
                    };
                    if tr.sa_fork.is_none() {
                        if learner_has_scoreable_for_schedule(
                            &learner,
                            SleepSchedule::ConsistencyOnly,
                        ) {
                            tr.sa_fork = Some(build_fork(tr.sa_skipped));
                        } else {
                            tr.sa_skipped += 1;
                        }
                    }
                    if tr.sb_fork.is_none() {
                        if learner_has_scoreable_for_schedule(
                            &learner,
                            SleepSchedule::ConsistencyReplay,
                        ) {
                            tr.sb_fork = Some(build_fork(tr.sb_skipped));
                        } else {
                            tr.sb_skipped += 1;
                        }
                    }
                }
            } else if learner.has_scoreable_comparator_for_sleep() {
                if !wake_envelope_armed {
                    wake_envelope_armed = true;
                    if let Some(cap) = wake_node_eval_cap {
                        learner.set_episode_node_eval_envelope(
                            Some(start_ledger.total_node_evals().saturating_add(cap)),
                            Some(start_ticks.saturating_add(task.horizon)),
                        );
                    }
                }
                let seg_ticks = w_sleep.min(remaining);
                let pre_labels = get_or_refresh_labels(
                    &learner,
                    &mut cached_epoch,
                    &mut cached_labels,
                    task.planted.is_some(),
                );
                let (has_inc, wrong_pri, wrong_alt) =
                    scoreable_comparator_incorrect_flags(&learner, &pre_labels, schedule);
                if has_inc {
                    any_segment_has_incorrect_comp = true;
                }
                if !onset_captured {
                    onset_captured = true;
                    first_onset_wake_tick = Some(env_steps);
                    onset_has_incorrect_comp = has_inc;
                    onset_wrong_primary = wrong_pri;
                    onset_wrong_alt = wrong_alt;
                    recoverable_bits_at_onset = compute_recoverable_comparator_bits(
                        learner.editable().circuit(),
                        learner.editable().economy().comparators(),
                        &pre_labels,
                        econ_cfg.split_code_tax,
                    );
                }

                if run_dream_probe && dream_probe.is_none() {
                    dream_probe = Some(run_perturbed_dream_probe(
                        &learner,
                        oracle,
                        task.target_port,
                        seed,
                        executed_segments as u32,
                    ));
                }

                let (pre_port_scorers, pre_comp_scorers) = snapshot_port_and_comp_scorers(&learner);
                let pre_comp_flux = learner.cumulative_comparator_flux();
                let pre_comps_len = learner.active_comparator_count();
                let all_suspended = learner
                    .editable()
                    .economy()
                    .comparators()
                    .iter()
                    .all(|comp| {
                        let tp = usize::from(comp.target_port);
                        if !learner.channel_is_grounded(tp) {
                            return true;
                        }
                        let mask = comp.primary_channel_mask | comp.alt_channel_mask;
                        (0..64u32).any(|b| {
                            (mask & (1u64 << b)) != 0 && !learner.channel_is_grounded(b as usize)
                        })
                    });

                let seg_report: SleepSegmentReport = learner.run_sleep_segment(seg_ticks);
                executed_segments += 1;

                let (post_port_scorers, _) = snapshot_port_and_comp_scorers(&learner);
                let null_frozen = post_port_scorers
                    .iter()
                    .zip(pre_port_scorers.iter())
                    .all(|(post, pre)| post.3 == pre.3);
                let scorers_unmutated = if seg_report.sleep_excisions == 0 {
                    post_port_scorers == pre_port_scorers
                } else {
                    post_port_scorers.iter().enumerate().all(|(p, post)| {
                        *post == pre_port_scorers[p]
                            || pre_comp_scorers
                                .iter()
                                .any(|(tp, cs)| usize::from(*tp) == p && cs == post)
                    })
                };
                if !null_frozen || !scorers_unmutated {
                    i6_ok = false;
                }
                if pre_comps_len > 0
                    && all_suspended
                    && ((learner.cumulative_comparator_flux() - pre_comp_flux).abs() > 1e-12
                        || seg_report.sleep_excisions > 0)
                {
                    i7_ok = false;
                }

                if seg_report.sleep_excisions > 0 || task.planted.is_some() {
                    let post_labels = get_or_refresh_labels(
                        &learner,
                        &mut cached_epoch,
                        &mut cached_labels,
                        true,
                    );
                    let audit = audit_sleep_segment_oracle(
                        &pre_labels,
                        &post_labels,
                        &seg_report.composed_old_to_new,
                    );
                    wrongful_excisions += audit.wrongful_excisions;
                    oracle_correct_port_locks_lost += audit.oracle_correct_port_locks_lost;

                    let elapsed_after = learner
                        .compute_ledger()
                        .total_substrate_ticks()
                        .saturating_sub(start_ticks);

                    if task.planted.is_some() {
                        let still_spurious =
                            planted_spurious_still_present(&post_labels, task.target_port);
                        if still_spurious {
                            pl_spurious_survival_segments += 1;
                        } else if !pl_excised {
                            pl_excised = true;
                            pl_segments_to_excise = Some(executed_segments);
                            pl_refutation_wake_ticks = Some(env_steps);
                            pl_refutation_substrate_ticks = Some(elapsed_after);
                        }
                        if !planted_spurious_cycle_present(&post_labels, task.target_port) {
                            pl_spurious_extinguished = true;
                        }
                    }

                    if task.planted.is_none() {
                        let mut still_incorrect = BTreeSet::new();
                        for c_lbl in &post_labels.comparators {
                            if !c_lbl.primary_oracle_correct || !c_lbl.alt_oracle_correct {
                                still_incorrect.insert(c_lbl.sub_node);
                            }
                        }
                        let gone: Vec<NodeId> = tracked_incorrect
                            .keys()
                            .filter(|id| !still_incorrect.contains(id))
                            .copied()
                            .collect();
                        for id in gone {
                            if let Some(born_at) = tracked_incorrect.remove(&id) {
                                spontaneous_incorrect_refuted += 1;
                                spontaneous_refutation_latencies
                                    .push(elapsed_after.saturating_sub(born_at));
                            }
                        }
                    }
                } else if task.planted.is_none() {
                    // No sleep edits => topology and oracle labels unchanged (`0` wrongful excisions).
                    cached_epoch = learner.editable().structure_epoch();
                }
            } else {
                learner.record_skipped_sleep_segment();
            }
        }
    }

    let end_ledger = learner.compute_ledger();
    let episode_ticks = end_ledger
        .total_substrate_ticks()
        .saturating_sub(start_ticks);
    let trace = learner
        .take_epistemic_audit()
        .expect("epistemic audit enabled");
    let cons = verify_epistemic_mdl_conservation(&trace, &learner, episode_ticks);
    let epistemic_mdl_err = cons
        .flux_mdl_err_bits_per_symbol
        .max(cons.energy_flux_err_bits_per_symbol);

    let end_labels = get_or_refresh_labels(
        &learner,
        &mut cached_epoch,
        &mut cached_labels,
        task.planted.is_some(),
    );
    let recoverable_bits_at_end = compute_recoverable_comparator_bits(
        learner.editable().circuit(),
        learner.editable().economy().comparators(),
        &end_labels,
        econ_cfg.split_code_tax,
    );
    if task.planted.is_some() {
        if !planted_spurious_still_present(&end_labels, task.target_port) {
            pl_excised = true;
        }
        if !planted_spurious_cycle_present(&end_labels, task.target_port) {
            pl_spurious_extinguished = true;
        }
    }
    let frozen = evaluate_frozen_window(
        &learner,
        &env,
        task.target_port,
        w_obs,
        econ_cfg.split_code_tax,
    );

    let tel = learner.telemetry();
    let sleep_telemetry = learner.sleep_telemetry();
    let facts_forgone = episode_ticks.saturating_sub(env_steps);
    let final_circuit_code_bits =
        circuit_code_bits_with_tax(learner.editable().circuit(), 0, econ_cfg.split_code_tax);

    let outcome = ArmRunOutcome {
        pl_settled,
        episode_ticks,
        env_steps,
        facts_forgone,
        wake_preds_prefix,
        wake_obs_prefix,
        final_circuit_code_bits,
        final_node_count: tel.final_node_count,
        cumulative_net_flux: tel.cumulative_net_flux,
        cumulative_delta_l_epistemic_bits: tel.null_calibrated_mdl_delta_bits,
        cumulative_delta_l_epistemic_per_tick: tel.null_calibrated_mdl_delta_bits
            / (episode_ticks.max(1) as f64),
        frozen,
        final_port_oracle_correct: end_labels
            .oracle_correct_ports
            .get(usize::from(task.target_port))
            .copied()
            .unwrap_or(false),
        final_active_comparators: tel.active_comparator_count,
        epistemic_mdl_err,
        episode_total_node_evals: end_ledger
            .total_node_evals()
            .saturating_sub(start_ledger.total_node_evals()),
        episode_live_step_node_evals: end_ledger
            .live_step_node_evals
            .saturating_sub(start_ledger.live_step_node_evals),
        episode_candidate_replay_node_evals: end_ledger
            .candidate_replay_node_evals
            .saturating_sub(start_ledger.candidate_replay_node_evals),
        episode_sensitivity_node_evals: end_ledger
            .sensitivity_node_evals
            .saturating_sub(start_ledger.sensitivity_node_evals),
        cliff: CliffCountersSummary::from(&tel),
        sleep_telemetry,
        first_onset_wake_tick,
        onset_has_incorrect_comp,
        onset_wrong_primary,
        onset_wrong_alt,
        any_segment_has_incorrect_comp,
        recoverable_bits_at_onset,
        recoverable_bits_at_end,
        wrongful_excisions,
        oracle_correct_port_locks_lost,
        i6_ok,
        i7_ok,
        pl_excised,
        pl_spurious_extinguished,
        pl_spurious_survival_segments,
        pl_segments_to_excise,
        pl_refutation_wake_ticks,
        pl_refutation_substrate_ticks,
        spontaneous_incorrect_born,
        spontaneous_incorrect_refuted,
        spontaneous_refutation_latencies,
        checkpoints_by_wake_step,
        dream_probe,
    };
    (outcome, traj)
}

#[allow(dead_code)]
pub(crate) struct PairedSeedResult {
    pub(crate) wake: ArmRunOutcome,
    pub(crate) sa: ArmRunOutcome,
    pub(crate) sb: ArmRunOutcome,
    pub(crate) i2_sa_pre_onset_ok: bool,
    pub(crate) i2_sb_pre_onset_ok: bool,
    pub(crate) i2_sa_no_onset_exact: Option<bool>,
    pub(crate) i2_sb_no_onset_exact: Option<bool>,
    pub(crate) sensitivity_runs: Vec<(SleepSchedule, u64, ArmRunOutcome)>,
}

fn check_i2_pre_onset(wake: &ArmRunOutcome, sleep: &ArmRunOutcome) -> (bool, Option<bool>) {
    let prefix_limit = wake
        .wake_preds_prefix
        .len()
        .min(sleep.wake_preds_prefix.len());
    let pre_len = sleep
        .first_onset_wake_tick
        .unwrap_or(prefix_limit as u64)
        .min(prefix_limit as u64) as usize;
    let pre_ok = wake.wake_preds_prefix[..pre_len] == sleep.wake_preds_prefix[..pre_len]
        && wake.wake_obs_prefix[..pre_len] == sleep.wake_obs_prefix[..pre_len];
    let no_onset_exact = if sleep.sleep_telemetry.sleep_segments_executed == 0 {
        Some(
            pre_ok
                && wake.final_circuit_code_bits.to_bits()
                    == sleep.final_circuit_code_bits.to_bits()
                && wake.cumulative_net_flux.to_bits() == sleep.cumulative_net_flux.to_bits(),
        )
    } else {
        None
    };
    (pre_ok, no_onset_exact)
}

pub(crate) fn run_paired_task_seed(
    task: &M4aTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
    include_sensitivity: bool,
) -> PairedSeedResult {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig::default();
    let w_obs = observation_horizon(&econ_cfg, &growth_cfg) as u64;
    let run_dream =
        include_sensitivity && matches!(task.family, M4aTaskFamily::Sp | M4aTaskFamily::Pl);

    let (mut wake, traj_opt) = run_arm_episode_core(
        task,
        spec,
        oracle,
        seed,
        SleepSchedule::None,
        None,
        &[],
        Some(task.horizon as usize),
        false,
        None,
        None,
        true,
    );
    let mut traj = traj_opt.expect("wake trajectory captured for paired run");
    let wake_node_evals = wake.episode_total_node_evals;

    let mut sa = if let Some(fork) = traj.sa_fork.take() {
        run_arm_episode_core(
            task,
            spec,
            oracle,
            seed,
            SleepSchedule::ConsistencyOnly,
            None,
            &[],
            Some(task.horizon as usize),
            run_dream,
            Some(wake_node_evals),
            Some(fork),
            false,
        )
        .0
    } else {
        let mut cloned = wake.clone();
        cloned
            .sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator = traj.sa_skipped;
        cloned
    };

    let mut sb = if let Some(fork) = traj.sb_fork.take() {
        run_arm_episode_core(
            task,
            spec,
            oracle,
            seed,
            SleepSchedule::ConsistencyReplay,
            None,
            &[],
            Some(task.horizon as usize),
            false,
            Some(wake_node_evals),
            Some(fork),
            false,
        )
        .0
    } else {
        let mut cloned = wake.clone();
        cloned
            .sleep_telemetry
            .sleep_segment_skipped_no_scoreable_comparator = traj.sb_skipped;
        cloned
    };

    let checkpoints = [sa.env_steps, sb.env_steps];
    wake.checkpoints_by_wake_step =
        traj.resolve_checkpoints(&checkpoints, econ_cfg, task.target_port, w_obs);

    let (i2_sa_pre_onset_ok, i2_sa_no_onset_exact) = check_i2_pre_onset(&wake, &sa);
    let (i2_sb_pre_onset_ok, i2_sb_no_onset_exact) = check_i2_pre_onset(&wake, &sb);
    // Drop large prefix vectors once I2 is verified to keep memory compact across 500 seeds.
    wake.wake_preds_prefix.clear();
    wake.wake_preds_prefix.shrink_to_fit();
    wake.wake_obs_prefix.clear();
    wake.wake_obs_prefix.shrink_to_fit();

    sa.wake_preds_prefix.clear();
    sa.wake_preds_prefix.shrink_to_fit();
    sa.wake_obs_prefix.clear();
    sa.wake_obs_prefix.shrink_to_fit();
    sb.wake_preds_prefix.clear();
    sb.wake_preds_prefix.shrink_to_fit();
    sb.wake_obs_prefix.clear();
    sb.wake_obs_prefix.shrink_to_fit();

    let mut sensitivity_runs = Vec::new();
    if include_sensitivity && matches!(task.family, M4aTaskFamily::Sp | M4aTaskFamily::Pl) {
        for &w_sleep in &SENSITIVITY_SLEEP_WINDOWS {
            if w_sleep == 256 {
                continue;
            }
            for schedule in [
                SleepSchedule::ConsistencyOnly,
                SleepSchedule::ConsistencyReplay,
            ] {
                let res = run_arm_episode(
                    task,
                    spec,
                    oracle,
                    seed,
                    schedule,
                    Some(w_sleep),
                    &[],
                    None,
                    false,
                    Some(wake_node_evals),
                );
                sensitivity_runs.push((schedule, w_sleep, res));
            }
        }
    }

    PairedSeedResult {
        wake,
        sa,
        sb,
        i2_sa_pre_onset_ok,
        i2_sb_pre_onset_ok,
        i2_sa_no_onset_exact,
        i2_sb_no_onset_exact,
        sensitivity_runs,
    }
}

pub(crate) fn sleep_over_wake_node_eval_ratio(wake: &ArmRunOutcome, sleep: &ArmRunOutcome) -> f64 {
    let wake_active = wake
        .episode_candidate_replay_node_evals
        .saturating_add(wake.episode_sensitivity_node_evals);
    let sleep_active = sleep
        .episode_candidate_replay_node_evals
        .saturating_add(sleep.episode_sensitivity_node_evals);
    let passive_live_only = sleep_active <= wake_active
        && sleep.episode_candidate_replay_node_evals <= wake.episode_candidate_replay_node_evals
        && sleep.episode_sensitivity_node_evals <= wake.episode_sensitivity_node_evals
        && sleep.episode_live_step_node_evals > wake.episode_live_step_node_evals;
    let denom = if passive_live_only {
        wake.episode_total_node_evals.max(
            sleep
                .episode_live_step_node_evals
                .saturating_add(wake_active),
        )
    } else {
        wake.episode_total_node_evals
    }
    .max(1) as f64;
    (sleep.episode_total_node_evals as f64) / denom
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structural::{
        build_autonomous_ring_source, run_wake_sleep_episode_audited, splice_comparator_onto_port,
    };
    use crate::substrate::{Primitive, SignalSink, Width, WireDelayMode};
    use crate::verify_m4a::tasks::m4a0_task_registry;

    #[test]
    fn holdout_and_confirmation_guards_reject_blocked_ranges() {
        for blocked in [
            10_000u64, 20_200, 20_300, 20_400, 20_500, 30_000, 40_000, 50_000, 50_100, 60_000,
            60_100,
        ] {
            assert!(check_explore_m4a_seed_range_holdout(blocked, 20).is_err());
            assert!(check_explore_m4a_seed_range_holdout(blocked + 19, 1).is_err());
            assert!(check_explore_m4a_seed_range_holdout(blocked - 5, 10).is_err());
            assert!(check_explore_m4a_seed_range_holdout(blocked, 0).is_err());
        }
        for interior in [
            20_250u64, 20_299, 20_350, 20_399, 20_450, 20_499, 20_550, 20_599, 50_150, 50_199,
            60_020, 60_099, 60_120, 60_199,
        ] {
            assert!(check_explore_m4a_seed_range_holdout(interior, 1).is_err());
        }
        for safe in [
            0u64, 20, 520, 9_980, 10_020, 20_180, 20_600, 29_980, 30_020, 59_980, 60_200,
        ] {
            assert!(
                check_explore_m4a_seed_range_holdout(safe, 20).is_ok(),
                "expected safe seed range at {safe}..+20"
            );
        }
    }

    #[test]
    fn recoverable_bits_helper_isolates_oracle_incorrect_comparator_structure() {
        let motif = [0u64, 1, 0, 1, 0, 0];
        let spec = crate::env::GeneratorConfig::T1_PeriodicMotif {
            motif: motif.to_vec(),
        }
        .build(Width::BITS_1)
        .unwrap()
        .to_finite_state_spec()
        .unwrap();
        let oracle = PortLanguageOracle::from_clean_spec(&spec);

        let mut c_spurious = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let (_, _, pri_src) = build_autonomous_ring_source(&mut c_spurious, 6, &motif);
        c_spurious.connect(pri_src, SignalSink::BoundaryOut(0));
        let (_, _, alt_src) = build_autonomous_ring_source(&mut c_spurious, 2, &[0, 1]);
        let sp = splice_comparator_onto_port(&mut c_spurious, 0, alt_src).unwrap();
        let mut ed_s =
            crate::structural::EditableCircuit::new(c_spurious, EconomyConfig::default()).unwrap();
        ed_s.register_comparator(sp.sub_node, sp.eqz_node, 0, 0, 0)
            .unwrap();
        let l_spurious =
            ArkheLearner::from_editable(ed_s, GrowthConfig::default(), SeedBank::new(1)).unwrap();
        let lbl_spurious = label_learner_oracle(&l_spurious, &spec, &oracle);
        let recov_spurious = compute_recoverable_comparator_bits(
            l_spurious.editable().circuit(),
            l_spurious.editable().economy().comparators(),
            &lbl_spurious,
            true,
        );
        assert!(
            recov_spurious > 0.0,
            "spurious comparator must yield positive recoverable bits, got {recov_spurious}"
        );

        let mut c_clean = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
        let (_, _, pri2) = build_autonomous_ring_source(&mut c_clean, 6, &motif);
        c_clean.connect(pri2, SignalSink::BoundaryOut(0));
        let (_, _, alt2) = build_autonomous_ring_source(&mut c_clean, 6, &motif);
        let sp2 = splice_comparator_onto_port(&mut c_clean, 0, alt2).unwrap();
        let mut ed_c =
            crate::structural::EditableCircuit::new(c_clean, EconomyConfig::default()).unwrap();
        ed_c.register_comparator(sp2.sub_node, sp2.eqz_node, 0, 0, 0)
            .unwrap();
        let l_clean =
            ArkheLearner::from_editable(ed_c, GrowthConfig::default(), SeedBank::new(1)).unwrap();
        let lbl_clean = label_learner_oracle(&l_clean, &spec, &oracle);
        let recov_clean = compute_recoverable_comparator_bits(
            l_clean.editable().circuit(),
            l_clean.editable().economy().comparators(),
            &lbl_clean,
            true,
        );
        assert_eq!(recov_clean, 0.0);
    }

    #[test]
    fn episode_runner_matches_canonical_run_wake_sleep_episode_audited() {
        let tasks = m4a0_task_registry();
        let task = tasks
            .iter()
            .find(|t| {
                t.kind == M4aTaskKind::SpMultiViewPeriodic
                    && t.width == Width::BITS_2
                    && t.regime == M4aRegime::Clean
            })
            .unwrap();
        let mut short_task = task.clone();
        short_task.horizon = 1_024;
        let spec = short_task.to_clean_finite_state_spec().unwrap();
        let oracle = PortLanguageOracle::from_clean_spec(&spec);

        for schedule in [
            SleepSchedule::None,
            SleepSchedule::ConsistencyOnly,
            SleepSchedule::ConsistencyReplay,
        ] {
            let sb = SeedBank::new(5);
            let mut env_ref = short_task.build_environment(sb).unwrap();
            let mut learner_ref = ArkheLearner::new_with_config(
                short_task.width,
                3,
                short_task.wire_delay,
                EconomyConfig::default(),
                GrowthConfig {
                    sleep_schedule: schedule,
                    ..GrowthConfig::default()
                },
                sb,
            )
            .unwrap();
            let (rep_ref, cons_ref) = run_wake_sleep_episode_audited(
                &mut learner_ref,
                &mut env_ref,
                short_task.horizon,
                64,
                short_task.horizon * 100,
            );

            let out = run_arm_episode(
                &short_task,
                &spec,
                &oracle,
                5,
                schedule,
                None,
                &[],
                Some(short_task.horizon as usize),
                false,
                None,
            );

            assert_eq!(out.episode_ticks, rep_ref.total_substrate_ticks);
            assert_eq!(out.env_steps, rep_ref.env_steps);
            assert_eq!(out.wake_preds_prefix, rep_ref.wake_predictions);
            assert_eq!(out.wake_obs_prefix, rep_ref.wake_observations);
            assert_eq!(out.sleep_telemetry, rep_ref.sleep_telemetry);
            assert_eq!(
                out.episode_total_node_evals,
                rep_ref.compute_ledger.total_node_evals()
            );
            assert_eq!(
                out.cumulative_net_flux.to_bits(),
                learner_ref.cumulative_net_flux().to_bits()
            );
            assert!(
                out.epistemic_mdl_err <= CONSERVATION_TOL
                    && cons_ref.flux_mdl_err_bits_per_symbol <= CONSERVATION_TOL
            );
        }
    }

    #[test]
    fn paired_m4a_single_seed_determinism_and_invariants() {
        let tasks = m4a0_task_registry();
        assert_eq!(tasks.len(), 36);
        for task in &tasks {
            let spec = task.to_clean_finite_state_spec().unwrap();
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            let pair = run_paired_task_seed(task, &spec, &oracle, 0, false);
            for arm in [&pair.wake, &pair.sa, &pair.sb] {
                assert!(arm.epistemic_mdl_err <= CONSERVATION_TOL, "{}", task.id);
                let expected_ticks = if arm.pl_settled { task.horizon } else { 0 };
                assert_eq!(arm.episode_ticks, expected_ticks, "{}", task.id);
            }
            assert!(
                pair.i2_sa_pre_onset_ok && pair.i2_sb_pre_onset_ok,
                "{}",
                task.id
            );
            assert!(pair.sa.i6_ok && pair.sb.i6_ok, "{}", task.id);
            assert!(pair.sa.i7_ok && pair.sb.i7_ok, "{}", task.id);
        }

        // Verify deterministic reproducibility across repeated paired executions on SP, PL, and CT.
        for kind in [
            M4aTaskKind::SpPeriod6LagRedundancy,
            M4aTaskKind::Pl1ShortCycle,
            M4aTaskKind::Ct1ExogenousLfsr,
        ] {
            let task = tasks
                .iter()
                .find(|t| {
                    t.kind == kind && t.width == Width::BITS_1 && t.regime == M4aRegime::Clean
                })
                .unwrap();
            let spec = task.to_clean_finite_state_spec().unwrap();
            let oracle = PortLanguageOracle::from_clean_spec(&spec);
            let r1 = run_paired_task_seed(task, &spec, &oracle, 3, false);
            let r2 = run_paired_task_seed(task, &spec, &oracle, 3, false);
            assert_eq!(
                r1.sa.cumulative_net_flux.to_bits(),
                r2.sa.cumulative_net_flux.to_bits()
            );
            assert_eq!(
                r1.sb.cumulative_net_flux.to_bits(),
                r2.sb.cumulative_net_flux.to_bits()
            );
            assert_eq!(r1.sa.final_node_count, r2.sa.final_node_count);
            assert_eq!(r1.sb.final_node_count, r2.sb.final_node_count);
        }
        let _ = Primitive::Eqz;
    }

    #[test]
    fn explore_trajectory_sharing_is_bit_identical_to_cold_execution() {
        let tasks = m4a0_task_registry();
        // Cover zero-onset reuse (CT1 / MV_Lfsr noisy S-A), late-onset spontaneous (SP k=2),
        // and planted falsification (PL1).
        for &(kind, regime) in &[
            (M4aTaskKind::Ct1ExogenousLfsr, M4aRegime::Clean),
            (M4aTaskKind::SpPeriod6LagRedundancy, M4aRegime::Noisy),
            (M4aTaskKind::Pl1ShortCycle, M4aRegime::Clean),
        ] {
            let task = tasks
                .iter()
                .find(|t| t.kind == kind && t.width == Width::BITS_2 && t.regime == regime)
                .or_else(|| {
                    tasks
                        .iter()
                        .find(|t| t.kind == kind && t.width == Width::BITS_1 && t.regime == regime)
                })
                .expect("representative task exists");
            let spec = task.to_clean_finite_state_spec().unwrap();
            let oracle = PortLanguageOracle::from_clean_spec(&spec);

            let paired = run_paired_task_seed(task, &spec, &oracle, 2, false);
            let cold_wake = run_arm_episode(
                task,
                &spec,
                &oracle,
                2,
                SleepSchedule::None,
                None,
                &[paired.sa.env_steps, paired.sb.env_steps],
                None,
                false,
                None,
            );
            let cold_sa = run_arm_episode(
                task,
                &spec,
                &oracle,
                2,
                SleepSchedule::ConsistencyOnly,
                None,
                &[],
                None,
                false,
                Some(cold_wake.episode_total_node_evals),
            );
            let cold_sb = run_arm_episode(
                task,
                &spec,
                &oracle,
                2,
                SleepSchedule::ConsistencyReplay,
                None,
                &[],
                None,
                false,
                Some(cold_wake.episode_total_node_evals),
            );

            for (label, shared, cold) in [
                ("wake", &paired.wake, &cold_wake),
                ("sa", &paired.sa, &cold_sa),
                ("sb", &paired.sb, &cold_sb),
            ] {
                assert_eq!(shared.episode_ticks, cold.episode_ticks, "{kind:?} {label}");
                assert_eq!(shared.env_steps, cold.env_steps, "{kind:?} {label}");
                assert_eq!(
                    shared.episode_total_node_evals, cold.episode_total_node_evals,
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.episode_live_step_node_evals, cold.episode_live_step_node_evals,
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.episode_candidate_replay_node_evals,
                    cold.episode_candidate_replay_node_evals,
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.episode_sensitivity_node_evals, cold.episode_sensitivity_node_evals,
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.cumulative_net_flux.to_bits(),
                    cold.cumulative_net_flux.to_bits(),
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.final_circuit_code_bits.to_bits(),
                    cold.final_circuit_code_bits.to_bits(),
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.frozen.eval_l_epistemic_bits.to_bits(),
                    cold.frozen.eval_l_epistemic_bits.to_bits(),
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.sleep_telemetry, cold.sleep_telemetry,
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.wrongful_excisions, cold.wrongful_excisions,
                    "{kind:?} {label}"
                );
                assert_eq!(shared.pl_excised, cold.pl_excised, "{kind:?} {label}");
                assert_eq!(
                    shared.first_onset_wake_tick, cold.first_onset_wake_tick,
                    "{kind:?} {label}"
                );
                assert_eq!(
                    shared.checkpoints_by_wake_step.keys().collect::<Vec<_>>(),
                    cold.checkpoints_by_wake_step.keys().collect::<Vec<_>>(),
                    "{kind:?} {label}"
                );
                for (step, cp_shared) in &shared.checkpoints_by_wake_step {
                    let cp_cold = &cold.checkpoints_by_wake_step[step];
                    assert_eq!(
                        cp_shared.cumulative_net_flux.to_bits(),
                        cp_cold.cumulative_net_flux.to_bits(),
                        "{kind:?} {label} cp {step}"
                    );
                    assert_eq!(
                        cp_shared.frozen.eval_l_epistemic_bits.to_bits(),
                        cp_cold.frozen.eval_l_epistemic_bits.to_bits(),
                        "{kind:?} {label} cp {step}"
                    );
                }
            }
        }
    }
}
