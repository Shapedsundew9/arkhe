use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposedInstanceSpec {
    pub driver_0: GeneratorConfig,
    pub driver_1: Option<GeneratorConfig>,
    pub combiner: T4TargetCombiner,
}

/// Primitive driver channels feeding one registered target output port.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct T4PortDriverDependency {
    pub target_port: u16,
    pub driver_channels: Vec<u16>,
}

/// Generator specification supporting single-tier, multi-channel product, and composed `T4` targets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum T4GeneratorSpec {
    /// Single [`GeneratorConfig`] (including `T3a_SpatialCA`).
    Single(GeneratorConfig),
    /// Independent parallel channel product of multiple [`GeneratorConfig`] components.
    Product(Vec<GeneratorConfig>),
    /// Two single-channel drivers plus a deterministic causal combiner channel (ch2).
    ComposedTarget {
        driver_0: GeneratorConfig,
        driver_1: GeneratorConfig,
        combiner: T4TargetCombiner,
    },
    /// Multi-instance composed target emitting all instance drivers first (`0..num_drivers`)
    /// followed by one deterministic causal combiner output per instance.
    MultiComposedTarget {
        instances: Vec<ComposedInstanceSpec>,
    },
    /// Two-stage `T3a_SpatialCA` composition applying `stage1_rule` (shifted by `output_shift`)
    /// then `stage2_rule` combining `stage1` output with `row(t - 1 - delay_lag)` (if `delay_lag > 0`)
    /// or `stage1` neighbourhood (if `delay_lag == 0`).
    TwoStageSpatialCa {
        init: Vec<u64>,
        stage1_rule: SpatialCaRule,
        stage2_rule: SpatialCaRule,
        output_shift: usize,
        delay_lag: usize,
        #[serde(default)]
        outer_right_delay: Option<usize>,
    },
    /// 4-channel symmetric LFSR-driven spatial CA boundary kernel:
    /// emits `[d0(t), d1(t), d0(t-lag_a)*Eqz(d1(t-lag_b)), d1(t-lag_a)*Eqz(d0(t-lag_b))]`.
    SpatialCaLfsr {
        driver_0: GeneratorConfig,
        driver_1: GeneratorConfig,
        lag_a: usize,
        lag_b: usize,
    },
    /// 6-channel 3-port cyclic composite target sharing `N` single-channel drivers (`0..N`)
    /// across `N` grounded output ports (`N..2*N`), pairing `(d_j, d_{(j+1)%N})`.
    SharedRingComposedTarget {
        drivers: Vec<GeneratorConfig>,
        combiner: T4TargetCombiner,
    },
}

/// State for a two-stage periodic-wrap 1D spatial CA target.
#[derive(Clone, Debug)]
pub struct TwoStageSpatialCaState {
    label: String,
    width: Width,
    init: Vec<u64>,
    row: Vec<u64>,
    row_hist: VecDeque<Vec<u64>>,
    stage1_rule: SpatialCaRule,
    stage2_rule: SpatialCaRule,
    output_shift: usize,
    delay_lag: usize,
    outer_right_delay: Option<usize>,
}

/// Runtime state for one instance inside [`MultiComposedTargetState`].
#[derive(Clone, Debug)]
struct ComposedInstanceRuntime {
    driver_0: TierGenerator,
    driver_1: Option<TierGenerator>,
    combiner: T4TargetCombiner,
    max_delay: usize,
    hist_0: VecDeque<u64>,
    hist_1: VecDeque<u64>,
    hist_w: VecDeque<u64>,
}

/// State for a multi-instance causal combiner generator.
#[derive(Clone, Debug)]
pub struct MultiComposedTargetState {
    label: String,
    width: Width,
    channels: u16,
    instances: Vec<ComposedInstanceRuntime>,
}

/// State for a cyclic shared-driver multi-port causal combiner generator.
#[derive(Clone, Debug)]
pub struct SharedRingComposedState {
    label: String,
    width: Width,
    drivers: Vec<TierGenerator>,
    hists: Vec<VecDeque<u64>>,
    combiner: T4TargetCombiner,
    max_delay: usize,
}

/// State for a two-driver causal combiner generator.
#[derive(Clone, Debug)]
pub struct ComposedTargetState {
    label: String,
    width: Width,
    driver_0: TierGenerator,
    driver_1: TierGenerator,
    combiner: T4TargetCombiner,
    max_delay: usize,
    hist_0: VecDeque<u64>,
    hist_1: VecDeque<u64>,
    hist_w: VecDeque<u64>,
}

/// Runtime generator instance built from [`T4GeneratorSpec`].
#[derive(Clone, Debug)]
pub enum T4EnvGenerator {
    /// Single [`TierGenerator`].
    Single(Box<TierGenerator>),
    /// Multi-channel product of [`TierGenerator`]s.
    Product(MultiChannelProductGenerator<TierGenerator>),
    /// Two single-channel [`TierGenerator`] drivers feeding a causal combiner output channel.
    ComposedTarget(Box<ComposedTargetState>),
    /// Multi-instance causal combiner generator.
    MultiComposedTarget(Box<MultiComposedTargetState>),
    /// Shared-driver cyclic multi-port causal combiner generator.
    SharedRingComposedTarget(Box<SharedRingComposedState>),
    /// Two-stage 1D spatial CA target.
    TwoStageSpatialCa(Box<TwoStageSpatialCaState>),
    /// 4-channel symmetric LFSR-driven CA boundary kernel.
    SpatialCaLfsr(Box<ComposedTargetState>),
}

fn step_spatial_ca_row(
    width: Width,
    row: &[u64],
    rule: SpatialCaRule,
    output_shift: usize,
) -> Vec<u64> {
    let k_len = row.len();
    let mut next_row = vec![0u64; k_len];
    for (i, slot) in next_row.iter_mut().enumerate() {
        let c_idx = (i + output_shift) % k_len;
        let left = row[(c_idx + k_len - 1) % k_len];
        let center = row[c_idx];
        let right = row[(c_idx + 1) % k_len];
        *slot = rule.eval(width, left, center, right);
    }
    next_row
}

#[allow(clippy::too_many_arguments)]
fn step_two_stage_ca(
    width: Width,
    row: &[u64],
    row_hist: &VecDeque<Vec<u64>>,
    stage1_rule: SpatialCaRule,
    stage2_rule: SpatialCaRule,
    output_shift: usize,
    delay_lag: usize,
    outer_right_delay: Option<usize>,
) -> Vec<u64> {
    if delay_lag == 0 {
        let mid = step_spatial_ca_row(width, row, stage1_rule, 0);
        return step_spatial_ca_row(width, &mid, stage2_rule, output_shift);
    }
    let mid = step_spatial_ca_row(width, row, stage1_rule, output_shift);
    let del = &row_hist[0];
    let k_len = row.len();
    let mut next_row = vec![0u64; k_len];
    for (i, slot) in next_row.iter_mut().enumerate() {
        let c_idx = if outer_right_delay.is_some() {
            (i + output_shift) % k_len
        } else {
            i
        };
        let base = stage2_rule.eval(width, mid[i], del[c_idx], del[(c_idx + 1) % k_len]);
        *slot = match outer_right_delay {
            Some(0) => width.add(base, row[(c_idx + 1) % k_len]),
            Some(_) => width.add(base, del[(c_idx + 1) % k_len]),
            None => base,
        };
    }
    next_row
}

fn export_two_stage_ca_spec(
    width: Width,
    init: &[u64],
    stage1_rule: SpatialCaRule,
    stage2_rule: SpatialCaRule,
    output_shift: usize,
    delay_lag: usize,
    outer_right_delay: Option<usize>,
) -> Result<FiniteStateSpec, SpecExportError> {
    let mut row = init.to_vec();
    let mut row_hist: VecDeque<Vec<u64>> = VecDeque::from(vec![init.to_vec(); delay_lag]);
    let mut state_to_idx: BTreeMap<(Vec<u64>, Vec<Vec<u64>>), usize> = BTreeMap::new();
    let init_key = (row.clone(), row_hist.iter().cloned().collect());
    state_to_idx.insert(init_key, 0);
    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();
    loop {
        let frame = row.clone();
        let next = step_two_stage_ca(
            width,
            &row,
            &row_hist,
            stage1_rule,
            stage2_rule,
            output_shift,
            delay_lag,
            outer_right_delay,
        );
        if delay_lag > 0 {
            row_hist.pop_front();
            row_hist.push_back(row);
        }
        row = next;
        let key = (row.clone(), row_hist.iter().cloned().collect());
        if let Some(&existing) = state_to_idx.get(&key) {
            transitions.push((existing, frame));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(key, idx);
        transitions.push((idx, frame));
    }
    Ok(FiniteStateSpec {
        width,
        channels: init.len() as u16,
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

fn export_composed_spec(
    width: Width,
    driver_0: &TierGenerator,
    driver_1: &TierGenerator,
    combiner: T4TargetCombiner,
    max_delay: usize,
    symmetric_ch3: bool,
) -> Result<FiniteStateSpec, SpecExportError> {
    let spec_0 = driver_0.to_finite_state_spec()?;
    let spec_1 = driver_1.to_finite_state_spec()?;
    if spec_0.channels != 1 || spec_1.channels != 1 {
        panic!("ComposedTarget drivers must be single-channel");
    }

    let mut s0 = spec_0.initial_state;
    let mut s1 = spec_1.initial_state;
    let mut hist_0 = VecDeque::from(vec![0u64; max_delay]);
    let mut hist_1 = VecDeque::from(vec![0u64; max_delay]);
    let mut hist_w = VecDeque::from(vec![0u64; max_delay]);

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct Key {
        s0: usize,
        s1: usize,
        h0: VecDeque<u64>,
        h1: VecDeque<u64>,
        hw: VecDeque<u64>,
    }

    let mut state_to_idx: BTreeMap<Key, usize> = BTreeMap::new();
    state_to_idx.insert(
        Key {
            s0,
            s1,
            h0: hist_0.clone(),
            h1: hist_1.clone(),
            hw: hist_w.clone(),
        },
        0,
    );

    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();
    loop {
        let (ns0, ref em0) = spec_0.transitions[s0];
        let (ns1, ref em1) = spec_1.transitions[s1];
        let d0 = width.normalize(em0[0]);
        let d1 = width.normalize(em1[0]);
        let (w_now, ch2) = combiner.eval(width, &hist_0, &hist_1, &hist_w, max_delay, d0, d1);
        let ch3 = if symmetric_ch3 {
            Some(
                combiner
                    .eval(width, &hist_1, &hist_0, &hist_w, max_delay, d1, d0)
                    .1,
            )
        } else {
            None
        };

        if max_delay > 0 {
            hist_0.pop_front();
            hist_0.push_back(d0);
            hist_1.pop_front();
            hist_1.push_back(d1);
            hist_w.pop_front();
            hist_w.push_back(w_now);
        }
        s0 = ns0;
        s1 = ns1;

        let next_key = Key {
            s0,
            s1,
            h0: hist_0.clone(),
            h1: hist_1.clone(),
            hw: hist_w.clone(),
        };
        let mut frame = vec![d0, d1, ch2];
        if let Some(c3) = ch3 {
            frame.push(c3);
        }
        if let Some(&existing) = state_to_idx.get(&next_key) {
            transitions.push((existing, frame));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(next_key, idx);
        transitions.push((idx, frame));
    }

    Ok(FiniteStateSpec {
        width,
        channels: if symmetric_ch3 { 4 } else { 3 },
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

fn export_multi_composed_spec(
    width: Width,
    channels: u16,
    instances: &[ComposedInstanceRuntime],
) -> Result<FiniteStateSpec, SpecExportError> {
    struct ExportInst {
        spec_0: FiniteStateSpec,
        spec_1: Option<FiniteStateSpec>,
        s0: usize,
        s1: usize,
        combiner: T4TargetCombiner,
        max_delay: usize,
        h0: VecDeque<u64>,
        h1: VecDeque<u64>,
        hw: VecDeque<u64>,
    }

    let mut exps = Vec::with_capacity(instances.len());
    for inst in instances {
        let spec_0 = inst.driver_0.to_finite_state_spec()?;
        let spec_1 = match &inst.driver_1 {
            Some(d1) => Some(d1.to_finite_state_spec()?),
            None => None,
        };
        if spec_0.channels != 1 || spec_1.as_ref().is_some_and(|s| s.channels != 1) {
            panic!("MultiComposedTarget drivers must be single-channel");
        }
        let s0 = spec_0.initial_state;
        let s1 = spec_1.as_ref().map_or(0, |s| s.initial_state);
        exps.push(ExportInst {
            spec_0,
            spec_1,
            s0,
            s1,
            combiner: inst.combiner,
            max_delay: inst.max_delay,
            h0: VecDeque::from(vec![0u64; inst.max_delay]),
            h1: VecDeque::from(vec![0u64; inst.max_delay]),
            hw: VecDeque::from(vec![0u64; inst.max_delay]),
        });
    }

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct InstKey {
        s0: usize,
        s1: usize,
        h0: VecDeque<u64>,
        h1: VecDeque<u64>,
        hw: VecDeque<u64>,
    }

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct MultiKey(Vec<InstKey>);

    let snapshot = |exps: &[ExportInst]| -> MultiKey {
        MultiKey(
            exps.iter()
                .map(|e| InstKey {
                    s0: e.s0,
                    s1: e.s1,
                    h0: e.h0.clone(),
                    h1: e.h1.clone(),
                    hw: e.hw.clone(),
                })
                .collect(),
        )
    };

    let mut state_to_idx: BTreeMap<MultiKey, usize> = BTreeMap::new();
    state_to_idx.insert(snapshot(&exps), 0);
    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();

    loop {
        let mut drv_vals = Vec::with_capacity(usize::from(channels));
        let mut out_vals = Vec::with_capacity(exps.len());
        for e in &mut exps {
            let (ns0, ref em0) = e.spec_0.transitions[e.s0];
            let d0 = width.normalize(em0[0]);
            drv_vals.push(d0);
            let d1 = if let Some(ref sp1) = e.spec_1 {
                let (ns1, ref em1) = sp1.transitions[e.s1];
                e.s1 = ns1;
                let v1 = width.normalize(em1[0]);
                drv_vals.push(v1);
                v1
            } else {
                0
            };
            let (w_now, ch_out) = e
                .combiner
                .eval(width, &e.h0, &e.h1, &e.hw, e.max_delay, d0, d1);
            if e.max_delay > 0 {
                e.h0.pop_front();
                e.h0.push_back(d0);
                e.h1.pop_front();
                e.h1.push_back(d1);
                e.hw.pop_front();
                e.hw.push_back(w_now);
            }
            e.s0 = ns0;
            out_vals.push(ch_out);
        }
        drv_vals.extend(out_vals);

        let next_key = snapshot(&exps);
        if let Some(&existing) = state_to_idx.get(&next_key) {
            transitions.push((existing, drv_vals));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(next_key, idx);
        transitions.push((idx, drv_vals));
    }

    Ok(FiniteStateSpec {
        width,
        channels,
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

fn export_shared_ring_composed_spec(
    width: Width,
    drivers: &[TierGenerator],
    combiner: T4TargetCombiner,
    max_delay: usize,
) -> Result<FiniteStateSpec, SpecExportError> {
    let n = drivers.len();
    let mut specs = Vec::with_capacity(n);
    let mut states = Vec::with_capacity(n);
    for drv in drivers {
        let sp = drv.to_finite_state_spec()?;
        if sp.channels != 1 {
            panic!("SharedRingComposedTarget drivers must be single-channel");
        }
        states.push(sp.initial_state);
        specs.push(sp);
    }
    let mut hists: Vec<VecDeque<u64>> = vec![VecDeque::from(vec![0u64; max_delay]); n];

    #[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
    struct RingKey {
        states: Vec<usize>,
        hists: Vec<VecDeque<u64>>,
    }

    let mut state_to_idx: BTreeMap<RingKey, usize> = BTreeMap::new();
    state_to_idx.insert(
        RingKey {
            states: states.clone(),
            hists: hists.clone(),
        },
        0,
    );
    let mut transitions: Vec<(usize, Vec<u64>)> = Vec::new();

    loop {
        let mut cur = Vec::with_capacity(n);
        for (j, sp) in specs.iter().enumerate() {
            let (ns, ref em) = sp.transitions[states[j]];
            states[j] = ns;
            cur.push(width.normalize(em[0]));
        }
        let mut frame = Vec::with_capacity(2 * n);
        frame.extend_from_slice(&cur);
        for j in 0..n {
            let b = (j + 1) % n;
            let c = (j + 2) % n;
            let (_, ch_out) = combiner.eval(
                width, &hists[j], &hists[b], &hists[c], max_delay, cur[j], cur[b],
            );
            frame.push(ch_out);
        }
        if max_delay > 0 {
            for j in 0..n {
                hists[j].pop_front();
                hists[j].push_back(cur[j]);
            }
        }
        let next_key = RingKey {
            states: states.clone(),
            hists: hists.clone(),
        };
        if let Some(&existing) = state_to_idx.get(&next_key) {
            transitions.push((existing, frame));
            break;
        }
        if state_to_idx.len() >= DEFAULT_MAX_EXPORT_STATES {
            return Err(SpecExportError::StateSpaceTooLarge {
                estimated_states: (DEFAULT_MAX_EXPORT_STATES + 1) as u128,
                limit: DEFAULT_MAX_EXPORT_STATES,
            });
        }
        let idx = state_to_idx.len();
        state_to_idx.insert(next_key, idx);
        transitions.push((idx, frame));
    }

    Ok(FiniteStateSpec {
        width,
        channels: u16::try_from(2 * n).expect("channel count fits in u16"),
        num_states: transitions.len(),
        initial_state: 0,
        transitions,
        scope: EpsilonMachineScope::StationaryProcess,
    })
}

impl FiniteStateGenerator for T4EnvGenerator {
    fn name(&self) -> &str {
        match self {
            Self::Single(g) => g.name(),
            Self::Product(g) => g.name(),
            Self::ComposedTarget(st) => &st.label,
            Self::MultiComposedTarget(st) => &st.label,
            Self::SharedRingComposedTarget(st) => &st.label,
            Self::TwoStageSpatialCa(st) => &st.label,
            Self::SpatialCaLfsr(st) => &st.label,
        }
    }

    fn width(&self) -> Width {
        match self {
            Self::Single(g) => g.width(),
            Self::Product(g) => g.width(),
            Self::ComposedTarget(st) => st.width,
            Self::MultiComposedTarget(st) => st.width,
            Self::SharedRingComposedTarget(st) => st.width,
            Self::TwoStageSpatialCa(st) => st.width,
            Self::SpatialCaLfsr(st) => st.width,
        }
    }

    fn channels(&self) -> u16 {
        match self {
            Self::Single(g) => g.channels(),
            Self::Product(g) => g.channels(),
            Self::ComposedTarget(_) => 3,
            Self::MultiComposedTarget(st) => st.channels,
            Self::SharedRingComposedTarget(st) => {
                u16::try_from(st.drivers.len() * 2).expect("channel count fits in u16")
            }
            Self::TwoStageSpatialCa(st) => st.row.len() as u16,
            Self::SpatialCaLfsr(_) => 4,
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Single(g) => g.reset(),
            Self::Product(g) => g.reset(),
            Self::ComposedTarget(st) => {
                st.driver_0.reset();
                st.driver_1.reset();
                st.hist_0.clear();
                st.hist_0.resize(st.max_delay, 0);
                st.hist_1.clear();
                st.hist_1.resize(st.max_delay, 0);
                st.hist_w.clear();
                st.hist_w.resize(st.max_delay, 0);
            }
            Self::MultiComposedTarget(st) => {
                for inst in &mut st.instances {
                    inst.driver_0.reset();
                    if let Some(ref mut d1) = inst.driver_1 {
                        d1.reset();
                    }
                    inst.hist_0.clear();
                    inst.hist_0.resize(inst.max_delay, 0);
                    inst.hist_1.clear();
                    inst.hist_1.resize(inst.max_delay, 0);
                    inst.hist_w.clear();
                    inst.hist_w.resize(inst.max_delay, 0);
                }
            }
            Self::SharedRingComposedTarget(st) => {
                for drv in &mut st.drivers {
                    drv.reset();
                }
                for h in &mut st.hists {
                    h.clear();
                    h.resize(st.max_delay, 0);
                }
            }
            Self::TwoStageSpatialCa(st) => {
                st.row = st.init.clone();
                st.row_hist.clear();
                st.row_hist.resize(st.delay_lag, st.init.clone());
            }
            Self::SpatialCaLfsr(st) => {
                st.driver_0.reset();
                st.driver_1.reset();
                st.hist_0.clear();
                st.hist_0.resize(st.max_delay, 0);
                st.hist_1.clear();
                st.hist_1.resize(st.max_delay, 0);
                st.hist_w.clear();
                st.hist_w.resize(st.max_delay, 0);
            }
        }
    }

    fn next_clean_frame(&mut self, out: &mut [u64]) {
        match self {
            Self::Single(g) => g.next_clean_frame(out),
            Self::Product(g) => g.next_clean_frame(out),
            Self::TwoStageSpatialCa(st) => {
                out.copy_from_slice(&st.row);
                let next = step_two_stage_ca(
                    st.width,
                    &st.row,
                    &st.row_hist,
                    st.stage1_rule,
                    st.stage2_rule,
                    st.output_shift,
                    st.delay_lag,
                    st.outer_right_delay,
                );
                if st.delay_lag > 0 {
                    st.row_hist.pop_front();
                    st.row_hist.push_back(std::mem::replace(&mut st.row, next));
                } else {
                    st.row = next;
                }
            }
            Self::ComposedTarget(st) => {
                assert_eq!(out.len(), 3);
                let mut f0 = [0u64; 1];
                let mut f1 = [0u64; 1];
                st.driver_0.next_clean_frame(&mut f0);
                st.driver_1.next_clean_frame(&mut f1);
                let d0 = f0[0];
                let d1 = f1[0];
                let (w_now, ch2) = st.combiner.eval(
                    st.width,
                    &st.hist_0,
                    &st.hist_1,
                    &st.hist_w,
                    st.max_delay,
                    d0,
                    d1,
                );

                if st.max_delay > 0 {
                    st.hist_0.pop_front();
                    st.hist_0.push_back(d0);
                    st.hist_1.pop_front();
                    st.hist_1.push_back(d1);
                    st.hist_w.pop_front();
                    st.hist_w.push_back(w_now);
                }
                out[0] = d0;
                out[1] = d1;
                out[2] = ch2;
            }
            Self::SpatialCaLfsr(st) => {
                assert_eq!(out.len(), 4);
                let mut f0 = [0u64; 1];
                let mut f1 = [0u64; 1];
                st.driver_0.next_clean_frame(&mut f0);
                st.driver_1.next_clean_frame(&mut f1);
                let d0 = f0[0];
                let d1 = f1[0];
                let (w_now, ch2) = st.combiner.eval(
                    st.width,
                    &st.hist_0,
                    &st.hist_1,
                    &st.hist_w,
                    st.max_delay,
                    d0,
                    d1,
                );
                let (_, ch3) = st.combiner.eval(
                    st.width,
                    &st.hist_1,
                    &st.hist_0,
                    &st.hist_w,
                    st.max_delay,
                    d1,
                    d0,
                );
                if st.max_delay > 0 {
                    st.hist_0.pop_front();
                    st.hist_0.push_back(d0);
                    st.hist_1.pop_front();
                    st.hist_1.push_back(d1);
                    st.hist_w.pop_front();
                    st.hist_w.push_back(w_now);
                }
                out[0] = d0;
                out[1] = d1;
                out[2] = ch2;
                out[3] = ch3;
            }
            Self::MultiComposedTarget(st) => {
                assert_eq!(out.len(), usize::from(st.channels));
                let n_inst = st.instances.len();
                let mut drv_pos = 0usize;
                let out_base = usize::from(st.channels) - n_inst;
                for (j, inst) in st.instances.iter_mut().enumerate() {
                    let mut f0 = [0u64; 1];
                    inst.driver_0.next_clean_frame(&mut f0);
                    let d0 = f0[0];
                    out[drv_pos] = d0;
                    drv_pos += 1;
                    let d1 = if let Some(ref mut drv1) = inst.driver_1 {
                        let mut f1 = [0u64; 1];
                        drv1.next_clean_frame(&mut f1);
                        out[drv_pos] = f1[0];
                        drv_pos += 1;
                        f1[0]
                    } else {
                        0
                    };
                    let (w_now, ch_out) = inst.combiner.eval(
                        st.width,
                        &inst.hist_0,
                        &inst.hist_1,
                        &inst.hist_w,
                        inst.max_delay,
                        d0,
                        d1,
                    );
                    if inst.max_delay > 0 {
                        inst.hist_0.pop_front();
                        inst.hist_0.push_back(d0);
                        inst.hist_1.pop_front();
                        inst.hist_1.push_back(d1);
                        inst.hist_w.pop_front();
                        inst.hist_w.push_back(w_now);
                    }
                    out[out_base + j] = ch_out;
                }
            }
            Self::SharedRingComposedTarget(st) => {
                let n = st.drivers.len();
                assert_eq!(out.len(), 2 * n);
                for (j, drv) in st.drivers.iter_mut().enumerate() {
                    let mut f = [0u64; 1];
                    drv.next_clean_frame(&mut f);
                    out[j] = f[0];
                }
                for j in 0..n {
                    let b = (j + 1) % n;
                    let c = (j + 2) % n;
                    let (_, ch_out) = st.combiner.eval(
                        st.width,
                        &st.hists[j],
                        &st.hists[b],
                        &st.hists[c],
                        st.max_delay,
                        out[j],
                        out[b],
                    );
                    out[n + j] = ch_out;
                }
                if st.max_delay > 0 {
                    for (hist, &val) in st.hists.iter_mut().zip(out.iter()).take(n) {
                        hist.pop_front();
                        hist.push_back(val);
                    }
                }
            }
        }
    }

    fn to_finite_state_spec(&self) -> Result<FiniteStateSpec, SpecExportError> {
        match self {
            Self::Single(g) => g.to_finite_state_spec(),
            Self::Product(g) => g.to_finite_state_spec(),
            Self::ComposedTarget(st) => export_composed_spec(
                st.width,
                &st.driver_0,
                &st.driver_1,
                st.combiner,
                st.max_delay,
                false,
            ),
            Self::SpatialCaLfsr(st) => export_composed_spec(
                st.width,
                &st.driver_0,
                &st.driver_1,
                st.combiner,
                st.max_delay,
                true,
            ),
            Self::MultiComposedTarget(st) => {
                export_multi_composed_spec(st.width, st.channels, &st.instances)
            }
            Self::SharedRingComposedTarget(st) => {
                export_shared_ring_composed_spec(st.width, &st.drivers, st.combiner, st.max_delay)
            }
            Self::TwoStageSpatialCa(st) => export_two_stage_ca_spec(
                st.width,
                &st.init,
                st.stage1_rule,
                st.stage2_rule,
                st.output_shift,
                st.delay_lag,
                st.outer_right_delay,
            ),
        }
    }
}

impl T4GeneratorSpec {
    /// Derives primitive driver dependencies for the declared target output ports.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported generator topology, undeclared combiner
    /// input, invalid channel index, or undeclared target port.
    pub fn target_port_driver_dependencies(
        &self,
        target_ports: &[u16],
    ) -> Result<Vec<T4PortDriverDependency>, String> {
        fn combiner_channels(
            combiner: T4TargetCombiner,
            candidates: [Option<u16>; 2],
        ) -> Result<Vec<u16>, String> {
            let flags = combiner.driver_dependency_flags();
            let mut channels = Vec::with_capacity(2);
            for (uses_driver, candidate) in flags.into_iter().zip(candidates) {
                if uses_driver {
                    channels.push(candidate.ok_or_else(|| {
                        "combiner declares a driver dependency with no registered driver channel"
                            .to_owned()
                    })?);
                }
            }
            Ok(channels)
        }

        let mut registered = Vec::new();
        match self {
            Self::ComposedTarget { combiner, .. } => registered.push(T4PortDriverDependency {
                target_port: 2,
                driver_channels: combiner_channels(*combiner, [Some(0), Some(1)])?,
            }),
            Self::MultiComposedTarget { instances } => {
                let driver_count = instances.iter().try_fold(0_u16, |count, instance| {
                    count
                        .checked_add(1)
                        .and_then(|next| next.checked_add(u16::from(instance.driver_1.is_some())))
                        .ok_or_else(|| {
                            "multi-composed driver channel count overflows u16".to_owned()
                        })
                })?;
                let mut driver_channel = 0_u16;
                for (instance_index, instance) in instances.iter().enumerate() {
                    let driver_0 = driver_channel;
                    driver_channel = driver_channel
                        .checked_add(1)
                        .ok_or_else(|| "multi-composed driver channel overflow".to_owned())?;
                    let driver_1 = if instance.driver_1.is_some() {
                        let channel = driver_channel;
                        driver_channel = driver_channel
                            .checked_add(1)
                            .ok_or_else(|| "multi-composed driver channel overflow".to_owned())?;
                        Some(channel)
                    } else {
                        None
                    };
                    let target_port = driver_count
                        .checked_add(
                            u16::try_from(instance_index)
                                .map_err(|_| "multi-composed instance count overflows u16")?,
                        )
                        .ok_or_else(|| {
                            "multi-composed target port count overflows u16".to_owned()
                        })?;
                    registered.push(T4PortDriverDependency {
                        target_port,
                        driver_channels: combiner_channels(
                            instance.combiner,
                            [Some(driver_0), driver_1],
                        )?,
                    });
                }
            }
            Self::SharedRingComposedTarget { drivers, combiner } => {
                let driver_count =
                    u16::try_from(drivers.len()).map_err(|_| "shared-ring count overflows u16")?;
                if driver_count < 2 {
                    return Err("shared-ring target requires at least two drivers".to_owned());
                }
                for target_index in 0..driver_count {
                    let next = (target_index + 1) % driver_count;
                    registered.push(T4PortDriverDependency {
                        target_port: driver_count + target_index,
                        driver_channels: combiner_channels(
                            *combiner,
                            [Some(target_index), Some(next)],
                        )?,
                    });
                }
            }
            _ => {
                return Err(
                    "generator topology lacks registered target driver dependency metadata"
                        .to_owned(),
                );
            }
        }

        target_ports
            .iter()
            .map(|&target_port| {
                registered
                    .iter()
                    .find(|dependency| dependency.target_port == target_port)
                    .cloned()
                    .ok_or_else(|| {
                        format!("target port {target_port} has no registered driver dependency")
                    })
            })
            .collect()
    }

    /// Builds a validated [`T4EnvGenerator`] at symbol bit-width `width`.
    ///
    /// # Errors
    ///
    /// Returns [`GeneratorError`] if any underlying generator config is invalid.
    pub fn build(&self, width: Width) -> Result<T4EnvGenerator, GeneratorError> {
        match self {
            Self::Single(cfg) => Ok(T4EnvGenerator::Single(Box::new(cfg.build(width)?))),
            Self::Product(cfgs) => {
                let mut gens = Vec::with_capacity(cfgs.len());
                for c in cfgs {
                    gens.push(c.build(width)?);
                }
                Ok(T4EnvGenerator::Product(MultiChannelProductGenerator::new(
                    gens,
                )?))
            }
            Self::ComposedTarget {
                driver_0,
                driver_1,
                combiner,
            } => {
                let g0 = driver_0.build(width)?;
                let g1 = driver_1.build(width)?;
                if g0.channels() != 1 || g1.channels() != 1 {
                    return Err(GeneratorError::InvalidChannelComposition);
                }
                let max_delay = combiner.max_delay();
                let label = format!("T4Composed({}+{})", g0.name(), g1.name());
                Ok(T4EnvGenerator::ComposedTarget(Box::new(
                    ComposedTargetState {
                        label,
                        width,
                        driver_0: g0,
                        driver_1: g1,
                        combiner: *combiner,
                        max_delay,
                        hist_0: VecDeque::from(vec![0u64; max_delay]),
                        hist_1: VecDeque::from(vec![0u64; max_delay]),
                        hist_w: VecDeque::from(vec![0u64; max_delay]),
                    },
                )))
            }
            Self::MultiComposedTarget { instances } => {
                let mut runtimes = Vec::with_capacity(instances.len());
                let mut total_channels: u16 = 0;
                for spec in instances {
                    let g0 = spec.driver_0.build(width)?;
                    if g0.channels() != 1 {
                        return Err(GeneratorError::InvalidChannelComposition);
                    }
                    total_channels = total_channels.saturating_add(1);
                    let g1 = match &spec.driver_1 {
                        Some(d1) => {
                            let built = d1.build(width)?;
                            if built.channels() != 1 {
                                return Err(GeneratorError::InvalidChannelComposition);
                            }
                            total_channels = total_channels.saturating_add(1);
                            Some(built)
                        }
                        None => None,
                    };
                    total_channels = total_channels.saturating_add(1);
                    let max_delay = spec.combiner.max_delay();
                    runtimes.push(ComposedInstanceRuntime {
                        driver_0: g0,
                        driver_1: g1,
                        combiner: spec.combiner,
                        max_delay,
                        hist_0: VecDeque::from(vec![0u64; max_delay]),
                        hist_1: VecDeque::from(vec![0u64; max_delay]),
                        hist_w: VecDeque::from(vec![0u64; max_delay]),
                    });
                }
                Ok(T4EnvGenerator::MultiComposedTarget(Box::new(
                    MultiComposedTargetState {
                        label: format!("T4MultiComposed(n={})", instances.len()),
                        width,
                        channels: total_channels,
                        instances: runtimes,
                    },
                )))
            }
            Self::SharedRingComposedTarget { drivers, combiner } => {
                if drivers.len() < 2 {
                    return Err(GeneratorError::InvalidChannelComposition);
                }
                let mut built = Vec::with_capacity(drivers.len());
                for cfg in drivers {
                    let g = cfg.build(width)?;
                    if g.channels() != 1 {
                        return Err(GeneratorError::InvalidChannelComposition);
                    }
                    built.push(g);
                }
                let max_delay = combiner.max_delay();
                let n = built.len();
                Ok(T4EnvGenerator::SharedRingComposedTarget(Box::new(
                    SharedRingComposedState {
                        label: format!("T4SharedRingComposed(n={n})"),
                        width,
                        drivers: built,
                        hists: vec![VecDeque::from(vec![0u64; max_delay]); n],
                        combiner: *combiner,
                        max_delay,
                    },
                )))
            }
            Self::TwoStageSpatialCa {
                init,
                stage1_rule,
                stage2_rule,
                output_shift,
                delay_lag,
                outer_right_delay,
            } => {
                let channels = init.len();
                if channels < 3 || channels > usize::from(u16::MAX) {
                    return Err(GeneratorError::InvalidCaChannels { channels });
                }
                if (matches!(stage1_rule, SpatialCaRule::Elementary { .. })
                    || matches!(stage2_rule, SpatialCaRule::Elementary { .. }))
                    && width.bits() != 1
                {
                    return Err(GeneratorError::InvalidCaRuleForWidth {
                        width_bits: width.bits(),
                    });
                }
                let norm_init: Vec<u64> = init.iter().map(|&x| width.normalize(x)).collect();
                Ok(T4EnvGenerator::TwoStageSpatialCa(Box::new(
                    TwoStageSpatialCaState {
                        label: format!(
                            "T4TwoStageSpatialCA(K={channels},shift={},lag={delay_lag})",
                            output_shift % channels
                        ),
                        width,
                        init: norm_init.clone(),
                        row: norm_init.clone(),
                        row_hist: VecDeque::from(vec![norm_init; *delay_lag]),
                        stage1_rule: stage1_rule.normalized(width),
                        stage2_rule: stage2_rule.normalized(width),
                        output_shift: *output_shift % channels,
                        delay_lag: *delay_lag,
                        outer_right_delay: *outer_right_delay,
                    },
                )))
            }
            Self::SpatialCaLfsr {
                driver_0,
                driver_1,
                lag_a,
                lag_b,
            } => {
                let g0 = driver_0.build(width)?;
                let g1 = driver_1.build(width)?;
                if g0.channels() != 1 || g1.channels() != 1 {
                    return Err(GeneratorError::InvalidChannelComposition);
                }
                let combiner = T4TargetCombiner::CaMulEqz {
                    lag_a: *lag_a,
                    lag_b: *lag_b,
                };
                let max_delay = combiner.max_delay();
                let label = format!("T4SpatialCaLfsr({}+{})", g0.name(), g1.name());
                Ok(T4EnvGenerator::SpatialCaLfsr(Box::new(
                    ComposedTargetState {
                        label,
                        width,
                        driver_0: g0,
                        driver_1: g1,
                        combiner,
                        max_delay,
                        hist_0: VecDeque::from(vec![0u64; max_delay]),
                        hist_1: VecDeque::from(vec![0u64; max_delay]),
                        hist_w: VecDeque::from(vec![0u64; max_delay]),
                    },
                )))
            }
        }
    }
}
