//! Paired families of `verify-m6`: superiority on the `k1`, `k2` families of the power table, with
//! HL bounds at each hypothesis's Holm `alpha`, and the two non-inferiority families.

use std::collections::BTreeMap;

use crate::harness::action_runner::ArmRecord;
use crate::stats::{
    GateRegime, PairedEffectTest, PairedNonInferiorityResult, PairedSuperiorityResult,
    PairedSuperioritySpec, apply_holm_bonferroni_non_inferiority,
    apply_holm_bonferroni_superiority, classify_t_lock_pair, hodges_lehmann_estimate_and_lcb,
};

use super::eval::{M6Cell, M6Dataset};
use super::registry::{ALPHA, CLEAN_NI, NOISY_NI, g64_role, in_main_family};

/// The `P-S(S-A)` twin.
pub(super) const TWIN: &str = "P-S(S-A)";
/// `G6.3a` comparators (71.8).
pub(super) const G63A_COMPARATORS: [&str; 3] = [TWIN, "P-W", "P-S(S-B)"];

/// Regime stratum of a cell.
pub(super) fn stratum(cell: &M6Cell) -> GateRegime {
    if cell.spec.regime == crate::harness::action_tasks::M6Regime::Clean {
        GateRegime::Clean
    } else {
        GateRegime::Noisy
    }
}

/// The passive arm `label` of seed index `at`.
pub(super) fn passive_arm<'a>(cell: &'a M6Cell, at: usize, label: &str) -> Option<&'a ArmRecord> {
    cell.passive[at]
        .passive_arms
        .iter()
        .find(|a| a.arm == label)
}

/// Hypothesis results by id.
pub(super) type Superiority = BTreeMap<String, PairedSuperiorityResult>;

fn spec(id: &str, regime: GateRegime) -> PairedSuperioritySpec {
    PairedSuperioritySpec {
        hypothesis_id: id.to_owned(),
        regime,
        delta_0: 0.0,
        alpha_fwer: ALPHA,
    }
}

/// A hypothesis with the deltas its HL bound is computed from.
type Member = (PairedSuperiorityResult, Vec<f64>);

fn continuous(id: String, regime: GateRegime, deltas: Vec<f64>) -> Member {
    let result = PairedEffectTest::evaluate_continuous(&spec(&id, regime), &deltas);
    (result, deltas)
}

/// Holm step-down per stratum over `members`.
fn holm(members: Vec<Member>) -> Superiority {
    let mut out = Superiority::new();
    for regime in [GateRegime::Clean, GateRegime::Noisy] {
        let family: Vec<&Member> = members.iter().filter(|m| m.0.regime == regime).collect();
        let mut results: Vec<_> = family.iter().map(|m| m.0.clone()).collect();
        apply_holm_bonferroni_superiority(&mut results, ALPHA);
        for (mut r, member) in results.into_iter().zip(family) {
            let (estimate, lcb) = hodges_lehmann_estimate_and_lcb(&member.1, r.alpha_adj);
            (r.hl_estimate, r.hl_lcb) = (estimate, lcb);
            r.passed = r.holm_rejected && lcb > r.delta_0;
            out.insert(r.hypothesis_id.clone(), r);
        }
    }
    out
}

/// `comparator - I` on causal loss over every seed; a missing comparator arm leaves no hypothesis.
pub(super) fn g63a_superiority(cells: &[&M6Cell]) -> Superiority {
    let mut members = Vec::new();
    for cell in cells {
        for comparator in G63A_COMPARATORS {
            let deltas: Option<Vec<f64>> = (0..cell.active.len())
                .map(|at| {
                    let other = passive_arm(cell, at, comparator)?;
                    Some(other.l_eval_causal - cell.active[at].guided.record.l_eval_causal)
                })
                .collect();
            if let Some(deltas) = deltas {
                let id = format!("{} vs {comparator}", cell.label());
                members.push(continuous(id, stratum(cell), deltas));
            }
        }
    }
    holm(members)
}

/// Id of the `ticks_to_refutation` hypothesis of a cell.
pub(super) fn ticks_id(cell: &M6Cell) -> String {
    format!("{} ticks_to_refutation vs I-Rand", cell.label())
}

/// `I` against `I-Rand`: latency (censored at the horizon), causal loss and action ticks. With
/// `drop_early`, the latency test leaves out the seeds where `I-Rand` acted before the twin's lock.
pub(super) fn g63b_superiority(cells: &[&M6Cell], horizon: u64, drop_early: bool) -> Superiority {
    let horizon = horizon as usize;
    let mut members = Vec::new();
    for cell in cells {
        let early = if drop_early {
            cell.summary().rand_early_seeds
        } else {
            Vec::new()
        };
        let units = cell.active.iter().filter(|u| !early.contains(&u.seed));
        let pairs: Vec<(Option<usize>, Option<usize>)> = units
            .map(|u| {
                let ticks = |t: Option<u64>| t.map(|t| t as usize);
                (ticks(u.guided_latency), ticks(u.random_latency))
            })
            .collect();
        let id = ticks_id(cell);
        let result = PairedEffectTest::evaluate_t_lock(&spec(&id, stratum(cell)), &pairs, horizon);
        let deltas = pairs
            .iter()
            .map(|&(i, r)| classify_t_lock_pair(i, r, horizon, 0.0).1)
            .collect();
        members.push((result, deltas));
        let loss = cell
            .active
            .iter()
            .map(|u| u.random.record.l_eval_causal - u.guided.record.l_eval_causal)
            .collect();
        let id = format!("{} L_eval_causal vs I-Rand", cell.label());
        members.push(continuous(id, stratum(cell), loss));
        let saved = cell
            .active
            .iter()
            .map(|u| u.random.interventional_ticks as f64 - u.guided.interventional_ticks as f64)
            .collect();
        let id = format!("{} interventional_ticks vs I-Rand", cell.label());
        members.push(continuous(id, stratum(cell), saved));
    }
    holm(members)
}

/// `I - twin` in passive or causal loss, over every seed.
pub(super) fn twin_diffs(cell: &M6Cell, causal: bool) -> Option<Vec<f64>> {
    let loss = |a: &ArmRecord| {
        if causal {
            a.l_eval_causal
        } else {
            a.l_eval_passive
        }
    };
    (0..cell.active.len())
        .map(|at| {
            let twin = passive_arm(cell, at, TWIN)?;
            Some(loss(&cell.active[at].guided.record) - loss(twin))
        })
        .collect()
}

/// Non-inferiority results by id.
pub(super) type NonInferiority = BTreeMap<String, PairedNonInferiorityResult>;

/// Id of a non-inferiority hypothesis.
pub(super) fn ni_id(cell: &M6Cell, causal: bool) -> String {
    let metric = if causal { "causal" } else { "passive" };
    format!("{} L_eval_{metric} NI vs {TWIN}", cell.label())
}

/// Holm families per stratum over `members = (cell, causal)`.
pub(super) fn non_inferiority(members: &[(&M6Cell, bool)]) -> NonInferiority {
    let mut out = NonInferiority::new();
    for regime in [GateRegime::Clean, GateRegime::Noisy] {
        let (delta, pi) = if regime == GateRegime::Clean {
            CLEAN_NI
        } else {
            NOISY_NI
        };
        let mut results: Vec<PairedNonInferiorityResult> = members
            .iter()
            .filter(|m| stratum(m.0) == regime)
            .filter_map(|&(cell, causal)| {
                let diffs = twin_diffs(cell, causal)?;
                Some(PairedEffectTest::evaluate_non_inferiority(
                    &ni_id(cell, causal),
                    regime,
                    &diffs,
                    delta,
                    pi,
                    ALPHA,
                ))
            })
            .collect();
        apply_holm_bonferroni_non_inferiority(&mut results, ALPHA);
        out.extend(results.into_iter().map(|r| (r.hypothesis_id.clone(), r)));
    }
    out
}

/// `G6.3a` passive family (`C1`, `C2` at `k1`, `k2`) and the `G6.4` family (gated `C3` cells, both
/// metrics).
pub(super) fn ni_families(data: &M6Dataset) -> (NonInferiority, NonInferiority) {
    let main = data.cells.iter().filter(|c| in_main_family(c.spec));
    let passive: Vec<_> = main.filter(|c| c.promotes()).map(|c| (c, false)).collect();
    let gated = data
        .cells
        .iter()
        .filter(|c| g64_role(c.spec) == super::registry::CellRole::Gated);
    let specificity: Vec<_> = gated.flat_map(|c| [(c, false), (c, true)]).collect();
    (non_inferiority(&passive), non_inferiority(&specificity))
}
