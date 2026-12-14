//! Zero-resaturation certificate and axiom-library `TRUNC` lifting
//! ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$, $k < k'$) over the ring fragment $\mathcal{R}$.
//!
//! Architectural isolation: depends only on `crate::substrate`, `crate::metrics::mdl`, and
//! `crate::structural::proof_checker` — **zero** `egraph` imports and **0** re-saturation steps.

use std::fmt;

use crate::metrics::mdl::{
    AxiomLibrary, TruncLiftCounters, TruncLiftError, lift_axiom_library_ring_fragment,
    lift_ring_fragment_trunc, validate_ring_fragment_circuit,
};
use crate::substrate::{Primitive, Width};

use super::{
    EquivalenceProofCertificate, ExplicitStateRelation, LiveStatePairSpec, ProofBudget,
    check_equivalence_certificate, compute_latency_spec, verify_axiom_library,
};

/// Error returned when `TRUNC`-lifting an [`EquivalenceProofCertificate`] or [`AxiomLibrary`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertTruncLiftError {
    /// Source certificate did not carry a proven outcome.
    UnprovenSourceCertificate(String),
    /// Target width $k$ was not strictly narrower than source width $k'$.
    InvalidWidthDirection { src_width: Width, dst_width: Width },
    /// Certificate width disagreed with `lhs_body`, `rhs_body`, or `AxiomEntry` width.
    WidthMismatch(String),
    /// Wire-delay mode disagreed between certificate and circuit bodies.
    WireDelayMismatch(String),
    /// Unmasked `DELAY` init or invalid state-relation value before or after lifting.
    InvalidState(String),
    /// Underlying syntactic ring-fragment lift failed (e.g., `Eqz` or non-ring primitive).
    RingLift(TruncLiftError),
    /// Source certificate failed independent verification prior to lifting.
    SourceVerificationFailed(String),
    /// Lifted certificate failed independent verification at `dst_width`.
    LiftedVerificationFailed(String),
    /// Lifted [`AxiomLibrary`] failed `verify_axiom_library` or metadata checks.
    InvalidLibrary(String),
}

impl fmt::Display for CertTruncLiftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnprovenSourceCertificate(msg) => {
                write!(f, "source certificate is not proven: {msg}")
            }
            Self::InvalidWidthDirection {
                src_width,
                dst_width,
            } => write!(
                f,
                "invalid TRUNC certificate lift width: dst k={} >= src k'={}",
                dst_width.bits(),
                src_width.bits()
            ),
            Self::WidthMismatch(msg) => write!(f, "certificate width mismatch: {msg}"),
            Self::WireDelayMismatch(msg) => write!(f, "certificate wire_delay mismatch: {msg}"),
            Self::InvalidState(msg) => write!(f, "invalid DELAY/state-relation value: {msg}"),
            Self::RingLift(err) => write!(f, "ring-fragment lift failed: {err}"),
            Self::SourceVerificationFailed(msg) => {
                write!(f, "source certificate verification failed: {msg}")
            }
            Self::LiftedVerificationFailed(msg) => {
                write!(f, "lifted certificate verification failed: {msg}")
            }
            Self::InvalidLibrary(msg) => write!(f, "lifted axiom library invalid: {msg}"),
        }
    }
}

impl std::error::Error for CertTruncLiftError {}

impl From<TruncLiftError> for CertTruncLiftError {
    fn from(err: TruncLiftError) -> Self {
        match err {
            TruncLiftError::InvalidWidthDirection {
                src_width,
                dst_width,
            } => Self::InvalidWidthDirection {
                src_width,
                dst_width,
            },
            TruncLiftError::UnmaskedDelayInit {
                node,
                init,
                width,
                context,
            } => Self::InvalidState(format!(
                "unmasked DELAY init={init} > mask={} at node {node} ({context})",
                width.mask()
            )),
            other => Self::RingLift(other),
        }
    }
}

fn validate_state_relation_for_width(
    rel: &ExplicitStateRelation,
    lhs_reg_count: usize,
    rhs_reg_count: usize,
    width: Width,
    phase: &str,
) -> Result<(), CertTruncLiftError> {
    let mask = width.mask();
    let check_vec =
        |vals: &[u64], expected: usize, label: &str| -> Result<(), CertTruncLiftError> {
            if vals.len() != expected {
                return Err(CertTruncLiftError::InvalidState(format!(
                    "{phase} {label} length {} != expected {expected}",
                    vals.len()
                )));
            }
            for (idx, &v) in vals.iter().enumerate() {
                if v > mask {
                    return Err(CertTruncLiftError::InvalidState(format!(
                        "{phase} {label}[{idx}]={v} exceeds k={} mask={mask}",
                        width.bits()
                    )));
                }
            }
            Ok(())
        };

    check_vec(&rel.lhs_reset_regs, lhs_reg_count, "lhs_reset_regs")?;
    check_vec(&rel.rhs_reset_regs, rhs_reg_count, "rhs_reset_regs")?;
    for (idx, lp) in rel.live_pairs.iter().enumerate() {
        check_vec(
            &lp.lhs_live_regs,
            lhs_reg_count,
            &format!("live_pairs[{idx}].lhs_live_regs"),
        )?;
        check_vec(
            &lp.rhs_live_regs,
            rhs_reg_count,
            &format!("live_pairs[{idx}].rhs_live_regs"),
        )?;
    }
    Ok(())
}

fn validate_circuit_delay_inits(
    circuit: &crate::substrate::Circuit,
    width: Width,
    label: &str,
) -> Result<(), CertTruncLiftError> {
    let mask = width.mask();
    for (idx, &prim) in circuit.nodes().iter().enumerate() {
        if let Primitive::Delay { init } = prim
            && init > mask
        {
            return Err(CertTruncLiftError::InvalidState(format!(
                "{label} node {idx} has unmasked DELAY init={init} > k={} mask={mask}",
                width.bits()
            )));
        }
    }
    Ok(())
}

/// Independently lifts a verified ring-fragment [`EquivalenceProofCertificate`] from `cert.width`
/// to strictly narrower `dst_width` and verifies it from scratch at `dst_width` via
/// [`check_equivalence_certificate`] with **0 e-graph re-saturation steps**.
///
/// # Errors
///
/// Rejects:
/// - non-proven `cert.outcome`,
/// - invalid width direction (`dst_width.bits() >= cert.width.bits()`),
/// - mismatched `cert.width` vs `lhs_body.width()` / `rhs_body.width()` or `wire_delay`,
/// - any non-ring primitive (`Eqz`, etc.) on `lhs_body` or `rhs_body`,
/// - any unmasked `DELAY` init or invalid `state_relation` value before or after lifting,
/// - any tampered source certificate (`node_perm_rhs_to_lhs`, `state_relation`, `latency`, `outcome`),
/// - or failure of `check_equivalence_certificate(&lifted_cert, budget)`.
pub fn lift_equivalence_certificate_trunc(
    cert: &EquivalenceProofCertificate,
    dst_width: Width,
    budget: ProofBudget,
) -> Result<EquivalenceProofCertificate, CertTruncLiftError> {
    if !cert.outcome.is_proven() {
        return Err(CertTruncLiftError::UnprovenSourceCertificate(format!(
            "{:?}",
            cert.outcome
        )));
    }
    if dst_width.bits() >= cert.width.bits() {
        return Err(CertTruncLiftError::InvalidWidthDirection {
            src_width: cert.width,
            dst_width,
        });
    }
    if cert.lhs_body.width() != cert.width || cert.rhs_body.width() != cert.width {
        return Err(CertTruncLiftError::WidthMismatch(format!(
            "cert={} lhs={} rhs={}",
            cert.width.bits(),
            cert.lhs_body.width().bits(),
            cert.rhs_body.width().bits()
        )));
    }
    if cert.lhs_body.wire_delay() != cert.wire_delay
        || cert.rhs_body.wire_delay() != cert.wire_delay
    {
        return Err(CertTruncLiftError::WireDelayMismatch(
            "lhs_body or rhs_body wire_delay mismatches certificate".to_owned(),
        ));
    }

    validate_circuit_delay_inits(&cert.lhs_body, cert.width, "source lhs_body")?;
    validate_circuit_delay_inits(&cert.rhs_body, cert.width, "source rhs_body")?;

    let src_lhs_compiled = cert
        .lhs_body
        .compile()
        .map_err(|e| CertTruncLiftError::InvalidState(format!("lhs_body compile: {e}")))?;
    let src_rhs_compiled = cert
        .rhs_body
        .compile()
        .map_err(|e| CertTruncLiftError::InvalidState(format!("rhs_body compile: {e}")))?;
    validate_state_relation_for_width(
        &cert.state_relation,
        src_lhs_compiled.total_registers(),
        src_rhs_compiled.total_registers(),
        cert.width,
        "pre-lift",
    )?;

    validate_ring_fragment_circuit(&cert.lhs_body, "cert.lhs_body")?;
    validate_ring_fragment_circuit(&cert.rhs_body, "cert.rhs_body")?;

    let (src_recheck, _, _, _) = check_equivalence_certificate(cert, budget);
    if !src_recheck.is_proven() {
        return Err(CertTruncLiftError::SourceVerificationFailed(format!(
            "{src_recheck:?}"
        )));
    }

    let lifted_lhs = lift_ring_fragment_trunc(&cert.lhs_body, dst_width)?;
    let lifted_rhs = lift_ring_fragment_trunc(&cert.rhs_body, dst_width)?;
    validate_circuit_delay_inits(&lifted_lhs, dst_width, "lifted lhs_body")?;
    validate_circuit_delay_inits(&lifted_rhs, dst_width, "lifted rhs_body")?;

    let dst_mask = dst_width.mask();
    let lifted_state_relation = ExplicitStateRelation {
        lhs_reset_regs: cert
            .state_relation
            .lhs_reset_regs
            .iter()
            .map(|&v| v & dst_mask)
            .collect(),
        rhs_reset_regs: cert
            .state_relation
            .rhs_reset_regs
            .iter()
            .map(|&v| v & dst_mask)
            .collect(),
        live_pairs: cert
            .state_relation
            .live_pairs
            .iter()
            .map(|lp| LiveStatePairSpec {
                instance_index: lp.instance_index,
                lhs_live_regs: lp.lhs_live_regs.iter().map(|&v| v & dst_mask).collect(),
                rhs_live_regs: lp.rhs_live_regs.iter().map(|&v| v & dst_mask).collect(),
            })
            .collect(),
    };

    let dst_lhs_compiled = lifted_lhs
        .compile()
        .map_err(|e| CertTruncLiftError::InvalidState(format!("lifted lhs_body compile: {e}")))?;
    let dst_rhs_compiled = lifted_rhs
        .compile()
        .map_err(|e| CertTruncLiftError::InvalidState(format!("lifted rhs_body compile: {e}")))?;
    validate_state_relation_for_width(
        &lifted_state_relation,
        dst_lhs_compiled.total_registers(),
        dst_rhs_compiled.total_registers(),
        dst_width,
        "post-lift",
    )?;

    let lifted_latency = compute_latency_spec(&lifted_lhs, &lifted_rhs)
        .map_err(|e| CertTruncLiftError::InvalidState(format!("lifted latency: {e}")))?;
    if lifted_latency != cert.latency {
        return Err(CertTruncLiftError::InvalidState(format!(
            "lifted latency {lifted_latency:?} differs from source {:?}",
            cert.latency
        )));
    }

    let mut lifted_cert = EquivalenceProofCertificate {
        width: dst_width,
        wire_delay: cert.wire_delay,
        lhs_body: lifted_lhs,
        rhs_body: lifted_rhs,
        interface: cert.interface.clone(),
        latency: lifted_latency,
        state_relation: lifted_state_relation,
        outcome: cert.outcome.clone(),
        checker_steps: 0,
        product_states_visited: 0,
        combinational_valuations_checked: 0,
        node_perm_rhs_to_lhs: cert.node_perm_rhs_to_lhs.clone(),
    };

    let (rechecked, steps, states, val_checked) =
        check_equivalence_certificate(&lifted_cert, budget);
    if !rechecked.is_proven() {
        return Err(CertTruncLiftError::LiftedVerificationFailed(format!(
            "{rechecked:?}"
        )));
    }
    lifted_cert.outcome = rechecked;
    lifted_cert.checker_steps = steps;
    lifted_cert.product_states_visited = states;
    lifted_cert.combinational_valuations_checked = val_checked;

    Ok(lifted_cert)
}

/// Complete verified bundle returned by [`lift_axiom_library_trunc`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiftedAxiomLibrary {
    /// Filtered and lifted [`AxiomLibrary`] at `dst_width`.
    pub library: AxiomLibrary,
    /// Lifted and independently verified [`EquivalenceProofCertificate`] per surviving entry.
    pub certificates: Vec<EquivalenceProofCertificate>,
    /// Mapping from source library indices to lifted library indices (`None` if non-ring rejected).
    pub id_map: Vec<Option<usize>>,
    /// Telemetry counters (`attempted`, `verified`, `rejected_non_ring`).
    pub counters: TruncLiftCounters,
    /// E-graph re-saturation steps executed (strictly `0` by construction).
    pub egraph_resaturation_steps: u64,
}

/// Filters `library` to ring-fragment axioms (including transitive ring-fragment Level-2+ entries),
/// lifts both `library` and matching `certs` to strictly narrower `dst_width`, and independently
/// verifies every lifted certificate and the lifted library via [`verify_axiom_library`] with
/// **0 e-graph re-saturation steps**.
///
/// # Errors
///
/// Returns [`CertTruncLiftError`] if `certs.len() != library.entries.len()`, if any certificate
/// is tampered, unproven, has an invalid width direction or unmasked `DELAY` init, or if
/// `verify_axiom_library` fails on the lifted library.
pub fn lift_axiom_library_trunc(
    library: &AxiomLibrary,
    certs: &[EquivalenceProofCertificate],
    dst_width: Width,
    budget: ProofBudget,
) -> Result<LiftedAxiomLibrary, CertTruncLiftError> {
    if certs.len() != library.entries.len() {
        return Err(CertTruncLiftError::InvalidLibrary(format!(
            "certificate count {} does not match library entry count {}",
            certs.len(),
            library.entries.len()
        )));
    }

    // First validate every source certificate's metadata, width direction, and state invariants
    // so tampered certificates on rejected entries are never silently masked.
    for (idx, (entry, cert)) in library.entries.iter().zip(certs.iter()).enumerate() {
        if !cert.outcome.is_proven() {
            return Err(CertTruncLiftError::UnprovenSourceCertificate(format!(
                "entry {idx}: {:?}",
                cert.outcome
            )));
        }
        if dst_width.bits() >= entry.def.body.width().bits()
            || dst_width.bits() >= cert.width.bits()
        {
            return Err(CertTruncLiftError::InvalidWidthDirection {
                src_width: cert.width,
                dst_width,
            });
        }
        if cert.width != entry.def.body.width()
            || cert.lhs_body.width() != cert.width
            || cert.rhs_body.width() != cert.width
        {
            return Err(CertTruncLiftError::WidthMismatch(format!(
                "entry {idx}: entry={} cert={} lhs={} rhs={}",
                entry.def.body.width().bits(),
                cert.width.bits(),
                cert.lhs_body.width().bits(),
                cert.rhs_body.width().bits()
            )));
        }
        validate_circuit_delay_inits(
            &cert.lhs_body,
            cert.width,
            &format!("entry {idx} cert.lhs_body"),
        )?;
        validate_circuit_delay_inits(
            &cert.rhs_body,
            cert.width,
            &format!("entry {idx} cert.rhs_body"),
        )?;
    }

    let ring_lift = lift_axiom_library_ring_fragment(library, dst_width)?;
    let mut lifted_certs = Vec::with_capacity(ring_lift.library.entries.len());

    for (old_id, mapped) in ring_lift.id_map.iter().enumerate() {
        if mapped.is_some() {
            let lifted_cert =
                lift_equivalence_certificate_trunc(&certs[old_id], dst_width, budget)?;
            lifted_certs.push(lifted_cert);
        }
    }

    let lib_certs = verify_axiom_library(&ring_lift.library, budget)
        .map_err(CertTruncLiftError::InvalidLibrary)?;
    if lib_certs.len() != ring_lift.library.entries.len() {
        return Err(CertTruncLiftError::InvalidLibrary(format!(
            "verify_axiom_library returned {} certs for {} entries",
            lib_certs.len(),
            ring_lift.library.entries.len()
        )));
    }

    let mut counters = ring_lift.counters;
    counters.trunc_lifts_verified = ring_lift.library.len() as u64;

    Ok(LiftedAxiomLibrary {
        library: ring_lift.library,
        certificates: lifted_certs,
        id_map: ring_lift.id_map,
        counters,
        egraph_resaturation_steps: 0,
    })
}
