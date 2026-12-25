# Parameter & Constant Inventory

This is the canonical index of active parameters, bounds, guards and their
classifications. Values and telemetry are summarized here; each entry links to
its complete implementation, derivation, and evidence in the
[parameter provenance archive](archive/parameter_changelog_m2_m4c.md).
Change a value only with the reasoned governance required by
[scientific Rule 2](instructions/scientific-integrity.md#architectural-integrity--parameter-discipline).

## 1. Active Parameters, Bounds, and Guards

- **`reserve_cap` ($E_{\max}$)**
  - Value: `ReserveCap::HorizonDerived`, $W_{\text{obs}} = t_{\text{juv}} + 2 W_{\text{diag}}$ (`256` at defaults), `trace_discount`-smoothed
    `smoothed_drain_rate` retention
  - Class: Derived
  - Telemetry: `ReserveClippedCount` (`reserve_clipped_count`), `ReserveClippedBits` (`reserve_clipped_bits`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-001).

- **`mismatch_loss_floor`**
  - Value: `1e-12`
  - Class: Numerical guard
  - Telemetry: `ReserveCapMismatchFloored` (`reserve_mismatch_floored`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-002).

- **`max_nodes` / `effective_max_nodes`**
  - Value: `GrowthConfig::max_nodes` (`32`) for $K \le 1$;
    $K \cdot \max(N_{\max}, (2\tau_{\text{deep}} + 8) + \mathbb{I}\{\text{redundancy\_sprouting}\}(\tau_{\text{deep}} + \text{COMPARATOR\_PRIMITIVE\_COUNT} + 2))$
    (`32 K` when `!redundancy_sprouting`; `48 K` = `144` at $K=3$ when `redundancy_sprouting`) for $K > 1$
  - Class: Derived / Compute guardrail
  - Telemetry: `SproutBlockedMaxNodes` (`sprout_blocked_max_nodes`, once per failed band proposal when `best_circuit.is_none()`; per-period in
    `evaluate_ring_period`; marks case `Excluded`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-003).

- **`obs_capacity` ($W_{\text{obs}}(k)$, `observation_horizon_for_width`)**
  - Value: $t_{\text{juv}} + 2 W_{\text{diag}}(k)$ (`256` at $k \in \{1, 2\}$, `384` at $k = 4$, `640` at $k = 8$ under `PrequentialKt`; `256` under `LegacyFixedScaffolding`)
  - Class: Derived (`DR #66`, `UMQ-2`)
  - Telemetry: `CandidateUndecidable` (`candidate_undecidable`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-004).

- **`max_reactive_lag` ($\tau_{\max}$)**
  - Value: `3`
  - Class: Search bound (`DR #59`: disposition `(a)`, retained)
  - Telemetry: `LagHorizonBound` (`lag_horizon_bound`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-005).

- **`candidate_feature_cap`**
  - Value: `6`
  - Class: Search bound (`DR #59`: disposition `(a)`, retained)
  - Telemetry: `CandidateListTruncated` (`candidate_list_truncated`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-006).

- **`min_ring_period`, `max_ring_period`**
  - Value: `2..=6`
  - Class: Search bound (`DR #59`: disposition `(a)`, retained)
  - Telemetry: `RingPeriodBound` (`ring_period_bound`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-007).

- **`mdl_tie_break_eps`**
  - Value: `1e-9`
  - Class: Numerical guard
  - Telemetry: None (order-preserving determinism)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-008).

- **`sensitivity_sample_count`**
  - Value: `8`
  - Class: Pre-registered
  - Telemetry: Deterministic budgeted trace (exact at $k \le 4$)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-009).

- **`EXACT_SENSITIVITY_MAX_BITS`**
  - Value: `4`
  - Class: Search / compute bound
  - Telemetry: Exact $2^k - 1$ enumeration for $k \le 4$; $k > 4$ uses `SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8` (`DR #66`, `UMQ-4`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-010).

- **`EXACT_RECONVERGENT_SENSITIVITY_MAX_BITS` & algebraic tree fast-path (`DR #66`, `UMQ-4`)**
  - Value: `8` (`SensitivityEvaluationMode::ExactAlgebraicAndReconvergentK8`, default; `SampledAboveMaxBitsOverride` audit-only)
  - Class: Derived (`1`-pass algebraic tree fast-path over `{Add, Sub, Split}*[Mul | Eqz]?` for $5 \le k \le 64$; exact $2^k - 1$ fallback up to $k = 8$; deterministic `sample_count = 8` for reconvergent/chained cones at $k > 8$)
  - Telemetry: Audited `sensitivity_node_evals` matching `exact_wake_sensitivity_node_evals_with_mode` (`src/structural/sensitivity.rs`, `sensitivity_tree.rs`)

- **`RING_SIM_SENSITIVITY_SAMPLES`**
  - Value: `4`
  - Class: Search bound
  - Telemetry: Deterministic internal replay
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-011).

- **`SMALL_CONST_CANDIDATE_CAP`**
  - Value: `3`
  - Class: Search bound
  - Telemetry: Candidate enumeration bound
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-012).

- **`juvenile_ticks` ($t_{\text{juv,min}}$)**
  - Value: `128` (`2 * W_diag`)
  - Class: Milestone-scoped scaffolding (M1) $\to$ statistical floor ($t_{\text{juv,min}}$) in `M2b`
  - Telemetry: N/A (per-node countdown floor)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-013).

- **`DiagnosticLaw`, `ResidualFeedbackMode`, `derived_min_match_gain`, & `derived_active_target_eval_floor` (`DR #66`–`#66e`, `UMQ-2`)**
  - Value: `DiagnosticLaw::PrequentialKt` (default; `LegacyFixedScaffolding` deleted Phase 7a); `ResidualFeedbackMode::Graded` (default; `BinaryMatchMismatch` for `G5.3b`); `derived_min_match_gain(W, k)` $= \max(\lceil \log_2 |\mathcal{P}| / k \rceil, \lceil \sqrt{W \cdot 2^{-k}(1 - 2^{-k})} \rceil, 1)$ (`4` at $k\in\{1,2\}, W=64$; `3` at $k=4, W=128$; `1` at $k=8, W=256$; `candidate_passes_diagnostic`, `match_gain = max(cond_mg, best_shift_mg)` from `r_tilde`, `const_facts + k + log2|P|` at $k>1$); $L_{\text{eff,base}} = \min(L_{\text{base}}, N k_{\text{eff}})$ (`!cell_has_repeat` $\implies \sum_{t \in T_x} \text{marg\_surprisal}[t]$); `1.0 ×` Kraft-valid `pool_index_code_bits`; 1D `Eqz` channels; `DR #66e` $k \ge 3$ Kraft-valid 6th affine singleton mixture component (`infer_modal_ring_slope` $O(W)$ 2-adic Newton-Hensel modal estimator with `+k` bits slope code length $L_{\text{affine}} = k + L_{\text{KT}}(\tilde{r} - \hat{a} f_0)$ and `CandidateMotif::Affine` synthesis at full $L(C)$); Stage-2 Joint MDL tie-break (`ring_beats_reactive_mdl`); multi-port `rank_macro_binding_features` (`candidate_feature_cap = 6`); and width-aware `derived_active_target_eval_floor` $= T N_{\text{act}} (1 + 2 C(k)) + R_3(T, N_{\text{act}}) + P_{\text{search}} E_{\text{search,port}}(k)$ (`N_act = min(max_nodes, target_ports * (deepening_max_lag + 2))`, `P_search = max(channels, target_ports)`, `target_envelope_growth_config()` `SleepSchedule::ConsistencyOnly`) flooring `Arm B`/`C` (`cap_b`, `cap_c`, `ref_ab`, `ref_a`)
  - Class: Derived (sequential KT over $1 \le k \le 64$, uniform mixture + 1D/2D `Eqz`, `1.0×` $\Delta L_{\text{index}}(X)$, discrete Bayes solvency, Joint MDL arbitration, and width-aware envelope floor)
  - Telemetry: `ResidualDiagnostics` (`diagnostics/`, `growth/mod.rs`), `PairedTransferCaseOutcome` (`envelope.rs`)

- **`diagnostic_window` ($W_{\text{diag}}(k)$, `effective_diagnostic_window`) & `DiagnosticBuffer` capacity**
  - Value: `diagnostic_window = 64` baseline at $k \in \{1, 2\}$; $W_{\text{diag}}(k) = 64 \cdot \max(1, \lceil k / 2 \rceil)$ (`128` at $k = 4$, `256` at $k = 8$); `DiagnosticBuffer` capacity `diagnostic_buffer_capacity_for_width` $= W_{\text{diag}}(k)$ (`64`/`64`/`128`/`256`, exact `1 × W_diag(k)`) under `PrequentialKt`
  - Class: Derived scaling law (`DR #66`/`#66b`, `UMQ-2`; reduces to `64` under `LegacyFixedScaffolding`)
  - Telemetry: Per-port `DiagnosticBuffer`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-014).

- **`sprout_interval`**
  - Value: `32`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: N/A (per-port cadence)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-015).

- **`mi_threshold_bits`, `min_match_gain`**
  - Value: `0.05`, `4` (**Superseded by `DiagnosticLaw::PrequentialKt` (`DR #66`)**; never consulted under `PrequentialKt`, retained solely for `LegacyFixedScaffolding` in Phase 2 and deleted in Phase 7a)
  - Class: Retired scaffolding under `PrequentialKt` (`DR #66`)
  - Telemetry: `CandidateUndecidable` / below-threshold rejections (legacy mode only)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-016).

- **`initial_energy`**
  - Value: `4.0`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: Exact conservation in [`live.rs`](../src/structural/live.rs)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-017).

- **`trace_discount` ($\gamma$)**
  - Value: `0.90`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: Bounded trace clamp $\le 1.0$
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-018).

- **Miller–Madow alphabet support**
  - Value: Empirical support (**Superseded by `DiagnosticLaw::PrequentialKt` (`DR #66`)**; replaced by exact sequential conditional KT + mixture + $\Delta L_{\text{index}}(X)$)
  - Class: Retired under `PrequentialKt` (legacy mode only)
  - Telemetry: None (analytic bias subtraction)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-019).

- **KT prior mass in $\hat{q}$**
  - Value: $\frac{1}{2} \cdot 2^k$ pseudo-counts
  - Class: Derived
  - Telemetry: None (analytic identity)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-020).

- **`Stage-gate pooled & stratified statistics`**
  - Value: Option A (`StratifiedGateAudit`: `Clean` $\varepsilon = 0$ vs. `Noisy` $\varepsilon > 0$, per-task FWER binomial & homogeneity at
    `0.01 / M_stratum`, per-seed `Clean` conjunction, plus macro 99% Clopper–Pearson + 1% homogeneity with Cochran $E_{\min} \ge 5$ / `100,000`-rep
    conditional permutation fallback); Option B (`100`-seed `5 × 20` confirmation & holdout banks for M3 v2 / M4a+); Option D (finite
    `tail_metrics` via `update_max_finite` / `update_min_finite`)
  - Class: Derived
  - Telemetry: `StratifiedGateAudit`, `PerTaskGateResult`, `tail_metrics`, `BankDistributionSummary::p_value`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-021).

- **`COCHRAN_MIN_EXPECTED_CELL_COUNT` / `CONDITIONAL_PERMUTATION_REPLICATES`**
  - Value: `5.0` / `100_000` (seeded via `ChaCha8Rng::seed_from_u64(0)`)
  - Class: Derived / Numerical statistical guard
  - Telemetry: `BankDistributionSummary::p_value`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-022).

- **`effective_juvenile_ticks` (`d2-A`)**
  - Value: `juvenile_ticks` ($d_{\text{cone}} \le \tau_{\max}$);
    $d_{\text{cone}} + \lceil t_{\text{juv}} \gamma^{-(d_{\text{cone}}-\tau_{\max})} \frac{1-\gamma^{d_{\text{cone}}}}{1-\gamma^{\tau_{\max}}} \rceil$
    ($d_{\text{cone}} > \tau_{\max}$)
  - Class: Derived
  - Telemetry: N/A (per-node `juvenile_ticks`, `CandidateUndecidable`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-023).

- **`J_mat` amortization & `rank_scale` (`2-a`)**
  - Value: $\max(1, \text{juvenile\_ticks} / W_{\text{diag}})$ (`2.0` at defaults for $K > 1$ or $d_{\text{cone}} > \tau_{\max}$; `1.0` at
    $K=1, d \le 3$)
  - Class: Derived
  - Telemetry: Candidate MDL rejection (`e_cand > 0`, `!epoch1_scaffold_bypass`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-024).

- **`ring_identity_input_weights` active zero credit (`3-a`)**
  - Value: `Add`: `raw[j] = input_active[j]` whenever `values[j] == 0`; `Sub`: `raw[1] = input_active[1]` when `values[1] == 0` (+ `raw[0]` if
    `values[0] == 0`)
  - Class: Derived
  - Telemetry: Starvation pruning (`starved_nodes`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-025).

- **Sibling-port non-regression guard (`4-a`)**
  - Value: Reject candidate if any driven sibling port $q \ne p_{\text{out}}$ has $e_{\text{cand}}[q] > e_{\text{curr}}[q]$
  - Class: Derived
  - Telemetry: Candidate MDL/regression rejection
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-026).

- **`deepening_max_lag` ($\tau_{\text{deep}}$)**
  - Value: `12` (progressive bands `(3..=6] -> (6..=12]`, $\le W_{\text{diag}}/2$)
  - Class: Search bound
  - Telemetry: `LagDeepeningSteps` (`lag_deepening_steps`), `LagHorizonBound` (`lag_horizon_bound`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-027).

- **Per-port replay budget slice**
  - Value: Cumulative fair share `total_budget / num_ports` + bounded idle-port surplus pool, clamped to `budget.remaining()`
  - Class: Derived
  - Telemetry: `SproutBudgetExhausted` (`sprout_budget_exhausted` = `replay_budget_exhausted` + `eval_cap_exhausted` + `episode_envelope_exhausted` + `surgery_cap_exhausted`; this slice binds as `replay_budget_exhausted`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-028).

- **`CandidateMotif::NegAddConst(u, c)`**
  - Value: Materialized as `Sub(ConstLoop(c), u)` for $k > 1$ over existing `SMALL_CONST_CANDIDATE_CAP` + `constant_offset`
  - Class: Primitive motif expansion (zero new numeric constants)
  - Telemetry: Existing sprout / `L(C)` accounting
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-029).

- **Cross-channel Epoch-1 selection (`C1-a`)**
  - Value: `best_same` (`c == out_port`, `is_1_op` priority) vs. `best_cross` (`c != out_port`, pure `j_cand`), compared by `j_cand`
  - Class: Pre-registered structural policy
  - Telemetry: Existing sprout / M1 golden traces
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-030).

- **`TicksPerHop` causal arm-lag rule**
  - Value: Strict `edge.hops == 1` everywhere; exact arm lag $d_{\text{arm}} = 1 + h_{\text{arm}} + 2 n_{\text{delay}}$ with hop-skew compensation
  - Class: Derived
  - Telemetry: Existing sprout / `wire_hop_register_count`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-031).

- **Deferred lossy Stage-0 sprout across deepening**
  - Value: When `can_deepen_eligible`, lossy Stage-0 (`e_cand > 0`) defers across `Stage 2b` + `Stage 2c`; `e_cand == 0` commits immediately;
    `lag_horizon_bound` fires only if `!sprouted`
  - Class: Derived structural selection
  - Telemetry: `LagHorizonBound`, `LagDeepeningSteps`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-032).

- **`M2A_HOLDOUT_SEED_START` / `END`**
  - Value: `30_000..=30_019` (executed once at `aa6fb6d`; `10_000..=10_019` M1 untouched; `40_000..=40_019` executed once at `b211afa` for `M2b`)
  - Class: Pre-registered
  - Telemetry: CLI `--holdout` guard
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-033).

- **`DEFAULT_M2A_HORIZON` / `WARMUP` / `BUDGET`**
  - Value: `2_000` / `500` / `200_000`
  - Class: Pre-registered
  - Telemetry: `Scorecard::candidate_replay_ticks_consumed`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-034).

- **`G2A.4b` `CausalReactiveOracle` bound**
  - Value: Per-seed `abs(kt_learner - kt_oracle) <= 0.040` AND bank/pooled task mean `abs(E[kt] - H_reactive) <= 0.040`
  - Class: Pre-registered oracle bound
  - Telemetry: `max_g2a4b_mean_h_reactive_dev_bits`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-035).

- **`G2A.5` exact-parity & multi-seed margin rule (`Rec 5-a`)**
  - Value: Per-seed vs `RandomSearch`/`CGP`: margin `>= 0.25` OR `100%` clean parity (`abs(delta_kt) <= 1e-6`); pooled mean margin `>= 0.25` for
    `total > 1`
  - Class: Pre-registered acceptance rule
  - Telemetry: `min_required_mean_margin_bits`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-036).

- **`CrossChannelCtwBaseline` context bound & metering**
  - Value: `symbol_context_depth = 9`, `max_interleaved_bit_depth = 64` (`(9 * K * k).clamp(4, 64)`); `BudgetAccountingMode::ContextTreeDepthSteps`
    (`bit_depth` ticks/step in `observe()`, `0` in `predict()`)
  - Class: Pre-registered (baseline only)
  - Telemetry: `Scorecard::candidate_replay_ticks_consumed`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-037).

- **`RnnBaseline` reference config, init, & metering**
  - Value: 1-layer `tanh` Elman (`hidden_size = 16`, `bptt_len = 16`, `lr = 0.05`, `TBPTT(1, 16)`), one-hot $K \cdot 2^k$, $K$ softmax heads, Glorot
    uniform init, zero biases, unclipped; `BudgetAccountingMode::BpttUnrollSteps`
  - Class: Pre-registered / Derived init (baseline only)
  - Telemetry: `Scorecard::candidate_replay_ticks_consumed`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-038).

- **`MAX_RNN_ONE_HOT_WIDTH_BITS`**
  - Value: `8` ($2^k \le 256$ per channel)
  - Class: Compute / width guard (baseline only)
  - Telemetry: Deterministic `ConfigRunError` if $k > 8$
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-039).

- **`redundancy_sprouting`**
  - Value: `true` (default; `false` for Charter §8 ablation)
  - Class: Pre-registered structural policy
  - Telemetry: `redundancy_sprout_events`, `active_comparator_count`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-040).

- **`COMPARATOR_PRIMITIVE_COUNT`, `effective_comparator_juvenile_ticks` & two-clause per-node debt amortization (`M2B-B1` & `M2B-C1`)**
  - Value: `2` (`\|[Sub, Eqz]\|`); uniform Stage-2/3
    $t_{\text{juv}}(V_{\text{new}}) = \max(t_{\text{base}}, d_{\text{cone}} + \max_{v \in V_{\text{new}}} \lceil \Delta L_v / \hat{r}_v^+ \rceil)$
    subject to $t_{\text{cone}} \le 2 W_{\text{obs}}$ (`512`) and
    $t_{\text{juv}} \le \lceil 2 W_{\text{obs}} \max(t_{\text{base}} / t_{\text{juv,min}}, Z_{\text{tot}}) \rceil$ (`endowment = new_nodes *
    initial_energy`, `amort_scale = 2.0`, `obs_full` guard on `stage3_exhausted`)
  - Class: Derived scaling law (zero free parameters)
  - Telemetry: `CandidateUndecidable` (`candidate_undecidable`, forwarded across Pass 1 & Pass 2)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-041).

- **Epistemic comparator wake/sleep scoring & $\iota(a, b)$**
  - Value: Wake: `alt(t)` vs `truth[p]` under $P_{\text{null}}^{(p)}$; Sleep: `alt(t) == primary(t)` under frozen $P_{\text{null}}^{(p)}$ with
    $\iota(a, b) = \frac{1}{\lvert C_a \cap C_b \rvert + 1}$ on hit, `1.0` on miss
  - Class: Derived / Pre-registered Charter rule
  - Telemetry: `comparator_agreement_ticks`, `comparator_disagreement_ticks`, `cumulative_comparator_flux`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-042).

- **Strict causal-support disjointness, clean-port exactness & single-backup trigger**
  - Value: $\mathcal{V}_{\text{alt}} \cap \mathcal{V}_{\text{excl}} = \emptyset$,
    $\mathcal{L}_{\text{alt}} \cap \mathcal{L}_{\text{excl}} = \emptyset$; Tier 1 ($C_{\text{alt}} \cap C_{\text{primary}} = \emptyset$) > Tier 2;
    triggers at `derivations == 1` (`== 2` only on persistent disagreement); `∀ q: e_cand[q] <= e_curr[q]` & (`e_curr[p] == 0 => e_alt_diag == 0`)
  - Class: Derived structural policy (zero new constants)
  - Telemetry: `redundancy_sprout_events`, `SproutBlockedMaxNodes`, `SproutBudgetExhausted` (split: `replay_budget_exhausted`, `eval_cap_exhausted`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-043).

- **Dual-timescale wake handoff, `W_obs` refutation & 1-sided bankruptcy excision**
  - Value: Step A handoff (`W_diag = 64`): `e_alt < e_primary` &
    $\sum_{W_{\text{diag}}} (r_{\text{alt}} - r_{\text{primary}}) > \Delta L_{\text{comp}}$; Step B prune $d$ over `W_obs` (`256`) **or** 1-sided
    comparator bankruptcy (`len >= W_diag`, `disagree(W_diag) >= min_match_gain`, `flux_worse <= 0 < flux_peer(W_diag)`, unstarved peer)
  - Class: Derived (reuses `W_diag`, `W_obs`, `min_match_gain`, `Delta L_comp`)
  - Telemetry: `driver_handoff_events`, `disagreement_prune_events`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-044).

- **`ExcisionMode` & `M3-E1` target-anchored causal reachability + `W_diag` ring-identity bypass**
  - Value: `ExcisionMode::{VerifiedLocalExcision, BaselineD1b1}`; frame sensitivity requires backward reachability from `BoundaryOut` or
    `ComparatorSite::eqz_node` with non-zero `ring_identity_input_weights`; mature nodes emitting `0` (`Add`, `Sub.in(1)`, `Mul`) or `1` (`Mul`)
    over `W_diag` (`64`) frames (or recency $\le \gamma^{W_{\text{diag}}}$) trigger operator bypass in `build_pruned_circuit`
  - Class: Derived structural law / ablation toggle (reuses `W_diag = 64`, `gamma = 0.90`)
  - Telemetry: `idle_prune_events`, `starvation_prune_events`, `local_excision_events`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-045).

- **`M3-E2` Verified Local Pass-Through Excision**
  - Value: Bypasses mature primary-cone subgraph $v \to x \in \text{UpstreamCone}(v)$ iff: (i) `val(v, t) == val(x, t)` over `W_diag` (`64`), (ii)
    exhaustive truth-table equivalence $v(\mathbf{z}) \equiv x(\mathbf{z})$ over $(2^k)^{\lvert \mathcal{I}_{\text{free}} \rvert}$ ($\lvert
    \mathcal{I}_{\text{free}} \rvert \le \text{EXACT\_SENSITIVITY\_MAX\_BITS} = 4, k \le 4$) or bounded joint-state + replay proof, (iii)
    $L(C') < L(C)$, and (iv) `ComparatorSite::eqz_node` trajectories preserved
  - Class: Derived structural law (zero free parameters)
  - Telemetry: `local_excision_events`, `idle_prune_events`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-046).

- **`exogenous_injection_bits` (`M3-E3`) & `port_scored_last_observe`**
  - Value: Cumulative prepaid marginal code bits $\Delta L_{\text{inj}} = L(C_{\text{post}}) - L(C_{\text{pre}})$ credited for
    `InjectionMode::Established` edits (`0.0` in `Juvenile` & normal runs); `port_scored_last_observe(p)` mirrors active
    `is_driven && has_causal_ancestry` scoring in `observe`
  - Class: Derived conservation telemetry
  - Telemetry: `exogenous_injection_bits` (`#[serde(default)]`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-047).

- **`stage2_exhausted` post-settlement preservation invariants**
  - Value: Preserves `stage2_exhausted` whenever a driven null-beating primary predictor remains (`clear_changed_ports_internal` when
    `!reset_scorer_counts && is_port_driven`; `commit_redundancy_sprout` `autonomous_ring.is_none()`; `apply_external_edit` driven ports;
    `surviving_driver_beats_null` across `perform_comparator_handoff` & `excise_port_comparator`); reopens only if driver is lost or
    `q_hat <= p_null`
  - Class: Derived state-machine invariant (`#13.1`, `#15`, `#17`, `#35`)
  - Telemetry: `SproutBlockedMaxNodes`, `lag_deepening_steps`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-048).

- **`SleepSchedule`**
  - Value: `None` (default), `ConsistencyOnly` (`S-A`), `ConsistencyReplay` (`S-B`)
  - Class: Configuration
  - Telemetry: `sleep_segments_executed`, `sleep_segment_skipped_no_scoreable_comparator`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-049).

- **`W_wake`, `W_sleep`**
  - Value: $W_{\text{wake}} = W_{\text{obs}}$, $W_{\text{sleep}} = W_{\text{obs}}$ (`256` at defaults; `sleep_window_override` descriptive-only in
    `M4a-0`)
  - Class: Derived
  - Telemetry: `sleep_segments_executed`, `sleep_segment_skipped_no_scoreable_comparator`, `facts_forgone`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-050).

- **`fact_buffer_capacity`**
  - Value: $W_{\text{obs}} / 2$ (`128` frames at defaults)
  - Class: Derived
  - Telemetry: `FactBufferEvictions` (`fact_buffer_evictions`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-051).

- **`R3` prediction-consistent sleep entry (`consistent_len`)**
  - Value: $d_{\text{cone}} + 1$ (reactive) or $d_{\text{closed\_loop}} + 1$ (cross-channel or lone 2-route comparator) over same-epoch `FactBuffer`
    frames, with metered warmup and `I3` wake snapshot restore
  - Class: Derived (zero free constants)
  - Telemetry: `live_step_node_evals`, `sleep_comparator_suspended_ungrounded`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-052).

- **`R4` transitive closed-loop grounding & cross-port homogeneity**
  - Value: `(full_closure & !grounded_mask) == 0` via `closed_loop_channel_closure` ($\hat{q}_c > p_{\text{null},c}$), two-sided zero-bit
    `two_sample_kt_match_test` cross-port consistency homogeneity guard, and `S-B` loopback suspension of ungrounded comparators
  - Class: Derived (reuses $\hat{q}_c > p_{\text{null},c}$ & zero-bit KT)
  - Telemetry: `SleepComparatorSuspendedUngrounded` (`sleep_comparator_suspended_ungrounded`), `max_suspended_comparator_ticks`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-053).

- **`R5(a)` fact-support solvency, `alt` exoneration & reference immunity**
  - Value: Primary excision requires `buffer_net_bits_primary <= 0.0 && buffer_net_bits_alt > 0.0`; `alt` exoneration suspends comparator when
    `ones_alt > ones_pri && buffer_net_bits_alt > buffer_net_bits_primary`; `r5a_primary_at_fault` gates reference-branch drain immunity
  - Class: Derived (zero-bit MDL solvency)
  - Telemetry: `sleep_excisions`, `sleep_starvation_excisions`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-054).

- **`R5(b)` order-$d_{\text{cone}}$ two-sample KT match test**
  - Value: Two-sample KT code length at context order $d = d_{\text{cone}}$; port fails iff splitting free-run vs replayed sequences saves $> 0$
    bits
  - Class: Derived (zero free threshold)
  - Telemetry: `SleepMatchFailures` (`sleep_match_failures`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-055).

- **`R5(c)` Popperian deterministic loopback refutation**
  - Value: Escrows positive sleep agreement flux per comparator in `S-A`/`S-B` and voids it whenever `segment_loopback_disagreements[m] > 0` ($\ge
    1$ deterministic disagreement); `S-B` adds retroactive `Step 3` replay disagreement debits and persistent `sleep_port_consensus`
  - Class: Derived (Popperian asymmetry; zero threshold)
  - Telemetry: `sleep_excisions`, `sleep_starvation_excisions`, `I4` audit trace
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-056).

- **`I6` sleep pause of `juvenile_ticks` & `smoothed_drain_rate`**
  - Value: Freezes `juvenile_ticks` countdown (`pause_juvenile_countdown = true`) and `smoothed_drain_rate` updates during `run_sleep_segment`
  - Class: Derived (`I6` corollary)
  - Telemetry: `i6_violations`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-057).

- **`R2` paired wake envelope & zero-flux sleep sensitivity skip**
  - Value: Equal substrate ticks ($T_{\text{total}}$) + paired wake-only node-eval cap `max_episode_node_evals` across growth and surgery
    (`can_afford_extra_node_evals`), plus `counterfactual_sensitivity_sleep_masked_audited` skipping zero-flux outputs/latches/comparators
  - Class: Pre-registered accounting & Derived budget cap
  - Telemetry: `ComputeLedger` (`live_step_node_evals`, `candidate_replay_node_evals`, `sensitivity_node_evals`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-058).

- **`ConsolidationWorkRates::canonical_v1`**
  - Value: Unit `1:1` simulator/graph-op equivalence across all 12 consolidation operation rates
  - Class: Pre-registered accounting (`G4B.1`, `DR #52`, `DR #53` Option 1)
  - Telemetry: `consolidation_node_evals`, `consolidation_budget_exhausted`, `charged_*`, `live_state_search_node_steps`, `mdl_replay_node_steps`,
    `gate_check_graph_ops`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-059).

- **Two-stage $S_m$-invariant diagonal semantic probe + cached `out_perm`**
  - Value: Stage-1 symmetric stream `x_0=...=x_{m-1}` + in-memory `out_perm` min; Stage-2 full `m!` only on Stage-1 collisions
  - Class: Derived structural equivalence reduction (zero free parameters)
  - Telemetry: `semantic_probe_ticks_total`, `semantic_probe_node_steps`, `charged_semantic_probe_evals`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-060).

- **`last_completed_consolidation_key`**
  - Value: `(structure_epoch, comp_count, active_palette.len(), promotions_committed, comp_elig_sig)`
  - Class: Derived memoization invariant (zero free parameters)
  - Telemetry: `consolidation_node_evals`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-061).

- **`COMMON_EVAL_WARMUP_TICKS`, `COMMON_EVAL_WINDOW_TICKS`**
  - Value: `64` (`W_diag`), `256` (`W_obs`), horizons `[128, 256, 512]`
  - Class: Derived (reuses `W_diag`, `W_obs`, Plan §3.1)
  - Telemetry: `common_stream_digest_all_identical`, `eval_horizon_sensitivity`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-062).

- **`G4B.1`–`G4B.4b` Pre-Registered Gate Thresholds (`DR #53` / `DR #55` / `DR #66d`)**
  - Value: `G4B.1`: universal exact construction & `raw_C <= max(raw_A, raw_B)` containment `1.0` (`max_i4_err <= 1e-11`, `dt/i2/i6/i7/floored == 0`,
    `3/3 CT`), hindsight wake parity `G4B1_CLEAN_TARGET_RATE = 1.0` (`Clean`, `exact_mode = true`) & `G4B1_NOISY_TARGET_RATE = 0.98` (`Noisy`,
    `g4b1_raw_ratio_c_p95 <= 1.0`, `DR #55`); `G4B.2`: `1.0`; `G4B.3`: `clean = 0.90` (`Period6:k1`), `noisy = 0.010` (`Period6:k1`, `M_noisy = 1`;
    `SP:MV_Periodic:k2:noisy` removed from `G4B3_NOISY_GATED_TASKS` & `>= 1` H7 assertion per `DR #66d` Ruling 2b while remaining executed and
    strictly gated under `G4B.1`, `G4B.2`, `G4B.4`, NOT in `G4B3_SPECIFICITY_ZERO_TASKS` [`SP:MV_Lfsr:k2:clean`, `SP:Period6_LagRedundancy:k2:clean`]);
    `G4B.4a`: `clean = 1.0`, `noisy = 0.90` (`1e-9` IEEE guard, `p05 >= -1e-9`);
    `G4B.4b`: `clean = 0.90` (`Period6:k1`)
  - Class: Pre-registered (`Charter §2.8`, Rule 9, `DR #53` kept verbatim under `DR #54`; `G4B.1` causal online split + `Plan §2` noisy `R2`
    qualification under `DR #55`)
  - Telemetry: `StratifiedGateAudit`, finite `tail_metrics` (`g4b1_consolidation_excess_over_max_ab_max`, `g4b1_raw_overrun_episodes`, no `NaN`/`Infinity`/`null`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-063).

- **`M4B_HOLDOUT_BANK` & Exploratory Seed Guard**
  - Value: `HOLDOUT_BANKS` permanently closes `20_300..=20_399` (`DR #54`), `20_400..=20_499` (`DR #56`), **`20_500..=20_599` (`M4b_Conf_v3`)**, and
    **`60_100..=60_199` (`M4b` holdout, consumed once at `65a6a2b` under `S3` `#53`)** unconditionally (`allow_with_flag: false`, rejecting even
    `--holdout`); `M4B_EXPLORATORY_BLOCKED_BANKS`: `2_220..=2_419`, `2_420..=2_619`, `20_300..=20_399`, `20_400..=20_499`, `20_500..=20_599`,
    `60_100..=60_199` (`false`)
  - Class: Pre-registered holdout governance (`Charter §2.8`, `DR #53`–`#56`, Phase 5)
  - Telemetry: CLI exit refusal (`unconditionally forbidden`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-064).

- **`DR #54` `(A1)`–`(A3)` Case-A Explorer & Reserve Guards**
  - Value: `(A1)` `compute_suspended_comparator_reachability` (`V+E` charged); `(A2)` single-pass Occam `(m+p, nodes, delays, key)` + per-arity size
    tier; `(A3)` anytime `break` preserving `verified_pair_certs` + `downstream_reserve_evals` (`2*pre_graph_ops + 2*replay_est +
    8*semantic_probe_ticks*pre_nodes`) + lazy `pre_replay`
  - Class: Derived structural ordering & budget bounds (`DR #54`, zero magic numbers)
  - Telemetry: `cones_filtered_gate1_route`, `stopped_for_downstream_reserve`, `promotions_rejected_gate1_loopback`,
    `consolidation_budget_exhausted`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-065).

- **`ExhaustedConsolidationBackoff` (`last_exhausted_consolidation_budget`)**
  - Value: Derived exact shortfall (`used_evals + (postS - preS)*(2*rem_ticks + 1) + extra_r3`) or `2x` previous tried cap floored by one Gate-(iii)
    replay
  - Class: Derived exact budget/reserve algebra (`DR #54`, zero magic numbers)
  - Telemetry: `consolidation_budget_exhausted`, `consolidation_node_evals`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4c.md#parameter-066).

- **M6 lock and refutation laws** (`src/structural/interventions.rs`, `DR #69`)
  - Value: lock at `S_t >= h*(k) = k W + sum_{i<W} log2((i+1/2)/(i+2^k/2))`, `W = W_diag(k)` (60.17 / 118.15 / 470.66 bits at `k` = 1 / 2 / 4); KT prior `1/2`; refutation at `Lambda >= L(H) + log2 j(j+1)`; counted ticks `s(H) = 1 +` widest read lag apart
  - Class: Derived (`69.2`: an error-free run of `W` meets `h*`; `69.4`: Ville bound, `sum 1/(j(j+1)) = 1`)
  - Test identity (`70.20`): `H` and `L(H)` bypass every `Split`; an edit that keeps this law on the port keeps its test and verdict, any other opens test `j + 1` with fresh counts. Cones match one to one, raw signature first
  - Telemetry: `lock_guard_short_buffer`, `lock_blocked_by_growth_guard`, `refutation_span_unbounded` (a failure), `refutation_cones_lost_split` (a guard, must be 0)
- **M6 query planner** (`src/structural/learner/action_ops.rs`): probes wait for the last read of the sample; capped by the twin's node evals less the live reserve
  - Class: Derived; stream arms 100/101 are identifiers. Telemetry: `action_query_budget_exhausted`, `refutation_actuation_failed`
  - `C4` (`query_ops.rs`, `70.12`): a query on each tick while port 0 is locked; least-observed issued symbol (`I-Rand`: uniform, `I`'s count); no constant, no node evals
- **M6 `CounterexampleBuffer`** (per scored port, `69.5`)
  - Value: capacity `floor(T_wake / W_diag(k))`, `T_wake` = episode horizon (31 / 31 / 15 at 2000); context `W_obs(k)`; tail `deepening_max_lag + 1` (`70.16`)
  - Class: Derived (a refutation resets the lock, which needs `W_diag` scored ticks to return)
  - Exclusion (`69.6`, `70.17`, `70.21`), every edit, removals too: refuted signature or the `69.4` law on a stored entry; both bypass `Split`; price `min(L(H'), L(H_j))` if `H'` predicts as `H_j` there; unpaid: not committed
  - Telemetry: `counterexample_buffer_evictions` (must be 0), `removal_gate_unpaid` (same), `counterexample_rejections`, `counterexamples_stored`
- **M6 override masking** (`src/structural/learner/masking.rs`, `69.6`, `69.8`)
  - Value: `FactBuffer` withholds ticks `t..=t+L+1` (`L = deepening_max_lag`), then restarts; a masked port does not grow while `obs_window` holds the tick
  - Class: Derived (tap `tau` at tick `u` reads frame `u-1-tau`; ring and replay read the whole window)
  - Telemetry: `masked_port_growth_suspended_ticks` (per port), `fact_buffer_held_ticks`, `fact_buffer_restarts`
- **M6 latent pattern period** (`MIN_PATTERN_PERIOD` = 2, `MAX_PATTERN_PERIOD` = 6, `69.7`)
  - Class: Pre-registered generator constants, independent of the learner's ring search bounds

### 1.1 Verification & Harness Constants (`src/verify_m2a/`, `src/verify_m2b/`, `src/verify_m3/`, `src/verify_m4a/`, `src/verify_m4b/`, `src/verify_m4c/`)

- **Historical confirmation closure (Chief Scientist, 2026-12-06):** the canonical
  `HOLDOUT_BANKS` also unconditionally closes consumed `20_000..=20_079`
  (M1–M3 v1), `20_100..=20_199` (M3 v2), and `20_200..=20_299` (M4a).
  `20_080..=20_099` remains unreserved. Seed-range guards reject spans whose
  last seed exceeds `u64::MAX`.

- Holdout and consumed confirmation seed ranges are maintained centrally in [`HOLDOUT_BANKS`](../src/stats.rs): `10_000..=10_019` (`M1`), `30_000..=30_019` (`M2a`, `aa6fb6d`), `40_000..=40_019` (`M2b`, `b211afa`), `50_000..=50_019` (`M3 v1`, `dd13839`), `50_100..=50_199` (`M3 v2`, `2b62140`), `60_000..=60_099` (`M4a`, `0f62e2f` under `S3` `#65`), `20_300..=20_399` (`M4b` v1 conf, `d921621`, `DR #54`), `20_400..=20_499` (`M4b` v2 conf, `5103353`, `DR #56`), `20_500..=20_599` (`M4b` v3 conf, `d80ff19`), `60_100..=60_199` (`M4b` holdout, `65a6a2b` under `S3` `#53`), `20_600..=20_699` (`M4c` conf, `eefae81`), `20_800..=20_899` and `60_400..=60_499` (`M6` conf, holdout, `DR #71`), and `60_200..=60_299` (`M4c` holdout, `eefae81` under User/PI `S3`, `DR #63`) are all closed (`allow_with_flag: false`, even with `--holdout`). Retired `verify_m1` and `B5` profiler constants live in [parameter_changelog_m2_m4c.md §1.1](archive/parameter_changelog_m2_m4c.md#11-verification--profiler-harness-constants-srcverify_m2a-srcverify_m2b-srcverify_m3-srcverify_m4a--retired-verify_m1). M2a defaults remain `DEFAULT_M2A_HORIZON = 2000`, `DEFAULT_M2A_WARMUP = 500`, `DEFAULT_M2A_BUDGET = 200_000`, and `G2A4_EPSILON = 0.05`.
- **`verify-m2b` and `verify-m3` constants (closed suites):** preserved verbatim in the [M2b/M3 verification archive](archive/parameter_changelog_m2_m4c.md#m2bm3-verification-constants-moved-2026-12-23).
- **Pre-M5 diagnostic seed reservations** (`3_400..=3_519`): preserved in the [archive](archive/parameter_changelog_m2_m4c.md#pre-m5-diagnostic-seed-reservations-moved-2026-12-24).
- **M4a verification constants (`DR #50`):** Closed task/oracle constants, gate thresholds, and seed-bank details are preserved in the [M4a verification archive](archive/parameter_changelog_m2_m4c.md#m4a-verification-constants).
- **M4c (`T4` / `H8`) derived rules:** Transfer-specific behavior remains gated by `palette_transfer_enabled`; grounded-cone and comparator-free sleep constraints, 1:1 source accounting and target parity, proof-certificate validation, and the linear Level-2 reserve are detailed in the [M4c derivation archive](archive/parameter_changelog_m2_m4c.md#m4c-derived-rules).
- **M4c pre-registered gates (`DR #62`):** The closed `G4C.1`–`G4C.5` thresholds and their evidence are preserved in the same [archive](archive/parameter_changelog_m2_m4c.md#m4c-derived-rules).
- **M5 `PairedEffectTest` & `M5_HOLDOUT` thresholds (`DR #67`):** `alpha_FWER = 0.01` per stratum (`M_Clean = 38`, `M_Noisy = 32`, worst-case `k_crit = 68/100`), `delta_0 = 0.0`, `WILCOXON_EXACT_DP_MAX_N = 200`; KT non-inferiority `Clean` `delta_NI = 1e-9, pi_max = 0.10` (`M = 24`), `Noisy` `delta_NI = 0.05, pi_max = 0.15` (`M = 20`); `M5_HOLDOUT` (`60_300..=60_399`) set `allow_with_flag: true` strictly for `verify-m5 --holdout` (execution gated on Phase 6 + `S3`). Class: Pre-registered (`Charter §2.8`, `DR #67`). Telemetry: `PairedEffectSuiteAudit`, `Option D` finite tails.
- **M6 `FINGERPRINT_TICKS`** = 1024 (`src/harness/m6_eval.rs`, `71.3`): passive look-ahead of the equal-environment check
  - Class: Numerical guard; chosen, needs `>= W_obs(k)` (256 / 256 / 384). Telemetry: `rollout_env`. [Derivation](archive/parameter_changelog_m2_m4c.md#m6-roll-out-fingerprint-depth)

## 2. Structural Mechanics & Retired Baseline Items

See the [preserved structural mechanics and retired baseline inventory](archive/parameter_changelog_m2_m4c.md#2-structural-mechanics--retired-baseline-items).

### 2.1 Parameter Scaling Derivations & Deferred Rules

The complete [scaling derivations and deferred rules](archive/parameter_changelog_m2_m4c.md#21-parameter-scaling-derivations--deferred-rules)
cover horizon-derived reserves, topology and maturation limits, sibling-port and
multi-channel protection, estimator scaling, and stratified bank statistics.
Milestone-scoped scaffolding must evolve only through a reasoned derived scaling law.

## 3. Compute Profile & Measurement Tables

Historical [compute profiles and measurement tables](archive/parameter_changelog_m2_m4c.md#3-compute-profile--measurement-tables)
remain available with the underlying parameter provenance.
