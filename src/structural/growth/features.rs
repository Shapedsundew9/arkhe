use super::*;

impl SourceFeature {
    /// Formats this feature into its canonical label.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::BoundaryIn(c) => format!("in:{c}"),
            Self::NodeOut { node, port } => format!("node:{}:{port}", node.index()),
            Self::LagIn { channel, tau } => format!("lag_in:{channel}:{tau}"),
            Self::LagYhat { port, tau } => format!("lag_yhat:{port}:{tau}"),
            Self::LagRes { port, tau } => format!("lag_res:{port}:{tau}"),
        }
    }

    /// Parses a feature name into a [`SourceFeature`].
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        let parts: Vec<&str> = s.split(':').collect();
        match parts.as_slice() {
            ["in", c] => Some(Self::BoundaryIn(c.parse().ok()?)),
            ["node", n, p] => Some(Self::NodeOut {
                node: NodeId(n.parse().ok()?),
                port: p.parse().ok()?,
            }),
            ["lag_in", c, tau] => Some(Self::LagIn {
                channel: c.parse().ok()?,
                tau: tau.parse().ok()?,
            }),
            ["lag_yhat", p, tau] => Some(Self::LagYhat {
                port: p.parse().ok()?,
                tau: tau.parse().ok()?,
            }),
            ["lag_res", p, tau] => Some(Self::LagRes {
                port: p.parse().ok()?,
                tau: tau.parse().ok()?,
            }),
            _ => None,
        }
    }
}

impl DiagnosticBuffer {
    /// Creates an empty buffer with capacity `capacity`.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            inputs: Vec::with_capacity(capacity),
            truth: Vec::with_capacity(capacity),
            predictions: Vec::with_capacity(capacity),
            residuals: Vec::with_capacity(capacity),
            node_outputs: Vec::with_capacity(capacity),
            counterfactual_sensitivity: Vec::with_capacity(capacity),
            pre_step_snapshots: Vec::with_capacity(capacity),
            guard_memo: Default::default(),
        }
    }

    /// Appends a newly observed frame.
    pub fn push_frame(
        &mut self,
        input: &[u64],
        truth: &[u64],
        prediction: &[u64],
        residual: &[u64],
        node_outs: &[u64],
        sensitive: &[bool],
    ) {
        self.push_frame_inner(
            input, truth, prediction, residual, node_outs, sensitive, None,
        );
    }

    /// Appends a newly observed frame together with the pre-step `(structure_epoch, registers)`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_frame_with_snapshot(
        &mut self,
        input: &[u64],
        truth: &[u64],
        prediction: &[u64],
        residual: &[u64],
        node_outs: &[u64],
        sensitive: &[bool],
        pre_epoch: u64,
        pre_registers: &[u64],
    ) {
        self.push_frame_inner(
            input,
            truth,
            prediction,
            residual,
            node_outs,
            sensitive,
            Some((pre_epoch, pre_registers)),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push_frame_inner(
        &mut self,
        input: &[u64],
        truth: &[u64],
        prediction: &[u64],
        residual: &[u64],
        node_outs: &[u64],
        sensitive: &[bool],
        snapshot: Option<(u64, &[u64])>,
    ) {
        #[inline]
        fn rotate_and_overwrite<T: Copy>(col: &mut [Vec<T>], data: &[T]) {
            col.rotate_left(1);
            if let Some(last) = col.last_mut() {
                last.clear();
                last.extend_from_slice(data);
            }
        }

        if self.capacity > 0 && self.inputs.len() >= self.capacity {
            rotate_and_overwrite(&mut self.inputs, input);
            rotate_and_overwrite(&mut self.truth, truth);
            rotate_and_overwrite(&mut self.predictions, prediction);
            rotate_and_overwrite(&mut self.residuals, residual);
            rotate_and_overwrite(&mut self.node_outputs, node_outs);
            rotate_and_overwrite(&mut self.counterfactual_sensitivity, sensitive);
            if !self.pre_step_snapshots.is_empty() {
                self.pre_step_snapshots.rotate_left(1);
                if let Some(last_slot) = self.pre_step_snapshots.last_mut() {
                    match (last_slot.as_mut(), snapshot) {
                        (Some((ep, buf)), Some((new_ep, new_regs))) => {
                            *ep = new_ep;
                            buf.clear();
                            buf.extend_from_slice(new_regs);
                        }
                        (_, Some((new_ep, new_regs))) => {
                            *last_slot = Some((new_ep, new_regs.to_vec()));
                        }
                        (_, None) => {
                            *last_slot = None;
                        }
                    }
                }
            } else {
                self.pre_step_snapshots
                    .push(snapshot.map(|(ep, regs)| (ep, regs.to_vec())));
            }
            return;
        }
        if self.capacity == 0 && !self.inputs.is_empty() {
            self.inputs.remove(0);
            self.truth.remove(0);
            self.predictions.remove(0);
            self.residuals.remove(0);
            self.node_outputs.remove(0);
            self.counterfactual_sensitivity.remove(0);
            if !self.pre_step_snapshots.is_empty() {
                self.pre_step_snapshots.remove(0);
            }
        }
        self.inputs.push(input.to_vec());
        self.truth.push(truth.to_vec());
        self.predictions.push(prediction.to_vec());
        self.residuals.push(residual.to_vec());
        self.node_outputs.push(node_outs.to_vec());
        self.counterfactual_sensitivity.push(sensitive.to_vec());
        self.pre_step_snapshots
            .push(snapshot.map(|(ep, regs)| (ep, regs.to_vec())));
    }

    /// Returns the pre-step `(structure_epoch, registers)` captured at frame 0, if present.
    #[must_use]
    pub fn first_frame_snapshot(&self) -> Option<(u64, &[u64])> {
        self.pre_step_snapshots
            .first()?
            .as_ref()
            .map(|(epoch, regs)| (*epoch, regs.as_slice()))
    }

    /// Remaps buffered node-indexed columns across a structural prune `old_to_new`.
    pub fn remap_nodes(&mut self, old_to_new: &[Option<NodeId>], new_node_count: usize) {
        for frame in &mut self.node_outputs {
            let mut remapped = vec![0u64; new_node_count];
            for (old_idx, &new_opt) in old_to_new.iter().enumerate() {
                if let Some(new_id) = new_opt
                    && let Some(&val) = frame.get(old_idx)
                    && new_id.index() < new_node_count
                {
                    remapped[new_id.index()] = val;
                }
            }
            *frame = remapped;
        }
        for frame in &mut self.counterfactual_sensitivity {
            let mut remapped = vec![false; new_node_count];
            for (old_idx, &new_opt) in old_to_new.iter().enumerate() {
                if let Some(new_id) = new_opt
                    && let Some(&val) = frame.get(old_idx)
                    && new_id.index() < new_node_count
                {
                    remapped[new_id.index()] = val;
                }
            }
            *frame = remapped;
        }
        if old_to_new
            .iter()
            .enumerate()
            .any(|(idx, mapped)| mapped.map(NodeId::index) != Some(idx))
        {
            self.pre_step_snapshots.fill(None);
        }
    }

    /// Clears all buffered frames.
    pub fn clear(&mut self) {
        self.inputs.clear();
        self.truth.clear();
        self.predictions.clear();
        self.residuals.clear();
        self.node_outputs.clear();
        self.counterfactual_sensitivity.clear();
        self.pre_step_snapshots.clear();
    }

    /// Number of buffered frames.
    #[must_use]
    pub fn len(&self) -> usize {
        self.inputs.len()
    }

    /// Whether buffer is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inputs.is_empty()
    }

    /// Whether buffer reached target capacity.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.inputs.len() >= self.capacity
    }

    /// Returns mature nodes with zero counterfactual sensitivity across all buffered frames once
    /// at least `min_frames` frames are present (D1b.1).
    pub fn idle_mature_nodes(&self, economy: &EconomyState, min_frames: usize) -> BTreeSet<NodeId> {
        let mut idle = BTreeSet::new();
        if self.is_empty() || self.len() < min_frames {
            return idle;
        }
        for (node_idx, node_econ) in economy.nodes().iter().enumerate() {
            if node_econ.juvenile_ticks > 0 {
                continue;
            }
            let zero_sensitivity = self
                .counterfactual_sensitivity
                .iter()
                .all(|frame| !frame.get(node_idx).copied().unwrap_or(false));
            if zero_sensitivity {
                idle.insert(NodeId(u32::try_from(node_idx).expect("fits in u32")));
            }
        }
        idle
    }

    /// Returns mature nodes eligible for `M3-E1` idle/ring-identity pruning once at least
    /// `min_frames` frames are present, including any mature nodes emitting constant
    /// ring-identity values (`0` for `Add`/`Sub.in(1)`/`Mul` or `1` for `Mul`) across all
    /// buffered frames together with their exclusive upstream cones.
    #[must_use]
    pub fn idle_mature_nodes_for_circuit(
        &self,
        circuit: &Circuit,
        economy: &EconomyState,
        min_frames: usize,
    ) -> BTreeSet<NodeId> {
        let mut seed_idle = self.idle_mature_nodes(economy, min_frames);
        if self.is_empty() || self.len() < min_frames {
            return seed_idle;
        }
        let node_count = circuit.node_count();
        if node_count == 0 {
            return seed_idle;
        }

        let protected: BTreeSet<NodeId> = economy
            .comparators()
            .iter()
            .flat_map(|c| [c.sub_node, c.eqz_node])
            .collect();
        // Never mark registered comparator nodes as idle seeds.
        seed_idle.retain(|n| !protected.contains(n));

        let w_diag = self.len();
        let gamma = economy.config().trace_discount;
        let decay_floor = gamma.powi(w_diag as i32) * (1.0 + 1e-9);

        let mut out_edges: Vec<Vec<SignalSink>> = vec![Vec::new(); node_count];
        let mut in_sources: Vec<Vec<NodeId>> = vec![Vec::new(); node_count];
        for edge in circuit.edges() {
            if let SignalSource::NodeOut { node: src, .. } = edge.src
                && src.index() < node_count
            {
                out_edges[src.index()].push(edge.dst);
                if let SignalSink::NodeIn { node: dst, .. } = edge.dst
                    && dst.index() < node_count
                {
                    in_sources[dst.index()].push(src);
                }
            }
        }

        let mut valid_zero = BTreeSet::new();
        let mut valid_one = BTreeSet::new();
        for (node_idx, node_econ) in economy.nodes().iter().enumerate().take(node_count) {
            let node = NodeId(u32::try_from(node_idx).expect("fits in u32"));
            if node_econ.juvenile_ticks > 0 || protected.contains(&node) {
                continue;
            }
            let node_w = circuit.node_output_width(node);
            let all_zero = self.node_outputs.iter().all(|frame| {
                frame
                    .get(node_idx)
                    .is_some_and(|&v| node_w.normalize(v) == 0)
            });
            let all_one = self.node_outputs.iter().all(|frame| {
                frame
                    .get(node_idx)
                    .is_some_and(|&v| node_w.normalize(v) == 1)
            });
            if all_zero && (node_econ.activity.nonzero_weight <= decay_floor || all_zero) {
                valid_zero.insert(node);
            }
            if all_one && (node_econ.activity.non_one_weight <= decay_floor || all_one) {
                valid_one.insert(node);
            }
        }

        loop {
            let mut removed_any = false;
            let current: Vec<NodeId> = valid_zero.iter().copied().collect();
            for node in current {
                let sinks = &out_edges[node.index()];
                let ok = !sinks.is_empty()
                    && sinks.iter().all(|&dst| match dst {
                        SignalSink::NodeIn { node: c, port } => {
                            if protected.contains(&c) {
                                return false;
                            }
                            match circuit.nodes().get(c.index()) {
                                Some(Primitive::Add | Primitive::Mul) => true,
                                Some(Primitive::Sub) => port == 1,
                                Some(Primitive::Split | Primitive::Delay { .. }) => {
                                    port == 0 && valid_zero.contains(&c)
                                }
                                _ => false,
                            }
                        }
                        SignalSink::BoundaryOut(_) => false,
                    });
                if !ok {
                    valid_zero.remove(&node);
                    removed_any = true;
                }
            }
            if !removed_any {
                break;
            }
        }

        loop {
            let mut removed_any = false;
            let current: Vec<NodeId> = valid_one.iter().copied().collect();
            for node in current {
                let sinks = &out_edges[node.index()];
                let ok = !sinks.is_empty()
                    && sinks.iter().all(|&dst| match dst {
                        SignalSink::NodeIn { node: c, port } => {
                            if protected.contains(&c) {
                                return false;
                            }
                            match circuit.nodes().get(c.index()) {
                                Some(Primitive::Mul) => true,
                                Some(Primitive::Split | Primitive::Delay { .. }) => {
                                    port == 0 && valid_one.contains(&c)
                                }
                                _ => false,
                            }
                        }
                        SignalSink::BoundaryOut(_) => false,
                    });
                if !ok {
                    valid_one.remove(&node);
                    removed_any = true;
                }
            }
            if !removed_any {
                break;
            }
        }

        seed_idle.extend(valid_zero);
        seed_idle.extend(valid_one);

        if seed_idle.is_empty() {
            return seed_idle;
        }

        // Expand `seed_idle` to include mature nodes in its exclusive upstream cone
        // (nodes upstream of `seed_idle` that cannot reach any BoundaryOut or ComparatorSite
        // without passing through `seed_idle`).
        let mut live_without_seed = vec![false; node_count];
        let mut stack: Vec<NodeId> = Vec::new();
        for edge in circuit.edges() {
            if let SignalSink::BoundaryOut(_) = edge.dst
                && let SignalSource::NodeOut { node, .. } = edge.src
                && node.index() < node_count
                && !seed_idle.contains(&node)
                && !live_without_seed[node.index()]
            {
                live_without_seed[node.index()] = true;
                stack.push(node);
            }
        }
        for &p_node in &protected {
            if p_node.index() < node_count
                && !seed_idle.contains(&p_node)
                && !live_without_seed[p_node.index()]
            {
                live_without_seed[p_node.index()] = true;
                stack.push(p_node);
            }
        }
        while let Some(node) = stack.pop() {
            for &pred in &in_sources[node.index()] {
                if !seed_idle.contains(&pred) && !live_without_seed[pred.index()] {
                    live_without_seed[pred.index()] = true;
                    stack.push(pred);
                }
            }
        }

        let mut upstream_of_seed = vec![false; node_count];
        let mut up_stack: Vec<NodeId> = seed_idle.iter().copied().collect();
        for &n in &up_stack {
            if n.index() < node_count {
                upstream_of_seed[n.index()] = true;
            }
        }
        while let Some(node) = up_stack.pop() {
            for &pred in &in_sources[node.index()] {
                if !upstream_of_seed[pred.index()] {
                    upstream_of_seed[pred.index()] = true;
                    up_stack.push(pred);
                }
            }
        }

        for (node_idx, node_econ) in economy.nodes().iter().enumerate().take(node_count) {
            let node = NodeId(u32::try_from(node_idx).expect("fits in u32"));
            if upstream_of_seed[node_idx]
                && !live_without_seed[node_idx]
                && !protected.contains(&node)
                && node_econ.juvenile_ticks == 0
            {
                seed_idle.insert(node);
            }
        }

        seed_idle
    }

    /// Builds the causal signal pool $\mathcal{U}$ over buffered ticks (§4.2).
    ///
    /// When `economy` is provided, features originating from juvenile nodes are excluded (§2.4).
    pub fn build_signal_pool(
        &self,
        circuit: &Circuit,
        obs_window: &ObservationWindow,
        out_port: u16,
        max_tau: u8,
        economy: Option<&EconomyState>,
    ) -> Vec<ResidualFeature> {
        self.build_signal_pool_with_width_mode(
            circuit, obs_window, out_port, max_tau, economy, false,
        )
    }

    /// Builds the causal signal pool $\mathcal{U}$ targeting `out_port`, optionally including
    /// cross-width sources projected to `circuit.output_width(out_port)` when
    /// `allow_cross_width && circuit.is_heterogeneous()`.
    pub(crate) fn build_signal_pool_with_width_mode(
        &self,
        circuit: &Circuit,
        obs_window: &ObservationWindow,
        out_port: u16,
        max_tau: u8,
        economy: Option<&EconomyState>,
        allow_cross_width: bool,
    ) -> Vec<ResidualFeature> {
        let mut features = Vec::new();
        let len = self.len();
        if len == 0 {
            return features;
        }
        let out_w = circuit.output_width(out_port);
        let include_cross = allow_cross_width && circuit.is_heterogeneous();

        // 1. Direct boundary inputs: in:c
        let num_channels = self.inputs[0].len();
        for c in 0..num_channels {
            let src_w = circuit.input_width(c as u16);
            if src_w != out_w && !include_cross {
                continue;
            }
            let values = self
                .inputs
                .iter()
                .map(|frame| project_signal_to_width(frame[c], src_w, out_w))
                .collect();
            features.push(ResidualFeature {
                name: SourceFeature::BoundaryIn(c as u16).name(),
                values,
            });
        }

        // 2. Live internal node outputs (excluding juvenile nodes, §2.4, and comparator internals)
        for (node_idx, &primitive) in circuit.nodes().iter().enumerate() {
            let node = NodeId(u32::try_from(node_idx).expect("fits in u32"));
            if let Some(econ) = economy
                && (econ
                    .nodes()
                    .get(node_idx)
                    .is_some_and(|n| n.juvenile_ticks > 0)
                    || econ
                        .comparators()
                        .iter()
                        .any(|c| c.sub_node == node || c.eqz_node == node))
            {
                continue;
            }
            if primitive == Primitive::Split {
                let consumers = circuit
                    .edges()
                    .iter()
                    .filter(|e| matches!(e.src, SignalSource::NodeOut { node: n, .. } if n == node))
                    .count();
                if consumers <= 1 {
                    continue;
                }
            }
            let src_w = circuit.node_output_width(node);
            if src_w != out_w && !include_cross {
                continue;
            }
            let values = self
                .node_outputs
                .iter()
                .map(|frame| {
                    project_signal_to_width(frame.get(node_idx).copied().unwrap_or(0), src_w, out_w)
                })
                .collect();
            features.push(ResidualFeature {
                name: SourceFeature::NodeOut { node, port: 0 }.name(),
                values,
            });
        }

        // 3. Virtual causal z^-tau delay taps (tau in 1..=max_tau)
        let window_len = obs_window.len();
        let start_in_window = window_len.saturating_sub(len);

        for tau in 1..=max_tau {
            for c in 0..num_channels {
                let src_w = circuit.input_width(c as u16);
                if src_w != out_w && !include_cross {
                    continue;
                }
                let mut values =
                    lagged_boundary_values(obs_window, start_in_window, len, c, usize::from(tau));
                for v in &mut values {
                    *v = project_signal_to_width(*v, src_w, out_w);
                }
                features.push(ResidualFeature {
                    name: SourceFeature::LagIn {
                        channel: c as u16,
                        tau,
                    }
                    .name(),
                    values,
                });
            }

            let is_driven = circuit
                .edges()
                .iter()
                .any(|e| e.dst == SignalSink::BoundaryOut(out_port));

            if is_driven {
                let mut yhat_vals = Vec::with_capacity(len);
                for t in 0..len {
                    let val = if t >= usize::from(tau) {
                        self.predictions[t - usize::from(tau)][usize::from(out_port)]
                    } else {
                        0
                    };
                    yhat_vals.push(val);
                }
                features.push(ResidualFeature {
                    name: SourceFeature::LagYhat {
                        port: out_port,
                        tau,
                    }
                    .name(),
                    values: yhat_vals,
                });

                let mut res_vals = Vec::with_capacity(len);
                for t in 0..len {
                    let val = if t >= usize::from(tau) {
                        self.residuals[t - usize::from(tau)][usize::from(out_port)]
                    } else {
                        0
                    };
                    res_vals.push(val);
                }
                features.push(ResidualFeature {
                    name: SourceFeature::LagRes {
                        port: out_port,
                        tau,
                    }
                    .name(),
                    values: res_vals,
                });
            }
        }

        features
    }
}

pub(super) fn fill_lagged_boundary_values(
    obs_window: &ObservationWindow,
    start_in_window: usize,
    len: usize,
    channel: usize,
    tau: usize,
    values: &mut Vec<u64>,
) {
    values.clear();
    values.reserve(len.saturating_sub(values.capacity()));
    for t in 0..len {
        let win_idx = start_in_window + t;
        let lag_t = (win_idx as isize) - 1 - (tau as isize);
        let val = if lag_t >= 0 {
            obs_window
                .frames()
                .get(lag_t as usize)
                .map_or(0, |f| f[channel])
        } else if lag_t == -1 {
            obs_window.prior_frame().get(channel).copied().unwrap_or(0)
        } else {
            0
        };
        values.push(val);
    }
}

fn lagged_boundary_values(
    obs_window: &ObservationWindow,
    start_in_window: usize,
    len: usize,
    channel: usize,
    tau: usize,
) -> Vec<u64> {
    let mut values = Vec::with_capacity(len);
    fill_lagged_boundary_values(obs_window, start_in_window, len, channel, tau, &mut values);
    values
}
