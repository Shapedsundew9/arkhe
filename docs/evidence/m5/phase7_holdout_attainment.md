# Milestone M5 Phase 7 Single-Shot Holdout Attainment & Closeout Evidence

**Date:** 2026-12-14  
**Pre-Holdout Clean Commit (`S3`, `DR #68`):** `2b8d9eb` (`2b8d9eb50cf14829b669faffbdb864032fdb30a0`, `git_dirty: false`, `source_tree_fnv1a128 = 4ed54d0f7571ab094736c44e83dd7e17`, `cargo_lock_fnv1a128 = 138801ed17cbf6507ec55bf9b2030e7d`)  
**Policy & Decision Lineage:** [Charter §2.8 & §7](../../foundational_research_charter_v3.md#7-milestones), [M5 Pre-Registration Plan](../../milestone_5_plan.md), [M5 Execution Plan](../../milestone_5_execution.md), [`DR #66`–`#68`](../../decision_records.md)  
**Holdout Closure Status:** Single-shot `60_300..=60_399` (`5 × 20`) executed once on clean `2b8d9eb` and **permanently closed** (`allow_with_flag: false` in [`HOLDOUT_BANKS`](../../../src/stats.rs), alongside retired exploratory `4_000..=4_199`, consumed confirmation `20_700..=20_799`, and all prior `M1`–`M4c` banks).

## 1. Evidence & Digest Ledger

| Artifact | Command / Origin | Outcome | `git_dirty` | `source_tree_fnv1a128` | SHA-256 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [`verify_m5_holdout_60300_60399.json`](verify_m5_holdout_60300_60399.json) | `target/release/arkhe verify-m5 --banks 5 --seed-offset 60300 --seeds 20 --holdout --witness-out … --output …` on clean `2b8d9eb` | `overall_passed = true`, `excluded_cases = 0`, `4398.49s` (`73m 18s`) | `false` | `4ed54d0f7571ab094736c44e83dd7e17` | `3f00daa39e2cb4299a8e615ff44962b9c52188927f80461431db6d16d22f9207` |
| [`reusable_axiom_m5_trunc_witness.json`](reusable_axiom_m5_trunc_witness.json) | Holdout `--witness-out`: `TRUNC:RhythmRecombination:k4->k1:clean` seed `60300`, source `ring_rhythm_kernel`; independently re-verified by `archived_m5_trunc_witness_replays_and_verifies_independently` in [`tests/m5_trunc_lifting.rs`](../../../tests/m5_trunc_lifting.rs) | `trunc_lifts_verified = 1`, `egraph_resaturation_steps = 0`, `t_lock_arm_a = 168`, `t_lock_arm_b = 168`, `t_lock_arm_c = 132`, `speedup_ac = 36` ticks | `false` | `4ed54d0f7571ab094736c44e83dd7e17` | `9cb4651aec19f594dd6b40e07c1aa85d52707973f6a6a332ea9a8a9121006fb0` |
| `/tmp/m5_dev.json` *(not archived)* | `verify-m5 --banks 10 --seed-offset 4200 --seeds 20` on pre-seal `46c6dcf` | `overall_passed = true`, `excluded_cases = 0`, `8917.43s` | `true` | `672f2d6a5b2041e70b75fec856e1d058` | `8b20b8785455718be3bb3a87782e8211159159da0259e7d55e59654cd380e937` |
| `/tmp/m5_conf.json` *(not archived)* | `verify-m5 --banks 5 --seed-offset 20700 --seeds 20` (untouched, run once) on pre-seal `46c6dcf` | `overall_passed = true`, `excluded_cases = 0`, `4405.73s` | `true` | `672f2d6a5b2041e70b75fec856e1d058` | `ba39e80fffd0de38a20d797342f2f4b12823ccb541f0c65778f9f38e13acc841` |
| `/tmp/m5_p6_retained_baselines.json` *(not archived)* | `python3 scripts/check_retained_baselines.py --require-clean` on clean `2b8d9eb` | `passed = true`, `golden_traces = pass`, `m2a`–`m4c` (`32/32` gates) pass, `sprout_blocked_max_nodes = 0` | `false` | `4ed54d0f7571ab094736c44e83dd7e17` | `898a9ea46d551363f7b55f3aacfcd0ec1538a098bb9d083f827bfe52d5e8f668` |
| [`retained_baselines_closeout.json`](retained_baselines_closeout.json) | `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out …` on clean `7e0c78d` (`m2a`–`m5`, post-seal) | `passed = true`, `golden_traces = pass`, `m2a`–`m5` (`38/38` gates) pass, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `1h41m32s` | `false` | `bc14f769d62270f09beb2857f442afb3` | `ffa7dfebcfa8d5b2443a53646efb45d9f93f64a4fade1a09b0f6584f4d88b591` |

## 2. Gate & Stratified FWER Summary (Dev, Confirmation, Holdout)

| Gate | Dev `4200..=4399` (`10 × 20`) | Confirmation `20700..=20799` (`5 × 20`) | **Holdout `60300..=60399` (`5 × 20`)** |
| :--- | :--- | :--- | :--- |
| `G5.1` | `11400/11400` (`6400` Clean / `5000` Noisy) | `5700/5700` (`3200` Clean / `2500` Noisy) | **`5700/5700`** (Clean `3200/3200` CP99 `0.9986`; Noisy `2500/2500` CP99 `0.9982`) |
| `G5.2` | `400/400` Clean | `200/200` Clean | **`200/200`** (Clean `200/200` CP99 `0.9772`; `0` cert/atomic/resat/EQZ-EXT misses) |
| `G5.3a` | `4800/4800` (`2400` Clean / `2400` Noisy) | `2399/2400` (`1200` Clean / `1199` Noisy) | **`2400/2400`** (Clean `1200/1200` CP99 `0.9962`; Noisy `1200/1200` CP99 `0.9962`) |
| `G5.3b` | `2797/2800` (`1400` Clean / `1397` Noisy) | `1396/1400` (`700` Clean / `696` Noisy) | **`1400/1400`** (Clean `700/700` CP99 `0.9934`; Noisy `700/700` CP99 `0.9934`) |
| `G5.4` | `400/400` Clean | `200/200` Clean | **`200/200`** (Clean `200/200` CP99 `0.9772`) |
| `G5.5` | `800/800` (`600` Clean / `200` Noisy) | `400/400` (`300` Clean / `100` Noisy) | **`400/400`** (Clean `300/300` CP99 `0.9848`; Noisy `100/100` CP99 `0.9550`) |
| `PairedEffectAudit` | PASS (`Clean 38/38, 24/24`; `Noisy 32/32, 20/20`) | PASS (`Clean 38/38, 24/24`; `Noisy 32/32, 20/20`) | **PASS** (`Clean sup=38/38, ni=24/24`; `Noisy sup=32/32, ni=20/20`) |
| `tail_metrics` & Overall | **PASS** (`excl = 0`, `112` finite maps, `1661` keys) | **PASS** (`excl = 0`, `112` finite maps, `1661` keys) | **PASS** (`excl = 0`, `112` finite maps, `1661` keys; `k=8` drift `0`, max cons err `1.128e-13`) |

## 3. Cliff & Binding Counters

| Run | `excluded` | `sprout_blocked_max_nodes` | `consolidation_budget_exhausted` | `candidate_list_truncated` | `lag_horizon_bound` | `ring_period_bound` | `replay` / `eval` / `episode` / `surgery` exhausted |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| Dev (`4200..=4399`) | `0` | `0` | `0` | `777,496` | `5,556` | `3,117` | `0` / `266,400` / `0` / `0` |
| Confirmation (`20700..=20799`) | `0` | `0` | `0` | `386,587` | `2,762` | `1,083` | `0` / `133,200` / `0` / `0` |
| **Holdout (`60300..=60399`)** | `0` | `0` | `0` | `386,501` | `2,762` | `1,117` | `0` / `133,200` / `0` / `0` |

`SourceAccountingAudit` reports `status = Failed` with `cov = True, tel = True, stop = False` solely from expected `eval_cap_exhausted` (`666`/case on `G5.4` `RhythmRecombination:{k4->k1,k8->k1}:clean` passing episodes under `1:1` Arm C parity caps); full Rule-5 dispositions are recorded in [Execution Plan §2.1](../../milestone_5_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4).

## 4. Verdict

`H9` (width-consistent prequential KT scaling across $k \in \{1, 2, 4, 8\}$, zero-resaturation ring-fragment `TRUNC` lifting, and heterogeneous W2 `TRUNC`/`EXT` external-MDL compression) is **attained** on the untouched single-shot holdout `60_300..=60_399`, with every gate, paired superiority/non-inferiority audit, and finite Option D tail metric passing cleanly and all consumed seed banks permanently closed.
