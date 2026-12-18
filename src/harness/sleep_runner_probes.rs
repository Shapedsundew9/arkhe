//! Cone inspection, frozen-window evaluation, dream probes, and PL prefix settling.

use std::collections::{BTreeSet, VecDeque};

use rand_core::Rng;

use crate::baselines::{PredictorBaseline, TickBudget};
use crate::env::{FiniteStateGenerator, FiniteStateSpec, NoisyEnvironment};
use crate::harness::oracle::{
    CircuitOracleLabels, PortLanguageOracle, detect_loopback_attractor, extract_derivation_circuit,
    label_learner_oracle,
};
use crate::harness::tasks::M4aTaskSpec;
use crate::metrics::{PointForecastScorer, circuit_code_bits_with_tax, facts_code_bits};
use crate::rng::{SeedBank, StreamDomain};
use crate::structural::surgery::register_mapping;
use crate::structural::{
    ArkheLearner, SleepSchedule, cone_channel_mask, excise_comparator_branch, observation_horizon,
};
use crate::substrate::{Circuit, NodeId, ScalarState, SignalSink, SignalSource};

use super::{
    DREAM_LANE_COUNT, DREAM_LANE_MAX_STEPS, DreamProbeCounts, FrozenEvalMetrics,
    MAX_PL_SETTLE_TICKS,
};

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
pub(super) fn evaluate_frozen_window_state(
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

pub(super) fn evaluate_frozen_window(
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

pub(super) fn snapshot_port_and_comp_scorers(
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

pub(super) fn run_perturbed_dream_probe(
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

pub(super) fn scoreable_comparator_incorrect_flags(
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

pub(super) fn planted_spurious_still_present(
    labels: &CircuitOracleLabels,
    target_port: u16,
) -> bool {
    labels
        .comparators
        .iter()
        .any(|c| c.target_port == target_port && !c.alt_oracle_correct)
}

pub(super) fn planted_spurious_cycle_present(
    labels: &CircuitOracleLabels,
    target_port: u16,
) -> bool {
    labels
        .comparators
        .iter()
        .any(|c| c.target_port == target_port && c.alt_is_spurious_cycle)
}

pub(super) fn settle_pl_prefix(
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
