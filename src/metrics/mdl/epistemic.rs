use super::*;

/// Execution phase on one tick for epistemic MDL accounting (Charter DR #40).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EpistemicTickPhase {
    /// Supervised wake phase: boundary outputs and comparators score against external ground truth.
    Wake,
    /// Unsupervised sleep/loopback phase: boundary rewards are zero; comparators score internal
    /// agreement against each target port's frozen wake null model.
    Sleep,
}

/// Per-comparator prediction traces used to evaluate [`epistemic_null_calibrated_mdl_delta`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EpistemicComparatorTrace<'a> {
    /// Target boundary output port $p$ supplying the calibrated wake null model $P_{\text{null}}^{(p)}$.
    pub target_port: usize,
    /// Tick index when this comparator became active (`0` if present from tick 0).
    pub registered_at_tick: usize,
    /// Source-channel bitmask of the primary derivation (`sub_node.in(0)`).
    pub primary_channel_mask: u64,
    /// Source-channel bitmask of the alternative derivation (`sub_node.in(1)`).
    pub alt_channel_mask: u64,
    /// Primary derivation outputs (`sub_node.in(0)`) at each tick `0..T`.
    pub primary_predictions: &'a [u64],
    /// Alternative derivation outputs (`sub_node.in(1)`) at each tick `0..T`.
    pub alt_predictions: &'a [u64],
}

/// Source-channel independence weight $\iota(a, b) = \frac{1}{|C_a \cap C_b| + 1}$
/// applied to positive internal agreement in sleep (Charter §1.3 & §3.1.4, DR #40).
#[must_use]
pub fn channel_independence_weight(primary_channel_mask: u64, alt_channel_mask: u64) -> f64 {
    let shared_channels = (primary_channel_mask & alt_channel_mask).count_ones();
    1.0 / (f64::from(shared_channels) + 1.0)
}

fn frozen_sleep_scorer(width: Width, frozen_null: &NullModel) -> PointForecastScorer {
    let mut scorer = PointForecastScorer::new(width, frozen_null.kind());
    *scorer.null_model_mut() = frozen_null.clone();
    scorer
}

/// Scores one Sleep tick using a frozen wake null model without mutating `frozen_null`.
fn score_sleep_step_frozen(
    sleep_scorer: &mut PointForecastScorer,
    width: Width,
    alt_val: u64,
    primary_val: u64,
    iota: f64,
) -> f64 {
    let frozen_null = sleep_scorer.null_model().clone();
    let raw_reward = sleep_scorer.observe(alt_val, primary_val);
    *sleep_scorer.null_model_mut() = frozen_null;
    if width.normalize(alt_val) == width.normalize(primary_val) {
        raw_reward * iota
    } else {
        raw_reward
    }
}

/// Computes epistemic null-calibrated MDL delta $\Delta L_{\text{null}}^{\text{epistemic}}(T)$
/// with default `split_code_tax = true` (Charter §3.4, DR #40).
///
/// With `juvenile_ticks = 0` and `ReserveCap::Uncapped`, $-\Delta L_{\text{null}}^{\text{epistemic}}(T)$
/// equals total live metabolic reserve change $\Delta E(T) = F_{\text{boundary}}(T) + F_{\text{comparators}}(T) - L(C)$
/// across both Wake and Sleep segments. Reduces bit-identically to [`null_calibrated_mdl_delta`]
/// when `comparators` is empty, `num_outputs == 1`, and every tick is [`EpistemicTickPhase::Wake`].
#[expect(
    clippy::too_many_arguments,
    reason = "Matches epistemic MDL specification inputs directly"
)]
pub fn epistemic_null_calibrated_mdl_delta(
    circuit: &Circuit,
    palette_bits: f64,
    extra_palette_entries: usize,
    port_facts: &[&[u64]],
    port_predictions: &[&[u64]],
    phases: &[EpistemicTickPhase],
    comparators: &[EpistemicComparatorTrace<'_>],
    null_model_kind: NullModelKind,
) -> Result<f64, NullCalibratedMdlError> {
    epistemic_null_calibrated_mdl_delta_with_tax(
        circuit,
        palette_bits,
        extra_palette_entries,
        port_facts,
        port_predictions,
        phases,
        comparators,
        null_model_kind,
        true,
    )
}

/// Variant of [`epistemic_null_calibrated_mdl_delta`] with configurable `split_code_tax`.
#[expect(
    clippy::too_many_arguments,
    reason = "Explicit specification of trace inputs preserves exact bit equivalence with null_calibrated_mdl_delta"
)]
pub fn epistemic_null_calibrated_mdl_delta_with_tax(
    circuit: &Circuit,
    palette_bits: f64,
    extra_palette_entries: usize,
    port_facts: &[&[u64]],
    port_predictions: &[&[u64]],
    phases: &[EpistemicTickPhase],
    comparators: &[EpistemicComparatorTrace<'_>],
    null_model_kind: NullModelKind,
    split_code_tax: bool,
) -> Result<f64, NullCalibratedMdlError> {
    let num_outputs = usize::from(circuit.num_outputs());
    if port_facts.len() != num_outputs {
        return Err(NullCalibratedMdlError::PortCountMismatch {
            expected: num_outputs,
            actual: port_facts.len(),
        });
    }
    if port_predictions.len() != num_outputs {
        return Err(NullCalibratedMdlError::PortCountMismatch {
            expected: num_outputs,
            actual: port_predictions.len(),
        });
    }

    let total_ticks = phases.len();
    for (facts, predictions) in port_facts.iter().zip(port_predictions) {
        if facts.len() != predictions.len() {
            return Err(NullCalibratedMdlError::LengthMismatch {
                facts: facts.len(),
                predictions: predictions.len(),
            });
        }
        if facts.len() != total_ticks {
            return Err(NullCalibratedMdlError::PhaseLengthMismatch {
                phases: total_ticks,
                ticks: facts.len(),
            });
        }
    }
    for (idx, comp) in comparators.iter().enumerate() {
        if comp.target_port >= num_outputs {
            return Err(NullCalibratedMdlError::ComparatorTargetOutOfRange {
                target_port: comp.target_port,
                num_outputs,
            });
        }
        if comp.primary_predictions.len() != total_ticks {
            return Err(NullCalibratedMdlError::ComparatorTraceLengthMismatch {
                comparator: idx,
                expected: total_ticks,
                actual: comp.primary_predictions.len(),
            });
        }
        if comp.alt_predictions.len() != total_ticks {
            return Err(NullCalibratedMdlError::ComparatorTraceLengthMismatch {
                comparator: idx,
                expected: total_ticks,
                actual: comp.alt_predictions.len(),
            });
        }
    }

    let port_widths = circuit.output_widths();
    let mut port_scorers: Vec<PointForecastScorer> = port_widths
        .iter()
        .map(|&w| PointForecastScorer::new(w, null_model_kind))
        .collect();
    let mut comp_wake_scorers: Vec<Option<PointForecastScorer>> = vec![None; comparators.len()];
    let mut comp_sleep_scorers: Vec<Option<PointForecastScorer>> = vec![None; comparators.len()];

    let mut net_reward = 0.0;
    let mut prev_phase: Option<EpistemicTickPhase> = None;

    for (tick, &phase) in phases.iter().enumerate() {
        let entering_sleep =
            phase == EpistemicTickPhase::Sleep && prev_phase != Some(EpistemicTickPhase::Sleep);
        let entering_wake =
            phase == EpistemicTickPhase::Wake && prev_phase == Some(EpistemicTickPhase::Sleep);

        if entering_wake {
            comp_sleep_scorers.fill(None);
        }
        if entering_sleep {
            for ((comp, wake_slot), sleep_slot) in comparators
                .iter()
                .zip(comp_wake_scorers.iter())
                .zip(comp_sleep_scorers.iter_mut())
            {
                if wake_slot.is_some() {
                    let frozen_null = port_scorers[comp.target_port].null_model();
                    *sleep_slot = Some(frozen_sleep_scorer(frozen_null.width(), frozen_null));
                }
            }
        }

        for ((comp, wake_slot), sleep_slot) in comparators
            .iter()
            .zip(comp_wake_scorers.iter_mut())
            .zip(comp_sleep_scorers.iter_mut())
        {
            if comp.registered_at_tick == tick && wake_slot.is_none() {
                let frozen_null = port_scorers[comp.target_port].null_model();
                *wake_slot = Some(frozen_sleep_scorer(frozen_null.width(), frozen_null));
                if phase == EpistemicTickPhase::Sleep {
                    *sleep_slot = Some(frozen_sleep_scorer(frozen_null.width(), frozen_null));
                }
            }
        }

        match phase {
            EpistemicTickPhase::Wake => {
                let mut tick_reward = 0.0;
                for (port, scorer) in port_scorers.iter_mut().enumerate() {
                    tick_reward +=
                        scorer.observe(port_predictions[port][tick], port_facts[port][tick]);
                }
                for (comp, wake_slot) in comparators.iter().zip(comp_wake_scorers.iter_mut()) {
                    if let Some(scorer) = wake_slot.as_mut() {
                        tick_reward += scorer.observe(
                            comp.alt_predictions[tick],
                            port_facts[comp.target_port][tick],
                        );
                    }
                }
                net_reward += tick_reward;
            }
            EpistemicTickPhase::Sleep => {
                let mut tick_reward = 0.0;
                for (comp, sleep_slot) in comparators.iter().zip(comp_sleep_scorers.iter_mut()) {
                    if let Some(sleep_scorer) = sleep_slot.as_mut() {
                        let iota = channel_independence_weight(
                            comp.primary_channel_mask,
                            comp.alt_channel_mask,
                        );
                        let port_w = sleep_scorer.width();
                        tick_reward += score_sleep_step_frozen(
                            sleep_scorer,
                            port_w,
                            comp.alt_predictions[tick],
                            comp.primary_predictions[tick],
                            iota,
                        );
                    }
                }
                net_reward += tick_reward;
            }
        }

        prev_phase = Some(phase);
    }

    Ok(
        palette_bits + circuit_code_bits_with_tax(circuit, extra_palette_entries, split_code_tax)
            - net_reward,
    )
}
