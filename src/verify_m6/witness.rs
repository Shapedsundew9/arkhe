//! Classification of live refutations from their stored cone replays (`DR #71`, 71.1).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::harness::action_runner::ActiveRecord;
use crate::harness::m6_active::ActiveSeedRecord;
use crate::harness::m6_eval::RefutedCone;

/// The live refutations of one seed or cell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefutationClasses {
    /// Wrongful refutations of exact laws.
    pub wrongful_exact: u64,
    /// Wrongful refutations of inexact laws.
    pub wrongful_inexact: u64,
    /// Refutations without a scored do-tick.
    pub unscorable: u64,
    /// Refutations that are not wrongful.
    pub correct: u64,
}

impl RefutationClasses {
    /// Classifies the refuted cones of one arm, on any scored port.
    #[must_use]
    pub fn of(arm: &ActiveRecord) -> Self {
        let mut out = Self::default();
        for cone in &arm.refuted_cones {
            let replay = cone.replay;
            match replay.wrongful {
                // Exact law: the passive matches equal the do-ticks.
                Some(true) if replay.passive_matches == replay.do_ticks => out.wrongful_exact += 1,
                Some(true) => out.wrongful_inexact += 1,
                Some(false) => out.correct += 1,
                None => out.unscorable += 1,
            }
        }
        out
    }

    /// Adds `other`.
    pub fn add(&mut self, other: Self) {
        self.wrongful_exact += other.wrongful_exact;
        self.wrongful_inexact += other.wrongful_inexact;
        self.unscorable += other.unscorable;
        self.correct += other.correct;
    }

    /// Wrongful refutations of any law.
    #[must_use]
    pub const fn wrongful(self) -> u64 {
        self.wrongful_exact + self.wrongful_inexact
    }

    /// Whether the seed counts towards the Noisy "undecided" limit.
    #[must_use]
    pub const fn counts_towards_undecided(self) -> bool {
        self.wrongful() + self.unscorable > 0
    }
}

/// A causal witness: one unit in which `I` refuted a law and then held the true mechanism. The
/// seed and cell replay the whole unit; the cones carry the state each law was refuted in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct M6CausalWitness {
    /// Task id.
    pub task: String,
    /// Symbol width $k$.
    pub width_bits: u8,
    /// Regime label.
    pub regime: String,
    /// Master seed.
    pub seed: u64,
    /// The refuted cones of `I`.
    pub refuted_cones: Vec<RefutedCone>,
}

/// Writes the first Clean eligible unit, in record order, whose `I` recovered the true mechanism
/// after a correct refutation.
///
/// # Errors
///
/// Returns a message if no unit qualifies or the file cannot be written.
pub fn export_causal_witness(
    units: &[ActiveSeedRecord],
    path: &Path,
) -> Result<M6CausalWitness, String> {
    let found = units.iter().find(|u| {
        let g = &u.guided;
        u.regime == crate::harness::action_tasks::M6Regime::Clean.label()
            && g.eligible
            && g.record.true_mechanism_recovered
            && g.refuted_cones
                .iter()
                .any(|c| c.replay.wrongful == Some(false))
    });
    let unit = found.ok_or("no Clean unit qualifies as a causal witness")?;
    let witness = M6CausalWitness {
        task: unit.task.clone(),
        width_bits: unit.width_bits,
        regime: unit.regime.clone(),
        seed: unit.seed,
        refuted_cones: unit.guided.refuted_cones.clone(),
    };
    let json = serde_json::to_string_pretty(&witness).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("witness dir: {e}"))?;
    }
    fs::write(path, json).map_err(|e| format!("witness {}: {e}", path.display()))?;
    Ok(witness)
}
