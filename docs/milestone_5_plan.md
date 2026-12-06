# Milestone M5: Variable & Heterogeneous Width Scaling (`H9`) — Pre-Registration & Execution Plan

**Date:** 2026-12-06  
**Status:** `Draft awaiting user sign-off`  
**Charter Links:** [Charter v3](foundational_research_charter_v3.md), [Parameter Inventory](parameter_inventory.md), [Research Record](research_record.md), [Decision Records](decision_records.md), [Milestone Invariants](milestone_invariants.md), [Repo Guidelines](instructions/repo-common.md)  
**Handoff Baseline:** Clean post-M4c baseline [`retained_baselines_pre_m5_refactor.json`](evidence/m4c/retained_baselines_pre_m5_refactor.json) (`3d12b2f`, `32/32` gates across `m2a`–`m4c` + `golden_traces`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`), witness [`reusable_axiom_m4c_level2_witness.json`](evidence/m4c/reusable_axiom_m4c_level2_witness.json), and Chief Scientist [`DR #64`](decision_records.md) (`docs/evidence/pre_m5/wp4_disposition_memo.md`, archived in Phase 0a).

---

## 1. Charter Hypotheses & Decision Rights

### 1.1 Hypotheses Tested (`H9`) & Explicit Non-Goals

- **Primary hypothesis ([Charter §6 H9](foundational_research_charter_v3.md#6-hypotheses), [§2.3–§2.4](foundational_research_charter_v3.md#24-width-as-a-research-axis), [§7 M5](foundational_research_charter_v3.md#7-milestones)):**
  1. **Phase W1 — Uniform width scaling ($k \in \{1, 2, 4, 8\}$) & graded-residual speedup:** Graded residuals over $\mathbb{Z}_{2^k}$ ($k > 1$) shorten time-to-lock ($t_{\text{lock}}$) and improve MDL efficiency versus equal-information bit-sliced $k = 1$ encodings of the **same** generators under deconfounded `Clean` ($q = 0$) and matched-per-bit `Noisy` ($q$) strata, driven by a width- and noise-consistent prequential diagnostic law (zero magic numbers; [`DR #64`](decision_records.md)).
  2. **Ring-fragment `TRUNC` theorem lifting ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$, $k < k'$):** Axioms certified in $\mathcal{R} = \{\text{ADD}, \text{SUB}, \text{MUL}, \text{DELAY}, \text{SPLIT}\}$ at $k' \in \{4, 8\}$ lift via $x \mapsto x \bmod 2^k$ into `EquivalenceCertificate`-verified axioms at $k \in \{1, 2, 4\}$ with `0` re-saturation steps, `0` atomic drift, and positive wake speedup—while unconditionally rejecting any body or transitive callee containing `EQZ` or `EXT`.
  3. **Phase W2 — Heterogeneous-width circuits (`TRUNC` & `EXT`):** Extending `substrate::Circuit` with runtime per-port/node width tags and `TRUNC` ($k' \to k$) / `EXT` ($k \to k'$) preserves exact $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$ conservation, strict edge typing, and uniform backward reduction (`golden_traces` bit-identical), while lowering $L_{\text{epistemic}}$ on mixed-width generators versus uniform wide-only circuits.
- **Explicit non-goals:** Interventional actions (`M6` / `H10`, [§4.5](foundational_research_charter_v3.md#45-observation-first-action-later)); substrate meta-level ([§10](foundational_research_charter_v3.md#10-long-term-horizon)); reopening closed `M1`–`M4c` banks; any Arm-C compute subsidy (`> 1× raw_A`, rejected in [`DR #64`](decision_records.md)); or equating widths under shared $\varepsilon_{\text{sym}}$ or $q$ without reporting $(q, \varepsilon_{\text{sym}}, H_{\text{ch}}, H_{\text{react,port}})$.

### 1.2 Verified Codebase Delta Entering M5

1. **Pre-M5 distraction clutter & `UMQ-1` bug (`DR #64`):** Completed pre-M5 docs (`135 KB`), manifest, `PreM5Diagnostic` CLI/harness, and `~263 MB` of `/tmp/` dumps distract M5+ agents (§7.1). In [`consolidation_ops.rs`](../src/structural/learner/consolidation_ops.rs) (`99–108, 382–391`), `last_completed_consolidation_key` omits fact-buffer and Level-2 call state (`11` `G4C.4` regressions; fixed Phase 0b).
2. **Fixed M1 scaffolding (`UMQ-2`, `UMQ-3`):** [`diagnostics.rs`](../src/structural/growth/diagnostics.rs) fixes `W_diag = 64`, Miller–Madow bias, `mi_threshold_bits = 0.05`, and `min_match_gain = 4`, undersampling at $k \in \{4, 8\}$ ($|A|^2 \in \{256, 65{,}536\}$) and causing `30k–43k` `candidate_undecidable` on $k = 1$ Noisy.
3. **`k = 8` sensitivity & certification (`UMQ-4`):** [`sensitivity.rs`](../src/structural/sensitivity.rs) switches to `sensitivity_sample_count = 8` above `EXACT_SENSITIVITY_MAX_BITS = 4`; [`certify.rs`](../src/structural/surgery/certify.rs) skips exhaustive truth tables for $k > 4$. Both require conservation, variance, and algebraic-exactness audit at $k = 8$.
4. **No `TRUNC` lifting or W2 primitives (`UMQ-5`):** [`Circuit`](../src/substrate/circuit.rs) stores one uniform `width: Width`; [`Primitive`](../src/substrate/primitive.rs) has 6 variants; [`proof_checker`](../src/structural/proof_checker/mod.rs), [`egraph`](../src/structural/egraph/graph.rs), and [`mdl`](../src/metrics/mdl/mod.rs) lack cross-width lifting and per-port width typing.

### 1.3 Decision Rights & Escalation Levels

Per [Charter §7.1](foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights), [`repo-common.md`](instructions/repo-common.md) Rules 2, 4, 5, 7, [roles](instructions/roles/README.md), and [`agent_roles.json`](instructions/agent_roles.json) (resolve models via `python3 scripts/agent_roles.py model <role> [--effort xhigh]`):

- **Workers (`implementer`; `high` default, `xhigh` Phases 1, 4a, 4b)**, **Verifiers (`verifier`; `medium`)**, **Watchdog (`sidecar`; `medium`)**: 2-strike bound; stop on `SproutBlockedMaxNodes`; report bindings (`DR #58`) with attribution; never weaken assertions or mask counters.
- **Level 1 (`coordinator`, `frontier-reasoning`):** Intra-phase execution, bug fixes, harness alignment, `W8`/`W9` governance, `swarm_merge.py`, `codegraph index`.
- **Level 2 (`chief-scientist`, `frontier-reasoning`):** Charter §§2–3 amendments, [`parameter_inventory.md`](parameter_inventory.md) Derived Scaling Laws (`UMQ-2`/`UMQ-3`), Rule-4 re-blessing, Phase 5 gate lock & Rule-9 recalibration, milestone splits (`M5a`/`M5b`), §6.1 dispositions, `S3` holdout authorization, holdout-failure adjudication, and `S4` closeout.
- **User (Principal Investigator):** Approves this plan; intervenes only if Charter-Core Invariants (§§0–1, holdout isolation) or the overarching Charter goal are at risk.

---

## 2. Exploratory Characterisation Summary & Pre-M5 Handoff

### 2.1 Measured Pre-M5 Findings (`WP0`–`WP4`, `DR #64`, Non-Gating)

Exploratory runs on `Budget` (`3_400..=3_499`, `N = 100`) and `Noise` (`3_500..=3_519`, `N = 20`) established four non-gating facts (Rule 8 — never adopt as confirmatory gates):

1. **No Arm-C target-cap subsidy (`WP2`):** Doubling target B/C caps (`F1 -> F2`) produced `0` verdict flips, `0` significant McNemar shifts ($p \ge 0.1185$), `0/133` `F2` rescues, and `0` `F0` rescues, while rescuing `6` `F3` lock-tail cases and breaking `G4C.1` containment (`532/800`). `DR #63(b)` is re-scoped to **shared equal-compute width/noise prequential diagnostic & horizon scaling** (`UMQ-2`).
2. **Case-A latch bug (`UMQ-1`):** `consolidation_budget_exhausted` `3 -> 0` triggered `11` `G4C.4` `1 -> 0` regressions via `last_completed_consolidation_key`.
3. **Stage-partitioned noisy bottlenecks (`UMQ-3`):** `F0` source Gate-1/groundedness (`k = 1` `393/400` empty palettes; `spatial_ca_kernel:k2` `40/100`, `332` Gate-1 rejections, `0` budget exhaustion), `F2` wake macro disagreement pruning (`RhythmRecombination:k2` `71/100` `F2`), and `F3` high-noise lock tail (`SharedTapLfsr:k2` `20/20` through $q = 0.0333$, `16/20` at $q = 0.05$).
4. **`k = 1` Noisy revisit (Rule 11):** `k = 1` drops `20/20 -> 0/20` at $q = 0.0251$ ($H_{\text{react,port}}/k = 37.2\%$) while `k = 2` transfers at $40.3\%\text{–}52.5\%$. M5 separates genuine `H9` ungraded-residual disadvantage from fixed `W_diag = 64` scaffolding (`UMQ-2`/`UMQ-4`).

### 2.2 Required M5 Exploratory Measurements (Phases 2 & 4b, Before Phase 5 Lock)

Executed on disjoint seeds `4_000..=4_199` (JSON in `/tmp/`) to supply Rule-9 feasibility bounds:

1. **Deconfounded `W1` factorial (`4_000..=4_099`):** `Clean` ($q = 0$) and matched-per-bit `Noisy` ($\varepsilon_{\text{sym}}(q, k) = q(2^k - 1)/2^{k-1}$) across $k \in \{1, 2, 4, 8\}$ on native generators vs bit-sliced $k = 1$ counterparts, plus low-noise $q \in \{0, 0.002, 0.005, 0.01, 0.02\}$ (`UMQ-4`) and matched $1 - H_{\text{react,port}}/k$ check.
2. **`k = 8` sensitivity & runtime audit (`UMQ-4`):** Algebraic/exhaustive vs sampled (`8`) sensitivity on conservation, variance, determinism, and `t_20 <= 30 min`.
3. **`TRUNC` lifting & `W2` census (`4_100..=4_199`):** Ring-fragment yield at $k' \in \{4, 8\}$, `TRUNC` transfer speedup at $k \in \{1, 2, 4\}$, and `W2` mixed-width ($k_{\text{lo}} \in \{1, 2\} + k_{\text{hi}} \in \{4, 8\}$) MDL savings vs homogeneous $k_{\text{hi}}$-only circuits, with `SourceAccountingAudit` and `--binding-trace`.

---

## 3. Pre-Registered Hypotheses & Falsifiable Success Criteria (Regime-Stratified)

Stratify `Clean` ($q = 0$, `GateRegime::Clean`) and `Noisy` ($q > 0$, `GateRegime::Noisy`) strictly (`StratifiedGateAudit`, [Charter §2.8](foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)); never pool across regimes, widths, or families to mask a `0%` cell, and keep `SourceAccountingAudit` on transfer/lifting cells. Exact `P_target` rates and margins for `G5.3`–`G5.5` are **locked in Phase 5 (`DR #66`)** from `4_000..=4_199` Rule-9 baselines (`> 99.9%` power at `N = 100`).

### 3.1 Gate Thresholds & Feasibility

| Gate ID | Stratum | Definition (metric, generator, width `k`, noise, baseline) | Target (`P_target`, FWER $\alpha = 0.01 / M_{\text{stratum}}$) | Feasibility Argument (Rule 9) |
| :--- | :---: | :--- | :--- | :--- |
| **`G5.1` Accounting, Typing, Compute & Sensitivity** | `Clean` & `Noisy` (W1 + W2) | Hard invariants: `excluded_cases == 0` (`sprout_blocked_max_nodes == 0`), `max_tick_diff == 0`, $\lvert \Delta E + \Delta L_{\text{null}}^{\text{epistemic}} \rvert \le 10^{-11}$, `raw_C <= max(raw_A, raw_B)` (`transfer_excess_over_max_ab == 0`), `0` W2 width-typing errors, `common_stream_digest_identical`, deterministic $k = 8$ sensitivity conservation. | `Clean`: **`1.0`** (`exact_mode`); `Noisy`: hard invariants **`1.0`**, hindsight parity **`0.98`** (`DR #55`) | Exact Charter §3.4 identity, `M4b`/`M4c` `100%` holdout precedent (`DR #57`, `DR #63`), Phase 1/4a unit proofs. |
| **`G5.2` Ring-Fragment `TRUNC` Soundness & `EQZ`/`EXT` Rejection** | `Clean` & `Noisy` + adversarial suites | Ring-fragment axioms (`{ADD, SUB, MUL, DELAY, SPLIT}`) lifted $k' \in \{4, 8\} \to k \in \{1, 2, 4\}$ ($k < k'$) pass fresh `check_equivalence_certificate` at $k$ (`0` re-saturation steps, `0` atomic mismatches); **100% rejection** on `adv_trunc_1..adv_trunc_6` (`EQZ`, `EXT`, Level-2 transitive `EQZ`, unmasked `DELAY` init, width/cert tamper) and `adv_w2_1..adv_w2_4`. | `Clean` & `Noisy`: **`1.0`** (`exact_mode`, `0` soundness/cert/atomic errors) | Exact ring homomorphism $\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$ (Charter §2.4); `EQZ`/`EXT` syntactically decidable on expanded DAG. |
| **`G5.3` W1 Graded-Residual Speedup (`H9` Part 1)** | `Clean` ($q=0$) & matched-$q$ `Noisy`; per `(family, k, q)` | Native $k \in \{2, 4, 8\}$ vs equal-information bit-sliced $k = 1$ of identical generators (`T1`/`T2` affine/coupled, `T3b` counters $\bmod 2^j$ & $\bmod n$, `T3a`/`T4` ring CA/LFSR) + equal-compute baselines (`RandomSearch`, `CGP`, `CrossChannelCtw`, `ReedsSloane`, `Rnn`). Measures `t_lock(k) < t_lock(k=1_sliced)`, KT non-inferiority, $L_{\text{epistemic}}$, and $(q, \varepsilon_{\text{sym}}, H_{\text{ch}}, H_{\text{react,port}})$. | **Locked Phase 5 (`DR #66`)**: per-task FWER, `Clean` conjunction, finite speedup/KT bounds | Measured Phase 2 (`4_000..=4_099`) post-`UMQ-2`; bit-sliced $k = 1$ requires $O(k)$ carry chains vs $O(1)$ native ring primitives. |
| **`G5.4` Cross-Width `TRUNC` Transfer (`H9` Part 2)** | `Clean` & matched-$q$ `Noisy`; `SourceAccountingAudit` | Ring-fragment axioms from $k' \in \{4, 8\}$ lifted via `TRUNC` to $k \in \{1, 2, 4\}$ shorten `t_lock` vs equal-compute scratch (`Arm A`) and unrelated lifted-palette (`Arm B`) controls under `1:1` expanded Level-0 parity (`raw_C <= max(raw_A, raw_B)`), with unused-macro retirement. | **Locked Phase 5 (`DR #66`)**: per-task FWER + `SourceAccountingAudit` clusters | Measured Phases 3/4b (`4_100..=4_199`) + `M4c` `G4C.3` `100%` Clean precedent (`DR #63`). |
| **`G5.5` W2 Heterogeneous MDL & Conservation** | `Clean` & matched-$q$ `Noisy` | Mixed-width generators ($k_{\text{lo}} \in \{1, 2\} + k_{\text{hi}} \in \{4, 8\}$): heterogeneous `TRUNC`/`EXT` vs homogeneous $k_{\text{hi}}$-only at equal compute; verifies `0` typing/proof errors, KT non-inferiority, and lower $L_{\text{epistemic}}$. | **Locked Phase 5 (`DR #66`)**: per-task FWER, `Clean` conjunction, finite KT/MDL bounds | Narrow ports avoid $(k_{\text{hi}} - k_{\text{lo}})$ wasted bits/tick and $2^{k_{\text{hi}}}$ alphabet inflation; measured Phase 4b (`4_100..=4_199`). |

### 3.2 Option D Per-Task Tail Metrics (`tail_metrics`)

All tails emit finite values via `update_max_finite` / `update_min_finite` ([`src/stats.rs`](../src/stats.rs), zero `NaN`/`Infinity`/`null`; exact bounds finalized in Phase 5):

| Gate / Task Label | Tail Metric Keys | Pre-Registered Bound / Diagnostic Expectation |
| :--- | :--- | :--- |
| **`G5.1:<task>`** | `sprout_blocked_max_nodes`, `g51_max_tick_diff`, `g51_max_conservation_err`, `g51_raw_ratio_c_max`, `g51_raw_ratio_c_p95`, `g51_excess_over_max_ab_max`, `g51_max_width_type_violations`, `g51_k8_sensitivity_max_drift` | `0` guardrails, `0` tick diff, `<= 1e-11` conservation err, `0` excess over `max(A, B)`, `0` typing violations, `p95 <= 1.0`. |
| **`G5.2:<task>`** | `g52_max_cert_failures`, `g52_max_atomic_mismatches`, `g52_max_resat_steps`, `g52_eqz_ext_rejections_missed`, `g52_lifted_axioms_verified` | `0` cert/atomic/resat/missed-rejection errors (`100%` adversarial rejection). |
| **`G5.3:<family>:<k>:<regime>`** | `g53_speedup_vs_k1_median_ticks`, `g53_speedup_vs_k1_p05_ticks`, `g53_max_t_lock_native`, `g53_max_t_lock_k1_sliced`, `g53_regret_vs_oracle_p95`, `g53_delta_l_vs_k1_p05`, `g53_h_ch_bits`, `g53_h_react_port_bits` | Positive median speedup on `Clean` graded targets; finite KT regret and full channel-entropy telemetry per cell. |
| **`G5.4:<task>`** | `g54_source_ring_promoted_episodes`, `g54_trunc_lifted_calls_episodes`, `g54_beat_ab_episodes`, `g54_speedup_ac_median_ticks`, `g54_speedup_bc_median_ticks`, `g54_regret_ca_p95`, `g54_unrelated_retired_episodes` | `SourceAccountingAudit` cluster rates + positive median `AC`/`BC` speedup + bounded KT regret (locked Phase 5). |
| **`G5.5:<task>`** | `g55_delta_l_het_vs_hom_median`, `g55_delta_l_het_vs_hom_p05`, `g55_kt_regret_het_vs_hom_p95`, `g55_kt_regret_het_vs_hom_max`, `g55_trunc_ext_nodes_max` | Positive MDL savings (`L_hom - L_het > 0`), `<= 1e-9` Clean KT regret (Noisy locked Phase 5), finite conversion count. |

---

## 4. Verification Protocol & 100-Seed Confirmation / Holdout Ledger

- **Fast dev smoke (non-confirmatory):** `0..=19` (`1 × 20`; `t_20` projects `<= 30 min`). Output in `/tmp/`.
- **M5 exploratory (`W1` + `W2`, Phases 2–4b):** `4_000..=4_199` (`10 × 20`: `4_000..=4_099` `W1`, `4_100..=4_199` `TRUNC` + `W2`). Blocks `4_200..=4_399`, `20_700..=20_799`, `60_300..=60_399`, `3_400..=3_519`, and `HOLDOUT_BANKS`. Output in `/tmp/`.
- **M5 locked dev (Phase 6):** `4_200..=4_399` (`10 × 20`). Output in `/tmp/`.
- **M5 confirmation (`5 × 20`, `S3` precondition):** `20_700..=20_799` (fresh until Phase 6; sealed `allow_with_flag: false` once consumed). Output in `/tmp/`.
- **M5 single-shot holdout (`5 × 20`, `S4` precondition):** `60_300..=60_399` (disjoint from closed `10_000..=10_019`, `20_000..=20_079`, `20_100..=20_699`, `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_299`, and `3_400..=3_519`). Opened strictly for `verify-m5 --holdout` at Phase 5 lock; run **once** after `S3`; archived at `docs/evidence/m5/verify_m5_holdout_60300_60399.json`.
- **Unconditional closure:** Phase 0b closes `3_400..=3_519` (`allow_with_flag: false`); Phase 7a closes `20_700..=20_799` and `60_300..=60_399` (`allow_with_flag: false`) in [`HOLDOUT_BANKS`](../src/stats.rs).
- **Policy ([Charter §2.8](foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)):** `StratifiedGateAudit` (`Clean`/`Noisy` separate, per-task FWER `0.01 / M_stratum`, `Clean` conjunction, 99% Clopper–Pearson + homogeneity), `SourceAccountingAudit`, finite Option D tails, `SproutBlockedMaxNodes > 0` $\implies$ `Excluded`, and clean-tree `python3 scripts/check_retained_baselines.py --require-clean` before `S3` and at `S4`.

| Check | Command | Required Outcome | Clean-Tree JSON Evidence |
| :--- | :--- | :--- | :--- |
| Retained baselines (`S3`) | `python3 scripts/check_retained_baselines.py --require-clean` | `all_passed: true`, `git_dirty: false`, `golden_traces` `1/1`, `excluded_cases == 0` | `<Phase 6 /tmp/ JSON>` |
| 100-seed confirmation (`S3`) | `target/release/arkhe verify-m5 --banks 5 --seed-offset 20700 --seeds 20 --binding-trace /tmp/m5_conf.jsonl --output /tmp/m5_conf.json` | `G5.1`–`G5.5` pass Clean & Noisy, `excluded_cases == 0`, finite tails | `<Phase 6 /tmp/ JSON>` |
| 100-seed holdout (`S4`) | `target/release/arkhe verify-m5 --banks 5 --seed-offset 60300 --seeds 20 --holdout --witness-out docs/evidence/m5/reusable_axiom_m5_trunc_witness.json --output docs/evidence/m5/verify_m5_holdout_60300_60399.json` | `G5.1`–`G5.5` pass Clean & Noisy, `excluded_cases == 0`, finite tails | `docs/evidence/m5/verify_m5_holdout_60300_60399.json` |
| Post-seal closeout (`m2a`–`m5`) | `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m5/retained_baselines_closeout.json` | All `7` suites (`m2a`–`m5`) + `golden_traces` pass on sealed clean tree | `docs/evidence/m5/retained_baselines_closeout.json` |

---

## 5. Kill & Revisit Criteria

> [!IMPORTANT]
> Per [Charter §7](foundational_research_charter_v3.md#7-milestones) and Rule 11, M5 is a characterisation study: negative or boundary outcomes are valid findings. Record triggers in [`blocker_report.md`](templates/blocker_report.md) and escalate to Chief Scientist—never weaken tasks, subsidize one arm, lower soundness checks, or tune magic numbers.

1. **No graded-residual speedup (`H9` Part 1 revisit):** If native $k \in \{2, 4, 8\}$ fails to beat equal-information bit-sliced $k = 1$ on `Clean` targets post-`UMQ-2`, stop before Phase 5, diagnose motif algebra vs search breadth at larger $2^k$, and escalate (`DR #`).
2. **`k = 1` Noisy boundary (`DR #64` Rule 11):** If $0 < q < 0.0251$ still collapses `k = 1` post-`UMQ-2`, report the measured critical boundary $q_c(k)$ honestly as an `H9` binary-vs-graded finding.
3. **Soundness/conservation hard stop:** Any `TRUNC` lift accepted over `EQZ`/`EXT`, cert failure, atomic mismatch, W2 typing violation, conservation drift `> 1e-11`, or `SproutBlockedMaxNodes > 0` blocks acceptance.
4. **`k = 8` tractability or `W2` split trigger:** If $k = 8$ sampled sensitivity fails conservation/variance or `t_20 > 30 min`, or W2 scope threatens single-milestone risk, escalate to Chief Scientist for algebraic exact sensitivity or an `M5a` (W1 + `TRUNC`) / `M5b` (W2) split.

---

## 6. Parameter Inventory Changes

Every new or evolved constant enters [`docs/parameter_inventory.md`](parameter_inventory.md) with zero magic numbers (Rule 2):

| Item | Class | Derived Basis (Zero Magic Numbers) | Telemetry | Backward Reduction / Rule-4 Plan |
| :--- | :--- | :--- | :--- | :--- |
| **`sleep_consolidation_input_signature` (`UMQ-1`)** | Derived memoization (`DR #64`) | Fact-buffer epoch/len + active `MacroNode::Call` multiset XORed into `last_completed_consolidation_key`. | `consolidation_node_evals`, `level2_promotions_committed` | Bit-identical on `golden_traces` (`palette_transfer_enabled == false`). |
| **Width/noise prequential diagnostic & shared horizon (`UMQ-2`, `DR #63(b)`/`#64`)** | Derived Scaling Law (replaces `W_diag=64`, Miller–Madow, `mi_threshold_bits`, `min_match_gain`) | Prequential KT/Dirichlet code-length test over $\mathbb{Z}_{2^k}$ ($\Delta L_{\text{preq}} > 0$) + shared $W_{\text{diag}}(k, m)$ applied identically across paired arms (`raw_C <= max(raw_A, raw_B)`). Locked Phase 1 (`DR #65`). | `CandidateUndecidable`, `eval_cap_exhausted`, `episode_envelope_exhausted` | Exact reduction at $K=1, \tau \le 3, k \in \{1, 2\}$, or Chief Scientist Rule-4 re-blessing with `m2a`–`m4c` proof. |
| **`k = 8` sensitivity (`UMQ-4`)** | Derived / compute audit | Audit algebraic exact sensitivity (`ADD`/`SUB`/`MUL`/`EQZ`) vs `EXACT_SENSITIVITY_MAX_BITS = 4` & `sensitivity_sample_count = 8`. | `sensitivity_node_evals`, `max_epistemic_mdl_err` | Bit-identical for $k \le 4$; zero drift at $k = 8$. |
| **`ring_fragment_trunc_lift` (`UMQ-5` W1)** | Derived homomorphism ([§2.4](foundational_research_charter_v3.md#24-width-as-a-research-axis)) | Syntactic ring-fragment gate (`{ADD, SUB, MUL, DELAY, SPLIT}`; rejects `EQZ`/`EXT` transitively) + `init & dst.mask()`. | `trunc_lifts_attempted`, `trunc_lifts_verified`, `trunc_lifts_rejected_non_ring` | Additive; inactive unless cross-width lifting invoked. |
| **`heterogeneous_width_enabled` & `Primitive::{Trunc, Ext}` (W2)** | Config (`false` default) + [§2.4](foundational_research_charter_v3.md#24-width-as-a-research-axis) | Runtime per-port/node `Width` tags; strict edge typing; uniform circuits keep `PALETTE_SIZE = 6`. | `width_type_violations`, `trunc_node_count`, `ext_node_count` | Bit-identical to uniform W1 and `golden_traces` when `false`. |
| **Seed governance (`3_400..=3_519`, `M5_*`)** | Pre-registered ([§2.8](foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)) | Seals `3_400..=3_519` (0b); blocks `4_200..=4_399`, `20_700..=20_799`, `60_300..=60_399`; opens `60_300..=60_399` (Ph 5); seals `20_700..=20_799` & `60_300..=60_399` (Ph 7a). | CLI refusal telemetry | Additive in [`src/stats.rs`](../src/stats.rs). |

### 6.1 Binding Dispositions (Rule 5, `DR #58`; required before `S4`)

Populate from `bindings_requiring_disposition` in `check_retained_baselines.py --require-clean` and M5 dev/conf `--binding-trace` (`scripts/binding_attribution.py`). Incomplete table blocks `S4`:

| Suite / bank | Counter | Total | Attribution (task × port × arm; solved/unsolved) | Disposition | Rationale or Derived Scaling Law owner + milestone |
| :--- | :--- | ---: | :--- | :---: | :--- |
| `m2a`–`m4c` retained suites | *(Phase 6/7)* | — | *(from `check_retained_baselines.py --require-clean`)* | Pending `S4` | Confirm `DR #59`/`DR #63` dispositions and `DR #63(b)`/`#64` discharge. |
| `verify-m5` dev + conf + holdout | *(Phase 6/7)* | — | *(from `binding_attribution.py --by task`)* | Pending `S4` | Chief Scientist records `(a)` or `(b)` per counter prior to `S4`. |

---

## 7. Phased Implementation Plan

### 7.1 Phase 0: Repository Distraction Cleanup & M5 Prep (`Phase 0a` + `Phase 0b`)

**Objective:** Archive or delete completed pre-M5 plans, intermediate WP2/WP3 dumps, stale status drift, obsolete one-off diagnostic scaffolding, and `~263 MB` of `/tmp/` transient data so M5 and future milestone agents operate distraction-free—while keeping canonical receipts, sealing `3_400..=3_519`, and landing the mandatory `UMQ-1` fix.

#### Phase 0a — Docs, Archives & Transient Data (`0` Rust Edits; `source_tree_fnv1a128` Unchanged)

| Action | Path(s) | Impact | Rationale & Provenance |
| :---: | :--- | ---: | :--- |
| **Archive** | `docs/pre_m5_noisy_robustness_plan.md` $\to$ `docs/archive/pre_m5_noisy_robustness_plan.md` | `40 KB` off root `docs/` | Completed `WP0`–`WP4` (`DR #64`). |
| **Archive** | `docs/evidence/pre_m5/wp4_disposition_memo.md` $\to$ `docs/archive/wp4_disposition_memo.md` | `38 KB` cold archive | Authoritative `DR #64` memo preserved cold; active spec is in this plan + `DR #64`. |
| **Delete** | `docs/evidence/pre_m5/wp2_budget_summary.md`, `docs/evidence/pre_m5/wp3_noise_summary.md`, empty `docs/evidence/pre_m5/` | `57 KB` removed | Intermediate dumps synthesized in `DR #64` & archived memo (`87c5d54`, `1e8bc07`); convert links to inline code spans. |
| **Compact** | [`docs/decision_records.md`](decision_records.md) | Drops 12 stub rows | Keep archive header + active `DR #63`–`#64` onward (`#51`–`#62` live in `docs/archive/decision_records_m4{b,c}.md`). |
| **Sync** | [`research_record.md`](research_record.md), [`README.md`](../README.md), [`parameter_inventory.md`](parameter_inventory.md), [`foundational_research_charter_v3.md`](foundational_research_charter_v3.md) | Removes drift | Condense `research_record.md` §5, update §6 (`DR #64`), add §7 pre-M5 summary; sync `README.md` (`verify_m4c`, `docs/evidence/m4c/`, `milestone_5_plan.md`); fix `parameter_inventory.md` archived pre-M5 link & §1.1 `src/verify_m4c/`; add `DR #64` to Charter header (§§0–10 verbatim). |
| **Clean `/tmp/`** | `/tmp/pre_m5_*`, `/tmp/arkhe_m0_closeout_*`, `/tmp/arkhe_r0_python_tests.log`, `/tmp/arkhe_test.log`, `/tmp/arkhe_wp0b_cli_*`, `/tmp/arkhe_phase0_golden`, `/tmp/arkhe_probes_*`, closed-swarm `/tmp/arkhe_swarm_*` & `/tmp/arkhe_watchdog_state_*.json` | `~263 MB` freed | Removes stale dumps/state; **never** touch the active M5 swarm's `/tmp/arkhe_swarm_<current_id>` or watchdog state. |

**Explicitly Retained (DO NOT DELETE):** All canonical holdout/closeout/witness files in `docs/evidence/{m3_v2,m4a,m4b,m4c}/`, `docs/archive/*`, `docs/retained_baselines.json`, `docs/size_budgets.json`, and `src/verify_m4b/{explore,pilot}.rs` (required by retained `verify-m4b`).

#### Phase 0b — Pre-M5 Scaffolding Retirement, M5 Seed Registration & `UMQ-1` Fix

1. **Retire `PreM5Diagnostic` scaffolding:** Delete `Commands::PreM5Diagnostic` ([`src/lib.rs`](../src/lib.rs)), `src/harness/pre_m5_{diagnostics,output}.rs`, `docs/manifests/pre_m5_diagnostic_manifest.json` (and empty `docs/manifests/`), `tests/pre_m5_diagnostics.rs`, and the `pre_m5_diag` branch in [`scripts/inspect_verify_json.py`](../scripts/inspect_verify_json.py) + `scripts/test_inspect_verify_json.py`. Hoist `symbol_epsilon_for_per_bit_q` (and inverse) into [`src/env/noise.rs`](../src/env/noise.rs). **Keep** `SourceAccountingAudit` (`src/harness/transfer_runner/audit.rs`, `tests/source_accounting.rs`, `tests/wp1a_source_telemetry.rs`) and `tests/paired_target_envelope.rs`.
2. **Seal `3_400..=3_519` & register M5 banks ([`src/stats.rs`](../src/stats.rs)):** Permanently close `3_400..=3_499` and `3_500..=3_519` (`allow_with_flag: false`), add `M5_EXPLORATORY_BLOCKED_BANKS` (`4_200..=4_399`, `20_700..=20_799`, `60_300..=60_399`), and update `tests/pre_m5_seed_guard.rs`.
3. **Fix `UMQ-1` (`DR #64` §5.5):** XOR `sleep_consolidation_input_signature()` (fact-buffer epoch/len + active `MacroNode::Call` multiset) into `last_completed_consolidation_key` ([`consolidation_ops.rs`](../src/structural/learner/consolidation_ops.rs) `99–108, 382–391`) + Level-2 regression test; re-certify `golden_traces` & `check_retained_baselines.py --require-clean`.

### 7.2 Phase-by-Phase Swarm Execution Schedule (One Commit Per Phase)

Per phase: fresh `implementer` (`< 180K` ctx, `0` compactions) $\to$ `python3 scripts/swarm_merge.py` $\to$ `codegraph index` $\to$ fresh diff-first `verifier` (`medium`, `<= 120K` target, `150K` ceiling) $\to$ `phase_hygiene.py`.

| Phase | Scope & Deliverables | Role / Effort | File Allowlist | Gate & Golden-Trace Rule |
| :---: | :--- | :---: | :--- | :--- |
| **0a** | **Repo Distraction Cleanup (§7.1):** Archive pre-M5 plan & WP4 memo; delete WP2/WP3 dumps; compact `decision_records.md`; sync `research_record.md`, `README.md`, `parameter_inventory.md`, Charter header; purge stale `/tmp/`. | `implementer` (`high`) | `docs/*`, `docs/archive/*`, `docs/evidence/pre_m5/*`, `README.md` | `check_doc_links.py`, `check_size_budgets.py`, `markdownlint-cli2`, Python `unittest`, `cargo check`; **`0` Rust edits**. |
| **0b** | **Scaffolding Retirement, M5 Seeds & `UMQ-1` (§7.1):** Hoist `symbol_epsilon_for_per_bit_q`; delete `PreM5Diagnostic` CLI/harness/manifest/tests & `inspect_verify_json.py` branch; seal `3_400..=3_519` & add `M5_EXPLORATORY_BLOCKED_BANKS`; land `consolidation_ops.rs` fix + test. | `implementer` (`high`) | `src/{lib,stats,stats_tests}.rs`, `src/env/noise.rs`, `src/harness/{mod,pre_m5_*}.rs`, `src/structural/learner/consolidation_ops.rs`, `docs/manifests/*`, `tests/pre_m5_*.rs`, `scripts/{inspect_verify_json,test_inspect_verify_json}.py` | `golden_traces` bit-identical; `cargo test --locked --lib`, `clippy -D warnings`, `fmt --check`; `check_retained_baselines.py --require-clean` (`m2a`–`m4c`); `codegraph index`. |
| **1** | **Derived Prequential Diagnostic & `k = 8` Sensitivity Audit (`UMQ-2`/`UMQ-3`/`UMQ-4`):** Chief Scientist (`DR #65`) locks prequential KT/Dirichlet diagnostic & shared horizon law (+ scoped `UMQ-3` corroboration preserving `0`-disagreement deduction). Worker implements in `growth/` & `metrics/`, audits $k = 8$ algebraic vs sampled sensitivity (`sensitivity.rs`), updates `parameter_inventory.md`. | `chief-scientist` (`high`) + `implementer` (`xhigh`) | `src/structural/growth/*`, `src/structural/sensitivity*.rs`, `src/structural/promotion/*`, `src/metrics/*`, `docs/{parameter_inventory,decision_records,milestone_5_plan}.md`, `tests/golden_traces.rs` *(Rule-4 only)* | `golden_traces` bit-identical **or** Chief Scientist Rule-4 derivation + `check_retained_baselines.py --require-clean`; $k \in \{1, 2, 4, 8\}$ unit tests (`0` drift). |
| **2** | **Phase W1 Suite ($k \in \{1, 2, 4, 8\}$), Bit-Sliced Encodings & Exploratory Sweep (`UMQ-4`):** Add $k \in \{1, 2, 4, 8\}$ generators + bit-sliced $k = 1$ counterparts & exact yardsticks (`src/env/`); build shared `src/harness/{width_tasks,width_runner}.rs` (`SourceAccountingAudit`); add `tests/m5_w1_tasks.rs`; run `0..=19` (`t_20 <= 30 min`) & `4_000..=4_099` (`Clean`, matched-$q$, $0 < q < 0.0251$, $k = 8$ audit; `/tmp/`). | `implementer` (`high`) | `src/env/*`, `src/harness/{mod,width_tasks,width_runner}.rs`, `tests/m5_w1_tasks.rs`, `docs/milestone_5_plan.md` | `golden_traces` bit-identical; `t_20 <= 30 min`; `0` `SproutBlockedMaxNodes`; exploratory tables recorded. *(Escalate on `H9` revisit.)* |
| **3** | **Ring-Fragment `TRUNC` Lifting (`H9` Part 2, `UMQ-5` W1):** Implement `lift_ring_fragment_trunc` ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$) over `{ADD, SUB, MUL, DELAY, SPLIT}` with unconditional transitive `EQZ`/`EXT` rejection (`mdl/palette.rs`, `proof_checker/`, `egraph/`); wire cross-width transfer (`width_runner.rs`); add `tests/m5_trunc_lifting.rs` (positive lifts + `adv_trunc_1..adv_trunc_6`). | `implementer` (`high`) | `src/metrics/mdl/*`, `src/structural/proof_checker/*`, `src/structural/egraph/*`, `src/harness/width_runner.rs`, `tests/m5_trunc_lifting.rs` | `golden_traces` bit-identical; `tests/m5_trunc_lifting.rs` 100% green (`0` cert/atomic/resat errors, `6/6` adversarial rejections). |
| **4a** | **Phase W2 Core Substrate (`UMQ-5` W2-I):** Add per-port/node `Width` metadata & `Primitive::{Trunc, Ext}` (`substrate/`), strict edge typing (`invariants.rs`), width-typed `eval.rs`/`sensitivity.rs`, per-port `Width` on `ForecastScorer`/`NullModel`/`mdl` ($\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$), width-typed `proof_checker`/`egraph` (rejecting `TRUNC` over `EXT`/`EQZ`). | `implementer` (`xhigh`) | `src/substrate/*`, `src/metrics/{null_model,point_forecast,mdl/*}.rs`, `src/structural/{economy,sensitivity,live}.rs`, `src/structural/proof_checker/*`, `src/structural/egraph/*` | `golden_traces` bit-identical (`heterogeneous_width_enabled == false`, `PALETTE_SIZE = 6`); strict typing & conservation `<= 1e-11` tests. |
| **4b** | **Phase W2 Growth, Pilot & Census (`UMQ-5` W2-II):** Extend `growth/` & `surgery/` for `TRUNC`/`EXT` sprouting/pruning; add mixed-width generators (`width_tasks.rs`/`width_runner.rs`); land `tests/m5_w2_heterogeneous.rs` (`adv_w2_1..adv_w2_4`); run `TRUNC` + W2 census on `4_100..=4_199` (`/tmp/`). | `implementer` (`xhigh`) | `src/structural/{growth,surgery,learner}/*`, `src/harness/{width_tasks,width_runner}.rs`, `tests/m5_w2_heterogeneous.rs` | `golden_traces` bit-identical; `tests/m5_w2_heterogeneous.rs` 100% green (`0` typing/proof/conservation errors); `t_20 <= 30 min`. |
| **5** | **Pre-Registration Lock (`G5.1`–`G5.5`, `DR #66`):** Escalate `<= 3 KB` packet + `4_000..=4_199` feasibility tables to Chief Scientist; lock `P_target`, margins, Option D tails; update `milestone_5_plan.md` & `parameter_inventory.md`; register `M5_HOLDOUT` (`60_300..=60_399`, `allow_with_flag: true` strictly for `verify-m5 --holdout`) in `stats.rs`; record `DR #66`. | `chief-scientist` (`high`) + `implementer` (`high`) | `src/{stats,stats_tests}.rs`, `docs/{milestone_5_plan,parameter_inventory,decision_records}.md` | `golden_traces` bit-identical; Rule-9 power `> 99.9%` at `N = 100`; `DR #66` committed before Phase 6. |
| **6** | **Registered `verify-m5`, Dev (`4_200..=4_399`), Conf (`20_700..=20_799`) & Pre-`S3`:** Add thin `src/verify_m5/` (`width_runner.rs`, `StratifiedGateAudit`, `SourceAccountingAudit`, Option D tails); wire `verify-m5` (`lib.rs`) & `tests/cli.rs`; run clean `0..=19`, `4_200..=4_399`, untouched `20_700..=20_799` (`/tmp/`), `binding_attribution.py`, `check_retained_baselines.py --require-clean`; request `S3`. | `implementer` (`high`) | `src/verify_m5/*`, `src/lib.rs`, `tests/cli.rs` | `verify-m5` passes `G5.1`–`G5.5` on dev & conf (`excluded_cases == 0`, finite tails); `check_retained_baselines.py --require-clean` passes `m2a`–`m4c` + `golden_traces`. |
| **7** | **Holdout (`60_300..=60_399`), Sealing & `S4` Closeout (`DR #67`):** *(After `S3`)* Run holdout once $\to$ `docs/evidence/m5/verify_m5_holdout_60300_60399.json` + witness `reusable_axiom_m5_trunc_witness.json`; **7a:** seal `60_300..=60_399` & `20_700..=20_799` (`allow_with_flag: false`), delete exploratory hooks, register `"m5"` in `retained_baselines.json`, complete §6.1 dispositions; **7b:** `check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m5/retained_baselines_closeout.json`, write `phase7_holdout_attainment.md`, update `milestone_invariants.md`, `research_record.md` & Charter §7, obtain `S4` (`DR #67`). | `implementer` (`high`) + `chief-scientist` (`high`) | `src/stats.rs`, `tests/cli.rs`, `docs/retained_baselines.json`, `docs/evidence/m5/*`, `docs/{milestone_5_plan,milestone_invariants,research_record,foundational_research_charter_v3,decision_records}.md` | Holdout passes `G5.1`–`G5.5` (`excluded_cases == 0`); post-seal baselines pass `m2a`–`m5` + `golden_traces`; §6.1 complete; doc/size/lint green. |

### 7.3 Swarm Execution, Context & Quota Playbook

Follow [`coordinator.md`](instructions/roles/coordinator.md) and [`antigravity.md`](instructions/harness/antigravity.md):

1. **Startup & CodeGraph:** Clean tree $\to$ `codegraph index /workspaces/arkhe && python3 scripts/swarm_merge.py --reindex-only --swarm-id <id>` $\to$ record quota (`swarm_watchdog.py`) $\to$ spawn `@monitor` (`--subphase monitor`) before Phase 0a; re-index after every symbol-changing merge.
2. **Context hygiene (`<= 120K` pre-code cap):** Obey File Allowlists; never read `docs/archive/*` or `src/verify_m{2a,2b,3,4a}/`; use CodeGraph (`maxFiles: 3..4`, `-p /workspaces/arkhe` in worktrees) before `read_file`; read `<= 40`-line slices in wide docs; inspect JSON/traces only via `inspect_verify_json.py` and `binding_attribution.py`.
3. **Foreground sweeps & verification:** Build `target/release/arkhe` once per commit, run foreground sweeps chained with summarizers (zero polling), hoist shared source & Arm-A trajectories in `width_runner.rs`, write intermediates to `/tmp/`, and reserve full `cargo test --locked && cargo test --locked --test golden_traces` for the fresh diff-first `verifier`.
4. **Quota (`W8`), lifecycle (`W9`) & hygiene:** Freeze spawns/Chief Scientist at `<= 22%`, pause (`TimerCondition: "never"`) at `<= 18%` (killing finished/`>= 200K` workers, `@monitor`, and `>= 180K` Chief Scientist before cooldown); run `phase_ledger.py set` & `phase_hygiene.py` at phase transitions; keep board posts `<= 3 KB` with line-1-only `@mention`.

---

## 8. User Sign-Off & Attainment Record

- **Pre-registration sign-off:** `Pending user approval`
- **Phase 0a/0b cleanup & `UMQ-1` commits:** `<To be filled>`
- **Phase 1 `UMQ-2`/`UMQ-3` Derived Scaling Law (`DR #65`) & Phase 2–4 census (`4_000..=4_199`):** `<To be filled>`
- **Phase 5 pre-registration lock (`DR #66`, `G5.1`–`G5.5`, `60_300..=60_399` registered):** `<To be filled>`
- **Retained-baseline gate (`python3 scripts/check_retained_baselines.py --require-clean`):** `<To be filled>`
- **Dev (`4_200..=4_399`) & 100-seed confirmation (`20_700..=20_799`) summary:** `<To be filled>`
- **100-seed single-shot holdout (`60_300..=60_399`) outcome:** `<To be filled>`
- **Binding dispositions (§6.1) complete:** `<Chief Scientist DR # / commit hash>`
- **Consumed holdout closure commit (`allow_with_flag: false` for `3_400..=3_519`, `20_700..=20_799`, `60_300..=60_399`):** `<To be filled>`
- **Source digest (`source_tree_fnv1a128`):** `<To be filled>`
- **Independent review status:** `Open`
