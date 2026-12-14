//! Ring-fragment `TRUNC` theorem lifting ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$ for $k < k'$)
//! over $\mathcal{R} = \{\text{ADD}, \text{SUB}, \text{MUL}, \text{DELAY}, \text{SPLIT}\}$
//! (`docs/milestone_5_plan.md` §1.1 & `G5.2`/`G5.4`).
//!
//! Because $x \mapsto x \bmod 2^k$ is an exact ring homomorphism on $\mathcal{R}$, any verified
//! Level-0 or hierarchical macro whose expanded body, `hierarchical_body`, and transitive
//! callees contain **only** primitives in $\mathcal{R}$ lifts soundly to any strictly narrower
//! width $k < k'$ by masking every `Primitive::Delay { init }` with `init & dst_width.mask()`.
//! Any non-ring primitive (`Primitive::Eqz` or future extensions) is unconditionally rejected via
//! an explicit positive primitive allowlist.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::substrate::{Circuit, InvariantError, Primitive, Width};

use super::{AxiomEntry, AxiomLibrary, HierarchicalMacroBody, MacroDef, MacroNode, PaletteEntry};

/// Telemetry counters recorded during ring-fragment `TRUNC` lifting (`milestone_5_execution.md` §2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruncLiftCounters {
    /// Total axioms / entries evaluated for `TRUNC` lifting.
    pub trunc_lifts_attempted: u64,
    /// Lifted axioms independently verified at the target width with `0` re-saturation steps.
    pub trunc_lifts_verified: u64,
    /// Candidate axioms rejected because their body or a transitive callee used a non-ring primitive.
    pub trunc_lifts_rejected_non_ring: u64,
}

impl TruncLiftCounters {
    /// Adds `other` counters into `self` with saturating arithmetic.
    pub fn accumulate(&mut self, other: &Self) {
        self.trunc_lifts_attempted = self
            .trunc_lifts_attempted
            .saturating_add(other.trunc_lifts_attempted);
        self.trunc_lifts_verified = self
            .trunc_lifts_verified
            .saturating_add(other.trunc_lifts_verified);
        self.trunc_lifts_rejected_non_ring = self
            .trunc_lifts_rejected_non_ring
            .saturating_add(other.trunc_lifts_rejected_non_ring);
    }
}

/// Error returned when ring-fragment syntactic gating or `TRUNC` lifting fails.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TruncLiftError {
    /// Requested target width $k$ is not strictly narrower than source width $k'$ ($k \ge k'$).
    InvalidWidthDirection { src_width: Width, dst_width: Width },
    /// A primitive outside the positive ring allowlist `{Add, Sub, Mul, Delay, Split}` was encountered.
    NonRingPrimitive {
        primitive: Primitive,
        context: String,
    },
    /// A `Primitive::Delay { init }` carried unmasked bits exceeding `width.mask()`.
    UnmaskedDelayInit {
        node: usize,
        init: u64,
        width: Width,
        context: String,
    },
    /// A Level-2+ macro transitively called a macro that contains a non-ring primitive.
    TransitiveNonRingCallee { caller_id: usize, callee_id: usize },
    /// Macro or circuit metadata disagreed or failed §2.5 compilation invariants.
    InvalidStructure(String),
    /// Lifted circuit failed §2.5 compilation invariants.
    Invariant(InvariantError),
}

impl fmt::Display for TruncLiftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidWidthDirection {
                src_width,
                dst_width,
            } => write!(
                f,
                "invalid TRUNC width direction: dst k={} must be strictly narrower than src k'={}",
                dst_width.bits(),
                src_width.bits()
            ),
            Self::NonRingPrimitive { primitive, context } => write!(
                f,
                "non-ring primitive {primitive:?} rejected by ring-fragment gate ({context})"
            ),
            Self::UnmaskedDelayInit {
                node,
                init,
                width,
                context,
            } => write!(
                f,
                "unmasked DELAY init={init} exceeds width k={} mask={} at node {node} ({context})",
                width.bits(),
                width.mask()
            ),
            Self::TransitiveNonRingCallee {
                caller_id,
                callee_id,
            } => write!(
                f,
                "hierarchical macro {caller_id} transitively calls non-ring macro {callee_id}"
            ),
            Self::InvalidStructure(msg) => write!(f, "invalid structure for TRUNC lift: {msg}"),
            Self::Invariant(err) => write!(f, "circuit invariant error during TRUNC lift: {err}"),
        }
    }
}

impl std::error::Error for TruncLiftError {}

/// Explicit positive primitive allowlist for ring-fragment `TRUNC` lifting:
/// $\mathcal{R} = \{\text{ADD}, \text{SUB}, \text{MUL}, \text{DELAY}, \text{SPLIT}\}$.
///
/// Every other primitive (`Primitive::Eqz`, and any future extension) is unconditionally rejected.
#[must_use]
pub const fn is_ring_fragment_primitive(prim: Primitive) -> bool {
    matches!(
        prim,
        Primitive::Add
            | Primitive::Sub
            | Primitive::Mul
            | Primitive::Delay { .. }
            | Primitive::Split
    )
}

/// Returns `true` iff every node in `circuit` belongs to the positive ring-fragment allowlist
/// and `circuit` is uniform (not heterogeneous).
#[must_use]
pub fn is_ring_fragment_circuit(circuit: &Circuit) -> bool {
    !circuit.is_heterogeneous()
        && circuit
            .nodes()
            .iter()
            .copied()
            .all(is_ring_fragment_primitive)
}

/// Validates that `circuit` compiles under §2.5, contains only ring-fragment primitives,
/// is uniform (non-heterogeneous), and has no unmasked `DELAY` initial value
/// (`init > circuit.width().mask()`).
///
/// # Errors
///
/// Returns [`TruncLiftError`] on non-ring primitives (`Eqz`, `Trunc`, `Ext`), heterogeneous
/// circuits, unmasked `DELAY` init, or §2.5 violations.
pub fn validate_ring_fragment_circuit(
    circuit: &Circuit,
    context: &str,
) -> Result<(), TruncLiftError> {
    let width = circuit.width();
    let mask = width.mask();
    for (idx, &prim) in circuit.nodes().iter().enumerate() {
        if !is_ring_fragment_primitive(prim) {
            return Err(TruncLiftError::NonRingPrimitive {
                primitive: prim,
                context: format!("{context} node {idx}"),
            });
        }
        if let Primitive::Delay { init } = prim
            && init > mask
        {
            return Err(TruncLiftError::UnmaskedDelayInit {
                node: idx,
                init,
                width,
                context: context.to_owned(),
            });
        }
    }
    if circuit.is_heterogeneous() {
        return Err(TruncLiftError::InvalidStructure(format!(
            "{context} is heterogeneous; ring-fragment TRUNC lifting requires uniform width"
        )));
    }
    circuit.compile().map_err(TruncLiftError::Invariant)?;
    Ok(())
}

/// Validates strict narrowing `dst_width.bits() < src_width.bits()` and lifts a ring-fragment
/// Level-0 [`Circuit`] from `src_width` to `dst_width` by masking every `Primitive::Delay { init }`
/// with `init & dst_width.mask()`.
///
/// # Errors
///
/// Returns [`TruncLiftError`] if `dst_width >= src_width`, if any node uses a non-ring primitive
/// (such as `Primitive::Eqz`), if any `DELAY` init is unmasked at `src_width`, or if §2.5
/// compilation fails.
pub fn lift_ring_fragment_trunc(
    circuit: &Circuit,
    dst_width: Width,
) -> Result<Circuit, TruncLiftError> {
    let src_width = circuit.width();
    if dst_width.bits() >= src_width.bits() {
        return Err(TruncLiftError::InvalidWidthDirection {
            src_width,
            dst_width,
        });
    }
    validate_ring_fragment_circuit(circuit, "circuit")?;

    let mut lifted = Circuit::new(
        dst_width,
        circuit.num_inputs(),
        circuit.num_outputs(),
        circuit.wire_delay(),
    );
    let dst_mask = dst_width.mask();
    for &prim in circuit.nodes() {
        let masked_prim = match prim {
            Primitive::Delay { init } => Primitive::Delay {
                init: init & dst_mask,
            },
            other => other,
        };
        lifted.add_node(masked_prim);
    }
    for &edge in circuit.edges() {
        lifted.connect_hops(edge.src, edge.dst, edge.hops);
    }
    lifted.compile().map_err(TruncLiftError::Invariant)?;
    Ok(lifted)
}

/// Lifts a Level-1 [`MacroDef`] over the ring fragment from `def.body.width()` to strictly narrower `dst_width`.
///
/// # Errors
///
/// Returns [`TruncLiftError`] on invalid width direction, arity/mode mismatch, unmasked `DELAY`,
/// or non-ring primitives.
pub fn lift_macro_def_trunc(def: &MacroDef, dst_width: Width) -> Result<MacroDef, TruncLiftError> {
    if def.output_arity == 0 || def.body.node_count() == 0 {
        return Err(TruncLiftError::InvalidStructure(format!(
            "macro '{}' must have >= 1 node and >= 1 output",
            def.name
        )));
    }
    if def.body.wire_delay() != def.wire_delay
        || def.body.num_inputs() != def.input_arity
        || def.body.num_outputs() != def.output_arity
    {
        return Err(TruncLiftError::InvalidStructure(format!(
            "macro '{}' metadata mismatches body",
            def.name
        )));
    }
    let lifted_body = lift_ring_fragment_trunc(&def.body, dst_width)?;
    Ok(MacroDef {
        name: def.name.clone(),
        input_arity: def.input_arity,
        output_arity: def.output_arity,
        wire_delay: def.wire_delay,
        body: lifted_body,
    })
}

fn lift_hierarchical_body_nodes(
    hb: &HierarchicalMacroBody,
    src_width: Width,
    dst_width: Width,
    callee_remap: Option<&[Option<usize>]>,
    caller_id: usize,
) -> Result<HierarchicalMacroBody, TruncLiftError> {
    let src_mask = src_width.mask();
    let dst_mask = dst_width.mask();
    let mut nodes = Vec::with_capacity(hb.nodes.len());
    for (idx, &mn) in hb.nodes.iter().enumerate() {
        match mn {
            MacroNode::Primitive(prim) => {
                if !is_ring_fragment_primitive(prim) {
                    return Err(TruncLiftError::NonRingPrimitive {
                        primitive: prim,
                        context: format!("hierarchical macro {caller_id} node {idx}"),
                    });
                }
                if let Primitive::Delay { init } = prim
                    && init > src_mask
                {
                    return Err(TruncLiftError::UnmaskedDelayInit {
                        node: idx,
                        init,
                        width: src_width,
                        context: format!("hierarchical macro {caller_id}"),
                    });
                }
                let masked = match prim {
                    Primitive::Delay { init } => Primitive::Delay {
                        init: init & dst_mask,
                    },
                    other => other,
                };
                nodes.push(MacroNode::Primitive(masked));
            }
            MacroNode::Call { macro_id } => {
                let mapped_id = if let Some(remap) = callee_remap {
                    if macro_id >= caller_id {
                        return Err(TruncLiftError::InvalidStructure(format!(
                            "hierarchical macro {caller_id} has non-DAG callee {macro_id}"
                        )));
                    }
                    match remap.get(macro_id).copied().flatten() {
                        Some(new_id) => new_id,
                        None => {
                            return Err(TruncLiftError::TransitiveNonRingCallee {
                                caller_id,
                                callee_id: macro_id,
                            });
                        }
                    }
                } else {
                    macro_id
                };
                nodes.push(MacroNode::Call {
                    macro_id: mapped_id,
                });
            }
        }
    }
    Ok(HierarchicalMacroBody {
        nodes,
        edges: hb.edges.clone(),
    })
}

/// Lifts a standalone [`PaletteEntry`] to strictly narrower `dst_width`, checking both `def.body`
/// and any `hierarchical_body` primitives against the ring-fragment allowlist.
///
/// For Level-2+ entries inside an [`AxiomLibrary`] where transitive callees must also be checked
/// and remapped, use [`lift_axiom_library_ring_fragment`] or [`lift_axiom_entry_in_library_trunc`].
///
/// # Errors
///
/// Returns [`TruncLiftError`] if width direction is invalid or any primitive is non-ring.
pub fn lift_palette_entry_trunc(
    entry: &PaletteEntry,
    dst_width: Width,
) -> Result<PaletteEntry, TruncLiftError> {
    let src_width = entry.def.body.width();
    let lifted_def = lift_macro_def_trunc(&entry.def, dst_width)?;
    let lifted_hb = match &entry.hierarchical_body {
        Some(hb) => Some(lift_hierarchical_body_nodes(
            hb, src_width, dst_width, None, 0,
        )?),
        None => None,
    };
    Ok(PaletteEntry {
        def: lifted_def,
        hierarchical_body: lifted_hb,
        reuse_depth: entry.reuse_depth,
    })
}

/// Lifts a standalone [`AxiomEntry`] to strictly narrower `dst_width`, preserving
/// `reuse_depth`, `expanded_node_count`, `source_family`, and tick/call metadata.
///
/// # Errors
///
/// Returns [`TruncLiftError`] if width direction is invalid or any primitive is non-ring.
pub fn lift_axiom_entry_trunc(
    entry: &AxiomEntry,
    dst_width: Width,
) -> Result<AxiomEntry, TruncLiftError> {
    let src_width = entry.def.body.width();
    let lifted_def = lift_macro_def_trunc(&entry.def, dst_width)?;
    let lifted_hb = match &entry.hierarchical_body {
        Some(hb) => Some(lift_hierarchical_body_nodes(
            hb, src_width, dst_width, None, 0,
        )?),
        None => None,
    };
    Ok(AxiomEntry {
        def: lifted_def,
        hierarchical_body: lifted_hb,
        reuse_depth: entry.reuse_depth,
        expanded_node_count: entry.expanded_node_count,
        source_family: entry.source_family.clone(),
        last_active_tick: entry.last_active_tick,
        idle_since_tick: entry.idle_since_tick,
        active_call_count: entry.active_call_count,
    })
}

/// Result of syntactically lifting an [`AxiomLibrary`] over the ring fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AxiomLibraryRingLift {
    /// Filtered and `TRUNC`-lifted [`AxiomLibrary`] at `dst_width`.
    pub library: AxiomLibrary,
    /// Per-source-entry index mapping (`Some(new_id)` if retained, `None` if rejected as non-ring).
    pub id_map: Vec<Option<usize>>,
    /// Attempted and non-ring-rejected counters (`trunc_lifts_verified` is populated once proof-checked).
    pub counters: TruncLiftCounters,
}

/// Lifts a specific `entry_id` inside `library` to `dst_width`, checking `def.body`,
/// `hierarchical_body`, **and** all transitive callees for strict ring-fragment membership.
///
/// # Errors
///
/// Returns [`TruncLiftError`] if `entry_id` is out of bounds, width direction is invalid,
/// the library is cyclic, or the entry or any transitive callee uses a non-ring primitive.
pub fn lift_axiom_entry_in_library_trunc(
    library: &AxiomLibrary,
    entry_id: usize,
    dst_width: Width,
) -> Result<AxiomEntry, TruncLiftError> {
    if entry_id >= library.entries.len() {
        return Err(TruncLiftError::InvalidStructure(format!(
            "entry_id {entry_id} out of range 0..{}",
            library.entries.len()
        )));
    }
    library
        .validate_acyclic()
        .map_err(|e| TruncLiftError::InvalidStructure(e.to_string()))?;

    let mut visited = vec![false; library.entries.len()];
    let mut stack = vec![entry_id];
    while let Some(id) = stack.pop() {
        if visited[id] {
            continue;
        }
        visited[id] = true;
        let entry = &library.entries[id];
        let src_width = entry.def.body.width();
        if dst_width.bits() >= src_width.bits() {
            return Err(TruncLiftError::InvalidWidthDirection {
                src_width,
                dst_width,
            });
        }
        validate_ring_fragment_circuit(&entry.def.body, &format!("axiom {id} def.body"))?;
        if let Some(ref hb) = entry.hierarchical_body {
            for (n_idx, &mn) in hb.nodes.iter().enumerate() {
                match mn {
                    MacroNode::Primitive(p) => {
                        if !is_ring_fragment_primitive(p) {
                            return Err(TruncLiftError::NonRingPrimitive {
                                primitive: p,
                                context: format!("axiom {id} hierarchical_body node {n_idx}"),
                            });
                        }
                        if let Primitive::Delay { init } = p
                            && init > src_width.mask()
                        {
                            return Err(TruncLiftError::UnmaskedDelayInit {
                                node: n_idx,
                                init,
                                width: src_width,
                                context: format!("axiom {id} hierarchical_body"),
                            });
                        }
                    }
                    MacroNode::Call { macro_id: callee } => {
                        if id != entry_id || callee != entry_id {
                            lift_axiom_entry_in_library_trunc_check_callee(
                                library, callee, id, dst_width,
                            )?;
                        }
                        stack.push(callee);
                    }
                }
            }
        }
    }
    lift_axiom_entry_trunc(&library.entries[entry_id], dst_width)
}

fn lift_axiom_entry_in_library_trunc_check_callee(
    library: &AxiomLibrary,
    callee: usize,
    caller_id: usize,
    dst_width: Width,
) -> Result<(), TruncLiftError> {
    let entry = library
        .entries
        .get(callee)
        .ok_or_else(|| TruncLiftError::InvalidStructure(format!("invalid callee {callee}")))?;
    if dst_width.bits() >= entry.def.body.width().bits() {
        return Err(TruncLiftError::InvalidWidthDirection {
            src_width: entry.def.body.width(),
            dst_width,
        });
    }
    if !is_ring_fragment_circuit(&entry.def.body) {
        return Err(TruncLiftError::TransitiveNonRingCallee {
            caller_id,
            callee_id: callee,
        });
    }
    if let Some(ref hb) = entry.hierarchical_body {
        for &mn in &hb.nodes {
            if let MacroNode::Primitive(p) = mn
                && !is_ring_fragment_primitive(p)
            {
                return Err(TruncLiftError::TransitiveNonRingCallee {
                    caller_id,
                    callee_id: callee,
                });
            }
        }
    }
    Ok(())
}

/// Syntactically filters and lifts all ring-fragment entries of `library` (and any Level-2+
/// hierarchical entries whose transitive callees all survive) to `dst_width`, remapping
/// `MacroNode::Call { macro_id }` to the filtered indices.
///
/// # Errors
///
/// Returns [`TruncLiftError`] if `library` violates DAG acyclicity, if any entry has an
/// invalid width direction ($k \ge k'$), or if an entry has an unmasked `DELAY` init or
/// invalid §2.5 body structure. Non-ring primitives (`Eqz`, etc.) and transitive non-ring
/// callees are rejected cleanly via `id_map[i] = None` and counted in `trunc_lifts_rejected_non_ring`.
pub fn lift_axiom_library_ring_fragment(
    library: &AxiomLibrary,
    dst_width: Width,
) -> Result<AxiomLibraryRingLift, TruncLiftError> {
    library
        .validate_acyclic()
        .map_err(|e| TruncLiftError::InvalidStructure(e.to_string()))?;

    let mut lifted = AxiomLibrary::new(library.split_code_tax);
    let mut id_map: Vec<Option<usize>> = vec![None; library.entries.len()];
    let mut counters = TruncLiftCounters::default();

    for (caller_id, entry) in library.entries.iter().enumerate() {
        counters.trunc_lifts_attempted += 1;
        let src_width = entry.def.body.width();
        if dst_width.bits() >= src_width.bits() {
            return Err(TruncLiftError::InvalidWidthDirection {
                src_width,
                dst_width,
            });
        }
        if entry.expanded_node_count != entry.def.body.node_count() {
            return Err(TruncLiftError::InvalidStructure(format!(
                "axiom {caller_id} expanded_node_count {} != def.body.node_count() {}",
                entry.expanded_node_count,
                entry.def.body.node_count()
            )));
        }

        // Check unmasked DELAY init before filtering on ring-fragment membership so adv_trunc_4
        // is always surfaced as an explicit error rather than silently skipped.
        let src_mask = src_width.mask();
        for (n_idx, &prim) in entry.def.body.nodes().iter().enumerate() {
            if let Primitive::Delay { init } = prim
                && init > src_mask
            {
                return Err(TruncLiftError::UnmaskedDelayInit {
                    node: n_idx,
                    init,
                    width: src_width,
                    context: format!("axiom {caller_id} def.body"),
                });
            }
        }
        if let Some(ref hb) = entry.hierarchical_body {
            for (n_idx, &mn) in hb.nodes.iter().enumerate() {
                if let MacroNode::Primitive(Primitive::Delay { init }) = mn
                    && init > src_mask
                {
                    return Err(TruncLiftError::UnmaskedDelayInit {
                        node: n_idx,
                        init,
                        width: src_width,
                        context: format!("axiom {caller_id} hierarchical_body"),
                    });
                }
            }
        }

        let def_res = lift_macro_def_trunc(&entry.def, dst_width);
        let lifted_def = match def_res {
            Ok(d) => d,
            Err(TruncLiftError::NonRingPrimitive { .. }) => {
                counters.trunc_lifts_rejected_non_ring += 1;
                continue;
            }
            Err(other) => return Err(other),
        };

        let lifted_hb = match &entry.hierarchical_body {
            Some(hb) => {
                match lift_hierarchical_body_nodes(
                    hb,
                    src_width,
                    dst_width,
                    Some(&id_map),
                    caller_id,
                ) {
                    Ok(mapped_hb) => Some(mapped_hb),
                    Err(
                        TruncLiftError::NonRingPrimitive { .. }
                        | TruncLiftError::TransitiveNonRingCallee { .. },
                    ) => {
                        counters.trunc_lifts_rejected_non_ring += 1;
                        continue;
                    }
                    Err(other) => return Err(other),
                }
            }
            None => None,
        };

        let new_id = lifted.entries.len();
        id_map[caller_id] = Some(new_id);
        lifted.entries.push(AxiomEntry {
            def: lifted_def,
            hierarchical_body: lifted_hb,
            reuse_depth: entry.reuse_depth,
            expanded_node_count: entry.expanded_node_count,
            source_family: entry.source_family.clone(),
            last_active_tick: entry.last_active_tick,
            idle_since_tick: entry.idle_since_tick,
            active_call_count: entry.active_call_count,
        });
    }

    // Validate the lifted palette's DAG & expanded Level-0 consistency.
    lifted
        .validate_acyclic()
        .map_err(|e| TruncLiftError::InvalidStructure(e.to_string()))?;

    Ok(AxiomLibraryRingLift {
        library: lifted,
        id_map,
        counters,
    })
}
