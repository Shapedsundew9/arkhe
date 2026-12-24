# Milestone M6: Verification Governance, Parameter Inventory & Phased Execution Plan

**Date:** 2026-12-18  
**Status:** `Signed 2026-12-23 by the Chief Scientist, delegated by the User (companion to milestone_6_plan.md, §6)`  
**Scientific Pre-Registration:** [Milestone M6 Scientific Pre-Registration](milestone_6_plan.md) (hypotheses `H10`, §2 interventional design & exploratory measurements, §3 comparison contract, §4 gates & statistical policy, §5 kill criteria, §6 attainment record)  
**Role & Harness Standards:** [Repo Guidelines](instructions/repo-common.md), [Scientific Integrity Rules](instructions/scientific-integrity.md), [Roles Index](instructions/roles/README.md), [Coordinator](instructions/roles/coordinator.md), [Senior Scientist](instructions/roles/senior-scientist.md), [Chief Scientist](instructions/roles/chief-scientist.md), [Implementation Worker](instructions/roles/implementation-worker.md), [Verifier](instructions/roles/verifier.md), [Antigravity Harness](instructions/harness/antigravity.md), [Copilot Harness](instructions/harness/copilot.md)

---

## 1. Verification Protocol & Global Owner-Scoped Seed Ledger

All M6 seed reservations are registered **globally in [`src/stats.rs`](../src/stats.rs) starting in Phase 0b**—never deferred to Phase 5 or limited to an M6-only helper—so no historical verifier (`verify-m2a..verify-m5`), historical explorer (`census-m4b`, `explore-m4a`), or study runner (`check_study_seed_range`) can touch them:

- **Fast dev smoke (non-confirmatory):** `0..=19` (`1 × 20`; `t_20` projects `<= 30 min`). Output in `/tmp/`.
- **M6 exploratory (`Phases 1 & 4`):** `5_000..=5_199` (`10 × 20`: `5_000..=5_099` Phase 1 fail-early feasibility census (`F1`–`F4`: `P-W`, `P-S`, exogenous schedule control `X`: `X-U`/`X-O`/`X-dB`) and Phase 4 `C1`–`C3` interventional census + `I-Rand` ablation; `5_100..=5_199` `C4` $L^*$ query transducer & promotion-safety census). Centrally owner-scoped to `explore-m6` only from Phase 0b; blocked for every other suite/study. Output in `/tmp/`.
- **M6 locked dev (`Phase 6` & future retained baseline):** `5_200..=5_399` (`10 × 20`). Centrally owner-scoped to `verify-m6` (non-holdout) from Phase 0b; blocked for `explore-m6` and every other suite/study. Output in `/tmp/`.
- **M6 confirmation (`5 × 20`, `S3` precondition):** `20_800..=20_899`. Centrally owner-scoped to `verify-m6` (non-holdout) from Phase 0b; **sealed unconditionally (`allow_with_flag: false` in `HOLDOUT_BANKS`) immediately after its Phase 6 run—including if confirmation fails—never deferred to Phase 7.** Output in `/tmp/`.
- **M6 single-shot holdout (`5 × 20`, `S4` precondition):** `60_400..=60_499` (strictly disjoint from all closed/reserved M1–M5 ranges: `3_400..=3_519`, `4_000..=4_399`, `10_000..=10_019`, `20_000..=20_079`, `20_100..=20_799`, `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, and `60_000..=60_399`). **Registered in `HOLDOUT_BANKS` with `allow_with_flag: false` globally from Phase 0b**; opened strictly for `verify-m6 --holdout` in Phase 5 (`DR #71`); run **once** after `S3`; archived at `docs/evidence/m6/verify_m6_holdout_60400_60499.json`; and **sealed unconditionally (`allow_with_flag: false`) immediately after execution—pass or fail.**
- **Immediate unconditional closure schedule:**
  - Phase 0b: register globally blocked `60_400..=60_499` (`allow_with_flag: false`) in `HOLDOUT_BANKS`, remove stale `explore-m5`/`verify-m5` holdout-allow branches from `src/stats.rs`, and register owner-scoped `5_000..=5_199`, `5_200..=5_399`, `20_800..=20_899` in `RESERVED_SEED_RANGES`.
  - Phase 6 (immediately post-confirmation, pass or fail): seal `20_800..=20_899` (`allow_with_flag: false`).
  - Phase 7a (immediately post-holdout, pass or fail): seal `60_400..=60_499` (`allow_with_flag: false`) and retire `5_000..=5_199` when `explore-m6` is deleted.

| Check | Command | Required Outcome | Clean-Tree JSON Evidence |
| :--- | :--- | :--- | :--- |
| Retained baselines (`S3`) | `python3 scripts/check_retained_baselines.py --require-clean` | `all_passed: true`, `git_dirty: false`, `golden_traces` `1/1`, `m2a`–`m5` `38/38`, `excluded_cases == 0` | `<Phase 6 /tmp/ JSON>` |
| 100-seed confirmation (`S3`) | `target/release/arkhe verify-m6 --banks 5 --seed-offset 20800 --seeds 20 --binding-trace /tmp/m6_conf.jsonl --output /tmp/m6_conf.json` | `G6.1`–`G6.5` pass Clean & Noisy (`StratifiedGateAudit` + `PairedEffectTest`), `excluded_cases == 0`, finite enforced tails; **seal `20_800..=20_899` immediately after** | `<Phase 6 /tmp/ JSON>` |
| 100-seed holdout (`S4`) | `target/release/arkhe verify-m6 --banks 5 --seed-offset 60400 --seeds 20 --holdout --witness-out docs/evidence/m6/reusable_axiom_m6_causal_witness.json --output docs/evidence/m6/verify_m6_holdout_60400_60499.json` | `G6.1`–`G6.5` pass Clean & Noisy, `excluded_cases == 0`, finite enforced tails; **seal `60_400..=60_499` immediately after** | `docs/evidence/m6/verify_m6_holdout_60400_60499.json` |
| Post-seal closeout (`m2a`–`m6`) | `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m6/retained_baselines_closeout.json` | All `8` suites (`m2a`–`m6`) + `golden_traces` pass on sealed clean tree | `docs/evidence/m6/retained_baselines_closeout.json` |

---

## 2. Parameter Inventory Changes & Binding Dispositions

Every new or evolved constant enters [`docs/parameter_inventory.md`](parameter_inventory.md) with zero magic numbers (Rule 2):

| Item | Class | Derived Basis (Zero Magic Numbers) | Telemetry | Backward Reduction / Rule-4 Plan |
| :--- | :--- | :--- | :--- | :--- |
| **`max_ring_period` (`UMQ-M6-0`, carried from `DR #68`)** | Carried-over Rule-5 `(b)` obligation | Keep 6 (`DR #69.7`). Disposition (b): owner Chief Scientist, at the first Charter v4 milestone pre-registration (M7). M6 generators draw `P <= 6`, so the bound cannot hide a true M6 law, and changing it would re-bless retained suites with no M6 benefit. `PeriodicPattern::draw` must read its own pre-registered range constants (2 and 6), not `GrowthConfig`; output must stay bit-identical. Phase 4 attributes the M6 bindings. | `ring_period_bound` | Bit-identical on `golden_traces`; no re-blessing, because the bound stays 6. |
| **`action_output_count` & `ActionConfig` (`UMQ-M6-1`)** | Experimental config (`0` / `Disabled` default) | Separates prediction ports `BoundaryOut(0..K_obs)` from un-scored action/query ports `BoundaryOut(K_obs..K_obs + K_act)` written by the meta-level planner, plus, on query tasks only (`C4`), last in Phase 3 (`DR #69.8`), unscored efference-copy `BoundaryIn` inputs carrying the realised action vector to every arm ([Plan §2.1(1)](milestone_6_plan.md#21-minimal-parameter-free-interventional-design-45-dr-69)). | `interventional_ticks_used`, `action_query_node_evals` | Bit-identical to M0–M5 and `golden_traces` when `Disabled` (`action_output_count == 0`, no efference inputs). |
| **Self-intervened port reward mask (`UMQ-M6-2`)** | Derived epistemic invariant ([§3.1.4](foundational_research_charter_v3.md#314-reward-calibrated-point-forecast-surprisal-relative-to-a-null-model)) | On `ActionFrame::ChannelOverride { channel: c, .. }`, port $c$ skips prediction reward and null-model update on tick $t$ (`EpistemicAuditEvent::InterventionalTick`), guaranteeing `0.0` self-fulfilling reward and exact $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$. Masked ticks are also withheld from port $c$'s residual diagnostics, growth targets, lock evidence and match counts (`DR #69.8`). | `self_intervened_masked_ticks`, `max_epistemic_mdl_err` | Inactive (`mask == 0`) on all passive runs; bit-identical on `golden_traces`. |
| **`counterexample_buffer_capacity` & retention (`UMQ-M6-3`)** | Derived (`DR #69.5`, `69.6`; Phase 1 `F4` may not size it, `DR #70.7`) | One entry per refutation. Each refutation resets the lock evidence and a new lock needs at least `W_diag(k)` scored ticks, so capacity per scored port is `floor(T_wake / W_diag(k))`: 20 at `k` = 1, 2 and 10 at `k` = 4 for 1280 wake ticks. This counts refutations, not hypotheses, so it holds for multi-tap cones, two-source motifs and repeated sprouts. An entry holds every tick of the refuting test (matches and misses), its `W_obs(k)` input context, and the `deepening_max_lag + 1` ticks after the last probe. A candidate `H'` is excluded if and only if the `DR #69.4` law refutes it on one stored entry (with its own passive counts, `L(H')` and `s(H')`, and `j` = the entry's index), or it has the refuted cone's signature; signature and `L(H')` ignore `Split` (`DR #70.17`). Enforced in `replay.rs`, `sprout.rs`, and as a schedule-independent promotion hard gate (`S-A` and `S-B`); every tick on which any tap up to `deepening_max_lag` could read an overridden sample is excluded from passive `FactBuffer` and S-B statistics. | `counterexamples_stored`, `counterexample_buffer_evictions` (Rule-5 binding; must be 0, any eviction is a defect), `counterexample_rejections` | Empty (`0` entries) on passive runs; bit-identical on `golden_traces`. |
| **Spurious-lock trigger under noise (`DR #70.9`, `70.13`)** | Derived (`DR #69.2`), provisional until the 69.3 replay | One trigger for every arm, comparing the port's prediction with the observed `y`; masked ticks are skipped (69.1). Over scored ticks since the last evidence reset, `S_t = max over starts s <= t of sum_{i=s..t} [log2 p_H(y_i) - log2 2^-k]`, with `p_H` the `q_hat` form with counts started at `s`: `(M + 1/2)/(n + 2^k/2)` on the predicted symbol, remaining mass uniform on the others. Lock when `S_t >= h*(k)` and `growth_criterion_met == false` on the current `W_diag(k)` window for every lag band the learner itself searches. `h*(k) = k*W + sum_{i=0..W-1} log2((i + 1/2)/(i + 2^k/2))`, `W = W_diag(k)`; compute it, do not store the decimals. Reset only on a refutation at the port. `P(lock by T) <= T * 2^-h*` if the target is uniform given the past; no such bound for a non-uniform target. Replay decision rule and fallback: 69.3. `k = 4`, `q = 0.025` stays non-gating until then (`DR #70.9`). | `lock_evidence_bits`, `lock_blocked_by_growth_guard` | Inactive when `ActionMode::Disabled`. |
| **Sequential refutation & corroboration law (`UMQ-M6-3`)** | Derived (`DR #69.4`) | Tests the claim that intervention does not lower the match rate of `H`, from match counts `(M_p, N_p)` on passive ticks and `(M_d, N_d)` on do-ticks since the test of `H` began (`H` and `L(H)` bypass `Split`, `DR #70.20`): `Lambda = KT(M_p, N_p) + KT(M_d, N_d) - max_{theta_d >= theta_p} log2[Bern(M_p, N_p; theta_p) Bern(M_d, N_d; theta_d)]`. Refute when `Lambda >= L(H) + log2(j(j + 1))`, `j` the index of the test on this port in this episode; all tests on one port in one episode together have `P(false refutation) <= 2^-L_min`. Corroborate when the same `Lambda`, with `M_d` replaced by `N_d - M_d`, reaches the same threshold, counting only do-ticks where `H` predicts a change from its value at the predicted natural input. Counted ticks are at least `s(H)` apart, `s(H)` = 1 + the largest lag between two reads of the same channel by `H`; a cone with no finite `s` is not tested and counts as a failure. No calibration of `q_hat` is assumed. A bare `log-BF > 0` trigger is forbidden because it has no error control under optional stopping. One law serves `C1`/`C2`/`C4`; `excise_port_comparator` and cone prune are its actuators, and `ComparatorWakeWindow` thresholds are not on the refutation path. | `interventional_refutations`, `interventional_corroborations`, `ticks_to_refutation`, `refutation_evidence_bits`, `refutation_test_index`, `refutation_span_unbounded` | Inactive when `ActionMode::Disabled`. |
| **`ActionSelectionMode` (`G6.3b` ablation)** | Experimental config (`EpistemicGuided` default) | Optional `RandomExploratory` comparator matching action budget with uniform random `(channel, value)` interventions to isolate sensitivity/comparator-guided query efficiency. | `g63b_*` paired ablation metrics | Default `EpistemicGuided`; inactive outside `G6.3b` ablation cells. |
| **Global M6 owner-scoped seed registry** | Pre-registered ([§2.8](foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)) | Global Phase 0b reservations in [`src/stats.rs`](../src/stats.rs) for `5_000..=5_199`, `5_200..=5_399`, `20_800..=20_899`, and globally blocked `60_400..=60_499`, with immediate post-consumption sealing. | CLI refusal telemetry & `tests/m6_seed_guard.rs` | Additive in [`src/stats.rs`](../src/stats.rs). |

### 2.1 Binding Dispositions (Rule 5, `DR #58`; required before `S4`)

Populate from `bindings_requiring_disposition` in `check_retained_baselines.py --require-clean` and M6 exploratory/dev/conf `--binding-trace` (`scripts/binding_attribution.py`). Incomplete table blocks `S4`:

| Suite / bank | Counter | Total | Attribution (task × port × arm; solved/unsolved) | Disposition | Rationale or Derived Scaling Law owner + milestone |
| :--- | :--- | ---: | :--- | :---: | :--- |
| Post-M5 baseline (`8cb70f6`, [`retained_baselines_pre_m6_refactor.json`](evidence/m5/retained_baselines_pre_m6_refactor.json)) | `ring_period_bound` | `1,689` (`m5`) / `45` (`m2a`–`m4c`) | Carried over from `DR #67`/`#68` (`T2_MultiView:k4` char & noisy ring search) | **(b), scoped to Charter v4; owner Chief Scientist, M7 pre-registration (`DR #69.7`)** | Open M5 `(b)` obligation (`max_ring_period = 6`); re-scoped by `DR #69.7`. |
| `explore-m6` (`5_000..=5_199`) | `<To be populated Phase 4>` | `—` | `<Attribution via binding_attribution.py>` | `<Pending DR #71>` | `<To be completed in Phase 5>` |
| `verify-m6` (`dev` + `conf` + `holdout`) | `<To be populated Phases 6–7>` | `—` | `<Attribution via binding_attribution.py>` | `<Pending DR #72>` | `<To be completed before S4>` |

---

## 3. Phase 0: Pre-M6 Hygiene & Global Seed Protection

**Objective:** Land two lightweight preconditions before any M6 research code: **(1) restore 100% green doc-link & archive hygiene after `R0`–`R4`**, and **(2) register global, owner-scoped M6 seed protection from Phase 0b**.

### 3.1 Phase 0a — Docs & Archive Hygiene (**Complete**: `9802862`, `d758160`; `check_doc_links.py` green)

Log: [archived phase logs](archive/milestone_6_phase_logs.md).

### 3.2 Phase 0b — Global Owner-Scoped M6 Seed Protection (`src/stats.rs`)

1. **Register `M6_HOLDOUT` (`60_400..=60_499`)** directly in `HOLDOUT_BANKS` with `allow_with_flag: false` from Phase 0b so every CLI command refuses it globally until Phase 5 (`DR #71`) opens it strictly for `verify-m6 --holdout`.
2. **Register M6 non-holdout ranges in `RESERVED_SEED_RANGES`:**
   - `5_000..=5_199`: owner `"explore-m6"` (`M6_Exploratory`);
   - `5_200..=5_399`: owner `"verify-m6"` (`M6_LockedDev`);
   - `20_800..=20_899`: owner `"verify-m6"` (`M6_Confirmation`, promoted to `HOLDOUT_BANKS` with `allow_with_flag: false` immediately after Phase 6 confirmation runs—pass or fail).
3. **Clean up retired M5 branches in `check_milestone_seed_range`:** Replace stale `"explore-m5"` with `"explore-m6"` (refusing `--holdout`) and disable `allow_holdout && suite_id == "verify-m5"` (since `M5_HOLDOUT` is permanently sealed).
4. **Land `tests/m6_seed_guard.rs`** (and update [`src/stats_tests.rs`](../src/stats_tests.rs)) testing cross-owner isolation, boundary overlaps (`start - 1`, `end`, `u64::MAX` overflow), `--holdout` attempts, and refusal across `verify-m2a..verify-m5`, `census-m4b`, `explore-m4a`, and `study`.

**Phase 0b log (third attempt; Level-2 Chief Scientist ruling, no DR):**

- Ruling (binding): (1)(b) every edit to `HOLDOUT_BANKS` / `allow_with_flag` / `HoldoutRangeSpec` goes only through the hooked Edit/Write tool (never Bash/sed/heredoc/python); `seal` authorization scoped to `src/stats.rs` (additive `M6_Holdout` entry and removal of the `verify-m5` holdout branch), `src/stats_tests.rs`, `tests/m6_seed_guard.rs`; no `allow_with_flag: true` is introduced; `M5_LockedDev` keeps its specific `status_note`. (2) Option A: in `tests/cli.rs::all_holdout_guards_share_closed_boundaries_and_status` the `(60_000, 60_399)` row uses `upper_safe = 60_500` (`60_400..=60_499` is `M6_Holdout`); other rows keep `end + 1`; `60_400`/`60_499` are `is_err` and `60_500` `is_ok` for every listed suite with `allow ∈ {false, true}`, plus `explore-m4a`, `census-m4b`, `study`, and `verify-m6 --holdout`; `verify_m4b` `60_400`→`60_500` `is_ok` plus `check_verify_m4b_seed_range(60_400, 20, 1, false).is_err()`.
- Disclosure: an earlier Phase 0b attempt applied guard-pattern hunks to `src/stats.rs` through a Bash path, bypassing the Edit/Write hook; that diff was discarded and kept only as a read-only reference. This attempt re-typed every edit with the Edit/Write tools; the only Bash touch of the guard files is the repository-sanctioned `cargo fmt` formatter run.

---

## 4. Phase-by-Phase Deliverables, Runnable Tooling & Executable Allowlists

**Executable allowlist rule:** Phase allowlists define intentional scope and include dependent compile sites, CLI entry points, suite selectors, and validation tests. Keep every new or modified Rust file strictly `<= 1,400` lines ([`docs/size_budgets.json`](size_budgets.json)) by splitting into cohesive `500–1,200`-line submodules with sibling `tests.rs` files.

**One commit per phase.** Each phase passes focused tests, `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, and Turn-1 Test-First diff-first verifier review before advancing.

| Phase | Scope, Runnable Tooling & Deliverables | Role / Effort | Executable File Allowlist | Exit Gate & Golden-Trace Rule |
| :---: | :--- | :---: | :--- | :--- |
| **0a-2** | **Complete:** 0a `9802862`, `d758160`; 0b; 1 (`DR #70`); 2 verified PASS at `4e8c428` (§4.2). Scope, allowlists and gates: [archived rows](archive/milestone_6_phase_logs.md). | - | - | Met. |
| **3** | **Active Interventional Learner (`src/structural/action/`), Sequential KT Refutation & Counterexample-Guided Recovery:** Implement `src/structural/action/{mod,query_planner,refutation,tests}.rs` (observation-first gate on the `DR #69.2` trigger, or the 69.3 fallback, Comparator Distinguishing Query, Sensitivity Falsification Probe, $L^*$ Coverage Query, `RandomExploratory` ablation mode, Ville-bounded sequential refutation per Plan §2.1(4) & early corroboration); wire `CounterexampleBuffer` enforcement into `replay.rs`, `sprout.rs`, and `promotion/` as a schedule-independent hard gate (`S-A` and `S-B`, `adv_act_6`), and exclude tagged interventional frames from passive `FactBuffer`/S-B statistics (`sleep_ops.rs`); meter all query/replay evals `1:1` in `ComputeLedger`; integrate into `learner/wake.rs` & `action_runner.rs`. `C4`-only code (`QuerySymbols` path, efference inputs, coverage query) lands last, in separate commits after the `C1`-`C3` path is green (`DR #70.12`). **Status: code complete, `C1`-`C3` at `1af342e`, `C4` at `2549067`, both verified PASS. The phase stays open until 4b closes (`DR #70.19`). `C4` unit refutation uses a planted cone: a mechanism test only (§4.3).** | `implementer` (`xhigh`) | `src/structural/{mod,interventions,sleep,action/*,learner/*,growth/{mod,replay,sprout,sprout_comb,redundancy},promotion/*}.rs`, `src/harness/{action_runner,action_tasks,m6_explore}.rs`, `src/metrics/mdl/palette.rs`, `src/structural/surgery/{editable/runtime,editable/surgery,palette}.rs` *(action-port count only, §4.3)*, `src/substrate/{circuit,invariants,eval}.rs` *(efference commits only)*, `tests/m6_action_refutation.rs`, `docs/parameter_inventory.md` | `golden_traces` bit-identical (`ActionMode::Disabled` default); `tests/m6_action_refutation.rs` 100% green (`adv_act_1..6`, Clean & Noisy unit refutation on `C1`/`C2`/`C4` and `0` wrongful refutations on Clean `C3`; Clean `C2` refutation actuated by `excise_port_comparator` from the sequential law, independent of `ComparatorWakeWindow` thresholds). |
| **4** | **Full M6 Exploratory Census (`5_000..=5_199`), `G6.3b` Ablation & Binding Attribution, in two stages (`DR #70.19`): 4a = `C1`-`C3` on `0..=19`, then `5_000..=5_099`; 4b = `C4` and the promotion-safety units (`DR #70.18`) on `5_100..=5_199`, after the `C4` code lands. Status: 4a closed; 4b code verified PASS (§4.3); harness step A failed `G6.2`, unmerged; Level-2 ruling needed (§4.5); census held.** Run `arkhe explore-m6` on `0..=19` (`t_20 <= 30 min`) and `5_000..=5_199` (`/tmp/`) comparing `P-W`, `P-S` (`S-A` twin & `S-B`), `X` (exogenous schedule set; `X*` = best), `I` (`EpistemicGuided`), and `I-Rand` (`RandomExploratory`) across `C1`–`C4` ($k \in \{1, 2, 4\}$, `Clean` & `Noisy`) with `--binding-trace`; run `binding_attribution.py`; record measured exploratory feasibility & decomposition tables in `milestone_6_plan.md` §2.2, with separate columns for refutation (zero sensitivity to `A`) and re-learning (causal KT) (`DR #70.14`). Non-blocking `X-dB` diagnostic: a per-seed cyclic rotation and symbol relabelling of the same sequence (`DR #70.11`), with `k = 4` reported by `P` (`DR #70.1`). | `implementer` (`high`) | `src/harness/{action_tasks,action_runner,m6_explore}.rs`, `docs/{milestone_6_plan,milestone_6_execution}.md`; stage 4a adds the counter, CLI, test and script files listed in its brief (Level 1) | `golden_traces` bit-identical; `t_20 <= 30 min` for 4a plus 4b; `0` `SproutBlockedMaxNodes`; conservation `<= 1e-11`; `raw_ratio_i <= 1.0`; feasibility tables recorded. *(Escalate on §5 kill/revisit trigger.)* |
| **5** | **Pre-Registration Gate Lock (`G6.1`–`G6.5`), Exact Power Table & Strict `M6_HOLDOUT` Opening (`DR #71`):** Escalate `<= 3 KB` feasibility & exact power packet from `5_000..=5_199` to Chief Scientist (`S2`); lock `P_target`, `PairedEffectTest` margins, machine-enforced Option D tail bounds, honest Rule-11 characterization boundaries, and preliminary §2.1 binding dispositions; update `milestone_6_plan.md`, `milestone_6_execution.md`, & `parameter_inventory.md`; open `M6_HOLDOUT` (`60_400..=60_499`, `allow_with_flag: true` strictly for `verify-m6 --holdout`) in `src/stats.rs` + `tests/m6_seed_guard.rs`; record `DR #71`. | `chief-scientist` (`S2`) + `implementer` (`high`) | `src/{stats,stats_tests}.rs`, `tests/m6_seed_guard.rs`, `docs/{milestone_6_plan,milestone_6_execution,parameter_inventory,decision_records}.md` | `golden_traces` bit-identical; `m6_seed_guard` & `stats` tests pass; exact power table (`> 99%` on all primary gated cells) & `DR #71` committed before Phase 6. |
| **6** | **Registered `verify-m6`, Dev (`5_200..=5_399`), Confirmation (`20_800..=20_899`), Immediate Confirmation Seal & Pre-`S3`:** Add thin, modular `src/verify_m6/{mod,registry,controls,eval,gates,paired_audit,witness,tests}.rs` (reusing `action_runner.rs` & `stats_paired.rs`; each file `<= 1,400L`); wire `verify-m6` (`src/lib.rs`, `tests/cli.rs`, `scripts/inspect_verify_json.py` + tests); run clean `0..=19`, dev `5_200..=5_399`, and untouched confirmation `20_800..=20_899` (`/tmp/`); **immediately seal `20_800..=20_899` (`allow_with_flag: false` in `HOLDOUT_BANKS`) after confirmation runs—pass or fail**; run `binding_attribution.py` & `check_retained_baselines.py --require-clean`; request `S3`. | `implementer` (`high`) | `src/verify_m6/*`, `src/{lib,stats,stats_tests}.rs`, `tests/{cli,m6_seed_guard}.rs`, `scripts/{inspect_verify_json,test_inspect_verify_json}.py`, `docs/{milestone_6_plan,milestone_6_execution}.md` | `verify-m6` passes `G6.1`–`G6.5` (`StratifiedGateAudit` + `PairedEffectTest`) on dev & conf (`excluded_cases == 0`, finite enforced tails); `20_800..=20_899` sealed immediately; `check_retained_baselines.py --require-clean` passes `m2a`–`m5` + `golden_traces`. |
| **7** | **Holdout (`60_400..=60_499`), Immediate Seal, Tooling Closeout & `S4` (`DR #72`):** *(After Chief Scientist `S3`)* Execute single-shot holdout once $\to$ `docs/evidence/m6/verify_m6_holdout_60400_60499.json` + causal witness `docs/evidence/m6/reusable_axiom_m6_causal_witness.json`; **7a (immediate post-holdout, pass or fail):** seal `60_400..=60_499` & retired `5_000..=5_199` (`allow_with_flag: false`), delete `explore-m6` (`src/harness/m6_explore.rs`, `Commands::ExploreM6`), wire `"m6"` into `scripts/check_retained_baselines.py`, `scripts/baseline_checks/*`, `scripts/test_check_retained_baselines.py`, `scripts/inspect_verify_json.py`, and `docs/retained_baselines.json`, complete §2.1 binding dispositions; **7b:** run `check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m6/retained_baselines_closeout.json`, write `docs/evidence/m6/phase7_holdout_attainment.md`, update `milestone_invariants.md`, `research_record.md`, `milestone_6_plan.md`, `milestone_6_execution.md`, & Charter §7 (`M0`–`M6` complete, opening Charter v4), obtain `S4` (`DR #72`). | `implementer` (`high`) + `chief-scientist` (`S3`/`S4`) | `src/{lib,stats,stats_tests}.rs`, `src/harness/{mod,m6_explore}.rs`, `tests/{cli,m6_seed_guard,m6_action_refutation}.rs`, `scripts/{check_retained_baselines,test_check_retained_baselines,inspect_verify_json,test_inspect_verify_json}.py`, `scripts/baseline_checks/*`, `docs/retained_baselines.json`, `docs/evidence/m6/*`, `docs/{milestone_6_plan,milestone_6_execution,milestone_invariants,research_record,foundational_research_charter_v3,decision_records}.md` | Holdout passes `G6.1`–`G6.5` (`excluded_cases == 0`); `60_400..=60_499` sealed immediately; `check_retained_baselines.py --self-test` & `--require-clean --rebuild` pass `m2a`–`m6` + `golden_traces`; §2.1 complete; doc/size/lint green. |

### 4.1 Phase 1a log (harness built; census not run)

Log: [archived phase logs](archive/milestone_6_phase_logs.md).

### 4.2 Phase 2 closure (2026-12-23)

**PASS at `4e8c428`:** [archived log](archive/milestone_6_phase_logs.md).

- **For `DR #71`:** `X` arms stay unmasked (plan §2.2(1)), so `I` and `X` also differ by masking.
- **Standing rule (`S2`):** golden-rule text may be described or tightened with the Edit tool; loosening it needs a Level-2 ruling.

### 4.3 Phase 3 status and rulings (Level 1, 2026-12-23)

**Status: all Phase 3 code is on `main` and verified; the phase stays open until 4b closes (`DR #70.19`).** Superseded status text:
[archive](archive/milestone_6_phase_logs.md). Uncommitted evidence for both verdicts: `scratchpad/m6/phase4b_verify/`.

- **Promotion safety `37817cf` and `C4` code `29baf89`, `2549067`: verifier PASS** ([verdicts](archive/milestone_6_phase_logs.md)).
- **Natural `C4` refutations on seeds `0..=1`: 0, not exercised, not a pass.** 25 of 36 active arm runs started a test, none refuted.
- **`C4` unit refutation (Level 1, 2026-12-24): no law change.** The gate's `C4` test plants a wrong-lag cone, `s(t) + q(t-1)`, Clean and
  Noisy. This tests the mechanism only. A cone born while queries run on every tick has `N_p = 0` and is never refuted, and a query-blind
  cone gets no 69.4 test (derived, not run). Expect about 0 natural `C4` refutations in 4b: "not exercised", not a pass.

Rule 5 triage before Phase 4 and the closed `Split` loophole (`DR #70.17`): [archive](archive/milestone_6_phase_logs.md).

### 4.4 Stage 4a result: `C1`-`C3` closed (Level 1, 2026-12-24)

**Closed for `C1`-`C3` (`DR #70.19`).** Step A (`0..=19`): [archived triage](archive/milestone_6_phase_logs.md). Step B: seeds
`5_000..=5_099`, code of `1eff613`, one run, exit 0, all hard checks pass; `t_20` 215 s. Exploratory: it gates nothing. Uncommitted files:
`scratchpad/m6/m6_p4a_c123*`.

- **Records 2700.** Lost tests `I` 470, `I-Rand` 350. `Split`-only losses, buffer evictions, `refutation_actuation_failed`,
  `refutation_span_unbounded`: 0. The set of counters that bind is the same as on `0..=19`; `ring_period_bound` and `lag_horizon_bound` are 0.
- **Not probed:** `I` 387 no budget, 101 `spurious_absent`; `I-Rand` 488 (its budget is `I`'s probe count, 0). Promotions: not exercised.

All counts are over eligible seeds (`DR #70.14`) of `N` = 100 per cell. Refuted: final law ignores `A`. Re-learned: true mechanism recovered.
No budget: units of all 100. Wake: mean ticks, twin / `I` / `I-Rand`. Exhausted: `action_query_budget_exhausted`, `I` / `I-Rand`.

| Cell | Eligible | Refuted `I` / `I-Rand` | Re-learned `I` / `I-Rand` | No budget `I` | Wake | Exhausted |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | 87 | 82 / 60 | 60 / 59 | 0 | 1255 / 1661 / 1516 | 8374 / 0 |
| `C1` `k1` 0.01 | 82 | 74 / 32 | 61 / 31 | 0 | 1277 / 1696 / 1475 | 9031 / 4029 |
| `C1` `k1` 0.025 | 84 | 74 / 30 | 62 / 29 | 1 | 1294 / 1683 / 1437 | 11974 / 1341 |
| `C1` `k2` Clean | 97 | 97 / 89 | 95 / 89 | 0 | 1255 / 1484 / 1366 | 0 / 0 |
| `C1` `k2` 0.01 | 89 | 89 / 61 | 85 / 60 | 0 | 1251 / 1609 / 1416 | 2099 / 2573 |
| `C1` `k2` 0.025 | 88 | 88 / 60 | 86 / 60 | 2 | 1270 / 1479 / 1349 | 3989 / 1444 |
| `C1` `k4` Clean | 100 | 100 / 98 | 100 / 98 | 0 | 1252 / 1590 / 1421 | 0 / 0 |
| `C1` `k4` 0.01 | 79 | 74 / 68 | 74 / 68 | 13 | 1255 / 1475 / 1416 | 12031 / 2395 |
| `C1` `k4` 0.025 | 48 | 44 / 40 | 44 / 40 | 29 | 1271 / 1360 / 1322 | 23809 / 4 |
| `C2` `k1` Clean | 100 | 100 / 100 | 100 / 100 | 0 | 1280 / 1536 / 1301 | 0 / 0 |
| `C2` `k1` 0.01 | 83 | 83 / 51 | 83 / 51 | 3 | 1394 / 1734 / 1509 | 44711 / 7093 |
| `C2` `k1` 0.025 | 72 | 72 / 29 | 65 / 29 | 3 | 1613 / 1860 / 1650 | 36251 / 3568 |
| `C2` `k2` Clean | 100 | 100 / 77 | 100 / 77 | 0 | 1232 / 2000 / 1752 | 0 / 0 |
| `C2` `k2` 0.01 | 73 | 68 / 51 | 61 / 50 | 4 | 1608 / 1856 / 1869 | 34740 / 7699 |
| `C2` `k2` 0.025 | 70 | 34 / 16 | 25 / 14 | 40 | 1944 / 1983 / 1964 | 66051 / 5024 |
| `C2` `k4` Clean | 100 | 100 / 100 | 100 / 100 | 0 | 2000 / 2000 / 2000 | 0 / 0 |
| `C2` `k4` 0.01 | 63 | 17 / 14 | 17 / 14 | 77 | 1992 / 1992 / 1992 | 111793 / 693 |
| `C2` `k4` 0.025 | 68 | 36 / 31 | 36 / 31 | 44 | 2000 / 2000 / 2000 | 88631 / 2570 |
| `C3` `k1` Clean | 100 | 0 / 0 | 100 / 100 | 0 | 1280 / 1280 / 1280 | 0 / 0 |
| `C3` `k1` 0.01 | 83 | 0 / 0 | 83 / 83 | 3 | 1394 / 1514 / 1509 | 4443 / 3244 |
| `C3` `k1` 0.025 | 72 | 0 / 0 | 72 / 72 | 3 | 1613 / 1711 / 1690 | 2033 / 0 |
| `C3` `k2` Clean | 100 | 0 / 0 | 100 / 100 | 0 | 1232 / 1232 / 1232 | 0 / 0 |
| `C3` `k2` 0.01 | 73 | 0 / 0 | 73 / 73 | 4 | 1608 / 1668 / 1768 | 20432 / 191 |
| `C3` `k2` 0.025 | 70 | 0 / 0 | 70 / 70 | 40 | 1944 / 1939 / 1959 | 57609 / 4039 |
| `C3` `k4` Clean | 100 | 0 / 0 | 100 / 100 | 0 | 2000 / 2000 / 2000 | 0 / 0 |
| `C3` `k4` 0.01 | 63 | 2 / 8 | 61 / 55 | 77 | 1992 / 1992 / 1992 | 111793 / 693 |
| `C3` `k4` 0.025 | 68 | 15 / 28 | 53 / 40 | 44 | 2000 / 2000 / 2000 | 90200 / 2570 |

`k` = 4, `q` = 0.025 is non-gating (`DR #70.9`). On `C3` "refuted" means the true law was lost;
at `k4` Noisy this happens with no refutation on port 2, and in the twin too (13 and 37 units).

**`C3` Noisy refutations (`I` 46 in 43 units, `I-Rand` 1): expected, not a defect.** None is on target port 2; the refuted laws read `A` and are
false under `do(A)`. [Archived analysis](archive/milestone_6_phase_logs.md#44-c3-noisy-refutations-moved-2026-12-24).

**For `DR #71` (not ruled here; seen after the data, so not blind):**

- `G6.4` must say which ports count as wrongful. Only port 2 carries a true `A`-reading law; "zero Clean on any port" would penalise correct refutations.
- **`I` acts before the twin's target lock in 8 seed-cells, each on `C2` and `C3`** (7 at `k1`, 1 at `k2`, all Noisy): it probes port 0 first. The
  twin's flag is still free of `I`, but it is read later than 70.14 says. 7 of the 8 on `C2` count as eligible above (3, 3 and 1 in `k1` 0.01,
  `k1` 0.025, `k2` 0.025).
- **Raw KT differences are not noise-matched:** arms end wake at different ticks, and in 584 of 2700 units the oracle's own causal loss differs
  between `I` and the twin. Read causal regret, not raw paired KT, until this is settled.

### 4.5 Stage 4b step A: `G6.2` failed; removal edits bring refuted laws back (Level 1, 2026-12-24)

Harness `628c173` (branch `m6-phase4b-harness`), **not merged**. Seeds `0..=19`, exploratory.
[Status before the diagnostic](archive/milestone_6_phase_logs.md). Uncommitted evidence in `scratchpad/m6/`: `diag_regrow_return.md`, `diag_regrow_events.txt`.

- **Cause, found for all 19 failing `I` runs of 720 (25 events):** the gate admits a longer variant of the refuted law, as `DR #69.6` allows.
  A later removal edit strips the extra nodes. Removal edits never ask the gate. The checker is right.
- **Mostly the same law in disguise.** Over 60 events (4a arms included), 52 variants predict exactly what the refuted law predicts on every
  stored test and tail tick. The other 8 (one seed) differ on 1 tick of 149.
- **Stage 4a is affected:** on `0..=19`, 10 `I` and 20 `I-Rand` runs of `C1`-`C2` violate, 4 of them Clean; `C3` has none. `5_000..=5_099` was
  not checked. In 18 `I-Rand` runs and 1 `I` run the law stays to the end, so do not rely on the `I` / `I-Rand` contrast in §4.4.
- **Not observed:** the sleep-side removal sites. By reading, they have the same gap.
- **Decision: Level 2 rules.** 69.6 names only sprouts and promotions, so no fix is authorised yet. Level 1 recommends removing a cone
  that a removal edit cuts down to an excluded law, and excluding variants that predict the same on the stored ticks. Either one changes
  `C1`-`C2` records, so 4a reruns in full (`DR #70.19`). Packet: `scratchpad/m6/l2_removal_exclusion.md`.
- **Level-1 fix, held for the same brief:** the checker can report a returned law twice after a `Split` edit. The 19 are unaffected.
- **Not exercised:** `C2` promotion (0 gate calls) and `C4` refutation (0).

---

## 5. Harness-Neutral Execution, Context & Verification Playbook

M6 execution follows the vendor-neutral rules in [`docs/instructions/repo-common.md`](instructions/repo-common.md), the [scientific rules](instructions/scientific-integrity.md), and [`docs/instructions/roles/README.md`](instructions/roles/README.md). **Concrete orchestration, spawning, workspace isolation, and quota mechanics are deferred to the active harness document**—never hardcoded here:

- **Antigravity CLI sessions:** Follow [`docs/instructions/harness/antigravity.md`](instructions/harness/antigravity.md) (mechanical `@coordinator`, respawnable Level-1 `@senior-scientist`, on-demand Level-2 `@chief-scientist`, `@monitor` watchdog sidecar, `swarm_merge.py`, `phase_ledger.py` / `phase_hygiene.py`, `W8` pre-emptive quota pauses, and `W9` context resets).
- **VS Code GitHub Copilot sessions:** Follow [`docs/instructions/harness/copilot.md`](instructions/harness/copilot.md) (fresh role subagents, file-disjoint parallel tracks, and coordinator self-enforcement of integrity guards).
- **Solo sessions:** Apply the [Worker Contract](instructions/roles/implementation-worker.md#worker-contract) directly and escalate Level-1 / Level-2 decisions to the User.

### Universal Execution & Token-Hygiene Rules (All Harnesses)

1. **Clean startup & CodeGraph indexing:** Start from a clean tree, refresh the index (`codegraph index /workspaces/arkhe`) before Phase 0b and after every symbol-changing phase commit, and navigate with `codegraph_explore` (3–4 file cap) or `codegraph node -f <file> --symbols-only` before reading source files.
2. **EOQ session sizing & Test-First long-command gate ([`token-efficiency-strategy.md`](instructions/design/token-efficiency-strategy.md)):** Keep worker pre-edit warmup `<= 60K` and sessions inside `110–160K` (zero compactions). Never launch `>= 5 min` sweeps (`explore-m6`, `verify-m6`, `check_retained_baselines.py`) at `> 80K` context—commit clean code and run slow sweeps on **Turn 1** of a fresh verifier/runner before reading source files.
3. **Scoped context hygiene:** Obey Phase Executable File Allowlists (§4); avoid reading cold archives (`docs/archive/*`) or unrelated verifiers (`src/verify_m{2a,2b,3,4a,4b,4c,5}/`); read bounded slices (`<= 40` lines) in wide docs (`Charter`, `research_record.md`, `parameter_inventory.md`); inspect JSON reports and traces deterministically via `python3 scripts/inspect_verify_json.py <path.json> [--failed-gates] [--tails]` and `python3 scripts/binding_attribution.py`.
4. **Foreground sweeps & shared trajectory hoisting:** Build `target/release/arkhe` once per commit; run finite builds, tests, and sweeps as single foreground commands with generous hang guards chained with deterministic post-processing (zero polling); hoist shared passive `P-W`/`P-S` trajectories inside `src/harness/action_runner.rs`; write all non-canonical JSON/trace intermediates to `/tmp/`.
5. **Fresh diff-first verification per phase:** After each phase commit lands, run a fresh [`verifier`](instructions/roles/verifier.md) (`medium` effort) on `git diff <base>..HEAD` plus `cargo test --locked`, `cargo test --locked --test golden_traces`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo fmt --check`, `python3 scripts/check_doc_links.py`, and `python3 scripts/check_size_budgets.py` before opening the next phase.
6. **Concise handoffs & escalations:** Keep briefs, status updates, and Chief Scientist packets `<= 3 KB` with concrete evidence citations (`file:line`, commit SHA, JSON paths, deterministic CLI outputs).

## 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); the Senior
Scientist keeps it current and `<= 3 KB`.

**Checkpoint:** 2026-12-24. **Stage 4b failed the exact `G6.2` check; the cause is found (§4.5).** Next is a Level-2 ruling (§6.3).
Phases 3 and 4 stay open; `DR #71` waits for 4b.

### 6.1 Status

- **Phases 0a-2:** complete ([F1-F4 census](evidence/m6/phase1_feasibility_census.md); Phase 2 verified PASS at `4e8c428`, §4.2).
- **Phase 3:** code complete, verified PASS; open until 4b closes (`DR #70.19`).
- **Stage 4a:** closed, but its `I` and `I-Rand` arms have the §4.5 fault; a full rerun is expected. Reference on `0..=19`: `scratchpad/m6/m6_p4a_7020_s0_19.json` and `.jsonl`, made at `1eff613`. Census on
  `5_000..=5_099`: `scratchpad/m6/m6_p4a_c123.json`, hard checks pass, `t_20` 215 s. The 46 `C3` Noisy refutations of `I` are on ports 0
  and 1, none on the target: correct, not a defect.
- **Stage 4b (`C4`, promotion safety):** open. Code on `main`, verifier PASS (§4.3). Harness `628c173` on branch `m6-phase4b-harness`: **do not
  merge it, and do not delete the branch.** 19 of 720 `I` runs bring back a refuted law, by removal edits. The census has not started.
- **Pre-registration (plan §6):** signed; covers Phases 2-4. Confirmatory runs need `DR #71`; the holdout needs `S3`.

### 6.2 Open obligations

- Harness commits must also leave `C1`-`C3` records on `0..=19` identical except timing (`2549067` does). Tune nothing to 4a results.
- `t_20 <= 30 min` covers 4a (215 s) plus 4b.
- 4b: `X-dB` diagnostic, non-blocking, `k = 4` by `P` (70.1, 70.11).
- After 4b: the plan §2.2 tables and the §2.1 binding rows for `explore-m6`.
- `DR #71` waits for 4b or a Level-2 `M6a`/`M6b` split. It must settle the three §4.4 items (`G6.4` ports, early actions of `I`,
  unmatched KT noise), and that natural `C4` refutations are expected near 0 (§4.3). A `G6.3`-`G6.5` cell with no Rule-9
  basis is characterisation (plan §4.2(3)); `k = 4`, `q = 0.025` stays non-gating (70.9); `I` and `X` differ by masking.

### 6.3 Next dispatch

1. **Chief Scientist, `s2`:** `scratchpad/m6/l2_removal_exclusion.md` (does 69.6 bind removal edits; what happens to the 4a census).
2. Then a fresh Senior Scientist, who records the ruling and writes the fix brief, including the checker fix (§4.5) and sleep-side tests.
3. Held until then: the merge of `628c173`, its verifier, any 4a rerun, and step B (`5_100..=5_199`). Do not spawn from the 4b section of
   `brief_phase4.md`.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.` (The harness weekly-cap band still applies.)
