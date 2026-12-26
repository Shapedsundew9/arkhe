use super::*;

fn compute_cyclic_nodes(staged: &Circuit) -> Vec<bool> {
    let n = staged.node_count();
    let mut adj = vec![Vec::new(); n];
    for edge in staged.edges() {
        if let (SignalSource::NodeOut { node: u, .. }, SignalSink::NodeIn { node: v, .. }) =
            (edge.src, edge.dst)
            && u.index() < n
            && v.index() < n
        {
            adj[u.index()].push(v.index());
        }
    }
    let mut is_cyclic = vec![false; n];
    let mut visited = vec![false; n];
    let mut stack = Vec::new();
    for start in 0..n {
        visited.fill(false);
        stack.clear();
        stack.extend_from_slice(&adj[start]);
        while let Some(curr) = stack.pop() {
            if curr == start {
                is_cyclic[start] = true;
                break;
            }
            if !visited[curr] {
                visited[curr] = true;
                stack.extend_from_slice(&adj[curr]);
            }
        }
    }
    is_cyclic
}

fn acyclic_register_depth(
    staged: &Circuit,
    is_surviving_node: &[bool],
    is_cyclic_node: &[bool],
    stop_at_surviving: bool,
) -> usize {
    fn rec(
        circuit: &Circuit,
        node: NodeId,
        is_surviving_node: &[bool],
        is_cyclic_node: &[bool],
        stop_at_surviving: bool,
        memo: &mut [Option<usize>],
        on_path: &mut [bool],
    ) -> usize {
        let idx = node.index();
        if (stop_at_surviving && is_surviving_node.get(idx).copied().unwrap_or(false))
            || is_cyclic_node.get(idx).copied().unwrap_or(false)
            || on_path[idx]
        {
            return 0;
        }
        if let Some(cached) = memo[idx] {
            return cached;
        }
        on_path[idx] = true;
        let self_reg = usize::from(circuit.nodes()[idx].is_stateful());
        let is_tph = circuit.wire_delay() == WireDelayMode::TicksPerHop;
        let mut max_up = 0usize;
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                && dst == node
            {
                let hop_regs = if is_tph { usize::from(edge.hops) } else { 0 };
                let up = match edge.src {
                    SignalSource::BoundaryIn(_) => hop_regs,
                    SignalSource::NodeOut { node: src, .. } => {
                        hop_regs
                            + rec(
                                circuit,
                                src,
                                is_surviving_node,
                                is_cyclic_node,
                                stop_at_surviving,
                                memo,
                                on_path,
                            )
                    }
                };
                max_up = max_up.max(up);
            }
        }
        on_path[idx] = false;
        let depth = self_reg + max_up;
        memo[idx] = Some(depth);
        depth
    }

    let n = staged.node_count();
    let mut memo = vec![None; n];
    let mut on_path = vec![false; n];
    let mut max_depth = 0usize;
    for idx in 0..n {
        if !is_surviving_node[idx] && !is_cyclic_node[idx] {
            max_depth = max_depth.max(rec(
                staged,
                NodeId(u32::try_from(idx).expect("node index fits in u32")),
                is_surviving_node,
                is_cyclic_node,
                stop_at_surviving,
                &mut memo,
                &mut on_path,
            ));
        }
    }
    if staged.wire_delay() == WireDelayMode::TicksPerHop {
        for edge in staged.edges() {
            if edge.hops > 0
                && matches!(edge.dst, SignalSink::BoundaryOut(_))
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && !is_surviving_node.get(src.index()).copied().unwrap_or(false)
                && !is_cyclic_node.get(src.index()).copied().unwrap_or(false)
            {
                let d = memo[src.index()].unwrap_or(0) + usize::from(edge.hops);
                max_depth = max_depth.max(d);
            }
        }
    }
    max_depth
}

fn non_surviving_depends_on_surviving_cyclic(
    staged: &Circuit,
    is_surviving_node: &[bool],
    is_cyclic_node: &[bool],
    protected_new_node: Option<NodeId>,
) -> bool {
    let n = staged.node_count();
    let mut incoming = vec![Vec::new(); n];
    for edge in staged.edges() {
        if let (SignalSource::NodeOut { node: src, .. }, SignalSink::NodeIn { node: dst, .. }) =
            (edge.src, edge.dst)
            && src.index() < n
            && dst.index() < n
        {
            incoming[dst.index()].push(src.index());
        }
    }

    let mut visited = vec![false; n];
    let mut stack = Vec::new();
    for (idx, seen) in visited.iter_mut().enumerate() {
        if !is_surviving_node.get(idx).copied().unwrap_or(false)
            && !is_cyclic_node.get(idx).copied().unwrap_or(false)
            && staged.nodes()[idx].is_stateful()
        {
            *seen = true;
            stack.push(idx);
        }
    }
    if staged.wire_delay() == WireDelayMode::TicksPerHop {
        for edge in staged.edges() {
            if edge.hops == 0 {
                continue;
            }
            let incident_to_protected = protected_new_node.is_some_and(|p_node| {
                matches!(edge.src, SignalSource::NodeOut { node, .. } if node == p_node)
                    || matches!(edge.dst, SignalSink::NodeIn { node, .. } if node == p_node)
            });
            let cyclic_internal = match (edge.src, edge.dst) {
                (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) => {
                    is_cyclic_node.get(s.index()).copied().unwrap_or(false)
                        && is_cyclic_node.get(d.index()).copied().unwrap_or(false)
                }
                _ => false,
            };
            if incident_to_protected || cyclic_internal {
                continue;
            }
            let feeds_non_surviving_acyclic = match edge.dst {
                SignalSink::NodeIn { node: dst, .. } => {
                    let dst_idx = dst.index();
                    dst_idx < n
                        && !is_surviving_node.get(dst_idx).copied().unwrap_or(false)
                        && !is_cyclic_node.get(dst_idx).copied().unwrap_or(false)
                }
                SignalSink::BoundaryOut(_) => matches!(
                    edge.src,
                    SignalSource::NodeOut { node: src, .. }
                        if src.index() < n
                            && !is_surviving_node.get(src.index()).copied().unwrap_or(false)
                            && !is_cyclic_node.get(src.index()).copied().unwrap_or(false)
                ),
            };
            if feeds_non_surviving_acyclic
                && let SignalSource::NodeOut { node: src, .. } = edge.src
                && src.index() < n
            {
                let src_idx = src.index();
                if is_surviving_node.get(src_idx).copied().unwrap_or(false)
                    && is_cyclic_node.get(src_idx).copied().unwrap_or(false)
                {
                    return true;
                }
                if !is_cyclic_node.get(src_idx).copied().unwrap_or(false) && !visited[src_idx] {
                    visited[src_idx] = true;
                    stack.push(src_idx);
                }
            }
        }
    }

    while let Some(curr) = stack.pop() {
        for &src in &incoming[curr] {
            let src_surviving = is_surviving_node.get(src).copied().unwrap_or(false);
            let src_cyclic = is_cyclic_node.get(src).copied().unwrap_or(false);
            if src_surviving && src_cyclic {
                return true;
            }
            if !src_cyclic && !visited[src] {
                visited[src] = true;
                stack.push(src);
            }
        }
    }
    false
}

pub(super) struct PrimingPlan {
    is_surviving_node: Vec<bool>,
    is_cyclic_node: Vec<bool>,
    prime_start: usize,
    pub(super) prime_steps: usize,
}

pub(super) enum PrimingPlanOutcome {
    NotNeeded,
    Ready(PrimingPlan),
    Unavailable,
}

pub(super) fn plan_non_surviving_register_priming(
    staged: &Circuit,
    old_to_new: &[Option<NodeId>],
    protected_new_node: Option<NodeId>,
    obs_window: &ObservationWindow,
    structure_epoch: u64,
    start_idx: usize,
    eval_start_idx: usize,
) -> PrimingPlanOutcome {
    if start_idx == 0 {
        return PrimingPlanOutcome::NotNeeded;
    }
    let n = staged.node_count();
    let mut is_surviving_node = vec![false; n];
    for mapped in old_to_new.iter().flatten() {
        if mapped.index() < n {
            is_surviving_node[mapped.index()] = true;
        }
    }
    if let Some(p_node) = protected_new_node
        && p_node.index() < n
    {
        is_surviving_node[p_node.index()] = true;
    }
    let is_cyclic_node = compute_cyclic_nodes(staged);
    let d_new = acyclic_register_depth(staged, &is_surviving_node, &is_cyclic_node, true);
    if eval_start_idx.saturating_sub(start_idx) >= d_new {
        return PrimingPlanOutcome::NotNeeded;
    }

    let prime_start_new = start_idx.saturating_sub(d_new);
    let has_new_snapshot = obs_window
        .state_snapshot_at(prime_start_new)
        .is_some_and(|(snap_epoch, _)| snap_epoch == structure_epoch);
    let prime_start = if has_new_snapshot {
        prime_start_new
    } else {
        if non_surviving_depends_on_surviving_cyclic(
            staged,
            &is_surviving_node,
            &is_cyclic_node,
            protected_new_node,
        ) {
            return PrimingPlanOutcome::Unavailable;
        }
        let d_full = acyclic_register_depth(staged, &is_surviving_node, &is_cyclic_node, false);
        start_idx.saturating_sub(d_full)
    };
    let prime_steps = start_idx.saturating_sub(prime_start);
    if prime_steps == 0 {
        return PrimingPlanOutcome::NotNeeded;
    }

    PrimingPlanOutcome::Ready(PrimingPlan {
        is_surviving_node,
        is_cyclic_node,
        prime_start,
        prime_steps,
    })
}

pub(super) fn map_snapshot_regs_into(
    reg_map: &[Option<usize>],
    snap_regs: &[u64],
    dst: &mut [u64],
) {
    for (old_r, new_r) in reg_map.iter().enumerate() {
        if let Some(nr) = new_r
            && old_r < snap_regs.len()
            && *nr < dst.len()
        {
            dst[*nr] = snap_regs[old_r];
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn prime_non_surviving_registers_with_plan(
    plan: &PrimingPlan,
    staged: &Circuit,
    staged_compiled: &CompiledCircuit,
    reg_map: &[Option<usize>],
    protected_new_node: Option<NodeId>,
    obs_window: &ObservationWindow,
    start_idx: usize,
    regs: &mut [u64],
    audit: &mut GrowthEvalAudit,
    seed_shadow_at: impl FnOnce(usize, &mut ScalarState) -> bool,
) -> bool {
    let mut is_untouched_reg = vec![false; regs.len()];
    for nr in reg_map.iter().flatten().copied() {
        if nr < is_untouched_reg.len() {
            is_untouched_reg[nr] = true;
        }
    }
    let mut exp_reg = 0usize;
    for (idx, prim) in staged.nodes().iter().enumerate() {
        if prim.is_stateful() {
            if exp_reg < is_untouched_reg.len()
                && (plan.is_surviving_node[idx] || plan.is_cyclic_node[idx])
            {
                is_untouched_reg[exp_reg] = true;
            }
            exp_reg += 1;
        }
    }
    if staged.wire_delay() == WireDelayMode::TicksPerHop {
        let mut base = staged_compiled.explicit_delay_count();
        for edge in staged.edges() {
            let hops = usize::from(edge.hops);
            let incident_to_protected = protected_new_node.is_some_and(|p_node| {
                matches!(edge.src, SignalSource::NodeOut { node, .. } if node == p_node)
                    || matches!(edge.dst, SignalSink::NodeIn { node, .. } if node == p_node)
            });
            let cyclic_internal = match (edge.src, edge.dst) {
                (SignalSource::NodeOut { node: s, .. }, SignalSink::NodeIn { node: d, .. }) => {
                    plan.is_cyclic_node.get(s.index()).copied().unwrap_or(false)
                        && plan.is_cyclic_node.get(d.index()).copied().unwrap_or(false)
                }
                _ => false,
            };
            if incident_to_protected || cyclic_internal {
                for s in 0..hops {
                    if base + s < is_untouched_reg.len() {
                        is_untouched_reg[base + s] = true;
                    }
                }
            }
            base += hops;
        }
    }

    let mut shadow = ScalarState::new(staged_compiled);
    if !seed_shadow_at(plan.prime_start, &mut shadow) {
        return false;
    }
    let mut dummy_pred = vec![0u64; usize::from(staged_compiled.num_outputs())];
    let staged_nodes = staged.node_count() as u64;
    let replay_clock =
        crate::structural::phase_clock::enter(crate::structural::phase_clock::Phase::Replay);
    for idx in plan.prime_start..start_idx {
        let input = if idx == 0 {
            obs_window.prior_frame()
        } else {
            &obs_window.frames()[idx - 1]
        };
        if !audit.try_reserve_replay(staged_nodes) {
            return false;
        }
        if shadow
            .step(staged_compiled, input, &mut dummy_pred)
            .is_err()
        {
            return false;
        }
    }
    drop(replay_clock);
    let shadow_regs = shadow.registers();
    for (r, untouched) in is_untouched_reg.iter().enumerate() {
        if !*untouched && r < regs.len() && r < shadow_regs.len() {
            regs[r] = shadow_regs[r];
        }
    }
    true
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PrimingOutcome {
    NotNeeded,
    Primed,
    Unavailable,
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn prime_non_surviving_registers(
    staged: &Circuit,
    staged_compiled: &CompiledCircuit,
    old_to_new: &[Option<NodeId>],
    reg_map: &[Option<usize>],
    protected_new_node: Option<NodeId>,
    obs_window: &ObservationWindow,
    structure_epoch: u64,
    start_idx: usize,
    eval_start_idx: usize,
    regs: &mut [u64],
) -> PrimingOutcome {
    let plan = match plan_non_surviving_register_priming(
        staged,
        old_to_new,
        protected_new_node,
        obs_window,
        structure_epoch,
        start_idx,
        eval_start_idx,
    ) {
        PrimingPlanOutcome::NotNeeded => return PrimingOutcome::NotNeeded,
        PrimingPlanOutcome::Unavailable => return PrimingOutcome::Unavailable,
        PrimingPlanOutcome::Ready(plan) => plan,
    };
    let mut dummy_audit = GrowthEvalAudit::default();
    if prime_non_surviving_registers_with_plan(
        &plan,
        staged,
        staged_compiled,
        reg_map,
        protected_new_node,
        obs_window,
        start_idx,
        regs,
        &mut dummy_audit,
        |prime_idx, shadow| {
            if let Some((snap_epoch, snap_regs)) = obs_window.state_snapshot_at(prime_idx)
                && snap_epoch == structure_epoch
            {
                let mut shadow_regs = shadow.registers().to_vec();
                map_snapshot_regs_into(reg_map, snap_regs, &mut shadow_regs);
                let _ = shadow.set_registers(staged_compiled, &shadow_regs);
            }
            true
        },
    ) {
        PrimingOutcome::Primed
    } else {
        PrimingOutcome::Unavailable
    }
}
