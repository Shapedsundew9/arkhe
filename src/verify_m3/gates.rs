//! Unified single-bank & multi-bank gate evaluation and parallel seed-range orchestration.

use super::*;

// ---------------------------------------------------------------------------
// Unified single-bank & multi-bank execution with trajectory sharing
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub(super) struct SettleGroupDesc {
    pub(super) task_idx: usize,
    pub(super) wire_delay: WireDelayMode,
    pub(super) epsilon: f64,
    pub(super) split_code_tax: bool,
    pub(super) need_baseline: bool,
    pub(super) prefix_group_idx: Option<usize>,
}

#[derive(Clone, Copy)]
pub(super) struct InjJobDesc {
    pub(super) settle_group_idx: usize,
    pub(super) task_idx: usize,
    pub(super) wire_delay: WireDelayMode,
    pub(super) epsilon: f64,
    pub(super) injection_mode: InjectionMode,
    pub(super) detour_class: DetourClass,
}

pub(super) fn build_settle_groups_and_jobs(
    tasks: &[TaskSpec],
) -> (
    Vec<SettleGroupDesc>,
    Vec<InjJobDesc>,
    Vec<InjJobDesc>,
    Vec<InjJobDesc>,
) {
    let mut groups = Vec::new();
    let mut vle_jobs = Vec::new();
    let mut base_jobs = Vec::new();
    let mut split_false_jobs = Vec::new();
    let ablate_classes = [
        DetourClass::D1AddZero,
        DetourClass::D2OneFire,
        DetourClass::D3MulZero,
        DetourClass::D4MulOne,
        DetourClass::D5CancelSub,
        DetourClass::D6Involution,
        DetourClass::D7bAgreementGate,
    ];
    let split_ablate_classes = [
        DetourClass::D0Dead,
        DetourClass::D1AddZero,
        DetourClass::D4MulOne,
        DetourClass::D5CancelSub,
        DetourClass::D7bAgreementGate,
    ];

    for (ti, task) in tasks.iter().enumerate() {
        let mut clean_comb_group_idx = None;
        for &eps in &[0.0, 0.05] {
            let group_idx = groups.len();
            let need_baseline = eps == 0.0;
            let prefix_group_idx = if eps > 0.0 {
                clean_comb_group_idx
            } else {
                clean_comb_group_idx = Some(group_idx);
                None
            };
            groups.push(SettleGroupDesc {
                task_idx: ti,
                wire_delay: WireDelayMode::Combinational,
                epsilon: eps,
                split_code_tax: true,
                need_baseline,
                prefix_group_idx,
            });
            for &inj_mode in &[InjectionMode::Established, InjectionMode::Juvenile] {
                for &class in &DetourClass::ALL {
                    vle_jobs.push(InjJobDesc {
                        settle_group_idx: group_idx,
                        task_idx: ti,
                        wire_delay: WireDelayMode::Combinational,
                        epsilon: eps,
                        injection_mode: inj_mode,
                        detour_class: class,
                    });
                }
            }
            if need_baseline {
                for &class in &ablate_classes {
                    base_jobs.push(InjJobDesc {
                        settle_group_idx: group_idx,
                        task_idx: ti,
                        wire_delay: WireDelayMode::Combinational,
                        epsilon: 0.0,
                        injection_mode: InjectionMode::Established,
                        detour_class: class,
                    });
                }
                if task.split_tax_ablate_inj {
                    let sf_group_idx = groups.len();
                    groups.push(SettleGroupDesc {
                        task_idx: ti,
                        wire_delay: WireDelayMode::Combinational,
                        epsilon: 0.0,
                        split_code_tax: false,
                        need_baseline: false,
                        prefix_group_idx: None,
                    });
                    for &inj_mode in &[InjectionMode::Established, InjectionMode::Juvenile] {
                        for &class in &split_ablate_classes {
                            split_false_jobs.push(InjJobDesc {
                                settle_group_idx: sf_group_idx,
                                task_idx: ti,
                                wire_delay: WireDelayMode::Combinational,
                                epsilon: 0.0,
                                injection_mode: inj_mode,
                                detour_class: class,
                            });
                        }
                    }
                }
            }
        }
        if task.tph_cfg.is_some() {
            let group_idx = groups.len();
            groups.push(SettleGroupDesc {
                task_idx: ti,
                wire_delay: WireDelayMode::TicksPerHop,
                epsilon: 0.0,
                split_code_tax: true,
                need_baseline: false,
                prefix_group_idx: None,
            });
            let classes: &[DetourClass] = if task.is_autonomous_t1 {
                &DetourClass::ALL
            } else {
                &[DetourClass::D0Dead, DetourClass::D7aFakeComparator]
            };
            for &inj_mode in &[InjectionMode::Established, InjectionMode::Juvenile] {
                for &class in classes {
                    vle_jobs.push(InjJobDesc {
                        settle_group_idx: group_idx,
                        task_idx: ti,
                        wire_delay: WireDelayMode::TicksPerHop,
                        epsilon: 0.0,
                        injection_mode: inj_mode,
                        detour_class: class,
                    });
                }
            }
        }
    }
    (groups, vle_jobs, base_jobs, split_false_jobs)
}

pub(super) struct SeedAllGatesRaw {
    pub(super) g31: GateTally,
    pub(super) g31_max_mdl_err: f64,
    pub(super) g32: GateTally,
    pub(super) g32_max_excise_dt: Option<u64>,
    pub(super) g32_raw_detour_passed: usize,
    pub(super) g32_raw_detour_total: usize,
    pub(super) g33: GateTally,
    pub(super) g33_max_excise_dt: Option<u64>,
    pub(super) g33_raw_detour_passed: usize,
    pub(super) g33_raw_detour_total: usize,
    pub(super) g34: GateTally,
    pub(super) g35a: GateTally,
    pub(super) g35b: GateTally,
    pub(super) g35b_min_analytical_split_tax_bits: f64,
    pub(super) spont_clean_splits_true: Vec<usize>,
    pub(super) spont_clean_splits_false: Vec<usize>,
    pub(super) spont_noisy_splits_true: usize,
    pub(super) spont_noisy_splits_false: usize,
    pub(super) spont_all_splits_true: usize,
    pub(super) spont_all_splits_false: usize,
    pub(super) inj_paired_count: usize,
    pub(super) inj_excised_tax_true: usize,
    pub(super) inj_excised_tax_false: usize,
}

pub(super) struct BankAggRaw {
    pub(super) seed_offset: u32,
    pub(super) seeds_tested: u32,
    pub(super) g31: GateTally,
    pub(super) g31_max_mdl_err: f64,
    pub(super) g32: GateTally,
    pub(super) g32_max_excise_dt: Option<u64>,
    pub(super) g32_raw_detour_passed: usize,
    pub(super) g32_raw_detour_total: usize,
    pub(super) g33: GateTally,
    pub(super) g33_max_excise_dt: Option<u64>,
    pub(super) g33_raw_detour_passed: usize,
    pub(super) g33_raw_detour_total: usize,
    pub(super) g34: GateTally,
    pub(super) g35a: GateTally,
    pub(super) g35b: GateTally,
    pub(super) g35b_min_analytical_split_tax_bits: f64,
    pub(super) spont_clean_splits_true: Vec<usize>,
    pub(super) spont_clean_splits_false: Vec<usize>,
    pub(super) spont_noisy_splits_true: usize,
    pub(super) spont_noisy_splits_false: usize,
    pub(super) spont_all_splits_true: usize,
    pub(super) spont_all_splits_false: usize,
    pub(super) inj_paired_count: usize,
    pub(super) inj_excised_tax_true: usize,
    pub(super) inj_excised_tax_false: usize,
}

#[derive(Clone, Debug)]
pub(super) struct TrajectoryDetourObservation<'a> {
    pub(super) settle_group_idx: usize,
    pub(super) detour_class: DetourClass,
    pub(super) functional_ok: bool,
    pub(super) excise_dt: Option<u64>,
    pub(super) post_excision_kt_excess: f64,
    pub(super) post_excision_paired_kt_diff: f64,
    pub(super) cliff: &'a CliffCountersSummary,
    pub(super) detail: Option<String>,
}

#[derive(Default)]
pub(super) struct TrajectoryUnitAccum {
    pub(super) raw_passed: usize,
    pub(super) raw_total: usize,
    pub(super) cliff: CliffCountersSummary,
    pub(super) failing_details: Vec<String>,
    pub(super) excise_dts: Vec<f64>,
    pub(super) max_post_exc_kt_excess: Option<f64>,
    pub(super) max_paired_kt_diff: Option<f64>,
}

pub(super) fn evaluate_vle_detour_outcome(
    job: &InjJobDesc,
    out: &InjCaseResult,
    w_obs: u64,
) -> (bool, Option<String>) {
    match job.injection_mode {
        InjectionMode::Established => {
            let pred_ok = if job.epsilon == 0.0 {
                out.post_excision_clean_mismatches == 0
                    && out.post_excision_paired_kt_diff <= G32_CLEAN_EXCESS_MAX
                    && out.post_excision_kt_excess <= G32_CLEAN_RAW_KT_MAX
            } else {
                out.post_excision_paired_kt_diff <= G32_NOISY_KT_DIFF_MAX
            };
            let ok = out.settled
                && out.excised_within_w_obs
                && !out.collapsed
                && out.primary_restored
                && out.comparator_preserved
                && pred_ok;
            let detail = (!ok).then(|| {
                out.detail.clone().unwrap_or_else(|| {
                    format!(
                        "dt={:?} (limit={w_obs}), clean_mis={}, clean_kt={:.5}, paired_diff={:.5}",
                        out.excise_dt,
                        out.post_excision_clean_mismatches,
                        out.post_excision_kt_excess,
                        out.post_excision_paired_kt_diff
                    )
                })
            });
            (ok, detail)
        }
        InjectionMode::Juvenile => {
            let transient_ok = if job.epsilon == 0.0 {
                if job.detour_class == DetourClass::D2OneFire {
                    out.post_inj_clean_mismatches <= 1
                        && out.post_excision_clean_mismatches == 0
                        && out.post_inj_kt_excess <= G33_D2_TRANSIENT_KT_EXCESS_MAX
                        && out.post_inj_paired_kt_diff <= G33_D2_PAIRED_KT_DIFF_MAX
                } else {
                    out.post_inj_clean_mismatches == 0
                }
            } else {
                true
            };
            let ok = out.settled
                && out.excised_within_3w_obs
                && !out.collapsed
                && out.primary_restored
                && out.comparator_preserved
                && transient_ok;
            let detail = (!ok).then(|| {
                out.detail.clone().unwrap_or_else(|| {
                    format!(
                        "dt={:?} (limit={}), post_inj_mis={}, post_inj_kt={:.5}, post_inj_paired={:.5}",
                        out.excise_dt,
                        3 * w_obs,
                        out.post_inj_clean_mismatches,
                        out.post_inj_kt_excess,
                        out.post_inj_paired_kt_diff
                    )
                })
            });
            (ok, detail)
        }
    }
}

pub(super) fn record_injection_trajectory_units<'a, F, R>(
    gate_label: &str,
    seed: u32,
    num_groups: usize,
    observations: impl IntoIterator<Item = TrajectoryDetourObservation<'a>>,
    label_for_group: F,
    regime_for_group: R,
    tally: &mut GateTally,
) -> (Option<u64>, usize, usize)
where
    F: Fn(usize) -> String,
    R: Fn(usize) -> GateRegime,
{
    let fallback_excise_dt =
        (3 * observation_horizon(&EconomyConfig::default(), &GrowthConfig::default())) as f64;
    let mut units: Vec<Option<TrajectoryUnitAccum>> = (0..num_groups).map(|_| None).collect();
    let mut max_dt: Option<u64> = None;
    for obs in observations {
        if let Some(dt) = obs.excise_dt {
            max_dt = Some(max_dt.map_or(dt, |m| m.max(dt)));
        }
        let acc = units[obs.settle_group_idx].get_or_insert_with(TrajectoryUnitAccum::default);
        acc.cliff.accumulate(obs.cliff);
        if let Some(dt) = obs.excise_dt {
            acc.excise_dts.push(dt as f64);
        }
        if obs.post_excision_kt_excess.is_finite() {
            acc.max_post_exc_kt_excess = Some(
                acc.max_post_exc_kt_excess
                    .map_or(obs.post_excision_kt_excess, |m| {
                        m.max(obs.post_excision_kt_excess)
                    }),
            );
        }
        if obs.post_excision_paired_kt_diff.is_finite() {
            acc.max_paired_kt_diff = Some(
                acc.max_paired_kt_diff
                    .map_or(obs.post_excision_paired_kt_diff, |m| {
                        m.max(obs.post_excision_paired_kt_diff)
                    }),
            );
        }
        acc.raw_total += 1;
        if classify_case_outcome(obs.functional_ok, obs.cliff) == CaseOutcome::Passed {
            acc.raw_passed += 1;
        }
        if !obs.functional_ok {
            let reason = obs.detail.unwrap_or_else(|| "failed".to_owned());
            acc.failing_details
                .push(format!("{}: {}", obs.detour_class, reason));
        }
    }

    let mut raw_passed = 0usize;
    let mut raw_total = 0usize;
    for (group_idx, unit_opt) in units.into_iter().enumerate() {
        let Some(unit) = unit_opt else {
            continue;
        };
        raw_passed += unit.raw_passed;
        raw_total += unit.raw_total;
        let unit_ok = unit.failing_details.is_empty();
        let detail = (!unit_ok).then(|| {
            format!(
                "failed_detours={}/{}: {}",
                unit.failing_details.len(),
                unit.raw_total,
                unit.failing_details.join("; ")
            )
        });
        let task_name = format!("{gate_label}:{}", label_for_group(group_idx));
        let regime = regime_for_group(group_idx);
        let unit_label = format!("{task_name}:seed={seed}");
        tally.record_with_regime(unit_label, regime, unit_ok, &unit.cliff, detail);
        if unit.excise_dts.is_empty() {
            tally.record_dt_samples(&task_name, &[fallback_excise_dt]);
        } else {
            tally.record_dt_samples(&task_name, &unit.excise_dts);
        }
        if let Some(v) = unit.max_post_exc_kt_excess {
            tally.record_tail_max(&task_name, "max_post_exc_kt_excess", v);
        }
        if let Some(v) = unit.max_paired_kt_diff {
            tally.record_tail_max(&task_name, "max_paired_kt_diff", v);
        }
    }
    (max_dt, raw_passed, raw_total)
}

pub(super) fn format_excise_raw_summary(
    max_dt: Option<u64>,
    raw_passed: usize,
    raw_total: usize,
) -> String {
    match max_dt {
        Some(dt) => format!("max_excise_dt={dt} ticks; raw_detours={raw_passed}/{raw_total}"),
        None => format!("max_excise_dt=None; raw_detours={raw_passed}/{raw_total}"),
    }
}

pub(super) const fn g35b_solvability_ok(epsilon: f64, res: &SpontCaseResult) -> bool {
    epsilon > 0.0 || res.clean_locked_8000
}

pub(super) fn g35b_analytical_tax_ok(res: &SpontCaseResult) -> bool {
    res.analytical_split_tax_delta.is_none_or(|delta| {
        delta >= G35B_MIN_SPLIT_TAX_BITS * (res.final_split_count.max(1) as f64)
    })
}

pub(super) fn clean_spont_spec_labels(spont_specs: &[SpontaneousSpec]) -> Vec<String> {
    spont_specs
        .iter()
        .filter(|s| s.epsilon == 0.0)
        .map(|s| format!("{}({:?})", s.label, s.wire_delay))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_g35b_split_discipline(
    clean_labels: &[String],
    clean_true: &[usize],
    clean_false: &[usize],
    noisy_true: usize,
    noisy_false: usize,
    all_true: usize,
    all_false: usize,
    inj_paired: usize,
    inj_exc_true: usize,
    inj_exc_false: usize,
) -> Vec<String> {
    let mut errs = Vec::new();
    for (ci, label) in clean_labels.iter().enumerate() {
        if clean_true[ci] > clean_false[ci] {
            errs.push(format!(
                "G3.5b clean Split count regression on {label}: tax_true={} > tax_false={}",
                clean_true[ci], clean_false[ci]
            ));
        }
    }
    if noisy_true > noisy_false {
        errs.push(format!(
            "G3.5b pooled noisy Split count regression: tax_true={noisy_true} > tax_false={noisy_false}"
        ));
    }
    if all_true > all_false {
        errs.push(format!(
            "G3.5b pooled overall Split count regression: tax_true={all_true} > tax_false={all_false}"
        ));
    }
    if inj_paired > 0 && inj_exc_true < inj_exc_false {
        errs.push(format!(
            "G3.5b paired injection Split-tax excision regression: tax_true={inj_exc_true}/{inj_paired} < tax_false={inj_exc_false}/{inj_paired}"
        ));
    }
    errs
}

/// The task and regime labels of a settle group.
fn group_labels(g: &SettleGroupDesc, tasks: &[TaskSpec]) -> (String, &'static str) {
    let task = &tasks[g.task_idx];
    let label = format!("{}({:?},eps={:.2})", task.label, g.wire_delay, g.epsilon);
    let regime = if g.epsilon > 0.0 { "Noisy" } else { "Clean" };
    (label, regime)
}

pub(super) fn evaluate_seed_range_parallel(
    seed_offset: u32,
    total_seeds: u32,
) -> Vec<SeedAllGatesRaw> {
    const SEED_CHUNK_SIZE: usize = 20;

    let n_seeds = total_seeds.max(1) as usize;
    let tasks = injection_task_panel();
    let spont_specs = spontaneous_panel();
    let clean_spec_count = spont_specs.iter().filter(|s| s.epsilon == 0.0).count();
    let (settle_groups, vle_jobs, base_jobs, split_false_jobs) =
        build_settle_groups_and_jobs(&tasks);

    let max_threads = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1)
        .max(1);

    // Precompute certified exact-synthesis minima once per unique `(gen_cfg, width, wire_delay)` in parallel.
    let mut n_min_cache: BTreeMap<(String, u8, u8), usize> = BTreeMap::new();
    let mut unique_specs: Vec<&SpontaneousSpec> = Vec::new();
    let mut spec_to_unique = Vec::with_capacity(spont_specs.len());
    for spec in &spont_specs {
        let key = (
            format!("{:?}", spec.gen_cfg),
            spec.width.bits(),
            u8::from(spec.wire_delay == WireDelayMode::TicksPerHop),
        );
        let u_idx = if let Some(&cached) = n_min_cache.get(&key) {
            cached
        } else {
            let next = unique_specs.len();
            unique_specs.push(spec);
            n_min_cache.insert(key, next);
            next
        };
        spec_to_unique.push(u_idx);
    }
    let unique_slots: Vec<Mutex<Option<Option<usize>>>> =
        (0..unique_specs.len()).map(|_| Mutex::new(None)).collect();
    let next_nmin = AtomicUsize::new(0);
    std::thread::scope(|s| {
        let t_count = max_threads.min(unique_specs.len()).max(1);
        for _ in 0..t_count {
            let next_ref = &next_nmin;
            let unique_ref = &unique_specs;
            let slots_ref = &unique_slots;
            s.spawn(move || {
                loop {
                    let i = next_ref.fetch_add(1, Ordering::Relaxed);
                    if i >= unique_ref.len() {
                        break;
                    }
                    let val = compute_certified_n_min(unique_ref[i]);
                    *slots_ref[i].lock().expect("nmin lock") = Some(val);
                }
            });
        }
    });
    let unique_n_mins: Vec<Option<usize>> = unique_slots
        .into_iter()
        .map(|m| m.into_inner().expect("nmin lock").expect("nmin computed"))
        .collect();
    let spont_n_mins: Vec<Option<usize>> = spec_to_unique
        .into_iter()
        .map(|u| unique_n_mins[u])
        .collect();

    // Analytical G3.5(b) Split pricing check on canonical Split-bearing circuit (`T1_PeriodicMotif`).
    let mut canonical_split_circ = Circuit::new(Width::BITS_1, 1, 1, WireDelayMode::Combinational);
    build_autonomous_ring(&mut canonical_split_circ, 3, &[0, 1, 1], 0);
    let canonical_split_tax = verify_analytical_split_pricing_theorem(&canonical_split_circ)
        .filter(|&bits| bits >= G35B_MIN_SPLIT_TAX_BITS)
        .unwrap_or(0.0);

    let w_obs = observation_horizon(&EconomyConfig::default(), &GrowthConfig::default()) as u64;

    let mut all_results = Vec::with_capacity(n_seeds);

    for chunk_start in (0..n_seeds).step_by(SEED_CHUNK_SIZE) {
        let chunk_len = (n_seeds - chunk_start).min(SEED_CHUNK_SIZE);
        let chunk_offset = seed_offset.saturating_add(chunk_start as u32);

        // Stage 1a: Settle ONCE per clean / TPH / split-false `(seed, task, wire_delay, split_code_tax)`.
        // Reuse for `BaselineD1b1` via `set_excision_mode` iff no pre-injection pruning occurred;
        // otherwise settle separately in `BaselineD1b1` so trajectories stay 100% bit-identical.
        let mut prefix_items = Vec::new();
        let mut suffix_items = Vec::new();
        for si in 0..chunk_len {
            for (gi, g) in settle_groups.iter().enumerate() {
                if g.prefix_group_idx.is_some() {
                    suffix_items.push((si, gi));
                } else {
                    prefix_items.push((si, gi));
                }
            }
        }
        let vle_snap_slots: Vec<Vec<Mutex<Option<Arc<SettledSnapshot>>>>> = (0..chunk_len)
            .map(|_| (0..settle_groups.len()).map(|_| Mutex::new(None)).collect())
            .collect();
        let base_snap_slots: Vec<Vec<Mutex<Option<Arc<SettledSnapshot>>>>> = (0..chunk_len)
            .map(|_| (0..settle_groups.len()).map(|_| Mutex::new(None)).collect())
            .collect();

        let next_prefix = AtomicUsize::new(0);
        let prefix_threads = max_threads.min(prefix_items.len()).max(1);
        std::thread::scope(|s| {
            for _ in 0..prefix_threads {
                let next_ref = &next_prefix;
                let items_ref = &prefix_items;
                let tasks_ref = &tasks;
                let groups_ref = &settle_groups;
                let vle_ref = &vle_snap_slots;
                let base_ref = &base_snap_slots;
                s.spawn(move || {
                    loop {
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        if idx >= items_ref.len() {
                            break;
                        }
                        let (seed_idx, group_idx) = items_ref[idx];
                        let g = &groups_ref[group_idx];
                        let seed = u64::from(chunk_offset.saturating_add(seed_idx as u32));
                        let vle_snap = settle_injection_snapshot(
                            &tasks_ref[g.task_idx],
                            g.wire_delay,
                            g.epsilon,
                            ExcisionMode::VerifiedLocalExcision,
                            g.split_code_tax,
                            seed,
                        );
                        if g.need_baseline {
                            let can_reuse = vle_snap.settled
                                && vle_snap.learner.starvation_prune_events() == 0
                                && vle_snap.learner.idle_prune_events() == 0
                                && vle_snap.learner.local_excision_events() == 0;
                            let base_snap = if can_reuse {
                                let mut cloned = vle_snap.clone();
                                cloned.learner.set_excision_mode(ExcisionMode::BaselineD1b1);
                                cloned
                            } else {
                                settle_injection_snapshot(
                                    &tasks_ref[g.task_idx],
                                    g.wire_delay,
                                    g.epsilon,
                                    ExcisionMode::BaselineD1b1,
                                    g.split_code_tax,
                                    seed,
                                )
                            };
                            *base_ref[seed_idx][group_idx].lock().expect("base snap") =
                                Some(Arc::new(base_snap));
                        }
                        *vle_ref[seed_idx][group_idx].lock().expect("vle snap") =
                            Some(Arc::new(vle_snap));
                    }
                });
            }
        });

        // Stage 1b: Extend settled Comb eps=0.0 `t_lock` snapshots to Comb eps=0.05 (bit-identical).
        let next_suffix = AtomicUsize::new(0);
        let suffix_threads = max_threads.min(suffix_items.len()).max(1);
        std::thread::scope(|s| {
            for _ in 0..suffix_threads {
                let next_ref = &next_suffix;
                let items_ref = &suffix_items;
                let tasks_ref = &tasks;
                let groups_ref = &settle_groups;
                let vle_ref = &vle_snap_slots;
                s.spawn(move || {
                    loop {
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        if idx >= items_ref.len() {
                            break;
                        }
                        let (seed_idx, group_idx) = items_ref[idx];
                        let g = &groups_ref[group_idx];
                        let prefix_idx = g.prefix_group_idx.expect("prefix group index");
                        let seed = u64::from(chunk_offset.saturating_add(seed_idx as u32));
                        let clean_arc = {
                            let guard = vle_ref[seed_idx][prefix_idx].lock().expect("clean lock");
                            guard.as_ref().expect("clean settled").clone()
                        };
                        let noisy_snap = settle_noisy_from_clean_prefix(
                            &clean_arc,
                            &tasks_ref[g.task_idx],
                            g.epsilon,
                            seed,
                        );
                        *vle_ref[seed_idx][group_idx].lock().expect("noisy lock") =
                            Some(Arc::new(noisy_snap));
                    }
                });
            }
        });

        let vle_snaps: Vec<Vec<Arc<SettledSnapshot>>> = vle_snap_slots
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|m| m.into_inner().expect("vle lock").expect("vle snap"))
                    .collect()
            })
            .collect();
        let base_snaps: Vec<Vec<Option<Arc<SettledSnapshot>>>> = base_snap_slots
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|m| m.into_inner().expect("base lock"))
                    .collect()
            })
            .collect();

        // Stage 2: Fan out all detour runs from cloned settled snapshots + G3.1 + spontaneous runs.
        #[derive(Clone, Copy)]
        enum WorkItem {
            G31 {
                seed_idx: usize,
            },
            VleInj {
                seed_idx: usize,
                job_idx: usize,
            },
            BaseInj {
                seed_idx: usize,
                job_idx: usize,
            },
            SplitFalseInj {
                seed_idx: usize,
                job_idx: usize,
            },
            Spont {
                seed_idx: usize,
                spec_idx: usize,
                tax_idx: usize,
            },
        }

        let mut work_items = Vec::new();
        for seed_idx in 0..chunk_len {
            work_items.push(WorkItem::G31 { seed_idx });
            for job_idx in 0..vle_jobs.len() {
                work_items.push(WorkItem::VleInj { seed_idx, job_idx });
            }
            for job_idx in 0..base_jobs.len() {
                work_items.push(WorkItem::BaseInj { seed_idx, job_idx });
            }
            for job_idx in 0..split_false_jobs.len() {
                work_items.push(WorkItem::SplitFalseInj { seed_idx, job_idx });
            }
            for spec_idx in 0..spont_specs.len() {
                for tax_idx in 0..2 {
                    work_items.push(WorkItem::Spont {
                        seed_idx,
                        spec_idx,
                        tax_idx,
                    });
                }
            }
        }

        let g31_slots: Vec<Mutex<Option<G31SeedResult>>> =
            (0..chunk_len).map(|_| Mutex::new(None)).collect();
        let vle_slots: Vec<Vec<Mutex<Option<InjCaseResult>>>> = (0..chunk_len)
            .map(|_| (0..vle_jobs.len()).map(|_| Mutex::new(None)).collect())
            .collect();
        let base_slots: Vec<Vec<Mutex<Option<InjCaseResult>>>> = (0..chunk_len)
            .map(|_| (0..base_jobs.len()).map(|_| Mutex::new(None)).collect())
            .collect();
        let sf_slots: Vec<Vec<Mutex<Option<InjCaseResult>>>> = (0..chunk_len)
            .map(|_| {
                (0..split_false_jobs.len())
                    .map(|_| Mutex::new(None))
                    .collect()
            })
            .collect();
        let spont_slots: Vec<Vec<Mutex<Option<SpontCaseResult>>>> = (0..chunk_len)
            .map(|_| {
                (0..spont_specs.len() * 2)
                    .map(|_| Mutex::new(None))
                    .collect()
            })
            .collect();

        let next_item = AtomicUsize::new(0);
        let stage2_threads = max_threads.min(work_items.len()).max(1);

        std::thread::scope(|s| {
            for _ in 0..stage2_threads {
                let next_ref = &next_item;
                let items_ref = &work_items;
                let tasks_ref = &tasks;
                let spont_ref = &spont_specs;
                let vle_ref = &vle_jobs;
                let base_ref = &base_jobs;
                let sf_ref = &split_false_jobs;
                let vle_snaps_ref = &vle_snaps;
                let base_snaps_ref = &base_snaps;
                let g31_ref = &g31_slots;
                let vle_slots_ref = &vle_slots;
                let base_slots_ref = &base_slots;
                let sf_slots_ref = &sf_slots;
                let spont_slots_ref = &spont_slots;
                s.spawn(move || {
                    loop {
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        if idx >= items_ref.len() {
                            break;
                        }
                        match items_ref[idx] {
                            WorkItem::G31 { seed_idx } => {
                                let seed = chunk_offset.saturating_add(seed_idx as u32);
                                let res = evaluate_g31_seed(seed);
                                *g31_ref[seed_idx].lock().expect("g31 lock") = Some(res);
                            }
                            WorkItem::VleInj { seed_idx, job_idx } => {
                                let j = &vle_ref[job_idx];
                                let snap = (*vle_snaps_ref[seed_idx][j.settle_group_idx]).clone();
                                let res = run_detour_from_settled(
                                    snap,
                                    &tasks_ref[j.task_idx],
                                    j.wire_delay,
                                    j.injection_mode,
                                    j.detour_class,
                                );
                                *vle_slots_ref[seed_idx][job_idx].lock().expect("vle lock") =
                                    Some(res);
                            }
                            WorkItem::BaseInj { seed_idx, job_idx } => {
                                let j = &base_ref[job_idx];
                                let snap_arc = base_snaps_ref[seed_idx][j.settle_group_idx]
                                    .as_ref()
                                    .expect("baseline settled snapshot present");
                                let res = run_detour_from_settled(
                                    (**snap_arc).clone(),
                                    &tasks_ref[j.task_idx],
                                    j.wire_delay,
                                    j.injection_mode,
                                    j.detour_class,
                                );
                                *base_slots_ref[seed_idx][job_idx].lock().expect("base lock") =
                                    Some(res);
                            }
                            WorkItem::SplitFalseInj { seed_idx, job_idx } => {
                                let j = &sf_ref[job_idx];
                                let snap = (*vle_snaps_ref[seed_idx][j.settle_group_idx]).clone();
                                let res = run_detour_from_settled(
                                    snap,
                                    &tasks_ref[j.task_idx],
                                    j.wire_delay,
                                    j.injection_mode,
                                    j.detour_class,
                                );
                                *sf_slots_ref[seed_idx][job_idx].lock().expect("sf lock") =
                                    Some(res);
                            }
                            WorkItem::Spont {
                                seed_idx,
                                spec_idx,
                                tax_idx,
                            } => {
                                let seed = u64::from(chunk_offset.saturating_add(seed_idx as u32));
                                let split_tax = tax_idx == 0;
                                let res =
                                    run_spontaneous_case(&spont_ref[spec_idx], split_tax, seed);
                                *spont_slots_ref[seed_idx][spec_idx * 2 + tax_idx]
                                    .lock()
                                    .expect("spont lock") = Some(res);
                            }
                        }
                    }
                });
            }
        });

        for seed_idx in 0..chunk_len {
            let seed = chunk_offset.saturating_add(seed_idx as u32);
            let g31_res = g31_slots[seed_idx]
                .lock()
                .expect("g31 lock")
                .take()
                .expect("g31 computed");

            let vle_outs: Vec<InjCaseResult> = vle_slots[seed_idx]
                .iter()
                .map(|m| m.lock().expect("vle lock").take().expect("vle computed"))
                .collect();
            let base_outs: Vec<InjCaseResult> = base_slots[seed_idx]
                .iter()
                .map(|m| m.lock().expect("base lock").take().expect("base computed"))
                .collect();
            let sf_outs: Vec<InjCaseResult> = sf_slots[seed_idx]
                .iter()
                .map(|m| m.lock().expect("sf lock").take().expect("sf computed"))
                .collect();
            let spont_outs: Vec<SpontCaseResult> = spont_slots[seed_idx]
                .iter()
                .map(|m| {
                    m.lock()
                        .expect("spont lock")
                        .take()
                        .expect("spont computed")
                })
                .collect();

            let mut g32 = GateTally::default();
            let mut g33 = GateTally::default();
            let mut g32_obs = Vec::new();
            let mut g33_obs = Vec::new();

            for (job, out) in vle_jobs.iter().zip(vle_outs.iter()) {
                if out.tph_non_autonomous_skipped {
                    continue;
                }
                let (ok, detail) = evaluate_vle_detour_outcome(job, out, w_obs);
                let (gate, tally) = match job.injection_mode {
                    InjectionMode::Established => ("G3.2", &mut g32),
                    InjectionMode::Juvenile => ("G3.3", &mut g33),
                };
                let (task, regime) = group_labels(&settle_groups[job.settle_group_idx], &tasks);
                let arm = job.detour_class.to_string();
                tally.events.record(gate, &arm, &task, regime, &out.events);
                let obs = TrajectoryDetourObservation {
                    settle_group_idx: job.settle_group_idx,
                    detour_class: job.detour_class,
                    functional_ok: ok,
                    excise_dt: out.excise_dt,
                    post_excision_kt_excess: out.post_excision_kt_excess,
                    post_excision_paired_kt_diff: out.post_excision_paired_kt_diff,
                    cliff: &out.cliff,
                    detail,
                };
                match job.injection_mode {
                    InjectionMode::Established => g32_obs.push(obs),
                    InjectionMode::Juvenile => g33_obs.push(obs),
                }
            }

            let label_for_group = |group_idx: usize| -> String {
                let g = &settle_groups[group_idx];
                let task = &tasks[g.task_idx];
                format!("{}({:?},eps={:.2})", task.label, g.wire_delay, g.epsilon)
            };
            let regime_for_group = |group_idx: usize| -> GateRegime {
                if settle_groups[group_idx].epsilon > 0.0 {
                    GateRegime::Noisy
                } else {
                    GateRegime::Clean
                }
            };
            let (g32_max_dt, g32_raw_detour_passed, g32_raw_detour_total) =
                record_injection_trajectory_units(
                    "G3.2",
                    seed,
                    settle_groups.len(),
                    g32_obs,
                    label_for_group,
                    regime_for_group,
                    &mut g32,
                );
            let (g33_max_dt, g33_raw_detour_passed, g33_raw_detour_total) =
                record_injection_trajectory_units(
                    "G3.3",
                    seed,
                    settle_groups.len(),
                    g33_obs,
                    label_for_group,
                    regime_for_group,
                    &mut g33,
                );

            // G3.5(a): Share CombMain Established clean VLE trajectories vs BaselineD1b1 (`D1`–`D6`, `D7b`).
            let mut g35a = GateTally::default();
            for (base_job, base_out) in base_jobs.iter().zip(base_outs.iter()) {
                let Some(vle_idx) = vle_jobs.iter().position(|j| {
                    j.task_idx == base_job.task_idx
                        && j.wire_delay == WireDelayMode::Combinational
                        && j.epsilon == 0.0
                        && j.injection_mode == InjectionMode::Established
                        && j.detour_class == base_job.detour_class
                }) else {
                    continue;
                };
                let vle_out = &vle_outs[vle_idx];
                if !vle_out.settled || !base_out.settled {
                    continue;
                }
                let mut combined_cliff = vle_out.cliff;
                combined_cliff.accumulate(&base_out.cliff);
                let baseline_failed_or_collapsed = !base_out.primary_restored || base_out.collapsed;
                if baseline_failed_or_collapsed {
                    let ok = vle_out.primary_restored
                        && !vle_out.collapsed
                        && vle_out.final_total_code_bits + 1e-9 < base_out.final_total_code_bits;
                    let task = &tasks[base_job.task_idx];
                    let detail = (!ok).then(|| {
                        format!(
                            "vle_restored={}, vle_bits={:.3}, base_bits={:.3}",
                            vle_out.primary_restored,
                            vle_out.final_total_code_bits,
                            base_out.final_total_code_bits
                        )
                    });
                    let g35a_task = format!("G3.5a:{}({})", task.label, base_job.detour_class);
                    let group = &settle_groups[base_job.settle_group_idx];
                    let (group_task, regime) = group_labels(group, &tasks);
                    let arm = format!("baseline/{}", base_job.detour_class);
                    let events = &base_out.events;
                    g35a.events
                        .record("G3.5a", &arm, &group_task, regime, events);
                    g35a.record(
                        format!("{g35a_task}:seed={seed}"),
                        ok,
                        &combined_cliff,
                        detail,
                    );
                    g35a.record_tail_min(
                        &g35a_task,
                        "min_vle_code_bits_advantage",
                        base_out.final_total_code_bits - vle_out.final_total_code_bits,
                    );
                    g35a.record_tail_max(
                        &g35a_task,
                        "max_vle_final_code_bits",
                        vle_out.final_total_code_bits,
                    );
                }
            }

            // G3.4 + G3.5(b): Share `split_code_tax = true` spontaneous trajectories and paired injection ablation.
            let mut g34 = GateTally::default();
            let mut g35b = GateTally::default();
            let mut min_split_tax_delta = canonical_split_tax;
            let mut spont_clean_splits_true = Vec::with_capacity(clean_spec_count);
            let mut spont_clean_splits_false = Vec::with_capacity(clean_spec_count);
            let mut spont_noisy_splits_true = 0usize;
            let mut spont_noisy_splits_false = 0usize;
            let mut spont_all_splits_true = 0usize;
            let mut spont_all_splits_false = 0usize;

            for (si, spec) in spont_specs.iter().enumerate() {
                let r_true = &spont_outs[si * 2];
                let r_false = &spont_outs[si * 2 + 1];
                let is_noisy_constant = matches!(spec.gen_cfg, GeneratorConfig::T1_Constant { .. })
                    && spec.epsilon > 0.0;

                let non_inc_ok = r_true.locked
                    && r_true.n_primary_8000 <= r_true.n_primary_2000
                    && r_true.n_primary_2000 <= r_true.n_primary_at_settle;
                let comp_ok = r_true.max_comp_per_port_8000 <= 1;
                let noisy_const_ok = !is_noisy_constant || r_true.n_primary_8000 == 0;
                let is_noisy_periodic_t1 = spec.epsilon > 0.0
                    && matches!(
                        spec.gen_cfg,
                        GeneratorConfig::T1_Alternating { .. }
                            | GeneratorConfig::T1_PeriodicMotif { .. }
                    );
                let n_min_ok = spont_n_mins[si].is_none_or(|nm| {
                    let n_min_eff = if is_noisy_periodic_t1 { nm.max(3) } else { nm };
                    r_true.n_primary_8000 <= nm + 4 && r_true.n_primary_8000 <= 3 * n_min_eff.max(1)
                });
                let g34_ok = non_inc_ok && comp_ok && noisy_const_ok && n_min_ok;
                let g34_detail = (!g34_ok).then(|| {
                    format!(
                        "lock={:?}, settle=({},{}), 2k={}, 8k={}, comp_per_port={}, n_min={:?}",
                        r_true.t_lock,
                        r_true.t_settle,
                        r_true.n_primary_at_settle,
                        r_true.n_primary_2000,
                        r_true.n_primary_8000,
                        r_true.max_comp_per_port_8000,
                        spont_n_mins[si]
                    )
                });
                let g34_task = format!(
                    "G3.4:{}({:?},eps={:.2})",
                    spec.label, spec.wire_delay, spec.epsilon
                );
                let spont_regime = if spec.epsilon > 0.0 {
                    GateRegime::Noisy
                } else {
                    GateRegime::Clean
                };
                let case = format!(
                    "{}({:?},eps={:.2})",
                    spec.label, spec.wire_delay, spec.epsilon
                );
                let regime = format!("{spont_regime:?}");
                g34.events
                    .record("G3.4", "split_tax_on", &case, &regime, &r_true.events);
                g35b.events
                    .record("G3.5b", "split_tax_off", &case, &regime, &r_false.events);
                g34.record_with_regime(
                    format!("{g34_task}:seed={seed}"),
                    spont_regime,
                    g34_ok,
                    &r_true.cliff,
                    g34_detail,
                );
                g34.record_tail_max(
                    &g34_task,
                    "max_comp_per_port_8000",
                    r_true.max_comp_per_port_8000 as f64,
                );
                g34.record_tail_max(
                    &g34_task,
                    "max_n_primary_8000",
                    r_true.n_primary_8000 as f64,
                );
                g34.record_n8k_sample(&g34_task, r_true.n_primary_8000 as f64);
                if let Some(tl) = r_true.t_lock {
                    g34.record_tail_max(&g34_task, "max_t_lock", tl as f64);
                }

                // G3.5(b): exact pricing & solvability per-case + aggregate Split discipline.
                spont_all_splits_true += r_true.final_split_count;
                spont_all_splits_false += r_false.final_split_count;
                if spec.epsilon == 0.0 {
                    spont_clean_splits_true.push(r_true.final_split_count);
                    spont_clean_splits_false.push(r_false.final_split_count);
                } else {
                    spont_noisy_splits_true += r_true.final_split_count;
                    spont_noisy_splits_false += r_false.final_split_count;
                }

                let mut combined_cliff = r_true.cliff;
                combined_cliff.accumulate(&r_false.cliff);
                let per_split_tax = match r_true.analytical_split_tax_delta {
                    Some(delta) if r_true.final_split_count > 0 => {
                        let per_split = delta / (r_true.final_split_count as f64);
                        min_split_tax_delta = min_split_tax_delta.min(per_split);
                        per_split
                    }
                    _ => canonical_split_tax,
                };
                let split_count_delta =
                    (r_true.final_split_count as f64) - (r_false.final_split_count as f64);
                let analytical_ok = g35b_analytical_tax_ok(r_true);
                let solvability_ok = g35b_solvability_ok(spec.epsilon, r_true);
                let g35b_ok = canonical_split_tax >= G35B_MIN_SPLIT_TAX_BITS
                    && analytical_ok
                    && solvability_ok;
                let g35b_detail = (!g35b_ok).then(|| {
                    format!(
                        "solv={}, splits=({} vs {}), tax_delta={:?}, bits=({:.2} vs {:.2})",
                        solvability_ok,
                        r_true.final_split_count,
                        r_false.final_split_count,
                        r_true.analytical_split_tax_delta,
                        r_true.final_code_bits,
                        r_false.final_code_bits
                    )
                });
                let g35b_task = format!(
                    "G3.5b:{}({:?},eps={:.2})",
                    spec.label, spec.wire_delay, spec.epsilon
                );
                g35b.record_with_regime(
                    format!("{g35b_task}:seed={seed}"),
                    spont_regime,
                    g35b_ok,
                    &combined_cliff,
                    g35b_detail,
                );
                g35b.record_tail_min(&g35b_task, "min_split_tax_bits", per_split_tax);
                g35b.record_tail_max(&g35b_task, "max_split_count_delta", split_count_delta);
            }

            // Paired injection `split_code_tax` ablation (sharing tax=true VLE runs with tax=false).
            let mut inj_paired_count = 0usize;
            let mut inj_excised_tax_true = 0usize;
            let mut inj_excised_tax_false = 0usize;
            for (sf_job, sf_out) in split_false_jobs.iter().zip(sf_outs.iter()) {
                g35b.cliff_counters.accumulate(&sf_out.cliff);
                let group = &settle_groups[sf_job.settle_group_idx];
                let (task, regime) = group_labels(group, &tasks);
                let arm = format!(
                    "split_tax_off/{:?}/{}",
                    sf_job.injection_mode, sf_job.detour_class
                );
                g35b.events
                    .record("G3.5b", &arm, &task, regime, &sf_out.events);
                if sf_out.cliff.sprout_blocked_max_nodes > 0 {
                    g35b.excluded_cases += 1;
                    let task = &tasks[sf_job.task_idx];
                    g35b.failures.push(format!(
                        "G3.5b:inj_split_false:{}({:?},{}):seed={seed}: excluded (sprout_blocked_max_nodes={})",
                        task.label,
                        sf_job.injection_mode,
                        sf_job.detour_class,
                        sf_out.cliff.sprout_blocked_max_nodes
                    ));
                }
                let Some(vle_idx) = vle_jobs.iter().position(|j| {
                    j.task_idx == sf_job.task_idx
                        && j.wire_delay == WireDelayMode::Combinational
                        && j.epsilon == 0.0
                        && j.injection_mode == sf_job.injection_mode
                        && j.detour_class == sf_job.detour_class
                }) else {
                    continue;
                };
                let vle_out = &vle_outs[vle_idx];
                if vle_out.settled && sf_out.settled {
                    inj_paired_count += 1;
                    if !vle_out.collapsed && vle_out.primary_restored && vle_out.excise_dt.is_some()
                    {
                        inj_excised_tax_true += 1;
                    }
                    if !sf_out.collapsed && sf_out.primary_restored && sf_out.excise_dt.is_some() {
                        inj_excised_tax_false += 1;
                    }
                }
            }

            all_results.push(SeedAllGatesRaw {
                g31: g31_res.tally,
                g31_max_mdl_err: g31_res.max_mdl_err,
                g32,
                g32_max_excise_dt: g32_max_dt,
                g32_raw_detour_passed,
                g32_raw_detour_total,
                g33,
                g33_max_excise_dt: g33_max_dt,
                g33_raw_detour_passed,
                g33_raw_detour_total,
                g34,
                g35a,
                g35b,
                g35b_min_analytical_split_tax_bits: min_split_tax_delta,
                spont_clean_splits_true,
                spont_clean_splits_false,
                spont_noisy_splits_true,
                spont_noisy_splits_false,
                spont_all_splits_true,
                spont_all_splits_false,
                inj_paired_count,
                inj_excised_tax_true,
                inj_excised_tax_false,
            });
        }
    }

    all_results
}
