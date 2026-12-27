//! Milestone 2a task scheduling, seed-range evaluation, and bank/suite runners.

use super::reactive::*;
use super::tasks::*;
use super::*;

pub(super) struct M2aTaskRecord {
    pub(super) gate_idx: usize,
    pub(super) task_label: String,
    pub(super) regime: GateRegime,
    pub(super) passed: bool,
    pub(super) tail_metrics: Vec<(&'static str, f64)>,
    pub(super) solved: bool,
    pub(super) excluded: bool,
    pub(super) cliff: CliffCountersSummary,
}

struct EvaluatedSingleBank {
    summary: M2aVerificationSummary,
    raw_g2a4b_metrics: Vec<[(f64, f64); 4]>,
    raw_g2a5_metrics: Vec<Vec<[G2a5RunMetrics; 7]>>,
    gate_task_counts: [BankTaskCountMap; 5],
    gate_task_tails: [BankTailMetricMap; 5],
}

const M2A_GATE_SPECS: [(&str, f64); 5] = [
    ("G2A.1", 0.90),
    ("G2A.2", 0.90),
    ("G2A.3", 0.90),
    ("G2A.4", 0.85),
    ("G2A.5", 0.85),
];

struct AllGatesSeedOutcome {
    gates: [SeedOutcome; 5],
    g4b_samples: [(f64, f64); 4],
    g5_metrics: Vec<[G2a5RunMetrics; 7]>,
    task_records: Vec<M2aTaskRecord>,
    events: EventTable,
}

fn record_events(
    table: &mut EventTable,
    gate: &str,
    task: &str,
    regime: GateRegime,
    runs: &[(&'static str, EventRun)],
) {
    for (arm, run) in runs {
        table.record(gate, arm, task, &format!("{regime:?}"), run);
    }
}

/// Shared task specs plus deterministic yardstick/baseline caches built in parallel once per run.
struct M2aSharedSpecs {
    g1: Vec<G2a1TaskSpec>,
    g2_deep: Vec<G2a2DeepSpec>,
    g2_tph: Vec<G2a2TphSpec>,
    g3_solos: Vec<G2a3SoloSpec>,
    g3_multis: Vec<G2a3MultiSpec>,
    g4a: Vec<G2a4aTaskSpec>,
    g4b: Vec<G2a4bTaskSpec>,
    g5_panel: Vec<G2a5TaskSpec>,
    det_g5: DeterministicG2a5Cache,
}

enum DeterministicInitOut {
    G4a(usize, Option<EpsilonMachineSummary>),
    Ctw(usize, G2a5RunMetrics),
    Bm(usize, G2a5RunMetrics),
    CrossCtw(usize, G2a5RunMetrics),
}

impl M2aSharedSpecs {
    fn build(horizon: u64) -> Self {
        let g1 = g2a1_task_specs();
        let g2_deep = g2a2_deep_specs();
        let g2_tph = g2a2_tph_specs();
        let (g3_solos, g3_multis) = g2a3_specs();
        let (g4a_bases, g4b) = g2a4_base_specs();
        let g5_panel = g2a5_panel_specs();

        let n4a = g4a_bases.len();
        let n5 = g5_panel.len();
        let total_jobs = n4a + n5 * 3;
        let next_job = AtomicUsize::new(0);
        let num_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(total_jobs)
            .max(1);
        let zero_seed = SeedBank::new(0);

        let run_job = |job_idx: usize| -> DeterministicInitOut {
            if job_idx < n4a {
                let (_, width, ref gen_cfg) = g4a_bases[job_idx];
                DeterministicInitOut::G4a(job_idx, build_g2a4a_machine(width, gen_cfg))
            } else {
                let rem = job_idx - n4a;
                let task_idx = rem / 3;
                let kind = rem % 3;
                let spec = &g5_panel[task_idx];
                let channels = spec.gen_cfg.build(spec.width).unwrap().channels();
                match kind {
                    0 => DeterministicInitOut::Ctw(
                        task_idx,
                        run_baseline_on_g2a5(
                            spec,
                            Box::new(CtwBaseline::new(spec.width, channels, 9)),
                            horizon,
                            zero_seed,
                        ),
                    ),
                    1 => DeterministicInitOut::Bm(
                        task_idx,
                        run_baseline_on_g2a5(
                            spec,
                            Box::new(ReedsSloaneBaseline::new(spec.width, channels)),
                            horizon,
                            zero_seed,
                        ),
                    ),
                    _ => DeterministicInitOut::CrossCtw(
                        task_idx,
                        run_baseline_on_g2a5(
                            spec,
                            Box::new(CrossChannelCtwBaseline::with_default_depth(
                                spec.width, channels,
                            )),
                            horizon,
                            zero_seed,
                        ),
                    ),
                }
            }
        };

        let mut outputs = Vec::with_capacity(total_jobs);
        if num_threads <= 1 {
            for job_idx in 0..total_jobs {
                outputs.push(run_job(job_idx));
            }
        } else {
            let mut per_thread = Vec::with_capacity(num_threads);
            std::thread::scope(|s| {
                let mut handles = Vec::with_capacity(num_threads);
                for _ in 0..num_threads {
                    handles.push(s.spawn(|| {
                        let mut local = Vec::new();
                        loop {
                            let idx = next_job.fetch_add(1, Ordering::Relaxed);
                            if idx >= total_jobs {
                                break;
                            }
                            local.push(run_job(idx));
                        }
                        local
                    }));
                }
                for handle in handles {
                    per_thread.push(handle.join().expect("deterministic cache worker panicked"));
                }
            });
            for local in per_thread {
                outputs.extend(local);
            }
        }

        let mut g4a_machines: Vec<Option<Option<EpsilonMachineSummary>>> = vec![None; n4a];
        let mut ctw = vec![None; n5];
        let mut reeds_sloane = vec![None; n5];
        let mut cross_ctw = vec![None; n5];
        for out in outputs {
            match out {
                DeterministicInitOut::G4a(idx, m) => g4a_machines[idx] = Some(m),
                DeterministicInitOut::Ctw(idx, m) => ctw[idx] = Some(m),
                DeterministicInitOut::Bm(idx, m) => reeds_sloane[idx] = Some(m),
                DeterministicInitOut::CrossCtw(idx, m) => cross_ctw[idx] = Some(m),
            }
        }

        let g4a = g4a_bases
            .into_iter()
            .zip(g4a_machines)
            .map(|((label, width, gen_cfg), machine)| G2a4aTaskSpec {
                label,
                width,
                gen_cfg,
                epsilon_machine: machine.expect("g4a machine populated"),
            })
            .collect();

        Self {
            g1,
            g2_deep,
            g2_tph,
            g3_solos,
            g3_multis,
            g4a,
            g4b,
            g5_panel,
            det_g5: DeterministicG2a5Cache {
                ctw: ctw.into_iter().map(|x| x.expect("ctw cached")).collect(),
                reeds_sloane: reeds_sloane
                    .into_iter()
                    .map(|x| x.expect("reeds_sloane cached"))
                    .collect(),
                cross_ctw: cross_ctw
                    .into_iter()
                    .map(|x| x.expect("cross_ctw cached"))
                    .collect(),
            },
        }
    }
}

#[derive(Clone, Copy)]
enum M2aTaskKind {
    G1(usize),
    G2Deep(usize),
    G2M1Ring,
    G2Tph(usize),
    G3Solo(usize),
    G3Multi(usize),
    G4a(usize),
    G4b(usize),
    G5(usize),
}

enum M2aTaskPayload {
    G1 {
        idx: usize,
        piece: TaskOutcomePiece,
        excl: usize,
    },
    G2Deep {
        idx: usize,
        piece: TaskOutcomePiece,
    },
    G2M1Ring(TaskOutcomePiece),
    G2Tph {
        idx: usize,
        piece: TaskOutcomePiece,
    },
    G3Solo {
        idx: usize,
        out: G2a3SoloOutcome,
    },
    G3Multi {
        idx: usize,
        out: G2a3MultiOutcome,
    },
    G4a {
        idx: usize,
        piece: TaskOutcomePiece,
        regret: Option<f64>,
    },
    G4b {
        idx: usize,
        piece: TaskOutcomePiece,
        sample: (f64, f64),
        paired_diff: f64,
    },
    G5 {
        idx: usize,
        piece: TaskOutcomePiece,
        metrics: Box<[G2a5RunMetrics; 7]>,
    },
}

struct M2aTaskOutput {
    seed_idx: usize,
    payload: M2aTaskPayload,
}

fn per_seed_task_schedule_lpt(specs: &M2aSharedSpecs) -> Vec<M2aTaskKind> {
    let total = specs.g5_panel.len()
        + specs.g1.len()
        + specs.g4b.len()
        + specs.g2_deep.len()
        + specs.g4a.len()
        + specs.g2_tph.len()
        + specs.g3_multis.len()
        + specs.g3_solos.len()
        + 1;
    let mut order = Vec::with_capacity(total);
    // Longest-processing-time-first ordering minimizes parallel tail latency on small seed counts.
    order.extend((0..specs.g5_panel.len()).map(M2aTaskKind::G5));
    order.extend((0..specs.g1.len()).map(M2aTaskKind::G1));
    order.extend((0..specs.g4b.len()).map(M2aTaskKind::G4b));
    order.extend((0..specs.g2_deep.len()).map(M2aTaskKind::G2Deep));
    order.extend((0..specs.g4a.len()).map(M2aTaskKind::G4a));
    order.extend((0..specs.g2_tph.len()).map(M2aTaskKind::G2Tph));
    order.extend((0..specs.g3_multis.len()).map(M2aTaskKind::G3Multi));
    order.extend((0..specs.g3_solos.len()).map(M2aTaskKind::G3Solo));
    order.push(M2aTaskKind::G2M1Ring);
    order
}

fn execute_m2a_task(
    specs: &M2aSharedSpecs,
    seed_idx: usize,
    kind: M2aTaskKind,
    master_seed: u64,
    horizon: u64,
) -> M2aTaskOutput {
    let payload = match kind {
        M2aTaskKind::G1(idx) => {
            let (piece, excl) = run_g2a1_task(&specs.g1[idx], master_seed, horizon);
            M2aTaskPayload::G1 { idx, piece, excl }
        }
        M2aTaskKind::G2Deep(idx) => M2aTaskPayload::G2Deep {
            idx,
            piece: run_g2a2_deep_task(&specs.g2_deep[idx], master_seed, horizon),
        },
        M2aTaskKind::G2M1Ring => {
            M2aTaskPayload::G2M1Ring(run_g2a2_m1_ring_task(master_seed, horizon))
        }
        M2aTaskKind::G2Tph(idx) => M2aTaskPayload::G2Tph {
            idx,
            piece: run_g2a2_tph_task(&specs.g2_tph[idx], master_seed, horizon),
        },
        M2aTaskKind::G3Solo(idx) => M2aTaskPayload::G3Solo {
            idx,
            out: run_g2a3_solo_task(&specs.g3_solos[idx], master_seed, horizon),
        },
        M2aTaskKind::G3Multi(idx) => M2aTaskPayload::G3Multi {
            idx,
            out: run_g2a3_multi_task(&specs.g3_multis[idx], master_seed, horizon),
        },
        M2aTaskKind::G4a(idx) => {
            let (piece, regret) = run_g2a4a_task(&specs.g4a[idx], master_seed, horizon);
            M2aTaskPayload::G4a { idx, piece, regret }
        }
        M2aTaskKind::G4b(idx) => {
            let (piece, sample, paired_diff) =
                run_g2a4b_task(&specs.g4b[idx], master_seed, horizon);
            M2aTaskPayload::G4b {
                idx,
                piece,
                sample,
                paired_diff,
            }
        }
        M2aTaskKind::G5(idx) => {
            let (piece, metrics) = run_g2a5_task(
                &specs.g5_panel[idx],
                idx,
                &specs.det_g5,
                master_seed,
                horizon,
            );
            M2aTaskPayload::G5 {
                idx,
                piece,
                metrics: Box::new(metrics),
            }
        }
    };
    M2aTaskOutput { seed_idx, payload }
}

fn reduce_task_pieces(pieces: impl IntoIterator<Item = (TaskOutcomePiece, usize)>) -> SeedOutcome {
    let mut cliff = CliffCountersSummary::default();
    let mut excluded_cases = 0usize;
    let mut failures = Vec::new();
    let mut all_ok = true;
    for (piece, excl) in pieces {
        cliff.accumulate(&piece.cliff);
        excluded_cases += excl;
        if !piece.ok {
            all_ok = false;
        }
        if let Some(f) = piece.failure {
            failures.push(f);
        }
    }
    SeedOutcome {
        passed: all_ok && excluded_cases == 0,
        cliff,
        excluded_cases,
        failures,
    }
}

type G4bTaskSample = (TaskOutcomePiece, (f64, f64), f64);

struct SeedTaskAccumulator {
    g1: Vec<Option<(TaskOutcomePiece, usize)>>,
    g2_deep: Vec<Option<TaskOutcomePiece>>,
    g2_ring: Option<TaskOutcomePiece>,
    g2_tph: Vec<Option<TaskOutcomePiece>>,
    g3_solos: Vec<Option<G2a3SoloOutcome>>,
    g3_multis: Vec<Option<G2a3MultiOutcome>>,
    g4a: Vec<Option<(TaskOutcomePiece, Option<f64>)>>,
    g4b: Vec<Option<G4bTaskSample>>,
    g5: Vec<Option<(TaskOutcomePiece, [G2a5RunMetrics; 7])>>,
}

fn vec_none<T>(len: usize) -> Vec<Option<T>> {
    (0..len).map(|_| None).collect()
}

impl SeedTaskAccumulator {
    fn new(specs: &M2aSharedSpecs) -> Self {
        Self {
            g1: vec_none(specs.g1.len()),
            g2_deep: vec_none(specs.g2_deep.len()),
            g2_ring: None,
            g2_tph: vec_none(specs.g2_tph.len()),
            g3_solos: vec_none(specs.g3_solos.len()),
            g3_multis: vec_none(specs.g3_multis.len()),
            g4a: vec_none(specs.g4a.len()),
            g4b: vec_none(specs.g4b.len()),
            g5: vec_none(specs.g5_panel.len()),
        }
    }

    fn insert(&mut self, payload: M2aTaskPayload) {
        match payload {
            M2aTaskPayload::G1 { idx, piece, excl } => self.g1[idx] = Some((piece, excl)),
            M2aTaskPayload::G2Deep { idx, piece } => self.g2_deep[idx] = Some(piece),
            M2aTaskPayload::G2M1Ring(piece) => self.g2_ring = Some(piece),
            M2aTaskPayload::G2Tph { idx, piece } => self.g2_tph[idx] = Some(piece),
            M2aTaskPayload::G3Solo { idx, out } => self.g3_solos[idx] = Some(out),
            M2aTaskPayload::G3Multi { idx, out } => self.g3_multis[idx] = Some(out),
            M2aTaskPayload::G4a { idx, piece, regret } => self.g4a[idx] = Some((piece, regret)),
            M2aTaskPayload::G4b {
                idx,
                piece,
                sample,
                paired_diff,
            } => self.g4b[idx] = Some((piece, sample, paired_diff)),
            M2aTaskPayload::G5 {
                idx,
                piece,
                metrics,
            } => self.g5[idx] = Some((piece, *metrics)),
        }
    }

    fn into_outcome(self, master_seed: u64, specs: &M2aSharedSpecs) -> AllGatesSeedOutcome {
        let unit_excl = |p: TaskOutcomePiece| {
            let ex = usize::from(p.excluded);
            (p, ex)
        };
        let mut task_records = Vec::new();
        let mut events = EventTable::default();

        let g1_items: Vec<(TaskOutcomePiece, usize)> = self
            .g1
            .into_iter()
            .enumerate()
            .map(|(i, x)| {
                let (p, ex) = x.expect("G2A.1 task completed");
                task_records.push(M2aTaskRecord {
                    gate_idx: 0,
                    task_label: format!("G2A.1:{}", specs.g1[i].label),
                    regime: GateRegime::Clean,
                    passed: p.ok && !p.excluded,
                    solved: p.ok,
                    excluded: p.excluded,
                    cliff: p.cliff,
                    tail_metrics: vec![("max_target_kt_bits", p.target_kt)],
                });
                let task = format!("G2A.1:{}", specs.g1[i].label);
                record_events(&mut events, "G2A.1", &task, GateRegime::Clean, &p.events);
                (p, ex)
            })
            .collect();
        let g1 = reduce_task_pieces(g1_items);

        let mut g2_items = Vec::new();
        for (i, x) in self.g2_deep.into_iter().enumerate() {
            let p = x.expect("G2A.2 deep task completed");
            task_records.push(M2aTaskRecord {
                gate_idx: 1,
                task_label: format!(
                    "G2A.2:DeepLag(d={},k={})",
                    specs.g2_deep[i].lag,
                    specs.g2_deep[i].width.bits()
                ),
                regime: GateRegime::Clean,
                passed: p.ok && !p.excluded,
                solved: p.ok,
                excluded: p.excluded,
                cliff: p.cliff,
                tail_metrics: vec![("max_target_kt_bits", p.target_kt)],
            });
            let task = format!(
                "G2A.2:DeepLag(d={},k={})",
                specs.g2_deep[i].lag,
                specs.g2_deep[i].width.bits()
            );
            record_events(&mut events, "G2A.2", &task, GateRegime::Clean, &p.events);
            g2_items.push(unit_excl(p));
        }
        let ring_p = self.g2_ring.expect("G2A.2 M1 ring task completed");
        task_records.push(M2aTaskRecord {
            gate_idx: 1,
            task_label: "G2A.2:M1_PeriodicRing(k=1)".to_owned(),
            regime: GateRegime::Clean,
            passed: ring_p.ok && !ring_p.excluded,
            solved: ring_p.ok,
            excluded: ring_p.excluded,
            cliff: ring_p.cliff,
            tail_metrics: vec![("max_target_kt_bits", ring_p.target_kt)],
        });
        let task = "G2A.2:M1_PeriodicRing(k=1)";
        record_events(
            &mut events,
            "G2A.2",
            task,
            GateRegime::Clean,
            &ring_p.events,
        );
        g2_items.push(unit_excl(ring_p));
        for (i, x) in self.g2_tph.into_iter().enumerate() {
            let p = x.expect("G2A.2 Tph task completed");
            task_records.push(M2aTaskRecord {
                gate_idx: 1,
                task_label: format!("G2A.2:{}", specs.g2_tph[i].label),
                regime: GateRegime::Clean,
                passed: p.ok && !p.excluded,
                solved: p.ok,
                excluded: p.excluded,
                cliff: p.cliff,
                tail_metrics: vec![("max_target_kt_bits", p.target_kt)],
            });
            let task = format!("G2A.2:{}", specs.g2_tph[i].label);
            record_events(&mut events, "G2A.2", &task, GateRegime::Clean, &p.events);
            g2_items.push(unit_excl(p));
        }
        let g2 = reduce_task_pieces(g2_items);

        let solos: Vec<G2a3SoloOutcome> = self
            .g3_solos
            .into_iter()
            .map(|x| x.expect("G2A.3 solo task completed"))
            .collect();
        let multis: Vec<G2a3MultiOutcome> = self
            .g3_multis
            .into_iter()
            .map(|x| x.expect("G2A.3 multi task completed"))
            .collect();
        // A solo run is shared by several multi tasks: it is recorded once, here.
        for (spec, solo) in specs.g3_solos.iter().zip(&solos) {
            let task = format!("G2A.3:{}({:?})", spec.panel_label, spec.wire_delay);
            let task = format!("{task}:{:?}", spec.motif);
            events.record("G2A.3", "solo", &task, "Clean", &solo.events);
        }
        for (spec, multi) in specs.g3_multis.iter().zip(&multis) {
            let task = format!("G2A.3:{}({:?})", spec.panel_label, spec.wire_delay);
            events.record("G2A.3", "multi", &task, "Clean", &multi.events);
        }
        let (g3, g3_records) = reduce_g2a3_seed(master_seed, &solos, &multis, &specs.g3_multis);
        task_records.extend(g3_records);

        let mut g4_pieces = Vec::with_capacity(self.g4a.len() + self.g4b.len());
        for (i, x) in self.g4a.into_iter().enumerate() {
            let (piece, regret) = x.expect("G2A.4a task completed");
            let mut tail_metrics = vec![("max_target_kt_bits", piece.target_kt)];
            if let Some(r) = regret {
                tail_metrics.push(("max_paired_regret", r.abs()));
            }
            task_records.push(M2aTaskRecord {
                gate_idx: 3,
                task_label: format!("G2A.4a:{}", specs.g4a[i].label),
                regime: GateRegime::Noisy,
                passed: piece.ok && !piece.excluded,
                solved: piece.ok,
                excluded: piece.excluded,
                cliff: piece.cliff,
                tail_metrics,
            });
            let task = format!("G2A.4a:{}", specs.g4a[i].label);
            record_events(
                &mut events,
                "G2A.4",
                &task,
                GateRegime::Noisy,
                &piece.events,
            );
            g4_pieces.push(unit_excl(piece));
        }
        let mut g4b_samples = Vec::with_capacity(self.g4b.len());
        for (i, item) in self.g4b.into_iter().enumerate() {
            let (piece, sample, paired_diff) = item.expect("G2A.4b task completed");
            task_records.push(M2aTaskRecord {
                gate_idx: 3,
                task_label: format!("G2A.4b:{}", specs.g4b[i].label),
                regime: GateRegime::Noisy,
                passed: piece.ok && !piece.excluded,
                solved: piece.ok,
                excluded: piece.excluded,
                cliff: piece.cliff,
                tail_metrics: vec![
                    ("max_target_kt_bits", piece.target_kt),
                    ("max_abs_kt_diff", paired_diff),
                    ("max_h_reactive_dev", (sample.0 - sample.1).abs()),
                ],
            });
            let task = format!("G2A.4b:{}", specs.g4b[i].label);
            record_events(
                &mut events,
                "G2A.4",
                &task,
                GateRegime::Noisy,
                &piece.events,
            );
            g4_pieces.push(unit_excl(piece));
            g4b_samples.push(sample);
        }
        let g4 = reduce_task_pieces(g4_pieces);

        let mut g5_pieces = Vec::with_capacity(self.g5.len());
        let mut g5_metrics = Vec::with_capacity(self.g5.len());
        for (i, item) in self.g5.into_iter().enumerate() {
            let (piece, metrics) = item.expect("G2A.5 task completed");
            let arkhe_kt = metrics[0].target_kt;
            let mut min_adv =
                (metrics[1].target_kt - arkhe_kt).min(metrics[2].target_kt - arkhe_kt);
            if specs.g5_panel[i].nonlinear {
                min_adv = min_adv
                    .min(metrics[3].target_kt - arkhe_kt)
                    .min(metrics[4].target_kt - arkhe_kt);
            }
            task_records.push(M2aTaskRecord {
                gate_idx: 4,
                task_label: format!("G2A.5:{}", specs.g5_panel[i].label),
                regime: GateRegime::Clean,
                passed: piece.ok && !piece.excluded,
                solved: piece.ok,
                excluded: piece.excluded,
                cliff: piece.cliff,
                tail_metrics: vec![("min_kt_advantage", min_adv)],
            });
            let task = format!("G2A.5:{}", specs.g5_panel[i].label);
            record_events(
                &mut events,
                "G2A.5",
                &task,
                GateRegime::Clean,
                &piece.events,
            );
            g5_pieces.push(unit_excl(piece));
            g5_metrics.push(metrics);
        }
        let g5 = reduce_task_pieces(g5_pieces);

        for rec in &task_records {
            crate::harness::study::emit_case(&crate::harness::study::CaseTrace {
                suite: "verify-m2a",
                gate: M2A_GATE_SPECS[rec.gate_idx].0,
                task: &rec.task_label,
                regime: Some(rec.regime),
                seed: Some(master_seed),
                arm: None,
                solved: rec.solved,
                outcome: if rec.excluded {
                    CaseOutcome::Excluded
                } else {
                    classify_case_outcome(rec.passed, &rec.cliff)
                },
                cliff: &rec.cliff,
                consolidation_budget_exhausted: None,
                arms: &[],
            });
        }

        AllGatesSeedOutcome {
            gates: [g1, g2, g3, g4, g5],
            g4b_samples: g4b_samples.try_into().expect("4 G2A.4b samples per seed"),
            g5_metrics,
            task_records,
            events,
        }
    }
}

fn evaluate_m2a_seed_range(
    specs: &M2aSharedSpecs,
    seed_offset: u32,
    total_seeds: u32,
    horizon: u64,
) -> Vec<AllGatesSeedOutcome> {
    let total_seeds_usize = total_seeds.max(1) as usize;
    let per_seed = per_seed_task_schedule_lpt(specs);
    let mut queue = Vec::with_capacity(total_seeds_usize * per_seed.len());
    for task in per_seed {
        for seed_idx in 0..total_seeds_usize {
            queue.push((seed_idx, task));
        }
    }

    let total_tasks = queue.len();
    let next_idx = AtomicUsize::new(0);
    let num_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(total_tasks)
        .max(1);

    let mut accumulators: Vec<SeedTaskAccumulator> = (0..total_seeds_usize)
        .map(|_| SeedTaskAccumulator::new(specs))
        .collect();

    if num_threads <= 1 {
        for &(seed_idx, kind) in &queue {
            let master_seed = u64::from(seed_offset) + (seed_idx as u64);
            let out = execute_m2a_task(specs, seed_idx, kind, master_seed, horizon);
            accumulators[out.seed_idx].insert(out.payload);
        }
    } else {
        let mut per_thread = Vec::with_capacity(num_threads);
        std::thread::scope(|s| {
            let queue_ref = &queue;
            let next_ref = &next_idx;
            let mut handles = Vec::with_capacity(num_threads);
            for _ in 0..num_threads {
                handles.push(s.spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let idx = next_ref.fetch_add(1, Ordering::Relaxed);
                        if idx >= queue_ref.len() {
                            break;
                        }
                        let (seed_idx, kind) = queue_ref[idx];
                        let master_seed = u64::from(seed_offset) + (seed_idx as u64);
                        local.push(execute_m2a_task(
                            specs,
                            seed_idx,
                            kind,
                            master_seed,
                            horizon,
                        ));
                    }
                    local
                }));
            }
            for handle in handles {
                per_thread.push(handle.join().expect("m2a worker thread panicked"));
            }
        });
        for local in per_thread {
            for out in local {
                accumulators[out.seed_idx].insert(out.payload);
            }
        }
    }

    accumulators
        .into_iter()
        .enumerate()
        .map(|(seed_idx, acc)| {
            let master_seed = u64::from(seed_offset) + (seed_idx as u64);
            acc.into_outcome(master_seed, specs)
        })
        .collect()
}

fn summarize_single_bank(
    seed_offset: u32,
    seeds_tested: u32,
    horizon: u64,
    g5_panel: &[G2a5TaskSpec],
    outcomes: Vec<AllGatesSeedOutcome>,
) -> EvaluatedSingleBank {
    let mut pass_counts = [0usize; 5];
    let mut excl_counts = [0usize; 5];
    let mut gate_cliffs = [CliffCountersSummary::default(); 5];
    let mut gate_failures: [Vec<String>; 5] = Default::default();
    let mut gate_task_counts: [std::collections::BTreeMap<(String, GateRegime), (usize, usize)>;
        5] = Default::default();
    let mut gate_task_tails: [std::collections::BTreeMap<
        String,
        std::collections::BTreeMap<String, f64>,
    >; 5] = Default::default();
    let mut raw_g2a4b_metrics = Vec::with_capacity(outcomes.len());
    let mut raw_g2a5_metrics = Vec::with_capacity(outcomes.len());

    let mut events = EventTable::default();
    for item in outcomes {
        events.merge(&item.events);
        for (idx, g) in item.gates.into_iter().enumerate() {
            if g.passed {
                pass_counts[idx] += 1;
            }
            excl_counts[idx] += g.excluded_cases;
            gate_cliffs[idx].accumulate(&g.cliff);
            gate_failures[idx].extend(g.failures);
        }
        for rec in item.task_records {
            let entry = gate_task_counts[rec.gate_idx]
                .entry((rec.task_label.clone(), rec.regime))
                .or_insert((0, 0));
            entry.1 += 1;
            if rec.passed {
                entry.0 += 1;
            }
            if !rec.tail_metrics.is_empty() {
                let tm = gate_task_tails[rec.gate_idx]
                    .entry(rec.task_label)
                    .or_default();
                for (k, v) in rec.tail_metrics {
                    if k.starts_with("min_") {
                        update_min_finite(tm, k, v);
                    } else {
                        update_max_finite(tm, k, v);
                    }
                }
            }
        }
        raw_g2a4b_metrics.push(item.g4b_samples);
        raw_g2a5_metrics.push(item.g5_metrics);
    }

    let max_g4_mean_dev = max_g2a4b_mean_h_reactive_dev(&raw_g2a4b_metrics);
    let (g2a5_benchmarks, min_margin) = aggregate_g2a5_benchmarks(g5_panel, &raw_g2a5_metrics);

    let total = seeds_tested as usize;
    let mut total_cliff = CliffCountersSummary::default();
    let mut total_excluded = 0usize;
    let mut gates = Vec::with_capacity(5);
    let mut all_passed = true;

    for (idx, &(gate_name, target_rate)) in M2A_GATE_SPECS.iter().enumerate() {
        let passed_seeds = pass_counts[idx];
        let excl = excl_counts[idx];
        let empirical_rate = (passed_seeds as f64) / (total as f64);
        let bank_gate_stats =
            evaluate_multi_bank_gate(&[BankSample::new(passed_seeds, total)], target_rate);
        let clean_conj = [BankSample::new(passed_seeds, total)];
        let stratified = evaluate_stratified_from_bank_maps(
            &[&gate_task_counts[idx]],
            &[&gate_task_tails[idx]],
            None,
            (idx != 3).then_some(&clean_conj[..]),
            target_rate,
            target_rate,
            false,
        );
        let g4_mean_ok = idx != 3 || max_g4_mean_dev <= 0.040;
        if idx == 3 && !g4_mean_ok {
            gate_failures[idx].push(format!(
                "G2A.4b bank mean |E[kt] - H_reactive| = {max_g4_mean_dev:.4} > 0.040"
            ));
        }
        let margin_ok = idx != 4 || total <= 1 || min_margin >= 0.25;
        if idx == 4 && !margin_ok {
            gate_failures[idx].push(format!(
                "G2A.5 bank min required mean KT margin = {min_margin:.4} < 0.2500"
            ));
        }
        let min_pass = ((total as f64) * target_rate).ceil() as usize;
        let passed =
            excl == 0 && passed_seeds >= min_pass && g4_mean_ok && margin_ok && stratified.passed;
        if !passed {
            all_passed = false;
        }
        total_excluded += excl;
        total_cliff.accumulate(&gate_cliffs[idx]);
        gates.push(M2aGateReport {
            gate: gate_name.to_owned(),
            target_rate,
            passed,
            passed_seeds,
            total_seeds: total,
            empirical_rate,
            bank_gate_stats,
            excluded_cases: excl,
            cliff_counters: gate_cliffs[idx],
            min_required_mean_margin_bits: (idx == 4).then_some(min_margin),
            max_g2a4b_mean_h_reactive_dev_bits: (idx == 3).then_some(max_g4_mean_dev),
            failures: gate_failures[idx].clone(),
            stratified,
        });
    }

    // Also include explicit CaseOutcome classification check for public consistency.
    let _sanity_outcome: CaseOutcome = classify_case_outcome(all_passed, &total_cliff);
    let _unused: Option<OnlineCaseSummary> = None;

    let summary = M2aVerificationSummary {
        provenance: BuildProvenance::current(),
        seed_offset,
        seeds_tested,
        horizon,
        gates,
        g2a5_benchmarks,
        excluded_cases: total_excluded,
        cliff_counters: total_cliff,
        event_search_table: events,
        all_passed: all_passed && total_excluded == 0,
    };
    EvaluatedSingleBank {
        summary,
        raw_g2a4b_metrics,
        raw_g2a5_metrics,
        gate_task_counts,
        gate_task_tails,
    }
}

/// Runs the full Milestone 2a verification suite across `G2A.1`–`G2A.5` on `[seed_offset, seed_offset + seeds)`.
///
/// # Errors
///
/// Returns an error if `horizon <= DEFAULT_M2A_WARMUP` or if the seed range overlaps a guarded
/// holdout bank in [`crate::stats::HOLDOUT_BANKS`], even when `allow_holdout` is true.
pub fn run_m2a_verification_suite(
    seed_offset: u32,
    seeds: u32,
    horizon: u64,
    allow_holdout: bool,
) -> Result<M2aVerificationSummary, String> {
    if horizon <= DEFAULT_M2A_WARMUP {
        return Err(format!(
            "horizon {horizon} must exceed warmup {DEFAULT_M2A_WARMUP}"
        ));
    }
    let seeds_tested = seeds.max(1);
    check_milestone_seed_range(
        "verify-m2a",
        u64::from(seed_offset),
        u64::from(seeds_tested.max(1)),
        allow_holdout,
    )?;
    let specs = M2aSharedSpecs::build(horizon);
    let outcomes = evaluate_m2a_seed_range(&specs, seed_offset, seeds_tested, horizon);
    Ok(summarize_single_bank(
        seed_offset,
        seeds_tested,
        horizon,
        &specs.g5_panel,
        outcomes,
    )
    .summary)
}

/// Runs Milestone 2a multi-bank evaluation across `banks` consecutive banks using a unified
/// parallel task pool, scoring each gate `G2A.1`–`G2A.5` via [`evaluate_multi_bank_gate`].
///
/// # Errors
///
/// Returns an error if `banks == 0`, `horizon <= DEFAULT_M2A_WARMUP`, or if `[seed_offset,
/// seed_offset + banks * seeds_per_bank)` overlaps any guarded holdout range.
pub fn run_m2a_bank_evaluation(
    seed_offset: u32,
    seeds_per_bank: u32,
    banks: u32,
    horizon: u64,
    allow_holdout: bool,
) -> Result<M2aBankReport, String> {
    if banks == 0 {
        return Err("banks count must be >= 1".to_owned());
    }
    if horizon <= DEFAULT_M2A_WARMUP {
        return Err(format!(
            "horizon {horizon} must exceed warmup {DEFAULT_M2A_WARMUP}"
        ));
    }
    let seeds_per_bank = seeds_per_bank.max(1);
    let total_seeds = seeds_per_bank.saturating_mul(banks);
    check_milestone_seed_range(
        "verify-m2a",
        u64::from(seed_offset),
        u64::from(total_seeds.max(1)),
        allow_holdout,
    )?;

    let specs = M2aSharedSpecs::build(horizon);
    let all_outcomes = evaluate_m2a_seed_range(&specs, seed_offset, total_seeds, horizon);
    let mut outcomes_iter = all_outcomes.into_iter();
    let mut bank_outputs = Vec::with_capacity(banks as usize);
    for b in 0..banks {
        let b_offset = seed_offset.saturating_add(b.saturating_mul(seeds_per_bank));
        let slice: Vec<_> = outcomes_iter
            .by_ref()
            .take(seeds_per_bank as usize)
            .collect();
        bank_outputs.push(summarize_single_bank(
            b_offset,
            seeds_per_bank,
            horizon,
            &specs.g5_panel,
            slice,
        ));
    }

    let mut samples_per_gate: [Vec<BankSample>; 5] = Default::default();
    let mut banks_above_target = [0u32; 5];
    let mut gate_excl = [0usize; 5];
    let mut gate_cliffs = [CliffCountersSummary::default(); 5];
    let mut per_bank_task_counts: [Vec<BankTaskCountMap>; 5] = Default::default();
    let mut per_bank_task_tails: [Vec<BankTailMetricMap>; 5] = Default::default();
    let mut all_g2a4b_raw = Vec::with_capacity(total_seeds as usize);
    let mut all_g2a5_raw = Vec::with_capacity(total_seeds as usize);
    let mut failures = Vec::new();
    let mut total_cliff = CliffCountersSummary::default();
    let mut total_excluded = 0usize;

    let mut events = EventTable::default();
    for (b_idx, out) in bank_outputs.into_iter().enumerate() {
        events.merge(&out.summary.event_search_table);
        total_cliff.accumulate(&out.summary.cliff_counters);
        total_excluded += out.summary.excluded_cases;
        all_g2a4b_raw.extend(out.raw_g2a4b_metrics);
        all_g2a5_raw.extend(out.raw_g2a5_metrics);
        for (gi, tc) in out.gate_task_counts.into_iter().enumerate() {
            per_bank_task_counts[gi].push(tc);
        }
        for (gi, tt) in out.gate_task_tails.into_iter().enumerate() {
            per_bank_task_tails[gi].push(tt);
        }

        for (g_idx, g) in out.summary.gates.iter().enumerate() {
            samples_per_gate[g_idx].push(BankSample::new(g.passed_seeds, g.total_seeds));
            if g.passed {
                banks_above_target[g_idx] += 1;
            }
            gate_excl[g_idx] += g.excluded_cases;
            gate_cliffs[g_idx].accumulate(&g.cliff_counters);
            if !g.passed {
                for f in g.failures.iter().take(3) {
                    if failures.len() < 100 {
                        failures.push(format!(
                            "bank {b_idx} (offset {}): {f}",
                            out.summary.seed_offset
                        ));
                    }
                }
            }
        }
    }

    let pooled_max_g4_mean_dev = max_g2a4b_mean_h_reactive_dev(&all_g2a4b_raw);
    let (g2a5_benchmarks, pooled_min_margin) =
        aggregate_g2a5_benchmarks(&specs.g5_panel, &all_g2a5_raw);

    let mut gates = Vec::with_capacity(5);
    let mut all_passed = total_excluded == 0;
    for (idx, &(gate_name, target_rate)) in M2A_GATE_SPECS.iter().enumerate() {
        let stats = evaluate_multi_bank_gate(&samples_per_gate[idx], target_rate);
        let count_refs: Vec<&_> = per_bank_task_counts[idx].iter().collect();
        let tail_refs: Vec<&_> = per_bank_task_tails[idx].iter().collect();
        let stratified = evaluate_stratified_from_bank_maps(
            &count_refs,
            &tail_refs,
            None,
            (idx != 3).then_some(samples_per_gate[idx].as_slice()),
            target_rate,
            target_rate,
            true,
        );
        let excl = gate_excl[idx];
        let g4_mean_ok = idx != 3 || pooled_max_g4_mean_dev <= 0.040;
        if idx == 3 && !g4_mean_ok && failures.len() < 100 {
            failures.push(format!(
                "G2A.4b pooled mean |E[kt] - H_reactive| = {pooled_max_g4_mean_dev:.4} > 0.040"
            ));
        }
        let margin_ok = idx != 4 || total_seeds <= 1 || pooled_min_margin >= 0.25;
        if idx == 4 && !margin_ok && failures.len() < 100 {
            failures.push(format!(
                "G2A.5 pooled min required mean KT margin = {pooled_min_margin:.4} < 0.2500"
            ));
        }
        let passed = stats.passed && stratified.passed && excl == 0 && g4_mean_ok && margin_ok;
        if !passed {
            all_passed = false;
        }
        gates.push(M2aBankGateReport {
            gate: gate_name.to_owned(),
            stats,
            banks_above_target: banks_above_target[idx],
            total_banks: banks,
            excluded_cases: excl,
            cliff_counters: gate_cliffs[idx],
            min_required_mean_margin_bits: (idx == 4).then_some(pooled_min_margin),
            max_g2a4b_mean_h_reactive_dev_bits: (idx == 3).then_some(pooled_max_g4_mean_dev),
            passed,
            stratified,
        });
    }

    Ok(M2aBankReport {
        provenance: BuildProvenance::current(),
        seed_offset,
        seeds_per_bank,
        banks_evaluated: banks,
        horizon,
        gates,
        g2a5_benchmarks,
        excluded_cases: total_excluded,
        cliff_counters: total_cliff,
        event_search_table: events,
        failures,
        all_passed,
    })
}
