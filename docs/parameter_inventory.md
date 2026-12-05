# Parameter & Constant Inventory

This is the canonical index of active parameters, bounds, guards and their
classifications. Values and telemetry are summarized here; each entry links to
its complete implementation, derivation, and evidence in the
[parameter provenance archive](archive/parameter_changelog_m2_m4b.md).
Change a value only with the reasoned governance required by
[repository Rule 2](instructions/repo-common.md#architectural-integrity--parameter-discipline).

## 1. Active Parameters, Bounds, and Guards

- **`reserve_cap` ($E_{\max}$)**
  - Value: `ReserveCap::HorizonDerived`, $W_{\text{obs}} = t_{\text{juv}} + 2 W_{\text{diag}}$ (`256` at defaults), `trace_discount`-smoothed
    `smoothed_drain_rate` retention
  - Class: Derived
  - Telemetry: `ReserveClippedCount` (`reserve_clipped_count`), `ReserveClippedBits` (`reserve_clipped_bits`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-001).

- **`mismatch_loss_floor`**
  - Value: `1e-12`
  - Class: Numerical guard
  - Telemetry: `ReserveCapMismatchFloored` (`reserve_mismatch_floored`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-002).

- **`max_nodes` / `effective_max_nodes`**
  - Value: `GrowthConfig::max_nodes` (`32`) for $K \le 1$;
    $K \cdot \max(N_{\max}, (2\tau_{\text{deep}} + 8) + \mathbb{I}\{\text{redundancy\_sprouting}\}(\tau_{\text{deep}} + \text{COMPARATOR\_PRIMITIVE\_COUNT} + 2))$
    (`32 K` when `!redundancy_sprouting`; `48 K` = `144` at $K=3$ when `redundancy_sprouting`) for $K > 1$
  - Class: Derived / Compute guardrail
  - Telemetry: `SproutBlockedMaxNodes` (`sprout_blocked_max_nodes`, once per failed band proposal when `best_circuit.is_none()`; per-period in
    `evaluate_ring_period`; marks case `Excluded`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-003).

- **`obs_capacity` ($W_{\text{obs}}$)**
  - Value: `juvenile_ticks + 2 * diagnostic_window` (`256` at defaults)
  - Class: Derived
  - Telemetry: `CandidateUndecidable` (`candidate_undecidable`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-004).

- **`max_reactive_lag` ($\tau_{\max}$)**
  - Value: `3`
  - Class: Search bound (`DR #59`: disposition `(a)`, retained)
  - Telemetry: `LagHorizonBound` (`lag_horizon_bound`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-005).

- **`candidate_feature_cap`**
  - Value: `6`
  - Class: Search bound (`DR #59`: disposition `(a)`, retained)
  - Telemetry: `CandidateListTruncated` (`candidate_list_truncated`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-006).

- **`min_ring_period`, `max_ring_period`**
  - Value: `2..=6`
  - Class: Search bound (`DR #59`: disposition `(a)`, retained)
  - Telemetry: `RingPeriodBound` (`ring_period_bound`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-007).

- **`mdl_tie_break_eps`**
  - Value: `1e-9`
  - Class: Numerical guard
  - Telemetry: None (order-preserving determinism)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-008).

- **`sensitivity_sample_count`**
  - Value: `8`
  - Class: Pre-registered
  - Telemetry: Deterministic budgeted trace (exact at $k \le 4$)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-009).

- **`EXACT_SENSITIVITY_MAX_BITS`**
  - Value: `4`
  - Class: Search / compute bound
  - Telemetry: Deterministic sampled trace when $k > 4$
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-010).

- **`RING_SIM_SENSITIVITY_SAMPLES`**
  - Value: `4`
  - Class: Search bound
  - Telemetry: Deterministic internal replay
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-011).

- **`SMALL_CONST_CANDIDATE_CAP`**
  - Value: `3`
  - Class: Search bound
  - Telemetry: Candidate enumeration bound
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-012).

- **`juvenile_ticks` ($t_{\text{juv,min}}$)**
  - Value: `128` (`2 * W_diag`)
  - Class: Milestone-scoped scaffolding (M1) $\to$ statistical floor ($t_{\text{juv,min}}$) in `M2b`
  - Telemetry: N/A (per-node countdown floor)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-013).

- **`diagnostic_window` ($W_{\text{diag}}$)**
  - Value: `64`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: Per-port `DiagnosticBuffer`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-014).

- **`sprout_interval`**
  - Value: `32`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: N/A (per-port cadence)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-015).

- **`mi_threshold_bits`, `min_match_gain`**
  - Value: `0.05`, `4`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: `CandidateUndecidable` / below-threshold rejections
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-016).

- **`initial_energy`**
  - Value: `4.0`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: Exact conservation in [`live.rs`](../src/structural/live.rs)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-017).

- **`trace_discount` ($\gamma$)**
  - Value: `0.90`
  - Class: Milestone-scoped scaffolding (M1)
  - Telemetry: Bounded trace clamp $\le 1.0$
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-018).

- **Miller–Madow alphabet support**
  - Value: Empirical support
  - Class: Derived
  - Telemetry: None (analytic bias subtraction)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-019).

- **KT prior mass in $\hat{q}$**
  - Value: $\frac{1}{2} \cdot 2^k$ pseudo-counts
  - Class: Derived
  - Telemetry: None (analytic identity)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-020).

- **`Stage-gate pooled & stratified statistics`**
  - Value: Option A (`StratifiedGateAudit`: `Clean` $\varepsilon = 0$ vs. `Noisy` $\varepsilon > 0$, per-task FWER binomial & homogeneity at
    `0.01 / M_stratum`, per-seed `Clean` conjunction, plus macro 99% Clopper–Pearson + 1% homogeneity with Cochran $E_{\min} \ge 5$ / `100,000`-rep
    conditional permutation fallback); Option B (`100`-seed `5 × 20` confirmation & holdout banks for M3 v2 / M4a+); Option D (finite
    `tail_metrics` via `update_max_finite` / `update_min_finite`)
  - Class: Derived
  - Telemetry: `StratifiedGateAudit`, `PerTaskGateResult`, `tail_metrics`, `BankDistributionSummary::p_value`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-021).

- **`COCHRAN_MIN_EXPECTED_CELL_COUNT` / `CONDITIONAL_PERMUTATION_REPLICATES`**
  - Value: `5.0` / `100_000` (seeded via `ChaCha8Rng::seed_from_u64(0)`)
  - Class: Derived / Numerical statistical guard
  - Telemetry: `BankDistributionSummary::p_value`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-022).

- **`effective_juvenile_ticks` (`d2-A`)**
  - Value: `juvenile_ticks` ($d_{\text{cone}} \le \tau_{\max}$);
    $d_{\text{cone}} + \lceil t_{\text{juv}} \gamma^{-(d_{\text{cone}}-\tau_{\max})} \frac{1-\gamma^{d_{\text{cone}}}}{1-\gamma^{\tau_{\max}}} \rceil$
    ($d_{\text{cone}} > \tau_{\max}$)
  - Class: Derived
  - Telemetry: N/A (per-node `juvenile_ticks`, `CandidateUndecidable`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-023).

- **`J_mat` amortization & `rank_scale` (`2-a`)**
  - Value: $\max(1, \text{juvenile\_ticks} / W_{\text{diag}})$ (`2.0` at defaults for $K > 1$ or $d_{\text{cone}} > \tau_{\max}$; `1.0` at
    $K=1, d \le 3$)
  - Class: Derived
  - Telemetry: Candidate MDL rejection (`e_cand > 0`, `!epoch1_scaffold_bypass`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-024).

- **`ring_identity_input_weights` active zero credit (`3-a`)**
  - Value: `Add`: `raw[j] = input_active[j]` whenever `values[j] == 0`; `Sub`: `raw[1] = input_active[1]` when `values[1] == 0` (+ `raw[0]` if
    `values[0] == 0`)
  - Class: Derived
  - Telemetry: Starvation pruning (`starved_nodes`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-025).

- **Sibling-port non-regression guard (`4-a`)**
  - Value: Reject candidate if any driven sibling port $q \ne p_{\text{out}}$ has $e_{\text{cand}}[q] > e_{\text{curr}}[q]$
  - Class: Derived
  - Telemetry: Candidate MDL/regression rejection
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-026).

- **`deepening_max_lag` ($\tau_{\text{deep}}$)**
  - Value: `12` (progressive bands `(3..=6] -> (6..=12]`, $\le W_{\text{diag}}/2$)
  - Class: Search bound
  - Telemetry: `LagDeepeningSteps` (`lag_deepening_steps`), `LagHorizonBound` (`lag_horizon_bound`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-027).

- **Per-port replay budget slice**
  - Value: Cumulative fair share `total_budget / num_ports` + bounded idle-port surplus pool, clamped to `budget.remaining()`
  - Class: Derived
  - Telemetry: `SproutBudgetExhausted` (`sprout_budget_exhausted` = `replay_budget_exhausted` + `eval_cap_exhausted` + `episode_envelope_exhausted` + `surgery_cap_exhausted`; this slice binds as `replay_budget_exhausted`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-028).

- **`CandidateMotif::NegAddConst(u, c)`**
  - Value: Materialized as `Sub(ConstLoop(c), u)` for $k > 1$ over existing `SMALL_CONST_CANDIDATE_CAP` + `constant_offset`
  - Class: Primitive motif expansion (zero new numeric constants)
  - Telemetry: Existing sprout / `L(C)` accounting
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-029).

- **Cross-channel Epoch-1 selection (`C1-a`)**
  - Value: `best_same` (`c == out_port`, `is_1_op` priority) vs. `best_cross` (`c != out_port`, pure `j_cand`), compared by `j_cand`
  - Class: Pre-registered structural policy
  - Telemetry: Existing sprout / M1 golden traces
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-030).

- **`TicksPerHop` causal arm-lag rule**
  - Value: Strict `edge.hops == 1` everywhere; exact arm lag $d_{\text{arm}} = 1 + h_{\text{arm}} + 2 n_{\text{delay}}$ with hop-skew compensation
  - Class: Derived
  - Telemetry: Existing sprout / `wire_hop_register_count`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-031).

- **Deferred lossy Stage-0 sprout across deepening**
  - Value: When `can_deepen_eligible`, lossy Stage-0 (`e_cand > 0`) defers across `Stage 2b` + `Stage 2c`; `e_cand == 0` commits immediately;
    `lag_horizon_bound` fires only if `!sprouted`
  - Class: Derived structural selection
  - Telemetry: `LagHorizonBound`, `LagDeepeningSteps`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-032).

- **`M2A_HOLDOUT_SEED_START` / `END`**
  - Value: `30_000..=30_019` (executed once at `aa6fb6d`; `10_000..=10_019` M1 untouched; `40_000..=40_019` executed once at `b211afa` for `M2b`)
  - Class: Pre-registered
  - Telemetry: CLI `--holdout` guard
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-033).

- **`DEFAULT_M2A_HORIZON` / `WARMUP` / `BUDGET`**
  - Value: `2_000` / `500` / `200_000`
  - Class: Pre-registered
  - Telemetry: `Scorecard::candidate_replay_ticks_consumed`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-034).

- **`G2A.4b` `CausalReactiveOracle` bound**
  - Value: Per-seed `abs(kt_learner - kt_oracle) <= 0.040` AND bank/pooled task mean `abs(E[kt] - H_reactive) <= 0.040`
  - Class: Pre-registered oracle bound
  - Telemetry: `max_g2a4b_mean_h_reactive_dev_bits`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-035).

- **`G2A.5` exact-parity & multi-seed margin rule (`Rec 5-a`)**
  - Value: Per-seed vs `RandomSearch`/`CGP`: margin `>= 0.25` OR `100%` clean parity (`abs(delta_kt) <= 1e-6`); pooled mean margin `>= 0.25` for
    `total > 1`
  - Class: Pre-registered acceptance rule
  - Telemetry: `min_required_mean_margin_bits`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-036).

- **`CrossChannelCtwBaseline` context bound & metering**
  - Value: `symbol_context_depth = 9`, `max_interleaved_bit_depth = 64` (`(9 * K * k).clamp(4, 64)`); `BudgetAccountingMode::ContextTreeDepthSteps`
    (`bit_depth` ticks/step in `observe()`, `0` in `predict()`)
  - Class: Pre-registered (baseline only)
  - Telemetry: `Scorecard::candidate_replay_ticks_consumed`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-037).

- **`RnnBaseline` reference config, init, & metering**
  - Value: 1-layer `tanh` Elman (`hidden_size = 16`, `bptt_len = 16`, `lr = 0.05`, `TBPTT(1, 16)`), one-hot $K \cdot 2^k$, $K$ softmax heads, Glorot
    uniform init, zero biases, unclipped; `BudgetAccountingMode::BpttUnrollSteps`
  - Class: Pre-registered / Derived init (baseline only)
  - Telemetry: `Scorecard::candidate_replay_ticks_consumed`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-038).

- **`MAX_RNN_ONE_HOT_WIDTH_BITS`**
  - Value: `8` ($2^k \le 256$ per channel)
  - Class: Compute / width guard (baseline only)
  - Telemetry: Deterministic `ConfigRunError` if $k > 8$
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-039).

- **`redundancy_sprouting`**
  - Value: `true` (default; `false` for Charter §8 ablation)
  - Class: Pre-registered structural policy
  - Telemetry: `redundancy_sprout_events`, `active_comparator_count`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-040).

- **`COMPARATOR_PRIMITIVE_COUNT`, `effective_comparator_juvenile_ticks` & two-clause per-node debt amortization (`M2B-B1` & `M2B-C1`)**
  - Value: `2` (`\|[Sub, Eqz]\|`); uniform Stage-2/3
    $t_{\text{juv}}(V_{\text{new}}) = \max(t_{\text{base}}, d_{\text{cone}} + \max_{v \in V_{\text{new}}} \lceil \Delta L_v / \hat{r}_v^+ \rceil)$
    subject to $t_{\text{cone}} \le 2 W_{\text{obs}}$ (`512`) and
    $t_{\text{juv}} \le \lceil 2 W_{\text{obs}} \max(t_{\text{base}} / t_{\text{juv,min}}, Z_{\text{tot}}) \rceil$ (`endowment = new_nodes *
    initial_energy`, `amort_scale = 2.0`, `obs_full` guard on `stage3_exhausted`)
  - Class: Derived scaling law (zero free parameters)
  - Telemetry: `CandidateUndecidable` (`candidate_undecidable`, forwarded across Pass 1 & Pass 2)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-041).

- **Epistemic comparator wake/sleep scoring & $\iota(a, b)$**
  - Value: Wake: `alt(t)` vs `truth[p]` under $P_{\text{null}}^{(p)}$; Sleep: `alt(t) == primary(t)` under frozen $P_{\text{null}}^{(p)}$ with
    $\iota(a, b) = \frac{1}{\lvert C_a \cap C_b \rvert + 1}$ on hit, `1.0` on miss
  - Class: Derived / Pre-registered Charter rule
  - Telemetry: `comparator_agreement_ticks`, `comparator_disagreement_ticks`, `cumulative_comparator_flux`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-042).

- **Strict causal-support disjointness, clean-port exactness & single-backup trigger**
  - Value: $\mathcal{V}_{\text{alt}} \cap \mathcal{V}_{\text{excl}} = \emptyset$,
    $\mathcal{L}_{\text{alt}} \cap \mathcal{L}_{\text{excl}} = \emptyset$; Tier 1 ($C_{\text{alt}} \cap C_{\text{primary}} = \emptyset$) > Tier 2;
    triggers at `derivations == 1` (`== 2` only on persistent disagreement); `∀ q: e_cand[q] <= e_curr[q]` & (`e_curr[p] == 0 => e_alt_diag == 0`)
  - Class: Derived structural policy (zero new constants)
  - Telemetry: `redundancy_sprout_events`, `SproutBlockedMaxNodes`, `SproutBudgetExhausted` (split: `replay_budget_exhausted`, `eval_cap_exhausted`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-043).

- **Dual-timescale wake handoff, `W_obs` refutation & 1-sided bankruptcy excision**
  - Value: Step A handoff (`W_diag = 64`): `e_alt < e_primary` &
    $\sum_{W_{\text{diag}}} (r_{\text{alt}} - r_{\text{primary}}) > \Delta L_{\text{comp}}$; Step B prune $d$ over `W_obs` (`256`) **or** 1-sided
    comparator bankruptcy (`len >= W_diag`, `disagree(W_diag) >= min_match_gain`, `flux_worse <= 0 < flux_peer(W_diag)`, unstarved peer)
  - Class: Derived (reuses `W_diag`, `W_obs`, `min_match_gain`, `Delta L_comp`)
  - Telemetry: `driver_handoff_events`, `disagreement_prune_events`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-044).

- **`ExcisionMode` & `M3-E1` target-anchored causal reachability + `W_diag` ring-identity bypass**
  - Value: `ExcisionMode::{VerifiedLocalExcision, BaselineD1b1}`; frame sensitivity requires backward reachability from `BoundaryOut` or
    `ComparatorSite::eqz_node` with non-zero `ring_identity_input_weights`; mature nodes emitting `0` (`Add`, `Sub.in(1)`, `Mul`) or `1` (`Mul`)
    over `W_diag` (`64`) frames (or recency $\le \gamma^{W_{\text{diag}}}$) trigger operator bypass in `build_pruned_circuit`
  - Class: Derived structural law / ablation toggle (reuses `W_diag = 64`, `gamma = 0.90`)
  - Telemetry: `idle_prune_events`, `starvation_prune_events`, `local_excision_events`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-045).

- **`M3-E2` Verified Local Pass-Through Excision**
  - Value: Bypasses mature primary-cone subgraph $v \to x \in \text{UpstreamCone}(v)$ iff: (i) `val(v, t) == val(x, t)` over `W_diag` (`64`), (ii)
    exhaustive truth-table equivalence $v(\mathbf{z}) \equiv x(\mathbf{z})$ over $(2^k)^{\lvert \mathcal{I}_{\text{free}} \rvert}$ ($\lvert
    \mathcal{I}_{\text{free}} \rvert \le \text{EXACT\_SENSITIVITY\_MAX\_BITS} = 4, k \le 4$) or bounded joint-state + replay proof, (iii)
    $L(C') < L(C)$, and (iv) `ComparatorSite::eqz_node` trajectories preserved
  - Class: Derived structural law (zero free parameters)
  - Telemetry: `local_excision_events`, `idle_prune_events`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-046).

- **`exogenous_injection_bits` (`M3-E3`) & `port_scored_last_observe`**
  - Value: Cumulative prepaid marginal code bits $\Delta L_{\text{inj}} = L(C_{\text{post}}) - L(C_{\text{pre}})$ credited for
    `InjectionMode::Established` edits (`0.0` in `Juvenile` & normal runs); `port_scored_last_observe(p)` mirrors active
    `is_driven && has_causal_ancestry` scoring in `observe`
  - Class: Derived conservation telemetry
  - Telemetry: `exogenous_injection_bits` (`#[serde(default)]`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-047).

- **`stage2_exhausted` post-settlement preservation invariants**
  - Value: Preserves `stage2_exhausted` whenever a driven null-beating primary predictor remains (`clear_changed_ports_internal` when
    `!reset_scorer_counts && is_port_driven`; `commit_redundancy_sprout` `autonomous_ring.is_none()`; `apply_external_edit` driven ports;
    `surviving_driver_beats_null` across `perform_comparator_handoff` & `excise_port_comparator`); reopens only if driver is lost or
    `q_hat <= p_null`
  - Class: Derived state-machine invariant (`#13.1`, `#15`, `#17`, `#35`)
  - Telemetry: `SproutBlockedMaxNodes`, `lag_deepening_steps`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-048).

- **`SleepSchedule`**
  - Value: `None` (default), `ConsistencyOnly` (`S-A`), `ConsistencyReplay` (`S-B`)
  - Class: Configuration
  - Telemetry: `sleep_segments_executed`, `sleep_segment_skipped_no_scoreable_comparator`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-049).

- **`W_wake`, `W_sleep`**
  - Value: $W_{\text{wake}} = W_{\text{obs}}$, $W_{\text{sleep}} = W_{\text{obs}}$ (`256` at defaults; `sleep_window_override` descriptive-only in
    `M4a-0`)
  - Class: Derived
  - Telemetry: `sleep_segments_executed`, `sleep_segment_skipped_no_scoreable_comparator`, `facts_forgone`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-050).

- **`fact_buffer_capacity`**
  - Value: $W_{\text{obs}} / 2$ (`128` frames at defaults)
  - Class: Derived
  - Telemetry: `FactBufferEvictions` (`fact_buffer_evictions`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-051).

- **`R3` prediction-consistent sleep entry (`consistent_len`)**
  - Value: $d_{\text{cone}} + 1$ (reactive) or $d_{\text{closed\_loop}} + 1$ (cross-channel or lone 2-route comparator) over same-epoch `FactBuffer`
    frames, with metered warmup and `I3` wake snapshot restore
  - Class: Derived (zero free constants)
  - Telemetry: `live_step_node_evals`, `sleep_comparator_suspended_ungrounded`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-052).

- **`R4` transitive closed-loop grounding & cross-port homogeneity**
  - Value: `(full_closure & !grounded_mask) == 0` via `closed_loop_channel_closure` ($\hat{q}_c > p_{\text{null},c}$), two-sided zero-bit
    `two_sample_kt_match_test` cross-port consistency homogeneity guard, and `S-B` loopback suspension of ungrounded comparators
  - Class: Derived (reuses $\hat{q}_c > p_{\text{null},c}$ & zero-bit KT)
  - Telemetry: `SleepComparatorSuspendedUngrounded` (`sleep_comparator_suspended_ungrounded`), `max_suspended_comparator_ticks`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-053).

- **`R5(a)` fact-support solvency, `alt` exoneration & reference immunity**
  - Value: Primary excision requires `buffer_net_bits_primary <= 0.0 && buffer_net_bits_alt > 0.0`; `alt` exoneration suspends comparator when
    `ones_alt > ones_pri && buffer_net_bits_alt > buffer_net_bits_primary`; `r5a_primary_at_fault` gates reference-branch drain immunity
  - Class: Derived (zero-bit MDL solvency)
  - Telemetry: `sleep_excisions`, `sleep_starvation_excisions`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-054).

- **`R5(b)` order-$d_{\text{cone}}$ two-sample KT match test**
  - Value: Two-sample KT code length at context order $d = d_{\text{cone}}$; port fails iff splitting free-run vs replayed sequences saves $> 0$
    bits
  - Class: Derived (zero free threshold)
  - Telemetry: `SleepMatchFailures` (`sleep_match_failures`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-055).

- **`R5(c)` Popperian deterministic loopback refutation**
  - Value: Escrows positive sleep agreement flux per comparator in `S-A`/`S-B` and voids it whenever `segment_loopback_disagreements[m] > 0` ($\ge
    1$ deterministic disagreement); `S-B` adds retroactive `Step 3` replay disagreement debits and persistent `sleep_port_consensus`
  - Class: Derived (Popperian asymmetry; zero threshold)
  - Telemetry: `sleep_excisions`, `sleep_starvation_excisions`, `I4` audit trace
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-056).

- **`I6` sleep pause of `juvenile_ticks` & `smoothed_drain_rate`**
  - Value: Freezes `juvenile_ticks` countdown (`pause_juvenile_countdown = true`) and `smoothed_drain_rate` updates during `run_sleep_segment`
  - Class: Derived (`I6` corollary)
  - Telemetry: `i6_violations`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-057).

- **`R2` paired wake envelope & zero-flux sleep sensitivity skip**
  - Value: Equal substrate ticks ($T_{\text{total}}$) + paired wake-only node-eval cap `max_episode_node_evals` across growth and surgery
    (`can_afford_extra_node_evals`), plus `counterfactual_sensitivity_sleep_masked_audited` skipping zero-flux outputs/latches/comparators
  - Class: Pre-registered accounting & Derived budget cap
  - Telemetry: `ComputeLedger` (`live_step_node_evals`, `candidate_replay_node_evals`, `sensitivity_node_evals`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-058).

- **`ConsolidationWorkRates::canonical_v1`**
  - Value: Unit `1:1` simulator/graph-op equivalence across all 12 consolidation operation rates
  - Class: Pre-registered accounting (`G4B.1`, `DR #52`, `DR #53` Option 1)
  - Telemetry: `consolidation_node_evals`, `consolidation_budget_exhausted`, `charged_*`, `live_state_search_node_steps`, `mdl_replay_node_steps`,
    `gate_check_graph_ops`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-059).

- **Two-stage $S_m$-invariant diagonal semantic probe + cached `out_perm`**
  - Value: Stage-1 symmetric stream `x_0=...=x_{m-1}` + in-memory `out_perm` min; Stage-2 full `m!` only on Stage-1 collisions
  - Class: Derived structural equivalence reduction (zero free parameters)
  - Telemetry: `semantic_probe_ticks_total`, `semantic_probe_node_steps`, `charged_semantic_probe_evals`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-060).

- **`last_completed_consolidation_key`**
  - Value: `(structure_epoch, comp_count, active_palette.len(), promotions_committed, comp_elig_sig)`
  - Class: Derived memoization invariant (zero free parameters)
  - Telemetry: `consolidation_node_evals`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-061).

- **`COMMON_EVAL_WARMUP_TICKS`, `COMMON_EVAL_WINDOW_TICKS`**
  - Value: `64` (`W_diag`), `256` (`W_obs`), horizons `[128, 256, 512]`
  - Class: Derived (reuses `W_diag`, `W_obs`, Plan §3.1)
  - Telemetry: `common_stream_digest_all_identical`, `eval_horizon_sensitivity`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-062).

- **`G4B.1`–`G4B.4b` Pre-Registered Gate Thresholds (`DR #53` / `DR #55`)**
  - Value: `G4B.1`: universal exact construction & `raw_C <= max(raw_A, raw_B)` containment `1.0` (`max_i4_err <= 1e-11`, `dt/i2/i6/i7/floored == 0`,
    `3/3 CT`), hindsight wake parity `G4B1_CLEAN_TARGET_RATE = 1.0` (`Clean`, `exact_mode = true`) & `G4B1_NOISY_TARGET_RATE = 0.98` (`Noisy`,
    `g4b1_raw_ratio_c_p95 <= 1.0`, `DR #55`); `G4B.2`: `1.0`; `G4B.3`: `clean = 0.90` (`Period6:k1`), `noisy = 0.010` (`MV_Periodic:k2` +
    `Period6:k1`, plus `MV_Periodic:k2 >= 1` & specificity `0`); `G4B.4a`: `clean = 1.0`, `noisy = 0.90` (`1e-9` IEEE guard, `p05 >= -1e-9`);
    `G4B.4b`: `clean = 0.90` (`Period6:k1`)
  - Class: Pre-registered (`Charter §2.8`, Rule 9, `DR #53` kept verbatim under `DR #54`; `G4B.1` causal online split + `Plan §2` noisy `R2`
    qualification under `DR #55`)
  - Telemetry: `StratifiedGateAudit`, finite `tail_metrics` (`g4b1_consolidation_excess_over_max_ab_max`, `g4b1_raw_overrun_episodes`, no `NaN`/`Infinity`/`null`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-063).

- **`M4B_HOLDOUT_BANK` & Exploratory Seed Guard**
  - Value: `HOLDOUT_BANKS` permanently closes `20_300..=20_399` (`DR #54`), `20_400..=20_499` (`DR #56`), **`20_500..=20_599` (`M4b_Conf_v3`)**, and
    **`60_100..=60_199` (`M4b` holdout, consumed once at `65a6a2b` under `S3` `#53`)** unconditionally (`allow_with_flag: false`, rejecting even
    `--holdout`); `M4B_EXPLORATORY_BLOCKED_BANKS`: `2_220..=2_419`, `2_420..=2_619`, `20_300..=20_399`, `20_400..=20_499`, `20_500..=20_599`,
    `60_100..=60_199` (`false`)
  - Class: Pre-registered holdout governance (`Charter §2.8`, `DR #53`–`#56`, Phase 5)
  - Telemetry: CLI exit refusal (`unconditionally forbidden`)
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-064).

- **`DR #54` `(A1)`–`(A3)` Case-A Explorer & Reserve Guards**
  - Value: `(A1)` `compute_suspended_comparator_reachability` (`V+E` charged); `(A2)` single-pass Occam `(m+p, nodes, delays, key)` + per-arity size
    tier; `(A3)` anytime `break` preserving `verified_pair_certs` + `downstream_reserve_evals` (`2*pre_graph_ops + 2*replay_est +
    8*semantic_probe_ticks*pre_nodes`) + lazy `pre_replay`
  - Class: Derived structural ordering & budget bounds (`DR #54`, zero magic numbers)
  - Telemetry: `cones_filtered_gate1_route`, `stopped_for_downstream_reserve`, `promotions_rejected_gate1_loopback`,
    `consolidation_budget_exhausted`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-065).

- **`ExhaustedConsolidationBackoff` (`last_exhausted_consolidation_budget`)**
  - Value: Derived exact shortfall (`used_evals + (postS - preS)*(2*rem_ticks + 1) + extra_r3`) or `2x` previous tried cap floored by one Gate-(iii)
    replay
  - Class: Derived exact budget/reserve algebra (`DR #54`, zero magic numbers)
  - Telemetry: `consolidation_budget_exhausted`, `consolidation_node_evals`
  - [Implementation, derivation and evidence](archive/parameter_changelog_m2_m4b.md#parameter-066).

### 1.1 Verification & Harness Constants (`src/verify_m2a/`, `src/verify_m2b/`, `src/verify_m3/`, `src/verify_m4a/`, `src/verify_m4b/`)

- Holdout and consumed confirmation seed ranges are maintained centrally in [`HOLDOUT_BANKS`](../src/stats.rs): `10_000..=10_019` (`M1`), `30_000..=30_019` (`M2a`, `aa6fb6d`), `40_000..=40_019` (`M2b`, `b211afa`), `50_000..=50_019` (`M3 v1`, `dd13839`), `50_100..=50_199` (`M3 v2`, `2b62140`), `60_000..=60_099` (`M4a`, `0f62e2f` under `S3` `#65`), `20_300..=20_399` (`M4b` v1 conf, `d921621`, `DR #54`), `20_400..=20_499` (`M4b` v2 conf, `5103353`, `DR #56`), `20_500..=20_599` (`M4b` v3 conf, `d80ff19`), `60_100..=60_199` (`M4b` holdout, `65a6a2b` under `S3` `#53`), `20_600..=20_699` (`M4c` conf, `eefae81`), and `60_200..=60_299` (`M4c` holdout, `eefae81` under User/PI `S3`, `DR #63`) are all permanently closed unconditionally (`allow_with_flag: false`, rejecting even `--holdout`). Retired `verify_m1` and `B5` profiler constants live in [parameter_changelog_m2_m4b.md §1.1](archive/parameter_changelog_m2_m4b.md#11-verification--profiler-harness-constants-srcverify_m2a-srcverify_m2b-srcverify_m3-srcverify_m4a--retired-verify_m1). M2a defaults remain `DEFAULT_M2A_HORIZON = 2000`, `DEFAULT_M2A_WARMUP = 500`, `DEFAULT_M2A_BUDGET = 200_000`, and `G2A4_EPSILON = 0.05`.
- `verify-m2b` suite & holdout guard constants ([`src/verify_m2b/mod.rs`](../src/verify_m2b/mod.rs)): `DEFAULT_M2B_HORIZON = 2_000`,
  `DEFAULT_M2B_WARMUP = 500`, `DEFAULT_M2B_BUDGET = 200_000`, `DEFAULT_M2B_LOOPBACK_TICKS = 128` (`2 * W_diag`), deferring to canonical [`HOLDOUT_BANKS`](../src/stats.rs) (`10_000..=10_019`, `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_099`, `20_300..=20_599`, `60_100..=60_199`, `allow_with_flag: false`),
  `G2B1_TARGET_RATE = 0.90`, `G2B2_TARGET_RATE = 0.90`, `G2B3_TARGET_RATE = 0.95`, `G2B4_TARGET_RATE = 0.85`, `G2B5_TARGET_RATE = 0.90`,
  `G2B1_EPISTEMIC_MDL_TOL_BITS_PER_SYMBOL = 1e-11`, `G2B1_EXCESS_BITS_MAX = 0.005`, `G2B4_NOISE_EPSILON = 0.05`, `G2B4_KT_DIFF_MAX = 0.040`,
  `G2B4_DISAGREEMENT_TOL = 0.040`, `G2B5_FAULT_TICK = 1_000`, `G2B5_RECOVERY_WINDOW_TICKS = 64`, `G2B5_POST_FAULT_KT_ADVANTAGE_MIN = 0.15`
  (`cli_verify_m2b_refuses_holdout_ranges`).
- `verify-m3` suite constants ([`src/verify_m3/mod.rs`](../src/verify_m3/mod.rs)): `M3_MAX_SETTLE_TICKS = 2_000`,
  `M3_INJECTION_TICK_BUDGET = 200_000`, `M3_SPONTANEOUS_T2000 = 2_000`, `M3_SPONTANEOUS_T8000 = 8_000`, `M3_SPONTANEOUS_BUDGET_T8000 = 800_000`,
  `M3_SPONTANEOUS_WARMUP = 500`, `G31_CONSERVATION_TOL_BITS_PER_SYMBOL = 1e-11`, `G32_CLEAN_EXCESS_MAX = 0.005`, `G32_CLEAN_RAW_KT_MAX = 0.0075`,
  `G32_NOISY_KT_DIFF_MAX = 0.040`, `G33_D2_TRANSIENT_KT_EXCESS_MAX = 0.020`, `G33_D2_PAIRED_KT_DIFF_MAX = 0.015`, `G35B_MIN_SPLIT_TAX_BITS = 6.58`,
  `G31_TARGET_RATE = 1.0`, `G32_TARGET_RATE = 0.90`, `G33_TARGET_RATE = 0.90`, `G34_TARGET_RATE = 0.90`, `G35A_TARGET_RATE = 0.95`,
  `G35B_TARGET_RATE = 1.0`; Option B confirmation & holdout ranges: M3 v2 confirmation `20100..=20199` (`100` seeds, `5 × 20`) and M3 v2 holdout
  `50_100..=50_199` (`100` seeds, consumed once at `2b62140` under `S3` `#32` / `S4` `#36`), plus M4a confirmation `20200..=20299` (`100` seeds,
  `5 × 20`) and M4a holdout `60_000..=60_099` (`100` seeds, consumed once at `0f62e2f` under `S3` `#65`). Holdout guards unconditionally reject
  (`allow_with_flag: false`, even with `--holdout`) all ranges in [`HOLDOUT_BANKS`](../src/stats.rs) (`10_000..=10_019`, `30_000..=30_019`,
  `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_099`, `20_300..=20_699`, `60_100..=60_199`, and `60_200..=60_299`)
  across `verify-m2a`, `verify-m2b`, `verify-m3`, `verify-m4a`, `verify-m4b`, and `verify-m4c`.
- `verify-m4a` suite constants ([`src/harness/tasks.rs`](../src/harness/tasks.rs),
  [`src/harness/oracle.rs`](../src/harness/oracle.rs), [`src/harness/sleep_runner.rs`](../src/harness/sleep_runner.rs),
  [`src/verify_m4a/verify.rs`](../src/verify_m4a/verify.rs), and
  [research_record.md §13](archive/research_record_m0_m4b.md#13-milestone-4a-h5--h6-implementation--verification-record-2026-11-25)):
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
- `M4c` (`T4` / `H8`) derived rules (`DR #60`; `palette_transfer_enabled == false` keeps `golden_traces` and `verify-m2a`..`verify-m4b` bit-identical):
  - **`require_nontrivial_h7` mode binding ([`src/structural/egraph/mod.rs`](../src/structural/egraph/mod.rs), [`extraction.rs`](../src/structural/egraph/extraction.rs)):**
    Derived milestone-hypothesis selector (`true` when `palette_transfer_enabled == false` [`H7`]; `false` when `palette_transfer_enabled == true` [`H8` / Charter §4.4]). Under Charter §3.4 & §4.4, replacing $r \ge 2$ vertex-disjoint isomorphic minimal cones of size $s$ (disjoint from comparator and active `MacroNode::Call` internals, satisfying Markov-blanket `m + p <= 4` and `m + p < body.node_count()`, formal `EquivalenceCertificate` verification, and the §3.1.7 grounded-cone guard) lowers total 4-term $L_{\text{epistemic}}$ iff $r \cdot \Delta L_{\text{instance}} > L(\text{palette})$ ($B > 0$), requiring $r \ge 2$ without arbitrary thresholds. Telemetry: `excluded_class_a_repeats`, `proposals_generated`, `promotions_committed`, `cones_rejected_markov_blanket`.
  - **Grounded Comparator-Free Multi-Port Consolidation Gate ([`consolidation_ops.rs`](../src/structural/learner/consolidation_ops.rs), [`promotion.rs`](../src/structural/promotion.rs), [`sleep.rs`](../src/structural/sleep.rs), [`t4_tasks.rs`](../src/harness/t4_tasks.rs)):**
    Derived epistemic grounding guard (`Charter §3.1.7`, `§4.2–§4.4`, `R4`, `DR #60`). When `palette_transfer_enabled == true` and `comparators.is_empty()`, sleep consolidation entry requires $\ge 2$ grounded prediction channels (`channel_is_grounded(p)`: driven port with $\hat{q}_p > p_{\text{null},p}$ over evaluated wake ticks) or $\ge 1$ grounded channel containing $\ge 2$ active `MacroNode::Call`s (Level-2 composition). In `evaluate_charter_43_promotion_budgeted` (`promotion.rs`), `active_agreeing_comps == 0` passes Gate (i) **only** when `palette_transfer_enabled == true && comparators.is_empty() && total_disagreements == 0` and every `orig` in `proposal.target_origins` reaches $\ge 1$ grounded, non-voided `BoundaryOut(p)` and `0` voided ports. Telemetry: `promotions_rejected_gate1_loopback`, `sleep_segments_run`, `skipped_sleep_segments`.
  - **Source vs. Target Compute Accounting ([`t4_tasks.rs`](../src/harness/t4_tasks.rs), `src/harness/transfer_runner.rs`):**
    Derived equal-compute & amortization accounting (`Charter §7`, `G4C.1`, `DR #60`). Upstream source curriculum episodes run without the synthetic wake-only twin `episode_node_eval_envelope` clamp (bounded by `ExplorerConfig::default()`, derived `(w_wake, w_sleep)`, and `SproutBlockedMaxNodes == 0`), charging `100%` of `source_learner.raw_total_node_evals()` at literal `1:1` (`ConsolidationWorkRates::canonical_v1`) into `g4c1_cumulative_source_plus_target_evals_mean` and `g4c1_breakeven_family_size_median`. All **target** episodes (`Arms A, B, C`) enforce strict `Option 1` equal-compute (`ticks_A == ticks_B == ticks_C`, `raw_target_evals_C <= max(raw_target_evals_A, raw_target_evals_B)`, `1:1` expanded Level-0 macro evals). Telemetry: `consolidation_node_evals`, `consolidation_budget_exhausted`, `g4c1_raw_ratio_c_max`, `g4c1_cumulative_source_plus_target_evals_mean`, `g4c1_breakeven_family_size_median`.
  - **`ProofOutcome::ProvenIsomorphic` (`O(|V|+|E|)` `alpha`-equivalence proof certificate; `DR #61` Q1, [`proof_checker.rs`](../src/structural/proof_checker.rs), [`extraction.rs`](../src/structural/egraph/extraction.rs), [`promotion.rs`](../src/structural/promotion.rs)):**
    Derived formal proof mode active strictly behind `palette_transfer_enabled == true` (`false` default keeps `golden_traces`, `consolidation_node_evals`, and `verify-m2a`..`verify-m4b` bit-identical). Seals `EquivalenceProofCertificate` with `node_perm_rhs_to_lhs: Some(pi_V)` and performs `O(|V|+|E|+R)` live-register bijection `lhs_live[pi_R(r)] = rhs_live[r]`, independently re-verified from scratch by `check_equivalence_certificate` (exact `(width, wire_delay, num_inputs, num_outputs, latency)`, exact `Primitive` equality, 1-for-1 `(src, dst, hops)` preserving `NodeIn.port`/`NodeOut.port`, induced `pi_R` across `Delay` and `TicksPerHop` edge stages, and `live_pairs`), charging literal `|V_L|+|V_R|+|E_L|+|E_R|+R` work at `1:1` (`canonical_v1`). Non-isomorphic rewrites fall through unchanged to product-state BFS.
  - **Derived Linear Hierarchical Reserve & Priority (`DR #61` Q2, [`promotion.rs`](../src/structural/promotion.rs)):**
    Derived downstream reserve `hier_downstream_reserve_evals = 2 * pre_graph_ops * extraction_reencoding_graph_op_eval + 2 * replay_est + 6 * pre_graph_ops * proof_checker_transition_node_eval` used when `has_active_calls == true` (ahead of flat Level-1 saturation), justified by vertex-disjointness of packed host origins ($\sum |V_i|+|E_i| \le |V_{\text{pre}}|+|E_{\text{pre}}| = \text{pre\_graph\_ops}$) with zero magic constants. Telemetry: `consolidation_node_evals`, `proof_checker_node_steps`, `live_state_search_node_steps`, `level2_promotions_committed`.
  - **Operator-Bearing Transferable Cone Filter ([`extraction.rs:362, 1192`](../src/structural/egraph/extraction.rs)):**
    Derived structural rule behind `palette_transfer_enabled == true` requiring at least one computational primitive (`Add | Sub | Mul | Eqz`) or `MacroNode::Call` in a transferable `MacroDef`, excluding passive `Delay`/`Split`/`Const`-only wire shifts (`excluded_pure_shift_cones`, Rule-3 telemetry on `ExplorerTelemetry`).
  - **`verify-m4c` Pre-Registered Gate Constants (`DR #62`):**
    `M4C_CONSERVATION_TOL = 1e-11`, `M4C_MDL_ZERO_GUARD = 1e-9`, `G4C1_CLEAN_TARGET_RATE = 1.0`, `G4C1_NOISY_TARGET_RATE = 0.98`, `G4C2_TARGET_RATE = 1.0`, `G4C3_CLEAN_TARGET_RATE = 0.90` (`M_clean = 7` + `k1:clean` L2 2-family composition/MDL check `>= 0.90`), `G4C3_NOISY_TARGET_RATE = 0.06` (`M_noisy = 4` + pooled `CP99 >= 0.25`), `G4C4_CLEAN_TARGET_RATE = 0.90` (`M_clean = 1`), `G4C4_NOISY_TARGET_RATE = 0.10` (`M_noisy = 1`), `G4C5_CLEAN_TARGET_RATE = 0.93` (`M_clean = 10`), `G4C5_NOISY_TARGET_RATE = 0.90` (`M_noisy = 10`, `G4C5_NOISY_KT_REGRET_TOL = 0.05 == DEFAULT_M4A_NOISE_EPSILON` gating per-case `StratifiedGateAudit` (`0.90`) + pooled Noisy-stratum `p95 <= 0.05`, `G4C5_NOISY_MAX_LOCK_REGRESSION_TICKS = 256 == W_obs`), confirmation `20_600..=20_699` (`5 × 20`), and single-shot holdout `60_200..=60_299` (`5 × 20`, registered in [`HOLDOUT_BANKS`](../src/stats.rs) as `M4C_HOLDOUT` with `allow_with_flag: true` strictly for `verify-m4c --holdout`).

## 2. Structural Mechanics & Retired Baseline Items

See the [preserved structural mechanics and retired baseline inventory](archive/parameter_changelog_m2_m4b.md#2-structural-mechanics--retired-baseline-items).

### 2.1 Parameter Scaling Derivations & Deferred Rules

The complete [scaling derivations and deferred rules](archive/parameter_changelog_m2_m4b.md#21-parameter-scaling-derivations--deferred-rules)
cover horizon-derived reserves, topology and maturation limits, sibling-port and
multi-channel protection, estimator scaling, and stratified bank statistics.
Milestone-scoped scaffolding must evolve only through a reasoned derived scaling law.

## 3. Compute Profile & Measurement Tables

Historical [compute profiles and measurement tables](archive/parameter_changelog_m2_m4b.md#3-compute-profile--measurement-tables)
remain available with the underlying parameter provenance.
