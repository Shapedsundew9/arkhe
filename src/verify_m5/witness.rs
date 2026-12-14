//! Self-contained replayable `TRUNC`-lifted axiom witness export for `arkhe verify-m5 --witness-out`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::BuildProvenance;
use crate::harness::transfer_runner::{HoistedSourceEntry, SourceCacheKey};
use crate::harness::trunc_transfer::{TruncTransferCaseResult, TruncTransferTaskSpec};
use crate::metrics::mdl::{AxiomLibrary, TruncLiftCounters};
use crate::structural::proof_checker::{
    EquivalenceProofCertificate, ProofBudget, check_equivalence_certificate,
    lift_axiom_library_trunc, verify_axiom_library,
};

/// Self-contained replayable verified `TRUNC`-lifted axiom witness exported via `--witness-out`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct M5TruncWitnessExport {
    pub schema_version: u32,
    pub provenance: BuildProvenance,
    pub task_id: String,
    pub seed: u64,
    pub src_width_bits: u8,
    pub dst_width_bits: u8,
    pub source_id: String,
    pub source_library: AxiomLibrary,
    pub source_certificates: Vec<EquivalenceProofCertificate>,
    pub lifted_library: AxiomLibrary,
    pub lifted_certificates: Vec<EquivalenceProofCertificate>,
    pub lift_counters: TruncLiftCounters,
    pub egraph_resaturation_steps: u64,
    pub t_lock_arm_a: Option<u64>,
    pub t_lock_arm_b: Option<u64>,
    pub t_lock_arm_c: Option<u64>,
    pub speedup_ac_ticks: Option<i64>,
    pub speedup_bc_ticks: Option<i64>,
}

/// Independently verifies a [`M5TruncWitnessExport`] via zero-resaturation `TRUNC` lifting and
/// equivalence certificate re-checking.
///
/// # Errors
///
/// Returns an error if source verification, `TRUNC` lifting, certificate checking, or
/// lifted library validation fails.
pub fn verify_m5_trunc_witness(w: &M5TruncWitnessExport) -> Result<(), String> {
    if w.egraph_resaturation_steps != 0 {
        return Err(format!(
            "witness egraph_resaturation_steps={} must be 0",
            w.egraph_resaturation_steps
        ));
    }
    if w.lifted_library.is_empty() || w.lift_counters.trunc_lifts_verified == 0 {
        return Err("witness lifted_library must contain at least one verified axiom".to_owned());
    }
    let src_certs = verify_axiom_library(&w.source_library, ProofBudget::default())
        .map_err(|e| format!("source library verification failed: {e}"))?;
    let dst_width = crate::substrate::Width::new(w.dst_width_bits)
        .map_err(|e| format!("invalid dst_width_bits {}: {e:?}", w.dst_width_bits))?;
    let relifted = lift_axiom_library_trunc(
        &w.source_library,
        &src_certs,
        dst_width,
        ProofBudget::default(),
    )
    .map_err(|e| format!("re-lifting witness source_library failed: {e:?}"))?;
    if relifted.egraph_resaturation_steps != 0 {
        return Err("re-lifted witness executed non-zero egraph resaturation".to_owned());
    }
    if relifted.library != w.lifted_library {
        return Err("re-lifted library differs from exported lifted_library".to_owned());
    }
    verify_axiom_library(&w.lifted_library, ProofBudget::default())
        .map_err(|e| format!("lifted library verification failed: {e}"))?;
    for cert in &w.lifted_certificates {
        let (out, _, _, _) = check_equivalence_certificate(cert, ProofBudget::default());
        if !out.is_proven() {
            return Err(format!(
                "lifted witness certificate failed independent check: {out:?}"
            ));
        }
    }
    Ok(())
}

/// Exports the first verified `G5.4` `TRUNC`-lifted witness to `path`.
///
/// # Errors
///
/// Returns an error if no qualifying `G5.4` episode exists, witness verification fails, or
/// filesystem write fails.
pub fn export_first_trunc_witness(
    tasks: &[TruncTransferTaskSpec],
    cases_by_task: &[Vec<&TruncTransferCaseResult>],
    source_cache: &BTreeMap<SourceCacheKey, HoistedSourceEntry>,
    path: &Path,
) -> Result<String, String> {
    let mut chosen: Option<(&TruncTransferTaskSpec, &TruncTransferCaseResult)> = None;
    for (task, cases) in tasks.iter().zip(cases_by_task.iter()) {
        if let Some(&ep) = cases.iter().find(|ep| {
            ep.source_a.promotions_committed >= 1
                && ep.lift_counters.trunc_lifts_verified >= 1
                && ep.lift_errors == 0
                && ep.arm_c.arm.locked
                && ep.arm_c.arm.cliff.sprout_blocked_max_nodes == 0
                && ep.parity_c_le_max_ab
        }) {
            chosen = Some((task, ep));
            break;
        }
    }
    let (task, ep) = chosen.ok_or_else(|| {
        "no verified G5.4 TRUNC-lifted episode found for --witness-out".to_owned()
    })?;
    let src_key = SourceCacheKey::from_subtask(&task.source, ep.seed);
    let src_entry = source_cache
        .get(&src_key)
        .ok_or_else(|| format!("missing hoisted source entry {src_key:?}"))?;
    let src_certs = verify_axiom_library(&src_entry.library, ProofBudget::default())
        .map_err(|e| format!("witness source_library verification failed: {e}"))?;
    let lifted = lift_axiom_library_trunc(
        &src_entry.library,
        &src_certs,
        task.dst_width,
        ProofBudget::default(),
    )
    .map_err(|e| format!("witness TRUNC lifting failed: {e:?}"))?;

    let horizon = task.target.horizon;
    let speedup_ac_ticks = ep
        .arm_c
        .arm
        .t_lock
        .map(|tc| ep.arm_a.arm.t_lock.unwrap_or(horizon) as i64 - tc as i64);
    let speedup_bc_ticks = ep
        .arm_c
        .arm
        .t_lock
        .map(|tc| ep.arm_b.arm.t_lock.unwrap_or(horizon) as i64 - tc as i64);

    let witness = M5TruncWitnessExport {
        schema_version: 1,
        provenance: BuildProvenance::current(),
        task_id: task.id.clone(),
        seed: ep.seed,
        src_width_bits: task.src_width.bits(),
        dst_width_bits: task.dst_width.bits(),
        source_id: task.source.source_id.clone(),
        source_library: src_entry.library.clone(),
        source_certificates: src_certs,
        lifted_library: lifted.library,
        lifted_certificates: lifted.certificates,
        lift_counters: lifted.counters,
        egraph_resaturation_steps: lifted.egraph_resaturation_steps,
        t_lock_arm_a: ep.arm_a.arm.t_lock,
        t_lock_arm_b: ep.arm_b.arm.t_lock,
        t_lock_arm_c: ep.arm_c.arm.t_lock,
        speedup_ac_ticks,
        speedup_bc_ticks,
    };
    verify_m5_trunc_witness(&witness)?;

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed creating witness parent dir: {e}"))?;
    }
    let json = serde_json::to_string_pretty(&witness)
        .map_err(|e| format!("failed serializing M5 TRUNC witness: {e}"))?;
    fs::write(path, json).map_err(|e| format!("failed writing M5 TRUNC witness: {e}"))?;
    Ok(path.display().to_string())
}
