# Parameter Provenance Archive (M2–M4c)

**Status:** Archived inventory detail and milestone provenance (Rule 2 of [`.github/copilot-instructions.md`](../../.github/copilot-instructions.md), migrated from retired `doc/coordinate_free_scaling_plan.md` §2.1 under Readiness `C4`; see [research_record.md §1.2](research_record_m0_m4b.md#12-archival-consolidation-of-superseded-milestone-1-pre-m2--milestone-2a-plans)).\
**Discipline:** Every tunable scalar, bound, threshold, numerical clamp, or statistical policy in `src/structural/` and `src/verify_*/` is classified here as **Derived**, **Milestone-Scoped Scaffolding**, **Pre-registered**, **Search bound**, **Compute guardrail**, or **Numerical guard**, with observable telemetry when any limit binds and concrete verification evidence. **Milestone-Scoped Scaffolding** constants are calibrated at an initial milestone's scale ($K=1, \tau \le 3$) and evolve into reasoned **Derived** scaling laws (no arbitrary magic numbers—every constant or scaling relationship must have a documented, reasoned basis) when a later milestone expands a scale axis ($\tau, K, k, N$).

---

## 1. Active Parameters, Bounds, and Guards

### Parameter 001

- **Constant:** `reserve_cap` ($E_{\max}$)
- **Value:** `ReserveCap::HorizonDerived`, $W_{\text{obs}} = t_{\text{juv}} + 2 W_{\text{diag}}$ (`256` at defaults), `trace_discount`-smoothed `smoothed_drain_rate` retention
- **Config / code path:** `EconomyConfig::reserve_cap`, `NodeEconomy::smoothed_drain_rate` ([`economy.rs`](../../src/structural/economy.rs)), `observation_horizon` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Derived
- **Derivation / justification:** [Charter §3.1.2](../foundational_research_charter_v3.md#312-metabolism), DR #31 (`Q1(a)`), M2a `3-a` ($\max(\text{drain\_rate}, \gamma \cdot \text{smoothed\_drain\_rate})$)
- **Telemetry counter:** `ReserveClippedCount` (`reserve_clipped_count`), `ReserveClippedBits` (`reserve_clipped_bits`)
- **Sensitivity / empirical evidence:** [§3.2 `B6` latency distribution](#32-b6-multi-seed-regime-shift-latency-distribution) (`143` ticks on `Alt->Const`, `239..399` ticks / `1.559x W_obs` under `eps=0.05`)
- **Implementation status:** Implemented
- **Evidence:** Commits `a47ff8d`, `22954df`; `cargo test --test regime_shift`; `structural::economy::tests::horizon_derived_reserve_cap_grounds_ceiling_from_mismatch_loss`; `structural::economy::tests::horizon_derived_reserve_cap_retains_smoothed_share_across_transient_dropouts`

### Parameter 002

- **Constant:** `mismatch_loss_floor`
- **Value:** `1e-12`
- **Config / code path:** `RESERVE_MISMATCH_DENOM_FLOOR` ([`economy.rs`](../../src/structural/economy.rs))
- **Class:** Numerical guard
- **Derivation / justification:** Prevents $\log_2((1-p_{\text{null}})/(1-q))$ division-by-zero when $q \to 1$ ([`economy.rs`](../../src/structural/economy.rs))
- **Telemetry counter:** `ReserveCapMismatchFloored` (`reserve_mismatch_floored`)
- **Sensitivity / empirical evidence:** Never triggered across 100-bank `verify-m1` sweep (`0` across `75.36M` reserve clips)
- **Implementation status:** Implemented
- **Evidence:** Commit `a47ff8d`; [`verify-m1` §3.4](#34-a5-m1-verification-results-commit-7649e2c); `cargo test --locked`

### Parameter 003

- **Constant:** `max_nodes` / `effective_max_nodes`
- **Value:** `GrowthConfig::max_nodes` (`32`) for $K \le 1$; $K \cdot \max(N_{\max}, (2\tau_{\text{deep}} + 8) + \mathbb{I}\{\text{redundancy\_sprouting}\}(\tau_{\text{deep}} + \text{COMPARATOR\_PRIMITIVE\_COUNT} + 2))$ (`32 K` when `!redundancy_sprouting`; `48 K` = `144` at $K=3$ when `redundancy_sprouting`) for $K > 1$
- **Config / code path:** `GrowthConfig::max_nodes`, `effective_max_nodes` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Derived / Compute guardrail
- **Derivation / justification:** [§2.1 Guardrail derivation](#21-parameter-scaling-derivations--deferred-rules), DR #33 (`Q3`), M2a `1-a`, M3 `Option 4B` (`#46`)
- **Telemetry counter:** `SproutBlockedMaxNodes` (`sprout_blocked_max_nodes`, once per failed band proposal when `best_circuit.is_none()`; per-period in `evaluate_ring_period`; marks case `Excluded`)
- **Sensitivity / empirical evidence:** [§3.1 `B5` scaling profile](#31-b5-compute--counter-profile-phase-0) (`K=8` solves in `18` `< 32`; `Option 4B` prevents Stage-3 $K=3$ compression/exclusions on `seeds 535, 812, 833` while keeping `K <= 1` and `!redundancy_sprouting` 100% bit-identical)
- **Implementation status:** Implemented
- **Evidence:** Commits `a47ff8d`, `a24ea1a`; `b4_max_nodes_guardrail_counts_once_without_wasting_budget`; `effective_max_nodes_and_mixed_candidate_loop_telemetry`; `multiview_k2_noisy_seeds_535_812_833_clear_stage3_without_max_nodes_block`; `b3_guardrail_binding_marks_case_excluded_and_fails_gate`

### Parameter 004

- **Constant:** `obs_capacity` ($W_{\text{obs}}$)
- **Value:** `juvenile_ticks + 2 * diagnostic_window` (`256` at defaults)
- **Config / code path:** `observation_horizon` ([`growth/mod.rs`](../../src/structural/growth/mod.rs), used in [`economy.rs`](../../src/structural/economy.rs), [`learner/mod.rs`](../../src/structural/learner/mod.rs), [`regime_shift.rs`](../../tests/regime_shift.rs))
- **Class:** Derived
- **Derivation / justification:** [§2.1 Horizon derivation](#21-parameter-scaling-derivations--deferred-rules), DR #31
- **Telemetry counter:** `CandidateUndecidable` (`candidate_undecidable`)
- **Sensitivity / empirical evidence:** Verified sufficient on M1 `NoisyAlternating` ($W^* \approx 152.9$) and [`B6`](#32-b6-multi-seed-regime-shift-latency-distribution)
- **Implementation status:** Implemented
- **Evidence:** Commits `a47ff8d`, `22954df`; single shared `observation_horizon` across economy, learner, and tests

### Parameter 005

- **Constant:** `max_reactive_lag` ($\tau_{\max}$)
- **Value:** `3`
- **Config / code path:** `GrowthConfig::max_reactive_lag` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Search bound
- **Derivation / justification:** Reclassified per DR #32 (`Q2(a)`); Stage-0 base lag before `deepening_max_lag` (`12`)
- **Telemetry counter:** `LagHorizonBound` (`lag_horizon_bound`)
- **Sensitivity / empirical evidence:** Nyquist `W_diag / 2 = 32` lags addressable in buffer; bounded to `3` at $K=1$ (`82,000` hits across 100-bank M1b, bypassed by rings) and deepened `(3..=6] -> (6..=12]` at $K > 1$
- **Implementation status:** Implemented
- **Evidence:** Commits `a47ff8d`, `e9fc185`; `structural::growth::tests::search_bound_telemetry_detects_lag_horizon_candidate_cap_and_ring_period`

### Parameter 006

- **Constant:** `candidate_feature_cap`
- **Value:** `6`
- **Config / code path:** `GrowthConfig::candidate_feature_cap` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Search bound
- **Derivation / justification:** Reclassified per DR #32 (`Q2(a)`); bounds ranked passing features evaluated per sprout band
- **Telemetry counter:** `CandidateListTruncated` (`candidate_list_truncated`)
- **Sensitivity / empirical evidence:** Validated across 100-bank M1b (`89,172` truncations) and 50-bank M2a (`2,074,633` truncations, `1000/1000` `G2A.1`–`3`)
- **Implementation status:** Implemented
- **Evidence:** Commits `a47ff8d`, `aa6fb6d`; `structural::growth::tests::search_bound_telemetry_detects_lag_horizon_candidate_cap_and_ring_period`

### Parameter 007

- **Constant:** `min_ring_period`, `max_ring_period`
- **Value:** `2..=6`
- **Config / code path:** `GrowthConfig::min_ring_period`, `GrowthConfig::max_ring_period` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Search bound
- **Derivation / justification:** Reclassified per DR #32 (`Q2(a)`); Nyquist ceiling $W_{\text{diag}}/2 = 32$, bounded to `2..=6`
- **Telemetry counter:** `RingPeriodBound` (`ring_period_bound`)
- **Sensitivity / empirical evidence:** `31` hits observed across 100-bank M1b (`0` on `0..20` and `20000..=20019`)
- **Implementation status:** Implemented
- **Evidence:** Commit `a47ff8d`; `structural::growth::tests::search_bound_telemetry_detects_lag_horizon_candidate_cap_and_ring_period`

### Parameter 008

- **Constant:** `mdl_tie_break_eps`
- **Value:** `1e-9`
- **Config / code path:** `MDL_TIE_BREAK_EPS` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Numerical guard
- **Derivation / justification:** Deterministic tie-breaking on $\Delta J$ within floating-point rounding
- **Telemetry counter:** None (order-preserving determinism)
- **Sensitivity / empirical evidence:** Audited non-test literal in `src/structural/growth/mod.rs`
- **Implementation status:** Implemented
- **Evidence:** Commit `a47ff8d`; [`growth/mod.rs`](../../src/structural/growth/mod.rs)

### Parameter 009

- **Constant:** `sensitivity_sample_count`
- **Value:** `8`
- **Config / code path:** `GrowthConfig::sensitivity_sample_count` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Pre-registered
- **Derivation / justification:** Sampled counterfactual perturbations per tick when $k > 4$ (`EXACT_SENSITIVITY_MAX_BITS`); exact below ([Charter §3.1.3](../foundational_research_charter_v3.md#313-credit-assignment-retrograde-activity-gated-flow))
- **Telemetry counter:** Deterministic budgeted trace (exact at $k \le 4$)
- **Sensitivity / empirical evidence:** Covered across M1a/M1b $k=1,2,8$ panel & `B5` sweep
- **Implementation status:** Implemented
- **Evidence:** Commit `a47ff8d`; moved into `GrowthConfig` and `ArkheLearner`

### Parameter 010

- **Constant:** `EXACT_SENSITIVITY_MAX_BITS`
- **Value:** `4`
- **Config / code path:** `EXACT_SENSITIVITY_MAX_BITS` ([`sensitivity.rs`](../../src/structural/sensitivity.rs), [`mod.rs`](../../src/structural/mod.rs))
- **Class:** Search / compute bound
- **Derivation / justification:** Enumerates all $2^k \le 16$ input patterns exhaustively for $k \le 4$; switches to sampled perturbations (`sensitivity_sample_count`) for $k > 4$
- **Telemetry counter:** Deterministic sampled trace when $k > 4$
- **Sensitivity / empirical evidence:** Exercised by $k=8$ `verify-m1a` `G1A.1` AddConst1 check
- **Implementation status:** Implemented
- **Evidence:** Commit `a47ff8d` (promoted from literal `4`); `cargo test --locked`

### Parameter 011

- **Constant:** `RING_SIM_SENSITIVITY_SAMPLES`
- **Value:** `4`
- **Config / code path:** `RING_SIM_SENSITIVITY_SAMPLES` ([`growth/mod.rs`](../../src/structural/growth/mod.rs), [`mod.rs`](../../src/structural/mod.rs))
- **Class:** Search bound
- **Derivation / justification:** Counterfactual sensitivity sample budget during `simulate_ring_juvenile_survival`
- **Telemetry counter:** Deterministic internal replay
- **Sensitivity / empirical evidence:** Exercised in autonomous delay ring selection (`G1B.2`, `G1B.4a`)
- **Implementation status:** Implemented
- **Evidence:** Commit `a47ff8d`; `structural::learner::tests::sparse_rare_event_ring_discovery_and_mdl_sign_convention`

### Parameter 012

- **Constant:** `SMALL_CONST_CANDIDATE_CAP`
- **Value:** `3`
- **Config / code path:** `SMALL_CONST_CANDIDATE_CAP` ([`growth/mod.rs`](../../src/structural/growth/mod.rs), [`mod.rs`](../../src/structural/mod.rs))
- **Class:** Search bound
- **Derivation / justification:** Caps distinct synthetic nonzero constant candidates per sparse discrete residual
- **Telemetry counter:** Candidate enumeration bound
- **Sensitivity / empirical evidence:** Audited non-test literal in [`growth/mod.rs`](../../src/structural/growth/mod.rs)
- **Implementation status:** Implemented
- **Evidence:** Commit `a47ff8d` (promoted from literal `3`); `cargo test --locked`

### Parameter 013

- **Constant:** `juvenile_ticks` ($t_{\text{juv,min}}$)
- **Value:** `128` (`2 * W_diag`)
- **Config / code path:** `EconomyConfig::juvenile_ticks` ([`economy.rs`](../../src/structural/economy.rs))
- **Class:** Milestone-scoped scaffolding (M1) $\to$ statistical floor ($t_{\text{juv,min}}$) in `M2b`
- **Derivation / justification:** [Charter §3.1.3](../foundational_research_charter_v3.md#313-credit-assignment-retrograde-activity-gated-flow), [Research record §2.5](research_record_m0_m4b.md#25-redesigned-m1a--milestone-1-attainment-sign-offs-2026-11-072026-11-08), `M2B-B1`
- **Telemetry counter:** N/A (per-node countdown floor)
- **Sensitivity / empirical evidence:** Validated across M1 (`100/100`), M2a (`50/50`), and evolved into derived per-node debt amortization (`M2B-B1` / `M2B-C1`, preserving `128` at $K=1, d \le 3$)
- **Implementation status:** Implemented (floor preserved; derived scaling in rows `34`, `52`)
- **Evidence:** Commit `7649e2c`, `220349f` ([§3.4 `A5`](#34-a5-m1-verification-results-commit-7649e2c))

### Parameter 014

- **Constant:** `diagnostic_window` ($W_{\text{diag}}$)
- **Value:** `64`
- **Config / code path:** `GrowthConfig::diagnostic_window` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Milestone-scoped scaffolding (M1)
- **Derivation / justification:** [§2.1 M5 estimator scaling](#21-parameter-scaling-derivations--deferred-rules), M5 scaling planned
- **Telemetry counter:** Per-port `DiagnosticBuffer`
- **Sensitivity / empirical evidence:** Validated across `0..20`, `20..2020`, and `20000..=20019` at $K=1, \tau \le 3$
- **Implementation status:** Implemented (M1 baseline at $K=1, \tau \le 3$; evolves to Derived scaling law when scale axis expands)
- **Evidence:** Commit `7649e2c` ([§3.4 `A5`](#34-a5-m1-verification-results-commit-7649e2c))

### Parameter 015

- **Constant:** `sprout_interval`
- **Value:** `32`
- **Config / code path:** `GrowthConfig::sprout_interval` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Milestone-scoped scaffolding (M1)
- **Derivation / justification:** Cadence between per-port residual diagnosis attempts
- **Telemetry counter:** N/A (per-port cadence)
- **Sensitivity / empirical evidence:** Validated across `0..20`, `20..2020`, and `20000..=20019` at $K=1, \tau \le 3$
- **Implementation status:** Implemented (M1 baseline at $K=1, \tau \le 3$; evolves to Derived scaling law when scale axis expands)
- **Evidence:** Commit `7649e2c` ([§3.4 `A5`](#34-a5-m1-verification-results-commit-7649e2c))

### Parameter 016

- **Constant:** `mi_threshold_bits`, `min_match_gain`
- **Value:** `0.05`, `4`
- **Config / code path:** `GrowthConfig::mi_threshold_bits`, `GrowthConfig::min_match_gain` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Milestone-scoped scaffolding (M1)
- **Derivation / justification:** Residual diagnosis gate; M5 prequential replacement planned
- **Telemetry counter:** `CandidateUndecidable` / below-threshold rejections
- **Sensitivity / empirical evidence:** Validated across `0..20`, `20..2020`, and `20000..=20019` at $K=1, \tau \le 3$
- **Implementation status:** Implemented (M1 baseline at $K=1, \tau \le 3$; evolves to Derived scaling law when scale axis expands)
- **Evidence:** Commit `7649e2c`; `cargo test --test m1b_neurogenesis`

### Parameter 017

- **Constant:** `initial_energy`
- **Value:** `4.0`
- **Config / code path:** `EconomyConfig::initial_energy` ([`economy.rs`](../../src/structural/economy.rs))
- **Class:** Milestone-scoped scaffolding (M1)
- **Derivation / justification:** Initial juvenile endowment bits per placed node
- **Telemetry counter:** Exact conservation in [`live.rs`](../../src/structural/live.rs)
- **Sensitivity / empirical evidence:** Validated across M1a/M1b 100-bank & confirmation sweeps at $K=1, \tau \le 3$
- **Implementation status:** Implemented (M1 baseline at $K=1, \tau \le 3$; evolves to Derived scaling law when scale axis expands)
- **Evidence:** `structural::live::tests::conservation_holds_every_tick`; [§3.4 `A5`](#34-a5-m1-verification-results-commit-7649e2c)

### Parameter 018

- **Constant:** `trace_discount` ($\gamma$)
- **Value:** `0.90`
- **Config / code path:** `EconomyConfig::trace_discount` ([`economy.rs`](../../src/structural/economy.rs))
- **Class:** Milestone-scoped scaffolding (M1)
- **Derivation / justification:** [Charter DR #26](../foundational_research_charter_v3.md#appendix-a-decision-record)
- **Telemetry counter:** Bounded trace clamp $\le 1.0$
- **Sensitivity / empirical evidence:** Validated on detour/lagged M1a cases at $K=1, \tau \le 3$
- **Implementation status:** Implemented (M1 baseline at $K=1, \tau \le 3$; evolves to Derived scaling law when scale axis expands)
- **Evidence:** `structural::economy::tests::recency_update_and_sparse_corrector_weight_floor`; [§3.4 `A5`](#34-a5-m1-verification-results-commit-7649e2c)

### Parameter 019

- **Constant:** Miller–Madow alphabet support
- **Value:** Empirical support
- **Config / code path:** [`score_feature_group`](../../src/structural/growth/mod.rs)
- **Class:** Derived
- **Derivation / justification:** Empirical joint & residual support (M1b hardening)
- **Telemetry counter:** None (analytic bias subtraction)
- **Sensitivity / empirical evidence:** Verified in M1b noisy-constant halting
- **Implementation status:** Implemented
- **Evidence:** `structural::learner::tests::noisy_nonzero_constants_halt_at_zero_nodes_without_thrashing`

### Parameter 020

- **Constant:** KT prior mass in $\hat{q}$
- **Value:** $\frac{1}{2} \cdot 2^k$ pseudo-counts
- **Config / code path:** [`point_forecast.rs`](../../src/metrics/point_forecast.rs)
- **Class:** Derived
- **Derivation / justification:** Symbol-level Krichevsky–Trofimov prior matching $p_{\text{null}} = 2^{-k}$
- **Telemetry counter:** None (analytic identity)
- **Sensitivity / empirical evidence:** Verified martingale bound
- **Implementation status:** Implemented
- **Evidence:** `metrics::point_forecast::tests::martingale_property_exact_expectation_under_null_model`

### Parameter 021

- **Constant:** `Stage-gate pooled & stratified statistics`
- **Value:** Option A (`StratifiedGateAudit`: `Clean` $\varepsilon = 0$ vs. `Noisy` $\varepsilon > 0$, per-task FWER binomial & homogeneity at `0.01 / M_stratum`, per-seed `Clean` conjunction, plus macro 99% Clopper–Pearson + 1% homogeneity with Cochran $E_{\min} \ge 5$ / `100,000`-rep conditional permutation fallback); Option B (`100`-seed `5 × 20` confirmation & holdout banks for M3 v2 / M4a+); Option D (finite `tail_metrics` via `update_max_finite` / `update_min_finite`)
- **Config / code path:** [`stats.rs`](../../src/stats.rs)
- **Class:** Derived
- **Derivation / justification:** [Charter §2.8](../foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate), [§2.1 Pooled bank statistics](#21-parameter-scaling-derivations--deferred-rules), DR #39 (`Q9`), DR #47
- **Telemetry counter:** `StratifiedGateAudit`, `PerTaskGateResult`, `tail_metrics`, `BankDistributionSummary::p_value`
- **Sensitivity / empirical evidence:** Exact quantile cross-checks + M1 `100/100` (`CP99 >= 0.948396`) + M2a `50/50` (`G2A.4` 9 tasks classified `GateRegime::Noisy` at `G2A4_EPSILON = 0.05`); rejects concentrated zero-task failures (`MV_AddEqz_k2_Comb` `0/20`) that passed unstratified pooling
- **Implementation status:** Implemented
- **Evidence:** `multi_bank_evaluation_homogeneous_vs_clustered`; `cochran_rare_failure_permutation_fallback_handles_sparse_and_clustered_banks`; `evaluate_stratified_gate_audit` unit tests in [`src/stats.rs`](../../src/stats.rs)

### Parameter 022

- **Constant:** `COCHRAN_MIN_EXPECTED_CELL_COUNT` / `CONDITIONAL_PERMUTATION_REPLICATES`
- **Value:** `5.0` / `100_000` (seeded via `ChaCha8Rng::seed_from_u64(0)`)
- **Config / code path:** [`stats.rs`](../../src/stats.rs)
- **Class:** Derived / Numerical statistical guard
- **Derivation / justification:** Textbook Cochran $\chi^2$ cell validity threshold ($E_{\min} \ge 5$); deterministic exact permutation tail resolution (`10^-5` resolution vs $\alpha = 0.01$)
- **Telemetry counter:** `BankDistributionSummary::p_value`
- **Sensitivity / empirical evidence:** Verified on sparse (`983/1000` -> `p=0.01997 >= 0.01`) and sparse-clustered (`p < 0.01`) banks
- **Implementation status:** Implemented
- **Evidence:** `cochran_rare_failure_permutation_fallback_handles_sparse_and_clustered_banks`; M2a `20..1020` `verify-m2a`

### Parameter 023

- **Constant:** `effective_juvenile_ticks` (`d2-A`)
- **Value:** `juvenile_ticks` ($d_{\text{cone}} \le \tau_{\max}$); $d_{\text{cone}} + \lceil t_{\text{juv}} \gamma^{-(d_{\text{cone}}-\tau_{\max})} \frac{1-\gamma^{d_{\text{cone}}}}{1-\gamma^{\tau_{\max}}} \rceil$ ($d_{\text{cone}} > \tau_{\max}$)
- **Config / code path:** `effective_juvenile_ticks`, `port_cone_register_depth` ([`growth/mod.rs`](../../src/structural/growth/mod.rs)), [`learner/mod.rs`](../../src/structural/learner/mod.rs)
- **Class:** Derived
- **Derivation / justification:** Retrograde $\gamma^{d}$ credit & pipeline-fill compensation for node maturation & survival (`185` at $d=4$, `244` at $d=5$, `128` at $d \le 3$)
- **Telemetry counter:** N/A (per-node `juvenile_ticks`, `CandidateUndecidable`)
- **Sensitivity / empirical evidence:** Reduces identically to `128` at $d \le 3$; solves deep combinational lags cleanly
- **Implementation status:** Implemented
- **Evidence:** `d2a_effective_juvenile_ticks_and_port_cone_register_depth`; `c2a_ring_before_deepening_closes_ring_first_and_locks_deep_lags`

### Parameter 024

- **Constant:** `J_mat` amortization & `rank_scale` (`2-a`)
- **Value:** $\max(1, \text{juvenile\_ticks} / W_{\text{diag}})$ (`2.0` at defaults for $K > 1$ or $d_{\text{cone}} > \tau_{\max}$; `1.0` at $K=1, d \le 3$)
- **Config / code path:** `evaluate_sprout_motif` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Derived
- **Derivation / justification:** Depth-invariant MDL amortization over base maturation horizon (`juvenile_ticks / W_diag`), unified with `rank_scale`; prevents exponential $\gamma^{-d}$ noise overfitting while admitting 5%-noise patterns over `W_diag=64`
- **Telemetry counter:** Candidate MDL rejection (`e_cand > 0`, `!epoch1_scaffold_bypass`)
- **Sensitivity / empirical evidence:** Preserves exact M1 acceptance/ranking at $K=1, d \le 3$ while keeping deep LFSR noise rejections exact
- **Implementation status:** Implemented
- **Evidence:** `golden_traces_are_bit_identical`; `tph_arm_offset_alignment_solves_all_five_m2a_tasks`

### Parameter 025

- **Constant:** `ring_identity_input_weights` active zero credit (`3-a`)
- **Value:** `Add`: `raw[j] = input_active[j]` whenever `values[j] == 0`; `Sub`: `raw[1] = input_active[1]` when `values[1] == 0` (+ `raw[0]` if `values[0] == 0`)
- **Config / code path:** `ring_identity_input_weights` ([`sensitivity.rs`](../../src/structural/sensitivity.rs))
- **Class:** Derived
- **Derivation / justification:** Symmetrizes additive identity `0` with multiplicative identity `1` so active structural arms keep causal credit while passive `0.0` stays `0.0`
- **Telemetry counter:** Starvation pruning (`starved_nodes`)
- **Sensitivity / empirical evidence:** Fixes rare-active cyclic starvation on `K=4 ch3=[0,0,0,1]` and zero-share dropouts
- **Implementation status:** Implemented
- **Evidence:** `modular_identity_gates_remove_passive_inputs`; `ring_identity_gates_preserve_credit_for_active_zero_inputs`

### Parameter 026

- **Constant:** Sibling-port non-regression guard (`4-a`)
- **Value:** Reject candidate if any driven sibling port $q \ne p_{\text{out}}$ has $e_{\text{cand}}[q] > e_{\text{curr}}[q]$
- **Config / code path:** `BaselineReplayMetrics`, `evaluate_sprout_motif` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Derived
- **Derivation / justification:** Structural preservation over shared wires (e.g. `TicksPerHop` `Split` insertion shifting locked sibling cone depth)
- **Telemetry counter:** Candidate MDL/regression rejection
- **Sensitivity / empirical evidence:** Prevents sibling latency shifts without modifying `TicksPerHop` hop-accounting rules
- **Implementation status:** Implemented
- **Evidence:** `shared_wire_tph_sibling_regression_is_rejected`; `tph_arm_offset_alignment_solves_all_five_m2a_tasks`

### Parameter 027

- **Constant:** `deepening_max_lag` ($\tau_{\text{deep}}$)
- **Value:** `12` (progressive bands `(3..=6] -> (6..=12]`, $\le W_{\text{diag}}/2$)
- **Config / code path:** `GrowthConfig::deepening_max_lag` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Search bound
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `S2`, `C2-a`
- **Telemetry counter:** `LagDeepeningSteps` (`lag_deepening_steps`), `LagHorizonBound` (`lag_horizon_bound`)
- **Sensitivity / empirical evidence:** Solves `d in {5, 6, 8}` (`1000/1000` `G2A.2`) while halting cleanly at `lag = 15`
- **Implementation status:** Implemented
- **Evidence:** Commit `e9fc185`; `c2a_ring_before_deepening_closes_ring_first_and_locks_deep_lags`

### Parameter 028

- **Constant:** Per-port replay budget slice
- **Value:** Cumulative fair share `total_budget / num_ports` + bounded idle-port surplus pool, clamped to `budget.remaining()`
- **Config / code path:** `ArkheLearner::observe` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `S2`
- **Telemetry counter:** `SproutBudgetExhausted` (`sprout_budget_exhausted`)
- **Sensitivity / empirical evidence:** Prevents channel 0 from starving other channels on deep-lag / noisy searches
- **Implementation status:** Implemented
- **Evidence:** Commit `e9fc185`; `s2_per_port_tick_budget_fairness_prevents_starvation_and_redistributes_idle_share`

### Parameter 029

- **Constant:** `CandidateMotif::NegAddConst(u, c)`
- **Value:** Materialized as `Sub(ConstLoop(c), u)` for $k > 1$ over existing `SMALL_CONST_CANDIDATE_CAP` + `constant_offset`
- **Config / code path:** `CandidateMotif::NegAddConst` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Primitive motif expansion (zero new numeric constants)
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `S3-A`
- **Telemetry counter:** Existing sprout / `L(C)` accounting
- **Sensitivity / empirical evidence:** Solves non-decomposable $\mathbb{Z}_4$ affine map $3x + 2 \bmod 4$
- **Implementation status:** Implemented
- **Evidence:** Commit `e9fc185`; `s3a_neg_add_const_solves_three_x_plus_one_t2_delayed_affine_k2`

### Parameter 030

- **Constant:** Cross-channel Epoch-1 selection (`C1-a`)
- **Value:** `best_same` (`c == out_port`, `is_1_op` priority) vs. `best_cross` (`c != out_port`, pure `j_cand`), compared by `j_cand`
- **Config / code path:** `evaluate_sprout_motif`, `propose_sprout_scored_with_telemetry` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Pre-registered structural policy
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `C1-a`
- **Telemetry counter:** Existing sprout / M1 golden traces
- **Sensitivity / empirical evidence:** Solves nonlinear cross-channel `Mul(Eqz(c0), c1)` while preserving M1 `K=1` traces
- **Implementation status:** Implemented
- **Evidence:** Commit `e9fc185`; `c1a_epoch1_cross_channel_selection_solves_nonlinear_mul_eqz`; `golden_traces_are_bit_identical`

### Parameter 031

- **Constant:** `TicksPerHop` causal arm-lag rule
- **Value:** Strict `edge.hops == 1` everywhere; exact arm lag $d_{\text{arm}} = 1 + h_{\text{arm}} + 2 n_{\text{delay}}$ with hop-skew compensation
- **Config / code path:** [`growth/mod.rs`](../../src/structural/growth/mod.rs), [`verify_m2a/mod.rs`](../../src/verify_m2a/mod.rs)
- **Class:** Derived
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `G2A.2(b)`
- **Telemetry counter:** Existing sprout / `wire_hop_register_count`
- **Sensitivity / empirical evidence:** Solves all five causal `TicksPerHop` tasks (`G2A.2` `1000/1000`)
- **Implementation status:** Implemented
- **Evidence:** Commit `e9fc185`; `tph_arm_offset_alignment_solves_all_five_m2a_tasks`

### Parameter 032

- **Constant:** Deferred lossy Stage-0 sprout across deepening
- **Value:** When `can_deepen_eligible`, lossy Stage-0 (`e_cand > 0`) defers across `Stage 2b` + `Stage 2c`; `e_cand == 0` commits immediately; `lag_horizon_bound` fires only if `!sprouted`
- **Config / code path:** `ArkheLearner::observe` ([`learner/mod.rs`](../../src/structural/learner/mod.rs)), [`growth/mod.rs`](../../src/structural/growth/mod.rs)
- **Class:** Derived structural selection
- **Derivation / justification:** [Research Record §9.1](research_record_m0_m4b.md#91-statistical-homogeneity--g2a4bg2a5-resolution), M2a Blocker 2 Option (a)
- **Telemetry counter:** `LagHorizonBound`, `LagDeepeningSteps`
- **Sensitivity / empirical evidence:** Prevents transient short-lag lossy correlation from preempting exact deep-lag rule (`d=6`)
- **Implementation status:** Implemented
- **Evidence:** Commit `918cb02`; `deep_d6_exact_rule_beats_transient_lossy_stage0_correlation_at_t63`

### Parameter 033

- **Constant:** `M2A_HOLDOUT_SEED_START` / `END`
- **Value:** `30_000..=30_019` (executed once at `aa6fb6d`; `10_000..=10_019` M1 untouched; `40_000..=40_019` executed once at `b211afa` for `M2b`)
- **Config / code path:** [`verify_m2a/mod.rs`](../../src/verify_m2a/mod.rs)
- **Class:** Pre-registered
- **Derivation / justification:** [Charter DR #38 & #43](../foundational_research_charter_v3.md#appendix-a-decision-record), [Research Record §9.2](research_record_m0_m4b.md#92-milestone-2a-acceptance-summary-19c86928ef76420ed887c0ead7a97abe)
- **Telemetry counter:** CLI `--holdout` guard
- **Sensitivity / empirical evidence:** Blocks accidental dev overlap across M1, M2a, M2b holdouts
- **Implementation status:** Implemented
- **Evidence:** `verify_m2a::tests::holdout_guards_reject_m1_m2a_and_m2b_ranges`; `cli_verify_m2a_refuses_holdout_ranges_without_flag`

### Parameter 034

- **Constant:** `DEFAULT_M2A_HORIZON` / `WARMUP` / `BUDGET`
- **Value:** `2_000` / `500` / `200_000`
- **Config / code path:** [`verify_m2a/mod.rs`](../../src/verify_m2a/mod.rs)
- **Class:** Pre-registered
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `S2`
- **Telemetry counter:** `Scorecard::candidate_replay_ticks_consumed`
- **Sensitivity / empirical evidence:** Standard M2a evaluation horizon & common `TickBudget`
- **Implementation status:** Implemented
- **Evidence:** `verify-m2a` (`0..20`, `20..1020`, `20020..=20039`, `30000..=30019`)

### Parameter 035

- **Constant:** `G2A.4b` `CausalReactiveOracle` bound
- **Value:** Per-seed `abs(kt_learner - kt_oracle) <= 0.040` AND bank/pooled task mean `abs(E[kt] - H_reactive) <= 0.040`
- **Config / code path:** `CausalReactiveOracle`, `max_g2a4b_mean_h_reactive_dev` ([`verify_m2a/mod.rs`](../../src/verify_m2a/mod.rs))
- **Class:** Pre-registered oracle bound
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions)
- **Telemetry counter:** `max_g2a4b_mean_h_reactive_dev_bits`
- **Sensitivity / empirical evidence:** Dev `0..20`: `0.0105`, `20..1020`: `0.0072`, `20020..=20039`: `0.0080`, `30000..=30019`: `0.0093` (`<= 0.040`)
- **Implementation status:** Implemented
- **Evidence:** `causal_reactive_oracle_matches_clean_t2_and_mean_dev_helper_tracks_bias`; `verify-m2a`

### Parameter 036

- **Constant:** `G2A.5` exact-parity & multi-seed margin rule (`Rec 5-a`)
- **Value:** Per-seed vs `RandomSearch`/`CGP`: margin `>= 0.25` OR `100%` clean parity (`abs(delta_kt) <= 1e-6`); pooled mean margin `>= 0.25` for `total > 1`
- **Config / code path:** `g2a5_search_baseline_seed_ok`, `run_single_bank_internal` ([`verify_m2a/mod.rs`](../../src/verify_m2a/mod.rs))
- **Class:** Pre-registered acceptance rule
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions)
- **Telemetry counter:** `min_required_mean_margin_bits`
- **Sensitivity / empirical evidence:** Dev `0..20`: `0.4998`, `20..1020`: `0.9042` (`983/1000`, `50/50` banks), `20020..=20039`: `0.9193`, `30000..=30019`: `0.8951`
- **Implementation status:** Implemented
- **Evidence:** `g2a5_search_baseline_seed_ok_accepts_exact_solution_parity_only_at_100pct_match`; `fast_single_seed_m2a_suite_executes_cleanly`

### Parameter 037

- **Constant:** `CrossChannelCtwBaseline` context bound & metering
- **Value:** `symbol_context_depth = 9`, `max_interleaved_bit_depth = 64` (`(9 * K * k).clamp(4, 64)`); `BudgetAccountingMode::ContextTreeDepthSteps` (`bit_depth` ticks/step in `observe()`, `0` in `predict()`)
- **Config / code path:** `BaselineConfig::CrossChannelCtw` ([`cross_ctw.rs`](../../src/baselines/cross_ctw.rs), [`scorecard.rs`](../../src/metrics/scorecard.rs), [`config.rs`](../../src/config.rs))
- **Class:** Pre-registered (baseline only)
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `S4-A.1`
- **Telemetry counter:** `Scorecard::candidate_replay_ticks_consumed`
- **Sensitivity / empirical evidence:** Causal multi-channel CTW comparator across `G2A.5` (`54k`–`108k` ticks)
- **Implementation status:** Implemented
- **Evidence:** Commit `5886135`; `baselines::cross_ctw::tests::*`

### Parameter 038

- **Constant:** `RnnBaseline` reference config, init, & metering
- **Value:** 1-layer `tanh` Elman (`hidden_size = 16`, `bptt_len = 16`, `lr = 0.05`, `TBPTT(1, 16)`), one-hot $K \cdot 2^k$, $K$ softmax heads, Glorot uniform init, zero biases, unclipped; `BudgetAccountingMode::BpttUnrollSteps`
- **Config / code path:** `BaselineConfig::Rnn` ([`rnn.rs`](../../src/baselines/rnn.rs), [`scorecard.rs`](../../src/metrics/scorecard.rs), [`config.rs`](../../src/config.rs))
- **Class:** Pre-registered / Derived init (baseline only)
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), Charter §8, `S4-A.2`
- **Telemetry counter:** `Scorecard::candidate_replay_ticks_consumed`
- **Sensitivity / empirical evidence:** Online BPTT comparator across `G2A.5` (`31,880` ticks over $T = 2000$)
- **Implementation status:** Implemented
- **Evidence:** Commit `5886135`; `baselines::rnn::tests::*`

### Parameter 039

- **Constant:** `MAX_RNN_ONE_HOT_WIDTH_BITS`
- **Value:** `8` ($2^k \le 256$ per channel)
- **Config / code path:** [`rnn.rs`](../../src/baselines/rnn.rs), [`config.rs`](../../src/config.rs)
- **Class:** Compute / width guard (baseline only)
- **Derivation / justification:** [Research Record §8.2](research_record_m0_m4b.md#82-m2a-architectural-mechanisms-baseline-metering--gate-definitions), `S4-A.2`
- **Telemetry counter:** Deterministic `ConfigRunError` if $k > 8$
- **Sensitivity / empirical evidence:** Rejects $k > 8$ cleanly without OOM
- **Implementation status:** Implemented
- **Evidence:** Commit `5886135`; `config::tests::rnn_bptt_rejects_width_exceeding_one_hot_guard`

### Parameter 040

- **Constant:** `redundancy_sprouting`
- **Value:** `true` (default; `false` for Charter §8 ablation)
- **Config / code path:** `GrowthConfig::redundancy_sprouting` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Pre-registered structural policy
- **Derivation / justification:** [Charter DR #42](../foundational_research_charter_v3.md#appendix-a-decision-record), `M2B-D3`, [research_record.md §§10–11](research_record_m0_m4b.md#10-stage-m2b-comparator-economics-theoretical-analysis-2026-11-14-charter-dr-4043)
- **Telemetry counter:** `redundancy_sprout_events`, `active_comparator_count`
- **Sensitivity / empirical evidence:** Activates Charter §3.1.5 / §4.1 self-checking after Stage 2; `false` preserves `8/8` M2a `8ca68a2` golden digests bit-for-bit
- **Implementation status:** Implemented
- **Evidence:** Commits `85d736e`, `498365a`; `redundancy_sprouting_disabled_is_bit_identical_to_all_golden_fixtures`

### Parameter 041

- **Constant:** `COMPARATOR_PRIMITIVE_COUNT`, `effective_comparator_juvenile_ticks` & two-clause per-node debt amortization (`M2B-B1` & `M2B-C1`)
- **Value:** `2` (`\|[Sub, Eqz]\|`); uniform Stage-2/3 $t_{\text{juv}}(V_{\text{new}}) = \max(t_{\text{base}}, d_{\text{cone}} + \max_{v \in V_{\text{new}}} \lceil \Delta L_v / \hat{r}_v^+ \rceil)$ subject to $t_{\text{cone}} \le 2 W_{\text{obs}}$ (`512`) and $t_{\text{juv}} \le \lceil 2 W_{\text{obs}} \max(t_{\text{base}} / t_{\text{juv,min}}, Z_{\text{tot}}) \rceil$ (`endowment = new_nodes * initial_energy`, `amort_scale = 2.0`, `obs_full` guard on `stage3_exhausted`)
- **Config / code path:** `effective_comparator_juvenile_ticks`, `compute_debt_amortization_juvenile_ticks`, `evaluate_sprout_motif` ([`growth/mod.rs`](../../src/structural/growth/mod.rs)), [`learner/mod.rs`](../../src/structural/learner/mod.rs)
- **Class:** Derived scaling law (zero free parameters)
- **Derivation / justification:** [Charter DR #40](../foundational_research_charter_v3.md#appendix-a-decision-record), `M2B-D1`, `M2B-B1`, `M2B-C1`, [research_record.md §10 & §11.1](research_record_m0_m4b.md#10-stage-m2b-comparator-economics-theoretical-analysis-2026-11-14-charter-dr-4043)
- **Telemetry counter:** `CandidateUndecidable` (`candidate_undecidable`, forwarded across Pass 1 & Pass 2)
- **Sensitivity / empirical evidence:** Compensates share dilution across `3`–`16`-node Stage-2/3 cones while blocking noisy flukes ($t_{\text{cone}} > 2 W_{\text{obs}}$) and zero-share parasites; reduces to `128` at $K=1, d \le 3$ (`0` when `juvenile_ticks == 0`)
- **Implementation status:** Implemented
- **Evidence:** Commit `220349f`; `effective_comparator_juvenile_ticks_scales_and_backward_reduces`; `m2b_b1_debt_amortization_law_covers_free_rider_undecidable_and_backward_reduction`

### Parameter 042

- **Constant:** Epistemic comparator wake/sleep scoring & $\iota(a, b)$
- **Value:** Wake: `alt(t)` vs `truth[p]` under $P_{\text{null}}^{(p)}$; Sleep: `alt(t) == primary(t)` under frozen $P_{\text{null}}^{(p)}$ with $\iota(a, b) = \frac{1}{\lvert C_a \cap C_b \rvert + 1}$ on hit, `1.0` on miss
- **Config / code path:** `ComparatorSite`, `EconomyState` ([`economy.rs`](../../src/structural/economy.rs)), `epistemic_null_calibrated_mdl_delta` ([`epistemic.rs`](../../src/metrics/mdl/epistemic.rs))
- **Class:** Derived / Pre-registered Charter rule
- **Derivation / justification:** [Charter §3.1.4, §3.4, DR #40–#41](../foundational_research_charter_v3.md#appendix-a-decision-record), `M2B-D1`, `M2B-D2`
- **Telemetry counter:** `comparator_agreement_ticks`, `comparator_disagreement_ticks`, `cumulative_comparator_flux`
- **Sensitivity / empirical evidence:** Preserves exact $\Delta E(T) \equiv -\Delta L_{\text{null}}^{\text{epistemic}}(T)$ (`max_err = 1.895e-15` <= `1e-11` b/sym); reduces identically to M1/M2a when $M = 0$
- **Implementation status:** Implemented
- **Evidence:** Commit `8ca68a2`; `verify-m2b` `G2B.1(a)` (`0..20` `300/300`, `20..1020` `15000/15000`, `20040..=20059` `300/300`); `tests/m2b_comparators.rs`

### Parameter 043

- **Constant:** Strict causal-support disjointness, clean-port exactness & single-backup trigger
- **Value:** $\mathcal{V}_{\text{alt}} \cap \mathcal{V}_{\text{excl}} = \emptyset$, $\mathcal{L}_{\text{alt}} \cap \mathcal{L}_{\text{excl}} = \emptyset$; Tier 1 ($C_{\text{alt}} \cap C_{\text{primary}} = \emptyset$) > Tier 2; triggers at `derivations == 1` (`== 2` only on persistent disagreement); `∀ q: e_cand[q] <= e_curr[q]` & (`e_curr[p] == 0 => e_alt_diag == 0`)
- **Config / code path:** `propose_redundancy_sprout` ([`growth/mod.rs`](../../src/structural/growth/mod.rs)), `ArkheLearner::observe` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived structural policy (zero new constants)
- **Derivation / justification:** [Charter DR #41](../foundational_research_charter_v3.md#appendix-a-decision-record), `M2B-D2`, `M2B-A3`, [research_record.md §11.1](research_record_m0_m4b.md#111-implemented-architecture--derived-amendments-8ca68a2220349f--phase-4)
- **Telemetry counter:** `redundancy_sprout_events`, `SproutBlockedMaxNodes`, `SproutBudgetExhausted`
- **Sensitivity / empirical evidence:** Blocks cloned cones, `M3` no-op detours, falsified clean-port backups, `TicksPerHop` phase regression, and bloat (`G2B.2` `200/200` on `0..20` & `20040..=20059`, `10000/10000` on `20..1020`)
- **Implementation status:** Implemented
- **Evidence:** Commits `85d736e`, `83ca660`; `stage3_forms_causal_disjoint_comparators_on_multiview_and_t1_preserving_epochs`; `ticks_per_hop_phase_non_regression_on_t2_multiview_coupled`

### Parameter 044

- **Constant:** Dual-timescale wake handoff, `W_obs` refutation & 1-sided bankruptcy excision
- **Value:** Step A handoff (`W_diag = 64`): `e_alt < e_primary` & $\sum_{W_{\text{diag}}} (r_{\text{alt}} - r_{\text{primary}}) > \Delta L_{\text{comp}}$; Step B prune $d$ over `W_obs` (`256`) **or** 1-sided comparator bankruptcy (`len >= W_diag`, `disagree(W_diag) >= min_match_gain`, `flux_worse <= 0 < flux_peer(W_diag)`, unstarved peer)
- **Config / code path:** `ArkheLearner::observe` ([`learner/mod.rs`](../../src/structural/learner/mod.rs)), `EditableCircuit::excise_port_comparator` ([`surgery/mod.rs`](../../src/structural/surgery/mod.rs))
- **Class:** Derived (reuses `W_diag`, `W_obs`, `min_match_gain`, `Delta L_comp`)
- **Derivation / justification:** `M2B-D1`, `M2B-A1`, `M2B-B2`, [research_record.md §11.1](research_record_m0_m4b.md#111-implemented-architecture--derived-amendments-8ca68a2220349f--phase-4)
- **Telemetry counter:** `driver_handoff_events`, `disagreement_prune_events`
- **Sensitivity / empirical evidence:** Preserves $\le 64$-tick fault recovery (`G2B.5` `2000/2000`, advantage `+1.42432` b/sym), low-noise retention (`G2B.4` `8797/9000`, `0.00364` b/sym), and dual-starvation `regime_shift` semantics
- **Implementation status:** Implemented
- **Evidence:** Commits `83ca660`, `220349f`; `m2b_b2_bankruptcy_refutation_excises_one_sided_vs_both_starved_regime_shift`; `five_percent_noise_non_thrashing_preserves_comparators`; `channel_fault_handoff_and_clean_recovery_via_execute_experiment`

### Parameter 045

- **Constant:** `ExcisionMode` & `M3-E1` target-anchored causal reachability + `W_diag` ring-identity bypass
- **Value:** `ExcisionMode::{VerifiedLocalExcision, BaselineD1b1}`; frame sensitivity requires backward reachability from `BoundaryOut` or `ComparatorSite::eqz_node` with non-zero `ring_identity_input_weights`; mature nodes emitting `0` (`Add`, `Sub.in(1)`, `Mul`) or `1` (`Mul`) over `W_diag` (`64`) frames (or recency $\le \gamma^{W_{\text{diag}}}$) trigger operator bypass in `build_pruned_circuit`
- **Config / code path:** `ExcisionMode` ([`growth/mod.rs`](../../src/structural/growth/mod.rs)), `ArkheLearner::observe` ([`learner/mod.rs`](../../src/structural/learner/mod.rs)), `build_pruned_circuit` ([`surgery/mod.rs`](../../src/structural/surgery/mod.rs))
- **Class:** Derived structural law / ablation toggle (reuses `W_diag = 64`, `gamma = 0.90`)
- **Derivation / justification:** `M3-E1`, [research_record.md §12.1](research_record_m0_m4b.md#121-implemented-architecture--adjudicated-amendments-9b5b950a24ea1a)
- **Telemetry counter:** `idle_prune_events`, `starvation_prune_events`, `local_excision_events`
- **Sensitivity / empirical evidence:** Excises `D0`–`D4`, `D7a`, `D7b` in `Established` & `Juvenile` modes without collapse while preserving `tests/golden_traces.rs`, `verify-m2a`, `verify-m2b` (`0` regressions)
- **Implementation status:** Implemented
- **Evidence:** Commit `9b5b950`; `verify-m3` `G3.2`/`G3.3`/`G3.5(a)` (`1000`-seed sweep); `tests/m3_free_riders.rs`

### Parameter 046

- **Constant:** `M3-E2` Verified Local Pass-Through Excision
- **Value:** Bypasses mature primary-cone subgraph $v \to x \in \text{UpstreamCone}(v)$ iff: (i) `val(v, t) == val(x, t)` over `W_diag` (`64`), (ii) exhaustive truth-table equivalence $v(\mathbf{z}) \equiv x(\mathbf{z})$ over $(2^k)^{\lvert \mathcal{I}_{\text{free}} \rvert}$ ($\lvert \mathcal{I}_{\text{free}} \rvert \le \text{EXACT\_SENSITIVITY\_MAX\_BITS} = 4, k \le 4$) or bounded joint-state + replay proof, (iii) $L(C') < L(C)$, and (iv) `ComparatorSite::eqz_node` trajectories preserved
- **Config / code path:** `excise_verified_passthrough_subgraphs` ([`surgery/mod.rs`](../../src/structural/surgery/mod.rs)), `primary_cone_nodes`
- **Class:** Derived structural law (zero free parameters)
- **Derivation / justification:** `M3-E2`, [research_record.md §12.1](research_record_m0_m4b.md#121-implemented-architecture--adjudicated-amendments-9b5b950a24ea1a)
- **Telemetry counter:** `local_excision_events`, `idle_prune_events`
- **Sensitivity / empirical evidence:** Removes sensitivity-complete `D5` cancelling pairs, `D6` involutions ($k=1,2$), and `D7b` clones in $\le W_{\text{obs}} = 256$ (`Established`) / $\le 3 W_{\text{obs}} = 768$ (`Juvenile`); `G3.5(a)` `77,000/77,000` vs. `BaselineD1b1`
- **Implementation status:** Implemented
- **Evidence:** Commits `9b5b950`, `235a292`; `tests/m3_free_riders.rs`; `verify-m3` (`20..1020`, `20060..=20079`)

### Parameter 047

- **Constant:** `exogenous_injection_bits` (`M3-E3`) & `port_scored_last_observe`
- **Value:** Cumulative prepaid marginal code bits $\Delta L_{\text{inj}} = L(C_{\text{post}}) - L(C_{\text{pre}})$ credited for `InjectionMode::Established` edits (`0.0` in `Juvenile` & normal runs); `port_scored_last_observe(p)` mirrors active `is_driven && has_causal_ancestry` scoring in `observe`
- **Config / code path:** `ArkheLearner::apply_external_edit`, `port_scored_last_observe` ([`learner/mod.rs`](../../src/structural/learner/mod.rs)), `ArkheM1Telemetry::exogenous_injection_bits` ([`config.rs`](../../src/config.rs))
- **Class:** Derived conservation telemetry
- **Derivation / justification:** `M3-E3`, Chief Scientist `#46`, [research_record.md §12.1](research_record_m0_m4b.md#121-implemented-architecture--adjudicated-amendments-9b5b950a24ea1a)
- **Telemetry counter:** `exogenous_injection_bits` (`#[serde(default)]`)
- **Sensitivity / empirical evidence:** Maintains exact $\Delta E(T) \equiv -\Delta L_{\text{null}}^{\text{epistemic}}(T) + E_{\text{exog}}$ (`max_err = 0.000e0 <= 1e-11` b/sym across `252,000 / 252,000` `G3.1` runs)
- **Implementation status:** Implemented
- **Evidence:** Commits `9b5b950`, `a24ea1a`; `g31_conservation_and_transparency_single_seed`; `g31_conservation_handles_seed23_starved_unconnected_probe`

### Parameter 048

- **Constant:** `stage2_exhausted` post-settlement preservation invariants
- **Value:** Preserves `stage2_exhausted` whenever a driven null-beating primary predictor remains (`clear_changed_ports_internal` when `!reset_scorer_counts && is_port_driven`; `commit_redundancy_sprout` `autonomous_ring.is_none()`; `apply_external_edit` driven ports; `surviving_driver_beats_null` across `perform_comparator_handoff` & `excise_port_comparator`); reopens only if driver is lost or `q_hat <= p_null`
- **Config / code path:** `ArkheLearner` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived state-machine invariant (`#13.1`, `#15`, `#17`, `#35`)
- **Derivation / justification:** [§6 Milestone 3 Additions](#6-milestone-3-additions--m3-v2-remediation-verified--completed-2026-11-22), [research_record.md §12.1](research_record_m0_m4b.md#121-implemented-architecture--adjudicated-amendments-9b5b950a24ea1a)
- **Telemetry counter:** `SproutBlockedMaxNodes`, `lag_deepening_steps`
- **Sensitivity / empirical evidence:** Eliminates post-lock $\varepsilon=0.05$ `(6..=12]` lag-deepening spikes while keeping `tests/golden_traces.rs` (`1/1`) bit-identical and passing fault recovery, `tests/regime_shift.rs`, and retained `verify-m2a`/`verify-m2b` baseline gates
- **Implementation status:** Implemented
- **Evidence:** Commits `235a292`, `004aaa5`; `verify-m3` `20..1020` & `20060..=20079` (`sprout_blocked_max_nodes = 0`)

### Parameter 049

- **Constant:** `SleepSchedule`
- **Value:** `None` (default), `ConsistencyOnly` (`S-A`), `ConsistencyReplay` (`S-B`)
- **Config / code path:** `SleepSchedule`, `GrowthConfig` ([`sleep.rs`](../../src/structural/sleep.rs), [`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Configuration
- **Derivation / justification:** [Charter §4.2](../foundational_research_charter_v3.md#42-sleep-deduction-in-isolation), DR #49 (`R1`)
- **Telemetry counter:** `sleep_segments_executed`, `sleep_segment_skipped_no_scoreable_comparator`
- **Sensitivity / empirical evidence:** `None` preserves `1/1` `golden_traces` & `I1`; `20..220` compares `S-A` vs `S-B` across `36` tasks (`21,600` runs)
- **Implementation status:** Implemented
- **Evidence:** Commit `d053aea`; `i1_sleep_schedule_none_is_bit_identical_to_wake_only`

### Parameter 050

- **Constant:** `W_wake`, `W_sleep`
- **Value:** $W_{\text{wake}} = W_{\text{obs}}$, $W_{\text{sleep}} = W_{\text{obs}}$ (`256` at defaults; `sleep_window_override` descriptive-only in `M4a-0`)
- **Config / code path:** `derived_wake_sleep_windows` ([`sleep.rs`](../../src/structural/sleep.rs)), `GrowthConfig::sleep_window_override` ([`growth/mod.rs`](../../src/structural/growth/mod.rs))
- **Class:** Derived
- **Derivation / justification:** Reuses $W_{\text{obs}} = t_{\text{juv}} + 2 W_{\text{diag}}$ (`R7`, DR #49): `S-A` spends $W_{\text{obs}}$ in loopback, `S-B` splits $W_{\text{obs}}/2$ replay + $W_{\text{obs}}/2$ loopback; segment onset requires $\ge 1$ mature, grounded, scoreable comparator
- **Telemetry counter:** `sleep_segments_executed`, `sleep_segment_skipped_no_scoreable_comparator`, `facts_forgone`
- **Sensitivity / empirical evidence:** Pre-onset `CT3` and `I2` prefixes are bit-identical (`0` violations across `7,200` paired `20..220` runs)
- **Implementation status:** Implemented
- **Evidence:** Commits `d053aea`, `089ed72`; `derived_windows_follow_observation_horizon_and_override`; `i2_no_comparator_task_skips_sleep_and_matches_wake_only_bit_for_bit`; `i2_pre_onset_prefix_on_comparator_task_is_bit_identical_to_wake_only`

### Parameter 051

- **Constant:** `fact_buffer_capacity`
- **Value:** $W_{\text{obs}} / 2$ (`128` frames at defaults)
- **Config / code path:** `FactBuffer` ([`sleep.rs`](../../src/structural/sleep.rs))
- **Class:** Derived
- **Derivation / justification:** Balanced two-sample design matching `S-B` replay/loopback split (`R6`, DR #49); recorded under `None` as well, never read
- **Telemetry counter:** `FactBufferEvictions` (`fact_buffer_evictions`)
- **Sensitivity / empirical evidence:** Exact half-horizon capacity (`106,289,328` evictions across `20..220`)
- **Implementation status:** Implemented
- **Evidence:** Commit `7687172`; `fact_buffer_enforces_exact_half_horizon_capacity_and_prior_frame_eviction`; `r6_fact_buffer_capacity_half_horizon_and_evictions_under_all_schedules`

### Parameter 052

- **Constant:** `R3` prediction-consistent sleep entry (`consistent_len`)
- **Value:** $d_{\text{cone}} + 1$ (reactive) or $d_{\text{closed\_loop}} + 1$ (cross-channel or lone 2-route comparator) over same-epoch `FactBuffer` frames, with metered warmup and `I3` wake snapshot restore
- **Config / code path:** `FactBuffer::find_latest_consistent_window_start`, `consistent_len_for_comp`, `closed_loop_delay_count`, `ArkheLearner::run_sleep_segment` ([`sleep.rs`](../../src/structural/sleep.rs), [`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived (zero free constants)
- **Derivation / justification:** Prevents noisy mismatch transients at segment end from corrupting deterministic loopback entry state while metering warmup evaluations under `R2` (`R3`, DR #50)
- **Telemetry counter:** `live_step_node_evals`, `sleep_comparator_suspended_ungrounded`
- **Sensitivity / empirical evidence:** Recovers consistent entry on `Noisy` tasks and suspends missing-epoch comparators without violating `I3`/`I6`
- **Implementation status:** Implemented
- **Evidence:** Commits `d053aea`, `089ed72`; `i3a_and_i3b_sleep_uses_live_state_and_restores_without_edits`; `i3c_sleep_excisions_compose_old_to_new_and_remap_surviving_registers`; `r3_noisy_sleep_entry_recovers_consistent_window_and_suspends_missing_epoch`; `r5a_two_sample_kt_and_r3_lone_2_route_handle_k2_five_sixths_primary`

### Parameter 053

- **Constant:** `R4` transitive closed-loop grounding & cross-port homogeneity
- **Value:** `(full_closure & !grounded_mask) == 0` via `closed_loop_channel_closure` ($\hat{q}_c > p_{\text{null},c}$), two-sided zero-bit `two_sample_kt_match_test` cross-port consistency homogeneity guard, and `S-B` loopback suspension of ungrounded comparators
- **Config / code path:** `closed_loop_channel_closure`, `comparator_is_suspended_for_sleep`, `ArkheLearner::run_sleep_segment` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived (reuses $\hat{q}_c > p_{\text{null},c}$ & zero-bit KT)
- **Derivation / justification:** Blocks hallucinated exogenous/ungrounded drivers across transitive closed loops in both `S-A` and `S-B` loopback (`R4`, `I7`, DR #49–#50)
- **Telemetry counter:** `SleepComparatorSuspendedUngrounded` (`sleep_comparator_suspended_ungrounded`), `max_suspended_comparator_ticks`
- **Sensitivity / empirical evidence:** `0` `I7` violations across `7,200` `20..220` runs; `CT1_ExogenousLfsr` achieves `0` wrongful excisions and `0` port locks lost
- **Implementation status:** Implemented
- **Evidence:** Commits `7687172`, `089ed72`; `i7_and_r4_suspended_comparators_in_sa_receive_zero_flux_agreements_disagreements_and_excisions`; `r4_cross_channel_homogeneity_and_closed_loop_delay_suspends_imperfect_driver`; `r4_transitive_closed_loop_ungrounded_suspends_sa_and_sb_loopback`

### Parameter 054

- **Constant:** `R5(a)` fact-support solvency, `alt` exoneration & reference immunity
- **Value:** Primary excision requires `buffer_net_bits_primary <= 0.0 && buffer_net_bits_alt > 0.0`; `alt` exoneration suspends comparator when `ones_alt > ones_pri && buffer_net_bits_alt > buffer_net_bits_primary`; `r5a_primary_at_fault` gates reference-branch drain immunity
- **Config / code path:** `ArkheLearner::run_sleep_segment`, `r5a_primary_at_fault`, `r5a_alt_exonerated` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived (zero-bit MDL solvency)
- **Derivation / justification:** Stops `S-B` noisy binomial tiebreaks from excising fact-supported primaries and protects reference branches when an ungrounded/wrong `alt` starves (`R5(a)`, DR #50)
- **Telemetry counter:** `sleep_excisions`, `sleep_starvation_excisions`
- **Sensitivity / empirical evidence:** `0` port locks lost across `7,200` `20..220` paired runs; `99.81%` (`S-A`) / `99.78%` (`S-B`) zero-WE runs in `Noisy`, `100.00%` in `Clean`
- **Implementation status:** Implemented
- **Evidence:** Commits `7687172`, `089ed72`; `r5a_sb_fact_adjudication_excises_wrong_primary_while_ties_default_to_dr40`; `r5a_solvency_guard_never_excises_fact_supported_primary_on_4_of_6`; `reference_primary_immunity_protects_primary_cone_when_wrong_alt_starves`

### Parameter 055

- **Constant:** `R5(b)` order-$d_{\text{cone}}$ two-sample KT match test
- **Value:** Two-sample KT code length at context order $d = d_{\text{cone}}$; port fails iff splitting free-run vs replayed sequences saves $> 0$ bits
- **Config / code path:** `two_sample_kt_match_test`, `TwoSampleKtResult` ([`sleep.rs`](../../src/structural/sleep.rs))
- **Class:** Derived (zero free threshold)
- **Derivation / justification:** Detects reordered spurious cycles missed at order 0 and voids positive sleep agreement flux on failing grounded `S-B` ports while preserving `I4` (`R5(b)`, DR #49)
- **Telemetry counter:** `SleepMatchFailures` (`sleep_match_failures`)
- **Sensitivity / empirical evidence:** `8,617` match failures across `20..220` with `max_epistemic_mdl_err = 1.31e-13 <= 1e-11`
- **Implementation status:** Implemented
- **Evidence:** Commit `7687172`; `two_sample_kt_test_distinguishes_order_d_cycles_missed_by_order_zero`; `r5b_sb_kt_match_test_pass_and_fail_voids_positive_flux_only_preserving_i4`

### Parameter 056

- **Constant:** `R5(c)` Popperian deterministic loopback refutation
- **Value:** Escrows positive sleep agreement flux per comparator in `S-A`/`S-B` and voids it whenever `segment_loopback_disagreements[m] > 0` ($\ge 1$ deterministic disagreement); `S-B` adds retroactive `Step 3` replay disagreement debits and persistent `sleep_port_consensus`
- **Config / code path:** `EscrowedSleepAgreement`, `segment_loopback_disagreements`, `sleep_port_consensus`, `ArkheLearner::run_sleep_segment` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived (Popperian asymmetry; zero threshold)
- **Derivation / justification:** Eliminates spurious survival when wake-calibrated $p_{\text{null}} = 2^{-k}$ grants positive net agreement on partial deterministic mismatches (e.g., $5/6 > 1/4$ at $k=2$) while conserving `I4` (`R5(c)`, DR #50)
- **Telemetry counter:** `sleep_excisions`, `sleep_starvation_excisions`, `I4` audit trace
- **Sensitivity / empirical evidence:** Enables `1.00` `PL1:k2` excision (`0` survival segs) and `0.880` (`S-A`) `PL2:k2:noisy` excision across `20..220` with `I4` conserved (`1.31e-13`)
- **Implementation status:** Implemented
- **Evidence:** Commit `089ed72`; `r5c_k2_five_sixths_spurious_ring_refuted_and_excised_in_sa_and_sb_with_i4`; `r5c_pl1_k2_sb_retroactive_debit_and_persistence_excise_within_envelope`

### Parameter 057

- **Constant:** `I6` sleep pause of `juvenile_ticks` & `smoothed_drain_rate`
- **Value:** Freezes `juvenile_ticks` countdown (`pause_juvenile_countdown = true`) and `smoothed_drain_rate` updates during `run_sleep_segment`
- **Config / code path:** `EconomyState::pause_juvenile_countdown`, `set_pause_juvenile_countdown` ([`economy.rs`](../../src/structural/economy.rs)), [`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived (`I6` corollary)
- **Derivation / justification:** Prevents sleep segments from aging juvenile cones or distorting wake `ReserveCap::HorizonDerived` reserve ceilings (`I6`, DR #50)
- **Telemetry counter:** `i6_violations`
- **Sensitivity / empirical evidence:** `0` `I6` violations across `7,200` `20..220` runs
- **Implementation status:** Implemented
- **Evidence:** Commit `089ed72`; `sleep_pauses_juvenile_ticks_while_mature_nodes_still_starve`; `sleep_pauses_juvenile_countdown_and_protects_zero_disagreement_cones_while_pruning_mature_spurious`

### Parameter 058

- **Constant:** `R2` paired wake envelope & zero-flux sleep sensitivity skip
- **Value:** Equal substrate ticks ($T_{\text{total}}$) + paired wake-only node-eval cap `max_episode_node_evals` across growth and surgery (`can_afford_extra_node_evals`), plus `counterfactual_sensitivity_sleep_masked_audited` skipping zero-flux outputs/latches/comparators
- **Config / code path:** `ComputeLedger`, `run_wake_sleep_episode_with_cap` ([`sleep.rs`](../../src/structural/sleep.rs)), `ArkheLearner::max_episode_node_evals` ([`learner/mod.rs`](../../src/structural/learner/mod.rs)), `counterfactual_sensitivity_sleep_masked_audited` ([`sensitivity.rs`](../../src/structural/sensitivity.rs)), `sleep_over_wake_node_eval_ratio` ([`sleep_runner.rs`](../../src/harness/sleep_runner.rs))
- **Class:** Pre-registered accounting & Derived budget cap
- **Derivation / justification:** Guarantees sleep never wins by consuming more node evaluations than wake-only (`node_eval_ratio <= 1.0`, `R2`, `I5`, DR #49–#50, DR #52)
- **Telemetry counter:** `ComputeLedger` (`live_step_node_evals`, `candidate_replay_node_evals`, `sensitivity_node_evals`)
- **Sensitivity / empirical evidence:** `max_node_eval_ratio_sleep_over_wake = 1.0000` (`frac_le_1 = 1.0000`) and `max_compute_ledger_diff = 0` across `7,200` `20..220` runs; `DR #52` dev `520..720` audit (`r2_dev_ledger_comparison.json`) verified `0/7,200` raw overruns (`max_raw_ratio = 1.000000`, `masked_overrun_count = 0`; `passive_live_only` `645` `S-A` / `1,075` `S-B`; seed-0 `ChannelFault:k2:clean` `0.985995` raw vs. `0.985131` historical); `M4b` `G4B.1` mandates strict raw `sleep_total_node_evals <= wake_total_node_evals` alongside historical ratio + component counts in `tail_metrics`
- **Implementation status:** Implemented
- **Evidence:** Commits `d053aea`, `089ed72`; `i5_equal_compute_substrate_tick_equality_and_node_eval_audit_ledger`; `r2_wake_envelope_cap_bounds_sleep_episode_node_evals_under_i4`; `r2_dev_ledger_comparison.json`

| `ExplorerConfig` (`max_inputs`, `max_outputs`, `max_total_ports`, `max_subgraph_nodes`, `max_cones_per_root`, `max_egraph_nodes`, `max_egraph_classes`, `max_rewrite_steps`, `max_compositions`, `max_semantic_joins`, `semantic_probe_ticks`, `require_nontrivial_h7`) | `4`, `2`, `4`, `12`, `48`, `512`, `256`, `32`, `32`, `64`, `24`, `true`; `consolidation_enabled = false` default ([`growth/mod.rs`](../../src/structural/growth/mod.rs)) | `GrowthConfig::consolidation_enabled`, `GrowthConfig::explorer_config`, `ExplorerConfig` ([`egraph/mod.rs`](../../src/structural/egraph/mod.rs)) | Search bound / Opt-in toggle | Derived from Phase 1 sensitivity (`max_total_ports <= 4` covers `99.7%` of H7) & `AXIOM_SET_VERSION = "arkhe_level0_v1"` canonical H7 rubric (`C1..C4`, `R1..R10`) | `ExplorerTelemetry` (`cones_seeded`, `matches_*`, `egraph_*`, `semantic_joins_*`, `checker_steps`, `proof_unknown_count`, `excluded_*`, `saturated`, `truncated`), `ConsolidationTelemetry` | Verified on `0..=19` `pilot-m4b` (`t_20 = 31.13s`, `90,630` Class (a) repeats / `95` trivial / `6` 1-step excluded; `29` spontaneous H7 promotions at `B = +38.14b`, `0` atomic mismatches) | Implemented (`Phase 2`, opt-in) | `phase2_proof_deployment_pilot.md`; `pilot_smoke_0_19.json`; [`tests/m4b_pilot.rs`](../../tests/m4b_pilot.rs) |
| `ProofBudget` (`max_input_valuations`, `max_sequential_input_valuations`, `max_product_states`, `max_transitions`) | `65_536`, `256`, `4_096`, `131_072` | `ProofBudget` ([`mod.rs`](../../src/structural/proof_checker/mod.rs)) | Compute guardrail / Soundness bound | Exhaustive `2^(k*m)` combinational sweep and reset+live finite product-state bisimulation (covering `Delay` + `TicksPerHop` edge regs); `ProofOutcome::Unknown` aborts promotion with zero mutation | `checker_steps`, `proof_unknown_count`, `promotions_rejected_proof_unknown` | Exercised at default (`29/29` archive rechecks passed) and tight `ProofBudget(1, 1, 1, 1)` adversarial exhaustion (`adv_f_proof_budget_exhaustion_unknown`: `0` mutation) | Implemented (`Phase 2`) | `structural::proof_checker::tests::*`; `adversarial_a_to_f_rejections_and_zero_learner_mutation`; `pilot_smoke_0_19.json` |

### 1.1 Verification & Profiler Harness Constants (`src/verify_m2a/`, `src/verify_m2b/`, `src/verify_m3/`, `src/verify_m4a/`, & retired `verify_m1`)

- `DEFAULT_HORIZON` = `1024`, `HOLDOUT_SEED_START` = `10_000`, `HOLDOUT_SEED_END` = `10_019` (retired `src/verify_m1/mod.rs`): Pre-registered M1a panel horizon & untouched M1 holdout guard.
- `DEFAULT_M1B_HORIZON` = `2000` (retired `src/verify_m1/m1b.rs`): Pre-registered M1b online horizon.
- Holdout seed ranges are maintained centrally in [`HOLDOUT_BANKS`](../../src/stats.rs): `10_000..=10_019`, `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_099` (`M4a`, consumed once at `0f62e2f` under `S3` `#65`), and `20_300..=20_399` (`M4b` v1 confirmation, consumed once at `d921621` and sealed under `DR #54`) are all permanently closed unconditionally (`allow_with_flag: false`). All reject even with `--holdout`. M2a defaults remain `DEFAULT_M2A_HORIZON = 2000`, `DEFAULT_M2A_WARMUP = 500`, `DEFAULT_M2A_BUDGET = 200_000`, and `G2A4_EPSILON = 0.05`.
- `verify-m2b` suite & holdout guard constants ([`src/verify_m2b/mod.rs`](../../src/verify_m2b/mod.rs)): `DEFAULT_M2B_HORIZON = 2_000`, `DEFAULT_M2B_WARMUP = 500`, `DEFAULT_M2B_BUDGET = 200_000`, `DEFAULT_M2B_LOOPBACK_TICKS = 128` (`2 * W_diag`), permanently unconditionally closed ranges (`allow_with_flag: false`) `10_000..=10_019` (`M1`), `30_000..=30_019` (`M2a`, `aa6fb6d`), `40_000..=40_019` (`M2b`, `b211afa`), `50_000..=50_019` (`M3 v1`, `dd13839`), `50_100..=50_199` (`M3 v2`, `2b62140`), and `60_000..=60_099` (`M4a`, `0f62e2f`), `G2B1_TARGET_RATE = 0.90`, `G2B2_TARGET_RATE = 0.90`, `G2B3_TARGET_RATE = 0.95`, `G2B4_TARGET_RATE = 0.85`, `G2B5_TARGET_RATE = 0.90`, `G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL = 1e-11`, `G2B1_EXCESS_BITS_MAX = 0.005`, `G2B4_NOISE_EPSILON = 0.05`, `G2B4_KT_DIFF_MAX = 0.040`, `G2B4_DISAGREEMENT_TOL = 0.040`, `G2B5_FAULT_TICK = 1_000`, `G2B5_RECOVERY_WINDOW_TICKS = 64`, `G2B5_POST_FAULT_KT_ADVANTAGE_MIN = 0.15` (`cli_verify_m2b_refuses_holdout_ranges`).
- `verify-m3` suite constants ([`src/verify_m3/mod.rs`](../../src/verify_m3/mod.rs)): `M3_MAX_SETTLE_TICKS = 2_000`, `M3_INJECTION_TICK_BUDGET = 200_000`, `M3_SPONTANEOUS_T2000 = 2_000`, `M3_SPONTANEOUS_T8000 = 8_000`, `M3_SPONTANEOUS_BUDGET_T8000 = 800_000`, `M3_SPONTANEOUS_WARMUP = 500`, `G31_CONSERVATION_TOL_BITS_PER_SYMBOL = 1e-11`, `G32_CLEAN_EXCESS_MAX = 0.005`, `G32_CLEAN_RAW_KT_MAX = 0.0075`, `G32_NOISY_KT_DIFF_MAX = 0.040`, `G33_D2_TRANSIENT_KT_EXCESS_MAX = 0.020`, `G33_D2_PAIRED_KT_DIFF_MAX = 0.015`, `G35B_MIN_SPLIT_TAX_BITS = 6.58`, `G31_TARGET_RATE = 1.0`, `G32_TARGET_RATE = 0.90`, `G33_TARGET_RATE = 0.90`, `G34_TARGET_RATE = 0.90`, `G35A_TARGET_RATE = 0.95`, `G35B_TARGET_RATE = 1.0`; Option B confirmation & holdout ranges: M3 v2 confirmation `20100..=20199` (`100` seeds, `5 × 20`) and M3 v2 holdout `50_100..=50_199` (`100` seeds, consumed once at `2b62140` under `S3` `#32` / `S4` `#36`), plus M4a confirmation `20200..=20299` (`100` seeds, `5 × 20`) and M4a holdout `60_000..=60_099` (`100` seeds, consumed once at `0f62e2f` under `S3` `#65`). Holdout guards unconditionally reject (`allow_with_flag: false`, even with `--holdout`) `M1` (`10_000..=10_019`), `M2a` (`30_000..=30_019`), `M2b` (`40_000..=40_019`), `M3 v1` (`50_000..=50_019`, consumed at `dd13839` and superseded), `M3 v2` (`50_100..=50_199`, consumed at `2b62140` and permanently closed), and `M4a` (`60_000..=60_099`, consumed at `0f62e2f` and permanently closed) across `verify-m2a`, `verify-m2b`, `verify-m3`, `explore-m4a`, and `verify-m4a`.
- `verify-m4a` & `explore-m4a` suite constants ([`src/harness/tasks.rs`](../../src/harness/tasks.rs), [`src/harness/oracle.rs`](../../src/harness/oracle.rs), [`src/harness/sleep_runner.rs`](../../src/harness/sleep_runner.rs), [`src/verify_m4a/verify.rs`](../../src/verify_m4a/verify.rs), and [research_record.md §13](research_record_m0_m4b.md#13-milestone-4a-h5--h6-implementation--verification-record-2026-11-25)):
  - **Implemented M4a-0 task/oracle/explore constants:** `DEFAULT_M4A_HORIZON = 8_000` (`SP` & `CT` tasks), `DEFAULT_M4A_PL_HORIZON = 2_000` (`PL1`/`PL2` tasks), `DEFAULT_M4A_NOISE_EPSILON = 0.05`, `DEFAULT_M4A_FAULT_TICK = 1_000`, `DEFAULT_MAX_LOOPBACK_ATTRACTOR_STEPS = 65_536`, frozen continuation evaluation window $W_{\text{obs}} = 256$ (`observation_horizon`, `G4A.4`), and `check_explore_m4a_seed_range_holdout` blocking confirmation `20_200..=20_299` and closed holdout `60_000..=60_099` (`holdout_and_confirmation_guards_reject_blocked_ranges`).
  - **Implemented `verify-m4a` gate thresholds (`DR #50`, verified at `0f62e2f`, `docs/evidence/m4a/`):** `G4A.1` `max_epistemic_mdl_err <= 1e-9` b/sym, `compute_ledger_diff == 0`, `node_eval_ratio <= 1.0`, `sprout_blocked_max_nodes == 0` (`P_target = 1.0` both strata); `G4A.2` `I1`/`I2`/`I6`/`I7` (`P_target = 1.0` both strata); `G4A.3` (`Noisy` $M=3$ positive-opportunity `SP` tasks: `SP:Period6_LagRedundancy:k2:noisy`, `SP:MV_Periodic:k1:noisy`, `SP:MV_Periodic:k2:noisy`): $m = 0.0$ bits on `eval_l_epi_advantage_bits`, `P_target = 0.55`, Bonferroni FWER $\alpha = (0.01/3)/2 = 0.001667$, `mean >= +15.0` bits, `median > 0.0` bits; `G4A.4` (`M=14` `SP`+`CT` per stratum): `Clean` $\delta_{\text{clean}} = 0.05$ b/sym (`P_target = 1.0`), `Noisy` $\delta_{\text{noisy}} = 0.35$ b/sym (`P_target = 0.85`, FWER `0.01/14 = 0.000714`, task `mean <= 0.10`, `p95 <= 0.35`); `G4A.5` (`PL` $M=4$ per stratum): `Clean` `P_target = 1.0`, `max_spurious_survival_segments <= 1`, `Noisy` `P_target = 0.75`, FWER `(0.01/4)/2 = 0.00125`, `spurious_survival_segments <= 4`, `median <= 2.0`; `G4A.6` (`Clean` `P_target = 1.0`, `Noisy` `P_target = 0.90` + hard `max_port_locks_lost == 0` across 100% of seeds); `G4A.7` (`H6` equivalence margin $\delta_6 = 10.0$ bits across the `11` active `G4A.3` + `G4A.5` falsification tasks). Seed banks: `0..20` smoke, `20..220` M4a-0 characterisation (frozen), `520..720` M4a dev sweep, `20_200..=20_299` confirmation, and `60_000..=60_099` single-shot holdout (consumed once at `0f62e2f` under `S3` `#65` and permanently closed `allow_with_flag: false` via `VERIFY_M4A_HOLDOUT_BANKS = crate::stats::HOLDOUT_BANKS`).
- `B5` Phase 0 profiler grid constants (retired `src/verify_m1/profile.rs`): `DEFAULT_PROFILE_HORIZON = 512`, `DEFAULT_ENDOGENOUS_HORIZON = 1_024`, `ENDOGENOUS_WARMUP_TICKS = 500`, `PROFILE_MAX_EVAL_TICKS = 500_000`, `PROFILE_NODE_SCALES = [0, 2, 4, 8, 16, 24, 32]`, `PROFILE_CHANNEL_SCALES = [1, 2, 4, 8]`, `PROFILE_DIAGNOSTIC_EPSILON = 0.15`, `ENDOGENOUS_NOISE_EPSILON = 0.05`.

---

## 2. Structural Mechanics & Retired Baseline Items

- **Multi-channel isolation (`PortDevelopmentalState`, [`tests/multi_channel_development.rs`](../../tests/multi_channel_development.rs)):** **Implemented (`a47ff8d`, `22954df`).** Replaces global juvenile freeze and port-0 snapshot hardcoding ([§2.1 Per-port development](#21-parameter-scaling-derivations--deferred-rules), DR #34 `Q4`). `port_epoch_snapshots(port)` keys snapshots strictly per port (`Some` for `0..K`, `None` out of range); [§3.3](#33-b7-multi-channel-lock-time-ratio-measurements) reports empirical solo vs concurrent lock-time ratios across `K=2` and `K=3`.
- **Retired spatial parameters:** `GridShape` (`grid_rows`, `grid_cols`), `max_relay_hops`, `Coord`, `PerimeterSide`, `BoundaryAnchor`, `wiring_topology` were deleted in commit `deb200a` under Charter Decision Record #30 (historical reproduction preserved at tag `m1-final-lattice` `2d009b0`).
- **Retired fixed cap:** `max_energy_reserve = 25.0` was superseded by `ReserveCap::HorizonDerived` in commit `deb200a` (with Phase 1–2 golden equivalence under `ReserveCap::Fixed(25.0)` verified in [research_record.md §7.0](research_record_m0_m4b.md#70-readiness-a1-phase-12-bit-identity-proof)).

### 2.1 Parameter Scaling Derivations & Deferred Rules

Durable mathematical derivations consolidated from retired `doc/coordinate_free_scaling_plan.md` §§2.2–2.8:

- **Lifecycle of Milestone-Scoped Scaffolding Constants ([`.github/copilot-instructions.md` Rule 2](../../.github/copilot-instructions.md)):** Constants fixed to make an early milestone tractable (such as `juvenile_ticks = 128` or `diagnostic_window = 64` at $K=1, \tau \le 3$) are **Milestone-Scoped Scaffolding**, not immutable forever. When a subsequent milestone expands a scale axis ($\tau, K, k, N$) and a scaffolding constant binds for a reasoned structural or mathematical cause (e.g., $\gamma^{\tau-1}$ credit attenuation and $\tau$-tick pipeline fill across deep `Delay` chains), it is replaced by a reasoned **Derived** scaling law (no magic numbers; reducing identically to the M1 value at M1 scale where appropriate, or re-blessing `tests/golden_traces.rs` with written rationale and prior-milestone verification suite invariance proof).
- **Horizon-derived reserve ceiling (`ReserveCap::HorizonDerived`, DR #31 & M2a `3-a`):** Under `CalibratedPointForecast`, mismatch loss is $\log_2((1-q)/(1-p_{\text{null}}))$ (set by empirical predictor confidence $q$, not $O(k)$ width; width enters hit reward $\log_2(q/p_{\text{null}})$ via $p_{\text{null}} \sim 2^{-k}$). Earlier drafts proposing $k / \ln 2$ or debt multiplier $\beta = 2.0$ ("recovering `25.0`") were rejected as spurious unit conversions and post-hoc fitting. Option B sets $E_{\max}(v) = \max(E_{\text{init}}, W_{\text{obs}} \cdot \text{effective\_drain}(v))$ with no free multiplier, where instant $\text{drain}(v) = \sum_p \text{share}(v, p) \log_2((1-p_{\text{null}}(p))/(1-\hat{q}_p))$ (`1 - q` guarded by `RESERVE_MISMATCH_DENOM_FLOOR = 1e-12`) and across mature ticks `smoothed_drain_rate` persists $\text{effective\_drain} = \max(\text{drain}, \gamma \cdot \text{smoothed\_drain\_rate})$ so transient single-tick zero-share dropouts decay geometrically instead of collapsing $E_{\max}(v)$ to $E_{\text{init}}$. Because $\hat{q}_p$ falls as mismatches accumulate and partial matches still pay reward, $E_{\max}(v)$ does not guarantee starvation in $\le W_{\text{obs}}$ ticks universally (see [§3.2](#32-b6-multi-seed-regime-shift-latency-distribution)).
- **Compute guardrail (`max_nodes` & `effective_max_nodes`, DR #33, M2a `1-a`, & M3 `Option 4B` `#46`):** Scaling $N_{\max} = K \times 16$ was rejected at $K=1$ because it halved M1's limit (`32 -> 16`). At `M2a` (`redundancy_sprouting = false`), `effective_max_nodes(K, growth_config) = K * max(max_nodes, 2 * deepening_max_lag + 8)` (`32 K`) prevented deep lag-band binary pairings on one unsolved port from starving unrelated channels while preserving `32` at $K \le 1$. Under `M2b`/`M3` (`redundancy_sprouting = true`), each channel additionally maintains a Stage-3 causal-disjoint backup derivation (lag depth $\le \tau_{\text{deep}}$), `COMPARATOR_PRIMITIVE_COUNT = 2` (`Sub`, `Eqz`), and `2` fan-out `Split` taps, adding `stage3_allowance = tau_deep + COMPARATOR_PRIMITIVE_COUNT + 2` (`16` at defaults) to `floor = (2 * tau_deep + 8) + stage3_allowance` (`48 K`, i.e. `144` at $K=3$, while remaining `32` for $K \le 1$ and `32 K` when `!redundancy_sprouting`). Checked once per candidate prior to replay (`SproutMotifOutcome::BlockedMaxNodes`) and emitted at proposal level (`sprout_blocked_max_nodes += 1`) only when `best_circuit.is_none()` (and per-period in `evaluate_ring_period`); any run with `SproutBlockedMaxNodes > 0` marks the case `Excluded`.
- **Maturation-horizon MDL amortization (`J_mat` / `rank_scale`, M2a `2-a`) & `effective_juvenile_ticks` (`d2-A`):** Interior node credit attenuates by $\gamma^{d_{\text{cone}} - \tau_{\max}}$ along deep synchronous delay chains, so metabolic survival (`projected_survival`) and node maturation grace (`node.juvenile_ticks`) scale with `effective_juvenile_ticks(d_cone)` (`128` at $d_{\text{cone}} \le 3$). By contrast, output-port statistical data compression (`facts_code_bits` over `W_diag`) is depth-invariant: `amort_scale` and `rank_scale` both use the uniform horizon ratio `(juvenile_ticks / W_diag).max(1.0)` (`2.0` at defaults for $K > 1$ or $d_{\text{cone}} > \tau_{\max}$, `1.0` at $K=1, d_{\text{cone}} \le 3$), avoiding exponential $\gamma^{-d}$ overfitting of noise while evaluating $L(C)$ against the same maturation horizon across `W_diag = 64`.
- **Sibling-port non-regression (`4-a`):** Multi-channel `evaluate_sprout_motif` records per-port mismatches on all currently driven sibling ports `q != out_port` (`e_curr_by_port[q]`, `e_cand_by_port[q]`) and rejects any candidate that regresses a driven sibling (`e_cand_by_port[q] > e_curr_by_port[q]`), protecting locked cones against upstream `Split` hop shifts under `WireDelayMode::TicksPerHop`.
- **Per-port cone-local maturity (`PortDevelopmentalState`, DR #34):** Each output sink $p$ maintains its own `DiagnosticBuffer`, sprout cadence timer, primed check, and cone-local maturity predicate $\text{CanSprout}(p) \iff \forall v \in \text{UpstreamCone}(p),\ \text{juvenile}(v) = 0$. Juvenile node outputs are excluded from every port's candidate feature pool (`build_signal_pool`), structural edits reset only ports where `port_cone_changed` holds, and sprout checks rotate starting port via `tick mod K` (reducing identically to M1 at $K = 1$).
- **Unified observation horizon ($W_{\text{obs}}$, DR #31):** Both `ObservationWindow` capacity and `HorizonDerived` reserve bounding call `observation_horizon(&econ, &growth) = t_juv + 2 * W_diag` (`256` at defaults). Note $W_{\text{obs}} \ge W^* = \Delta L / \Delta I$ holds for M1 `NoisyAlternating(k=1)` ($W^* \approx 152.9$) but is not a universal theorem across arbitrary motif debts or noise levels; `CandidateUndecidable` counts candidates whose crossover exceeds `obs_window`.
- **Miller–Madow support & M5 estimator scaling:** `score_feature_group` uses observed empirical joint and residual support. However, empirical support does not prevent plug-in bias from exceeding entropy at large alphabets (e.g., at $N = 64$ with all-distinct symbols, $(63 \cdot 63)/(2 \cdot 64 \ln 2) \approx 44.7$ bits vs. $\log_2 64 = 6$ bits). M5 will evaluate (1) scaling $W_{\text{diag}}$ with observed joint support vs. (2) replacing (`mi_threshold_bits`, Miller–Madow, `min_match_gain`) with a single prequential KT code-length gain test.
- **Iterative lag & candidate search deepening (DR #32, implemented in M2a `e9fc185` / `918cb02`):** Reactive lag $\tau_{\max} = 3$, `candidate_feature_cap = 6`, and ring period range `2..=6` are search bounds rather than model constraints (since materialized `Delay` nodes pay exact $L(C)$). On multi-channel runs (`K > 1`), autonomous delay-ring closure (`Stage 2b`) runs before progressive delta bands `(3..=6] -> (6..=12]` up to `deepening_max_lag = 12` (`C2-a`), deferring lossy Stage-0 (`e_cand > 0`) commits across deepening so exact deep-lag couplings beat transient short-lag correlations while preserving exact M1 reduction at $K = 1$.
- **Regime-stratified & pooled multi-bank acceptance ([`src/stats.rs`](../../src/stats.rs), [Charter §2.8](../foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate), DR #39, DR #47, & Cochran fallback):** Compound per-bank hurdles reject reliable learners across many banks (e.g., $\Pr(\text{Bin}(20, 0.95) \ge 18) = 0.9245 \implies 0.9245^{100} \approx 0.04\%$), whereas unstratified pooling across heterogeneous tasks can mask concentrated zero-pass task failures (such as M3 v1 `MV_AddEqz_k2_Comb` scoring `0/20` inside `180/200`). Under Statistical Policy Option A+B+D (`StratifiedGateAudit`), `Clean` ($\varepsilon = 0.0$) and `Noisy` ($\varepsilon > 0.0$) tasks are stratified separately (`G2A.4` 9 tasks run at `G2A4_EPSILON = 0.05` under `GateRegime::Noisy`); each stratum enforces (1) stratum-level 99% Clopper–Pearson lower bound + 1% homogeneity, (2) per-task FWER binomial lower-tail check and across-bank homogeneity at $\alpha = 0.01 / M_{\text{stratum}}$ (exact `total_successes == total_trials` when `target_rate >= 1.0`), (3) per-seed `Clean` task conjunction (`seed_conjunction_multi_bank`), and (4) finite per-task Option D `tail_metrics` (`update_max_finite` / `update_min_finite`). Whenever Cochran's validity threshold ($E_{\min} = \min_{b} \min(n_b \hat{p}, n_b (1 - \hat{p})) \ge 5.0$) holds, Pearson's asymptotic $\chi^2_{B-1}$ $p$-value is used; when $E_{\min} < 5.0$, [`src/stats.rs`](../../src/stats.rs) (`conditional_permutation_chi2_p_value`) evaluates the exact conditional permutation tail over `100,000` deterministic `ChaCha8Rng::seed_from_u64(0)` replicates fixing $[n_b]$ and pooled successes. From M3 v2 onward, confirmation and single-shot holdouts run 100 seeds (`5 × 20`), consumed holdout ranges are permanently unconditionally closed (`allow_with_flag: false`), and `S3`/`S4` progression requires `python3 scripts/check_retained_baselines.py --require-clean` against `docs/retained_baselines.json`.

---

## 3. Compute Profile & Measurement Tables

All binaries built from clean git commit `7649e2caa38e78575381c03d8e6952118a816fc6` (`dirty=false`), `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `x86_64-unknown-linux-gnu`, **`source_tree_fnv1a128 = 26e9d332905dd6a6aeadce50c5266fa3`** (16 CPU cores).

### 3.1 `B5` Compute & Counter Profile (Phase 0)

Generated via `python3 scripts/measure_compute_profile.py --skip-build --with-m1-gates --seed-offset 0 --seeds 5 --gate-seeds 20` (`seed_offset=0`, `seeds=5`, `horizon=512`, `endogenous_horizon=1024`, `max_eval_ticks=500000`).

#### Controlled `steady_clean` (`us/tick` mean [eval_ticks/tick])

| $N$ | $K=1$ | $K=2$ | $K=4$ | $K=8$ |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 2.04 [0.00] | 9.90 [0.00] | 66.96 [0.00] | 516.97 [0.00] |
| 2 | 11.40 [0.00] | 25.80 [0.00] | 100.89 [0.00] | 600.07 [0.00] |
| 4 | 16.05 [0.00] | 35.10 [0.00] | 127.37 [0.00] | 689.24 [0.00] |
| 8 | 29.30 [0.00] | 60.18 [0.00] | 189.54 [0.00] | 887.32 [0.00] |
| 16 | 67.10 [0.00] | 126.45 [0.00] | 336.89 [0.00] | 1311.10 [0.00] |
| 24 | 131.12 [0.00] | 219.85 [0.00] | 527.85 [0.00] | 1747.49 [0.00] |
| 32 | 206.86 [0.00] | 344.59 [0.00] | 756.10 [0.00] | 2293.29 [0.00] |

#### Controlled `diagnostic_noise` ($\varepsilon = 0.15$ on all $K$ channels, `us/tick` mean [eval_ticks/tick])

| $N$ | $K=1$ | $K=2$ | $K=4$ | $K=8$ |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 8.45 [0.00] | 32.66 [1.00] | 159.26 [4.25] | 933.95 [56.33] |
| 2 | 17.83 [0.00] | 50.83 [0.80] | 203.52 [4.75] | 1067.56 [53.98] |
| 4 | 25.02 [0.80] | 65.92 [3.15] | 245.09 [8.60] | 1190.65 [75.71] |
| 8 | 38.77 [3.30] | 92.39 [4.10] | 309.40 [14.34] | 1404.75 [89.55] |
| 16 | 79.41 [0.80] | 164.36 [2.40] | 476.13 [22.20] | 1874.07 [130.85] |
| 24 | 138.70 [0.00] | 264.80 [4.25] | 687.29 [18.61] | 2424.47 [117.76] |
| 32 | 230.62 [0.00] | 408.93 [0.00] | 961.34 [0.00] | 3067.05 [0.00] |

*(Notice at $N=32$ under `diagnostic_noise`, `sprout_blocked_max_nodes` fired `160` ($K=1,2$), `483` ($K=4$), and `3055` ($K=8$) times while `eval/tick` stayed `0.00` — proving the single pre-check avoids wasting replay budget when saturated.)*

#### Endogenous Online Workloads ($T=1024$, `warmup=500`, seeds `0..5`)

| Task | $k$ | $K$ | $\varepsilon$ | us/tick (mean/max) | eval/tick | final_nodes | post500_err | sprout/ring/starve/idle | reserve_clip_cnt | reserve_clip_bits | mismatch_floored | blocked_max_nodes | cand_undecidable | cand_truncated | lag_bound | ring_bound |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `K=1:Motif011(k=1,clean)` | 1 | 1 | 0.00 | 12.57 / 12.61 | 11.75 | 4 | 0 | 10/0/0/0 | 1070 | 582.45 | 0 | 0 | 0 | 10 | 0 | 0 |
| `K=1:Motif013(k=2,clean)` | 2 | 1 | 0.00 | 14.71 / 14.74 | 15.38 | 5 | 0 | 10/0/0/0 | 2135 | 1529.54 | 0 | 0 | 0 | 10 | 0 | 0 |
| `K=1:Motif013(k=2,eps=0.05)` | 2 | 1 | 0.05 | 16.62 / 20.65 | 18.48 | 4 | 0 | 9/5/0/0 | 124 | 370.95 | 0 | 0 | 1 | 10 | 0 | 0 |
| `K=2:(Alt,Motif011)(k=1,clean)` | 1 | 2 | 0.00 | 43.89 / 43.96 | 16.75 | 5 | 0 | 15/0/0/0 | 1070 | 564.23 | 0 | 0 | 10 | 15 | 0 | 0 |
| `K=4:(4 motifs)(k=1,clean)` | 1 | 4 | 0.00 | 210.68 / 211.51 | 16.36 | 7 | 0 | 20/0/0/0 | 1040 | 1088.85 | 0 | 0 | 30 | 20 | 0 | 0 |
| `K=8:(8 motifs)(k=1,clean)` | 1 | 8 | 0.00 | 1329.00 / 1330.72 | 49.83 | 18 | 0 | 45/5/0/0 | 4020 | 2371.74 | 0 | 0 | 50 | 50 | 0 | 0 |

#### Aggregated Cliff & Bound Counter Totals (`B5` + `dev 0..20`)

| Suite | reserve_clip_cnt | reserve_clip_bits | mismatch_floored | blocked_max_nodes | cand_undecidable | cand_truncated | lag_bound | ring_bound |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `profile:controlled_sweep` | 53376 | 362.46 | 0 | 3871 | 601 | 81 | 0 | 0 |
| `profile:endogenous_runs` | 9459 | 6507.76 | 0 | 0 | 91 | 115 | 0 | 0 |
| `verify-m1a` (seeds `0..20`, `all_passed=true`) | 0 | 0.00 | 0 | 0 | 0 | 0 | 0 | 0 |
| `verify-m1b` (seeds `0..20`, `all_passed=true`, `excluded=0`) | 752272 | 498168.74 | 0 | 0 | 260 | 893 | 820 | 0 |

---

### 3.2 `B6` Multi-Seed Regime-Shift Latency Distribution

Measured via `cargo test --locked --test regime_shift -- --test-threads=1 --nocapture` (`2 passed; 0 failed`), with unified `W_obs = observation_horizon(&econ, &growth) = 256`:

- **Single-seed trace (`shift_tick=350`, `Motif5 -> Alt(k=1,clean)`):** `W_obs=256`, `starve_tick=Some(543)`, `delta_starve=Some(193)`, `resprout_tick=Some(543)`, `clipped_count=55`, `clipped_bits=36.749`.
- **Multi-seed distribution (seeds `0..10`):**

| Pair | Seeds | $W_{\text{obs}}$ | Starved | Resprouted | Within $\le W_{\text{obs}}$ | Latency min/p50/mean/p95/max | Max/$W_{\text{obs}}$ | ClippedCount mean | ClippedBits mean |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- | ---: | ---: | ---: |
| `Motif5->Alt(k=1,clean)` | 10 | 256 | 10/10 | 10/10 | 10/10 | 207 / 207.0 / 207.0 / 207.0 / 207 | 0.809x | 57.0 | 57.2 |
| `Alt(0,1)->Constant(0)(k=1)` | 10 | 256 | 10/10 | 10/10 | 10/10 | 143 / 143.0 / 143.0 / 143.0 / 143 | 0.559x | 0.0 | 0.0 |
| `Motif013->Mod3(k=2,clean)` | 10 | 256 | 10/10 | 10/10 | 10/10 | 20 / 20.0 / 20.0 / 20.0 / 20 | 0.078x | 589.0 | 726.3 |
| `Motif5->Alt(k=1,eps=0.05)` | 10 | 256 | 10/10 | 10/10 | 2/10 | 239 / 294.0 / 307.2 / 355.0 / 399 | 1.559x | 15.5 | 18.0 |

---

### 3.3 `B7` Multi-Channel Lock-Time Ratio Measurements

Measured via `cargo test --locked --test multi_channel_development -- --nocapture` (`3 passed; 0 failed`, seeds `0..10`):

| Setting | Channel | Locked | Solo p50/max | Multi p50/max | Ratio min/p50/mean/p95/max | MaxSnapshots |
| :--- | ---: | ---: | :--- | :--- | :--- | ---: |
| `K=2:(Alt,Motif011) Combinational` | ch0 | 10/10 | 64/64 | 64/64 | 1.00/1.00/1.00/1.00/1.00x | 1 |
| `K=2:(Alt,Motif011) Combinational` | ch1 | 10/10 | 255/255 | 255/255 | 1.00/1.00/1.00/1.00/1.00x | 3 |
| `K=2:(Alt,Motif011) TicksPerHop` | ch0 | 10/10 | 64/64 | 67/67 | 1.05/1.05/1.05/1.05/1.05x | 1 |
| `K=2:(Alt,Motif011) TicksPerHop` | ch1 | 10/10 | 66/66 | 66/66 | 1.00/1.00/1.00/1.00/1.00x | 1 |
| `K=3:(Alt,Motif011,Motif001) Combinational` | ch0 | 10/10 | 64/64 | 64/64 | 1.00/1.00/1.00/1.00/1.00x | 1 |
| `K=3:(Alt,Motif011,Motif001) Combinational` | ch1 | 10/10 | 255/255 | 65/65 | 0.25/0.25/0.25/0.25/0.25x | 1 |
| `K=3:(Alt,Motif011,Motif001) Combinational` | ch2 | 10/10 | 66/66 | 67/67 | 1.02/1.02/1.02/1.02/1.02x | 1 |
| `K=3:(Alt,Motif011,Motif001) TicksPerHop` | ch0 | 10/10 | 64/64 | 64/64 | 1.00/1.00/1.00/1.00/1.00x | 1 |
| `K=3:(Alt,Motif011,Motif001) TicksPerHop` | ch1 | 10/10 | 66/66 | 66/66 | 1.00/1.00/1.00/1.00/1.00x | 1 |
| `K=3:(Alt,Motif011,Motif001) TicksPerHop` | ch2 | 10/10 | 66/66 | 66/66 | 1.00/1.00/1.00/1.00/1.00x | 1 |

---

### 3.4 `A5` M1 Verification Results (Commit `7649e2c`)

All three runs executed on compiled Release binary `7649e2caa38e78575381c03d8e6952118a816fc6` (`source_tree_fnv1a128 = 26e9d332905dd6a6aeadce50c5266fa3`):

| Bank / Suite | Command | Outcome | Case / Bank Counts | `excluded_cases` | `sprout_blocked_max_nodes` | Wall time (16 cores) | Key Cliff / Bound Counters |
| :--- | :--- | :--- | :--- | ---: | ---: | ---: | :--- |
| Dev fast slice (`0..20`) | `target/release/arkhe verify-m1 --seed-offset 0 --seeds 20` | `all_passed: true`, `stage_gate_aborted: false` | `G1A.1`: `1959`, `G1A.2`: `1065`, `G1A.3`: `1575`, `G1A.4`: `1638`; `G1B.1`: `80`, `G1B.2`: `360`, `G1B.3`: `1104`, `G1B.4`: `666` (0 failures) | `0` | `0` | `26.159s` | `reserve_clipped_count=752,272` (`498,168.74` bits), `candidate_undecidable=260`, `candidate_list_truncated=893`, `lag_horizon_bound=820`, `ring_period_bound=0` |
| Dev multi-bank (`20..2020`, `100` banks × `20` seeds) | `target/release/arkhe verify-m1 --banks 100 --seed-offset 20 --seeds 20` | `all_passed: true`, `stage_gate_aborted: false` | M1a: **`100/100`** (`G1A.1`–`G1A.4` all `100/100`); M1b: **`100/100`** (`G1B.1`–`G1B.4` all `100/100`); 99% two-sided Clopper–Pearson LB `0.948396`, $\chi^2=0.0, p=1.0$ | `0` | `0` | `7m19.102s` | `reserve_clipped_count=75,363,346` (`49,838,263.89` bits), `reserve_mismatch_floored=0`, `candidate_undecidable=23,348`, `candidate_list_truncated=89,172`, `lag_horizon_bound=82,000`, `ring_period_bound=31` |
| Fresh confirmation bank (`20000..=20019`) | `target/release/arkhe verify-m1 --seed-offset 20000 --seeds 20` | `all_passed: true`, `stage_gate_aborted: false` | `G1A.1`: `1959`, `G1A.2`: `1065`, `G1A.3`: `1575`, `G1A.4`: `1638`; `G1B.1`: `80`, `G1B.2`: `360`, `G1B.3`: `1104`, `G1B.4`: `666` (0 failures) | `0` | `0` | `26.387s` | `reserve_clipped_count=754,924` (`498,522.64` bits), `reserve_mismatch_floored=0`, `candidate_undecidable=237`, `candidate_list_truncated=891`, `lag_horizon_bound=820`, `ring_period_bound=0` |

- **Holdout Seed Governance:** M1 holdout range `10000..=10019` was **never touched** during readiness, M2a, M2b, or M3; M2a holdout `30000..=30019` was executed once at `aa6fb6d`; M2b holdout `40000..=40019` was executed once at `b211afa`; M3 v1 holdout `50000..=50019` was consumed at `dd13839`, superseded, and permanently closed unconditionally; M3 v2 holdout `50100..=50199` was executed once at `2b62140` (`S3` `#32` / `S4` `#36`) and permanently closed unconditionally (`allow_with_flag: false`); and M4a holdout `60000..=60099` was executed once at `0f62e2f` (`S3` `#65`) and permanently closed unconditionally (`allow_with_flag: false`) (see §1.1, §6, and §7).

---

## 4. Milestone 2a Additions (Implemented & Promoted to §1, `2026-11-14`)

All pre-registered Milestone 2a additions (`S1`–`S5`, `S3-A`, `S4-A`, `S4-A.1`, `S4-A.2`, `C1-a`, `C2-a`, `G2A.2(b)`) and post-escalation derived rules (`Rec 1-a`–`Rec 5-a`, `d2-A`, Blocker 1/2 Option (a), Blocker A/B Option (a); archived in [research_record.md §§8–9](research_record_m0_m4b.md#8-milestone-2a-derived-scaling-laws--rule-4-golden-trace-rationale-2026-11-14)) were implemented across Phases 1–4 (`691ad6f`, `e9fc185`, `5886135`, `9fc8689`, `918cb02`, and `aa6fb6d`), verified across dev (`0..20`, `20..1020`), confirmation (`20020..=20039`), and single-shot holdout (`30000..=30019`, all gates `20/20`, `excluded_cases = 0`, `source_tree_fnv1a128 = 19c86928ef76420ed887c0ead7a97abe`), and promoted directly into [§1 Active Parameters, Bounds, and Guards](#1-active-parameters-bounds-and-guards) above.

---

## 5. Milestone 2b Additions (Implemented & Promoted to §1, `2026-11-15`)

All pre-registered Milestone 2b additions (`M2B-D1`–`M2B-D4` / Charter DR #40–#43) and ratified Phase 4 dev amendments (`M2B-A1`–`M2B-A3`, `M2B-B1`–`M2B-B3`, and `M2B-C1` two-clause causal-dilution decidability law) archived from retired `docs/milestone_2b_plan.md` ([research_record.md §§10–11](research_record_m0_m4b.md#10-stage-m2b-comparator-economics-theoretical-analysis-2026-11-14-charter-dr-4043)) were implemented across Phases 1–4 (`8ca68a2`, `85d736e`, `498365a`, `83ca660`, `220349f`), verified across dev (`0..20`, `20..1020`), fresh confirmation (`20040..=20059`), and user-authorized single-shot holdout (`40000..=40019` at `b211afa`: `all_passed: true`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `source_tree_fnv1a128 = 1e1c9dd8a7151060a011d956081fad50`), and promoted directly into [§1 Active Parameters, Bounds, and Guards](#1-active-parameters-bounds-and-guards) and [§1.1](#11-verification--profiler-harness-constants-srcverify_m2a-srcverify_m2b-srcverify_m3-srcverify_m4a--retired-verify_m1) above.

---

## 6. Milestone 3 Additions & M3 v2 Remediation (Verified & Completed, `2026-11-22`)

Milestone 3 (`H4`) architectural additions (`M3-E1` target-anchored causal reachability and `W_diag` ring-identity operator bypass, `M3-E2` verified local pass-through excision with `ExcisionMode::{VerifiedLocalExcision, BaselineD1b1}`, `M3-E3` exogenous injection ledger hook `exogenous_injection_bits`, and `port_scored_last_observe`), `@chief-scientist` binding rulings (`#13`, `#15`, `#35`, `#46` including the `Option 4B` `effective_max_nodes` Stage-3 Derived Scaling Law, `stage2_exhausted` post-settlement preservation invariants, and `G3.1`–`G3.5(b)` harness calibration and independent trajectory-unit `BankSample` aggregation) were promoted into [§1](#1-active-parameters-bounds-and-guards), [§1.1](#11-verification--profiler-harness-constants-srcverify_m2a-srcverify_m2b-srcverify_m3-srcverify_m4a--retired-verify_m1), and [§2.1](#21-parameter-scaling-derivations--deferred-rules) above.

Following the post-closeout review in [the retired M3 review and remediation record](research_record_m0_m4b.md#125-milestone-3-v2-remediation--statistical-policy-upgrade-pre-s3-evidence-packet) (which uncovered a retained `verify-m2b` `G2B.2` `MV_AddEqz_k2_Comb` `0/20` / `0/100` regression masked by heterogeneous task pooling), **M3 v1 (`dd13839`, holdout `50_000..=50_019`) was superseded** and **M3 v2 remediation** ([Charter §2.8](../foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate), DR #47–#48) landed the following mechanistic and statistical updates:

- **Acyclic-register priming (`new_acyclic_register_depth`, `prime_non_surviving_registers`, `non_surviving_depends_on_surviving_cyclic` in [`src/structural/growth/mod.rs`](../../src/structural/growth/mod.rs), `G2B.2` + `R1` + `R1 Residual` fix):** When `eval_start_idx - start_idx < d_new && start_idx > 0` in `evaluate_sprout_motif` and `evaluate_stage3_candidate_pre`, restores surviving-state snapshots at `prime_start_new` or primes non-surviving acyclic `Delay` pipelines from prior `ObservationWindow` frames (`d_full` fallback when strictly acyclic), while returning `PrimingPlanOutcome::Unavailable` and incrementing `telemetry.candidate_undecidable` before consuming `TickBudget` when `has_new_snapshot == false` and any non-surviving acyclic register site has a directed acyclic path from a surviving cyclic node (`a826f02`, `2b62140`; [`tests/m2b_comparators.rs`](../../tests/m2b_comparators.rs)).
- **Stage-3 high-disagreement mismatch refutation (`disagree_diag` in [`src/structural/growth/mod.rs`](../../src/structural/growth/mod.rs); `process_wake_comparator_events` in [`src/structural/learner/mod.rs`](../../src/structural/learner/mod.rs), `G3.4` fix):** `evaluate_stage3_candidate_pre` rejects candidates with `e_alt_diag > baseline.e_curr_by_port[out_idx] && 2 * disagree_diag >= eval_len`, and `process_wake_comparator_events` refutes high-disagreement (`2 * disagreements >= win_after.disagree.len()`) wake comparators when error count and rolling flux strictly favor the surviving derivation over `delta_l_comp`.
- **Registered comparator fan-out `Split` accounting (`comparator_tap_split_nodes`, `primary_cone_nodes_without_comparator_taps` in [`src/structural/surgery/mod.rs`](../../src/structural/surgery/mod.rs), `tests/m3_free_riders.rs`):** Used in `G3.4` (`run_spontaneous_case`, [`src/verify_m3/mod.rs`](../../src/verify_m3/mod.rs)) so pure registered-comparator fan-out `Split` taps are not penalized as primary-cone bloat, while `G3.2` and `G3.3` retain unmodified `primary_cone_nodes`.
- **Statistical Policy Option A+B+D, Retained-Baseline Gate, & S3/S4 Verification (`src/stats.rs`, `docs/evidence/m3_v2/`):** Enforces `StratifiedGateAudit` (`Clean` vs. `Noisy` separation, per-task FWER at `0.01 / M_stratum`, per-seed `Clean` conjunction; `G2A.4` 9 tasks classified `GateRegime::Noisy` at `G2A4_EPSILON = 0.05`), finite `tail_metrics` (`update_max_finite` / `update_min_finite`), permanent unconditional CLI closure (`allow_with_flag: false`) of consumed `10_000..=10_019` (`M1`), `30_000..=30_019` (`M2a`), `40_000..=40_019` (`M2b`), `50_000..=50_019` (`M3 v1`), **`50_100..=50_199` (`M3 v2`, consumed once at `2b62140` under `S3` `#32` / `S4` `#36`)**, and **`60_000..=60_099` (`M4a`, consumed once at `0f62e2f` under `S3` `#65`)**. Re-review findings `R1`–`R5` and `R1 Residual` were resolved across `0c6112a`–`2b62140` (`source_tree_fnv1a128 = bf22516980817549723269218e209d56`), passing `scripts/check_retained_baselines.py --require-clean` (`42/42` self-test, `golden_traces` `1/1`, `m2a_dev100` `5297/5300`, `m2b_dev100` `4286/4300`, `G2B.2` `1000/1000`), `verify-m3` dev (`0..20`, `20..120`), 100-seed confirmation (`20_100..=20_199`, `46844/46900`), and single-shot 100-seed holdout (`50_100..=50_199`, `46842/46900`, `6/6` gates, `0` exclusions, `0` `SproutBlockedMaxNodes`; archived in [`docs/evidence/m3_v2/`](../evidence/m3_v2/)), with the redundant 50-bank `20..1020` dev sweep formally waived at `#32`.

---

## 7. Milestone 4a-0 & Phase 0.5 Pre-Registration Additions (`DR #50`, `2026-11-25`)

Across M4a-0 Phases `0.1`–`0.4b` (`d053aea`, `7687172`, `abeb8fe`, `2bb81c0`, `089ed72`), the scheduled wake–sleep infrastructure, `R8` oracle instrumentation, `PL1`/`PL2`/`CT1`/`CT2`/`CT3`/`SP` 36-task suite, and `explore-m4a` characterisation harness were implemented and verified (`cargo test --locked` `242/242`, `golden_traces` `1/1` bit-identical, `G2B.3` unchanged) with zero magic numbers. All DR #49 and DR #50 sleep-grounding mechanisms—`SleepSchedule`, `derived_wake_sleep_windows` ($W_{\text{wake}} = W_{\text{sleep}} = W_{\text{obs}}$), `FactBuffer` ($W_{\text{obs}}/2$), `R3` prediction-consistent sleep entry (`consistent_len = d_cone + 1` / `d_closed_loop + 1`), `R4` transitive `closed_loop_channel_closure` + cross-port KT homogeneity guard + `S-B` loopback suspension, `R5(a)` zero-bit solvency (`buffer_net_bits_primary <= 0 && buffer_net_bits_alt > 0`) + `alt` exoneration + reference immunity, `R5(b)` order-$d_{\text{cone}}$ two-sample KT match test, `R5(c)` Popperian deterministic loopback refutation ($\ge 1$ disagreement voids escrow + `Step 3` replay debit + `sleep_port_consensus`), `I6` `pause_juvenile_countdown` & frozen `smoothed_drain_rate`, and `R2` zero-flux sleep sensitivity skip + paired `max_episode_node_evals` envelope—are catalogued in [§1](#1-active-parameters-bounds-and-guards) and [§1.1](#11-verification--profiler-harness-constants-srcverify_m2a-srcverify_m2b-srcverify_m3-srcverify_m4a--retired-verify_m1).

Characterisation on `0..20` (`55.20s`, 16 threads) and `20..220` (`550.98s = 9.18 min`, `200` seeds × `36` tasks × `3` arms = `21,600` arm runs) established:

- **Invariants & `R2` Compute Parity:** `max_epistemic_mdl_err = 1.31e-13 <= 1e-11` (`I4`), `max_compute_ledger_diff = 0` (`I5`), `i2_pre_onset_violations = 0`, `i6_violations = 0`, `i7_violations = 0`, `SproutBlockedMaxNodes = 0`, and `max_node_eval_ratio_sleep_over_wake = 1.0000` (`frac_le_1 = 1.0000` across all `7,200` paired arm-runs).
- **`K2` Scoping & `G4A.1`–`G4A.7` Verification (`DR #50`, `DR #52`, `0f62e2f` / `3582242`):** Equal-dataset post-episode `eval_l_epistemic_bits = L(C) + W_obs * eval_KT` replaces unequal-fact cumulative MDL. Because `Clean` `SP` (`8/8`) has zero onset-incorrect opportunity (`p_onset_incorrect = 0.0`), `M4a` `G4A.3` is scoped to the `M=3` positive-opportunity noisy `SP` tasks (`Period6_LagRedundancy:k2:noisy`, `MV_Periodic:k1:noisy`, `MV_Periodic:k2:noisy`) alongside `G4A.5` (`PL1`/`PL2`) and `G4A.6` (`0` port locks lost across 100% of seeds), while general `Clean` / already-correct spontaneous `H5` compression superiority is deferred to `M4b` (`H5 + H7`). Phase 1 (`0f62e2f`, `source_tree_fnv1a128 = 349fe16d144f4fcd2c2184fe944d6c51`) passed pre-S3 retained baselines, disjoint dev (`520..720`), confirmation (`20_200..=20_299`), and `S3` single-shot holdout (`60_000..=60_099`, `G4A.7` = `SaSuperiorDropReplay`, `delta_6 = +14.61` bits -> drop `S-B` replay in `M4b`), sealing `60_000..=60_099` (`allow_with_flag: false` in `3582242`), adding `m4a` to `docs/retained_baselines.json`, archiving [`retained_baselines_closeout_3582242.json`](../evidence/m4a/retained_baselines_closeout_3582242.json) and `r2_dev_ledger_comparison.json`, and receiving formal **`S4` approval under `DR #52`** (evidence in [`docs/evidence/m4a/`](../evidence/m4a/)). See [research_record.md §13](research_record_m0_m4b.md#13-milestone-4a-h5--h6-implementation--verification-record-2026-11-25) for full feasibility, attainment evidence, and independent-review dispositions.

---

## 8. Milestone 4b Phases 1–2 Exploratory Bounds (`2026-11-27`)

- **Opt-in Macro Consolidation & Frozen Axiom Set ([`src/structural/egraph/mod.rs`](../../src/structural/egraph/mod.rs), [`src/structural/growth/mod.rs`](../../src/structural/growth/mod.rs)):** `GrowthConfig::consolidation_enabled` defaults to `false` (100% bit-identical to pre-M4b runs and `tests/golden_traces.rs`). When enabled on exploratory forks, the bounded explorer freezes `AXIOM_SET_VERSION = "arkhe_level0_v1"` (`A_Add`..`A_TicksPerHop`, `C1`..`C4`, `R1`..`R10`), operates under `ExplorerConfig` (`max_inputs = 4`, `max_outputs = 2`, `max_total_ports = 4`, `max_subgraph_nodes = 12`, `max_cones_per_root = 48`, `max_egraph_nodes = 512`, `max_egraph_classes = 256`, `max_rewrite_steps = 32`, `max_compositions = 32`, `max_semantic_joins = 64`, `semantic_probe_ticks = 24`, `require_nontrivial_h7 = true`), and enforces independent reset+live product-state verification under `ProofBudget` (`65_536`, `256`, `4_096`, `131_072` in [`src/structural/proof_checker/mod.rs`](../../src/structural/proof_checker/mod.rs)).
- **Exploratory CLI Guards (`census-m4b`, `pilot-m4b` in [`src/stats.rs`](../../src/stats.rs)):** `check_m4b_exploratory_seed_range` seals all closed ranges in `HOLDOUT_BANKS` (including consumed M4b v1 confirmation `20300..=20399` under `DR #54`) plus M4b retired/fresh locked dev (`2220..=2419`, `2420..=2619`), fresh confirmation (`20400..=20499`), and proposed holdout (`60100..=60199`) unconditionally (`allow_with_flag: false`), verified by `cli_census_m4b_refuses_closed_holdouts_and_reserved_m4b_banks` and `cli_pilot_m4b_refuses_closed_holdouts_and_reserved_m4b_banks`. Evidence is archived in `docs/evidence/m4b/phase1_opportunity_census.md` and `docs/evidence/m4b/phase2_proof_deployment_pilot.md`.

---

## 9. Milestone 4b Phase 3 Pre-Registration Lock Additions (`DR #53`, `2026-11-27`)

### Parameter 059

- **Constant:** `ConsolidationWorkRates::canonical_v1`
- **Value:** Unit `1:1` simulator/graph-op equivalence across all 12 consolidation operation rates
- **Config / code path:** `ConsolidationWorkRates`, `ArkheLearner::raw_total_node_evals` ([`egraph/mod.rs`](../../src/structural/egraph/mod.rs), [`promotion.rs`](../../src/structural/promotion/mod.rs), [`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Pre-registered accounting (`G4B.1`, `DR #52`, `DR #53` Option 1)
- **Derivation / justification:** Conservatively debits every cone/e-graph/probe/bisimulation/extraction/replay/gate-op step from `Arm C`'s paired wake allowance (`raw_ratio <= 1.0`, `0` uncharged work) while keeping `ComputeLedger` bit-identical when consolidation is disabled
- **Telemetry counter:** `consolidation_node_evals`, `consolidation_budget_exhausted`, `charged_*`, `live_state_search_node_steps`, `mdl_replay_node_steps`, `gate_check_graph_ops`
- **Sensitivity / empirical evidence:** `3,200/3,200` `raw_ratio <= 1.0` (`20..=219`); halts cleanly at tight cap
- **Implementation status:** Implemented & locked (`DR #53`)
- **Evidence:** `budgeted_explorer_halts_cleanly_without_overrun_or_nondeterminism`; `consolidation_envelope_exhaustion_halts_cleanly_without_raw_overrun_or_mutation`; `explore_dev_20_219.json`

### Parameter 060

- **Constant:** Two-stage $S_m$-invariant diagonal semantic probe + cached `out_perm`
- **Value:** Stage-1 symmetric stream `x_0=...=x_{m-1}` + in-memory `out_perm` min; Stage-2 full `m!` only on Stage-1 collisions
- **Config / code path:** `compute_probe_signature_mode_budgeted`, `explore_h7_macro_proposals_budgeted` ([`egraph/mod.rs`](../../src/structural/egraph/mod.rs))
- **Class:** Derived structural equivalence reduction (zero free parameters)
- **Derivation / justification:** Permutation-equivalent cones must agree on diagonal inputs up to output permutations (`0` false negatives); avoids $m! \times p!$ rollouts on non-colliding cones
- **Telemetry counter:** `semantic_probe_ticks_total`, `semantic_probe_node_steps`, `charged_semantic_probe_evals`
- **Sensitivity / empirical evidence:** Cuts `Period6:k1:clean` consolidation evals `~10x` (`294.5k -> 30.1k`) with `200/200` exact discovery
- **Implementation status:** Implemented & locked (`DR #53`)
- **Evidence:** `egraph::tests::*`; `explore_dev_20_219.json`

### Parameter 061

- **Constant:** `last_completed_consolidation_key`
- **Value:** `(structure_epoch, comp_count, active_palette.len(), promotions_committed, comp_elig_sig)`
- **Config / code path:** `ArkheLearner::run_sleep_segment` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived memoization invariant (zero free parameters)
- **Derivation / justification:** Deterministic exploration & Gate (i)/(iii)/(iv) outcomes depend purely on topology, palette, and comparator Gate-(i) state (`comp_elig_sig`, FNV-1a of per-comparator voided/suspended/active/disagree flags, added under `DR #54`) once prior check completes cleanly
- **Telemetry counter:** `consolidation_node_evals`
- **Sensitivity / empirical evidence:** Eliminates redundant post-promotion segment scans while resetting on topology edits or comparator transitions
- **Implementation status:** Implemented (`DR #53`; `comp_elig_sig` added `DR #54`)
- **Evidence:** `tests/m4b_pilot.rs`; `explore_dev_20_219.json`

### Parameter 062

- **Constant:** `COMMON_EVAL_WARMUP_TICKS`, `COMMON_EVAL_WINDOW_TICKS`
- **Value:** `64` (`W_diag`), `256` (`W_obs`), horizons `[128, 256, 512]`
- **Config / code path:** `verify_m4b/explore.rs` (later renamed to [`verify_m4b/types.rs`](../../src/verify_m4b/types.rs) in `R3`)
- **Class:** Derived (reuses `W_diag`, `W_obs`, Plan §3.1)
- **Derivation / justification:** Synchronises frozen terminal A/B/C pipeline state over `64` ticks before scoring 4-term MDL on one disjoint deterministic RNG stream (`M4B_COMMON_EVAL_STREAM_V1`)
- **Telemetry counter:** `common_stream_digest_all_identical`, `eval_horizon_sensitivity`
- **Sensitivity / empirical evidence:** `3,200/3,200` digest parity; `clean_sp` invariant across `128/256/512`
- **Implementation status:** Implemented & locked (`DR #53`)
- **Evidence:** `explore_m4b_paired_abc_and_common_stream_invariants_hold_on_period6_k1`; `explore_dev_20_219.json`

### Parameter 063

- **Constant:** `G4B.1`–`G4B.4b` Pre-Registered Gate Thresholds (`DR #53` / `DR #55`)
- **Value:** `G4B.1`: universal exact construction & `raw_C <= max(raw_A, raw_B)` containment `1.0` (`max_i4_err <= 1e-11`, `dt/i2/i6/i7/floored == 0`, `3/3 CT`), hindsight wake parity `G4B1_CLEAN_TARGET_RATE = 1.0` (`Clean`, `exact_mode = true`) & `G4B1_NOISY_TARGET_RATE = 0.98` (`Noisy`, `g4b1_raw_ratio_c_p95 <= 1.0`, `DR #55`); `G4B.2`: `1.0`; `G4B.3`: `clean = 0.90` (`Period6:k1`), `noisy = 0.010` (`MV_Periodic:k2` + `Period6:k1`, plus `MV_Periodic:k2 >= 1` & specificity `0`); `G4B.4a`: `clean = 1.0`, `noisy = 0.90` (`1e-9` IEEE guard, `p05 >= -1e-9`); `G4B.4b`: `clean = 0.90` (`Period6:k1`)
- **Config / code path:** `StratifiedGateAudit` ([`stats.rs`](../../src/stats.rs)), [`verify_m4b/verify.rs`](../../src/verify_m4b/verify.rs), [`milestone_4b_plan.md`](milestone_4b_plan.md#3-pre-registered-hypotheses--falsifiable-success-criteria-locked-dr-53), [`dr_53`/`dr_55`](../foundational_research_charter_v3.md#appendix-a-decision-record)
- **Class:** Pre-registered (`Charter §2.8`, Rule 9, `DR #53` kept verbatim under `DR #54`; `G4B.1` causal online split + `Plan §2` noisy `R2` qualification under `DR #55`)
- **Derivation / justification:** Option 1 literal parity with `DR #55` universal zero-subsidy consolidation containment (`raw_C <= max(raw_A, raw_B)`); zero magic thresholds (`0.0`/`1e-9` MDL boundaries); `noisy_target_rate = 0.010` ensures `99.57%` power at `N = 100` (`5 x 20`) vs `51.5%` false-rejection cliff at `0.04`
- **Telemetry counter:** `StratifiedGateAudit`, finite `tail_metrics` (`g4b1_consolidation_excess_over_max_ab_max`, `g4b1_raw_overrun_episodes`, no `NaN`/`Infinity`/`null`)
- **Sensitivity / empirical evidence:** `20..=219` clears every criterion (`1200/1200` Clean non-inferior, `1199/1200` pre-fix / `1200/1200` post-`DR #54` Noisy `B-C` non-inferior, `200/200` `+38.14b`, `31/400` pre-fix / `49/400` post-`DR #54` noisy H7); `DR #55` `G4B.1` split verified by unit tests
- **Implementation status:** Locked (`DR #53` / `DR #54` / `DR #55`)
- **Evidence:** `phase3_exploratory_characterisation.md`; `explore_dev_20_219.json`; `verify_m4b_recheck_20_219.json`

### Parameter 064

- **Constant:** `M4B_HOLDOUT_BANK` & Exploratory Seed Guard
- **Value:** `HOLDOUT_BANKS` permanently closes `20_300..=20_399` (`DR #54`), `20_400..=20_499` (`DR #56`), **`20_500..=20_599` (`M4b_Conf_v3`)**, and **`60_100..=60_199` (`M4b` holdout, consumed once at `65a6a2b` under `S3` `#53`)** unconditionally (`allow_with_flag: false`, rejecting even `--holdout`); `M4B_EXPLORATORY_BLOCKED_BANKS`: `2_220..=2_419`, `2_420..=2_619`, `20_300..=20_399`, `20_400..=20_499`, `20_500..=20_599`, `60_100..=60_199` (`false`)
- **Config / code path:** `HOLDOUT_BANKS`, `check_m4b_exploratory_seed_range`, `check_verify_m4b_seed_range` ([`stats.rs`](../../src/stats.rs)), `verify-m4b` ([`verify_m4b/verify.rs`](../../src/verify_m4b/verify.rs))
- **Class:** Pre-registered holdout governance (`Charter §2.8`, `DR #53`–`#56`, Phase 5)
- **Derivation / justification:** Permanently seals `M1`–`M4b` holdouts and consumed `20_300..=20_599` confirmation banks (`allow_with_flag: false`, rejecting even `--holdout`) and blocks all exploratory runners (`census-m4b`, `pilot-m4b`, `explore-m4b`)
- **Telemetry counter:** CLI exit refusal (`unconditionally forbidden`)
- **Sensitivity / empirical evidence:** Boundary/zero-seed/overlap/partial-holdout rejections verified across all 10 closed `HOLDOUT_BANKS` + 6 blocked M4b ranges
- **Implementation status:** Implemented & permanently sealed (`Phase 5a`)
- **Evidence:** `m4b_exploratory_seed_guard_rejects_closed_and_reserved_banks`; `all_holdout_guards_share_closed_boundaries_and_status`; `cli_verify_m4b_*`, `cli_explore_m4b_*` (`tests/cli.rs`)

### Parameter 065

- **Constant:** `DR #54` `(A1)`–`(A3)` Case-A Explorer & Reserve Guards
- **Value:** `(A1)` `compute_suspended_comparator_reachability` (`V+E` charged); `(A2)` single-pass Occam `(m+p, nodes, delays, key)` + per-arity size tier; `(A3)` anytime `break` preserving `verified_pair_certs` + `downstream_reserve_evals` (`2*pre_graph_ops + 2*replay_est + 8*semantic_probe_ticks*pre_nodes`) + lazy `pre_replay`
- **Config / code path:** `explore_h7_macro_proposals_budgeted_with_gate1` ([`egraph/mod.rs`](../../src/structural/egraph/mod.rs)), `evaluate_consolidation_promotions` ([`promotion.rs`](../../src/structural/promotion/mod.rs))
- **Class:** Derived structural ordering & budget bounds (`DR #54`, zero magic numbers)
- **Derivation / justification:** Eliminates wasted Gate-(i) suspended-route cones (`promotions_rejected_gate1_loopback` preserved), probes small `4..5`-node pairs before large cones under tight noisy headroom, preserves proved joins on exhaustion without burning reserve, and avoids pre-replay cost on Gate-(i)/Gate-(iv)/proof rejections
- **Telemetry counter:** `cones_filtered_gate1_route`, `stopped_for_downstream_reserve`, `promotions_rejected_gate1_loopback`, `consolidation_budget_exhausted`
- **Sensitivity / empirical evidence:** `20..=219` `DR #54` recheck: `G4B.3` Noisy `49/400` (`MV_Periodic:k2:noisy` `38/200`, `Period6:k1:noisy` `11/200`), `G4B.4a` Noisy `1200/1200`, `100%` `raw_ratio <= 1.0`, `adv_f` preserved
- **Implementation status:** Implemented (`DR #54`)
- **Evidence:** `gate1_prefilter_and_occam_reserve_preserve_active_small_proposal` (`egraph.rs`); `verify_m4b_recheck_20_219.json`

### Parameter 066

- **Constant:** `ExhaustedConsolidationBackoff` (`last_exhausted_consolidation_budget`)
- **Value:** Derived exact shortfall (`used_evals + (postS - preS)*(2*rem_ticks + 1) + extra_r3`) or `2x` previous tried cap floored by one Gate-(iii) replay
- **Config / code path:** `ArkheLearner::last_exhausted_consolidation_budget`, `ArkheLearner::compute_post_edit_shortfall` ([`learner/mod.rs`](../../src/structural/learner/mod.rs))
- **Class:** Derived exact budget/reserve algebra (`DR #54`, zero magic numbers)
- **Derivation / justification:** Prevents segments from repeatedly burning sub-viable `~2K` margins when a candidate needs accumulated wake headroom or post-edit sensitivity reserve (`postS > preS`), allowing headroom to accrue for successful commit on a later wake segment
- **Telemetry counter:** `consolidation_budget_exhausted`, `consolidation_node_evals`
- **Sensitivity / empirical evidence:** Boosts `20..=219` `MV_Periodic:k2:noisy` committed promotions while keeping `raw_ratio <= 1.0`
- **Implementation status:** Implemented (`DR #54`)
- **Evidence:** `consolidation_envelope_exhaustion_halts_cleanly_without_raw_overrun_or_mutation`; `verify_m4b_recheck_20_219.json`

## M4c Derived Rules

- `M4c` (`T4` / `H8`) derived rules (`DR #60`; `palette_transfer_enabled == false` keeps `golden_traces` and `verify-m2a`..`verify-m4b` bit-identical):
  - **`require_nontrivial_h7` mode binding ([`src/structural/egraph/mod.rs`](../../src/structural/egraph/mod.rs), [`extraction.rs`](../../src/structural/egraph/extraction.rs)):**
    Derived milestone-hypothesis selector (`true` when `palette_transfer_enabled == false` [`H7`]; `false` when `palette_transfer_enabled == true` [`H8` / Charter §4.4]). Under Charter §3.4 & §4.4, replacing $r \ge 2$ vertex-disjoint isomorphic minimal cones of size $s$ (disjoint from comparator and active `MacroNode::Call` internals, satisfying Markov-blanket `m + p <= 4` and `m + p < body.node_count()`, formal `EquivalenceCertificate` verification, and the §3.1.7 grounded-cone guard) lowers total 4-term $L_{\text{epistemic}}$ iff $r \cdot \Delta L_{\text{instance}} > L(\text{palette})$ ($B > 0$), requiring $r \ge 2$ without arbitrary thresholds. Telemetry: `excluded_class_a_repeats`, `proposals_generated`, `promotions_committed`, `cones_rejected_markov_blanket`.
  - **Grounded Comparator-Free Multi-Port Consolidation Gate ([`consolidation_ops.rs`](../../src/structural/learner/consolidation_ops.rs), [`promotion.rs`](../../src/structural/promotion/mod.rs), [`sleep.rs`](../../src/structural/sleep.rs), [`t4_tasks.rs`](../../src/harness/t4_tasks/mod.rs)):**
    Derived epistemic grounding guard (`Charter §3.1.7`, `§4.2–§4.4`, `R4`, `DR #60`). When `palette_transfer_enabled == true` and `comparators.is_empty()`, sleep consolidation entry requires $\ge 2$ grounded prediction channels (`channel_is_grounded(p)`: driven port with $\hat{q}_p > p_{\text{null},p}$ over evaluated wake ticks) or $\ge 1$ grounded channel containing $\ge 2$ active `MacroNode::Call`s (Level-2 composition). In `evaluate_charter_43_promotion_budgeted` (`promotion.rs`), `active_agreeing_comps == 0` passes Gate (i) **only** when `palette_transfer_enabled == true && comparators.is_empty() && total_disagreements == 0` and every `orig` in `proposal.target_origins` reaches $\ge 1$ grounded, non-voided `BoundaryOut(p)` and `0` voided ports. Telemetry: `promotions_rejected_gate1_loopback`, `sleep_segments_run`, `skipped_sleep_segments`.
  - **Source vs. Target Compute Accounting ([`t4_tasks.rs`](../../src/harness/t4_tasks/mod.rs), `src/harness/transfer_runner.rs`):**
    Derived equal-compute & amortization accounting (`Charter §7`, `G4C.1`, `DR #60`). Upstream source curriculum episodes run without the synthetic wake-only twin `episode_node_eval_envelope` clamp (bounded by `ExplorerConfig::default()`, derived `(w_wake, w_sleep)`, and `SproutBlockedMaxNodes == 0`), charging `100%` of `source_learner.raw_total_node_evals()` at literal `1:1` (`ConsolidationWorkRates::canonical_v1`) into `g4c1_cumulative_source_plus_target_evals_mean` and `g4c1_breakeven_family_size_median`. All **target** episodes (`Arms A, B, C`) enforce strict `Option 1` equal-compute (`ticks_A == ticks_B == ticks_C`, `raw_target_evals_C <= max(raw_target_evals_A, raw_target_evals_B)`, `1:1` expanded Level-0 macro evals). Telemetry: `consolidation_node_evals`, `consolidation_budget_exhausted`, `g4c1_raw_ratio_c_max`, `g4c1_cumulative_source_plus_target_evals_mean`, `g4c1_breakeven_family_size_median`.
  - **`ProofOutcome::ProvenIsomorphic` (`O(|V|+|E|)` `alpha`-equivalence proof certificate; `DR #61` Q1, [`mod.rs`](../../src/structural/proof_checker/mod.rs), [`extraction.rs`](../../src/structural/egraph/extraction.rs), [`promotion.rs`](../../src/structural/promotion/mod.rs)):**
    Derived formal proof mode active strictly behind `palette_transfer_enabled == true` (`false` default keeps `golden_traces`, `consolidation_node_evals`, and `verify-m2a`..`verify-m4b` bit-identical). Seals `EquivalenceProofCertificate` with `node_perm_rhs_to_lhs: Some(pi_V)` and performs `O(|V|+|E|+R)` live-register bijection `lhs_live[pi_R(r)] = rhs_live[r]`, independently re-verified from scratch by `check_equivalence_certificate` (exact `(width, wire_delay, num_inputs, num_outputs, latency)`, exact `Primitive` equality, 1-for-1 `(src, dst, hops)` preserving `NodeIn.port`/`NodeOut.port`, induced `pi_R` across `Delay` and `TicksPerHop` edge stages, and `live_pairs`), charging literal `|V_L|+|V_R|+|E_L|+|E_R|+R` work at `1:1` (`canonical_v1`). Non-isomorphic rewrites fall through unchanged to product-state BFS.
  - **Derived Linear Hierarchical Reserve & Priority (`DR #61` Q2, [`promotion.rs`](../../src/structural/promotion/mod.rs)):**
    Derived downstream reserve `hier_downstream_reserve_evals = 2 * pre_graph_ops * extraction_reencoding_graph_op_eval + 2 * replay_est + 6 * pre_graph_ops * proof_checker_transition_node_eval` used when `has_active_calls == true` (ahead of flat Level-1 saturation), justified by vertex-disjointness of packed host origins ($\sum |V_i|+|E_i| \le |V_{\text{pre}}|+|E_{\text{pre}}| = \text{pre\_graph\_ops}$) with zero magic constants. Telemetry: `consolidation_node_evals`, `proof_checker_node_steps`, `live_state_search_node_steps`, `level2_promotions_committed`.
  - **Operator-Bearing Transferable Cone Filter ([`extraction.rs:362, 1192`](../../src/structural/egraph/extraction.rs)):**
    Derived structural rule behind `palette_transfer_enabled == true` requiring at least one computational primitive (`Add | Sub | Mul | Eqz`) or `MacroNode::Call` in a transferable `MacroDef`, excluding passive `Delay`/`Split`/`Const`-only wire shifts (`excluded_pure_shift_cones`, Rule-3 telemetry on `ExplorerTelemetry`).
  - **`verify-m4c` Pre-Registered Gate Constants (`DR #62`):**
    `M4C_CONSERVATION_TOL = 1e-11`, `M4C_MDL_ZERO_GUARD = 1e-9`, `G4C1_CLEAN_TARGET_RATE = 1.0`, `G4C1_NOISY_TARGET_RATE = 0.98`, `G4C2_TARGET_RATE = 1.0`, `G4C3_CLEAN_TARGET_RATE = 0.90` (`M_clean = 7` + `k1:clean` L2 2-family composition/MDL check `>= 0.90`), `G4C3_NOISY_TARGET_RATE = 0.06` (`M_noisy = 4` + pooled `CP99 >= 0.25`), `G4C4_CLEAN_TARGET_RATE = 0.90` (`M_clean = 1`), `G4C4_NOISY_TARGET_RATE = 0.10` (`M_noisy = 1`), `G4C5_CLEAN_TARGET_RATE = 0.93` (`M_clean = 10`), `G4C5_NOISY_TARGET_RATE = 0.90` (`M_noisy = 10`, `G4C5_NOISY_KT_REGRET_TOL = 0.05 == DEFAULT_M4A_NOISE_EPSILON` gating per-case `StratifiedGateAudit` (`0.90`) + pooled Noisy-stratum `p95 <= 0.05`, `G4C5_NOISY_MAX_LOCK_REGRESSION_TICKS = 256 == W_obs`), confirmation `20_600..=20_699` (`5 × 20`), and single-shot holdout `60_200..=60_299` (`5 × 20`, registered in [`HOLDOUT_BANKS`](../../src/stats.rs) as `M4C_HOLDOUT` with `allow_with_flag: true` strictly for `verify-m4c --holdout`).

## M4a Verification Constants

- `verify-m4a` suite constants ([`src/harness/tasks.rs`](../../src/harness/tasks.rs),
  [`src/harness/oracle.rs`](../../src/harness/oracle.rs), [`src/harness/sleep_runner.rs`](../../src/harness/sleep_runner.rs),
  [`src/verify_m4a/verify.rs`](../../src/verify_m4a/verify.rs), and
  [research_record.md §13](../archive/research_record_m0_m4b.md#13-milestone-4a-h5--h6-implementation--verification-record-2026-11-25)):
  - **Implemented M4a task/oracle constants:** `DEFAULT_M4A_HORIZON = 8_000` (`SP` & `CT` tasks), `DEFAULT_M4A_PL_HORIZON = 2_000`
    (`PL1`/`PL2` tasks), `DEFAULT_M4A_NOISE_EPSILON = 0.05`, `DEFAULT_M4A_FAULT_TICK = 1_000`, `DEFAULT_MAX_LOOPBACK_ATTRACTOR_STEPS = 65_536`,
    frozen continuation evaluation window $W_{\text{obs}} = 256$ (`observation_horizon`, `G4A.4`), and `check_explore_m4a_seed_range_holdout`
    blocking confirmation `20_200..=20_299` and closed holdout `60_000..=60_099` (`holdout_and_confirmation_guards_reject_blocked_ranges`).
  - **Implemented `verify-m4a` gate thresholds (`DR #50`, verified at `0f62e2f`, `docs/evidence/m4a/`):** `G4A.1` `max_epistemic_mdl_err <= 1e-9`
    b/sym, `compute_ledger_diff == 0`, `node_eval_ratio <= 1.0`, `sprout_blocked_max_nodes == 0` (`P_target = 1.0` both strata); `G4A.2` `I1`/`I2`/`I6`/`I7`
    (`P_target = 1.0` both strata); `G4A.3` (`Noisy` $M=3$ positive-opportunity `SP` tasks: `SP:Period6_LagRedundancy:k2:noisy`,
    `SP:MV_Periodic:k1:noisy`, `SP:MV_Periodic:k2:noisy`): $m = 0.0$ bits on `eval_l_epi_advantage_bits`, `P_target = 0.55`, Bonferroni FWER
    $\alpha = (0.01/3)/2 = 0.001667$, `mean >= +15.0` bits, `median > 0.0` bits; `G4A.4` (`M=14` `SP`+`CT` per stratum): `Clean`
    $\delta_{\text{clean}} = 0.05$ b/sym (`P_target = 1.0`), `Noisy` $\delta_{\text{noisy}} = 0.35$ b/sym (`P_target = 0.85`, FWER
    `0.01/14 = 0.000714`, task `mean <= 0.10`, `p95 <= 0.35`); `G4A.5` (`PL` $M=4$ per stratum): `Clean` `P_target = 1.0`,
    `max_spurious_survival_segments <= 1`, `Noisy` `P_target = 0.75`, FWER `(0.01/4)/2 = 0.00125`, `spurious_survival_segments <= 4`,
    `median <= 2.0`; `G4A.6` (`Clean` `P_target = 1.0`, `Noisy` `P_target = 0.90` + hard `max_port_locks_lost == 0` across 100% of seeds); `G4A.7`
    (`H6` equivalence margin $\delta_6 = 10.0$ bits across the `11` active `G4A.3` + `G4A.5` falsification tasks). Seed banks: `0..20` smoke,
    `20..220` M4a-0 characterisation (frozen), `520..720` M4a dev sweep, `20_200..=20_299` confirmation, and `60_000..=60_099` single-shot holdout
    (consumed once at `0f62e2f` under `S3` `#65` and permanently closed `allow_with_flag: false` via
    `VERIFY_M4A_HOLDOUT_BANKS = crate::stats::HOLDOUT_BANKS`).

### M2b/M3 verification constants (moved 2026-12-23)

Moved verbatim from `docs/parameter_inventory.md` §1.1; only relative link targets changed.

- `verify-m2b` suite & holdout guard constants ([`src/verify_m2b/mod.rs`](../../src/verify_m2b/mod.rs)): `DEFAULT_M2B_HORIZON = 2_000`,
  `DEFAULT_M2B_WARMUP = 500`, `DEFAULT_M2B_BUDGET = 200_000`, `DEFAULT_M2B_LOOPBACK_TICKS = 128` (`2 * W_diag`), deferring to canonical [`HOLDOUT_BANKS`](../../src/stats.rs) (`10_000..=10_019`, `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_099`, `20_300..=20_599`, `60_100..=60_199`, `allow_with_flag: false`),
  `G2B1_TARGET_RATE = 0.90`, `G2B2_TARGET_RATE = 0.90`, `G2B3_TARGET_RATE = 0.95`, `G2B4_TARGET_RATE = 0.85`, `G2B5_TARGET_RATE = 0.90`,
  `G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL = 1e-11`, `G2B1_EXCESS_BITS_MAX = 0.005`, `G2B4_NOISE_EPSILON = 0.05`, `G2B4_KT_DIFF_MAX = 0.040`,
  `G2B4_DISAGREEMENT_TOL = 0.040`, `G2B5_FAULT_TICK = 1_000`, `G2B5_RECOVERY_WINDOW_TICKS = 64`, `G2B5_POST_FAULT_KT_ADVANTAGE_MIN = 0.15`
  (`cli_verify_m2b_refuses_holdout_ranges`).
- `verify-m3` suite constants ([`src/verify_m3/mod.rs`](../../src/verify_m3/mod.rs)): `M3_MAX_SETTLE_TICKS = 2_000`,
  `M3_INJECTION_TICK_BUDGET = 200_000`, `M3_SPONTANEOUS_T2000 = 2_000`, `M3_SPONTANEOUS_T8000 = 8_000`, `M3_SPONTANEOUS_BUDGET_T8000 = 800_000`,
  `M3_SPONTANEOUS_WARMUP = 500`, `G31_CONSERVATION_TOL_BITS_PER_SYMBOL = 1e-11`, `G32_CLEAN_EXCESS_MAX = 0.005`, `G32_CLEAN_RAW_KT_MAX = 0.0075`,
  `G32_NOISY_KT_DIFF_MAX = 0.040`, `G33_D2_TRANSIENT_KT_EXCESS_MAX = 0.020`, `G33_D2_PAIRED_KT_DIFF_MAX = 0.015`, `G35B_MIN_SPLIT_TAX_BITS = 6.58`,
  `G31_TARGET_RATE = 1.0`, `G32_TARGET_RATE = 0.90`, `G33_TARGET_RATE = 0.90`, `G34_TARGET_RATE = 0.90`, `G35A_TARGET_RATE = 0.95`,
  `G35B_TARGET_RATE = 1.0`; `DR #66d` Ruling 3: `M3BayesOracle::MultiView` uses valid-view regret `kt_learner - max(kt_v0, kt_v1)` and `g34_primary_cone_nodes` excludes only multi-port shared `Split`s; Option B confirmation & holdout ranges: M3 v2 confirmation `20100..=20199` (`100` seeds, `5 × 20`) and M3 v2 holdout
  `50_100..=50_199` (`100` seeds, consumed once at `2b62140` under `S3` `#32` / `S4` `#36`), plus M4a confirmation `20200..=20299` (`100` seeds,
  `5 × 20`) and M4a holdout `60_000..=60_099` (`100` seeds, consumed once at `0f62e2f` under `S3` `#65`). Holdout guards unconditionally reject
  (`allow_with_flag: false`, even with `--holdout`) all ranges in [`HOLDOUT_BANKS`](../../src/stats.rs) (`10_000..=10_019`, `30_000..=30_019`,
  `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_099`, `20_300..=20_699`, `60_100..=60_199`, and `60_200..=60_299`)
  across `verify-m2a`, `verify-m2b`, `verify-m3`, `verify-m4a`, `verify-m4b`, and `verify-m4c`.

### Pre-M5 Diagnostic Seed Reservations (moved 2026-12-24)

- **Pre-M5 diagnostic seed reservations:** `PRE_M5_DIAGNOSTIC_RANGES` reserves
  `3_400..=3_499` for the budget diagnostic and `3_500..=3_519` for the noise
  diagnostic. Class: pre-registered non-holdout governance (WP0a); refusal
  telemetry: descriptive seed-range error. See the [reservation ledger](pre_m5_noisy_robustness_plan.md#wp0a-collision-check-and-reservation-ledger).

### M6 Roll-Out Fingerprint Depth

`FINGERPRINT_TICKS = 1024` in `src/harness/m6_eval.rs` (`DR #71.3`, commit `9d6123a`). Class: Numerical guard.
The learner and the losses never read it; it only feeds the check that all arms of a unit are scored on the same environment.

- **Requirement:** at least the scored roll-out length `T_eval(k) = W_obs(k) = t_juv + 2 W_diag(k)`, which is
  256 / 256 / 384 at `k` = 1 / 2 / 4.
- **Why that is enough:** the hash covers the whole generator state, the tick and the next 1024 passive clean and observed
  frames. These show every noise flip and its offset from the clean symbol. An override changes neither the flips nor the
  offsets on the other channels, and its own channel is read exactly. So equal start hashes mean that both scored roll-outs
  see the same environment frames, unless two different states share a 64-bit hash.
- **Value:** 1024 is chosen, not derived. Any value that meets the requirement gives the same guarantee.
- **Limits:** it says nothing about noise after 1024 ticks. `W_obs(16)` = 1152 exceeds it, so derive the depth from `T_eval`
  before scoring at that width.
- **Telemetry:** `rollout_env`; a mismatch is a hard failure, except on `C4`, where it is reported (`DR #71.3`).

### Closed Seed Banks and M2a Defaults (moved 2026-12-26)

- **Historical confirmation closure (Chief Scientist, 2026-12-06):** the canonical
  `HOLDOUT_BANKS` also unconditionally closes consumed `20_000..=20_079`
  (M1–M3 v1), `20_100..=20_199` (M3 v2), and `20_200..=20_299` (M4a).
  `20_080..=20_099` remains unreserved. Seed-range guards reject spans whose
  last seed exceeds `u64::MAX`.

- Holdout and consumed confirmation seed ranges are maintained centrally in [`HOLDOUT_BANKS`](../../src/stats.rs): `10_000..=10_019` (`M1`), `30_000..=30_019` (`M2a`, `aa6fb6d`), `40_000..=40_019` (`M2b`, `b211afa`), `50_000..=50_019` (`M3 v1`, `dd13839`), `50_100..=50_199` (`M3 v2`, `2b62140`), `60_000..=60_099` (`M4a`, `0f62e2f` under `S3` `#65`), `20_300..=20_399` (`M4b` v1 conf, `d921621`, `DR #54`), `20_400..=20_499` (`M4b` v2 conf, `5103353`, `DR #56`), `20_500..=20_599` (`M4b` v3 conf, `d80ff19`), `60_100..=60_199` (`M4b` holdout, `65a6a2b` under `S3` `#53`), `20_600..=20_699` (`M4c` conf, `eefae81`), `20_800..=20_899` and `60_400..=60_499` (`M6` conf, holdout, `DR #71`), and `60_200..=60_299` (`M4c` holdout, `eefae81` under User/PI `S3`, `DR #63`) are all closed (`allow_with_flag: false`, even with `--holdout`). Retired `verify_m1` and `B5` profiler constants live in [parameter_changelog_m2_m4c.md §1.1](#11-verification--profiler-harness-constants-srcverify_m2a-srcverify_m2b-srcverify_m3-srcverify_m4a--retired-verify_m1). M2a defaults remain `DEFAULT_M2A_HORIZON = 2000`, `DEFAULT_M2A_WARMUP = 500`, `DEFAULT_M2A_BUDGET = 200_000`, and `G2A4_EPSILON = 0.05`.

### M5 Paired Test Thresholds (moved 2026-12-26)

- **M5 `PairedEffectTest` & `M5_HOLDOUT` thresholds (`DR #67`):** `alpha_FWER = 0.01` per stratum (`M_Clean = 38`, `M_Noisy = 32`, worst-case `k_crit = 68/100`), `delta_0 = 0.0`, `WILCOXON_EXACT_DP_MAX_N = 200`; KT non-inferiority `Clean` `delta_NI = 1e-9, pi_max = 0.10` (`M = 24`), `Noisy` `delta_NI = 0.05, pi_max = 0.15` (`M = 20`); `M5_HOLDOUT` (`60_300..=60_399`) set `allow_with_flag: true` strictly for `verify-m5 --holdout` (execution gated on Phase 6 + `S3`). Class: Pre-registered (`Charter §2.8`, `DR #67`). Telemetry: `PairedEffectSuiteAudit`, `Option D` finite tails.

### Closed-Suite Constant Index (moved 2026-12-26)

- **`verify-m2b` and `verify-m3` constants (closed suites):** preserved verbatim in the [M2b/M3 verification archive](#m2bm3-verification-constants-moved-2026-12-23).
- **Pre-M5 diagnostic seed reservations** (`3_400..=3_519`): preserved in the [archive](#pre-m5-diagnostic-seed-reservations-moved-2026-12-24).
- **M4a verification constants (`DR #50`):** Closed task/oracle constants, gate thresholds, and seed-bank details are preserved in the [M4a verification archive](#m4a-verification-constants).
- **M4c (`T4` / `H8`) derived rules:** Transfer-specific behavior remains gated by `palette_transfer_enabled`; grounded-cone and comparator-free sleep constraints, 1:1 source accounting and target parity, proof-certificate validation, and the linear Level-2 reserve are detailed in the [M4c derivation archive](#m4c-derived-rules).
- **M4c pre-registered gates (`DR #62`):** The closed `G4C.1`–`G4C.5` thresholds and their evidence are preserved in the same [archive](#m4c-derived-rules).
