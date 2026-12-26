use super::*;
use crate::structural::sleep::verify_epistemic_mdl_conservation;

/// Complete specification of one runnable `T4` source or target sub-task.
#[derive(Clone, Debug, PartialEq)]
pub struct T4SubTaskSpec {
    /// Unique sub-task identifier (`T4:<FAMILY>:<ROLE>:k<1|2>:<clean|noisy>`).
    pub id: String,
    /// Canonical hoisting identifier for identical source curricula across tasks.
    pub source_id: String,
    /// Uniform symbol bit-width ($k \in \{1, 2\}$).
    pub width: Width,
    /// Wire-delay mode (`Combinational`).
    pub wire_delay: WireDelayMode,
    /// Noise stratum (`Clean` or `Noisy`).
    pub regime: T4Regime,
    /// Substitution noise rate (`0.0` or `0.05`).
    pub epsilon: f64,
    /// Underlying deterministic generator specification.
    pub generator: T4GeneratorSpec,
    /// Declared noise model.
    pub noise: NoiseModel,
    /// Target output port(s) evaluated for task lock and accuracy.
    pub target_ports: Vec<u16>,
    /// Episode horizon $T_{\text{total}}$.
    pub horizon: u64,
}

impl T4SubTaskSpec {
    /// Derives primitive driver channels for each declared target output port.
    ///
    /// # Errors
    ///
    /// Returns an error when the registered generator topology does not declare
    /// the requested target ports.
    pub fn target_port_driver_dependencies(&self) -> Result<Vec<T4PortDriverDependency>, String> {
        self.generator
            .target_port_driver_dependencies(&self.target_ports)
    }

    /// Returns the sorted union of primitive drivers feeding any declared target port.
    ///
    /// # Errors
    ///
    /// Returns an error when target-port dependency derivation is invalid.
    pub fn target_driver_dependency_union(&self) -> Result<Vec<u16>, String> {
        Ok(self
            .target_port_driver_dependencies()?
            .into_iter()
            .flat_map(|dependency| dependency.driver_channels)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect())
    }

    /// Canonical identity of the effective observation-noise configuration.
    #[must_use]
    pub fn noise_identity(&self) -> NoiseModelIdentity {
        let channels = self
            .build_clean_generator()
            .expect("registered T4 sub-task generator must be valid")
            .channels();
        self.noise
            .identity(channels)
            .expect("registered T4 sub-task noise must be valid")
    }

    /// Builds the clean [`T4EnvGenerator`].
    ///
    /// # Errors
    ///
    /// Returns [`GeneratorError`] if the generator spec is invalid for `self.width`.
    pub fn build_clean_generator(&self) -> Result<T4EnvGenerator, GeneratorError> {
        self.generator.build(self.width)
    }

    /// Exports the clean underlying [`FiniteStateSpec`] for exact $\varepsilon$-machine & oracle checks.
    ///
    /// # Errors
    ///
    /// Returns [`SpecExportError`] if state space exceeds `DEFAULT_MAX_EXPORT_STATES`.
    pub fn to_clean_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        self.build_clean_generator()
            .expect("registered T4 sub-task generator must be valid")
            .to_finite_state_spec()
    }

    /// Builds a [`NoisyEnvironment`] combining the clean generator, declared `self.noise`, and `seed`.
    ///
    /// # Errors
    ///
    /// Returns [`NoiseError`] if `self.noise` is invalid for the channel count.
    pub fn build_environment(
        &self,
        seed: SeedBank,
    ) -> Result<NoisyEnvironment<T4EnvGenerator>, NoiseError> {
        let generator = self
            .build_clean_generator()
            .expect("registered T4 sub-task generator must be valid");
        NoisyEnvironment::new(generator, self.noise.clone(), seed)
    }

    /// Constructs the clean [`PortLanguageOracle`] for this sub-task.
    ///
    /// # Errors
    ///
    /// Returns [`SpecExportError`] if the underlying clean spec cannot be exported.
    pub fn make_oracle(&self) -> Result<PortLanguageOracle, SpecExportError> {
        let spec = self.to_clean_finite_state_spec()?;
        Ok(PortLanguageOracle::from_clean_spec(&spec))
    }
}

/// Complete paired transfer task specification for one `(T4Family, k, regime)` cell.
#[derive(Clone, Debug, PartialEq)]
pub struct T4TaskPairSpec {
    /// Stable task identifier (`T4:<FAMILY>:k<1|2>:<clean|noisy>`).
    pub id: String,
    /// `T4` family.
    pub family: T4Family,
    /// Uniform bit-width ($k \in \{1, 2\}$).
    pub width: Width,
    /// Noise stratum.
    pub regime: T4Regime,
    /// Primary source task (or Source A for `T4_Level2Composite`).
    pub source_a: T4SubTaskSpec,
    /// Disjoint second source task (`Some` iff `T4Family::Level2Composite`).
    pub source_b: Option<T4SubTaskSpec>,
    /// Unseen target task.
    pub target: T4SubTaskSpec,
}

fn stationary_noise(regime: T4Regime, num_channels: u16) -> (f64, NoiseModel) {
    match regime {
        T4Regime::Clean => (0.0, NoiseModel::None),
        T4Regime::Noisy => (
            DEFAULT_T4_NOISE_EPSILON,
            NoiseModel::IndependentSubstitution {
                epsilon: DEFAULT_T4_NOISE_EPSILON,
                channels: (0..num_channels).collect(),
            },
        ),
    }
}

fn make_subtask(
    id: String,
    source_id: &str,
    width: Width,
    regime: T4Regime,
    generator: T4GeneratorSpec,
    target_ports: Vec<u16>,
    horizon: u64,
) -> T4SubTaskSpec {
    let channels = generator
        .build(width)
        .expect("registered T4 generator must validate")
        .channels();
    let (epsilon, noise) = stationary_noise(regime, channels);
    T4SubTaskSpec {
        id,
        source_id: source_id.to_owned(),
        width,
        wire_delay: WireDelayMode::Combinational,
        regime,
        epsilon,
        generator,
        noise,
        target_ports,
        horizon,
    }
}

fn lfsr_deg5_4tap() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 1, 1, 1],
        init: vec![1, 0, 1, 1, 0],
    }
}

fn lfsr_deg5_other() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 1, 0, 1],
        init: vec![1, 1, 0, 0, 1],
    }
}

fn lfsr_deg7() -> LfsrStage {
    LfsrStage {
        taps: vec![1, 0, 0, 0, 0, 0, 1],
        init: vec![1, 0, 1, 1, 0, 1, 0],
    }
}

fn lfsr_deg7_b() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 1, 0, 0, 0, 1],
        init: vec![0, 1, 1, 0, 1, 1, 0],
    }
}

fn lfsr_deg7_c() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 1, 1, 0, 0, 1],
        init: vec![1, 2, 0, 3, 1, 0, 3],
    }
}

fn lfsr_deg7_d() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 1, 1, 1, 0, 1],
        init: vec![3, 1, 2, 0, 2, 1, 3],
    }
}

fn lfsr_deg7_e() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 0, 1, 0, 0, 1],
        init: vec![1, 2, 1, 0, 3, 1, 2],
    }
}

fn lfsr_deg7_f() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 0, 0, 0, 0, 1, 1],
        init: vec![2, 1, 3, 1, 2, 0, 1],
    }
}

fn lfsr_deg7_h() -> LfsrStage {
    LfsrStage {
        taps: vec![0, 1, 0, 0, 1, 1, 1],
        init: vec![1, 3, 2, 0, 1, 2, 3],
    }
}

fn lfsr_cfg(stage: LfsrStage) -> GeneratorConfig {
    GeneratorConfig::T3c_Lfsr {
        taps: stage.taps,
        init: stage.init,
    }
}

/// Builds the disjoint `rhythm_kernel` source sub-task (used by `T4_RhythmRecombination` and `Level2Composite` `Arm B`).
#[must_use]
pub fn rhythm_kernel_source_subtask(width: Width, regime: T4Regime) -> T4SubTaskSpec {
    let k = width.bits();
    let r_tag = regime.as_str();
    let rhythm_tap_b = if k == 1 { 3 } else { 2 };
    let rhythm_src_gen = T4GeneratorSpec::MultiComposedTarget {
        instances: vec![
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(lfsr_deg7()),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum {
                    tap_a: 1,
                    tap_b: rhythm_tap_b,
                },
            },
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(if k == 1 {
                    lfsr_deg7_c()
                } else {
                    lfsr_deg5_4tap()
                }),
                driver_1: None,
                combiner: T4TargetCombiner::TapSum {
                    tap_a: 1,
                    tap_b: rhythm_tap_b,
                },
            },
        ],
    };
    make_subtask(
        format!("T4:RhythmRecombination:source:k{k}:{r_tag}"),
        "rhythm_kernel",
        width,
        regime,
        rhythm_src_gen,
        vec![2, 3],
        DEFAULT_T4_HORIZON,
    )
}

/// Builds the disjoint `modular_eqz_delay` source sub-task (used as `Arm B` control for `Level2Composite`).
#[must_use]
pub fn modular_eqz_delay_source_subtask(width: Width, regime: T4Regime) -> T4SubTaskSpec {
    let k = width.bits();
    let r_tag = regime.as_str();
    let mod_eqz_delay_src_gen = T4GeneratorSpec::MultiComposedTarget {
        instances: vec![
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(lfsr_deg7_h()),
                driver_1: None,
                combiner: T4TargetCombiner::AddEqz { lag_a: 1, lag_b: 4 },
            },
            ComposedInstanceSpec {
                driver_0: lfsr_cfg(lfsr_deg7_f()),
                driver_1: None,
                combiner: T4TargetCombiner::AddEqz { lag_a: 1, lag_b: 4 },
            },
        ],
    };
    make_subtask(
        format!("T4:ModularEqzDelay:source:k{k}:{r_tag}"),
        "modular_eqz_delay",
        width,
        regime,
        mod_eqz_delay_src_gen,
        vec![2, 3],
        DEFAULT_T4_HORIZON,
    )
}

/// Returns the complete Milestone M4c `T4` task registry (`5` families × `2` widths × `2` regimes = `20` tasks).
#[must_use]
pub fn t4_task_registry() -> Vec<T4TaskPairSpec> {
    let mut out = Vec::with_capacity(20);
    let widths = [Width::BITS_1, Width::BITS_2];
    let regimes = [T4Regime::Clean, T4Regime::Noisy];

    for width in widths {
        let k = width.bits();

        // SharedTapLfsr: 2 grounded channels computing x(t-2) + x(t-4) via disjoint
        // LFSR drivers -> 3-tap cross-channel target with deg-7 + deg-5 drivers.
        let lfsr_src_gen = T4GeneratorSpec::MultiComposedTarget {
            instances: vec![
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(if k == 1 { lfsr_deg7_b() } else { lfsr_deg7_c() }),
                    driver_1: None,
                    combiner: T4TargetCombiner::TapSum { tap_a: 2, tap_b: 4 },
                },
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(if k == 1 { lfsr_deg7_e() } else { lfsr_deg7_d() }),
                    driver_1: None,
                    combiner: T4TargetCombiner::TapSum { tap_a: 2, tap_b: 4 },
                },
            ],
        };
        let lfsr_src_ports = vec![2, 3];

        // SpatialCA: 6-channel disjoint-driver deg-7 LFSR boundary kernel (ch0,ch1->ch4; ch2,ch3->ch5)
        // computing nonlinear `d0(t-2) * Eqz(d1(t-3))` with zero shared Split between instances
        // -> shifted outer-neighbour target adding `d0(t-5)`.
        let ca_src_gen = T4GeneratorSpec::MultiComposedTarget {
            instances: vec![
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(lfsr_deg7_e()),
                    driver_1: Some(lfsr_cfg(lfsr_deg7_f())),
                    combiner: T4TargetCombiner::CaMulEqz { lag_a: 2, lag_b: 3 },
                },
                ComposedInstanceSpec {
                    driver_0: lfsr_cfg(lfsr_deg7_b()),
                    driver_1: Some(lfsr_cfg(lfsr_deg7_d())),
                    combiner: T4TargetCombiner::CaMulEqz { lag_a: 2, lag_b: 3 },
                },
            ],
        };
        let ca_src_ports = vec![4, 5];

        for regime in regimes {
            let r_tag = regime.as_str();

            // 1. T4_RhythmRecombination
            let rhythm_tap_b = if k == 1 { 3 } else { 2 };
            let src_rhythm = rhythm_kernel_source_subtask(width, regime);
            let tgt_rhythm = make_subtask(
                format!("T4:RhythmRecombination:target:k{k}:{r_tag}"),
                "rhythm_kernel",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(lfsr_deg7()),
                    driver_1: lfsr_cfg(lfsr_deg5_other()),
                    combiner: T4TargetCombiner::TwoStageDelayedRhythm {
                        tap_a: 1,
                        tap_b: rhythm_tap_b,
                        ch1_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:RhythmRecombination:k{k}:{r_tag}"),
                family: T4Family::RhythmRecombination,
                width,
                regime,
                source_a: src_rhythm,
                source_b: None,
                target: tgt_rhythm,
            });

            // 2. T4_SharedTapLfsr
            let src_lfsr = make_subtask(
                format!("T4:SharedTapLfsr:source:k{k}:{r_tag}"),
                "shared_tap_lfsr",
                width,
                regime,
                lfsr_src_gen.clone(),
                lfsr_src_ports.clone(),
                DEFAULT_T4_HORIZON,
            );
            let tgt_lfsr = make_subtask(
                format!("T4:SharedTapLfsr:target:k{k}:{r_tag}"),
                "shared_tap_lfsr",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(lfsr_deg7()),
                    driver_1: lfsr_cfg(lfsr_deg5_other()),
                    combiner: T4TargetCombiner::SharedTapPlusChannel {
                        tap_a: 2,
                        tap_b: 4,
                        ch1_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:SharedTapLfsr:k{k}:{r_tag}"),
                family: T4Family::SharedTapLfsr,
                width,
                regime,
                source_a: src_lfsr.clone(),
                source_b: None,
                target: tgt_lfsr,
            });

            // 3. T4_SpatialCA
            let src_ca = make_subtask(
                format!("T4:SpatialCA:source:k{k}:{r_tag}"),
                "spatial_ca_kernel",
                width,
                regime,
                ca_src_gen.clone(),
                ca_src_ports.clone(),
                DEFAULT_T4_HORIZON,
            );
            let tgt_ca = make_subtask(
                format!("T4:SpatialCA:target:k{k}:{r_tag}"),
                "spatial_ca_kernel",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: lfsr_cfg(lfsr_deg7()),
                    driver_1: lfsr_cfg(lfsr_deg5_other()),
                    combiner: T4TargetCombiner::CaMulEqzOuter {
                        lag_a: 2,
                        lag_b: 3,
                        outer_lag: 5,
                    },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:SpatialCA:k{k}:{r_tag}"),
                family: T4Family::SpatialCa,
                width,
                regime,
                source_a: src_ca.clone(),
                source_b: None,
                target: tgt_ca,
            });

            // 4. T4_Level2Composite (disjoint Source A = spatial_ca_kernel, Source B = shared_tap_lfsr)
            // 6 channels: 3 distinct primitive deg-7 drivers (ch0..2) -> 3 grounded composite ports (ch3, ch4, ch5).
            let tgt_l2 = make_subtask(
                format!("T4:Level2Composite:target:k{k}:{r_tag}"),
                "level2_composite",
                width,
                regime,
                T4GeneratorSpec::SharedRingComposedTarget {
                    drivers: vec![
                        lfsr_cfg(lfsr_deg7()),
                        lfsr_cfg(lfsr_deg7_b()),
                        lfsr_cfg(lfsr_deg7_e()),
                    ],
                    combiner: T4TargetCombiner::Level2SeqCaTapSum,
                },
                vec![3, 4, 5],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:Level2Composite:k{k}:{r_tag}"),
                family: T4Family::Level2Composite,
                width,
                regime,
                source_a: src_ca.clone(),
                source_b: Some(src_lfsr.clone()),
                target: tgt_l2,
            });

            // 5. T4_UnrelatedControl (disjoint spatial CA source -> solvable coprime PeriodicMotif DelayedSumPair)
            let (unrel_d0, unrel_d1) = if k == 1 {
                (
                    vec![1, 0, 1, 1, 0, 0, 1, 0, 1, 0, 0],
                    vec![0, 1, 0, 1, 1, 0, 0, 1, 0, 1, 0, 1, 0],
                )
            } else {
                (
                    vec![1, 2, 0, 3, 1, 0, 2, 3, 0, 1, 2],
                    vec![0, 1, 2, 0, 3, 1, 2, 0, 3, 2, 1, 0, 3],
                )
            };
            let tgt_unrelated = make_subtask(
                format!("T4:UnrelatedControl:target:k{k}:{r_tag}"),
                "spatial_ca_kernel",
                width,
                regime,
                T4GeneratorSpec::ComposedTarget {
                    driver_0: GeneratorConfig::T1_PeriodicMotif { motif: unrel_d0 },
                    driver_1: GeneratorConfig::T1_PeriodicMotif { motif: unrel_d1 },
                    combiner: T4TargetCombiner::DelayedSumPair { lag_0: 2, lag_1: 3 },
                },
                vec![2],
                DEFAULT_T4_HORIZON,
            );
            out.push(T4TaskPairSpec {
                id: format!("T4:UnrelatedControl:k{k}:{r_tag}"),
                family: T4Family::UnrelatedControl,
                width,
                regime,
                source_a: src_ca,
                source_b: None,
                target: tgt_unrelated,
            });
        }
    }

    out
}

/// Observations from a source learner, not independent samples for each target arm.
///
/// An evaluation is an attempt at the segment-level promotion procedure; it can reject
/// before any candidate exists. `promotion_candidates_checked` counts only proposals
/// reaching candidate gates. Existing rejection counters mix segment and candidate
/// decisions and may record several rejections in one evaluation; they are not a
/// partition of evaluations. Gate-passing evaluations are not necessarily commits.
/// The legacy gate-1 counter includes observed disagreements, exposed separately.
/// The legacy gate-3 nonpositive counter includes MDL encoding errors, also exposed
/// separately, as are non-finite savings. Candidate gate-1 condition counts can
/// overlap. Proof-unknown is a subset of proof rejections. Explorer budget flags
/// describe the latest pass rather than a cumulative count.
///
/// Net gain sums the four-term savings of committed archives only. `None` means the
/// sum was non-finite, not zero; an empty set of commits has an exact gain of zero.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourcePromotionTelemetry {
    pub consolidation: ConsolidationTelemetry,
    pub committed_net_mdl_gain_bits: Option<f64>,
}

impl SourcePromotionTelemetry {
    pub(crate) fn from_observations(
        consolidation: &ConsolidationTelemetry,
        archives: &[crate::structural::PromotionArchive],
    ) -> Self {
        let committed_net_mdl_gain_bits = archives.iter().try_fold(0.0, |sum, archive| {
            let gain = archive.gate3_mdl_ledger.savings_b_bits;
            let next = sum + gain;
            (gain.is_finite() && next.is_finite()).then_some(next)
        });
        Self {
            consolidation: consolidation.clone(),
            committed_net_mdl_gain_bits,
        }
    }
}

/// Result of running spontaneous Level-1 source consolidation (`wake + S-A sleep + M4b`) under `Option 1` metering.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T4SourceCensusOutcome {
    pub source_id: String,
    pub task_id: String,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub seed: u64,
    /// `None` identifies historical records that did not emit the source noise identity.
    #[serde(default)]
    pub noise_identity: Option<NoiseModelIdentity>,
    /// `None` only for older records that did not capture source promotion telemetry.
    pub source_promotion: Option<SourcePromotionTelemetry>,
    pub promotions_committed: u64,
    pub archive_arities: Vec<(u16, u16)>,
    pub consolidation_budget_exhausted: u64,
    pub consolidation_node_evals: u64,
    pub wake_total_node_evals: u64,
    pub raw_total_node_evals: u64,
    pub sleep_segments_executed: u64,
    pub cliff: CliffCountersSummary,
    pub juvenile_ticks_configured: u32,
    pub w_diag_configured: usize,
    #[serde(default)]
    pub cones_rejected_markov_blanket: u64,
    #[serde(default)]
    pub certificate_failures: u64,
    #[serde(default)]
    pub palette_entries_count: usize,
    /// `|dE + dL_null|` of the source episode in bits per symbol, audited from the first sleep
    /// onset on. `None` fails `G4C.1` and `G5.1`.
    #[serde(default)]
    pub conservation_err: Option<f64>,
}

/// Result of running `Arm A` (scratch Level-0) on a `T4` target task.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T4ArmACensusOutcome {
    pub task_id: String,
    pub width_bits: u8,
    pub regime: T4Regime,
    pub seed: u64,
    pub horizon: u64,
    pub t_lock_a: Option<u64>,
    pub locked_at_end: bool,
    pub sprout_events_total: u64,
    pub raw_total_node_evals: u64,
    pub cliff: CliffCountersSummary,
    pub juvenile_ticks_configured: u32,
    pub w_diag_configured: usize,
}

struct SourceOnsetFork {
    learner: ArkheLearner,
    env: NoisyEnvironment<T4EnvGenerator>,
    skipped_before: u64,
    elapsed_at_onset: u64,
}

fn run_wake_baseline_for_source(
    sub: &T4SubTaskSpec,
    seed: u64,
    w_wake: u64,
    w_sleep: u64,
) -> (u64, Option<SourceOnsetFork>) {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::None,
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let mut env = sub
        .build_environment(SeedBank::new(seed))
        .expect("valid T4 source env");
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_config(
        sub.width,
        channels,
        sub.wire_delay,
        econ_cfg,
        growth_cfg,
        SeedBank::new(seed),
    )
    .expect("valid learner init");

    let mut budget = crate::harness::study::m4c_unbounded_tick_budget();
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut wake_in_seg = 0u64;
    let mut skipped_before = 0u64;
    let mut onset_fork = None;

    while learner.compute_ledger().total_substrate_ticks() < sub.horizon {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);
        wake_in_seg += 1;

        let elapsed = learner.compute_ledger().total_substrate_ticks();
        if sub.horizon.saturating_sub(elapsed) == 0 {
            break;
        }
        if wake_in_seg >= w_wake {
            wake_in_seg = 0;
            let scoreable = learner
                .has_eligible_consolidation_trigger_for_schedule(SleepSchedule::ConsistencyOnly);
            if scoreable && onset_fork.is_none() && w_sleep > 0 {
                onset_fork = Some(SourceOnsetFork {
                    learner: learner.clone(),
                    env: env.clone(),
                    skipped_before,
                    elapsed_at_onset: elapsed,
                });
            } else if onset_fork.is_none() {
                skipped_before += 1;
            }
        }
    }

    (learner.raw_total_node_evals(), onset_fork)
}

/// Runs wake + `S-A` sleep + M4c `DR #60` source consolidation on a `T4` source sub-task (`1:1` raw metering).
#[must_use]
pub fn run_t4_source_consolidation(sub: &T4SubTaskSpec, seed: u64) -> T4SourceCensusOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        palette_transfer_enabled: true,
        ..GrowthConfig::default()
    };
    let (w_wake, w_sleep) = derived_wake_sleep_windows(&econ_cfg, &growth_cfg);
    let (wake_total_node_evals, onset_fork) =
        run_wake_baseline_for_source(sub, seed, w_wake, w_sleep);

    let mut env = sub
        .build_environment(SeedBank::new(seed))
        .expect("valid T4 source env");
    let channels = env.generator().channels();

    let mut learner = if let Some(fork) = onset_fork {
        let mut l = fork.learner;
        env = fork.env;
        let skipped_before = fork.skipped_before;
        let elapsed_at_onset = fork.elapsed_at_onset;
        l.enable_epistemic_audit();
        l.set_sleep_schedule_for_fork(SleepSchedule::ConsistencyOnly);
        l.enable_consolidation_for_fork(ExplorerConfig {
            palette_transfer_enabled: true,
            ..ExplorerConfig::default()
        });
        for _ in 0..skipped_before {
            l.record_skipped_sleep_segment();
        }

        let mut budget = crate::harness::study::m4c_unbounded_tick_budget();
        let mut clean = vec![0u64; usize::from(channels)];
        let mut obs = vec![0u64; usize::from(channels)];

        let rem_at_onset = sub.horizon.saturating_sub(elapsed_at_onset);
        if rem_at_onset > 0 {
            let _ = l.run_sleep_segment(w_sleep.min(rem_at_onset));
        }

        let mut wake_in_seg = 0u64;
        while l.compute_ledger().total_substrate_ticks() < sub.horizon {
            let _ = l.predict(&mut budget);
            env.step_frame(&mut clean, &mut obs);
            let _ = l.observe(&obs, &mut budget);
            wake_in_seg += 1;

            let elapsed = l.compute_ledger().total_substrate_ticks();
            let rem = sub.horizon.saturating_sub(elapsed);
            if rem == 0 {
                break;
            }
            if wake_in_seg >= w_wake {
                wake_in_seg = 0;
                if l.has_eligible_consolidation_trigger_for_sleep() {
                    let _ = l.run_sleep_segment(w_sleep.min(rem));
                } else {
                    l.record_skipped_sleep_segment();
                }
            }
        }
        l
    } else {
        // Zero sleep onsets occurred; wake-only run matches Arm C identically.
        let mut l = ArkheLearner::new_with_config(
            sub.width,
            channels,
            sub.wire_delay,
            econ_cfg,
            GrowthConfig {
                sleep_schedule: SleepSchedule::None,
                ..growth_cfg
            },
            SeedBank::new(seed),
        )
        .expect("valid learner init");
        l.enable_epistemic_audit();
        let mut budget = crate::harness::study::m4c_unbounded_tick_budget();
        let mut clean = vec![0u64; usize::from(channels)];
        let mut obs = vec![0u64; usize::from(channels)];
        while l.compute_ledger().total_substrate_ticks() < sub.horizon {
            let _ = l.predict(&mut budget);
            env.step_frame(&mut clean, &mut obs);
            let _ = l.observe(&obs, &mut budget);
        }
        l
    };

    let conservation_err = Some(take_source_conservation_err(&mut learner));
    let consol: &ConsolidationTelemetry = learner.consolidation_telemetry();
    let sleep_tel = learner.sleep_telemetry();
    let archive_arities = learner
        .promotion_archives()
        .iter()
        .map(|a| (a.macro_def.input_arity, a.macro_def.output_arity))
        .collect();
    let mut certificate_failures = 0u64;
    for arch in learner.promotion_archives() {
        for cert in &arch.certificates {
            let (outcome, _, _, _) = check_equivalence_certificate(cert, ProofBudget::default());
            if !outcome.is_proven() {
                certificate_failures += 1;
            }
        }
    }
    if !learner.editable().axiom_library().is_empty()
        && verify_axiom_library(learner.editable().axiom_library(), ProofBudget::default()).is_err()
    {
        certificate_failures += 1;
    }

    T4SourceCensusOutcome {
        source_id: sub.source_id.clone(),
        task_id: sub.id.clone(),
        width_bits: sub.width.bits(),
        regime: sub.regime,
        seed,
        noise_identity: Some(sub.noise_identity()),
        source_promotion: Some(SourcePromotionTelemetry::from_observations(
            consol,
            learner.promotion_archives(),
        )),
        promotions_committed: consol.promotions_committed,
        archive_arities,
        consolidation_budget_exhausted: consol.consolidation_budget_exhausted,
        consolidation_node_evals: consol.consolidation_node_evals,
        wake_total_node_evals,
        raw_total_node_evals: learner.raw_total_node_evals(),
        sleep_segments_executed: sleep_tel.sleep_segments_executed,
        cliff: CliffCountersSummary::from(&learner.telemetry()),
        juvenile_ticks_configured: econ_cfg.juvenile_ticks,
        w_diag_configured: growth_cfg.diagnostic_window,
        cones_rejected_markov_blanket: consol.cones_rejected_markov_blanket,
        certificate_failures,
        palette_entries_count: learner.editable().axiom_library().len(),
        conservation_err,
    }
}

/// Runs `Arm A` (scratch Level-0, `SleepSchedule::None`) on a `T4` target sub-task and tracks `t_lock_A`.
#[must_use]
pub fn run_t4_target_arm_a(
    sub: &T4SubTaskSpec,
    spec: &FiniteStateSpec,
    oracle: &PortLanguageOracle,
    seed: u64,
) -> T4ArmACensusOutcome {
    let econ_cfg = EconomyConfig::default();
    let growth_cfg = GrowthConfig {
        sleep_schedule: SleepSchedule::None,
        ..GrowthConfig::default()
    };
    let mut env = sub
        .build_environment(SeedBank::new(seed))
        .expect("valid T4 target env");
    let channels = env.generator().channels();
    let mut learner = ArkheLearner::new_with_config(
        sub.width,
        channels,
        sub.wire_delay,
        econ_cfg,
        growth_cfg,
        SeedBank::new(seed),
    )
    .expect("valid learner init");

    let mut budget = crate::harness::study::m4c_unbounded_tick_budget();
    let mut clean = vec![0u64; usize::from(channels)];
    let mut obs = vec![0u64; usize::from(channels)];
    let mut last_epoch = learner.editable().structure_epoch();
    let mut t_lock_a: Option<u64> = None;

    while learner.compute_ledger().total_substrate_ticks() < sub.horizon {
        let _ = learner.predict(&mut budget);
        env.step_frame(&mut clean, &mut obs);
        let _ = learner.observe(&obs, &mut budget);

        let cur_epoch = learner.editable().structure_epoch();
        if cur_epoch != last_epoch {
            last_epoch = cur_epoch;
            let labels = label_learner_oracle(&learner, spec, oracle);
            let all_locked = sub.target_ports.iter().all(|&p| {
                labels
                    .oracle_correct_ports
                    .get(usize::from(p))
                    .copied()
                    .unwrap_or(false)
            });
            if all_locked {
                if t_lock_a.is_none() {
                    t_lock_a = Some(learner.compute_ledger().total_substrate_ticks());
                }
            } else {
                t_lock_a = None;
            }
        }
    }

    let final_labels = label_learner_oracle(&learner, spec, oracle);
    let locked_at_end = sub.target_ports.iter().all(|&p| {
        final_labels
            .oracle_correct_ports
            .get(usize::from(p))
            .copied()
            .unwrap_or(false)
    });
    if !locked_at_end {
        t_lock_a = None;
    } else if t_lock_a.is_none() {
        t_lock_a = Some(learner.compute_ledger().total_substrate_ticks());
    }

    let sprout_events_total: u64 = learner
        .port_states()
        .iter()
        .map(|p| p.port_sprout_events)
        .sum();

    T4ArmACensusOutcome {
        task_id: sub.id.clone(),
        width_bits: sub.width.bits(),
        regime: sub.regime,
        seed,
        horizon: sub.horizon,
        t_lock_a,
        locked_at_end,
        sprout_events_total,
        raw_total_node_evals: learner.raw_total_node_evals(),
        cliff: CliffCountersSummary::from(&learner.telemetry()),
        juvenile_ticks_configured: econ_cfg.juvenile_ticks,
        w_diag_configured: growth_cfg.diagnostic_window,
    }
}

/// Takes the audit of a source episode and returns the larger of its two conservation errors in
/// bits per symbol; NaN without an audit or when either error is NaN.
pub(crate) fn take_source_conservation_err(learner: &mut ArkheLearner) -> f64 {
    let ticks = learner.compute_ledger().total_substrate_ticks();
    learner.take_epistemic_audit().map_or(f64::NAN, |audit| {
        let report = verify_epistemic_mdl_conservation(&audit, learner, ticks);
        worst_conservation_err(
            report.flux_mdl_err_bits_per_symbol,
            [Some(report.energy_flux_err_bits_per_symbol)],
        )
    })
}

/// The maximum of `base` and `errors`, NaN if any of them is missing or NaN.
pub(crate) fn worst_conservation_err(
    base: f64,
    errors: impl IntoIterator<Item = Option<f64>>,
) -> f64 {
    errors.into_iter().fold(base, |worst, err| match err {
        Some(err) if !err.is_nan() && !worst.is_nan() => worst.max(err),
        _ => f64::NAN,
    })
}
