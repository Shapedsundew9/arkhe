use super::*;

#[derive(Clone, Copy, Debug)]
pub(super) enum T2DualOp {
    Linear(CrossLinearOp),
    Nonlinear(CrossNonlinearOp),
}

impl T2DualOp {
    fn eval(self, width: Width, a0: u64, a1: u64) -> u64 {
        match self {
            Self::Linear(CrossLinearOp::Add) => width.add(a0, a1),
            Self::Linear(CrossLinearOp::Sub) => width.sub(a0, a1),
            Self::Nonlinear(CrossNonlinearOp::Mul) => width.mul(a0, a1),
            Self::Nonlinear(CrossNonlinearOp::MulEqz) => width.mul(a0, width.eqz(a1)),
            Self::Nonlinear(CrossNonlinearOp::AddEqz) => width.add(a0, width.eqz(a1)),
            Self::Nonlinear(CrossNonlinearOp::MulEqzPair) => {
                width.mul(width.eqz(a0), width.eqz(a1))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum MultiViewRuntimeDriver {
    Lfsr {
        taps: Vec<u64>,
        init: Vec<u64>,
        window: Vec<u64>,
    },
    PeriodicMotif {
        motif: Vec<u64>,
        idx: usize,
    },
    AffineLag1 {
        mul_a: u64,
        add_b: u64,
        init: u64,
        state: u64,
    },
}

impl MultiViewRuntimeDriver {
    pub(super) fn from_config(
        width: Width,
        driver: &MultiViewDriver,
    ) -> Result<Self, GeneratorError> {
        match driver {
            MultiViewDriver::Lfsr { stage } => {
                if stage.taps.is_empty() || stage.taps.len() != stage.init.len() {
                    return Err(GeneratorError::InvalidLfsrLengths {
                        taps_len: stage.taps.len(),
                        init_len: stage.init.len(),
                    });
                }
                let taps: Vec<u64> = stage.taps.iter().map(|&c| width.normalize(c)).collect();
                let init: Vec<u64> = stage.init.iter().map(|&x| width.normalize(x)).collect();
                Ok(Self::Lfsr {
                    taps,
                    window: init.clone(),
                    init,
                })
            }
            MultiViewDriver::PeriodicMotif { motif } => {
                if motif.is_empty() {
                    return Err(GeneratorError::EmptyMotif);
                }
                let norm: Vec<u64> = motif.iter().map(|&x| width.normalize(x)).collect();
                Ok(Self::PeriodicMotif {
                    motif: norm,
                    idx: 0,
                })
            }
            MultiViewDriver::AffineLag1 { mul_a, add_b, init } => {
                let init_norm = width.normalize(*init);
                Ok(Self::AffineLag1 {
                    mul_a: width.normalize(*mul_a),
                    add_b: width.normalize(*add_b),
                    init: init_norm,
                    state: init_norm,
                })
            }
        }
    }

    fn state_key_vec(&self) -> Vec<u64> {
        match self {
            Self::Lfsr { window, .. } => window.clone(),
            Self::PeriodicMotif { idx, .. } => vec![*idx as u64],
            Self::AffineLag1 { state, .. } => vec![*state],
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Lfsr { init, window, .. } => window.copy_from_slice(init),
            Self::PeriodicMotif { idx, .. } => *idx = 0,
            Self::AffineLag1 { init, state, .. } => *state = *init,
        }
    }

    fn step(&mut self, width: Width) -> u64 {
        match self {
            Self::Lfsr { taps, window, .. } => TierGenerator::step_lfsr_window(width, taps, window),
            Self::PeriodicMotif { motif, idx } => {
                let sym = motif[*idx];
                *idx = (*idx + 1) % motif.len();
                sym
            }
            Self::AffineLag1 {
                mul_a,
                add_b,
                state,
                ..
            } => {
                let sym = *state;
                *state = width.add(width.mul(*mul_a, *state), *add_b);
                sym
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct T2StateKey {
    window_0: Vec<u64>,
    window_1: Vec<u64>,
    hist_0: VecDeque<u64>,
    hist_1: VecDeque<u64>,
}

#[derive(Clone, Debug)]
pub(super) enum RuntimeKind {
    Constant {
        val: u64,
    },
    Alternating {
        a: u64,
        b: u64,
        phase: bool,
    },
    PeriodicMotif {
        motif: Vec<u64>,
        idx: usize,
    },
    AffineLag1 {
        mul_a: u64,
        add_b: u64,
        init: u64,
        state: u64,
    },
    CounterPow2 {
        log2_modulus: u8,
        mod_mask: u64,
        init: u64,
        state: u64,
    },
    CounterModN {
        modulus: u64,
        init: u64,
        state: u64,
    },
    Lfsr {
        taps: Vec<u64>,
        init: Vec<u64>,
        /// `[s(t), s(t+1), ..., s(t+L-1)]`.
        window: Vec<u64>,
    },
    LfsrCurriculum {
        stages: Vec<LfsrStage>,
        ticks_per_stage: u64,
        stage_idx: usize,
        stage_tick: u64,
        window: Vec<u64>,
    },
    T2DelayedAffine {
        taps: Vec<u64>,
        init: Vec<u64>,
        window: Vec<u64>,
        lag: usize,
        hist: VecDeque<u64>,
        mul_a: u64,
        add_b: u64,
    },
    T2DualDriver {
        taps_0: Vec<u64>,
        init_0: Vec<u64>,
        window_0: Vec<u64>,
        taps_1: Vec<u64>,
        init_1: Vec<u64>,
        window_1: Vec<u64>,
        lag_0: usize,
        hist_0: VecDeque<u64>,
        lag_1: usize,
        hist_1: VecDeque<u64>,
        op: T2DualOp,
    },
    T2MultiViewCoupled {
        driver: MultiViewRuntimeDriver,
        view_0: MultiViewTransform,
        view_1: MultiViewTransform,
        target: MultiViewTarget,
        max_delay: usize,
        hist: VecDeque<u64>,
    },
    T3aSpatialCa {
        init: Vec<u64>,
        row: Vec<u64>,
        rule: SpatialCaRule,
        output_shift: usize,
    },
}

/// Concrete single-channel runtime instance of a [`GeneratorConfig`].
#[derive(Clone, Debug)]
pub struct TierGenerator {
    pub(super) label: String,
    pub(super) width: Width,
    pub(super) kind: RuntimeKind,
}

impl TierGenerator {
    fn step_lfsr_window(width: Width, taps: &[u64], window: &mut [u64]) -> u64 {
        let emitted = window[0];
        let len = taps.len();
        let mut feedback = 0u64;
        for (i, &c) in taps.iter().enumerate() {
            // c = taps[i] corresponds to c_{i+1} multiplying s(t + L - (i + 1)) = window[len - 1 - i].
            let term = width.mul(c, window[len - 1 - i]);
            feedback = width.add(feedback, term);
        }
        window.copy_within(1..len, 0);
        window[len - 1] = feedback;
        emitted
    }

    fn t2_state_key(&self) -> Option<T2StateKey> {
        match &self.kind {
            RuntimeKind::T2DelayedAffine { window, hist, .. } => Some(T2StateKey {
                window_0: window.clone(),
                window_1: Vec::new(),
                hist_0: hist.clone(),
                hist_1: VecDeque::new(),
            }),
            RuntimeKind::T2DualDriver {
                window_0,
                window_1,
                hist_0,
                hist_1,
                ..
            } => Some(T2StateKey {
                window_0: window_0.clone(),
                window_1: window_1.clone(),
                hist_0: hist_0.clone(),
                hist_1: hist_1.clone(),
            }),
            RuntimeKind::T2MultiViewCoupled { driver, hist, .. } => Some(T2StateKey {
                window_0: driver.state_key_vec(),
                window_1: Vec::new(),
                hist_0: hist.clone(),
                hist_1: VecDeque::new(),
            }),
            _ => None,
        }
    }

    fn export_t2_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        let channels = self.channels();
        let mut clone = self.clone();
        clone.reset();

        let mut state_to_idx: BTreeMap<T2StateKey, usize> = BTreeMap::new();
        let init_key = clone
            .t2_state_key()
            .expect("export_t2_finite_state_spec only called on T2 generators");
        state_to_idx.insert(init_key, 0);

        let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();
        let mut frame = vec![0u64; usize::from(channels)];

        loop {
            clone.next_clean_frame(&mut frame);
            let next_key = clone
                .t2_state_key()
                .expect("export_t2_finite_state_spec only called on T2 generators");
            if let Some(&existing) = state_to_idx.get(&next_key) {
                transitions.push((existing, frame.clone()));
                break;
            }
            if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
                return Err(SpecExportError::StateSpaceTooLarge {
                    estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                    limit: DEFAULT_MAX_EXPORT_STATES,
                });
            }
            let new_idx = state_to_idx.len();
            state_to_idx.insert(next_key, new_idx);
            transitions.push((new_idx, frame.clone()));
        }

        Ok(FiniteStateSpec {
            width: self.width,
            channels,
            num_states: transitions.len(),
            initial_state: 0,
            transitions,
            scope: EpsilonMachineScope::StationaryProcess,
        })
    }

    fn export_t3a_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        let channels = self.channels();
        let mut clone = self.clone();
        clone.reset();

        let mut state_to_idx: BTreeMap<Vec<u64>, usize> = BTreeMap::new();
        let init_key = match &clone.kind {
            RuntimeKind::T3aSpatialCa { row, .. } => row.clone(),
            _ => unreachable!("export_t3a_finite_state_spec only called on T3aSpatialCa"),
        };
        state_to_idx.insert(init_key, 0);

        let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();
        let mut frame = vec![0u64; usize::from(channels)];

        loop {
            clone.next_clean_frame(&mut frame);
            let next_key = match &clone.kind {
                RuntimeKind::T3aSpatialCa { row, .. } => row.clone(),
                _ => unreachable!("export_t3a_finite_state_spec only called on T3aSpatialCa"),
            };
            if let Some(&existing) = state_to_idx.get(&next_key) {
                transitions.push((existing, frame.clone()));
                break;
            }
            if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
                return Err(SpecExportError::StateSpaceTooLarge {
                    estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                    limit: DEFAULT_MAX_EXPORT_STATES,
                });
            }
            let new_idx = state_to_idx.len();
            state_to_idx.insert(next_key, new_idx);
            transitions.push((new_idx, frame.clone()));
        }

        Ok(FiniteStateSpec {
            width: self.width,
            channels,
            num_states: transitions.len(),
            initial_state: 0,
            transitions,
            scope: EpsilonMachineScope::StationaryProcess,
        })
    }
}

impl FiniteStateGenerator for TierGenerator {
    fn name(&self) -> &str {
        &self.label
    }

    fn width(&self) -> Width {
        self.width
    }

    fn channels(&self) -> u16 {
        match &self.kind {
            RuntimeKind::T2DelayedAffine { .. } => 2,
            RuntimeKind::T2DualDriver { .. } | RuntimeKind::T2MultiViewCoupled { .. } => 3,
            RuntimeKind::T3aSpatialCa { row, .. } => row.len() as u16,
            _ => 1,
        }
    }

    fn reset(&mut self) {
        match &mut self.kind {
            RuntimeKind::Constant { .. } => {}
            RuntimeKind::Alternating { phase, .. } => *phase = false,
            RuntimeKind::PeriodicMotif { idx, .. } => *idx = 0,
            RuntimeKind::AffineLag1 { init, state, .. } => *state = *init,
            RuntimeKind::CounterPow2 { init, state, .. } => *state = *init,
            RuntimeKind::CounterModN { init, state, .. } => *state = *init,
            RuntimeKind::Lfsr { init, window, .. } => window.clone_from(init),
            RuntimeKind::LfsrCurriculum {
                stages,
                stage_idx,
                stage_tick,
                window,
                ..
            } => {
                *stage_idx = 0;
                *stage_tick = 0;
                window.clone_from(&stages[0].init);
            }
            RuntimeKind::T2DelayedAffine {
                init,
                window,
                lag,
                hist,
                ..
            } => {
                window.clone_from(init);
                hist.clear();
                hist.resize(*lag, 0);
            }
            RuntimeKind::T2DualDriver {
                init_0,
                window_0,
                init_1,
                window_1,
                lag_0,
                hist_0,
                lag_1,
                hist_1,
                ..
            } => {
                window_0.clone_from(init_0);
                window_1.clone_from(init_1);
                hist_0.clear();
                hist_0.resize(*lag_0, 0);
                hist_1.clear();
                hist_1.resize(*lag_1, 0);
            }
            RuntimeKind::T2MultiViewCoupled {
                driver,
                max_delay,
                hist,
                ..
            } => {
                driver.reset();
                hist.clear();
                hist.resize(*max_delay, 0);
            }
            RuntimeKind::T3aSpatialCa { init, row, .. } => row.clone_from(init),
        }
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        assert_eq!(out.len(), usize::from(self.channels()));
        let w = self.width;
        match &mut self.kind {
            RuntimeKind::T2DelayedAffine {
                taps,
                window,
                hist,
                mul_a,
                add_b,
                ..
            } => {
                let a0 = Self::step_lfsr_window(w, taps, window);
                let a_delayed = hist.pop_front().expect("T2 lag validated >= 1");
                hist.push_back(a0);
                out[0] = a0;
                out[1] = w.add(w.mul(*mul_a, a_delayed), *add_b);
            }
            RuntimeKind::T2DualDriver {
                taps_0,
                window_0,
                taps_1,
                window_1,
                hist_0,
                hist_1,
                op,
                ..
            } => {
                let a0 = Self::step_lfsr_window(w, taps_0, window_0);
                let a1 = Self::step_lfsr_window(w, taps_1, window_1);
                let d0 = hist_0.pop_front().expect("T2 lag_0 validated >= 1");
                hist_0.push_back(a0);
                let d1 = hist_1.pop_front().expect("T2 lag_1 validated >= 1");
                hist_1.push_back(a1);
                out[0] = a0;
                out[1] = a1;
                out[2] = op.eval(w, d0, d1);
            }
            RuntimeKind::T2MultiViewCoupled {
                driver,
                view_0,
                view_1,
                target,
                max_delay,
                hist,
            } => {
                let z_now = driver.step(w);
                let z_at = |lag: usize| -> u64 {
                    if lag == 0 {
                        z_now
                    } else {
                        hist[*max_delay - lag]
                    }
                };
                out[0] = view_0.eval(w, z_at(view_0.delay));
                out[1] = view_1.eval(w, z_at(view_1.delay));
                out[2] = match *target {
                    MultiViewTarget::Affine { lag, .. } | MultiViewTarget::Eqz { lag, .. } => {
                        target.eval(w, z_at(lag), 0)
                    }
                    MultiViewTarget::AddEqz { lag_a, lag_b }
                    | MultiViewTarget::MulEqz { lag_a, lag_b }
                    | MultiViewTarget::MulEqzPair { lag_a, lag_b } => {
                        target.eval(w, z_at(lag_a), z_at(lag_b))
                    }
                };
                if *max_delay > 0 {
                    hist.pop_front();
                    hist.push_back(z_now);
                }
            }
            RuntimeKind::T3aSpatialCa {
                row,
                rule,
                output_shift,
                ..
            } => {
                out.copy_from_slice(row);
                let k_len = row.len();
                let mut next_row = vec![0u64; k_len];
                for (i, slot) in next_row.iter_mut().enumerate() {
                    let c_idx = (i + *output_shift) % k_len;
                    let left = row[(c_idx + k_len - 1) % k_len];
                    let center = row[c_idx];
                    let right = row[(c_idx + 1) % k_len];
                    *slot = rule.eval(w, left, center, right);
                }
                *row = next_row;
            }
            other => {
                out[0] = match other {
                    RuntimeKind::Constant { val } => *val,
                    RuntimeKind::Alternating { a, b, phase } => {
                        let sym = if *phase { *b } else { *a };
                        *phase = !*phase;
                        sym
                    }
                    RuntimeKind::PeriodicMotif { motif, idx } => {
                        let sym = motif[*idx];
                        *idx = (*idx + 1) % motif.len();
                        sym
                    }
                    RuntimeKind::AffineLag1 {
                        mul_a,
                        add_b,
                        state,
                        ..
                    } => {
                        let sym = *state;
                        *state = w.add(w.mul(*mul_a, *state), *add_b);
                        sym
                    }
                    RuntimeKind::CounterPow2 {
                        mod_mask, state, ..
                    } => {
                        let sym = *state;
                        *state = state.wrapping_add(1) & *mod_mask;
                        sym
                    }
                    RuntimeKind::CounterModN { modulus, state, .. } => {
                        let sym = *state;
                        *state = (*state + 1) % *modulus;
                        sym
                    }
                    RuntimeKind::Lfsr { taps, window, .. } => {
                        Self::step_lfsr_window(w, taps, window)
                    }
                    RuntimeKind::LfsrCurriculum {
                        stages,
                        ticks_per_stage,
                        stage_idx,
                        stage_tick,
                        window,
                    } => {
                        let sym = Self::step_lfsr_window(w, &stages[*stage_idx].taps, window);
                        *stage_tick += 1;
                        if *stage_tick >= *ticks_per_stage && *stage_idx + 1 < stages.len() {
                            *stage_idx += 1;
                            *stage_tick = 0;
                            window.clone_from(&stages[*stage_idx].init);
                        }
                        sym
                    }
                    RuntimeKind::T2DelayedAffine { .. }
                    | RuntimeKind::T2DualDriver { .. }
                    | RuntimeKind::T2MultiViewCoupled { .. }
                    | RuntimeKind::T3aSpatialCa { .. } => {
                        unreachable!("handled above")
                    }
                };
            }
        }
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        let w = self.width;
        match &self.kind {
            RuntimeKind::Constant { val } => Ok(FiniteStateSpec {
                width: w,
                channels: 1,
                num_states: 1,
                initial_state: 0,
                transitions: vec![(0, vec![*val])],
                scope: EpsilonMachineScope::StationaryProcess,
            }),
            RuntimeKind::Alternating { a, b, .. } => Ok(FiniteStateSpec {
                width: w,
                channels: 1,
                num_states: 2,
                initial_state: 0,
                transitions: vec![(1, vec![*a]), (0, vec![*b])],
                scope: EpsilonMachineScope::StationaryProcess,
            }),
            RuntimeKind::PeriodicMotif { motif, .. } => {
                let p = motif.len();
                if p > DEFAULT_MAX_EXPORT_STATES {
                    return Err(SpecExportError::StateSpaceTooLarge {
                        estimated_states: p as u128,
                        limit: DEFAULT_MAX_EXPORT_STATES,
                    });
                }
                let transitions = (0..p).map(|i| ((i + 1) % p, vec![motif[i]])).collect();
                Ok(FiniteStateSpec {
                    width: w,
                    channels: 1,
                    num_states: p,
                    initial_state: 0,
                    transitions,
                    scope: EpsilonMachineScope::StationaryProcess,
                })
            }
            RuntimeKind::AffineLag1 {
                mul_a, add_b, init, ..
            } => {
                let card = w.cardinality();
                if card > DEFAULT_MAX_EXPORT_STATES as u128 {
                    return Err(SpecExportError::StateSpaceTooLarge {
                        estimated_states: card,
                        limit: DEFAULT_MAX_EXPORT_STATES,
                    });
                }
                let n = card as usize;
                let transitions = (0..n)
                    .map(|s| {
                        let next = w.add(w.mul(*mul_a, s as u64), *add_b) as usize;
                        (next, vec![s as u64])
                    })
                    .collect();
                Ok(FiniteStateSpec {
                    width: w,
                    channels: 1,
                    num_states: n,
                    initial_state: *init as usize,
                    transitions,
                    scope: EpsilonMachineScope::StationaryProcess,
                })
            }
            RuntimeKind::CounterPow2 {
                log2_modulus,
                mod_mask,
                init,
                ..
            } => {
                let card = 1u128 << *log2_modulus;
                if card > DEFAULT_MAX_EXPORT_STATES as u128 {
                    return Err(SpecExportError::StateSpaceTooLarge {
                        estimated_states: card,
                        limit: DEFAULT_MAX_EXPORT_STATES,
                    });
                }
                let n = card as usize;
                let transitions = (0..n)
                    .map(|s| {
                        (
                            ((s as u64).wrapping_add(1) & *mod_mask) as usize,
                            vec![s as u64],
                        )
                    })
                    .collect();
                Ok(FiniteStateSpec {
                    width: w,
                    channels: 1,
                    num_states: n,
                    initial_state: *init as usize,
                    transitions,
                    scope: EpsilonMachineScope::StationaryProcess,
                })
            }
            RuntimeKind::CounterModN { modulus, init, .. } => {
                if u128::from(*modulus) > DEFAULT_MAX_EXPORT_STATES as u128 {
                    return Err(SpecExportError::StateSpaceTooLarge {
                        estimated_states: u128::from(*modulus),
                        limit: DEFAULT_MAX_EXPORT_STATES,
                    });
                }
                let n = *modulus as usize;
                let transitions = (0..n).map(|s| ((s + 1) % n, vec![s as u64])).collect();
                Ok(FiniteStateSpec {
                    width: w,
                    channels: 1,
                    num_states: n,
                    initial_state: *init as usize,
                    transitions,
                    scope: EpsilonMachineScope::StationaryProcess,
                })
            }
            RuntimeKind::Lfsr { taps, init, .. } => {
                let len = taps.len();
                let total_bits = u32::from(w.bits()).saturating_mul(len as u32);
                if total_bits >= 128 {
                    return Err(SpecExportError::StateSpaceTooLarge {
                        estimated_states: u128::MAX,
                        limit: DEFAULT_MAX_EXPORT_STATES,
                    });
                }
                let total_states = 1u128 << total_bits;
                if total_states > DEFAULT_MAX_EXPORT_STATES as u128 {
                    return Err(SpecExportError::StateSpaceTooLarge {
                        estimated_states: total_states,
                        limit: DEFAULT_MAX_EXPORT_STATES,
                    });
                }
                let n = total_states as usize;
                let k = usize::from(w.bits());
                let mask = w.mask();

                let pack = |win: &[u64]| -> usize {
                    let mut idx = 0usize;
                    for &sym in win {
                        idx = (idx << k) | ((sym & mask) as usize);
                    }
                    idx
                };

                let mut win = vec![0u64; len];
                let mut transitions = Vec::with_capacity(n);
                for state_idx in 0..n {
                    let mut tmp = state_idx;
                    for slot in win.iter_mut().rev() {
                        *slot = (tmp as u64) & mask;
                        tmp >>= k;
                    }
                    let emitted = Self::step_lfsr_window(w, taps, &mut win);
                    let next_idx = pack(&win);
                    transitions.push((next_idx, vec![emitted]));
                }

                Ok(FiniteStateSpec {
                    width: w,
                    channels: 1,
                    num_states: n,
                    initial_state: pack(init),
                    transitions,
                    scope: EpsilonMachineScope::StationaryProcess,
                })
            }
            RuntimeKind::LfsrCurriculum {
                stages,
                ticks_per_stage,
                ..
            } => {
                // Explicitly tag that only the final target LFSR stage is stationary.
                let last = stages.last().expect("validated non-empty");
                let mut spec = GeneratorConfig::T3c_Lfsr {
                    taps: last.taps.clone(),
                    init: last.init.clone(),
                }
                .build(w)
                .expect("already validated")
                .to_finite_state_spec()?;
                spec.scope = EpsilonMachineScope::CurriculumFinalStage {
                    stage_index: stages.len() - 1,
                    total_stages: stages.len(),
                    ticks_per_stage: *ticks_per_stage,
                };
                Ok(spec)
            }
            RuntimeKind::T2DelayedAffine { .. }
            | RuntimeKind::T2DualDriver { .. }
            | RuntimeKind::T2MultiViewCoupled { .. } => self.export_t2_finite_state_spec(),
            RuntimeKind::T3aSpatialCa { .. } => self.export_t3a_finite_state_spec(),
        }
    }
}

/// Projects a multi-channel [`FiniteStateGenerator`] onto a single target channel ($K = 1$).
///
/// Defaults to the final channel (`inner.channels() - 1`) for G2A.1(iii) marginal controls.
#[derive(Clone, Debug)]
pub struct TargetChannelGenerator<G> {
    inner: G,
    channel: u16,
    label: String,
    scratch: Vec<u64>,
}

impl<G: FiniteStateGenerator> TargetChannelGenerator<G> {
    /// Projects `inner` onto its final channel (`inner.channels() - 1`).
    ///
    /// # Panics
    ///
    /// Panics if `inner.channels() == 0`.
    #[must_use]
    pub fn new(inner: G) -> Self {
        let n_ch = inner.channels();
        assert!(
            n_ch >= 1,
            "TargetChannelGenerator requires inner.channels() >= 1"
        );
        Self::with_channel(inner, n_ch - 1)
    }

    /// Projects `inner` onto a specific 0-based `channel`.
    ///
    /// # Panics
    ///
    /// Panics if `channel >= inner.channels()`.
    #[must_use]
    pub fn with_channel(inner: G, channel: u16) -> Self {
        let n_ch = inner.channels();
        assert!(
            channel < n_ch,
            "TargetChannelGenerator channel {channel} out of range 0..{n_ch}"
        );
        let label = format!("{}.ch{channel}", inner.name());
        Self {
            inner,
            channel,
            label,
            scratch: vec![0u64; usize::from(n_ch)],
        }
    }

    /// Shared reference to the underlying multi-channel generator.
    #[must_use]
    pub fn inner(&self) -> &G {
        &self.inner
    }
}

impl<G: FiniteStateGenerator> FiniteStateGenerator for TargetChannelGenerator<G> {
    fn name(&self) -> &str {
        &self.label
    }

    fn width(&self) -> Width {
        self.inner.width()
    }

    fn channels(&self) -> u16 {
        1
    }

    fn reset(&mut self) {
        self.inner.reset();
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        assert_eq!(out.len(), 1);
        self.inner.next_clean_frame(&mut self.scratch);
        out[0] = self.scratch[usize::from(self.channel)];
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        let mut spec = self.inner.to_finite_state_spec()?;
        let ch_idx = usize::from(self.channel);
        for (_, emission) in &mut spec.transitions {
            let sym = emission[ch_idx];
            *emission = vec![sym];
        }
        spec.channels = 1;
        Ok(spec)
    }
}

/// Composes independent finite-state generators of matching symbol width into a multi-channel frame generator.
#[derive(Clone, Debug)]
pub struct MultiChannelProductGenerator<G = TierGenerator> {
    generators: Vec<G>,
    width: Width,
    channels: u16,
    label: String,
}

impl<G: FiniteStateGenerator> MultiChannelProductGenerator<G> {
    /// Composes `generators` in channel order (flattening each generator's channels).
    ///
    /// # Errors
    ///
    /// Returns [`GeneratorError::InvalidChannelComposition`] if `generators` is empty,
    /// any generator has zero channels, widths differ, or total channels exceeds `u16::MAX`.
    pub fn new(generators: Vec<G>) -> Result<Self, GeneratorError> {
        let Some(first) = generators.first() else {
            return Err(GeneratorError::InvalidChannelComposition);
        };
        let width = first.width();
        let mut total_channels = 0u16;
        let mut names = Vec::with_capacity(generators.len());
        for g in &generators {
            if g.channels() == 0 || g.width() != width {
                return Err(GeneratorError::InvalidChannelComposition);
            }
            total_channels = total_channels
                .checked_add(g.channels())
                .ok_or(GeneratorError::InvalidChannelComposition)?;
            names.push(g.name().to_owned());
        }
        let label = format!("Product({})", names.join("+"));
        Ok(Self {
            generators,
            width,
            channels: total_channels,
            label,
        })
    }
}

impl<G: FiniteStateGenerator> FiniteStateGenerator for MultiChannelProductGenerator<G> {
    fn name(&self) -> &str {
        &self.label
    }

    fn width(&self) -> Width {
        self.width
    }

    fn channels(&self) -> u16 {
        self.channels
    }

    fn reset(&mut self) {
        for g in &mut self.generators {
            g.reset();
        }
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        assert_eq!(out.len(), usize::from(self.channels));
        let mut offset = 0usize;
        for g in &mut self.generators {
            let n = usize::from(g.channels());
            g.next_clean_frame(&mut out[offset..offset + n]);
            offset += n;
        }
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        let specs: Vec<FiniteStateSpec> = self
            .generators
            .iter()
            .map(FiniteStateGenerator::to_finite_state_spec)
            .collect::<Result<Vec<_>, _>>()?;
        let estimated_states = specs
            .iter()
            .fold(1u128, |acc, s| acc.saturating_mul(s.num_states as u128));

        let mut state_to_idx: BTreeMap<Vec<usize>, usize> = BTreeMap::new();
        let mut cur_state: Vec<usize> = specs.iter().map(|s| s.initial_state).collect();
        state_to_idx.insert(cur_state.clone(), 0);
        let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();

        loop {
            let mut next_state = Vec::with_capacity(specs.len());
            let mut emission = Vec::with_capacity(usize::from(self.channels));
            for (spec, &s_idx) in specs.iter().zip(cur_state.iter()) {
                let (ns, sym_slice) = &spec.transitions[s_idx];
                next_state.push(*ns);
                emission.extend_from_slice(sym_slice);
            }
            if let Some(&existing) = state_to_idx.get(&next_state) {
                transitions.push((existing, emission));
                break;
            }
            if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
                return Err(SpecExportError::StateSpaceTooLarge {
                    estimated_states: estimated_states.max((DEFAULT_MAX_EXPORT_STATES + 1) as u128),
                    limit: DEFAULT_MAX_EXPORT_STATES,
                });
            }
            let new_idx = state_to_idx.len();
            state_to_idx.insert(next_state.clone(), new_idx);
            transitions.push((new_idx, emission));
            cur_state = next_state;
        }

        let scope = if specs
            .iter()
            .all(|s| s.scope == EpsilonMachineScope::StationaryProcess)
        {
            EpsilonMachineScope::StationaryProcess
        } else {
            specs[0].scope
        };

        Ok(FiniteStateSpec {
            width: self.width,
            channels: self.channels,
            num_states: transitions.len(),
            initial_state: 0,
            transitions,
            scope,
        })
    }
}
