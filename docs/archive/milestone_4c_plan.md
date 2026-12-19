# Milestone M4c: Cross-Task Axiom Transfer & Level-2 Composition (`T4` / `H8`) — Execution & Pre-Registration Plan

**Date:** 2026-12-04  
**Status:** `Completed — S4 APPROVED (DR #63)` *(Single-shot `60_200..=60_299` passed `G4C.1`–`G4C.5` on clean `eefae81` under User/PI `S3`; `60_200..=60_299` and `20_600..=20_699` sealed; evidence in [`docs/evidence/m4c/`](../evidence/m4c/phase5_holdout_attainment.md))*
**Charter Links:** [Foundational Research Charter v3](../foundational_research_charter_v3.md), [Parameter Inventory](../parameter_inventory.md), [Research Record](../research_record.md), [Decision Records](../decision_records.md), [Repository Guidelines](../instructions/repo-common.md), [Scientific Integrity Rules](../instructions/scientific-integrity.md)
**M4b Handoff Baseline:** Clean post-refactor + `DR #59` 5-suite baseline receipt [`retained_baselines_pre_m4c_refactor.json`](../evidence/m4b/retained_baselines_pre_m4c_refactor.json) (`13620dc`, `27/27` gates passed, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`) and replayable Level-1 witness `m4b_f0f7c250777c612d` ([`reusable_axiom_m4b_witness.json`](../evidence/m4b/reusable_axiom_m4b_witness.json), checked in [`tests/m4b_pilot.rs`](../../tests/m4b_pilot.rs)).

---

## 1. Charter Hypotheses, Architectural Delta & Decision Rights

### 1.1 Hypotheses Tested (`H8`) & Explicit Non-Goals

- **Primary hypothesis ([Charter §6 H8](../foundational_research_charter_v3.md#6-hypotheses), [§3.2](../foundational_research_charter_v3.md#32-the-logical-layer-the-alchemy), [§4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms), [§5.3 T4](../foundational_research_charter_v3.md#53-tiers), [§7 M4c](../foundational_research_charter_v3.md#7-milestones)):**
  1. **Cross-task transfer beyond chance:** Derived axioms spontaneously discovered, formally verified, and compiled during wake–sleep consolidation on source task(s) transfer to unseen related generators in `T4` families—sprouted atomically in wake—and **shorten time-to-solution** versus both equal-compute Level-0 scratch (`Arm A`) and an equal-compute unrelated/shuffled-palette control (`Arm B`), at both uniform **$k = 1$ and $k = 2$** ([Charter §7](../foundational_research_charter_v3.md#7-milestones)).
  2. **Overcoming the combination barrier (Level 2):** Level-1 axioms learned independently on disjoint source families compose through explicit, port-canonicalized interfaces ([§4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms)) to solve composite `T4` targets faster than scratch/chance and compile into formally verified Level-2 derived axioms (`reuse_depth >= 2`, audited down to Level-0 primitives).
  3. **Bounded palette & negative-transfer containment:** Every carried axiom pays its uniquely-decodable $L(\text{palette})$ cost ([§3.4](../foundational_research_charter_v3.md#34-a-global-objective-for-the-local-economy)), charges full expanded Level-0 primitive evals during wake replay and live ticks (`1:1` Option 1 parity), and **retires via usage-based decay** ([§4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms)) when unused.
- **Explicit non-goals (deferred):**
  - Width scaling to $k \in \{4, 8\}$, graded-residual speedup over $k = 1$, and ring-fragment `TRUNC`/`EXT` lifting (`M5` / `H9`).
  - Interventional boundary actions (`M6` / `H10`) and substrate-encoded meta-rules ([§10](../foundational_research_charter_v3.md#10-long-term-horizon)).
  - Counting hand-planted or oracle-selected macros as spontaneous `H8`: M4b witness `m4b_f0f7c250777c612d` and synthetic macros are **apparatus controls only**, strictly excluded from the spontaneous `H8` numerator and denominator.

### 1.2 Verified Codebase Delta Entering M4c

1. **Palette drops on wake sprouting:** [`EditableCircuit::remap_or_retire_palette`](../../src/structural/surgery/editable/mod.rs) preserves `ActivePaletteRuntime` across excisions, but retires the palette to flat primitives whenever new nodes are sprouted (`editable.rs:449-450`). M4c must decouple a persistent verified `AxiomLibrary` from transient edits and add zero-state-leak cross-task handoff (`new_with_transferred_palette`).
2. **No atomic wake macro-sprouting:** [`CandidateMotif`](../../src/structural/growth/motifs/mod.rs) covers Level-0 motifs and delay rings only; wake growth cannot yet sprout a palette `MacroDef` atomically ([§4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms)).
3. **No Markov-blanket interface filter or usage retirement:** [`extract_seeded_host_cones`](../../src/structural/egraph/cones.rs) enforces `max_total_ports = 4` for single-task compression without Markov-blanket state-predictability filtering or channel-agnostic port normalization; unused entries never retire.
4. **No Level-2 hierarchical macro bodies (`reuse_depth >= 2`):** [`MacroDef`](../../src/metrics/mdl/mod.rs) holds only a flat Level-0 `Circuit`, and `palette_description_bits` does not encode acyclic calls to lower-level macros.
5. **No `T3a` spatial CA or `T4` task families:** [`GeneratorConfig`](../../src/env/tiers/mod.rs) covers `T1`, `T2`, `T3b`, `T3c`, not `T3a` or `T4`.

### 1.3 Decision Rights & Governance

Per [Charter §7.1](../foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights) and [scientific-integrity.md](../instructions/scientific-integrity.md) Rules 2–11:

- **Implementation Workers (`gemini-4-hydrogen-high` default; `gemini-4-hydrogen-xhigh` for Phases 2a–2b)** & **Watchdog (`monitor`, `gemini-4-hydrogen-high`)**: 2-strike failure bound; immediate stop on `SproutBlockedMaxNodes`; report all other bindings (`DR #58`) with per-task/port/arm attribution; never weaken assertions, alter generators, or mask counters.
- **Level 1 (`coordinator`, Senior Scientist Orchestrator):** Intra-phase/intra-milestone mechanistic fixes, harness alignment, trajectory hoisting, `W8` pre-emptive quota pause (`<= 15%`), `W9` checkpointing, and direct `git merge --ff-only` + `codegraph index`.
- **Level 2 (`chief-scientist`, `gemini-4-carbon-high`):** Phase 3 pre-registration lock (`G4C.1`–`G4C.5` thresholds & Rule-9 bounds), [`parameter_inventory.md`](../parameter_inventory.md) Derived Scaling Laws (zero magic numbers), Rule-4 golden re-blessing if ever needed, `DR #58` binding dispositions (§6.1), single-shot holdout authorization (`S3`), holdout failure adjudication, and `S4` closeout.
- **User (Principal Investigator):** Approves this plan and intervenes only if Charter-Core Invariants ([§§0–1](../foundational_research_charter_v3.md#0-purpose-in-one-paragraph), holdout isolation) or the overarching Charter goal are at risk.

---

## 2. Phase 0: Repository Cleanup & M4c Prep Plan (`0` Rust Behavior Changes)

**Objective:** Remove completed plans, superseded analyses, intermediate M4b working logs, and stale status contradictions that actively distract implementing agents from M4c and M5–M6, while keeping canonical receipts, `scripts/check_doc_links.py`, and `markdownlint-cli2` green.

### 2.1 Files to Delete (`~173 KB` / `~43K` Active-Search Distraction Tokens Removed)

All files below are completed and preserved verbatim in git history:

| Path to Delete | Size | Why It Distracts From M4c / M5–M6 | Durable Provenance Preserved In |
| :--- | ---: | :--- | :--- |
| `docs/pre_m4c_refactoring_plan.md` | `34 KB` | Completed (`R0`–`R5`, `13620dc`); triggers `arkhe-orchestrator` §1.1 pre-flight check and exposes superseded R5 waivers. | [`retained_baselines_pre_m4c_refactor.json`](../evidence/m4b/retained_baselines_pre_m4c_refactor.json) + `research_record.md` §2 |
| `docs/guardrail_telemetry_remediation_plan.md` | `16 KB` | Completed under `DR #58`–`#59`; `## 6. Pickup notes` ("resume at first incomplete R-G step") misleads workers. | [`decision_records.md`](../decision_records.md) (`DR #58`–`#59`) + [`research_record.md`](../research_record.md) §2 |
| `docs/evidence/m4b/blocker_conf_20300_20399.md` | `4.8 KB` | Resolved M4b Phase 4a blocker (`DR #54`); cites retired `explore-m4b` and deleted JSONs. | [`phase5_holdout_attainment.md`](../evidence/m4b/phase5_holdout_attainment.md) + `docs/archive/` |
| `docs/evidence/m4b/phase1_opportunity_census.md` | `20 KB` | Intermediate M4b census citing deleted `census-m4b` and deleted `census_dev_20_219.json`. | [`phase5_holdout_attainment.md`](../evidence/m4b/phase5_holdout_attainment.md) + `docs/archive/` |
| `docs/evidence/m4b/phase2_proof_deployment_pilot.md` | `16 KB` | Intermediate M4b pilot citing deleted `pilot-m4b` and deleted `pilot_smoke_0_19.json`. | [`phase5_holdout_attainment.md`](../evidence/m4b/phase5_holdout_attainment.md) + `docs/archive/` |
| `docs/evidence/m4b/phase3_exploratory_characterisation.md` | `44 KB` | Intermediate M4b Phase 3 dump citing deleted `explore-m4b` and deleted JSONs. | [`phase5_holdout_attainment.md`](../evidence/m4b/phase5_holdout_attainment.md) + `docs/archive/` |
| `docs/evidence/m4b/phase4_verification_pre_s3.md` | `38 KB` | Intermediate pre-S3 M4b log citing deleted dev/conf JSONs. | [`phase5_holdout_attainment.md`](../evidence/m4b/phase5_holdout_attainment.md) + `docs/archive/` |
| `scripts/rg4_study_batch.sh` | `1.0 KB` | Completed one-off R-G4 batch runner (`DR #59`). | `DR #59` in [`decision_records.md`](../decision_records.md) |

**Explicitly Retained (DO NOT DELETE):** `docs/evidence/m3_v2/verify_m3_holdout_50100.json`, `docs/archive/m3_v2_verdict.json`, `docs/evidence/m4a/{retained_baselines_closeout_3582242,verify_m4a_holdout_60000}.json`, `docs/evidence/m4b/{phase5_holdout_attainment.md,retained_baselines_closeout.json,retained_baselines_pre_m4c_refactor.json,reusable_axiom_m4b_witness.json,verify_m4b_holdout_60100_60199.json}`, and `docs/archive/*` (cold archive; never read during active M4c work—see §8).

### 2.2 Hot-Doc Decluttering, Script Generalization & Stale-Status Sync

Execute atomically in the single Phase 0 commit:

1. **Trim Hot [`docs/decision_records.md`](../decision_records.md):** Move completed rows `DR #51`–`#56` and later closed rows `DR #57`–`#62` to their corresponding archives, keeping concise stubs and full current records.
2. **Generalize Reusable Rule 5 Triage Scripts:** Rename `scripts/rg4_attribution.py` $\to$ `scripts/binding_attribution.py` and `scripts/rg4_compare.py` $\to$ `scripts/binding_compare.py`, updating docstrings for general `DR #58` `--binding-trace` triage in M4c+.
3. **Sync Stale Status Banners & Closed-Holdout Lists (Zero Normative Changes):**
   - [`foundational_research_charter_v3.md`](../foundational_research_charter_v3.md): Update header status (lines 3–5, currently stuck at M4b Phase 3/4) and §2.8 line 170 (`M4b+` $\to$ `M4c+`, noting `60100..=60199` & `20300..=20599` permanently closed). Keep §§0–6 and §§8–10 verbatim.
   - [`parameter_inventory.md`](../parameter_inventory.md): Remove stale `explore-m4a` mentions in §1.1, move retired `verify_m1`/`B5` profiler lines (`464–466`, `512–514`) to `docs/archive/parameter_changelog_m2_m4c.md`, and sync §1.1's closed-holdout list with [`HOLDOUT_BANKS`](../../src/stats.rs).
   - [`research_record.md`](../research_record.md): Drop link to deleted `guardrail_telemetry_remediation_plan.md` in §2 and add a 1-line pointer to [`retained_baselines_pre_m4c_refactor.json`](../evidence/m4b/retained_baselines_pre_m4c_refactor.json) (`13620dc`).
   - [`scientific-integrity.md`](../instructions/scientific-integrity.md) (Rule 7), [`milestone_plan_template.md`](../templates/milestone_plan_template.md) (§4), and [`arkhe-chief-scientist/SKILL.md`](../../.agents/skills/arkhe-chief-scientist/SKILL.md) (§2.1, §5): Sync closed-holdout lists (`10000..=10019`, `30000..=30019`, `40000..=40019`, `50000..=50019`, `50100..=50199`, `60000..=60099`, `60100..=60199`, `20300..=20599`) and mark M4b complete in Chief Scientist §5 Horizon Radar.
   - [`README.md`](../../README.md): Update Project Structure tree (remove deleted plans; list the archived M4c plan and active `scripts/`).
   - Convert links to the 5 deleted M4b intermediate `.md` files in `docs/decision_records.md`, `docs/evidence/m4b/phase5_holdout_attainment.md`, and `docs/archive/*.md` into inline code spans.
4. **Phase 0 Exit Gate:** `python3 scripts/check_doc_links.py`, `npx --no-install markdownlint-cli2 'README.md' 'docs/**/*.md' '.agents/**/*.md'`, `python3 -m unittest discover -s scripts -p "test_*.py"`, `cargo check --locked --all-targets`, empty `git diff --stat -- src/` (`source_tree_fnv1a128` unchanged), and `codegraph index`.

---

## 3. Exploratory Characterisation & `T4` Task-Family Design (Phases 1–3)

Per [Charter §7.1](../foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights) and Rule 8, exploratory phases measure without gating; numeric `G4C.3`–`G4C.5` rates are locked in Phase 3 from measured `T4` baselines.

### 3.1 `T4` Task Families ([Charter §5.3](../foundational_research_charter_v3.md#53-tiers) & [§7](../foundational_research_charter_v3.md#7-milestones))

Every `T4` family runs at both **$k = 1$ and $k = 2$**, stratifies **`Clean` ($\varepsilon = 0.0$)** and **`Noisy` ($\varepsilon = 0.05$)** strictly, and exports exact [`FiniteStateSpec`](../../src/env/generator.rs) / [`PortLanguageOracle`](../../src/harness/oracle.rs) yardsticks ($C_\mu$, $h_\mu$, $L_{\text{sync}}$):

| `T4` Family | Charter §5.3 Anchor | Source Task(s) (Spontaneous Level-1) | Target Task(s) (Wake Reuse / Level-2) | Scratch (`Arm A`) Headroom Mechanism |
| :--- | :--- | :--- | :--- | :--- |
| **`T4_RhythmRecombination`** | *"channels recombining base rhythms"* | Multi-channel lag-redundant periodic motifs at $k = 1, 2$ (anchored to `Period6_LagRedundancy` / `MV_Periodic`) | Recombined targets using the shared delay-tap / rhythm kernel on permuted channels, shifted phase, or paired with an affine combiner | Scratch re-grows multi-delay chains across lag-deepening bands (`(3..=6]`); atomic macro sprout lands the tapped motif in 1 epoch. |
| **`T4_SharedTapLfsr`** | *"LFSRs with shared taps"* + T3c curriculum | Multi-view / curriculum stream exposing a recurring 2–3-tap linear parity/modular sub-block ($k = 1$ GF(2), $k = 2$ $\mathbb{Z}_4$) | Higher-tap LFSR / cross-channel linear recurrence combining the learned sub-parity tap block with an added tap/lag | Partial tap subsets earn weak/zero credit (Charter §5.3 parity barrier); sprouting the verified tap macro collapses the barrier. |
| **`T4_SpatialCA`** | *"CA rules with common neighbourhood logic"* + `T3a` | Spatially presented 1D CA row (`T3a_SpatialCA`, $K \in \{4, 5\}$ parallel boundary channels, periodic wrap): $k = 1$ GF(2) elementary kernel (Rule 90/60), $k = 2$ $\mathbb{Z}_4$ neighbourhood sum | Unseen CA rules on shifted cell indices sharing that neighbourhood kernel plus nonlinear gating (`EQZ`/`MUL`, e.g., Rule 150 / outer-totalistic $\mathbb{Z}_4$ rule) | Scratch rediscovers multi-channel neighbourhood logic across multiple epochs per rule/cell; port-canonicalized macro transfers directly. |
| **`T4_Level2Composite`** | [§3.2](../foundational_research_charter_v3.md#32-the-logical-layer-the-alchemy) Level-2 combination barrier | **Two disjoint source runs:** Source A (e.g., `T4_SpatialCA`/`T4_SharedTapLfsr` $\to$ Level-1 $M_1$) and Source B (modular `EQZ` / delay-tap source $\to$ Level-1 $M_2$) | Composite target requiring $M_1$ and $M_2$ composed via a shared interface ($M_2(M_1(\mathbf{x}), \mathbf{y})$ or stacked $M_1 + M_2$) | Directly tests cross-family combination: Arm C composes $M_1, M_2$ in wake and compiles a verified `reuse_depth >= 2` Level-2 macro in sleep. |
| **`T4_UnrelatedControl`** | Negative-transfer & retirement ([§4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms)) | Source from a structurally disjoint family (e.g., `T4_SpatialCA` $\to$ `T4_RhythmRecombination`) | Unrelated target with zero shared sub-structure | Verifies irrelevant axioms do not hurt convergence and retire cleanly after grace horizon, reclaiming $L(\text{palette})$. |

### 3.2 Three-Arm Equal-Compute Paired Transfer Protocol

Implemented in shared `src/harness/transfer_runner.rs` (reusing [`src/harness/`](../../src/harness/paired_runner.rs)—**never** cloning `verify_m4b/explore.rs`):

- **`Arm A` (Scratch Level-0):** Runs target from empty palette (`palette_transfer_enabled = false`), equal horizon $T_{\text{target}}$ and `TickBudget`.
- **`Arm B` (Unrelated / Shuffled-Palette Control — Chance Baseline):** Receives a matched-cardinality / matched-$L(\text{palette})$ library spontaneously learned on an unrelated source family, testing *"beyond chance"* transfer and usage-based retirement.
- **`Arm C` (Spontaneous Self-Learned Transfer — Charter `H8`):** Trains on source task(s) (wake + `S-A` sleep + M4b consolidation, zero planted macros), then transfers **only** the immutable verified `AxiomLibrary` (fresh circuit, economy, registers, and scorers—zero state leak) to the unseen target with `palette_transfer_enabled = true`.
- **Strict `Option 1` Equal Compute & Common Stream:**
  1. Every wake replay, sensitivity pass, and live tick of a `MacroNode::Call` charges its **full expanded Level-0 primitive count** (`expanded_body.node_count()`) at `1:1` (`ConsolidationWorkRates::canonical_v1`).
  2. Enforce exact horizon parity ($T_A = T_B = T_C$) and target raw-eval containment (`raw_target_evals_C <= raw_target_evals_A` Clean; `DR #55` causal containment Noisy).
  3. Report cumulative `(source + target)` work and break-even family size $m^*$ transparently alongside target-phase work.
  4. Score frozen terminal arms on one identical disjoint common stream (`M4C_COMMON_EVAL_STREAM_V1`, `W_warmup = 64`, `W_eval = 256`, horizons `[128, 256, 512]`) across all four terms of $L_{\text{epistemic}}$.

### 3.3 Required Exploratory Census Outputs (Before Phase 3 Lock)

1. **Source consolidation yield:** Spontaneous Level-1 macro rate per source family $\times k \times \text{regime}$, interface arity `(m, p)`, Markov-blanket rejections, and `consolidation_budget_exhausted`.
2. **Scratch (`Arm A`) headroom:** Target `t_lock_A` distribution and horizon solve rate confirming multi-epoch headroom.
3. **Paired transfer & Level-2 distributions:** Median/mean/p05/p95 of $\Delta t_{\text{AC}} = t_{\text{lock}}^{(A)} - t_{\text{lock}}^{(C)}$ and $\Delta t_{\text{BC}} = t_{\text{lock}}^{(B)} - t_{\text{lock}}^{(C)}$, `target_wake_macro_calls >= 1` rate, `reuse_depth >= 2` rate on `T4_Level2Composite`, and common-stream $L$ / KT regret tails.
4. **Negative-transfer & retirement diagnostics:** Unused-macro retirement rate and reclaimed $L(\text{palette})$ bits on `Arm B` / `T4_UnrelatedControl`, plus full `scripts/binding_attribution.py` breakdown (`DR #58`).

---

## 4. Pre-Registration Gate Architecture & Verification Ledger

Enforces [Charter §2.8](../foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate) (`StratifiedGateAudit`): `Clean` and `Noisy` strata never pooled (`enforce_pooled_cp = (banks > 1)`); pooled 99% Clopper–Pearson + 1% homogeneity; per-task FWER exact binomial lower-tail & homogeneity at $\alpha = 0.01 / M_{\text{stratum}}$; per-seed `Clean` conjunction; `excluded_cases == 0`; finite Option D `tail_metrics`. All numeric `P_target` thresholds and exact predicates below are **locked under [`DR #62`](decision_records_m4c.md#dr-62)** from disjoint `N = 200` Phase 3 baselines (`3_000..=3_199`, `7022187`, Rule-9 empirical power `> 99.9%` at $N = 100$ `5 × 20`).

### 4.1 Gate Definitions (`G4C.1`–`G4C.5`, Locked `DR #62`)

| Gate ID | Evaluated Strata (`M_clean`, `M_noisy`) | Locked `P_target` (`Clean` / `Noisy`) | Exact Case-Level Predicate & Universal Hard Invariants (`DR #62`, Zero Magic Numbers) | Rule-9 Empirical Power (`N = 100`, `5 × 20`) |
| :--- | :--- | :---: | :--- | :--- |
| **`G4C.1` Accounting, Isolation & Equal Compute** | All `20` `T4` tasks (`M_clean = 10`, `M_noisy = 10`) | **`1.0` / `0.98`** (`DR #55` causal split) | **Universal `1.0` hard invariants (`extra_ok` + tail checks):** (1) `excluded_cases == 0` (`sprout_blocked_max_nodes == 0` across Source A/B & Arms A/B/C); (2) `max_tick_diff == 0` (`ticks_A == ticks_B == ticks_C == target.horizon`); (3) `zero_subsidy_contained` (`raw_target_evals_C <= max(raw_target_evals_A, raw_target_evals_B)`, `transfer_excess_over_max_ab == 0`); (4) `max_conservation_err <= 1e-11` (`M4C_CONSERVATION_TOL`); (5) `common_stream_digest_identical && common_eval_seed != seed`. **Case predicate:** universal invariants + `hindsight_wake_parity_ok` (`raw_B <= raw_A && raw_C <= raw_A`). | `Clean`: `exact_mode` (`1,000/1,000`), **`100.00%`**. `Noisy`: `k_fwer = 93/100`, `k_pool = 991/1,000`, **`100.00%`**. |
| **`G4C.2` Proof Soundness, Atomic Parity, DAG & Stale-Macro Discipline** | All `20` `T4` tasks (`M_clean = 10`, `M_noisy = 10`) + `m4c_pilot` controls | **`1.0` / `1.0`** | Across Source A/B & Arms A/B/C: `cert_failures == 0` (fresh `check_equivalence_certificate` on every archive), `atomic_vs_expanded_mismatches == 0` (live + common stream), `dag_violations == 0` (`callee_id < caller_id`), `register_aliasing_violations == 0`, `unretired_stale_macros == 0` (no unused macro idle `>= W_obs` surviving a sleep segment), **plus** `extra_ok`: `100%` pass on embedded M4b witness (`m4b_f0f7c250777c612d`), Level-2 control, `adv_1..adv_6` zero-mutation rejections, and `DR #61` 5 `ProvenIsomorphic` tamper checks. | `Clean` & `Noisy`: `exact_mode` (`1,000/1,000`), **`100.00%`**. |
| **`G4C.3` Spontaneous Transfer Speedup (`H8`)** | `M_clean = 7` Clean related; `M_noisy = 4` `k = 2` Noisy related *(all `16` related cells published)* | **`0.90` / `0.06`** + Noisy `CP99 >= 0.25` + `k1:clean` L2 `>= 0.90` | **Case predicate:** `arm_c.initial_palette_size >= 1 && arm_c.m4c.target_wake_macro_calls >= 1 && arm_c.locked_at_end && strict_beat_ab` (`t_lock_C < t_lock_A && t_lock_C < t_lock_B`). **`Clean` (`M = 7`):** `RhythmRecombination:k1/k2`, `SharedTapLfsr:k1/k2`, `SpatialCA:k1/k2`, `Level2Composite:k2:clean`, **plus** `extra_ok` on scoped 8th cell `Level2Composite:k1:clean` requiring `>= 0.90` (`CP99` when `banks > 1` or rate `>= 0.90`) with `two_family_composed && target_kt_regret_ca < 0.0 && delta_l_ac > 0.0`. **`Noisy` (`M = 4`):** all `4` `k = 2` related tasks (`SharedTapLfsr:k2`, `Level2Composite:k2`, `SpatialCA:k2`, `RhythmRecombination:k2`); at `P_target = 0.06` (`alpha = 0.0025`), `k_fwer = 1/100` rejects `0/100` on every family, **plus** `extra_ok` enforcing `pooled_multi_bank.pooled.lower_bound_99 >= 0.25` (`banks > 1`; `pooled_rate >= 0.25` when `banks == 1`). | `Clean`: `k_fwer = 80/100`, `k_pool = 649/700`, `k_conj = 97/100`, **`100.00%`**. `Noisy`: `[100%, 100%, 100%, 99.93%]`; pooled `CP99 >= 0.25` (`99.997%`). |
| **`G4C.4` Level-2 Cross-Family Composition (`H8`, §3.2)** | `T4:Level2Composite:k2:clean` (`M_clean = 1`), `T4:Level2Composite:k2:noisy` (`M_noisy = 1`) *(all `4` L2 cells published)* | **`0.90` / `0.10`** | **Case predicate:** `two_family_composed` (`active_distinct_source_families >= 2`) `&& strict_beat_ab && level2_promoted` (`level2_promotions_committed >= 1 && active_max_reuse_depth >= 2 && level2_min_net_savings_bits > 0.0`). *(Scoped `k = 1` cells published in `G4C.4` table, with `k1:clean` `two_family_composed >= 0.90` verified.)* | `Clean`: `k_fwer = 82/100`, `k_pool = k_conj = 97/100`, **`100.00%`**. `Noisy`: `k_fwer = 4/100`, `k_pool = 19/100`, **`99.93%`**. |
| **`G4C.5` Common-Stream Non-Inferiority & Retirement** | All `20` `T4` tasks (`M_clean = 10`, `M_noisy = 10`) | **`0.93` / `0.90`** | **Universal `1.0` hard invariant:** `common_stream_nonneg_mdl` across Arms A/B/C (`-1e-9` IEEE-754 guard). **Retirement helper:** `retired_if_populated(arm) = (arm.initial_palette_size == 0 \|\| arm.unrelated_entries_retired)`. **`Clean`:** `target_kt_regret_ca <= 1e-9 && arm_c_t_lock_regression == 0 && (!is_unrelated_control \|\| (retired_if_populated(arm_b) && retired_if_populated(arm_c) && arm_b.initial_palette_size >= 1 && arm_c.initial_palette_size >= 1))`. **`Noisy`:** `target_kt_regret_ca <= 0.05` (`== DEFAULT_M4A_NOISE_EPSILON`) `&& arm_c_t_lock_regression <= 256` (`== W_obs`) `&& (!is_unrelated_control \|\| (retired_if_populated(arm_b) && retired_if_populated(arm_c)))`, **plus** `extra_ok` requiring pooled Noisy-stratum `g4c5_regret_ca_p95 <= 0.05` (per-task `g4c5_regret_ca_p95` finite in Option D `tail_metrics`) and `extra_ok` requiring `UnrelatedControl:k2:noisy` unconditional `arm_b_unrelated_retired` rate `>= 0.90`. | `Clean`: `k_fwer = 84/100`, `k_pool = 949/1,000`, `k_conj = 99/100`, **`100.00%`**. `Noisy`: `k_fwer = 80/100`, `k_pool = 922/1,000`, **`> 99.99%`**. |

**Explicit `k = 1` Scientific Scope Ledger (`DR #62` §2 — Zero Hidden Cells; All `20` Tasks Executed & Published):**

1. **`T4:Level2Composite:k1:clean` (`Option 1` Equal-Compute Envelope Boundary on 3-Port Stacked Composition at $k = 1$):** `Arm C` spontaneously transfers both disjoint source libraries (`SpatialCA` + `SharedTapLfsr`), achieves `two_family_composed = 200/200` (`100.0%`), locks `2/3` target ports, and improves common-stream KT regret by `-1.8857` bits/tick (`+226.43` bits 4-term MDL on `200/200` seeds), while `Arm A` solves `0/3` ports and sets a small `4.41M` `k = 1` wake-eval cap (`eval_cap_exhausted = 200/200` before the 3rd port completes and enters Level-2 sleep folding). Retained strict `Option 1` equal-compute (`raw_C <= max(A, B)`) without magic budget inflation: `Level2Composite:k1:clean` is verified via `two_family_composed && target_kt_regret_ca < 0.0 && delta_l_ac > 0.0` at `>= 0.90`, while full 3-port `strict_beat_ab` & `level2_promoted` gate on `Level2Composite:k2:clean` (`200/200`) and `Level2Composite:k2:noisy` (`67/200`).
2. **`k = 1` Noisy Related Cells ($\varepsilon = 0.05$ Binary-Channel Capacity Floor):** At $k = 1$ ($1.0\text{ bit/symbol}$), symmetric substitution noise $\varepsilon = 0.05$ imposes binary Shannon entropy $H_2(0.05) = 0.2864\text{ bits/tick}$ (`28.6%` of single-port channel capacity, compounding to $H_2(1 - 0.95^3) = 0.591\text{ bits/tick}$ = `59.1%` across 3-input tap/CA motifs), preventing positive source net compression $B > 0$ and noisy lock certification at $k = 1$ (`0/200`), whereas at $k = 2$ ($2.0\text{ bits/symbol}$, noise floor `18.2%`) all `4/4` noisy related families achieve positive spontaneous transfer (`98.5%`, `33.5%`, `23.5%`, `7.0%`). Published across `G4C.3`/`G4C.4` tables as an exact information-theoretic SNR boundary (revisitable under `M5` multi-bit scaling $k \in \{1, 2, 4, 8\}$) and gated in `G4C.1`, `G4C.2`, and `G4C.5`.

### 4.2 Option D Finite Per-Task Tail Metrics (`tail_metrics`)

All tails recorded via `update_max_finite` / `update_min_finite` in [`src/stats.rs`](../../src/stats.rs) (`non_finite == 0`, zero `NaN`/`Infinity`/`null`):

- **`G4C.1`:** `sprout_blocked_max_nodes`, `g4c1_max_tick_diff`, `g4c1_max_conservation_err`, `g4c1_raw_ratio_c_max`, `g4c1_raw_ratio_c_p95`, `g4c1_transfer_excess_over_max_ab_max`, `g4c1_cumulative_source_plus_target_evals_mean`, `g4c1_breakeven_finite_cases`, `g4c1_breakeven_family_size_median` *(deterministic `-1.0` sentinel iff `g4c1_breakeven_finite_cases == 0`)*.
- **`G4C.2`:** `g4c2_max_cert_failures`, `g4c2_max_atomic_mismatches`, `g4c2_max_dag_violations`, `g4c2_max_register_aliasing_violations`, `g4c2_max_unretired_stale_macros`.
- **`G4C.3`:** `g4c3_source_promoted_episodes`, `g4c3_target_macro_sprouted_episodes`, `g4c3_beat_ab_episodes`, `g4c3_speedup_ac_median_ticks` *(`0.0` sentinel if `0` locked C episodes)*, `g4c3_speedup_ac_p05_ticks`, `g4c3_speedup_bc_median_ticks`, `g4c3_speedup_bc_p05_ticks`, `g4c3_max_t_lock_c` *(`horizon` if unlocked)*, `g4c3_max_t_lock_a` *(`horizon` if unlocked)*.
- **`G4C.4`:** `g4c4_two_family_composed_episodes`, `g4c4_level2_promoted_episodes`, `g4c4_max_reuse_depth`, `g4c4_level2_min_net_savings_bits` *(`0.0` sentinel if `level2_promoted_episodes == 0`, strict `> 0.0` whenever `level2_promoted_episodes > 0`)*, `g4c4_speedup_ac_median_ticks`.
- **`G4C.5`:** `g4c5_regret_ca_max`, `g4c5_regret_ca_p95`, `g4c5_delta_l_ac_p05`, `g4c5_arm_b_retired_episodes`, `g4c5_arm_c_retired_episodes`, `g4c5_unrelated_max_t_lock_regression`, `g4c5_final_palette_size_max`.

### 4.3 Disjoint Seed Bank Ledger & Retained-Baseline Gate

All sealed ranges in [`HOLDOUT_BANKS`](../../src/stats.rs) (`10_000..=10_019`, `30_000..=30_019`, `40_000..=40_019`, `50_000..=50_019`, `50_100..=50_199`, `60_000..=60_099`, `60_100..=60_199`, `20_300..=20_599`, and, after Phase 5a, `20_600..=20_699` and `60_200..=60_299`) stay permanently closed (`allow_with_flag: false`). M4c registers fresh disjoint ranges in [`src/stats.rs`](../../src/stats.rs) before Phase 1 runs:

| Stage | Seed Range (Inclusive) | Volume | Governance & Raw Output Policy |
| :--- | :---: | :---: | :--- |
| **Fast dev smoke** | `0..=19` | `1 × 20` | Non-confirmatory; `t_20` runtime extrapolation (`<= 30 min` gate). Output in `/tmp/`. |
| **Exploratory census & Phase 3** | `3_000..=3_199` | `10 × 20` (`200`) | Disjoint from all `0..=2_619` banks. Unconditionally blocks `3_200..=3_399`, `20_600..=20_699`, `60_200..=60_299`, and `HOLDOUT_BANKS`. Output in `/tmp/`. |
| **Locked development (Phase 4)** | `3_200..=3_399` | `10 × 20` (`200`) | Post-`DR #60` locked `verify-m4c` development checks. Output in `/tmp/`. |
| **Fresh confirmation (`S3` precondition)** | `20_600..=20_699` | `5 × 20` (`100`) | Untouched during dev; run once on clean `S3`-candidate commit (`git_dirty: false`). Permanently sealed (`allow_with_flag: false`) once consumed. Output in `/tmp/`. |
| **Single-shot holdout (`S4` precondition)** | `60_200..=60_299` | `5 × 20` (`100`) | Registered `allow_with_flag: true` at Phase 3 lock; run **once** ONLY after `S3` (`--holdout --banks 5 --seed-offset 60200 --seeds 20`); permanently closed (`allow_with_flag: false`) in `Phase 5a`. Archived at `docs/evidence/m4c/verify_m4c_holdout_60200_60299.json`. |

**Mandatory Retained-Baseline Gate (`S3` & `S4`):** `python3 scripts/check_retained_baselines.py --require-clean` must pass on a clean git tree (`all_passed: true`, `git_dirty: false`, `golden_traces` bit-identical, `excluded_cases == 0`, `sprout_blocked_max_nodes == 0`, finite tails—never `--fast`, `--skip-golden`, or prose-only claims).

---

## 5. Kill & Revisit Criteria ([Charter §7](../foundational_research_charter_v3.md#7-milestones) & Rule 11)

> [!IMPORTANT]
> A kill or revisit outcome is a valid scientific result. Record it in [`blocker_report.md`](../templates/blocker_report.md) and escalate to Chief Scientist—never weaken tasks, lower macro prices, plant answers, or tune magic numbers.

1. **No transfer beyond chance (`Charter §7` M4c kill/revisit trigger):** If Arm C fails to shorten time-to-solution over Arm A and Arm B across `T4` families, stop and **revisit interface identification ([Charter §4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms))** (Markov-blanket boundary test, port canonicalization, or wake macro binding), not thresholds or prices.
2. **Source consolidation drought:** If Phase 1 shows zero spontaneous verified Level-1 axioms on proposed `T4` sources under `Option 1` metering, stop before Phase 2b/3 and diagnose interface extraction vs. source structure vs. headroom; never substitute planted macros into spontaneous `H8`.
3. **Combination barrier unresolved:** If `G4C.3` passes while Level-2 combination (`G4C.4`) fails, publish both verdicts honestly and escalate to Chief Scientist for an architectural ruling or sub-milestone split (`M4c-1` / `M4c-2`).
4. **Soundness, conservation, or compute breach:** Any certificate failure, cyclic DAG, register aliasing, conservation drift `> 1e-11`, uncharged macro eval work, or `SproutBlockedMaxNodes > 0` blocks acceptance.

---

## 6. Parameter Inventory Changes & Rule 5 Binding Dispositions

Every new or evolved parameter enters [`docs/parameter_inventory.md`](../parameter_inventory.md) with zero magic numbers (Rule 2). Default `palette_transfer_enabled = false` keeps `golden_traces` and `M2a`–`M4b` bit-identical:

| Item | Class | Derived Basis (Zero Magic Numbers) | Telemetry | Backward Reduction |
| :--- | :--- | :--- | :--- | :--- |
| **`palette_transfer_enabled`** | Config (`false` default) | Opt-in toggle for persistent `AxiomLibrary`, wake `MacroNode::Call` sprouting, and usage retirement. | `macro_sprout_attempts`, `macro_sprout_accepted`, `target_wake_macro_calls` | Bit-identical to M4b when `false`. |
| **Markov-blanket boundary rule** | Derived ([§4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms)) | Reuses `max_total_ports = 4` (`DR #53`); requires `m + p < node_count`, port-canonicalized inputs/outputs, and port-determined internal state (zero hidden external feedback). | `cones_rejected_markov_blanket` | Applied to transferable library admission only; `verify-m4b` unchanged. |
| **Hierarchical Level-2 `MacroDef` & `reuse_depth`** | Derived MDL ([§3.4](../foundational_research_charter_v3.md#34-a-global-objective-for-the-local-economy)) | Acyclic DAG (`callee_id < caller_id`) in [`src/metrics/mdl/mod.rs`](../../src/metrics/mdl/mod.rs); `reuse_depth = 1 + max(callee.depth)`. | `max_reuse_depth`, `level2_promotions_committed` | Exact `0.0`-bit diff on empty / Level-1 palettes. |
| **Usage-based retirement grace (`W_retire`)** | Derived ([§4.4](../foundational_research_charter_v3.md#44-identifying-and-managing-derived-axioms)) | Reuses `W_obs = t_juv + 2 W_diag` (`256`); unreferenced macros (`active_call_count == 0`, no active Level-2 dependents) retire at sleep consolidation once idle `>= W_obs`, reclaiming exact `L(palette)`. | `palette_entries_retired`, `palette_bits_reclaimed` | Inactive when `palette_transfer_enabled == false`. |
| **Wake macro input binding** | Derived / search bound | Binds macro formal inputs `0..input_arity` from existing ranked `candidate_feature_cap = 6` features; charges full `body.node_count()` evals per replay. | `macro_candidate_evals`, `CandidateListTruncated` | Inactive when palette empty or toggle `false`. |
| **`M4C_HOLDOUT_BANK` (`60_200..=60_299`) & `M4C_EXPLORATORY_BLOCKED_BANKS`** | Pre-registered ([§2.8](../foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)) | Registered in [`HOLDOUT_BANKS`](../../src/stats.rs) (`allow_with_flag: true` at Phase 3; `false` at `S4` with `20_600..=20_699`). | CLI refusal | Additive in canonical `src/stats.rs`. |

### 6.1 Binding Dispositions (`DR #58`, Rule 5 — Required Complete Before `S4`)

Populate from `bindings_requiring_disposition` in `check_retained_baselines.py --require-clean` plus M4c dev/confirmation `--binding-trace` outputs (`scripts/binding_attribution.py`). Chief Scientist records **(a)** or **(b)** per counter before `S4`:

| Suite / Bank | Counter | Total | Attribution (task × port × arm; solved/unsolved) | Disposition | Rationale / Scaling Law Owner + Milestone |
| :--- | :--- | ---: | :--- | :---: | :--- |
| `m2a`–`m4b` retained suites | all bound counters | — | Unchanged from [`DR #59`](decision_records_m4c.md#dr-59) attribution; `verifier-p4` `--require-clean --rebuild` pass at `eefae81` | **(a)** | Carried forward from `DR #59`. |
| `verify-m4c` dev + conf + holdout | `sprout_blocked_max_nodes` / `replay_budget_exhausted` | `0` / `0` | Never bound (compute guardrail clean; `excluded_cases = 0`). | n/a | — |
| `verify-m4c` dev + conf + holdout | `candidate_list_truncated` | `296,671` | Binds on `100%` of `29,200` case×gate rows, passing and failing alike (`DR #32` ranked-feature search bound, `candidate_feature_cap = 6`). | **(a)** | Search bound shared by all arms; non-discriminating. Owner: Chief Scientist (`DR #63`). |
| `verify-m4c` dev + conf + holdout | `ring_period_bound` | `70` | `70` cases, all passing, all `T4:UnrelatedControl:k2:noisy` (control cell; no transferable structure expected). | **(a)** | Control cell; binding cannot convert a pass. Owner: Chief Scientist (`DR #63`). |
| `verify-m4c` dev + conf + holdout | `lag_horizon_bound` | `1` | `1` case, passing, `T4:RhythmRecombination:k1:noisy`. | **(a)** | Isolated, passing. Owner: Chief Scientist (`DR #63`). |
| `verify-m4c` dev + conf + holdout | `surgery_cap_exhausted` | `173` | `68` cases, all `T4:SharedTapLfsr:k2:noisy`; `271` passing vs `1` failing case×gate rows. | **(a)** | Effectively non-binding on outcome. Owner: Chief Scientist (`DR #63`). |
| `verify-m4c` dev + conf + holdout | `eval_cap_exhausted` / `episode_envelope_exhausted` on Clean, all `k = 1`, and `UnrelatedControl` cells | — | Bind on passing cases (H5 equal-compute caps); Clean strata `100%` on every gate. | **(a)** | Equal-compute parity caps per `DR #59` precedent. Owner: Chief Scientist (`DR #63`). |
| `verify-m4c` dev + conf + holdout | `eval_cap_exhausted` / `episode_envelope_exhausted` on k=2 Noisy related cells | `eval` `1,847,439` / `episode` `107,306` (all cells) | Failing `G4C.3` cases: `RhythmRecombination:k2:noisy` `381` (eval-bound `377`), `SpatialCA:k2:noisy` `309` (`299`), `Level2Composite:k2:noisy` `276` (`273`), `SharedTapLfsr:k2:noisy` `7` (`7`); eval cap binds on `98.1%` of all failing vs `79.5%` of all passing case×gate rows. | **(b)** | Extends Chief Scientist ruling #12 (`DR #62` Option A addendum). No paired budget-relaxation rerun rules the cap out as the Noisy k=2 limiter, so a Derived Scaling Law for Noisy-regime eval/envelope allocation is owed. Owner: Chief Scientist + structural-growth, **Milestone M5**. |

---

## 7. Phased Implementation Plan (One Commit Per Phase)

Each phase uses one fresh Hydrogen worker (`< 180K` ctx, `0` compactions) $\to$ `git merge --ff-only` $\to$ `codegraph index` $\to$ fresh diff-first verifier (`<= 120K` target, `150K` ceiling). Phase 2 splits into `2a`/`2b` to prevent `W9` bloat on core-engine edits.

| Phase | Scope & Deliverables | Effort Tier | File Allowlist | Gate & Golden Rule |
| :---: | :--- | :---: | :--- | :--- |
| **Phase 0** | **Repo Cleanup & Prep (§2):** Delete 2 completed plans, 5 intermediate M4b docs, `rg4_study_batch.sh`; archive `DR #51`–`#56`; rename `binding_{attribution,compare}.py`; sync Charter/Inventory/Skill/README status & holdout lists. | `hydrogen-high` | `docs/*`, `docs/evidence/m4b/*`, `scripts/rg4_*`, `.agents/skills/arkhe-chief-scientist/SKILL.md`, `README.md` | `check_doc_links.py`, `markdownlint-cli2`, Python `unittest`, `cargo check`; **`0` Rust edits** (`source_tree_fnv1a128` unchanged); `codegraph index`. |
| **Phase 1** | **`T3a` Spatial CA + `T4` Families & Census:** Add `T3a_SpatialCA` ([`tiers.rs`](../../src/env/tiers/mod.rs)), exact oracle export, `src/harness/t4_tasks.rs` (5 families, $k = 1, 2$ Clean/Noisy, $\ge 2$ grounded motif channels + 2-stage multi-epoch targets), `M4C_EXPLORATORY_BLOCKED_BANKS` ([`stats.rs`](../../src/stats.rs)), `tests/m4c_tasks.rs`; run census (`0..=19` `t_20` $\to$ `3_000..=3_199` in `/tmp/`) measuring Arm A headroom & source consolidation yield; record `DR #60` (Option C sequencing). | `hydrogen-high` | `src/env/{tiers,generator}.rs`, `src/harness/{mod,t4_tasks,oracle}.rs`, `src/stats.rs`, `tests/m4c_tasks.rs`, `docs/{decision_records,milestone_4c_plan,parameter_inventory}.md` | `golden_traces` bit-identical; `cargo test --locked --lib`, `--test m4c_tasks`, `clippy -D warnings`, `fmt --check`; Clean source 0-yield stop waived in Phase 1b per `DR #60` Q3 until Phase 2a lands. |
| **Phase 2a** | **Core Engine I — Persistent `AxiomLibrary`, Markov Blanket, Level-2 MDL, Retirement & `DR #60` Source Consolidation:** Decouple persistent `AxiomLibrary` in [`editable.rs`](../../src/structural/surgery/editable/mod.rs)/[`palette.rs`](../../src/structural/surgery/palette.rs) so sprouts & prunes preserve calls/palette; add `new_with_transferred_palette`; add Markov-blanket + port-canonicalization filter ([`cones.rs`](../../src/structural/egraph/cones.rs)); add acyclic Level-2 `MacroDef` + backward-reducing `L(palette)` + `reuse_depth` ([`mdl/mod.rs`](../../src/metrics/mdl/mod.rs), [`proof_checker/mod.rs`](../../src/structural/proof_checker/mod.rs)); add derived `W_obs` retirement; implement `DR #60` Q1+Q2 (`require_nontrivial_h7 = false` + grounded-cone check, comparator-free grounded sleep Gate (i), source-episode compute metering) behind `palette_transfer_enabled == true`. | `hydrogen-xhigh` | `src/metrics/mdl/`, `src/structural/surgery/{editable,palette}.rs`, `src/structural/egraph/{mod,cones,extraction}.rs`, `src/structural/{proof_checker,promotion,sleep}.rs`, `src/structural/learner/{mod,consolidation_ops}.rs`, `src/harness/t4_tasks.rs` | `golden_traces` & `verify-m4b` bit-identical (`palette_transfer_enabled: false`); unit tests for `0.0`-bit reduction, DAG acyclicity, private registers, retirement bit-reclamation, and `ClassARepeat` equivalence certs; **mandatory post-Phase-2a Clean+Noisy `T4` source-yield gate (`> 0` yield, `SproutBlockedMaxNodes == 0`) before Phase 2b/3.** |
| **Phase 2b** | **Core Engine II — Atomic Wake Macro-Sprouting, Level-2 Sleep Composition & Pilot:** Add `CandidateMotif::MacroCall` atomic wake/redundancy sprouting (`src/structural/growth/`, [`growth_bridge.rs`](../../src/structural/learner/growth_bridge.rs)) charging full `body.node_count()` evals & exact conservation; enable Level-2 sleep composition over `MacroNode::Call` sites ([`explorer.rs`](../../src/structural/egraph/explorer.rs), [`promotion.rs`](../../src/structural/promotion/mod.rs), [`consolidation_ops.rs`](../../src/structural/learner/consolidation_ops.rs)); land `tests/m4c_pilot.rs` (M4b witness `m4b_f0f7c250777c612d` wake speedup control + Level-2 control + `adv_1..adv_6`). | `hydrogen-xhigh` | `src/structural/growth/{mod,motifs,sprout,sprout_comb,redundancy}.rs`, `src/structural/learner/{growth_bridge,consolidation_ops,wake}.rs`, `src/structural/egraph/explorer.rs`, `src/structural/promotion.rs`, `tests/m4c_pilot.rs` | `golden_traces` bit-identical; `tests/m4c_pilot.rs` 100% green (`0` atomic mismatches, `max_i4_err <= 1e-11`, `6/6` adversarial zero-mutation rejections, Level-2 & witness controls pass). |
| **Phase 3** | **Paired Transfer Harness, Characterisation (`3_000..=3_199`) & Lock (`DR #62`):** Implement `src/harness/transfer_runner.rs` (Arms A/B/C, source-library & Arm-A hoisting, `M4C_COMMON_EVAL_STREAM_V1`, `--binding-trace`) and `DR #61` `O(\|V\|+\|E\|)` `ProvenIsomorphic` + linear L2 reserve; run `0..=19` (`t_20`) $\to$ `3_000..=3_199` (JSON in `/tmp/`); escalate `<= 3 KB` packet to Chief Scientist to lock `G4C.1`–`G4C.5`, update [`parameter_inventory.md`](../parameter_inventory.md), register `60_200..=60_299` (`allow_with_flag: true`) in [`stats.rs`](../../src/stats.rs), and record `DR #62`. *(Kill/revisit stop if no transfer beyond chance.)* | `hydrogen-high` + `carbon-high` | `src/harness/{mod,transfer_runner}.rs`, `src/stats.rs`, `docs/{milestone_4c_plan,parameter_inventory,decision_records}.md` | `golden_traces` bit-identical; projected `200`-seed runtime `<= 30 min`; Chief Scientist `DR #62` lock committed before Phase 4. |
| **Phase 4** | **Registered `verify-m4c`, Locked Dev (`3_200..=3_399`), Confirmation (`20_600..=20_699`) & Pre-`S3`:** Add thin `src/verify_m4c/` (consuming `transfer_runner.rs`, `check_milestone_seed_range`, `StratifiedGateAudit`, Option D tails), wire `verify-m4c` ([`lib.rs`](../../src/lib.rs)) & guard tests ([`tests/cli.rs`](../../tests/cli.rs)); run clean-commit `0..=19`, `3_200..=3_399`, untouched `20_600..=20_699` (all in `/tmp/`), `binding_attribution.py`, and `check_retained_baselines.py --require-clean`; request `S3`. | `hydrogen-high` | `src/verify_m4c/*`, `src/lib.rs`, `tests/cli.rs` | `verify-m4c` passes `G4C.1`–`G4C.5` on dev & confirmation (`excluded_cases == 0`, finite tails); `check_retained_baselines.py --require-clean` passes (`27/27` + `golden_traces`, `git_dirty: false`). |
| **Phase 5** | **Single-Shot Holdout (`60_200..=60_299`), Sealing & `S4` Closeout:** *(After `S3` only)* Run holdout once $\to$ `docs/evidence/m4c/verify_m4c_holdout_60200_60299.json` + Level-2 witness `reusable_axiom_m4c_level2_witness.json`; in `5a` seal `60_200..=60_299` & `20_600..=20_699` (`allow_with_flag: false`), delete any temporary exploratory hooks, register `"m4c"` in [`retained_baselines.json`](../retained_baselines.json), complete §6.1 Binding Dispositions; in `5b` run `check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m4c/retained_baselines_closeout.json`, write `phase5_holdout_attainment.md`, update `research_record.md` & Charter §7, obtain `S4` (`DR #63`). | `hydrogen-high` + `carbon-high` | `src/stats.rs`, `tests/cli.rs`, `docs/retained_baselines.json`, `docs/evidence/m4c/*`, `docs/{research_record,foundational_research_charter_v3,decision_records}.md` | Holdout passes `G4C.1`–`G4C.5` (`excluded_cases == 0`); post-seal baselines pass all 6 suites (`m2a`–`m4c`); §6.1 complete; `check_doc_links.py` & `markdownlint-cli2` green. |

---

## 8. Agent Execution & Token-Efficiency Playbook

In Milestone M4b, **cached input (`257.73M`) was `22.5×` larger than uncached input (`11.44M`)**: early context bloat replays on every turn and accelerates compaction. Every agent working on M4c must apply these rules:

### 8.1 Context & Navigation Hygiene (`<= 120K` Pre-Code Exploration Cap)

1. **Obey your phase's File Allowlist (§7):**
   - **Never open `docs/archive/*` (`346 KB`)** during M4c unless tracing a specific `DR #` anchor via `rg -n` + a `<= 40`-line slice.
   - **Never read `src/verify_m2a/`, `src/verify_m2b/`, `src/verify_m3/`, or `src/verify_m4a/`**—M4c plugs into [`src/harness/`](../../src/harness/paired_runner.rs) and [`src/stats.rs`](../../src/stats.rs).
   - **Never full-read `*_tests.rs` or `tests.rs` files** to understand production logic; read production modules only and append new tests at the bottom or in `tests/m4c_*.rs`.
2. **Worktree-safe non-truncating CodeGraph-first lookups:** Query Lazy MCP `codegraph_explore` with **`maxFiles: 3` or `4`** and **`1–3` symbol names** (when available) or CLI **`codegraph explore -p /workspaces/arkhe --max-files 3 "<symbols>"`** before `read_file`. Always pass **`-p /workspaces/arkhe`** from `workspace: "share"` git worktrees (since `.codegraph/` is gitignored and absent in worktree CWDs). Treat returned CodeGraph source blocks as already read—do not re-read those lines.
3. **Wide-line Markdown slicing:** On [`foundational_research_charter_v3.md`](../foundational_research_charter_v3.md) or [`parameter_inventory.md`](../parameter_inventory.md), locate target lines with `rg -n` and read `<= 40`-line slices.
4. **Never ingest raw JSON or JSONL dumps:** Never `read_file` or `cat` verification JSONs or `--binding-trace` JSONLs, and never write ad-hoc inline Python heredocs. Always use:
   - `python3 scripts/inspect_verify_json.py <report.json> --tails [--task <substr>]`
   - `python3 scripts/binding_attribution.py <trace.jsonl> --by task`
   - `python3 scripts/binding_compare.py <base_prefix> <variant_prefix>`

### 8.2 Compute, Harness & Verification Efficiency

1. **Hoist shared trajectories in `src/harness/transfer_runner.rs` (`2×–4×` M4c wall-clock savings):** Run source-task training + consolidation **once** per `(source_task, width, regime, seed)` and clone the read-only `AxiomLibrary` across all target tasks sharing that source; likewise hoist `Arm A` once per `(target_task, width, regime, seed)`. Always measure `t_20` on `0..=19` before `100`-/`200`-seed sweeps and stop if projected wall-clock exceeds `30 min` (`W6`).
2. **Build once, run foreground with chained summarizers (zero polling):** Never use `schedule` polling loops, `nohup ... &`, or `IsDaemon: true` for builds, tests, or sweeps (5-minute prompt-cache TTL turns periodic wakes into uncached full-history re-ingests). Build `target/release/arkhe` once per commit, run finite sweeps in the foreground (`IsDaemon: false`, generous `NotificationTimeoutSeconds`), and chain deterministic summarizers into one command:

   ```bash
   target/release/arkhe verify-m4c --banks 5 --seed-offset 20600 --seeds 20 \
     --binding-trace /tmp/m4c_conf.jsonl --output /tmp/m4c_conf.json \
     && python3 scripts/inspect_verify_json.py /tmp/m4c_conf.json --tails \
     && python3 scripts/binding_attribution.py /tmp/m4c_conf.jsonl --by task
   ```

3. **Deduplicated test ladder & `/tmp/` intermediates:** Iterate with targeted filters (`cargo test --locked --lib <filter>` / `--test m4c_pilot`); pre-commit worker gate runs `cargo test --locked --lib`, targeted `--test <phase_target>`, `cargo fmt --check`, and `cargo clippy --all-targets --all-features -- -D warnings` **once**, leaving the single authoritative full `cargo test --locked && cargo test --locked --test golden_traces` to the fresh diff-first verifier (`<= 120K` target, `150K` ceiling). Never run standalone `golden_traces` right after `check_retained_baselines.py --require-clean`. Write all intermediate smoke/dev/conf JSONs and traces to `/tmp/`.

### 8.3 Swarm Lifecycle, Addressing & Quota Hygiene

1. **Line-1-only `@mention` & `<= 3 KB` board posts:** Offload briefs/tables `> 2.5 KB` to `<artifact-dir>/scratch/brief_<phase>.md` or `docs/`; never write `@` mentions in prose or backticks.
2. **Effort tiering & `W9` checkpoints:** Spawn fresh workers (never `fork: "coordinator"`): `gemini-4-hydrogen-high` for Phases 0, 1, 3, 4, 5, verifiers, and monitor; `gemini-4-hydrogen-xhigh` strictly for Phases 2a–2b; `gemini-4-carbon-high` on-demand for Chief Scientist (`mentions_only: true`). Checkpoint and respawn fresh before compaction `#1` / `>= 300K` ctx.
3. **Cold-cache quota hygiene (`W8`) & CodeGraph freshness:** Freeze spawns and Chief Scientist wakes at **`<= 22%`** quota; pause at **`<= 18%`** (`TimerCondition: "never"`); kill finished/`>= 200K` workers, kill `@monitor` on every 5h pause (and on `[W9_MONITOR_RESET]` at `>= 40K` ctx) to respawn it fresh at `~12K`, and kill `>= 180K` Chief Scientist before a 5h cooldown. Run `codegraph index` immediately after every symbol-changing commit on `main` before spawning the verifier or next worker.

---

## 9. User Sign-Off & Attainment Record

- **Plan & Phases 0–3 sign-off:** Approved by User (2026-12-04, /swarm execute docs/milestone_4c_plan.md)
- **Phase 0 cleanup commit & clean doc/link gate:** `f675815`
- **Phase 1 `T4` census (`3_000..=3_199`) & Phase 2a/2b pilot (`tests/m4c_pilot.rs`) commits:** Phase 1 `50d9b82`, `d0e5d4d` (`DR #60` `8558139`); Phase 2a `88f8c8b`..`ec5e9fb`; Phase 2b `adb0e3f`..`5093c95`.
- **Phase 3 pre-registration lock (`DR #62`, `G4C.1`–`G4C.5`, `60_200..=60_299` registered):** Landed in Phase 3i (`DR #62`, `S4` closeout shifts to `DR #63`): R3 warmup envelope parity in `can_afford_extra_node_evals`, Rule-3 `excluded_pure_shift_cones` telemetry, suite-scoped `M4C_HOLDOUT` (`60_200..=60_299`, `allow_with_flag: true` strictly for `verify-m4c --holdout`), and locked `G4C.1`–`G4C.5` thresholds / Option D `tail_metrics` / `k = 1` scope ledger.
- **Phase 4 retained baselines (`check_retained_baselines.py --require-clean`), dev (`3_200..=3_399`) & confirmation (`20_600..=20_699`):** `4404502`..`eefae81` (`DR #62` Option A pooled-Noisy `G4C.5` p95 addendum). On clean `eefae81`: dev `10 × 20` and untouched confirmation `5 × 20` passed all five gates (`excluded_cases = 0`, `93` finite tail maps); `verifier-p4` passed `cargo test --locked` and `check_retained_baselines.py --require-clean --rebuild` (golden traces + `m2a`/`m2b`/`m3`/`m4a`/`m4b`). Digests in [phase5_holdout_attainment.md](../evidence/m4c/phase5_holdout_attainment.md).
- **Phase 5 `S3` authorization, single-shot holdout (`60_200..=60_299`), Level-2 witness & `S4` closeout (`DR #63`):** `S3` authorized by User/PI (2026-12-05) on `eefae81` with the Chief Scientist parked out of quota. Holdout passed `G4C.1`–`G4C.5` (`G4C.3` Noisy `160/400` CP99 `0.3430`; `G4C.4` Noisy `32/100` CP99 `0.2156`; `G4C.5` Noisy `992/1000` CP99 `0.9827`; Clean `100%`), `excluded_cases = 0`; Level-2 witness ([`reusable_axiom_m4c_level2_witness.json`](../evidence/m4c/reusable_axiom_m4c_level2_witness.json), `reuse_depth = 3`) independently re-verified in [`tests/m4c_pilot.rs`](../../tests/m4c_pilot.rs). `S4`: see `DR #63`.
- **Binding dispositions (§6.1) complete & consumed holdout closure (`allow_with_flag: false` for `20_600..=20_699`, `60_200..=60_299`):** §6.1 complete (accepted by User/PI as Level-2 authority); both ranges sealed in `Phase 5a`.
- **Final `source_tree_fnv1a128` & independent review status:** Post-seal closeout on clean `59b85e3` (`source_tree_fnv1a128 = 43355c1cde1e60b59f1fa75d5d1cbad1`) passed golden traces + `m2a`–`m4c` ([`retained_baselines_closeout.json`](../evidence/m4c/retained_baselines_closeout.json), `54e2747`). `S4` APPROVED by User/PI under `DR #63` (2026-12-05).
