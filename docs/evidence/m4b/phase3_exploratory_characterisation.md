# M4b Phase 3 Exploratory Paired A/B/C & Pre-Registration Characterisation Report

**Date:** 2026-11-27  
**Status:** **Locked (`DR #53`, `2026-11-27`)** — Option 1 strict raw wake-envelope parity ratified; `G4B.1`, `G4B.2`, `G4B.3`, `G4B.4a`, and `G4B.4b` thresholds locked in [Charter Appendix A](../../foundational_research_charter_v3.md#appendix-a-decision-record); Phase 4 authorized.  
**Scope:** Milestone M4b Phase 3 (§§3.1, 3.2, 4, 5, 6, 7 of [the M4b plan](../../milestone_4b_plan.md) and [Charter §§2.8, 3.1–3.4, 4.3–4.4](../../foundational_research_charter_v3.md)).  
**Provenance (`explore_dev_20_219.json`):** `schema_version = 1`, base `git_commit_sha = 94eea103457d8d40822548889992043e79fd5a85` (working tree `git_dirty = true`, uncommitted pending `DR #53` lock), `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, `cargo_lock_fnv1a128 = 8d29cd24b1fbdbb743cf5c0b3933b22d`, `axiom_set_version = "arkhe_level0_v1"`, exploratory build `source_tree_fnv1a128 = 864b944633cc7bcbe353e6bf817e8087`.  
**Artifacts:** [explore_smoke_0_19.json](explore_smoke_0_19.json) (`0..=19`, 20 seeds × 16 SP tasks × 3 arms = 960 arm runs) and [explore_dev_20_219.json](explore_dev_20_219.json) (`20..=219`, 10 × 20 = 200 seeds × 16 SP tasks × 3 arms = 9,600 arm runs).

---

## 1. Executive Summary & Phase 2 Coverage Root-Cause Resolution

1. **Runtime Gate & Accounting Cleanliness (`20..=219`):**
   - `0..=19` smoke completed in `t_20 = 45.831 s` (`2.292 s/seed`), projecting `458.313 s` (`~7.64 min`) for 200 seeds (well below the `<= 1800 s` / `30 min` gate).
   - `20..=219` exploratory sweep completed in **`467.884 s` (`7.80 min`, `2.339 s/seed`)** with **`all_invariants_passed = true`**, **`3,200 / 3,200` strict raw parity (`max_raw_ratio_C = 1.000000`, `max_tick_diff = 0`)**, `0` guardrail bindings (`SproutBlockedMaxNodes = 0`, `reserve_mismatch_floored = 0`), `0` `I2`/`I4`/`I6`/`I7` violations (`max I4 err = 1.31e-13 <= 1e-11`), `0` certificate failures across all installed macros, `0` sleep lock losses, `0` atomic-vs-expanded mismatches, and **`100%` passing external positive/negative controls**.
   - **Zero `NaN`, `Infinity`, or JSON `null`:** Every per-task Option D metric (`G4B.1`–`G4B.4`) emits finite extrema/quantiles using [`src/stats.rs`](../../../src/stats.rs) helpers, omitting conditional sample stats cleanly when `promoted_count == 0` while retaining unconditional finite `0.0` distributions.

2. **Root-Cause Diagnosis of Phase 2 §3.2 Item 3 Coverage Gaps ([`egraph.rs`](../../../src/structural/egraph.rs), [`promotion.rs`](../../../src/structural/promotion.rs), [`learner.rs`](../../../src/structural/learner.rs)):**
   - **`SP:MV_Lfsr:k1:clean`:** Phase 2 missed its sequential H7 pair because undirected cone seeding capped at `max_cones_per_root = 48` omitted depth `1..=6` / full backward cones and `Split`-branch unions, acyclic `Delay`s eagerly allocated unique `DelayPlaceholder`s filling the e-graph, and `rebuild` did not remap `class_derivations` roots. With those structural bottlenecks fixed cleanly (zero magic-number changes, `consolidation_enabled = false` untouched), `pilot-m4b` verified & promoted `20/20` (`B = +9.70 bits`) **when unbudgeted**, while **`explore-m4b` reveals a critical `G4B.1` headroom constraint**: in Arm B, `MV_Lfsr:k1:clean` spends `10,269,244` of Arm A's `10,346,812` wake evals on live+replay+sensitivity (`99.25%`), leaving only **`74,708` consolidation headroom (`0.72%`)** across the episode—enough to seed `4,781` cones/ep and verify 1 join (`200/200` proved), then cleanly triggering `consolidation_budget_exhausted` before extraction (`ext = 0`, `inst = 0`).
   - **`SP:MV_Lfsr:k2:clean` (`B = +111.02 bits` in Phase 1):** Confirmed to be a **Class (a) commutativity-permuted repeat**. Phase 1 [`subgraphs.rs`](../../../src/verify_m4b/subgraphs.rs) did not normalize commutative `Add` operands prior to key generation, whereas [`egraph.rs`](../../../src/structural/egraph.rs) (`C1_CommutativeOperandOrder` + port bijection) maps both arms to one canonical `Add(DLY^4(I0), DLY^2(I1))` form; `require_nontrivial_h7 = true` excludes it by rule (`0/200` promotions).
   - **`SP:MV_Periodic:k2:noisy` (`I0O2` 11-node 7-reg rings):** Previously missed when `48`-node BFS exhausted before closing the 11-node ring, and additionally suppressed by a latent Gate (i) bug in [`promotion.rs`](../../../src/structural/promotion.rs) that checked circuit-wide suspended comparators rather than comparators whose causal route touched the promoted region. Fixing full backward ring extraction and route-specific Gate (i) checking unlocks **`20/200` (`10.0%`) unconditional atomic promotions (`B = [144.16, 217.61, 236.21]` bits, `0` archive failures)**!
   - **2-Stage Diagonal-First Semantic Probe & Epoch Memoization:** Profiling the first `0..=19` metered run uncovered `48x` redundant $(m! \times p!)$ rollouts per multi-input cone (`~340K` evals/segment) plus redundant re-exploration across unchanged post-promotion sleep segments (`294,477` evals across 15 segments on `Period6:k1:clean`). Caching output permutations in memory, using a 1-rollout exact $S_m$-invariant diagonal pre-filter before $(m!)$ refinement (`0` false negatives), and skipping already-completed unchanged `(structure_epoch, comp_count, palette_len, promotions_committed)` tuples cut `Period6_LagRedundancy:k1:clean` consolidation work **`~10x`** (`294,477 -> 30,120` evals) and boosted `MV_Periodic:k2:noisy` and `Period6_LagRedundancy:k1:noisy` discoveries cleanly.

---

## 2. Apparatus, Paired Design, Logical Work Metering, & Common Evaluation Stream

1. **Seed-Bank Isolation (`check_explore_m4b_seed_range` in [`explore.rs`](../../../src/verify_m4b/explore.rs) & [`tests/cli.rs`](../../../tests/cli.rs)):**
   - Unconditionally rejects overlap with all M1–M4a closed holdouts (`10000..=10019`, `30000..=30019`, `40000..=40019`, `50000..=50019`, `50100..=50199`, `60000..=60099`) and M4b reserved development (`2220..=2419`), confirmation (`20300..=20399`), and M4b holdout (`60100..=60199`, registered in `HOLDOUT_BANKS` with `allow_with_flag: true` strictly for `S3`-authorized `verify-m4b`) before execution; `--holdout` is not accepted (`cli_explore_m4b_refuses_closed_holdouts_and_reserved_m4b_banks` passed).
2. **Paired Three-Arm Trajectory (`A`, `B`, `C`):**
   - **Arm A:** Wake-only (`SleepSchedule::None`, `consolidation_enabled = false`), executed to `horizon` (`8,000` SP, `2,000` `ChannelFault`), yielding `wake_total_node_evals` and pre-onset fork state right at the first `w_wake = 256` slot with a scoreable comparator.
   - **Arm B:** Canonical `S-A` (`SleepSchedule::ConsistencyOnly`, `consolidation_enabled = false`) forked identically pre-onset (`I2` verified) and bounded by `set_episode_node_eval_envelope(Some(wake_total_node_evals), Some(horizon))`.
   - **Arm C:** Canonical `S-A` (`SleepSchedule::ConsistencyOnly`, `consolidation_enabled = true`, `ExplorerConfig::default()`) forked identically to Arm B, bounded by the identical raw wake allowance (`wake_total_node_evals`), charging all consolidation work directly against `remaining_candidate_node_eval_budget()`. Zero-onset episodes and wake-only pruning count strictly as zero consolidation discoveries.
3. **Conservative `1:1` Logical-Work Conversion Rates (`ConsolidationWorkRates::canonical_v1` in [`egraph.rs`](../../../src/structural/egraph.rs)):**
   - Every Arm C consolidation primitive step converts deterministically at **`1:1` simulator/graph-op equivalence** (`cone_subset_visit_eval = 1`, `cone_extracted_node_eval = 1`, `composition_attempt_eval = 1`, `egraph_insert_eval = 1`, `egraph_union_eval = 1`, `egraph_match_attempt_eval = 1`, `egraph_match_apply_eval = 1`, `semantic_probe_node_eval = 1` per body-node step, `proof_checker_transition_node_eval = 1` per `(lhs+rhs)`-weighted bisimulation/valuation step, `live_state_search_node_eval = 1` per `(sub+host)`-weighted transition, `extraction_reencoding_graph_op_eval = 1` per node+edge op, `mdl_replay_node_eval = 1` per replay node step).
   - `ArkheLearner::raw_total_node_evals() = historical_node_evals + consolidation_node_evals` keeps pre-M4b `ComputeLedger` bit-identical when consolidation is disabled (`golden_traces` untouched) while halting consolidation cleanly (`consolidation_budget_exhausted`) whenever remaining headroom cannot cover the next step.
4. **Synchronised Common Evaluation Stream (`W_warmup = 64`, `W_eval = 256`, sensitivity `[128, 256, 512]`):**
   - Constructed **strictly post-freeze** from disjoint deterministic seed `fnv1a64("M4B_COMMON_EVAL_STREAM_V1", task.id, seed) != seed`, aligned across `horizon` sync steps (`0..task.horizon`), followed by `64` warm-up ticks flushing pipeline registers synchronously and `W_eval = 256` scoring ticks (`512` max for horizon sensitivity).
   - All 3 frozen terminal arms score the exact same `(clean, obs)` buffer using fresh `PointForecastScorer::new(width, econ_cfg.null_model)` models (`common_stream_digest_all_identical = true` across all `3,200/3,200` triplets; Arm C steps `ActivePaletteRuntime::step_atomic` in parallel with `ScalarState` expanded circuit, checking `0` mismatches in release!).
   - Reports all 4 exact MDL terms `L_palette`, `L_circuit|palette`, `L_facts|circuit`, `L_corroboration|circuit`, plus historical continuation score (`hist_delta_*`) for M4a continuity.

---

## 3. Aggregate Stratum Summary (`20..=219`, 200 Seeds per Task)

Strata remain strictly unpooled per [Charter §2.8](../../foundational_research_charter_v3.md) and Plan §3.1 (`fault_stress_*` isolates `ChannelFault` even under `Clean` regime):

| Stratum | Tasks | Ep | `G4B.1` Raw pass (`max dt`) | Max raw ratio `B / C` (`hist C`) | Exh ep (`C`) | `G4B.2` Cert fail / sleep lost / atom mis | `G4B.3` Inst (`Qual H7`, rate) | `dAC` mean `[min..max]` bits | `dBC` mean `[min..max]` bits | Neg tails `AC / BC` | Max regret `C-A / C-B` |
| :--- | ---: | ---: | :---: | :--- | ---: | :---: | :--- | :--- | :--- | :---: | :--- |
| `clean_sp` | 6 | 1200 | `1200/1200` (`0`) | `1.0000 / 1.0000` (`1.0000`) | 600 | `0 / 0 / 0` | `200` (`200`, `16.67%`) | `+6.356` `[0.00..+38.14]` | `+6.356` `[0.00..+38.14]` | `0 / 0` | `0.0000 / 0.0000` |
| `noisy_sp` | 6 | 1200 | `1200/1200` (`0`) | `1.0000 / 1.0000` (`1.0000`) | 182 | `0 / 0 / 0` | `34` (`34`, `2.83%`) | `+85.942` `[-2395.33..+1605.68]` | `+3.442` `[-45.70..+358.96]` | `147 / 1` | `2.1355 / 0.0000` |
| `fault_stress_clean` | 2 | 400 | `400/400` (`0`) | `1.0000 / 1.0000` (`1.0000`) | 0 | `0 / 0 / 0` | `0` (`0`, `0.00%`) | `-749.106` `[-1673.86..+96.47]` | `0.000` `[0.00..0.00]` | `210 / 0` | `0.0000 / 0.0000` |
| `fault_stress_noisy` | 2 | 400 | `400/400` (`0`) | `1.0000 / 1.0000` (`1.0000`) | 0 | `0 / 0 / 0` | `0` (`0`, `0.00%`) | `-14.327` `[-1163.37..+649.25]` | `0.000` `[0.00..0.00]` | `12 / 0` | `0.0000 / 0.0000` |

---

## 4. Per-Task Option D Finite Tail Characterisation (`20..=219`, 200 Seeds per Task)

### 4.1 `G4B.1` — Equal Compute, Strict Raw Parity, Logical-Work Breakdown & Isolation

All tasks achieved `200/200` `max_tick_diff = 0`, `raw_eval_diff_c_max <= 0`, `conservation_violations = 0` (`max I4 err <= 1.31e-13`), `i2_violations = 0`, `i6_violations = 0`, `i7_violations = 0`, and `guardrail_bound_cases = 0`. Mean eval components over `200` seeds:

| Task | Stratum | Raw `B` `[min..max]` | Raw `C` `[min,p95,max]` | `Wake A` mean | `C raw` mean (`live / rep / sens`) | `C cons` mean (`p95 / max`) | Exh ep (`cnt`) | `I4` max err | `p95 (max)` forgone `C` |
| :--- | :--- | :--- | :--- | ---: | :--- | :--- | :---: | ---: | ---: |
| `SP:MV_Periodic:k1:clean` | `clean_sp` | `[1.000000..1.000000]` | `[1.000000,1.000000,1.000000]` | `1,819,875.0` | `1,819,875.0` (`208.8k/694.6k/916.5k`) | `0.0` (`0.0 / 0`) | `200` (`3000`) | `6.37e-14` | `3840 (3840)` |
| `SP:MV_Lfsr:k1:clean` | `clean_sp` | `[0.992503..0.992503]` | `[0.999724,0.999724,0.999724]` | `10,346,812.0` | `10,343,952.0` (`443.7k/8.371M/1.454M`) | `74,708.0` (`74,708 / 74,708`) | `200` (`2200`) | `3.73e-14` | `3584 (3584)` |
| `SP:Period6_LagRedundancy:k1:clean` | `clean_sp` | `[0.601690..0.601690]` | `[0.581478,0.581478,0.581478]` | `2,477,427.0` | `1,440,569.0` (`118.0k/959.9k/332.6k`) | `30,120.0` (`30,120 / 30,120`) | `0` (`0`) | `5.46e-15` | `3648 (3648)` |
| `SP:MV_Periodic:k2:clean` | `clean_sp` | `[0.456364..0.456364]` | `[0.456672,0.456672,0.456672]` | `404,146,200.0` | `184,562,389.0` (`354.5k/180.4M/3.635M`) | `124,765.0` (`124,765 / 124,765`) | `0` (`0`) | `7.28e-14` | `3648 (3648)` |
| `SP:MV_Lfsr:k2:clean` | `clean_sp` | `[0.998249..0.998249]` | `[0.999761,0.999761,0.999761]` | `17,414,236.0` | `17,410,078.0` (`581.0k/11.77M/5.018M`) | `43,274.0` (`43,274 / 43,274`) | `200` (`2800`) | `1.31e-13` | `3584 (3584)` |
| `SP:Period6_LagRedundancy:k2:clean` | `clean_sp` | `[1.000000..1.000000]` | `[1.000000,1.000000,1.000000]` | `908,996.0` | `908,996.0` (`54.4k/595.4k/259.2k`) | `0.0` (`0.0 / 0`) | `0` (`0`) | `2.27e-15` | `0 (0)` |
| `SP:MV_Periodic:k1:noisy` | `noisy_sp` | `[0.837008..1.000000]` | `[0.839055,1.000000,1.000000]` | `5,360,975.4` | `5,349,037.3` (`132.1k/4.759M/452.8k`) | `4,919.4` (`16,551 / 41,361`) | `15` (`113`) | `4.59e-14` | `3840 (3840)` |
| `SP:MV_Lfsr:k1:noisy` | `noisy_sp` | `[0.622121..1.000000]` | `[0.622121,1.000000,1.000000]` | `7,198,400.8` | `7,114,605.5` (`216.5k/4.196M/2.699M`) | `3,575.8` (`0.0 / 424,861`) | `1` (`4`) | `3.32e-14` | `2890 (3840)` |
| `SP:Period6_LagRedundancy:k1:noisy` | `noisy_sp` | `[0.683738..1.000000]` | `[0.735572,1.000000,1.000000]` | `612,775.7` | `609,183.4` (`93.0k/206.2k/306.9k`) | `3,072.7` (`26,619 / 28,991`) | `101` (`1352`) | `1.39e-14` | `3584 (3648)` |
| `SP:MV_Periodic:k2:noisy` | `noisy_sp` | `[0.577443..1.000000]` | `[0.577443,1.000000,1.000000]` | `14,944,605.0` | `14,759,300.2` (`218.9k/11.07M/3.425M`) | `43,987.7` (`118,257 / 989,152`) | `65` (`697`) | `1.14e-13` | `3840 (3840)` |
| `SP:MV_Lfsr:k2:noisy` | `noisy_sp` | `[0.934238..1.000000]` | `[0.938632,1.000000,1.000000]` | `11,846,210.4` | `11,840,381.5` (`284.9k/9.038M/2.518M`) | `417.4` (`0.0 / 83,488`) | `0` (`0`) | `8.46e-14` | `0 (3136)` |
| `SP:Period6_LagRedundancy:k2:noisy` | `noisy_sp` | `[0.826770..1.000000]` | `[0.826770,1.000000,1.000000]` | `1,348,625.8` | `1,341,672.6` (`59.5k/758.6k/523.6k`) | `0.0` (`0.0 / 0`) | `0` (`0`) | `2.00e-14` | `512 (512)` |
| `SP:ChannelFault:k1:clean` | `fault_stress_clean` | `[0.769809..1.000000]` | `[0.769809,0.999948,1.000000]` | `10,559,838.2` | `10,481,347.3` (`69.7k/9.370M/1.041M`) | `205.1` (`0.0 / 41,010`) | `0` (`0`) | `1.61e-14` | `256 (256)` |
| `SP:ChannelFault:k2:clean` | `fault_stress_clean` | `[0.324796..0.825361]` | `[0.324796,0.793375,0.825361]` | `27,479,211.3` | `16,805,747.9` (`115.2k/15.08M/1.610M`) | `0.0` (`0.0 / 0`) | `0` (`0`) | `3.64e-14` | `464 (464)` |
| `SP:ChannelFault:k1:noisy` | `fault_stress_noisy` | `[0.316114..1.000000]` | `[0.316114,1.000000,1.000000]` | `8,607,196.7` | `8,323,973.5` (`46.6k/5.220M/3.057M`) | `0.0` (`0.0 / 0`) | `0` (`0`) | `7.96e-15` | `512 (768)` |
| `SP:ChannelFault:k2:noisy` | `fault_stress_noisy` | `[1.000000..1.000000]` | `[1.000000,1.000000,1.000000]` | `19,287,476.9` | `19,287,476.9` (`45.8k/16.59M/2.654M`) | `0.0` (`0.0 / 0`) | `0` (`0`) | `1.32e-14` | `0 (0)` |

*Note:* On `Period6_LagRedundancy:k1:clean` (`200/200` promoted), atomic macro execution reduces post-promotion wake evals from `2,477,427` to `1,440,569` (`raw_ratio_c = 0.5815`, saving over `1.03M` evals per seed even after paying `30,120` consolidation evals!).

**Arm C Consolidation Raw Operation Subtotals (summed over 200 seeds per active task):**

| Task | `cones_seeded` (`visited`) | `extracted_nodes` (`comp_att`) | `eg_ins / eg_uni` (`matches app/att`) | `probe_steps` (`ticks`) | `proof_steps` | `live_srch / mdl_rep / gchk` | `ext_ops` (`ext`) |
| :--- | ---: | ---: | :--- | ---: | ---: | :--- | ---: |
| `SP:MV_Lfsr:k1:clean` | `956,200` (`1,816,400`) | `4,877,800` (`12,800`) | `102,400 / 200` (`0 / 0`) | `8,122,400` (`1,258,000`) | `9,600` | `0 / 0 / 0` | `0` (`0`) |
| `SP:Period6_LagRedundancy:k1:clean` | `30,400` (`33,400`) | `101,400` (`12,800`) | `55,400 / 7,200` (`4,200 / 25,200`) | `443,5200` (`1,190,400`) | `344,000` | `177,000 / 793,600 / 13,600` | `21,000` (`600`) |
| `SP:MV_Periodic:k2:clean` | `123,600` (`254,400`) | `508,800` (`19,200`) | `162,600 / 9,200` (`0 / 0`) | `15,676,800` (`3,273,600`) | `8,322,000` | `0 / 0 / 0` | `0` (`0`) |
| `SP:MV_Lfsr:k2:clean` | `1,156,200` (`2,278,200`) | `6,084,600` (`0`) | `276,000 / 16,000` (`0 / 0`) | `0` (`0`) | `0` | `0 / 0 / 0` | `0` (`0`) |
| `SP:MV_Periodic:k1:noisy` | `12,491` (`22,430`) | `30,499` (`9,363`) | `18,395 / 1,517` (`1,202 / 10,318`) | `866,560` (`295,831`) | `2,188` | `642 / 19,968 / 355` | `453` (`10`) |
| `SP:Period6_LagRedundancy:k1:noisy` | `31,921` (`46,789`) | `122,796` (`3,936`) | `18,044 / 2,934` (`1,443 / 8,658`) | `317,181` (`82,939`) | `23,777` | `12,829 / 53,632 / 954` | `1,575` (`45`) |
| `SP:MV_Periodic:k2:noisy` | `113,651` (`255,768`) | `431,266` (`23,712`) | `199,198 / 28,058` (`25 / 8,179`) | `6,596,557` (`1,576,503`) | `195,300` | `809,842 / 242,688 / 4,584` | `2,371` (`30`) |

### 4.2 `G4B.2` & `G4B.3` — Sound Replacement, Rejections, H7 Discovery & Wake Lifecycle

Every task recorded **`total_certificate_failures = 0`**, **`lost_locks_sleep_b = 0`**, **`lost_locks_sleep_c = 0`**, **`max_output_mismatches_atomic_vs_expanded = 0`**, **`max_archive_replay_mismatches = 0`**, **`duplicated_support_violations = 0`**, **`state_map_violations = 0`**, **`rejected_gate2_fact_stats = 0`**, **`rejected_gate3_nonpositive_b = 0`**, **`rejected_gate3_data_invariant = 0`**, and **`rejected_gate4_causal_or_shared_state = 0`** across all `3,200` paired episodes:

| Task | Onset ep (`segs / skip`) | Prop (`cnt`) | Prov (`cnt`) | Inst (`cnt`) | Qual H7 (`rate`) | RejP / UnkP / G1 | Excl `ClsA / Triv / 1Stp` | Peak EG `(n,c)` | `p95` proof work | Cond `B` `[min,med,max]` (`n`) | Uncond `B` mean | Wake calls (`ticks`) | Med ticks `(birth / onset / promo / call)` |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :--- | :---: | ---: | :--- | ---: | ---: | :--- |
| `SP:MV_Periodic:k1:clean` | `200` (`3000/200`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 0` | `0 / 0 / 0` | `(0,0)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `194 / 512 / - / -` |
| `SP:MV_Lfsr:k1:clean` | `200` (`2800/600`) | `0 (0)` | `200 (200)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 0` | `22000 / 0 / 0` | `(256,256)` | `48.0` | none (`0`) | `0.000` | `0` (`0`) | `713 / 1024 / - / -` |
| `SP:Period6_LagRedundancy:k1:clean` | `200` (`3000/400`) | `200 (600)` | `200 (600)` | `200 (200)` | `200` (`100.0%`) | `0 / 0 / 0` | `21600 / 0 / 0` | `(149,128)` | `2605.0` | `[38.14,38.14,38.14]` (`200`) | `38.136` | `1,433,600` (`716,800`) | `267 / 768 / 768 / 768` |
| `SP:ChannelFault:k1:clean` | `200` (`200/1000`) | `0 (0)` | `1 (1)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 199` | `110 / 0 / 0` | `(256,255)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `713 / 1024 / - / -` |
| `SP:MV_Periodic:k1:noisy` | `198` (`2879/458`) | `3 (6)` | `4 (10)` | `3 (4)` | `3` (`1.50%`) | `0 / 0 / 383` | `5491 / 112 / 0` | `(256,256)` | `0.0` | `[2.68,3.02,38.14]` (`3`) | `0.411` | `15,998` (`7,999`) | `211 / 512 / 1536 / 1536` |
| `SP:MV_Lfsr:k1:noisy` | `62` (`393/5421`) | `0 (0)` | `3 (87)` | `0 (0)` | `0` (`0.00%`) | `77 / 1 / 373` | `313 / 0 / 0` | `(256,256)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `193 / 1280 / - / -` |
| `SP:Period6_LagRedundancy:k1:noisy` | `138` (`1523/3196`) | `15 (45)` | `15 (45)` | `11 (11)` | `11` (`5.50%`) | `0 / 0 / 75` | `1107 / 0 / 0` | `(149,131)` | `2586.9` | `[38.14,38.14,38.14]` (`11`) | `2.097` | `50,596` (`25,298`) | `550 / 1152 / 1024 / 1024` |
| `SP:ChannelFault:k1:noisy` | `44` (`60/1280`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 60` | `0 / 0 / 0` | `(0,0)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `193 / 768 / - / -` |
| `SP:MV_Periodic:k2:clean` | `200` (`3000/400`) | `0 (0)` | `200 (200)` | `0 (0)` | `0` (`0.00%`) | `200 / 0 / 0` | `63000 / 0 / 0` | `(271,256)` | `41610.0` | none (`0`) | `0.000` | `0` (`0`) | `255 / 768 / - / -` |
| `SP:MV_Lfsr:k2:clean` | `200` (`2800/600`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 0` | `0 / 0 / 0` | `(138,130)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `561 / 1024 / - / -` |
| `SP:Period6_LagRedundancy:k2:clean` | `0` (`0/6200`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 0` | `0 / 0 / 0` | `(0,0)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `- / - / - / -` |
| `SP:ChannelFault:k2:clean` | `200` (`400/800`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 400` | `0 / 0 / 0` | `(0,0)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `561 / 1024 / - / -` |
| `SP:MV_Periodic:k2:noisy` | `198` (`2558/1129`) | `22 (30)` | `24 (38)` | `20 (20)` | `20` (`10.00%`) | `9 / 0 / 726` | `15199 / 289 / 2` | `(325,256)` | `2200.0` | `[144.16,217.61,236.21]` (`20`) | `21.434` | `74,112` (`37,056`) | `278 / 768 / 1280 / 1280` |
| `SP:MV_Lfsr:k2:noisy` | `1` (`13/6175`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 0` | `212 / 0 / 0` | `(271,256)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `193 / 1792 / - / -` |
| `SP:Period6_LagRedundancy:k2:noisy` | `195` (`390/5420`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 390` | `0 / 0 / 0` | `(0,0)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `446 / 1024 / - / -` |
| `SP:ChannelFault:k2:noisy` | `0` (`0/1400`) | `0 (0)` | `0 (0)` | `0 (0)` | `0` (`0.00%`) | `0 / 0 / 0` | `0 / 0 / 0` | `(0,0)` | `0.0` | none (`0`) | `0.000` | `0` (`0`) | `- / - / - / -` |

*Notes:*

- `Period6_LagRedundancy:k1:clean` executes `1,433,600` atomic wake macro calls across `716,800` wake ticks (`200/200`, `2` calls/tick × `3,584` ticks), promoting deterministically on tick `768` (`first_wake_call = 768`, `0` refutations).
- On `SP:MV_Periodic:k1:noisy`, 3 seeds discovered H7 macros spontaneously (`B = +2.68, +3.02, +38.14` bits; `4` total macros), executing `15,998` atomic wake calls (`7,999` ticks).
- Across all `20..=219`, Gate (i) safely blocked `199 + 400 + 60 = 659` `ChannelFault` segments and `1,574` ungrounded/disagreeing `noisy_sp` segments; `9` + `77` + `200` semantic joins were safely refuted by `proof_checker`, and `1` (`MV_Lfsr:k1:noisy`) halted safely on `proof_unknown` with zero learner mutation.

### 4.3 `G4B.4` — Synchronised Common Stream 4-Term MDL (`L_A - L_C`, `L_B - L_C`), Regret & Continuity

All `3,200/3,200` triplets reported `common_stream_digest_all_identical = true`. Terminal oracle correctness on target port was `200/200` across every arm in all 14 non-`k2` fault tasks (and `193/200` on `ChannelFault:k2:noisy` uniformly across A/B/C, `0` locks lost):

| Task | Common `L_tot` `(A / B / C)` | `dAC = L_A - L_C` `[min,p05,med,mean,max]` (`neg`) | `dBC = L_B - L_C` `[min,p05,med,mean,max]` (`neg`) | `dAC` 4-term mean `(pal, cir, fac, cor)` | `dBC` 4-term mean `(pal, cir, fac, cor)` | Regret `C-A (C-B)` `[p95,max]` | Hist med `(AC / BC)` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `SP:MV_Periodic:k1:clean` | `501.14 / 501.14 / 501.14` | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,0.00,0.00,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:MV_Lfsr:k1:clean` | `1189.22 / 1189.22 / 1189.22` | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,0.00,0.00,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:Period6_LagRedundancy:k1:clean` | `243.84 / 243.84 / 205.70` | `[+38.14,+38.14,+38.14,+38.14,+38.14]` (`0`) | `[+38.14,+38.14,+38.14,+38.14,+38.14]` (`0`) | `(-64.36,+102.50,0.00,0.00)` | `(-64.36,+102.50,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `+38.14 / +38.14` |
| `SP:MV_Periodic:k2:clean` | `971.44 / 971.44 / 971.44` | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,0.00,0.00,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:MV_Lfsr:k2:clean` | `1517.97 / 1517.97 / 1517.97` | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,0.00,0.00,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:Period6_LagRedundancy:k2:clean` | `108.29 / 108.29 / 108.29` | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,0.00,0.00,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:MV_Periodic:k1:noisy` | `1205.44 / 823.37 / 822.22` | `[-16.92,0.00,+303.56,+383.21,+1019.23]` (`1`) | `[-0.00,0.00,0.00,+1.14,+153.56]` (`0`) | `(-0.57,+137.67,-3.36,+249.47)` | `(-0.57,+1.41,-0.46,+0.77)` | `[0.00,0.0501]` (`[0.00,0.00]`) | `+143.73 / 0.00` |
| `SP:MV_Lfsr:k1:noisy` | `1219.22 / 1217.66 / 1217.66` | `[0.00,0.00,0.00,+1.56,+202.68]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,+2.72,-0.51,-0.66)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:Period6_LagRedundancy:k1:noisy` | `374.15 / 419.35 / 417.72` | `[-193.70,-183.35,0.00,-43.57,+378.35]` (`96`) | `[0.00,0.00,0.00,+1.63,+38.14]` (`0`) | `(-2.25,+25.13,-96.27,+29.82)` | `(-2.25,+3.89,+0.40,-0.40)` | `[0.7238,0.7643]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:MV_Periodic:k2:noisy` | `1743.53 / 1679.16 / 1661.28` | `[-2395.33,-2031.45,+498.68,+82.25,+1605.68]` (`50`) | `[-45.70,0.00,0.00,+17.88,+358.96]` (`1`) | `(-13.44,+130.81,-318.40,+283.28)` | `(-13.44,+30.51,0.00,+0.81)` | `[1.9514,2.1355]` (`[0.00,0.00]`) | `+84.73 / 0.00` |
| `SP:MV_Lfsr:k2:noisy` | `1853.73 / 1853.73 / 1853.73` | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,0.00,0.00,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:Period6_LagRedundancy:k2:noisy` | `682.70 / 590.49 / 590.49` | `[0.00,+49.56,+93.23,+92.21,+154.87]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,+57.12,-392.24,+427.33)` | `(0.00,0.00,0.00,0.00)` | `[1.9920,2.0486]` (`[0.00,0.00]`) | `+58.58 / 0.00` |
| `SP:ChannelFault:k1:clean` | `1025.97 / 1009.43 / 1009.43` | `[-77.62,-0.94,0.00,+16.54,+96.47]` (`10`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,+64.98,-48.44,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:ChannelFault:k2:clean` | `1370.01 / 2884.76 / 2884.76` | `[-1673.86,-1669.55,-1614.80,-1514.75,-312.64]` (`200`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,-556.58,+0.07,-958.23)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `-573.40 / 0.00` |
| `SP:ChannelFault:k1:noisy` | `1102.46 / 1131.12 / 1131.12` | `[-1163.37,-456.36,0.00,-28.65,+649.25]` (`12`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,-16.73,-0.62,-11.31)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |
| `SP:ChannelFault:k2:noisy` | `1416.77 / 1416.77 / 1416.77` | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `[0.00,0.00,0.00,0.00,0.00]` (`0`) | `(0.00,0.00,0.00,0.00)` | `(0.00,0.00,0.00,0.00)` | `[0.00,0.00]` (`[0.00,0.00]`) | `0.00 / 0.00` |

### 4.4 Honest Empirical Status of Clean H5 (`L_A - L_C`) vs Incremental H7 (`L_B - L_C`)

1. **`clean_sp` (`1,200` episodes):** On every non-fault `clean_sp` task, Arm A (`WakeOnly`) and Arm B (`S-A`, consolidation off) reach identical terminal graphs and scores (`L_A == L_B`, `200/200` already oracle target-correct with `200/200` zero clean error). Consequently:
   - `L_A - L_C == L_B - L_C` everywhere in `clean_sp` (`0` negative tails, `0.0000` target prediction regret).
   - `Period6_LagRedundancy:k1:clean` attains `+38.1362 bits` (`200/200` unanimous, `+102.50` circuit bits minus `-64.36` palette bits, `0.00` data/corroboration delta) and `100%` of already-correct episodes satisfy `L_A - L_C >= +38.13 bits`.
   - On the remaining 5 `clean_sp` tasks under `G4B.1` strict raw parity (`MV_Lfsr:k1`, `MV_Periodic:k1/k2`, `MV_Lfsr:k2`, `Period6:k2`), `L_A - L_C = 0.00` (exact non-inferiority across `1,000/1,000` episodes, **not** strictly positive per-task across all 6 clean tasks). Per Chief Scientist **`DR #53`** (§6), strict Clean H5 superiority (`G4B.4b`) is locked specifically on `SP:Period6_LagRedundancy:k1:clean` while explicitly recording this `5/6` `0.00b` boundary under Option 1 raw wake-envelope parity (for example, `MV_Lfsr:k1:clean` proves its `+9.70 bits` H7 retiming join within `0.72%` wake headroom / `74.7k` evals and cleanly halts at `consolidation_budget_exhausted`).
2. **`noisy_sp` (`1,200` episodes):** Isolating `L_B - L_C` cleanly prevents `S-A` facts/corroboration pruning variance from contaminating H7 attribution:
   - `L_B - L_C` shows strictly non-negative median savings everywhere, positive mean incremental consolidation gains on all 3 active H7 tasks (`+1.14`, `+1.63`, `+17.88 bits`), and **exact zero target prediction regret (`max = 0.0000` across all 1,200 `noisy_sp` runs)**. Only `1/200` (`MV_Periodic:k2:noisy`, `-45.70`) showed a small structural difference downstream of an early consolidation wakeup, with `0` loss of oracle correctness.
   - By contrast, `L_A - L_C` (`+85.94 bits` mean) includes `+82.50 bits` of `S-A` pruning (`facts_forgone` up to `3,840`, driving up to `2.1355 bits` `C - A` target KT regret on ungrounded noisy restarts in `MV_Periodic:k2:noisy` and `Period6_LagRedundancy:k2:noisy` and `-193.70` p05 tails in `Period6:k1:noisy`) — proving Plan §3.1's requirement to evaluate `L_B - L_C` alongside `L_A - L_C`.
3. **`fault_stress` (`ChannelFault`):** Kept strictly separate outside SP strata (`L_B - L_C == 0.0000` on all 800 runs; Gate (i) rejects all `659` unsafe fault consolidation attempts cleanly, while `ChannelFault:k2:clean` isolates M4a `S-A` post-fault `L_A - L_B = -1,514.75 bits`).

---

## 5. Sensitivity Analysis & External Controls (Outside SP Denominators)

### 5.1 Common Evaluation Horizon Sensitivity (`W_eval in {128, 256, 512}`)

| Stratum (`episodes`) | `W_eval = 128` (`dAC / dBC` mean, `regCA/CB p95`) | `W_eval = 256` (Primary, `dAC / dBC` mean, `regCA/CB p95`) | `W_eval = 512` (`dAC / dBC` mean, `regCA/CB p95`) |
| :--- | :--- | :--- | :--- |
| `clean_sp` (`1200`) | `+6.356 / +6.356` (`0.0000 / 0.0000`) | `+6.356 / +6.356` (`0.0000 / 0.0000`) | `+6.356 / +6.356` (`0.0000 / 0.0000`) |
| `noisy_sp` (`1200`) | `+71.639 / +3.348` (`1.9510 / 0.0000`) | `+85.942 / +3.442` (`1.9345 / 0.0000`) | `+112.971 / +3.643` (`1.9066 / 0.0000`) |
| `fault_stress_clean` (`400`) | `-500.355 / 0.000` (`0.0000 / 0.0000`) | `-749.106 / 0.000` (`0.0000 / 0.0000`) | `-1245.868 / 0.000` (`0.0000 / 0.0000`) |
| `fault_stress_noisy` (`400`) | `-11.295 / 0.000` (`0.0000 / 0.0000`) | `-14.327 / 0.000` (`0.0000 / 0.0000`) | `-20.381 / 0.000` (`0.0000 / 0.0000`) |

- **`clean_sp` is identically invariant** across `W_eval in {128, 256, 512}` (`+6.356` bits, exact structural delta, `0.0000` data/corroboration delta, `0.0000` target regret), confirming zero data leakage or horizon inflation. `noisy_sp` and `fault_stress` scale monotonically with $W_{\text{eval}}$ purely through $L(\text{facts} \mid C)$ and $L(\text{corroboration} \mid C)$.
- **Interface & Budget Sensitivity Summary:** Phase 1 established `max_total_ports = 4` captures `99.7%` of all `ports <= 6` H7 opportunities ([`phase1_opportunity_census.md §4`](phase1_opportunity_census.md)). Under Phase 3 strict raw wake-envelope parity, `Period6_LagRedundancy:k1:clean` requires only `30,120` consolidation evals (`2.9%` of wake headroom `1,036,858`), whereas `Period6_LagRedundancy:k1:noisy` hits exhaustion on `101/138` onset runs (`p95 = 26,619`) and `MV_Lfsr:k1:clean` hits exhaustion on `200/200` runs at `74,708` evals.

### 5.2 Positive & Negative Controls (`all_passed = true`, Excluded from SP Denominators)

- **Phase 1 Structural/Semantic Suite ([`controls.rs`](../../../src/verify_m4b/controls.rs)):** `10/10` controls passed (`control_a1` `+294.576b`, `control_a2` `+132.334b`, `control_b` `-22.807b` rejected, `control_c` `x-y=y-x` `k=1` vs `(1,0)->1 vs 3` `k=2`, `control_d` overlap & external deps rejected).
- **Combinational Positive Control (`comb_distrib_k2`):** Promoted atomically with `B = +147.7770 bits` (`L_pal = 48.3892`, `L_circ: 590.8357 -> 394.6694`, `data_terms_invariant = true`, `16` wake ticks with `0` mismatches, `22` expanded evals/tick, `archive_recheck_passed = true`, `I4 err = 7.11e-15`).
- **Adversarial Zero-Mutation Rejection Probes (`6/6` passed):** `adv_a_sub_commutativity` (`k1=true, k2_refuted=true`), `adv_b_phase_shift_1tick` (`ResetBisimulation tick=0`), `adv_c_tampered_cert_and_ledger` (`cert_errs=1, ledger_errs=1`), `adv_d_shared_state_and_double_corr` (`shared_ok=true, dup_corr_ok=true`), `adv_e_nonpositive_b_and_single_call_debt` (`neg_b_rejected=true`), `adv_f_proof_budget_exhaustion_unknown` (`unknown_count=6, committed=0, susp_rejected=true`) — all with bit-exact zero mutation vs `consolidation_enabled = false`.
- **Paired Non-SP Episode Controls (`seed = 20`, `3/3` passed):**
  - `CT:CT1_ExogenousLfsr:k1:clean`: `ticks_diff = 0`, `raw_ratio_B/C = 1.0`, `promotions = 0`, `actual_segs = 0`, `delta_BC = 0.0`, `I4 err = 1.11e-14`.
  - `CT:CT2_RareEventCorrect:k1:clean`: `ticks_diff = 0`, `raw_ratio_B/C = 1.0`, `promotions = 0`, `actual_segs = 15`, `delta_BC = 0.0`, `I4 err = 3.27e-14`.
  - `CT:CT3_NoComparator:k1:clean`: `ticks_diff = 0`, `raw_ratio_B/C = 1.0`, `promotions = 0`, `actual_segs = 0`, `delta_BC = 0.0`, `I4 err = 1.82e-15`.

---

## 6. Locked `DR #53` Rule-9 Pre-Registration Gate Thresholds (`2026-11-27`)

To advance to **Phase 4 (`verify-m4b` on locked dev `2220..=2419`, confirmation `20300..=20399`, and `S3`-authorized holdout `60100..=60199`)**, Chief Scientist **`DR #53`** ([Charter Appendix A](../../foundational_research_charter_v3.md#appendix-a-decision-record)) locked the following falsifiable Rule-9 thresholds calibrated from `20..=219`:

| Gate | Locked Pre-Registered Criterion (Per-Stratum & Per-Task Option A+B+D) | `20..=219` Empirical Feasibility | `DR #53` Chief Scientist Ruling |
| :--- | :--- | :--- | :--- |
| **`G4B.1` Accounting & Isolation** | `clean_target_rate = 1.0`, `noisy_target_rate = 1.0`, `enforce_pooled_cp = true`; `max_tick_diff == 0`, `raw_ratio_B <= 1.0` & `raw_ratio_C <= 1.0` (`raw_eval_diff_C_max <= 0`), `max I4 <= 1e-11`, `i2 = i6 = i7 = conservation_violations = guardrail_bound_cases = 0`, `excluded_cases == 0` across SP (`Clean`, `Noisy`, `fault_stress`) & `3/3` `CT1..CT3` controls; Option D + `p95 facts_forgone` published. | **`3,200/3,200` (`100%`)** pass in `20..=219` (`max_raw_c = 1.000000`, `max I4 = 1.31e-13`), plus `3/3` `CT1..CT3` controls. | **Ratified Option 1 (Strict Raw Parity by Construction):** Keep Arm B & Arm C strictly bounded by `wake_total_node_evals` (`raw_ratio <= 1.0`, zero uncharged logical work). Do not add artificial common headroom in M4b. |
| **`G4B.2` Sound Replacement & Controls** | `clean_target_rate = 1.0`, `noisy_target_rate = 1.0`, `enforce_pooled_cp = true`; **`0`** installed certificate failures, **`0`** sleep lock losses (`lost_locks_sleep_c == 0`), **`0`** atomic-vs-expanded mismatches, **`0`** archive replay mismatches, **`0`** duplicated corroboration or state-map violations across SP strata + external controls (`10/10` Phase 1 controls, `comb_distrib_k2`, `6/6` `adv_a..f`, `3/3` `CT`). | **`3,200/3,200` (`100%`)** SP + **all external controls** pass with exact `0` defects. | Ratified exact zero-defect soundness ceiling for both `Clean` and `Noisy` strata + all external controls. |
| **`G4B.3` Spontaneous H7 Discovery (`B > 0`, Wake-Used)** | Clean (`M = 1`: `SP:Period6_LagRedundancy:k1:clean`): `clean_target_rate = 0.90` (`0.01`-FWER multi-bank binomial & homogeneity). Noisy (`M = 2`: `SP:MV_Periodic:k2:noisy`, `SP:Period6_LagRedundancy:k1:noisy`): `noisy_target_rate = 0.010` per task with `enforce_pooled_cp = true`, **`successes(SP:MV_Periodic:k2:noisy) >= 1`**, and **`0` promotions** on zero-promotion controls (`SP:MV_Lfsr:k2:clean`, `SP:Period6_LagRedundancy:k2:clean`) and Gate-(i)-blocked fault segments; unconditional & conditional rates published for all `12` SP tasks. | `Period6:k1:clean` `200/200` (`1.00`); `MV_Periodic:k2:noisy` `20/200` (`0.100`); `Period6:k1:noisy` `11/200` (`0.055`); `MV_Periodic:k1:noisy` `3/200`; `0` false positives. | Locked active per-task `G4B.3` denominators & targets under Option 1 strict raw parity (`M = 1` Clean, `M = 2` Noisy). |
| **`G4B.4a` Incremental Attribution & Regret** | `Clean` (`M = 6` Clean SP tasks): `clean_target_rate = 1.0`; `Noisy` (`M = 6` Noisy SP tasks): `noisy_target_rate = 0.90` with `enforce_pooled_cp = true`; per-task **`p05(L_B - L_C) >= -1e-9`** (`1e-9` guard, `max target_kt_regret_cb_bits <= 1e-9` on non-fault SP). `fault_stress` (`4` `ChannelFault` tasks) kept strictly separate outside SP denominators with **`\|L_B - L_C\| <= 1e-9`**. | `clean_sp`: `0/1200` neg tails (`p05 >= 0.00`), `max regCB = 0.0000`. `noisy_sp`: `max regCB = 0.0000`, `p05 dBC >= 0.00` (`1/1200` neg `dBC`). `fault_stress`: `\|L_B - L_C\| = 0.0000` (`800/800`). | Locked incremental H7 attribution (`L_B - L_C`) & regret gate separately from `S-A` noisy pruning noise (`L_A - L_C`), keeping `ChannelFault` strict-zero isolated. |
| **`G4B.4b` Clean H5 Whole-System Superiority** | `Clean` (`M = 1`: `SP:Period6_LagRedundancy:k1:clean`): `clean_target_rate = 0.90`, requiring `already_correct_a && (L_A - L_C > 0.0) && (target_kt_regret_ca_bits <= 1e-9)`. Explicit boundary: remaining `5/6` already-correct non-fault `clean_sp` tasks stay exact `0.00 bits` (`non-inferior`, zero negative tail, zero regret) under Option 1 raw parity. | `Period6:k1:clean`: `200/200` (`+38.14b`, `0.0000` regret); remaining `5/6` Clean SP: `1,000/1,000` exact `0.00b`. | **Explicit Clean H5 Scope Disposition:** Locked strict superiority on `Period6:k1:clean` plus explicit `5/6` `0.00b` boundary under Option 1; universal Clean H5 on headroom-limited `MV_Lfsr:k1:clean` not claimed in M4b. |

---

## 7. Locked Additions to [`docs/parameter_inventory.md`](../../parameter_inventory.md) (§9, `DR #53`)

The following rows document the new Phase 3 constants/mechanisms locked verbatim under **`DR #53`** in [`docs/parameter_inventory.md §9`](../../parameter_inventory.md#9-milestone-4b-phase-3-pre-registration-lock-additions-dr-53-2026-11-27):

| Constant | Value | Config / Code path | Class | Derivation / justification | Telemetry counter | Sensitivity / empirical evidence | Implementation status | Evidence |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `ConsolidationWorkRates::canonical_v1` | Unit `1:1` simulator/graph-op equivalence across 12 consolidation operation rates | `ConsolidationWorkRates`, `ArkheLearner::raw_total_node_evals` ([`egraph.rs`](../../../src/structural/egraph.rs), [`promotion.rs`](../../../src/structural/promotion.rs), [`learner.rs`](../../../src/structural/learner.rs)) | Pre-registered accounting (`G4B.1`, `DR #52`, `DR #53`) | Conservatively converts every e-graph/probe/bisimulation/extraction/replay/gate-op step into 1 node-evaluation equivalent debited from Arm C's paired wake allowance (`raw_ratio <= 1.0`); preserves pre-M4b `ComputeLedger` bit-identically when consolidation is off. | `consolidation_node_evals`, `consolidation_budget_exhausted`, `charged_*`, `live_state_search_node_steps`, `mdl_replay_node_steps`, `gate_check_graph_ops` | `3,200/3,200` `raw_ratio <= 1.0` (`20..=219`); halts cleanly on tight cap (`budget_exhausted`). | **Locked (`DR #53`)** | `budgeted_explorer_halts_cleanly_without_overrun_or_nondeterminism`; `consolidation_envelope_exhaustion_halts_cleanly_without_raw_overrun_or_mutation`; [explore_dev_20_219.json](explore_dev_20_219.json) |
| Two-stage $S_m$-invariant diagonal semantic probe + cached `out_perm` | Stage 1 symmetric stream `x_0=...=x_{m-1}` + in-memory `out_perm` min; Stage 2 full `m!` only on Stage-1 collisions | `compute_probe_signature_mode_budgeted`, `explore_h7_macro_proposals_budgeted` ([`egraph.rs`](../../../src/structural/egraph.rs)) | Derived structural equivalence reduction (zero free parameters) | Any permutation-equivalent pair agrees on identical diagonal streams; prunes $95\%+$ non-matching multi-input cones at $1\times$ simulation instead of $m! \times p!$. | `semantic_probe_ticks_total`, `semantic_probe_node_steps`, `charged_semantic_probe_evals` | Cuts `Period6:k1:clean` probe+consolidation evals ~`10x` (`294k -> 30.1k`) with `200/200` exact discovery preservation. | **Locked (`DR #53`)** | `egraph::tests::*`; [explore_dev_20_219.json](explore_dev_20_219.json) |
| `last_completed_consolidation_key` | `(structure_epoch, comp_count, active_palette.len(), promotions_committed)` | `ArkheLearner::run_sleep_segment` ([`learner.rs`](../../../src/structural/learner.rs)) | Derived memoization invariant (zero free parameters) | Deterministic explorer output & Gate(iii)/(iv) depend solely on circuit topology + palette when Gate(i)/(ii) pass without exhaustion/unknown; skips identical repeated segments safely. | `consolidation_node_evals` | Eliminates `~13/15` redundant post-promotion segment passes on `Period6:k1:clean` while preserving dynamic re-probe whenever topology changes. | **Locked (`DR #53`)** | `tests/m4b_pilot.rs`; [explore_dev_20_219.json](explore_dev_20_219.json) |
| `COMMON_EVAL_WARMUP_TICKS`, `COMMON_EVAL_WINDOW_TICKS` | `64` (`W_diag`), `256` (`W_obs`), horizons `[128, 256, 512]` | `explore.rs` ([`explore.rs`](../../../src/verify_m4b/explore.rs)) | Derived (reuses `W_diag`, `W_obs`, `Plan §3.1`) | Synchronises frozen terminal A/B/C post-episode registers (`W_diag`) before scoring on one disjoint deterministic RNG stream (`M4B_COMMON_EVAL_STREAM_V1`) for exact `W_obs = 256` causal A/B/C MDL comparison. | `common_stream_digest_all_identical`, `eval_horizon_sensitivity` | Verified `digest_identical = 3,200/3,200`; `clean_sp` invariant across `128/256/512`. | **Locked (`DR #53`)** | `explore_m4b_paired_abc_and_common_stream_invariants_hold_on_period6_k1`; [explore_dev_20_219.json](explore_dev_20_219.json) |
| `explore-m4b` exploratory bank guard & `M4b` `HOLDOUT_BANKS` entry | `explore-m4b` refuses `HOLDOUT_BANKS` + `2220..=2419`, `20300..=20399`, `60100..=60199`; `HOLDOUT_BANKS` registers `M4b (60_100..=60_199, allow_with_flag: true)` | `check_explore_m4b_seed_range`, `HOLDOUT_BANKS` ([`explore.rs`](../../../src/verify_m4b/explore.rs), [`stats.rs`](../../../src/stats.rs)) | Pre-registered holdout governance (`Charter §2.8`, `DR #53`) | Enforces zero overlap before any task/seed runs; `--holdout` disabled (`allow_with_flag: false`) under exploratory runners and enabled solely for `S3`-authorized `verify-m4b` at `60100..=60199`. | CLI exit refusal (`unconditionally forbidden under explore-m4b`) | Verified across all 6 closed + 3 M4b reserved ranges & boundary overlaps. | **Locked (`DR #53`)** | `cli_explore_m4b_refuses_closed_holdouts_and_reserved_m4b_banks` (`tests/cli.rs`) |

---

## 8. Verification Summary

- Retired M4a doc filename guard (outside `docs/research_record.md`) — `0` hits
- `cargo fmt --check` — passed
- `cargo clippy --all-targets --all-features -- -D warnings` — passed (`0` warnings)
- `cargo test --locked` — passed (`199/199` `--lib`, including `holdout_guards_*`, `budgeted_explorer_halts_cleanly_without_overrun_or_nondeterminism`, `consolidation_envelope_exhaustion_halts_cleanly_without_raw_overrun_or_mutation`, `explore_m4b_seed_guard_blocks_closed_and_reserved_banks`, `explore_m4b_paired_abc_and_common_stream_invariants_hold_on_period6_k1`, and all integration test suites)
- `cargo test --locked --test golden_traces` — passed
- `python3 scripts/check_doc_links.py` & `npx --no-install markdownlint-cli2` on updated lock docs — passed (`0` errors)
- Smoke: `target/release/arkhe explore-m4b --seed-offset 0 --seeds 20 --banks 1 --output docs/evidence/m4b/explore_smoke_0_19.json` (`t_20 = 45.831 s`, projected `458.313 s <= 1800 s`, `all_invariants_passed = true`)
- Exploratory dev: `target/release/arkhe explore-m4b --seed-offset 20 --seeds 20 --banks 10 --output docs/evidence/m4b/explore_dev_20_219.json` (`467.884 s`, `all_invariants_passed = true`)
