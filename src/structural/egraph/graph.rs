use std::collections::{BTreeMap, BTreeSet};

use crate::substrate::{
    Circuit, NodeId, Primitive, SignalSink, SignalSource, Width, WireDelayMode,
};

use super::{ExplorerBudget, ExplorerTelemetry};

pub(super) type EClassId = usize;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CanonicalENode {
    Input {
        port: u16,
        width_bits: u8,
    },
    Const {
        width_bits: u8,
        value: u64,
    },
    Add(EClassId, EClassId, u8),
    Sub(EClassId, EClassId, u8),
    Mul(EClassId, EClassId, u8),
    Eqz(EClassId, u8),
    Trunc(EClassId, u8),
    Ext(EClassId, u8),
    DelayPlaceholder {
        uid: usize,
        width_bits: u8,
    },
    Delay {
        init: u64,
        arg: EClassId,
        width_bits: u8,
    },
    Split(EClassId, u8),
    EdgeHop {
        arg: EClassId,
        hops: u16,
        width_bits: u8,
    },
    ConeTuple {
        width_bits: u8,
        tph: bool,
        input_arity: u16,
        input_widths_bits: Vec<u8>,
        output_widths_bits: Vec<u8>,
        outputs: Vec<EClassId>,
    },
}

impl CanonicalENode {
    fn scalar_width_bits(&self) -> Option<u8> {
        match *self {
            Self::Input { width_bits, .. }
            | Self::Const { width_bits, .. }
            | Self::Add(_, _, width_bits)
            | Self::Sub(_, _, width_bits)
            | Self::Mul(_, _, width_bits)
            | Self::Eqz(_, width_bits)
            | Self::Trunc(_, width_bits)
            | Self::Ext(_, width_bits)
            | Self::DelayPlaceholder { width_bits, .. }
            | Self::Delay { width_bits, .. }
            | Self::Split(_, width_bits)
            | Self::EdgeHop { width_bits, .. } => Some(width_bits),
            Self::ConeTuple { .. } => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct EClassData {
    nodes: Vec<CanonicalENode>,
    /// Valid Level-0 multi-output circuit bodies belonging to this `ConeTuple` class (keyed by canon_key).
    pub(super) cone_forms: BTreeMap<String, Circuit>,
    /// Rewriting depth tag (`min rewrite steps from direct structural form`) for derivation auditing.
    pub(super) derivation_tags: Vec<String>,
}

/// Self-contained deterministic equality-saturation e-graph using strictly `BTreeMap` / `Vec`.
pub struct DeterministicEGraph {
    parent: Vec<EClassId>,
    pub(super) classes: BTreeMap<EClassId, EClassData>,
    hashcons: BTreeMap<CanonicalENode, EClassId>,
    pending_unions: Vec<(EClassId, EClassId)>,
    pub(super) total_enodes: usize,
    max_nodes: usize,
    max_classes: usize,
    next_placeholder_uid: usize,
}

impl DeterministicEGraph {
    pub(super) fn new(max_nodes: usize, max_classes: usize) -> Self {
        Self {
            parent: Vec::new(),
            classes: BTreeMap::new(),
            hashcons: BTreeMap::new(),
            pending_unions: Vec::new(),
            total_enodes: 0,
            max_nodes,
            max_classes,
            next_placeholder_uid: 0,
        }
    }

    pub(super) fn find(&self, mut id: EClassId) -> EClassId {
        while self.parent[id] != id {
            id = self.parent[id];
        }
        id
    }

    fn find_mut(&mut self, id: EClassId) -> EClassId {
        let root = self.find(id);
        let mut cur = id;
        while self.parent[cur] != root {
            let next = self.parent[cur];
            self.parent[cur] = root;
            cur = next;
        }
        root
    }

    fn canonicalize_node(&mut self, node: CanonicalENode) -> CanonicalENode {
        match node {
            CanonicalENode::Input { port, width_bits } => {
                CanonicalENode::Input { port, width_bits }
            }
            CanonicalENode::Const { width_bits, value } => {
                CanonicalENode::Const { width_bits, value }
            }
            CanonicalENode::Add(a, b, w) => {
                let ra = self.find_mut(a);
                let rb = self.find_mut(b);
                CanonicalENode::Add(ra.min(rb), ra.max(rb), w)
            }
            CanonicalENode::Sub(a, b, w) => {
                CanonicalENode::Sub(self.find_mut(a), self.find_mut(b), w)
            }
            CanonicalENode::Mul(a, b, w) => {
                let ra = self.find_mut(a);
                let rb = self.find_mut(b);
                CanonicalENode::Mul(ra.min(rb), ra.max(rb), w)
            }
            CanonicalENode::Eqz(x, w) => CanonicalENode::Eqz(self.find_mut(x), w),
            CanonicalENode::Trunc(x, dst_w) => CanonicalENode::Trunc(self.find_mut(x), dst_w),
            CanonicalENode::Ext(x, dst_w) => CanonicalENode::Ext(self.find_mut(x), dst_w),
            CanonicalENode::DelayPlaceholder { uid, width_bits } => {
                CanonicalENode::DelayPlaceholder { uid, width_bits }
            }
            CanonicalENode::Delay {
                init,
                arg,
                width_bits,
            } => CanonicalENode::Delay {
                init,
                arg: self.find_mut(arg),
                width_bits,
            },
            CanonicalENode::Split(x, w) => CanonicalENode::Split(self.find_mut(x), w),
            CanonicalENode::EdgeHop {
                arg,
                hops,
                width_bits,
            } => CanonicalENode::EdgeHop {
                arg: self.find_mut(arg),
                hops,
                width_bits,
            },
            CanonicalENode::ConeTuple {
                width_bits,
                tph,
                input_arity,
                input_widths_bits,
                output_widths_bits,
                outputs,
            } => CanonicalENode::ConeTuple {
                width_bits,
                tph,
                input_arity,
                input_widths_bits,
                output_widths_bits,
                outputs: outputs.into_iter().map(|c| self.find_mut(c)).collect(),
            },
        }
    }

    fn add(
        &mut self,
        raw: CanonicalENode,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) -> Option<EClassId> {
        let node = self.canonicalize_node(raw);
        if let Some(&id) = self.hashcons.get(&node) {
            return Some(self.find_mut(id));
        }
        if self.total_enodes >= self.max_nodes || self.classes.len() >= self.max_classes {
            telemetry.truncated = true;
            return None;
        }
        if !budget.try_charge(
            &mut telemetry.charged_egraph_rewrite_evals,
            budget.rates.egraph_insert_eval,
            &mut telemetry.budget_exhausted,
        ) {
            return None;
        }
        let id = self.parent.len();
        self.parent.push(id);
        self.hashcons.insert(node.clone(), id);
        let mut data = EClassData::default();
        data.nodes.push(node);
        self.classes.insert(id, data);
        self.total_enodes += 1;
        telemetry.egraph_insertions += 1;
        Some(id)
    }

    pub(super) fn union(
        &mut self,
        a: EClassId,
        b: EClassId,
        tag: &str,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) -> Option<EClassId> {
        let ra = self.find_mut(a);
        let rb = self.find_mut(b);
        if ra == rb {
            return Some(ra);
        }
        let width_a = self
            .classes
            .get(&ra)
            .and_then(|d| d.nodes.first().and_then(CanonicalENode::scalar_width_bits));
        let width_b = self
            .classes
            .get(&rb)
            .and_then(|d| d.nodes.first().and_then(CanonicalENode::scalar_width_bits));
        if let (Some(wa), Some(wb)) = (width_a, width_b)
            && wa != wb
        {
            return None;
        }
        if !budget.try_charge(
            &mut telemetry.charged_egraph_rewrite_evals,
            budget.rates.egraph_union_eval,
            &mut telemetry.budget_exhausted,
        ) {
            return None;
        }
        let (keep, merge) = if ra < rb { (ra, rb) } else { (rb, ra) };
        self.parent[merge] = keep;
        if let Some(old_data) = self.classes.remove(&merge) {
            let entry = self.classes.get_mut(&keep).expect("keep class exists");
            for n in old_data.nodes {
                if !entry.nodes.contains(&n) {
                    entry.nodes.push(n);
                }
            }
            for (k, c) in old_data.cone_forms {
                entry.cone_forms.entry(k).or_insert(c);
            }
            for d in old_data.derivation_tags {
                if !entry.derivation_tags.contains(&d) {
                    entry.derivation_tags.push(d);
                }
            }
            if !entry.derivation_tags.iter().any(|d| d == tag) {
                entry.derivation_tags.push(tag.to_owned());
            }
        }
        self.pending_unions.push((keep, merge));
        telemetry.egraph_unions += 1;
        Some(keep)
    }

    pub(super) fn rebuild(
        &mut self,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) {
        while !self.pending_unions.is_empty() {
            if telemetry.budget_exhausted {
                break;
            }
            self.pending_unions.clear();
            let current_entries: Vec<(CanonicalENode, EClassId)> =
                self.hashcons.iter().map(|(n, &c)| (n.clone(), c)).collect();
            self.hashcons.clear();
            for (raw_node, old_cid) in current_entries {
                let canon_node = self.canonicalize_node(raw_node);
                let target_cid = self.find_mut(old_cid);
                if let Some(&existing_cid) = self.hashcons.get(&canon_node) {
                    let keep = self.find_mut(existing_cid);
                    if keep != target_cid
                        && self
                            .union(keep, target_cid, "congruence", telemetry, budget)
                            .is_none()
                    {
                        break;
                    }
                } else {
                    self.hashcons.insert(canon_node, target_cid);
                }
            }
            let class_ids: Vec<EClassId> = self.classes.keys().copied().collect();
            for cid in class_ids {
                if let Some(mut data) = self.classes.remove(&cid) {
                    let mut deduped = Vec::new();
                    for raw_node in data.nodes {
                        let cn = self.canonicalize_node(raw_node);
                        if !deduped.contains(&cn) {
                            deduped.push(cn);
                        }
                    }
                    data.nodes = deduped;
                    self.classes.insert(cid, data);
                }
            }
        }
    }

    /// Interns a Level-0 [`Circuit`] DAG bottom-up and returns its root `ConeTuple` e-class.
    pub(super) fn insert_circuit(
        &mut self,
        circuit: &Circuit,
        canon_key: &str,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) -> Option<EClassId> {
        let mut node_outputs: Vec<[Option<EClassId>; 2]> = vec![[None, None]; circuit.node_count()];
        let mut src_for_sink: BTreeMap<(NodeId, u8), (SignalSource, u16)> = BTreeMap::new();
        for edge in circuit.edges() {
            if let SignalSink::NodeIn { node, port } = edge.dst {
                src_for_sink.insert((node, port), (edge.src, edge.hops));
            }
        }

        // Pass 1: resolve all acyclic primitives (combinational + Delay) bottom-up FIRST without
        // placeholders so identical feedforward Delay subtrees hashcons across cones cleanly!
        let resolve_src = |this: &mut Self,
                           node_outs: &[[Option<EClassId>; 2]],
                           nid: NodeId,
                           in_port: u8,
                           telemetry: &mut ExplorerTelemetry,
                           budget: &mut ExplorerBudget|
         -> Option<Option<EClassId>> {
            let (src, hops) = src_for_sink.get(&(nid, in_port))?;
            let base = match *src {
                SignalSource::BoundaryIn(b_in) => this.add(
                    CanonicalENode::Input {
                        port: b_in,
                        width_bits: circuit.input_width(b_in).bits(),
                    },
                    telemetry,
                    budget,
                )?,
                SignalSource::NodeOut { node, port } => {
                    let Some(cid) = node_outs[node.index()][usize::from(port)] else {
                        return Some(None);
                    };
                    cid
                }
            };
            if circuit.wire_delay() == WireDelayMode::TicksPerHop && *hops > 0 {
                Some(this.add(
                    CanonicalENode::EdgeHop {
                        arg: base,
                        hops: *hops,
                        width_bits: circuit.source_width(*src).bits(),
                    },
                    telemetry,
                    budget,
                ))
            } else {
                Some(Some(base))
            }
        };

        let resolve_pass = |this: &mut Self,
                            node_outs: &mut [[Option<EClassId>; 2]],
                            include_delays: bool,
                            telemetry: &mut ExplorerTelemetry,
                            budget: &mut ExplorerBudget| {
            for _ in 0..=circuit.node_count() {
                if telemetry.budget_exhausted {
                    break;
                }
                let mut progress = false;
                for idx in 0..circuit.node_count() {
                    if telemetry.budget_exhausted {
                        break;
                    }
                    if node_outs[idx][0].is_some() {
                        continue;
                    }
                    let nid = NodeId(idx as u32);
                    let prim = circuit.nodes()[idx];
                    let node_w = circuit.node_input_width(nid);
                    let w_bits = node_w.bits();
                    let created = match prim {
                        Primitive::Add => {
                            let Some(Some(a)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let Some(Some(b)) =
                                resolve_src(this, node_outs, nid, 1, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(CanonicalENode::Add(a, b, w_bits), telemetry, budget),
                                None,
                            ]
                        }
                        Primitive::Sub => {
                            let Some(Some(a)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let Some(Some(b)) =
                                resolve_src(this, node_outs, nid, 1, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(CanonicalENode::Sub(a, b, w_bits), telemetry, budget),
                                None,
                            ]
                        }
                        Primitive::Mul => {
                            let Some(Some(a)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let Some(Some(b)) =
                                resolve_src(this, node_outs, nid, 1, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(CanonicalENode::Mul(a, b, w_bits), telemetry, budget),
                                None,
                            ]
                        }
                        Primitive::Eqz => {
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(CanonicalENode::Eqz(x, w_bits), telemetry, budget),
                                None,
                            ]
                        }
                        Primitive::Trunc { dst_width } => {
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(
                                    CanonicalENode::Trunc(x, dst_width.bits()),
                                    telemetry,
                                    budget,
                                ),
                                None,
                            ]
                        }
                        Primitive::Ext { dst_width } => {
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(
                                    CanonicalENode::Ext(x, dst_width.bits()),
                                    telemetry,
                                    budget,
                                ),
                                None,
                            ]
                        }
                        Primitive::Split => {
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            let sp = this.add(CanonicalENode::Split(x, w_bits), telemetry, budget);
                            [sp, sp]
                        }
                        Primitive::Delay { init } => {
                            if !include_delays {
                                continue;
                            }
                            let Some(Some(x)) =
                                resolve_src(this, node_outs, nid, 0, telemetry, budget)
                            else {
                                continue;
                            };
                            [
                                this.add(
                                    CanonicalENode::Delay {
                                        init: node_w.normalize(init),
                                        arg: x,
                                        width_bits: w_bits,
                                    },
                                    telemetry,
                                    budget,
                                ),
                                None,
                            ]
                        }
                    };
                    if created[0].is_some() {
                        node_outs[idx] = created;
                        progress = true;
                    }
                }
                if !progress {
                    break;
                }
            }
        };

        resolve_pass(self, &mut node_outputs, true, telemetry, budget);
        if telemetry.budget_exhausted {
            return None;
        }

        // Pass 2: assign unique placeholders ONLY to Delay nodes still unresolved (cyclic rings),
        // finish resolving combinational dependents, then refine & union cyclic placeholders.
        let mut delay_placeholders: Vec<Option<EClassId>> = vec![None; circuit.node_count()];
        let mut has_cyclic_delays = false;
        for (idx, prim) in circuit.nodes().iter().enumerate() {
            if matches!(prim, Primitive::Delay { .. }) && node_outputs[idx][0].is_none() {
                has_cyclic_delays = true;
                let uid = self.next_placeholder_uid;
                self.next_placeholder_uid += 1;
                let w_bits = circuit.node_input_width(NodeId(idx as u32)).bits();
                let d_id = self.add(
                    CanonicalENode::DelayPlaceholder {
                        uid,
                        width_bits: w_bits,
                    },
                    telemetry,
                    budget,
                )?;
                delay_placeholders[idx] = Some(d_id);
                node_outputs[idx][0] = Some(d_id);
            }
        }
        if has_cyclic_delays {
            resolve_pass(self, &mut node_outputs, false, telemetry, budget);
            if telemetry.budget_exhausted {
                return None;
            }
            for (idx, prim) in circuit.nodes().iter().enumerate() {
                let nid = NodeId(idx as u32);
                let node_w = circuit.node_input_width(nid);
                if let Primitive::Delay { init } = *prim
                    && let Some(ph_id) = delay_placeholders[idx]
                    && let Some(Some(wrapped)) =
                        resolve_src(self, &node_outputs, nid, 0, telemetry, budget)
                    && let Some(refined) = self.add(
                        CanonicalENode::Delay {
                            init: node_w.normalize(init),
                            arg: wrapped,
                            width_bits: node_w.bits(),
                        },
                        telemetry,
                        budget,
                    )
                {
                    let unioned =
                        self.union(ph_id, refined, "delay_refinement", telemetry, budget)?;
                    node_outputs[idx][0] = Some(unioned);
                }
            }
        }

        let wrap_hops = |this: &mut Self,
                         base: EClassId,
                         hops: u16,
                         width_bits: u8,
                         telemetry: &mut ExplorerTelemetry,
                         budget: &mut ExplorerBudget|
         -> Option<EClassId> {
            if circuit.wire_delay() == WireDelayMode::TicksPerHop && hops > 0 {
                this.add(
                    CanonicalENode::EdgeHop {
                        arg: base,
                        hops,
                        width_bits,
                    },
                    telemetry,
                    budget,
                )
            } else {
                Some(base)
            }
        };

        let mut out_classes = Vec::with_capacity(usize::from(circuit.num_outputs()));
        for out_port in 0..circuit.num_outputs() {
            let edge = circuit
                .edges()
                .iter()
                .find(|e| e.dst == SignalSink::BoundaryOut(out_port))?;
            let base = match edge.src {
                SignalSource::BoundaryIn(b_in) => self.add(
                    CanonicalENode::Input {
                        port: b_in,
                        width_bits: circuit.input_width(b_in).bits(),
                    },
                    telemetry,
                    budget,
                )?,
                SignalSource::NodeOut { node, port } => {
                    node_outputs[node.index()][usize::from(port)]?
                }
            };
            let out_w_bits = circuit.output_width(out_port).bits();
            out_classes.push(wrap_hops(
                self, base, edge.hops, out_w_bits, telemetry, budget,
            )?);
        }

        let input_widths_bits = circuit
            .input_widths()
            .into_iter()
            .map(Width::bits)
            .collect();
        let output_widths_bits = circuit
            .output_widths()
            .into_iter()
            .map(Width::bits)
            .collect();
        let tuple_id = self.add(
            CanonicalENode::ConeTuple {
                width_bits: circuit.width().bits(),
                tph: circuit.wire_delay() == WireDelayMode::TicksPerHop,
                input_arity: circuit.num_inputs(),
                input_widths_bits,
                output_widths_bits,
                outputs: out_classes,
            },
            telemetry,
            budget,
        )?;
        let root_id = self.find_mut(tuple_id);
        if let Some(data) = self.classes.get_mut(&root_id) {
            data.cone_forms
                .entry(canon_key.to_owned())
                .or_insert_with(|| circuit.clone());
        }
        Some(root_id)
    }

    /// Runs bounded elementary rewrite saturation (`R1..=R10`, `C1..=C2`), updating telemetry.
    pub(super) fn run_elementary_rewrites(
        &mut self,
        _width: Width,
        max_steps: usize,
        telemetry: &mut ExplorerTelemetry,
        budget: &mut ExplorerBudget,
    ) {
        let mut const_zeros: BTreeMap<u8, BTreeSet<EClassId>> = BTreeMap::new();
        let mut const_ones: BTreeMap<u8, BTreeSet<EClassId>> = BTreeMap::new();
        for (&cid, data) in &self.classes {
            for n in &data.nodes {
                if let CanonicalENode::Const { width_bits, value } = *n {
                    if value == 0 {
                        const_zeros.entry(width_bits).or_default().insert(cid);
                    } else if let Ok(w) = Width::new(width_bits)
                        && value == w.normalize(1)
                    {
                        const_ones.entry(width_bits).or_default().insert(cid);
                    }
                }
            }
        }

        for step in 0..max_steps {
            if telemetry.budget_exhausted
                || self.total_enodes >= self.max_nodes
                || self.classes.len() >= self.max_classes
            {
                if self.total_enodes >= self.max_nodes || self.classes.len() >= self.max_classes {
                    telemetry.truncated = true;
                }
                break;
            }
            let _ = step;
            let unions_before = telemetry.egraph_unions;
            let insertions_before = telemetry.egraph_insertions;

            let class_snapshot: Vec<(EClassId, Vec<CanonicalENode>)> = self
                .classes
                .iter()
                .map(|(&cid, data)| (cid, data.nodes.clone()))
                .collect();

            let mut proposed_unions: Vec<(EClassId, EClassId, &'static str)> = Vec::new();
            let mut proposed_inserts: Vec<(EClassId, CanonicalENode, &'static str)> = Vec::new();

            // Helper map for associative/distributive children lookup
            let mut class_nodes_map: BTreeMap<EClassId, Vec<CanonicalENode>> = BTreeMap::new();
            for (cid, nodes) in &class_snapshot {
                class_nodes_map.insert(*cid, nodes.clone());
            }

            'scan: for (cid, nodes) in &class_snapshot {
                for node in nodes {
                    match *node {
                        CanonicalENode::Add(a, b, w_bits) => {
                            // R1_AddZeroIdentity
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            let zeros = const_zeros.get(&w_bits);
                            if zeros.is_some_and(|s| s.contains(&b)) {
                                proposed_unions.push((*cid, a, "R1_AddZeroIdentity"));
                            } else if zeros.is_some_and(|s| s.contains(&a)) {
                                proposed_unions.push((*cid, b, "R1_AddZeroIdentity"));
                            }
                            // R6_AddAssoc: Add(Add(x, y), z) -> Add(x, Add(y, z))
                            if let Some(sub_nodes) = class_nodes_map.get(&a) {
                                for sn in sub_nodes {
                                    if let CanonicalENode::Add(x, y, sub_w) = *sn
                                        && sub_w == w_bits
                                    {
                                        if !budget.try_charge(
                                            &mut telemetry.charged_egraph_rewrite_evals,
                                            budget.rates.egraph_match_attempt_eval,
                                            &mut telemetry.budget_exhausted,
                                        ) {
                                            break 'scan;
                                        }
                                        telemetry.matches_attempted += 1;
                                        if let Some(rhs_inner) = self.add(
                                            CanonicalENode::Add(y, b, w_bits),
                                            telemetry,
                                            budget,
                                        ) {
                                            proposed_inserts.push((
                                                *cid,
                                                CanonicalENode::Add(x, rhs_inner, w_bits),
                                                "R6_AddAssoc",
                                            ));
                                        }
                                        if telemetry.budget_exhausted {
                                            break 'scan;
                                        }
                                    }
                                }
                            }
                            // R8_Gf2AddSubAlias when k == 1
                            if w_bits == 1 {
                                if !budget.try_charge(
                                    &mut telemetry.charged_egraph_rewrite_evals,
                                    budget.rates.egraph_match_attempt_eval,
                                    &mut telemetry.budget_exhausted,
                                ) {
                                    break 'scan;
                                }
                                telemetry.matches_attempted += 1;
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Sub(a, b, w_bits),
                                    "R8_Gf2AddSubAlias",
                                ));
                            }
                        }
                        CanonicalENode::Mul(a, b, w_bits) => {
                            // R2_MulOneIdentity
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            let ones = const_ones.get(&w_bits);
                            if ones.is_some_and(|s| s.contains(&b)) {
                                proposed_unions.push((*cid, a, "R2_MulOneIdentity"));
                            } else if ones.is_some_and(|s| s.contains(&a)) {
                                proposed_unions.push((*cid, b, "R2_MulOneIdentity"));
                            }
                            // R7_MulAssoc
                            if let Some(sub_nodes) = class_nodes_map.get(&a) {
                                for sn in sub_nodes {
                                    if let CanonicalENode::Mul(x, y, sub_w) = *sn
                                        && sub_w == w_bits
                                    {
                                        if !budget.try_charge(
                                            &mut telemetry.charged_egraph_rewrite_evals,
                                            budget.rates.egraph_match_attempt_eval,
                                            &mut telemetry.budget_exhausted,
                                        ) {
                                            break 'scan;
                                        }
                                        telemetry.matches_attempted += 1;
                                        if let Some(rhs_inner) = self.add(
                                            CanonicalENode::Mul(y, b, w_bits),
                                            telemetry,
                                            budget,
                                        ) {
                                            proposed_inserts.push((
                                                *cid,
                                                CanonicalENode::Mul(x, rhs_inner, w_bits),
                                                "R7_MulAssoc",
                                            ));
                                        }
                                        if telemetry.budget_exhausted {
                                            break 'scan;
                                        }
                                    }
                                }
                            }
                        }
                        CanonicalENode::Sub(a, b, w_bits) => {
                            // R3_SubSelfZero
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            if self.find(a) == self.find(b) {
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Const {
                                        width_bits: w_bits,
                                        value: 0,
                                    },
                                    "R3_SubSelfZero",
                                ));
                            }
                            // R10_DoubleSubCancel: Sub(Add(x, b), b) -> x
                            if let Some(sub_nodes) = class_nodes_map.get(&a) {
                                for sn in sub_nodes {
                                    if let CanonicalENode::Add(x, y, sub_w) = *sn
                                        && sub_w == w_bits
                                    {
                                        if !budget.try_charge(
                                            &mut telemetry.charged_egraph_rewrite_evals,
                                            budget.rates.egraph_match_attempt_eval,
                                            &mut telemetry.budget_exhausted,
                                        ) {
                                            break 'scan;
                                        }
                                        telemetry.matches_attempted += 1;
                                        if self.find(y) == self.find(b) {
                                            proposed_unions.push((*cid, x, "R10_DoubleSubCancel"));
                                        } else if self.find(x) == self.find(b) {
                                            proposed_unions.push((*cid, y, "R10_DoubleSubCancel"));
                                        }
                                    }
                                }
                            }
                            // R8_Gf2AddSubAlias
                            if w_bits == 1 {
                                if !budget.try_charge(
                                    &mut telemetry.charged_egraph_rewrite_evals,
                                    budget.rates.egraph_match_attempt_eval,
                                    &mut telemetry.budget_exhausted,
                                ) {
                                    break 'scan;
                                }
                                telemetry.matches_attempted += 1;
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Add(a, b, w_bits),
                                    "R8_Gf2AddSubAlias",
                                ));
                            }
                        }
                        CanonicalENode::Eqz(x, w_bits) => {
                            if !budget.try_charge(
                                &mut telemetry.charged_egraph_rewrite_evals,
                                budget.rates.egraph_match_attempt_eval,
                                &mut telemetry.budget_exhausted,
                            ) {
                                break 'scan;
                            }
                            telemetry.matches_attempted += 1;
                            if const_zeros
                                .get(&w_bits)
                                .is_some_and(|s| s.contains(&self.find(x)))
                                && let Ok(w) = Width::new(w_bits)
                            {
                                proposed_inserts.push((
                                    *cid,
                                    CanonicalENode::Const {
                                        width_bits: w_bits,
                                        value: w.normalize(1),
                                    },
                                    "R9_EqzZeroOne",
                                ));
                            }
                        }
                        CanonicalENode::Trunc(_, _) | CanonicalENode::Ext(_, _) => {
                            // Unconditionally forbid TRUNC/EXT lifting or rewrites across EXT/EQZ/other ops.
                        }
                        _ => {}
                    }
                }
            }

            if telemetry.budget_exhausted {
                break;
            }

            for (a, b, tag) in proposed_unions {
                if self.find(a) != self.find(b) {
                    if !budget.try_charge(
                        &mut telemetry.charged_egraph_rewrite_evals,
                        budget.rates.egraph_match_apply_eval,
                        &mut telemetry.budget_exhausted,
                    ) || self.union(a, b, tag, telemetry, budget).is_none()
                    {
                        break;
                    }
                    telemetry.matches_applied += 1;
                }
            }
            if telemetry.budget_exhausted {
                break;
            }
            for (target_cid, new_node, tag) in proposed_inserts {
                let Some(rhs_cid) = self.add(new_node, telemetry, budget) else {
                    if telemetry.budget_exhausted {
                        break;
                    }
                    continue;
                };
                if self.find(target_cid) != self.find(rhs_cid) {
                    if !budget.try_charge(
                        &mut telemetry.charged_egraph_rewrite_evals,
                        budget.rates.egraph_match_apply_eval,
                        &mut telemetry.budget_exhausted,
                    ) || self
                        .union(target_cid, rhs_cid, tag, telemetry, budget)
                        .is_none()
                    {
                        break;
                    }
                    telemetry.matches_applied += 1;
                }
            }

            self.rebuild(telemetry, budget);
            if telemetry.budget_exhausted {
                break;
            }

            // Refresh constant zero/one e-class sets after rebuild
            const_zeros.clear();
            const_ones.clear();
            for (&cid, data) in &self.classes {
                for n in &data.nodes {
                    if let CanonicalENode::Const { width_bits, value } = *n {
                        if value == 0 {
                            const_zeros.entry(width_bits).or_default().insert(cid);
                        } else if let Ok(w) = Width::new(width_bits)
                            && value == w.normalize(1)
                        {
                            const_ones.entry(width_bits).or_default().insert(cid);
                        }
                    }
                }
            }

            if telemetry.egraph_unions == unions_before
                && telemetry.egraph_insertions == insertions_before
            {
                telemetry.saturated = true;
                break;
            }
            if step + 1 == max_steps {
                telemetry.truncated = true;
            }
        }
    }
}
