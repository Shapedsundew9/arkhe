//! The locked cell roles of `M6a` (`DR #71`, parts 2 and 3) and the fixed constants of the suite.

use crate::env::interactive_tasks::M6TaskKind;
use crate::harness::action_tasks::{ActionTaskSpec, M6Regime};

/// Suite id.
pub const VERIFY_M6_SUITE_ID: &str = "verify-m6";
/// Holm and audit family-wise level.
pub const ALPHA: f64 = 0.01;
/// Clean rate target of `G6.3a` and `G6.4`.
pub const CLEAN_TARGET: f64 = 0.95;
/// Noisy rate target of `G6.4`.
pub const NOISY_TARGET: f64 = 0.85;
/// Clean non-inferiority `(delta_NI, pi_max)`.
pub const CLEAN_NI: (f64, f64) = (1e-9, 0.10);
/// Noisy non-inferiority `(delta_NI, pi_max)`.
pub const NOISY_NI: (f64, f64) = (0.05, 0.15);
/// `I4` tolerance in bits per symbol.
pub const CONSERVATION_TOLERANCE: f64 = 1e-11;
/// `(total seeds, seeds with a wrongful or unscorable live refutation that make a Noisy cell
/// "undecided")`. Ruled for 100 seeds only (`DR #71`, 71.10).
pub const NOISY_UNDECIDED_LIMITS: &[(usize, usize)] = &[(100, 7)];

/// What a gate asks of one cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum CellRole {
    /// Every part of the gate.
    #[serde(rename = "gated")]
    Gated,
    /// `G6.3a`: superiority only; never a pass of the whole gate.
    #[serde(rename = "causal superiority only")]
    CausalSuperiorityOnly,
    /// Reported, never gating.
    #[serde(rename = "characterisation")]
    Characterisation,
}

/// The `(k, regime)` of a spec.
const fn point(spec: ActionTaskSpec) -> (u8, M6Regime) {
    (spec.width.bits(), spec.regime)
}

/// `G6.3a` (71.8).
#[must_use]
pub const fn g63a_role(spec: ActionTaskSpec) -> CellRole {
    use M6Regime::{Clean, NoisyLow};
    match (spec.kind, point(spec)) {
        (M6TaskKind::SpuriousComparatorPair, (1 | 2, Clean)) => CellRole::Gated,
        (M6TaskKind::SpuriousFork, (1 | 2, Clean))
        | (M6TaskKind::SpuriousComparatorPair, (1, NoisyLow)) => CellRole::CausalSuperiorityOnly,
        _ => CellRole::Characterisation,
    }
}

/// `G6.3b` (71.9).
#[must_use]
pub const fn g63b_role(spec: ActionTaskSpec) -> CellRole {
    use M6Regime::{Clean, NoisyHigh, NoisyLow};
    match (spec.kind, point(spec)) {
        (M6TaskKind::SpuriousFork, (1, Clean))
        | (M6TaskKind::SpuriousComparatorPair, (1 | 2, Clean | NoisyLow) | (1, NoisyHigh)) => {
            CellRole::Gated
        }
        _ => CellRole::Characterisation,
    }
}

/// `G6.4` (71.17).
#[must_use]
pub const fn g64_role(spec: ActionTaskSpec) -> CellRole {
    use M6Regime::{Clean, NoisyHigh, NoisyLow};
    match (spec.kind, point(spec)) {
        (M6TaskKind::TrueCausalChain, (1 | 2, Clean) | (1, NoisyHigh) | (2, NoisyLow)) => {
            CellRole::Gated
        }
        _ => CellRole::Characterisation,
    }
}

/// Whether the cell is in the `k1`, `k2` Holm families.
#[must_use]
pub const fn in_main_family(spec: ActionTaskSpec) -> bool {
    matches!(spec.width.bits(), 1 | 2)
}

/// The cells of `M6a`: `C1`-`C3` at every `k` and regime.
#[must_use]
pub fn m6a_cells() -> Vec<ActionTaskSpec> {
    ActionTaskSpec::all_cells()
        .into_iter()
        .filter(|c| !c.kind.uses_queries())
        .collect()
}

/// The report label of a cell.
#[must_use]
pub fn cell_label(spec: ActionTaskSpec) -> String {
    format!(
        "{}/k{}/{}",
        spec.kind.id(),
        spec.width.bits(),
        spec.regime.label()
    )
}
