use super::*;

pub(super) fn hierarchical_body_code_bits(
    hb: &HierarchicalMacroBody,
    lower_entries: &[PaletteEntry],
    width: Width,
    wire_delay: WireDelayMode,
    split_code_tax: bool,
) -> Result<f64, PaletteMdlError> {
    let n = hb.nodes.len();
    let m = hb.edges.len();
    if n == 0 && m == 0 {
        return Ok(0.0);
    }
    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);
    let palette_card = (Primitive::PALETTE_SIZE + lower_entries.len()) as f64;
    let base_node_bits = palette_card.log2();
    let k_bits = f64::from(width.bits());

    let mut node_bits = 0.0;
    let mut src_ports = 0usize;
    let mut dst_ports = 0usize;
    for edge in &hb.edges {
        if let SignalSource::BoundaryIn(p) = edge.src {
            src_ports = src_ports.max(usize::from(p) + 1);
        }
        if let SignalSink::BoundaryOut(p) = edge.dst {
            dst_ports = dst_ports.max(usize::from(p) + 1);
        }
    }

    for &mn in &hb.nodes {
        match mn {
            MacroNode::Primitive(prim) => {
                src_ports += usize::from(prim.output_arity());
                dst_ports += usize::from(prim.input_arity());
                if !split_code_tax && prim == Primitive::Split {
                    continue;
                }
                node_bits += base_node_bits;
                if let Primitive::Delay { init } = prim {
                    node_bits += if init == 0 { 1.0 } else { 1.0 + k_bits };
                }
            }
            MacroNode::Call { macro_id } => {
                let callee =
                    lower_entries
                        .get(macro_id)
                        .ok_or(PaletteMdlError::InvalidMacroId {
                            node: NodeId(0),
                            macro_id,
                            palette_len: lower_entries.len(),
                        })?;
                src_ports += usize::from(callee.def.output_arity);
                dst_ports += usize::from(callee.def.input_arity);
                node_bits += base_node_bits;
            }
        }
    }

    let pairs = (src_ports.max(1) * dst_ports.max(1)) as f64;
    let bit_per_wire = pairs.log2();
    let mut wiring_bits = 0.0;
    for edge in &hb.edges {
        let is_split_port1 = !split_code_tax
            && matches!(
                edge.src,
                SignalSource::NodeOut { node, port: 1 }
                    if hb.nodes.get(node.index()) == Some(&MacroNode::Primitive(Primitive::Split))
            );
        if !is_split_port1 {
            wiring_bits += bit_per_wire;
        }
    }
    wiring_bits += ticks_per_hop_extra_edge_bits(&hb.edges, wire_delay);
    Ok(header_bits + node_bits + wiring_bits)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn expand_hierarchical_body_to_level0(
    caller_id: usize,
    width: Width,
    input_arity: u16,
    output_arity: u16,
    wire_delay: WireDelayMode,
    hb: &HierarchicalMacroBody,
    expand_callee: &mut dyn FnMut(usize) -> Result<Circuit, PaletteMdlError>,
    callee_arities: &dyn Fn(usize) -> Result<(u16, u16), PaletteMdlError>,
) -> Result<Circuit, PaletteMdlError> {
    let mut expanded = Circuit::new(width, input_arity, output_arity, wire_delay);
    enum ExpandedSlot {
        Prim(NodeId),
        Call {
            in_sinks: Vec<(SignalSink, u16)>,
            out_srcs: Vec<(SignalSource, u16)>,
        },
    }

    let mut slot_map = Vec::with_capacity(hb.nodes.len());
    for &mn in &hb.nodes {
        match mn {
            MacroNode::Primitive(p) => {
                let id = expanded.add_node(p);
                slot_map.push(ExpandedSlot::Prim(id));
            }
            MacroNode::Call { macro_id: callee } => {
                let (c_in, c_out) = callee_arities(callee)?;
                let c_body = expand_callee(callee)?;
                let mut b_map = Vec::with_capacity(c_body.node_count());
                for (b_idx, &bp) in c_body.nodes().iter().enumerate() {
                    let b_nid = NodeId(u32::try_from(b_idx).expect("node index fits in u32"));
                    b_map.push(expanded.add_node_with_width(bp, c_body.node_input_width(b_nid)));
                }
                let mut in_sinks: Vec<Option<(SignalSink, u16)>> = vec![None; usize::from(c_in)];
                let mut out_srcs: Vec<Option<(SignalSource, u16)>> = vec![None; usize::from(c_out)];
                for edge in c_body.edges() {
                    match (edge.src, edge.dst) {
                        (
                            SignalSource::NodeOut { node: s, port: sp },
                            SignalSink::NodeIn { node: d, port: dp },
                        ) => {
                            expanded.connect_hops(
                                SignalSource::NodeOut {
                                    node: b_map[s.index()],
                                    port: sp,
                                },
                                SignalSink::NodeIn {
                                    node: b_map[d.index()],
                                    port: dp,
                                },
                                edge.hops,
                            );
                        }
                        (
                            SignalSource::BoundaryIn(in_p),
                            SignalSink::NodeIn { node: d, port: dp },
                        ) => {
                            in_sinks[usize::from(in_p)] = Some((
                                SignalSink::NodeIn {
                                    node: b_map[d.index()],
                                    port: dp,
                                },
                                edge.hops,
                            ));
                        }
                        (
                            SignalSource::NodeOut { node: s, port: sp },
                            SignalSink::BoundaryOut(out_p),
                        ) => {
                            out_srcs[usize::from(out_p)] = Some((
                                SignalSource::NodeOut {
                                    node: b_map[s.index()],
                                    port: sp,
                                },
                                edge.hops,
                            ));
                        }
                        (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {
                            return Err(PaletteMdlError::InvalidMacroBoundary {
                                macro_id: callee,
                                reason: "passthrough forbidden".to_owned(),
                            });
                        }
                    }
                }
                let resolved_in = in_sinks
                    .into_iter()
                    .enumerate()
                    .map(|(p, opt)| {
                        opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                            macro_id: callee,
                            reason: format!("missing internal sink for input port {p}"),
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let resolved_out = out_srcs
                    .into_iter()
                    .enumerate()
                    .map(|(p, opt)| {
                        opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                            macro_id: callee,
                            reason: format!("missing internal source for output port {p}"),
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                slot_map.push(ExpandedSlot::Call {
                    in_sinks: resolved_in,
                    out_srcs: resolved_out,
                });
            }
        }
    }

    for edge in &hb.edges {
        if matches!(edge.src, SignalSource::BoundaryIn(_))
            && matches!(edge.dst, SignalSink::BoundaryOut(_))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id: caller_id,
                reason: "direct BoundaryIn -> BoundaryOut passthrough forbidden in macro body"
                    .to_owned(),
            });
        }
        let (mapped_src, src_extra_hops) = match edge.src {
            SignalSource::BoundaryIn(c) => (SignalSource::BoundaryIn(c), 0u16),
            SignalSource::NodeOut { node, port } => {
                let Some(entry) = slot_map.get(node.index()) else {
                    return Err(PaletteMdlError::InvalidHierarchicalCall {
                        caller_id,
                        reason: format!("edge source node {} out of bounds", node.0),
                    });
                };
                match entry {
                    ExpandedSlot::Prim(nid) => (SignalSource::NodeOut { node: *nid, port }, 0u16),
                    ExpandedSlot::Call { out_srcs, .. } => {
                        let Some(&(s, h)) = out_srcs.get(usize::from(port)) else {
                            return Err(PaletteMdlError::InvalidHierarchicalCall {
                                caller_id,
                                reason: format!(
                                    "call node {} output port {port} out of bounds",
                                    node.0
                                ),
                            });
                        };
                        (s, h)
                    }
                }
            }
        };
        let (mapped_dst, dst_extra_hops) = match edge.dst {
            SignalSink::BoundaryOut(c) => (SignalSink::BoundaryOut(c), 0u16),
            SignalSink::NodeIn { node, port } => {
                let Some(entry) = slot_map.get(node.index()) else {
                    return Err(PaletteMdlError::InvalidHierarchicalCall {
                        caller_id,
                        reason: format!("edge sink node {} out of bounds", node.0),
                    });
                };
                match entry {
                    ExpandedSlot::Prim(nid) => (SignalSink::NodeIn { node: *nid, port }, 0u16),
                    ExpandedSlot::Call { in_sinks, .. } => {
                        let Some(&(d, h)) = in_sinks.get(usize::from(port)) else {
                            return Err(PaletteMdlError::InvalidHierarchicalCall {
                                caller_id,
                                reason: format!(
                                    "call node {} input port {port} out of bounds",
                                    node.0
                                ),
                            });
                        };
                        (d, h)
                    }
                }
            }
        };
        let total_hops = match wire_delay {
            WireDelayMode::Combinational => 0,
            WireDelayMode::TicksPerHop => edge
                .hops
                .saturating_add(src_extra_hops.saturating_sub(1))
                .saturating_add(dst_extra_hops.saturating_sub(1))
                .max(1),
        };
        expanded.connect_hops(mapped_src, mapped_dst, total_hops);
    }

    expanded
        .compile()
        .map_err(|error| PaletteMdlError::InvalidMacroBody {
            macro_id: caller_id,
            error,
        })?;
    for in_port in 0..input_arity {
        if !expanded
            .edges()
            .iter()
            .any(|e| e.src == SignalSource::BoundaryIn(in_port))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id: caller_id,
                reason: format!("declared input port {in_port} is unused inside macro body"),
            });
        }
    }
    for out_port in 0..output_arity {
        if !expanded
            .edges()
            .iter()
            .any(|e| e.dst == SignalSink::BoundaryOut(out_port))
        {
            return Err(PaletteMdlError::InvalidMacroBoundary {
                macro_id: caller_id,
                reason: format!("declared output port {out_port} is undriven inside macro body"),
            });
        }
    }
    Ok(expanded)
}

/// Persistent verified axiom entry stored in [`AxiomLibrary`] across transient circuit sprouts/prunes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxiomEntry {
    #[serde(flatten)]
    pub def: MacroDef,
    #[serde(default)]
    pub hierarchical_body: Option<HierarchicalMacroBody>,
    #[serde(default = "default_reuse_depth")]
    pub reuse_depth: usize,
    #[serde(default)]
    pub expanded_node_count: usize,
    #[serde(default)]
    pub source_family: Option<String>,
    #[serde(default)]
    pub last_active_tick: u64,
    #[serde(default)]
    pub idle_since_tick: Option<u64>,
    #[serde(default)]
    pub active_call_count: usize,
}

impl AxiomEntry {
    /// Creates a new Level-1 verified [`AxiomEntry`] at `current_tick`.
    #[must_use]
    pub fn from_level1(def: MacroDef, source_family: Option<String>, current_tick: u64) -> Self {
        let expanded_node_count = def.body.node_count();
        Self {
            def,
            hierarchical_body: None,
            reuse_depth: 1,
            expanded_node_count,
            source_family,
            last_active_tick: current_tick,
            idle_since_tick: Some(current_tick),
            active_call_count: 0,
        }
    }
}

/// Persistent verified macro library decoupled from transient circuit edits (M4c §4.4).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxiomLibrary {
    #[serde(default)]
    pub entries: Vec<AxiomEntry>,
    #[serde(default = "default_split_code_tax")]
    pub split_code_tax: bool,
}

impl AxiomLibrary {
    /// Creates an empty [`AxiomLibrary`] configured with `split_code_tax`.
    #[must_use]
    pub fn new(split_code_tax: bool) -> Self {
        Self {
            entries: Vec::new(),
            split_code_tax,
        }
    }

    /// Number of stored verified macros.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the library currently contains zero axioms.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Projects this library into an acyclic [`Palette`] for MDL pricing and Level-0 expansion.
    #[must_use]
    pub fn to_palette(&self) -> Palette {
        Palette {
            entries: self
                .entries
                .iter()
                .map(|e| PaletteEntry {
                    def: e.def.clone(),
                    hierarchical_body: e.hierarchical_body.clone(),
                    reuse_depth: e.reuse_depth,
                })
                .collect(),
        }
    }

    /// Flat Level-0 [`MacroDef`] slice corresponding 1:1 to `0..self.len()`.
    #[must_use]
    pub fn level0_palette_defs(&self) -> Vec<MacroDef> {
        self.entries.iter().map(|e| e.def.clone()).collect()
    }

    /// Maximum `reuse_depth` across stored entries (`0` when empty).
    #[must_use]
    pub fn max_reuse_depth(&self) -> usize {
        self.entries
            .iter()
            .map(|e| e.reuse_depth)
            .max()
            .unwrap_or(0)
    }

    /// Number of distinct non-empty `source_family` tags across stored entries.
    #[must_use]
    pub fn distinct_source_families(&self) -> usize {
        let families: BTreeSet<&str> = self
            .entries
            .iter()
            .filter_map(|e| e.source_family.as_deref())
            .collect();
        families.len()
    }

    /// Number of distinct `source_family` tags among currently active entries (`active_call_count > 0`).
    #[must_use]
    /// Returns a per-entry boolean mask marking entries used directly (`active_call_count > 0`)
    /// or transitively via active hierarchical callers.
    fn transitively_used_mask(&self) -> Vec<bool> {
        let n = self.entries.len();
        let mut transitively_used: Vec<bool> = self
            .entries
            .iter()
            .map(|e| e.active_call_count > 0)
            .collect();
        for caller_id in (0..n).rev() {
            if transitively_used[caller_id]
                && let Some(ref hb) = self.entries[caller_id].hierarchical_body
            {
                for &mn in &hb.nodes {
                    if let MacroNode::Call { macro_id: callee } = mn
                        && callee < caller_id
                    {
                        transitively_used[callee] = true;
                    }
                }
            }
        }
        transitively_used
    }

    /// Returns the count of distinct `source_family` tags across entries with active direct
    /// calls or active hierarchical callers.
    #[must_use]
    pub fn active_distinct_source_families(&self) -> usize {
        let used = self.transitively_used_mask();
        let families: BTreeSet<&str> = self
            .entries
            .iter()
            .zip(used)
            .filter(|(_, is_used)| *is_used)
            .filter_map(|(e, _)| e.source_family.as_deref())
            .collect();
        families.len()
    }

    /// Validates strict DAG acyclicity (`callee_id < caller_id`) and Level-0 expandability.
    pub fn validate_acyclic(&self) -> Result<(), PaletteMdlError> {
        self.to_palette().validate_acyclic()
    }

    /// Computes exact `L(palette)` bits using `self.split_code_tax`.
    pub fn description_bits(&self) -> Result<f64, PaletteMdlError> {
        self.to_palette().description_bits(self.split_code_tax)
    }

    /// Computes exact `L(palette)` bits using an explicit `split_code_tax` flag.
    pub fn description_bits_with_tax(&self, split_code_tax: bool) -> Result<f64, PaletteMdlError> {
        self.to_palette().description_bits(split_code_tax)
    }

    /// Appends a verified Level-1 macro entry and returns its `macro_id`.
    pub fn push_verified_level1(
        &mut self,
        def: MacroDef,
        source_family: Option<String>,
        current_tick: u64,
    ) -> Result<usize, PaletteMdlError> {
        let id = self.entries.len();
        validate_macro_def(id, &def, def.body.width(), def.wire_delay)?;
        self.entries
            .push(AxiomEntry::from_level1(def, source_family, current_tick));
        Ok(id)
    }

    /// Appends a verified hierarchical macro referencing `callee_id < new_id` and returns its `macro_id`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_verified_hierarchical(
        &mut self,
        name: impl Into<String>,
        width: Width,
        input_arity: u16,
        output_arity: u16,
        wire_delay: WireDelayMode,
        nodes: Vec<MacroNode>,
        edges: Vec<Edge>,
        source_family: Option<String>,
        current_tick: u64,
    ) -> Result<usize, PaletteMdlError> {
        let mut pal = self.to_palette();
        let id = pal.push_hierarchical(
            name,
            width,
            input_arity,
            output_arity,
            wire_delay,
            nodes,
            edges,
        )?;
        let entry = pal.entries.pop().expect("pushed entry exists");
        let expanded_node_count = entry.def.body.node_count();
        self.entries.push(AxiomEntry {
            def: entry.def,
            hierarchical_body: entry.hierarchical_body,
            reuse_depth: entry.reuse_depth,
            expanded_node_count,
            source_family,
            last_active_tick: current_tick,
            idle_since_tick: Some(current_tick),
            active_call_count: 0,
        });
        Ok(id)
    }

    /// Synchronizes library entries and active call counts from a [`PaletteCircuit`] at `current_tick`.
    pub fn sync_from_palette_circuit(&mut self, pc: &PaletteCircuit, current_tick: u64) {
        for def in &pc.palette {
            let already = self.entries.iter().any(|e| {
                e.def.name == def.name
                    && e.def.input_arity == def.input_arity
                    && e.def.output_arity == def.output_arity
                    && e.def.wire_delay == def.wire_delay
                    && e.def.body == def.body
            });
            if !already {
                self.entries
                    .push(AxiomEntry::from_level1(def.clone(), None, current_tick));
            }
        }
        let mut counts = vec![0usize; self.entries.len()];
        for &mn in &pc.nodes {
            if let MacroNode::Call { macro_id } = mn
                && let Some(def) = pc.palette.get(macro_id)
                && let Some(lib_idx) = self.entries.iter().position(|e| {
                    e.def.name == def.name
                        && e.def.input_arity == def.input_arity
                        && e.def.output_arity == def.output_arity
                        && e.def.wire_delay == def.wire_delay
                        && e.def.body == def.body
                })
            {
                counts[lib_idx] += 1;
            }
        }
        self.record_call_usage(&counts, current_tick);
    }

    /// Updates `active_call_count`, `last_active_tick`, and `idle_since_tick` across all entries.
    pub fn record_call_usage(&mut self, active_call_counts: &[usize], current_tick: u64) {
        let n = self.entries.len();
        for (idx, count) in active_call_counts.iter().copied().enumerate().take(n) {
            self.entries[idx].active_call_count = count;
        }
        let transitively_used = self.transitively_used_mask();
        for (idx, entry) in self.entries.iter_mut().enumerate() {
            if transitively_used[idx] {
                entry.last_active_tick = current_tick;
                entry.idle_since_tick = None;
            } else {
                entry.idle_since_tick.get_or_insert(current_tick);
            }
        }
    }

    /// Returns a clean transfer clone with optional `source_family` stamped onto untagged entries
    /// and all tick/usage counters reset to `0` (`last_active_tick = 0`, `active_call_count = 0`).
    #[must_use]
    pub fn clone_for_transfer(&self, source_family: Option<&str>) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .map(|e| {
                    let mut cloned = e.clone();
                    if let Some(fam) = source_family
                        && cloned.source_family.is_none()
                    {
                        cloned.source_family = Some(fam.to_owned());
                    }
                    cloned.last_active_tick = 0;
                    cloned.idle_since_tick = Some(0);
                    cloned.active_call_count = 0;
                    cloned
                })
                .collect(),
            split_code_tax: self.split_code_tax,
        }
    }

    /// Merges verified entries from `other` into `self` preserving DAG order (`callee_id < caller_id`)
    /// and returning `other_id -> self_id` mapping.
    pub fn merge_from(&mut self, other: &Self) -> Result<Vec<usize>, PaletteMdlError> {
        other.validate_acyclic()?;
        let mut mapping = Vec::with_capacity(other.entries.len());
        for entry in &other.entries {
            if let Some(existing) = self.entries.iter().position(|e| {
                e.def.name == entry.def.name
                    && e.def.input_arity == entry.def.input_arity
                    && e.def.output_arity == entry.def.output_arity
                    && e.def.wire_delay == entry.def.wire_delay
                    && e.def.body == entry.def.body
            }) {
                mapping.push(existing);
                continue;
            }
            let new_id = if let Some(ref hb) = entry.hierarchical_body {
                let remapped_nodes = hb
                    .nodes
                    .iter()
                    .map(|&mn| match mn {
                        MacroNode::Primitive(p) => MacroNode::Primitive(p),
                        MacroNode::Call { macro_id } => MacroNode::Call {
                            macro_id: mapping[macro_id],
                        },
                    })
                    .collect();
                self.push_verified_hierarchical(
                    entry.def.name.clone(),
                    entry.def.body.width(),
                    entry.def.input_arity,
                    entry.def.output_arity,
                    entry.def.wire_delay,
                    remapped_nodes,
                    hb.edges.clone(),
                    entry.source_family.clone(),
                    entry.last_active_tick,
                )?
            } else {
                self.push_verified_level1(
                    entry.def.clone(),
                    entry.source_family.clone(),
                    entry.last_active_tick,
                )?
            };
            mapping.push(new_id);
        }
        Ok(mapping)
    }

    /// Retires any entry with `active_call_count == 0`, zero surviving Level-2 dependents, and
    /// `current_tick.saturating_sub(last_active_tick) >= w_obs`, reclaiming exact `L(palette)` bits.
    ///
    /// Returns `(retired_count, reclaimed_bits)`.
    pub fn retire_unused_axioms(&mut self, current_tick: u64, w_obs: u64) -> (usize, f64) {
        let (retired, reclaimed, _) =
            self.retire_unused_axioms_with_remapping(current_tick, w_obs, self.split_code_tax);
        (retired, reclaimed)
    }

    /// Retires unused axioms and returns `(retired_count, reclaimed_bits, old_to_new_macro_ids)`.
    pub fn retire_unused_axioms_with_remapping(
        &mut self,
        current_tick: u64,
        w_obs: u64,
        split_code_tax: bool,
    ) -> (usize, f64, Vec<Option<usize>>) {
        let n = self.entries.len();
        if n == 0 {
            return (0, 0.0, Vec::new());
        }
        let l_before = self
            .description_bits_with_tax(split_code_tax)
            .unwrap_or(0.0);
        let mut surviving = vec![true; n];

        // Reverse topological pass (`callee_id < caller_id`) guarantees every Level-2 caller is
        // evaluated before its callees, preventing dangling dependencies while retiring chained unused entries.
        for idx in (0..n).rev() {
            if self.entries[idx].active_call_count > 0 {
                continue;
            }
            if current_tick.saturating_sub(self.entries[idx].last_active_tick) < w_obs {
                continue;
            }
            let has_surviving_dependent = ((idx + 1)..n).any(|caller_id| {
                surviving[caller_id]
                    && self.entries[caller_id]
                        .hierarchical_body
                        .as_ref()
                        .is_some_and(|hb| {
                            hb.nodes.iter().any(
                                |mn| matches!(mn, MacroNode::Call { macro_id } if *macro_id == idx),
                            )
                        })
            });
            if !has_surviving_dependent {
                surviving[idx] = false;
            }
        }

        let mut old_to_new = vec![None; n];
        let mut next_entries = Vec::with_capacity(n);
        for (old_idx, &keep) in surviving.iter().enumerate() {
            if keep {
                let new_idx = next_entries.len();
                old_to_new[old_idx] = Some(new_idx);
                let mut entry = self.entries[old_idx].clone();
                if let Some(ref mut hb) = entry.hierarchical_body {
                    for mn in &mut hb.nodes {
                        if let MacroNode::Call { macro_id } = mn {
                            *macro_id = old_to_new[*macro_id]
                                .expect("surviving callee remapped before caller");
                        }
                    }
                }
                next_entries.push(entry);
            }
        }
        let retired_count = n - next_entries.len();
        if retired_count == 0 {
            return (0, 0.0, old_to_new);
        }
        self.entries = next_entries;
        let l_after = self
            .description_bits_with_tax(split_code_tax)
            .unwrap_or(0.0);
        let reclaimed_bits = (l_before - l_after).max(0.0);
        (retired_count, reclaimed_bits, old_to_new)
    }
}

impl PaletteCircuit {
    /// Wraps a Level-0 [`Circuit`] with an empty palette.
    #[must_use]
    pub fn from_level0(circuit: &Circuit) -> Self {
        Self {
            width: circuit.width(),
            num_inputs: circuit.num_inputs(),
            num_outputs: circuit.num_outputs(),
            wire_delay: circuit.wire_delay(),
            palette: Vec::new(),
            nodes: circuit
                .nodes()
                .iter()
                .copied()
                .map(MacroNode::Primitive)
                .collect(),
            edges: circuit.edges().to_vec(),
        }
    }

    fn node_arities(&self, node: MacroNode) -> Result<(u16, u16), PaletteMdlError> {
        match node {
            MacroNode::Primitive(p) => {
                Ok((u16::from(p.input_arity()), u16::from(p.output_arity())))
            }
            MacroNode::Call { macro_id } => self
                .palette
                .get(macro_id)
                .map(|d| (d.input_arity, d.output_arity))
                .ok_or(PaletteMdlError::InvalidMacroId {
                    node: NodeId(0),
                    macro_id,
                    palette_len: self.palette.len(),
                }),
        }
    }

    /// Validates all macro definitions, node macro indices, and expands into a §2.5-valid Level-0 [`Circuit`].
    ///
    /// # Errors
    ///
    /// Returns [`PaletteMdlError`] if any palette entry, macro call, or expanded graph violates §2.5 invariants.
    pub fn expand_to_circuit(&self) -> Result<Circuit, PaletteMdlError> {
        for (macro_id, def) in self.palette.iter().enumerate() {
            validate_macro_def(macro_id, def, self.width, self.wire_delay)?;
        }

        let mut expanded = Circuit::new(
            self.width,
            self.num_inputs,
            self.num_outputs,
            self.wire_delay,
        );

        // Per host node: either direct 1-to-1 NodeId (for Primitive) or macro boundary maps (for Call).
        enum ExpandedNode {
            Prim(NodeId),
            Call {
                in_sinks: Vec<(SignalSink, u16)>,
                out_srcs: Vec<(SignalSource, u16)>,
            },
        }

        let mut host_map = Vec::with_capacity(self.nodes.len());
        for (idx, &mnode) in self.nodes.iter().enumerate() {
            match mnode {
                MacroNode::Primitive(p) => {
                    let id = expanded.add_node(p);
                    host_map.push(ExpandedNode::Prim(id));
                }
                MacroNode::Call { macro_id } => {
                    let Some(def) = self.palette.get(macro_id) else {
                        return Err(PaletteMdlError::InvalidMacroId {
                            node: NodeId(idx as u32),
                            macro_id,
                            palette_len: self.palette.len(),
                        });
                    };
                    let body = &def.body;
                    let mut body_node_map = Vec::with_capacity(body.node_count());
                    for (b_idx, &bp) in body.nodes().iter().enumerate() {
                        let b_nid = NodeId(u32::try_from(b_idx).expect("node index fits in u32"));
                        body_node_map
                            .push(expanded.add_node_with_width(bp, body.node_input_width(b_nid)));
                    }
                    let mut in_sinks: Vec<Option<(SignalSink, u16)>> =
                        vec![None; usize::from(def.input_arity)];
                    let mut out_srcs: Vec<Option<(SignalSource, u16)>> =
                        vec![None; usize::from(def.output_arity)];

                    for edge in body.edges() {
                        match (edge.src, edge.dst) {
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                expanded.connect_hops(
                                    SignalSource::NodeOut {
                                        node: body_node_map[s.index()],
                                        port: sp,
                                    },
                                    SignalSink::NodeIn {
                                        node: body_node_map[d.index()],
                                        port: dp,
                                    },
                                    edge.hops,
                                );
                            }
                            (
                                SignalSource::BoundaryIn(in_p),
                                SignalSink::NodeIn { node: d, port: dp },
                            ) => {
                                in_sinks[usize::from(in_p)] = Some((
                                    SignalSink::NodeIn {
                                        node: body_node_map[d.index()],
                                        port: dp,
                                    },
                                    edge.hops,
                                ));
                            }
                            (
                                SignalSource::NodeOut { node: s, port: sp },
                                SignalSink::BoundaryOut(out_p),
                            ) => {
                                out_srcs[usize::from(out_p)] = Some((
                                    SignalSource::NodeOut {
                                        node: body_node_map[s.index()],
                                        port: sp,
                                    },
                                    edge.hops,
                                ));
                            }
                            (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {
                                return Err(PaletteMdlError::InvalidMacroBoundary {
                                    macro_id,
                                    reason: "passthrough forbidden".to_owned(),
                                });
                            }
                        }
                    }

                    let resolved_in = in_sinks
                        .into_iter()
                        .enumerate()
                        .map(|(p, opt)| {
                            opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                                macro_id,
                                reason: format!("missing internal sink for input port {p}"),
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let resolved_out = out_srcs
                        .into_iter()
                        .enumerate()
                        .map(|(p, opt)| {
                            opt.ok_or_else(|| PaletteMdlError::InvalidMacroBoundary {
                                macro_id,
                                reason: format!("missing internal source for output port {p}"),
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;

                    host_map.push(ExpandedNode::Call {
                        in_sinks: resolved_in,
                        out_srcs: resolved_out,
                    });
                }
            }
        }

        for edge in &self.edges {
            let (mapped_src, src_extra_hops) = match edge.src {
                SignalSource::BoundaryIn(c) => (SignalSource::BoundaryIn(c), 0u16),
                SignalSource::NodeOut { node, port } => {
                    let Some(entry) = host_map.get(node.index()) else {
                        return Err(PaletteMdlError::InvalidHostEdge {
                            reason: format!("edge source node {} out of bounds", node.0),
                        });
                    };
                    match entry {
                        ExpandedNode::Prim(nid) => {
                            (SignalSource::NodeOut { node: *nid, port }, 0u16)
                        }
                        ExpandedNode::Call { out_srcs, .. } => {
                            let Some(&(s, h)) = out_srcs.get(usize::from(port)) else {
                                return Err(PaletteMdlError::InvalidHostEdge {
                                    reason: format!(
                                        "call node {} output port {port} out of bounds",
                                        node.0
                                    ),
                                });
                            };
                            (s, h)
                        }
                    }
                }
            };

            let (mapped_dst, dst_extra_hops) = match edge.dst {
                SignalSink::BoundaryOut(c) => (SignalSink::BoundaryOut(c), 0u16),
                SignalSink::NodeIn { node, port } => {
                    let Some(entry) = host_map.get(node.index()) else {
                        return Err(PaletteMdlError::InvalidHostEdge {
                            reason: format!("edge sink node {} out of bounds", node.0),
                        });
                    };
                    match entry {
                        ExpandedNode::Prim(nid) => (SignalSink::NodeIn { node: *nid, port }, 0u16),
                        ExpandedNode::Call { in_sinks, .. } => {
                            let Some(&(d, h)) = in_sinks.get(usize::from(port)) else {
                                return Err(PaletteMdlError::InvalidHostEdge {
                                    reason: format!(
                                        "call node {} input port {port} out of bounds",
                                        node.0
                                    ),
                                });
                            };
                            (d, h)
                        }
                    }
                }
            };

            let total_hops = match self.wire_delay {
                WireDelayMode::Combinational => 0,
                WireDelayMode::TicksPerHop => edge
                    .hops
                    .saturating_add(src_extra_hops.saturating_sub(1))
                    .saturating_add(dst_extra_hops.saturating_sub(1))
                    .max(1),
            };
            expanded.connect_hops(mapped_src, mapped_dst, total_hops);
        }

        expanded
            .compile()
            .map_err(PaletteMdlError::ExpandedInvariant)?;
        Ok(expanded)
    }
}

/// Computes `(L(palette), L(circuit | palette))` in bits for a [`PaletteCircuit`].
///
/// When `pc.palette.is_empty()` and there are no `Call` nodes, `L(palette) == 0.0` and
/// `L(circuit | palette)` reduces bit-identically (`0.0` diff) to [`circuit_code_bits_with_tax`].
///
/// # Errors
///
/// Returns [`PaletteMdlError`] if any macro definition or call reference is invalid or if expansion
/// violates Charter §2.5 invariants.
pub fn palette_circuit_code_bits_with_tax(
    pc: &PaletteCircuit,
    split_code_tax: bool,
) -> Result<(f64, f64), PaletteMdlError> {
    let _expanded = pc.expand_to_circuit()?;

    if pc.palette.is_empty() {
        // Exact backward reduction to Level-0 `circuit_code_bits_with_tax` (`0.0` bit diff).
        let mut lvl0 = Circuit::new(pc.width, pc.num_inputs, pc.num_outputs, pc.wire_delay);
        for &mn in &pc.nodes {
            let MacroNode::Primitive(p) = mn else {
                unreachable!("empty palette verified free of Call nodes");
            };
            lvl0.add_node(p);
        }
        for &e in &pc.edges {
            lvl0.connect_hops(e.src, e.dst, e.hops);
        }
        return Ok((0.0, circuit_code_bits_with_tax(&lvl0, 0, split_code_tax)));
    }

    let palette_bits = palette_description_bits(&pc.palette, split_code_tax);
    let n = pc.nodes.len();
    let m = pc.edges.len();
    if n == 0 && m == 0 {
        return Ok((palette_bits, 0.0));
    }

    let header_bits = elias_gamma_bits(n) + elias_gamma_bits(m);
    let palette_card = (Primitive::PALETTE_SIZE + pc.palette.len()) as f64;
    let base_node_bits = palette_card.log2();
    let k_bits = f64::from(pc.width.bits());

    let mut node_bits = 0.0;
    let mut src_ports = usize::from(pc.num_inputs);
    let mut dst_ports = usize::from(pc.num_outputs);

    for &mn in &pc.nodes {
        let (in_a, out_a) = pc.node_arities(mn)?;
        src_ports += usize::from(out_a);
        dst_ports += usize::from(in_a);
        match mn {
            MacroNode::Primitive(prim) => {
                if !split_code_tax && prim == Primitive::Split {
                    continue;
                }
                node_bits += base_node_bits;
                if let Primitive::Delay { init } = prim {
                    node_bits += if init == 0 { 1.0 } else { 1.0 + k_bits };
                }
            }
            MacroNode::Call { .. } => {
                node_bits += base_node_bits;
            }
        }
    }

    let pairs = (src_ports.max(1) * dst_ports.max(1)) as f64;
    let bit_per_wire = pairs.log2();

    let mut wiring_bits = 0.0;
    for edge in &pc.edges {
        let is_split_port1 = !split_code_tax
            && matches!(edge.src, SignalSource::NodeOut { node, port: 1 } if pc.nodes[node.index()] == MacroNode::Primitive(Primitive::Split));
        if !is_split_port1 {
            wiring_bits += bit_per_wire;
        }
    }
    wiring_bits += ticks_per_hop_extra_edge_bits(&pc.edges, pc.wire_delay);

    Ok((palette_bits, header_bits + node_bits + wiring_bits))
}

impl PaletteCircuit {
    /// Each palette node's share of `L(circuit | palette)` in bits, by the convention of
    /// [`allocate_circuit_description_bits`]: an equal part of the header, its own code, and the
    /// wires it drives or takes from a boundary input. Only boundary-to-boundary wires are unowned,
    /// so with them the shares add up to [`palette_circuit_code_bits_with_tax`].
    ///
    /// # Errors
    ///
    /// Returns [`PaletteMdlError`] if a call reference is invalid.
    pub fn node_code_bit_shares(&self, split_code_tax: bool) -> Result<Vec<f64>, PaletteMdlError> {
        let n = self.nodes.len();
        if n == 0 {
            return Ok(Vec::new());
        }
        let header_bits = elias_gamma_bits(n) + elias_gamma_bits(self.edges.len());
        let base_node_bits = ((Primitive::PALETTE_SIZE + self.palette.len()) as f64).log2();
        let k_bits = f64::from(self.width.bits());
        let untaxed_split =
            |mn: MacroNode| !split_code_tax && mn == MacroNode::Primitive(Primitive::Split);
        let mut shares = Vec::with_capacity(n);
        let mut src_ports = usize::from(self.num_inputs);
        let mut dst_ports = usize::from(self.num_outputs);
        for &mn in &self.nodes {
            let (in_a, out_a) = self.node_arities(mn)?;
            src_ports += usize::from(out_a);
            dst_ports += usize::from(in_a);
            let mut bits = header_bits / n as f64;
            if !untaxed_split(mn) {
                bits += base_node_bits;
                if let MacroNode::Primitive(Primitive::Delay { init }) = mn {
                    bits += if init == 0 { 1.0 } else { 1.0 + k_bits };
                }
            }
            shares.push(bits);
        }
        let bit_per_wire = ((src_ports.max(1) * dst_ports.max(1)) as f64).log2();
        for edge in &self.edges {
            let free = matches!(edge.src, SignalSource::NodeOut { node, port: 1 }
                if untaxed_split(self.nodes[node.index()]));
            let wire_bits = if free { 0.0 } else { bit_per_wire }
                + ticks_per_hop_extra_edge_bits(std::slice::from_ref(edge), self.wire_delay);
            match (edge.src, edge.dst) {
                (SignalSource::NodeOut { node, .. }, _)
                | (SignalSource::BoundaryIn(_), SignalSink::NodeIn { node, .. }) => {
                    shares[node.index()] += wire_bits;
                }
                (SignalSource::BoundaryIn(_), SignalSink::BoundaryOut(_)) => {}
            }
        }
        Ok(shares)
    }
}

/// Replaces `instances` (strictly pairwise node-disjoint, boundary-complete subgraphs) inside
/// `circuit` with atomic `Call` nodes to `macro_def`, returning the compressed [`PaletteCircuit`].
///
/// Rejects overlapping occurrences (preventing interior-node double counting) and hidden external
/// dependencies (unmapped edges crossing into or out of any instance).
///
/// # Errors
///
/// Returns [`PaletteMdlError`] on invalid `macro_def`, overlap, hidden boundary dependency, or
/// if the resulting expanded graph fails §2.5 invariants.
pub fn replace_disjoint_subgraphs_with_macro(
    circuit: &Circuit,
    macro_def: &MacroDef,
    instances: &[SubgraphInstance],
) -> Result<PaletteCircuit, PaletteMdlError> {
    validate_macro_def(0, macro_def, circuit.width(), circuit.wire_delay())?;
    let node_count = circuit.node_count();

    let mut owner_of_node: Vec<Option<usize>> = vec![None; node_count];
    for (inst_idx, inst) in instances.iter().enumerate() {
        if inst.nodes.is_empty() {
            return Err(PaletteMdlError::InvalidSubgraphInstance {
                instance: inst_idx,
                reason: "subgraph node set is empty".to_owned(),
            });
        }
        if inst.input_edges.len() != usize::from(macro_def.input_arity) {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "input edge count {} != macro input_arity {}",
                    inst.input_edges.len(),
                    macro_def.input_arity
                ),
            });
        }
        if inst.output_edges.len() != usize::from(macro_def.output_arity) {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "output edge count {} != macro output_arity {}",
                    inst.output_edges.len(),
                    macro_def.output_arity
                ),
            });
        }
        for &nid in &inst.nodes {
            if nid.index() >= node_count {
                return Err(PaletteMdlError::InvalidSubgraphInstance {
                    instance: inst_idx,
                    reason: format!("node {} out of bounds 0..{node_count}", nid.0),
                });
            }
            if let Some(prev_inst) = owner_of_node[nid.index()] {
                return Err(PaletteMdlError::OverlappingInstances {
                    first: prev_inst,
                    second: inst_idx,
                    shared_node: nid,
                });
            }
            owner_of_node[nid.index()] = Some(inst_idx);
        }
    }

    // Verify exact boundary completeness: every edge crossing into or out of each `inst` must be
    // mapped in `input_edges` / `output_edges` with no hidden external dependencies.
    let mut in_port_lookup: std::collections::BTreeMap<(SignalSource, SignalSink), (usize, u16)> =
        std::collections::BTreeMap::new();
    let mut out_port_lookup: std::collections::BTreeMap<(SignalSource, SignalSink), (usize, u16)> =
        std::collections::BTreeMap::new();

    for (inst_idx, inst) in instances.iter().enumerate() {
        let mut expected_in = BTreeSet::new();
        let mut expected_out = BTreeSet::new();
        for edge in circuit.edges() {
            let src_in = matches!(edge.src, SignalSource::NodeOut { node, .. } if owner_of_node[node.index()] == Some(inst_idx));
            let dst_in = matches!(edge.dst, SignalSink::NodeIn { node, .. } if owner_of_node[node.index()] == Some(inst_idx));
            if !src_in && dst_in {
                expected_in.insert((edge.src, edge.dst));
            } else if src_in && !dst_in {
                expected_out.insert((edge.src, edge.dst));
            }
        }

        let mut seen_in = BTreeSet::new();
        for (port_idx, &(src, dst)) in inst.input_edges.iter().enumerate() {
            if !expected_in.contains(&(src, dst)) || !seen_in.insert((src, dst)) {
                return Err(PaletteMdlError::HiddenExternalDependency {
                    instance: inst_idx,
                    reason: format!(
                        "input_edges[{port_idx}] ({src:?} -> {dst:?}) is not a valid unique crossing edge"
                    ),
                });
            }
            in_port_lookup.insert((src, dst), (inst_idx, port_idx as u16));
        }
        if seen_in.len() != expected_in.len() {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "unmapped incoming edges into subgraph ({} mapped vs {} crossing)",
                    seen_in.len(),
                    expected_in.len()
                ),
            });
        }

        let mut seen_out = BTreeSet::new();
        for (port_idx, &(src, dst)) in inst.output_edges.iter().enumerate() {
            if !expected_out.contains(&(src, dst)) || !seen_out.insert((src, dst)) {
                return Err(PaletteMdlError::HiddenExternalDependency {
                    instance: inst_idx,
                    reason: format!(
                        "output_edges[{port_idx}] ({src:?} -> {dst:?}) is not a valid unique crossing edge"
                    ),
                });
            }
            out_port_lookup.insert((src, dst), (inst_idx, port_idx as u16));
        }
        if seen_out.len() != expected_out.len() {
            return Err(PaletteMdlError::HiddenExternalDependency {
                instance: inst_idx,
                reason: format!(
                    "unmapped outgoing edges leaving subgraph ({} mapped vs {} crossing)",
                    seen_out.len(),
                    expected_out.len()
                ),
            });
        }
    }

    let mut nodes = Vec::new();
    let mut kept_node_map: Vec<Option<NodeId>> = vec![None; node_count];
    for (idx, &prim) in circuit.nodes().iter().enumerate() {
        if owner_of_node[idx].is_none() {
            let new_id = NodeId(nodes.len() as u32);
            kept_node_map[idx] = Some(new_id);
            nodes.push(MacroNode::Primitive(prim));
        }
    }
    let mut call_nodes: Vec<NodeId> = Vec::with_capacity(instances.len());
    for _ in instances {
        let new_id = NodeId(nodes.len() as u32);
        call_nodes.push(new_id);
        nodes.push(MacroNode::Call { macro_id: 0 });
    }

    let mut edges = Vec::new();
    for edge in circuit.edges() {
        let src_owner = match edge.src {
            SignalSource::BoundaryIn(_) => None,
            SignalSource::NodeOut { node, .. } => owner_of_node[node.index()],
        };
        let dst_owner = match edge.dst {
            SignalSink::BoundaryOut(_) => None,
            SignalSink::NodeIn { node, .. } => owner_of_node[node.index()],
        };
        if let (Some(so), Some(do_)) = (src_owner, dst_owner)
            && so == do_
        {
            // Strictly internal edge removed into macro body.
            continue;
        }

        let new_src = match edge.src {
            SignalSource::BoundaryIn(c) => SignalSource::BoundaryIn(c),
            SignalSource::NodeOut { node, port } => {
                if owner_of_node[node.index()].is_some() {
                    let &(inst_idx, out_port) = out_port_lookup
                        .get(&(edge.src, edge.dst))
                        .expect("verified crossing output edge");
                    SignalSource::NodeOut {
                        node: call_nodes[inst_idx],
                        port: u8::try_from(out_port).expect("macro output port fits in u8"),
                    }
                } else {
                    SignalSource::NodeOut {
                        node: kept_node_map[node.index()].expect("kept node mapped"),
                        port,
                    }
                }
            }
        };

        let new_dst = match edge.dst {
            SignalSink::BoundaryOut(c) => SignalSink::BoundaryOut(c),
            SignalSink::NodeIn { node, port } => {
                if owner_of_node[node.index()].is_some() {
                    let &(inst_idx, in_port) = in_port_lookup
                        .get(&(edge.src, edge.dst))
                        .expect("verified crossing input edge");
                    SignalSink::NodeIn {
                        node: call_nodes[inst_idx],
                        port: u8::try_from(in_port).expect("macro input port fits in u8"),
                    }
                } else {
                    SignalSink::NodeIn {
                        node: kept_node_map[node.index()].expect("kept node mapped"),
                        port,
                    }
                }
            }
        };

        edges.push(Edge {
            src: new_src,
            dst: new_dst,
            hops: edge.hops,
        });
    }

    let pc = PaletteCircuit {
        width: circuit.width(),
        num_inputs: circuit.num_inputs(),
        num_outputs: circuit.num_outputs(),
        wire_delay: circuit.wire_delay(),
        palette: vec![macro_def.clone()],
        nodes,
        edges,
    };
    let _ = pc.expand_to_circuit()?;
    Ok(pc)
}

/// Expands every `MacroNode::Call` in a [`PaletteCircuit`] back to flat Level-0 primitives.
///
/// # Errors
///
/// Returns [`PaletteMdlError`] if any macro definition or host wiring is invalid.
pub fn expand_macros_to_primitives(pc: &PaletteCircuit) -> Result<Circuit, PaletteMdlError> {
    pc.expand_to_circuit()
}

/// Evaluates exact whole-graph MDL re-encoding cost `L_before` vs `L(palette) + L(circuit | palette)`.
///
/// # Errors
///
/// Returns [`PaletteMdlError`] if `pc` fails validation or §2.5 expansion.
pub fn evaluate_whole_graph_reencoding(
    original: &Circuit,
    pc: &PaletteCircuit,
    split_code_tax: bool,
) -> Result<WholeGraphReencodingCost, PaletteMdlError> {
    let l_before_bits = circuit_code_bits_with_tax(original, 0, split_code_tax);
    let (palette_bits, circuit_given_palette_bits) =
        palette_circuit_code_bits_with_tax(pc, split_code_tax)?;
    let l_after_bits = palette_bits + circuit_given_palette_bits;
    Ok(WholeGraphReencodingCost {
        l_before_bits,
        palette_bits,
        circuit_given_palette_bits,
        l_after_bits,
        net_savings_bits: l_before_bits - l_after_bits,
    })
}
