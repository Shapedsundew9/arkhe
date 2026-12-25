# Milestone M6: Verification Governance, Parameter Inventory & Phased Execution Plan

**Date:** 2026-12-18  
**Status:** `Signed 2026-12-23 by the Chief Scientist, delegated by the User (companion to milestone_6_plan.md, §6)`  
**Scientific Pre-Registration:** [Milestone M6 Scientific Pre-Registration](milestone_6_plan.md) (hypotheses `H10`, §2 interventional design & exploratory measurements, §3 comparison contract, §4 gates & statistical policy, §5 kill criteria, §6 attainment record)  
**Role & Harness Standards:** [Repo Guidelines](instructions/repo-common.md), [Scientific Integrity Rules](instructions/scientific-integrity.md), [Roles Index](instructions/roles/README.md), [Coordinator](instructions/roles/coordinator.md), [Senior Scientist](instructions/roles/senior-scientist.md), [Chief Scientist](instructions/roles/chief-scientist.md), [Implementation Worker](instructions/roles/implementation-worker.md), [Verifier](instructions/roles/verifier.md), [Antigravity Harness](instructions/harness/antigravity.md), [Copilot Harness](instructions/harness/copilot.md)

---

## 1. Verification Protocol & Global Owner-Scoped Seed Ledger

All M6 seed reservations are registered **globally in [`src/stats.rs`](../src/stats.rs) starting in Phase 0b**—never deferred to Phase 5 or limited to an M6-only helper—so no historical verifier (`verify-m2a..verify-m5`), historical explorer (`census-m4b`, `explore-m4a`), or study runner (`check_study_seed_range`) can touch them:

- **Fast dev smoke (non-confirmatory):** `0..=19` (`1 × 20`; `t_20` projects `<= 30 min`). Output in `/tmp/`.
- **M6 exploratory (`Phases 1 & 4`):** `5_000..=5_199` (`10 × 20`: `5_000..=5_099` Phase 1 fail-early feasibility census (`F1`–`F4`: `P-W`, `P-S`, exogenous schedule control `X`: `X-U`/`X-O`/`X-dB`) and Phase 4 `C1`–`C3` interventional census + `I-Rand` ablation; `5_100..=5_199` `C4` $L^*$ query transducer & promotion-safety census, plus one `C3` run, `DR #71`, 71.10). Centrally owner-scoped to `explore-m6` only from Phase 0b; blocked for every other suite/study. Output in `/tmp/`.
- **M6 locked dev (`Phase 6` & future retained baseline):** two runs of `5 × 20`, `5_200..=5_299` then `5_300..=5_399`, each judged alone, never pooled (`DR #71`, 71.21). Centrally owner-scoped to `verify-m6` (non-holdout) from Phase 0b; blocked for `explore-m6` and every other suite/study. Output in `/tmp/`.
- **M6 confirmation (`5 × 20`, `S3` precondition):** `20_800..=20_899`. Centrally owner-scoped to `verify-m6` (non-holdout) from Phase 0b until the seal; **sealed unconditionally (`allow_with_flag: false` in `HOLDOUT_BANKS`, closed to all) immediately after its Phase 6 run—including if confirmation fails—never deferred to Phase 7;** the seal is written and audited on a branch before the run and merged once it ends (71.22). Output in `/tmp/`.
- **M6 single-shot holdout (`5 × 20`, `S4` precondition):** `60_400..=60_499` (strictly disjoint from all closed/reserved M1–M5 ranges: `3_400..=3_519`, `4_000..=4_399`, `10_000..=10_019`, `20_000..=20_079`, `20_100..=20_799`, `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, and `60_000..=60_399`). **Registered in `HOLDOUT_BANKS` with `allow_with_flag: false` globally from Phase 0b**; opened strictly for `verify-m6 --holdout` in Phase 5 (`DR #71`); run **once** after `S3`; archived at `docs/evidence/m6/verify_m6_holdout_60400_60499.json`; and **sealed unconditionally (`allow_with_flag: false`) immediately after execution—pass or fail.** The seal is written and audited on a branch before the run, and merged once the run has started (71.24).
- **Immediate unconditional closure schedule:**
  - Phase 0b: register globally blocked `60_400..=60_499` (`allow_with_flag: false`) in `HOLDOUT_BANKS`, remove stale `explore-m5`/`verify-m5` holdout-allow branches from `src/stats.rs`, and register owner-scoped `5_000..=5_199`, `5_200..=5_399`, `20_800..=20_899` in `RESERVED_SEED_RANGES`.
  - Phase 6 (immediately post-confirmation, pass or fail): seal `20_800..=20_899` (`allow_with_flag: false`).
  - Phase 7a (immediately post-holdout, pass or fail): seal `60_400..=60_499` (`allow_with_flag: false`) and retire `5_000..=5_199` when `explore-m6` is deleted.

| Check | Command | Required Outcome | Clean-Tree JSON Evidence |
| :--- | :--- | :--- | :--- |
| Retained baselines (`S3`; again on the final commit `F` before the holdout request, with full `cargo test`) | `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out <path>` | `all_passed: true`, `git_dirty: false`, `golden_traces` `1/1`, `m2a`–`m5` `38/38`, `excluded_cases == 0` | `<Phase 6 /tmp/ JSON>` |
| 100-seed confirmation (`S3`) | `target/release/arkhe verify-m6 --banks 5 --seed-offset 20800 --seeds 20 --binding-trace /tmp/m6_conf.jsonl --output /tmp/m6_conf.json` | `G6.1`, `G6.2a`, `G6.3a`, `G6.3b`, `G6.4` (`M6a`, gated cells) pass (`StratifiedGateAudit` + `PairedEffectTest`), `excluded_cases == 0`, finite enforced tails; **seal `20_800..=20_899` immediately after** | `<Phase 6 /tmp/ JSON>` |
| 100-seed holdout (`S4`) | `target/release/arkhe verify-m6 --banks 5 --seed-offset 60400 --seeds 20 --holdout --binding-trace scratchpad/m6/verify_m6_holdout_s60400.jsonl --output scratchpad/m6/verify_m6_holdout_s60400.json` (not authorized; no `--witness-out`: readiness ruling of 2026-12-25, 71.24) | `G6.1`, `G6.2a`, `G6.3a`, `G6.3b`, `G6.4` (`M6a`, gated cells) pass, `excluded_cases == 0`, finite enforced tails; **seal `60_400..=60_499` immediately after** | `docs/evidence/m6/verify_m6_holdout_60400_60499.json`, or another form if it is too large to commit; the holdout request settles this |
| Post-seal closeout (`m2a`–`m6`) | `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m6/retained_baselines_closeout.json` | All `8` suites (`m2a`–`m6`) + `golden_traces` pass on sealed clean tree | `docs/evidence/m6/retained_baselines_closeout.json` |

---

## 2. Parameter Inventory Changes & Binding Dispositions

Every new or evolved constant enters [`docs/parameter_inventory.md`](parameter_inventory.md) with zero magic numbers (Rule 2):

| Item | Class | Derived Basis (Zero Magic Numbers) | Telemetry | Backward Reduction / Rule-4 Plan |
| :--- | :--- | :--- | :--- | :--- |
| **`max_ring_period` (`UMQ-M6-0`, carried from `DR #68`)** | Carried-over Rule-5 `(b)` obligation | Keep 6 (`DR #69.7`). Disposition (b): owner Chief Scientist, at the first Charter v4 milestone pre-registration (M7). M6 generators draw `P <= 6`, so the bound cannot hide a true M6 law, and changing it would re-bless retained suites with no M6 benefit. `PeriodicPattern::draw` must read its own pre-registered range constants (2 and 6), not `GrowthConfig`; output must stay bit-identical. Phase 4 attributes the M6 bindings. | `ring_period_bound` | Bit-identical on `golden_traces`; no re-blessing, because the bound stays 6. |
| **`action_output_count` & `ActionConfig` (`UMQ-M6-1`)** | Experimental config (`0` / `Disabled` default) | Separates prediction ports `BoundaryOut(0..K_obs)` from un-scored action/query ports `BoundaryOut(K_obs..K_obs + K_act)` written by the meta-level planner, plus, on query tasks only (`C4`), last in Phase 3 (`DR #69.8`), unscored efference-copy `BoundaryIn` inputs carrying the realised action vector to every arm ([Plan §2.1(1)](milestone_6_plan.md#21-minimal-parameter-free-interventional-design-45-dr-69)). | `interventional_ticks_used`, `action_query_node_evals` | Bit-identical to M0–M5 and `golden_traces` when `Disabled` (`action_output_count == 0`, no efference inputs). |
| **Self-intervened port reward mask (`UMQ-M6-2`)** | Derived epistemic invariant ([§3.1.4](foundational_research_charter_v3.md#314-reward-calibrated-point-forecast-surprisal-relative-to-a-null-model)) | On `ActionFrame::ChannelOverride { channel: c, .. }`, port $c$ skips prediction reward and null-model update on tick $t$ (`EpistemicAuditEvent::InterventionalTick`), guaranteeing `0.0` self-fulfilling reward and exact $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$. Masked ticks are also withheld from port $c$'s residual diagnostics, growth targets, lock evidence and match counts (`DR #69.8`). | `self_intervened_masked_ticks`, `max_epistemic_mdl_err` | Inactive (`mask == 0`) on all passive runs; bit-identical on `golden_traces`. |
| **`counterexample_buffer_capacity` & retention (`UMQ-M6-3`)** | Derived (`DR #69.5`, `69.6`; Phase 1 `F4` may not size it, `DR #70.7`) | One entry per refutation. Each refutation resets the lock evidence and a new lock needs at least `W_diag(k)` scored ticks, so capacity per scored port is `floor(T_wake / W_diag(k))`: 20 at `k` = 1, 2 and 10 at `k` = 4 for 1280 wake ticks. This counts refutations, not hypotheses, so it holds for multi-tap cones, two-source motifs and repeated sprouts. An entry holds every tick of the refuting test (matches and misses), its `W_obs(k)` input context, and the `deepening_max_lag + 1` ticks after the last probe. A law `H'` is excluded if and only if the `DR #69.4` law refutes it on one stored entry (own passive counts and `s(H')`, `j` = the entry's index), or it has the refuted cone's signature; signature and `L(H')` ignore `Split` (`DR #70.17`). Where it predicts the same as the refuted law `H_j` on an entry, the price is `min(L(H'), L(H_j))` (`DR #70.21`), so an entry also holds the refuted law. Binds every committed edit, removals included (`DR #70.21`); every tick on which any tap up to `deepening_max_lag` could read an overridden sample is excluded from passive `FactBuffer` and S-B statistics. | `counterexamples_stored`, `counterexample_buffer_evictions` (Rule-5 binding; must be 0, any eviction is a defect), `counterexample_rejections`, `removal_gate_unpaid` (Rule-5 binding; nonzero returns to Level 2) | Empty (`0` entries) on passive runs; bit-identical on `golden_traces`. |
| **Spurious-lock trigger under noise (`DR #70.9`, `70.13`)** | Derived (`DR #69.2`), provisional until the 69.3 replay | One trigger for every arm, comparing the port's prediction with the observed `y`; masked ticks are skipped (69.1). Over scored ticks since the last evidence reset, `S_t = max over starts s <= t of sum_{i=s..t} [log2 p_H(y_i) - log2 2^-k]`, with `p_H` the `q_hat` form with counts started at `s`: `(M + 1/2)/(n + 2^k/2)` on the predicted symbol, remaining mass uniform on the others. Lock when `S_t >= h*(k)` and `growth_criterion_met == false` on the current `W_diag(k)` window for every lag band the learner itself searches. `h*(k) = k*W + sum_{i=0..W-1} log2((i + 1/2)/(i + 2^k/2))`, `W = W_diag(k)`; compute it, do not store the decimals. Reset only on a refutation at the port. `P(lock by T) <= T * 2^-h*` if the target is uniform given the past; no such bound for a non-uniform target. Replay decision rule and fallback: 69.3. `k = 4`, `q = 0.025` stays non-gating until then (`DR #70.9`). | `lock_evidence_bits`, `lock_blocked_by_growth_guard` | Inactive when `ActionMode::Disabled`. |
| **Sequential refutation & corroboration law (`UMQ-M6-3`)** | Derived (`DR #69.4`) | Tests the claim that intervention does not lower the match rate of `H`, from match counts `(M_p, N_p)` on passive ticks and `(M_d, N_d)` on do-ticks since the test of `H` began (`H` and `L(H)` bypass `Split`, `DR #70.20`): `Lambda = KT(M_p, N_p) + KT(M_d, N_d) - max_{theta_d >= theta_p} log2[Bern(M_p, N_p; theta_p) Bern(M_d, N_d; theta_d)]`. Refute when `Lambda >= L(H) + log2(j(j + 1))`, `j` the index of the test on this port in this episode; all tests on one port in one episode together have `P(false refutation) <= 2^-L_min`. Corroborate when the same `Lambda`, with `M_d` replaced by `N_d - M_d`, reaches the same threshold, counting only do-ticks where `H` predicts a change from its value at the predicted natural input. Counted ticks are at least `s(H)` apart, `s(H)` = 1 + the largest lag between two reads of the same channel by `H`; a cone with no finite `s` is not tested and counts as a failure. No calibration of `q_hat` is assumed. A bare `log-BF > 0` trigger is forbidden because it has no error control under optional stopping. One law serves `C1`/`C2`/`C4`; `excise_port_comparator` and cone prune are its actuators, and `ComparatorWakeWindow` thresholds are not on the refutation path. | `interventional_refutations`, `interventional_corroborations`, `ticks_to_refutation`, `refutation_evidence_bits`, `refutation_test_index`, `refutation_span_unbounded` | Inactive when `ActionMode::Disabled`. |
| **`ActionSelectionMode` (`G6.3b` ablation)** | Experimental config (`EpistemicGuided` default) | Optional `RandomExploratory` comparator matching action budget with uniform random `(channel, value)` interventions to isolate sensitivity/comparator-guided query efficiency. | `g63b_*` paired ablation metrics | Default `EpistemicGuided`; inactive outside `G6.3b` ablation cells. |
| **Global M6 owner-scoped seed registry** | Pre-registered ([§2.8](foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)) | Global Phase 0b reservations in [`src/stats.rs`](../src/stats.rs) for `5_000..=5_199`, `5_200..=5_399`, and globally blocked `60_400..=60_499`, with immediate post-consumption sealing (`20_800..=20_899` and `60_400..=60_499`: sealed in `HOLDOUT_BANKS`). | CLI refusal telemetry & `tests/m6_seed_guard.rs` | Additive in [`src/stats.rs`](../src/stats.rs). |

### 2.1 Binding Dispositions (Rule 5, `DR #58`; required before `S4`)

Populate from `bindings_requiring_disposition` in `check_retained_baselines.py --require-clean` and M6 exploratory/dev/conf `--binding-trace` (`scripts/binding_attribution.py`). Incomplete table blocks `S4`:

| Suite / bank | Counter | Total | Attribution (task × port × arm; solved/unsolved) | Disposition | Rationale or Derived Scaling Law owner + milestone |
| :--- | :--- | ---: | :--- | :---: | :--- |
| Post-M5 baseline (`8cb70f6`, [`retained_baselines_pre_m6_refactor.json`](evidence/m5/retained_baselines_pre_m6_refactor.json)) | `ring_period_bound` | `1,689` (`m5`) / `45` (`m2a`–`m4c`) | Carried over from `DR #67`/`#68` (`T2_MultiView:k4` char & noisy ring search) | **(b), scoped to Charter v4; owner Chief Scientist, M7 pre-registration (`DR #69.7`)** | Open M5 `(b)` obligation (`max_ring_period = 6`); re-scoped by `DR #69.7`. |
| `explore-m6` (`5_000..=5_199`) | `lag_horizon_bound` | 2786 | `C4` only, every arm and cell; fires only if nothing sprouted. `I` recovered in 20 of 186 units with it, 248 of 714 without: an association, not a cause | **(a), `DR #70.24`(1)** | Limit 12 kept: true `C4` lags are at most 6. `DR #71` may not cite it as the reason for low `C4` recovery. |
| same | `ring_period_bound` | 2 | `C4` `k4` Noisy, `I` and `X-U`; both units recovered | **(b), `DR #69.7`** | Owner Chief Scientist, M7. |
| same, promotion units | `gate_rejected_unpaid` | 33 | `C1`, `I`, `S-B`; 14 units. 32 at `k2` Clean, from 13 seeds: not independent cases | **(a), `DR #70.24`(2)** | Safe direction: an unpaid promotion is refused. Cause not established. Before a later milestone relies on promotion with entries stored, the gate's replay price joins the reserve (Chief Scientist, M7). |
| same, promotion units | `consolidation_budget_exhausted` | 2818 | `I` 1132, twin 1686; `C1` and `C2`, both schedules. It binds without any action (`C2` `k1` Clean twin: 300 in 100 units) | **(a), `DR #70.24`(4)** | Work cut by the equal-compute cap; raising it would break equal compute. Outside the amended `G6.1` zero clause (plan §4.1). |
| same | `action_query_budget_exhausted` | 796932 / 522290 | `I` and `I-Rand`; not `C4` | **(a), 71.13** | The limit is the equal-compute cap. Planner cost: open question for M7 (Chief Scientist). |
| same | `lock_guard_short_buffer`; `lock_blocked_by_growth_guard`; `refutation_cones_lost` | [census](evidence/m6/phase4_active_census.md#binding-counters-summed-over-all-arms) | `I` and `I-Rand` only; other arms not tabulated | **(a), 71.13** | The guards only withhold a lock: this protects against wrongful probes but can cost power. A lost cone gives no verdict (70.20). |
| same | every other counter that binds, [listed](evidence/m6/phase4_active_census.md#binding-counters-summed-over-all-arms) | - | All arms | **(a), 71.13** | Derived reserve cap, search bounds, equal-compute caps, or plain observations. No paired relaxation was run in M6. |
| `verify-m6` (`dev` + `conf` + `holdout`) | `lag_horizon_bound` | dev runs 0 / 88; conf 0 | `C1` `k4` only, all regimes, 55 cases | **(a) confirmed by Level 2, 2026-12-25** (71.24) | 8 events, each repeated in 11 arms, on seeds 5331, 5349, 5359. `C1` has no true law beyond lag 12; limit 12 kept, no learner change. Trigger not established (`scratchpad/m6/triage_lag_horizon.md`, uncommitted): open question for M7. A nonzero holdout count is reported and is not a failure. |
| same, promotion units | `gate_rejected_unpaid` | dev runs 28 / 35; conf 35 | `I` only, all in solved units; conf: 34 of 35 at `C1` `k2` Clean, `S-B` | **(a) confirmed by Level 2, 2026-12-25** (71.24) | An unpaid promotion is refused; no learner or limit change. Cause not established. Precedent `DR #70.24`(2); replay price is M7. |
| same, promotion units | `consolidation_budget_exhausted` | dev runs 3089 / 2972; conf 3016 | conf, units where it binds / all units: twin 180/919 solved, 566/2681 unsolved; `I` 562/3132, 8/468 | **(a) confirmed by Level 2, 2026-12-25** (71.24) | Equal-compute cap; no learner or limit change. Precedent `DR #70.24`(4). With consolidation off, any nonzero count fails `G6.1`. |
| same | the other 11 counters nonzero in the confirmation | [dev runs](archive/decision_records_m6.md#dr-71-7123-results); [conf](archive/decision_records_m6.md#dr-71-7122-results) | Per counter: `scratchpad/m6/handover_71_24_senior.md` (uncommitted) | **(a) confirmed by Level 2, 2026-12-25** (71.24) | Caps, search bounds or observations; no learner or limit change. Counts seen first; no paired relaxation run in M6. Two cautions: `action_query_budget_exhausted` goes with not recovering, also in gated cells (conf `I`: nonzero in 425 of 2315 solved and 283 of 385 unsolved units); so every solve rate is a rate at this compute cap. The cause of `refutation_cones_lost` in `C3` `k1` Clean `I` is unknown (100 in every run: one event repeated; a test was completed in every development unit). |
| same | `ring_period_bound` | dev runs 1 / 0; conf 0 | One event, not attributed | **(b) confirmed by Level 2, 2026-12-25** (71.24) | Precedent `DR #69.7`; owner Chief Scientist, M7. |

The confirmed `verify-m6` rows cover the development runs and the confirmation. Holdout counts are added at `S4`; a counter not listed here returns to Level 2.

---

## 3. Phase 0: Pre-M6 Hygiene & Global Seed Protection

**Objective:** Land two lightweight preconditions before any M6 research code: **(1) restore 100% green doc-link & archive hygiene after `R0`–`R4`**, and **(2) register global, owner-scoped M6 seed protection from Phase 0b**.

### 3.1 Phase 0a — Docs & Archive Hygiene (**Complete**: `9802862`, `d758160`; `check_doc_links.py` green)

Log: [archived phase logs](archive/milestone_6_phase_logs.md).

### 3.2 Phase 0b — Global Owner-Scoped M6 Seed Protection (`src/stats.rs`)

**Complete.** Tasks and ruling log: [archived phase logs](archive/milestone_6_phase_logs.md).

---

## 4. Phase-by-Phase Deliverables, Runnable Tooling & Executable Allowlists

**Executable allowlist rule:** Phase allowlists define intentional scope and include dependent compile sites, CLI entry points, suite selectors, and validation tests. Keep every new or modified Rust file strictly `<= 1,400` lines ([`docs/size_budgets.json`](size_budgets.json)) by splitting into cohesive `500–1,200`-line submodules with sibling `tests.rs` files.

**One commit per phase.** Each phase passes focused tests, `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and Turn-1 Test-First diff-first verifier review before advancing.

| Phase | Scope, Runnable Tooling & Deliverables | Role / Effort | Executable File Allowlist | Exit Gate & Golden-Trace Rule |
| :---: | :--- | :---: | :--- | :--- |
| **0a-2** | **Complete:** 0a `9802862`, `d758160`; 0b; 1 (`DR #70`); 2 verified PASS at `4e8c428` (§4.2). Scope, allowlists and gates: [archived rows](archive/milestone_6_phase_logs.md). | - | - | Met. |
| **3** | **Complete:** `C1`-`C3` at `1af342e`, `C4` at `2549067`, both verified PASS (§4.3). Scope, allowlist and gates: [archived row](archive/milestone_6_phase_logs.md). `C4` unit refutation uses a planted cone: a mechanism test only. | - | - | Met. |
| **4** | **Full M6 Exploratory Census (`5_000..=5_199`), `G6.3b` Ablation & Binding Attribution, in two stages (`DR #70.19`): 4a = `C1`-`C3` on `0..=19`, then `5_000..=5_099`; 4b = `C4` and the promotion-safety units (`DR #70.18`) on `5_100..=5_199`, after the `C4` code lands. Status: closed 2026-12-24, verifier PASS at `bd96b62` (§6.1); runs done at `3034fbe`, rerun at `9d6123a` (§4.4, §4.5), bindings ruled in `DR #70.24`.** Run `arkhe explore-m6` on `0..=19` (`t_20 <= 30 min`) and `5_000..=5_199` (`/tmp/`) comparing `P-W`, `P-S` (`S-A` twin & `S-B`), `X` (exogenous schedule set; `X*` = best), `I` (`EpistemicGuided`), and `I-Rand` (`RandomExploratory`) across `C1`–`C4` ($k \in \{1, 2, 4\}$, `Clean` & `Noisy`) with `--binding-trace`; run `binding_attribution.py`; record measured exploratory feasibility & decomposition tables in `milestone_6_plan.md` §2.2, with separate columns for refutation (zero sensitivity to `A`) and re-learning (causal KT) (`DR #70.14`). Non-blocking `X-dB` diagnostic: a per-seed cyclic rotation and symbol relabelling of the same sequence (`DR #70.11`), with `k = 4` reported by `P` (`DR #70.1`). | `implementer` (`high`) | `src/harness/{action_tasks,action_runner,m6_explore}.rs`, `docs/{milestone_6_plan,milestone_6_execution}.md`; stage 4a adds the counter, CLI, test and script files listed in its brief (Level 1) | `golden_traces` bit-identical; `t_20 <= 30 min` for 4a plus 4b; `0` `SproutBlockedMaxNodes`; conservation `<= 1e-11`; `raw_ratio_i <= 1.0`; feasibility tables recorded. *(Escalate on §5 kill/revisit trigger.)* |
| **5** | **(`G6.1`-`G6.4` locked, `DR #71` closed 2026-12-24, 71.17; `G6.5` is in `M6b`, 71.11. `M6_HOLDOUT` registry opening still to do; it grants no run.) Pre-Registration Gate Lock (`G6.1`–`G6.4`), Exact Power Table & Strict `M6_HOLDOUT` Opening (`DR #71`):** Escalate `<= 3 KB` feasibility & exact power packet from `5_000..=5_199` to Chief Scientist (`S2`); lock `P_target`, `PairedEffectTest` margins, machine-enforced Option D tail bounds, honest Rule-11 characterization boundaries, and preliminary §2.1 binding dispositions; update `milestone_6_plan.md`, `milestone_6_execution.md`, & `parameter_inventory.md`; open `M6_HOLDOUT` (`60_400..=60_499`, `allow_with_flag: true` strictly for `verify-m6 --holdout`) in `src/stats.rs` + `tests/m6_seed_guard.rs`; record `DR #71`. | `chief-scientist` (`S2`) + `implementer` (`high`) | `src/{stats,stats_tests}.rs`, `tests/m6_seed_guard.rs`, `docs/{milestone_6_plan,milestone_6_execution,parameter_inventory,decision_records}.md` | `golden_traces` bit-identical; `m6_seed_guard` & `stats` tests pass; exact power table (`> 99%` on all primary gated cells) & `DR #71` committed before Phase 6. |
| **6** | **Registered `verify-m6`, Dev (`5_200..=5_399`), Confirmation (`20_800..=20_899`), Immediate Confirmation Seal & Pre-`S3`:** Add thin, modular `src/verify_m6/{mod,registry,controls,eval,gates,paired_audit,witness,tests}.rs` (reusing `action_runner.rs` & `stats_paired.rs`; each file `<= 1,400L`), with the `DR #70.24` clauses of `G6.1` and the "exercised" label tested in code; wire `verify-m6` (`src/lib.rs`, `tests/cli.rs`, `scripts/inspect_verify_json.py` + tests); run clean `0..=19`, dev `5_200..=5_399`, and untouched confirmation `20_800..=20_899` (`/tmp/`); **immediately seal `20_800..=20_899` (`allow_with_flag: false` in `HOLDOUT_BANKS`) after confirmation runs—pass or fail**; run `binding_attribution.py` & `check_retained_baselines.py --require-clean`; request `S3`. | `implementer` (`high`) | `src/verify_m6/*`, `src/{lib,stats,stats_tests}.rs`, `tests/{cli,m6_seed_guard}.rs`, `scripts/{inspect_verify_json,test_inspect_verify_json}.py`, `docs/{milestone_6_plan,milestone_6_execution}.md` | `verify-m6` passes `G6.1`, `G6.2a`, `G6.3a`, `G6.3b`, `G6.4` (`M6a`, no `C4`) (`StratifiedGateAudit` + `PairedEffectTest`) on dev & conf (`excluded_cases == 0`, finite enforced tails); `20_800..=20_899` sealed immediately; `check_retained_baselines.py --require-clean` passes `m2a`–`m5` + `golden_traces`. |
| **7** | **Holdout (`60_400..=60_499`), Immediate Seal, Tooling Closeout & `S4` (`DR #72`):** *(After Chief Scientist `S3`)* Execute single-shot holdout once $\to$ `docs/evidence/m6/verify_m6_holdout_60400_60499.json` (form: §1), with `--binding-trace` and without `--witness-out`. The causal witness `docs/evidence/m6/reusable_axiom_m6_causal_witness.json` comes later from a development range, labelled "development seeds, not holdout evidence"; the `S4` request asks for that run. The holdout seal is audited on a branch before the run and merged once it ends; **7a (immediate post-holdout, pass or fail):** seal `60_400..=60_499` & retired `5_000..=5_199` (`allow_with_flag: false`), delete `explore-m6` (`src/harness/m6_explore.rs`, `Commands::ExploreM6`), wire `"m6"` into `scripts/check_retained_baselines.py`, `scripts/baseline_checks/*`, `scripts/test_check_retained_baselines.py`, `scripts/inspect_verify_json.py`, and `docs/retained_baselines.json`, complete §2.1 binding dispositions; **7b:** run `check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m6/retained_baselines_closeout.json`, write `docs/evidence/m6/phase7_holdout_attainment.md`, update `milestone_invariants.md`, `research_record.md`, `milestone_6_plan.md`, `milestone_6_execution.md`, & Charter §7 (`M0`–`M6` complete, opening Charter v4), obtain `S4` (`DR #72`). | `implementer` (`high`) + `chief-scientist` (`S3`/`S4`) | `src/{lib,stats,stats_tests}.rs`, `src/harness/{mod,m6_explore}.rs`, `tests/{cli,m6_seed_guard,m6_action_refutation}.rs`, `scripts/{check_retained_baselines,test_check_retained_baselines,inspect_verify_json,test_inspect_verify_json}.py`, `scripts/baseline_checks/*`, `docs/retained_baselines.json`, `docs/evidence/m6/*`, `docs/{milestone_6_plan,milestone_6_execution,milestone_invariants,research_record,foundational_research_charter_v3,decision_records}.md` | Holdout passes `G6.1`, `G6.2a`, `G6.3a`, `G6.3b`, `G6.4` (`M6a`) (`excluded_cases == 0`); `60_400..=60_499` sealed immediately; `check_retained_baselines.py --self-test` & `--require-clean --rebuild` pass `m2a`–`m6` + `golden_traces`; §2.1 complete; doc/size/lint green. |

Row 6 allowlist addition (closeout ruling, section 2): the telemetry commit also changes `src/harness/{action_runner,m6_active,m6_eval,m6_exclusion}.rs`,
`src/structural/{sleep,interventions}.rs`, `src/structural/learner/wake.rs` (audit hook for masked reward only) and tests in `src/structural/action/state.rs`.

Row 6, `verify-m6` command (commit 3): `src/verify_m6/` is wired as `arkhe verify-m6` (`--binding-trace`, `--witness-out`, `--output`). Level 1 choices are printed in the report's
`configuration`. The unpaid-live check of `G6.1` reads the learner's append-only promotion archive; an install that skips the apply branch and nets to zero call sites is not seen
(no such caller exists in M6).

### 4.1 Phase 1a log (harness built; census not run)

Log: [archived phase logs](archive/milestone_6_phase_logs.md).

### 4.2 Phase 2 closure (2026-12-23)

**PASS at `4e8c428`:** [archived log](archive/milestone_6_phase_logs.md).

- **For `DR #71`:** `X` arms stay unmasked (plan §2.2(1)), so `I` and `X` also differ by masking.
- **Standing rule (`S2`):** golden-rule text may be described or tightened with the Edit tool; loosening it needs a Level-2 ruling.

### 4.3 Phase 3 status and rulings (Level 1, 2026-12-23)

**Status: closed; all Phase 3 code is on `main` and verified.** Superseded status text:
[archive](archive/milestone_6_phase_logs.md). Uncommitted evidence for both verdicts: `scratchpad/m6/phase4b_verify/`.

- **Promotion safety `37817cf` and `C4` code `29baf89`, `2549067`: verifier PASS** ([verdicts](archive/milestone_6_phase_logs.md)).
- **Natural `C4` refutations: rare, but not zero.** 0 on `0..=19`; on `5_100..=5_199`, refutations / tests, summed over `k` only: `I` Clean 3 / 200, 0.01 2 / 147, 0.025
  0 / 117; `I-Rand` Clean 4 / 218, 0.01 3 / 169, 0.025 0 / 133. All refutations are at `k2` on seeds 5113 and 5163. This corrects the earlier "about 0 expected". The refuted laws were not inspected in that run; §4.4 has their later replay.
- **`C4` unit refutation (Level 1, 2026-12-24): no law change.** The gate's `C4` test plants a wrong-lag cone, `s(t) + q(t-1)`, and tests the mechanism only.

Rule 5 triage before Phase 4 and the closed `Split` loophole (`DR #70.17`): [archive](archive/milestone_6_phase_logs.md).

### 4.4 Stage 4a: rerun done at `3034fbe` (`DR #70.22`)

The hard checks that were run passed; they did not test the `G6.1` zero clause (§4.5). Old and new `I` / `I-Rand` contrast side by side, definitions and all counts: [census tables](evidence/m6/phase4_active_census.md). The first census (`1eff613`) stays superseded
([archive](archive/milestone_6_phase_logs.md)).

- **`I` beats the twin in every Clean `C1` and `C2` cell** (true law recovered in 74-100 seeds against 0-13), so plan §5(2) is not triggered. On `C2` `k4` 0.025 it does not (50 / 52).
- **Contrast, new against old:** unchanged in every `k4` and `C3` cell. `I-Rand` refutes more on `C1` `k1` (60 to 68, 32 to 41, 30 to 43), and there on Clean it
  recovers more than `I` (78 / 74).
- A learner change prompted by these rates, not by a failed hard check, returns to Level 2.

**`DR #71` part 2 rerun at `9d6123a`** ([rulings](decision_records.md#dr-71-part-1); [tables](evidence/m6/phase4_active_census.md); [earlier items](archive/milestone_6_phase_logs.md)).
Exploratory; it gates nothing. All hard checks passed, and the learner records are unchanged. Level 1 decisions:

- **`C4` refutations: Level 1, accepted, no ruling needed.** All 12 (`I` 5, `I-Rand` 7; two seeds) are correct under 71.1: each law fits every passive tick and at most 76
  of 255 under queries. 71.1 sends only wrongful ones to Level 2. "Expect about 0" was a Level 1 forecast, not a gate.
- **Eligibility: new counts accepted, old ones superseded (71.2).** 7 seed-cells lost on each of `C2` and `C3` (`5_000..=5_099`), 14 on `C2` (`5_100..=5_199`), none gained. In each, `I`
  could probe before the twin's lock. The change removes successes of `I`, so it does not favour the hypothesis.
- **Removal gate: exercised in each step, on few edits.** Judged `I` / `I-Rand`: 2 / 3, 9 / 9, 7 / 11; unpaid 0. Not evidence of its power, which rests on the tests of §4.5.
- **Wrongful refutations: 0 among scored laws.** Off port 2 on `C3`, correct / unscorable: `I` 20 / 2 at 0.01, 21 / 3 at 0.025; `I-Rand` 1 / 0 at 0.025. On `C1` Clean, `I` also has 37 and 43 unscorable ones (4a, `5_100..=5_199`), on `A`'s own port.
- **Passive loss on `C1` `k1` Clean, recounted (71.5):** `I` worse in 21 and 15 seeds, still above `pi_max` 0.10. By seed these are exactly the refuted-but-not-re-learned
  ones: an association, not a tested cause. By the power rule it is characterisation (71.8).

### 4.5 Stage 4b: steps A and B done at `3034fbe`

Full text: [archived §4.5](archive/milestone_6_phase_logs.md#execution-45-and-6-before-the-confirmation-run-was-recorded-moved-2026-12-25). Still in force:

- **Exact `G6.2` clauses on `I` and `I-Rand`: 0 violations in all three steps.** This means no law *excluded by the rule* returned, not that no false variant was admitted.
  The census never showed the gate stopping an excluded promotion; that rests on the fixtures of `DR #70.18`(1).
- **`C4`:** `I` recovers less often than `I-Rand` in 6 of 9 cells, as often in 1, more often in 2; no advantage of guided queries shows here.
- **Promotion half: exercised in few cells (`DR #70.24`(3)).** Every other cell is "not exercised", not a pass.
- **`G6.1` zero clause (`DR #70.24`(4)):** the promotion units did not meet it as then written; it was narrowed after the counts were seen.
- **Failed check on record: `440e595` (replay `7be3a70`),** law 2, too little power at 40 ticks. Never amend, squash or drop it; keep branch `m6-phase4b-removal-fix`.
  The replacement power check (`70.23`) passes, but its length was chosen after the failure: it is not blind.

---

## 5. Harness-Neutral Execution, Context & Verification Playbook

M6 execution follows the vendor-neutral rules in [`docs/instructions/repo-common.md`](instructions/repo-common.md), the [scientific rules](instructions/scientific-integrity.md), and [`docs/instructions/roles/README.md`](instructions/roles/README.md). **Concrete orchestration, spawning, workspace isolation, and quota mechanics are deferred to the active harness document**—never hardcoded here:

- **Antigravity CLI sessions:** Follow [`docs/instructions/harness/antigravity.md`](instructions/harness/antigravity.md) (mechanical `@coordinator`, respawnable Level-1 `@senior-scientist`, on-demand Level-2 `@chief-scientist`, `@monitor` watchdog sidecar, `swarm_merge.py`, `phase_ledger.py` / `phase_hygiene.py`, `W8` pre-emptive quota pauses, and `W9` context resets).
- **VS Code GitHub Copilot sessions:** Follow [`docs/instructions/harness/copilot.md`](instructions/harness/copilot.md) (fresh role subagents, file-disjoint parallel tracks, and coordinator self-enforcement of integrity guards).
- **Solo sessions:** Apply the [Worker Contract](instructions/roles/implementation-worker.md#worker-contract) directly and escalate Level-1 / Level-2 decisions to the User.

### Universal Execution & Token-Hygiene Rules (All Harnesses)

1. **Clean startup & CodeGraph indexing:** Start from a clean tree, refresh the index (`codegraph index /workspaces/arkhe`) before Phase 0b and after every symbol-changing phase commit, and navigate with `codegraph_explore` (3–4 file cap) or `codegraph node -f <file> --symbols-only` before reading source files.
2. **Session sizing & Test-First long-command gate:** Session targets, ceilings and long-command rules are in the [token-efficiency strategy](instructions/design/token-efficiency-strategy.md) (§5 sizes per model and role, §4 long commands); no sizes are repeated here. Commit clean code, then run slow sweeps (`explore-m6`, `verify-m6`, `check_retained_baselines.py`) on **Turn 1** of a fresh verifier or runner, before it reads source files.
3. **Scoped context hygiene:** Obey Phase Executable File Allowlists (§4); avoid reading cold archives (`docs/archive/*`) or unrelated verifiers (`src/verify_m{2a,2b,3,4a,4b,4c,5}/`); read bounded slices (`<= 40` lines) in wide docs (`Charter`, `research_record.md`, `parameter_inventory.md`); inspect JSON reports and traces deterministically via `python3 scripts/inspect_verify_json.py <path.json> [--failed-gates] [--tails]` and `python3 scripts/binding_attribution.py`.
4. **Foreground sweeps & shared trajectory hoisting:** Build `target/release/arkhe` once per commit; run finite builds, tests, and sweeps as single foreground commands with generous hang guards chained with deterministic post-processing (zero polling); hoist shared passive `P-W`/`P-S` trajectories inside `src/harness/action_runner.rs`; write all non-canonical JSON/trace intermediates to `/tmp/`.
5. **Fresh diff-first verification per phase:** After each phase commit lands, run a fresh [`verifier`](instructions/roles/verifier.md) (`medium` effort) on `git diff <base>..HEAD` plus `cargo test --locked`, `cargo test --locked --test golden_traces`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo fmt --check`, `python3 scripts/check_doc_links.py`, and `python3 scripts/check_size_budgets.py` before opening the next phase.
6. **Concise handoffs & escalations:** Keep briefs, status updates, and Chief Scientist packets `<= 3 KB` with concrete evidence citations (`file:line`, commit SHA, JSON paths, deterministic CLI outputs).

## 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-25, code base `21e4e3b`, `F` = `283ac86`. **Phases 0a-5 are closed. Phase 6 is open. Level 2 allowed one `M6a` holdout run ([DR #71, part 5](decision_records.md#dr-71-part-5)), only after the release items in section 5 of the run brief are on file. Next: §6.3.**

### 6.1 Status

Files are in `scratchpad/m6/`. Ruling, which governs: `chief_verify_m6_holdout_ruling.md`. Run brief: `brief_verify_m6_holdout_FINAL.md`.

- **Condition 1: met.** The step 1 pass on `283ac86` stands (`handback_m6-63-step1.md`, `retained_strict_283ac86.json`); two devcontainer files are accepted by name. Conditions 2-6: met.
- **`m6-final-commit-verify`: closed, nothing owed.** Do not redispatch.
- **Compiler: `1.100.1`.** The container's `stable` is now `1.101.0`, which no pass covers. If `1.100.1` fails: Level 2, never `stable`.
- **Outcome counts:** the table in the [holdout request](evidence/m6/holdout_request.md), section 4, supersedes the readiness ruling's section 8 counts (182, 165, 173 and range 5 to 28). Its `P-S(S-A)` column is a Level 1 count.
- **Confirmation, `20_800..=20_899`: passed**; sealed. No rerun, no diagnosis on its seeds.
- **`M6b` (`C4`, `G6.5`): not started**; needs its own plan and banks (71.11). Open for `S4`.
- **Archive** (`handback_s3-m6-archive-ruling.md`): after J, commit both JSON files on `m6-holdout-archive`, cut from `main` after the seal merge. `main`: Markdown only; JSON needs the user's OK after J.
- Keep branch `m6-phase4b-removal-fix` (§4.5). Earlier checkpoint: [archive](archive/milestone_6_checkpoint_before_holdout_ruling.md).

### 6.2 Standing rules

- **On `main`:** only Markdown under `docs/` may change; once the seal branch is cut, nothing until the seal merges.
- **State with every result:** in `C2` and `C3` Clean, `k1` and `k2`, 100/100 is not 100 independent cases (one outcome in all 200 development seeds).
- **Wording:** also the limits of 71.24 and 71.19; never that `G6.2` or `G6.2b` passed; never H10 under noise. Never pool the runs; tune nothing to seen rates.

### 6.3 Next dispatch

1. Commit the docs edits.
2. Coordinator installs `1.100.1` (command: run brief, section 5). No container rebuild until the run ends.
3. Briefs written: `brief_m6_seal_worker.md` (sha256 `e7a29d92bc425e28d98728f4921560f1af4456d1a37f096f782754ced20742af`), `brief_verify_m6_seal_audit.md` (`2178b96b200f5fc2505b166a4c2fa18a0978e571124f0be8e3170ac1b221af1a`). Order: seal commit on `m6-seal-holdout` (`closeout`, then clear); A audits; R once; seal merge (`closeout`, then clear); J; Level 2 `S4`.
4. A audits the seal diff, the run brief and the environment.
5. R runs once, `closeout` inactive. Any start spends the bank.
6. Seal merge (`closeout`), before J.
7. J judges the saved files.
8. Level 2, for `S4`. A pass is not `S4`.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.`
