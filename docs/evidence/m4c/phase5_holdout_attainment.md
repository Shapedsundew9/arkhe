# Milestone M4c Phase 5 Single-Shot Holdout Attainment & Closeout Evidence

**Date:** 2026-12-05  
**Pre-Holdout Clean Commit (`S3`, User/PI):** `eefae81` (`eefae8167bd2aa3f77b76882275149807ceb0047`, `git_dirty: false`, `source_tree_fnv1a128 = 40c99f36a3db41fe1f02013337190b31`, `cargo_lock_fnv1a128 = 138801ed17cbf6507ec55bf9b2030e7d`)  
**Policy & Decision Lineage:** [Charter §2.8 & §7](../../foundational_research_charter_v3.md#7-milestones), [M4c Pre-Registration Plan](../../archive/milestone_4c_plan.md), [`DR #60`–`#63`](../../decision_records.md)
**Holdout Closure Status:** Single-shot `60200..=60299` (`5 × 20`) executed once on clean `eefae81` and **permanently closed** (`allow_with_flag: false` in [`HOLDOUT_BANKS`](../../../src/stats.rs), alongside consumed confirmation `20600..=20699` and all prior `M1`–`M4b` banks).

## 0. Governance Note

The Antigravity swarm ran out of quota after Phase 4 with the Level-2 Chief Scientist parked. The User,
acting as Principal Investigator and Level-2 authority (Rule 7), authorized `S3` on 2026-12-05 for
`eefae81` after `verifier-p4` passed, accepted the §6.1 binding dispositions in
[milestone_4c_plan.md §6.1](../../archive/milestone_4c_plan.md#61-binding-dispositions-dr-58-rule-5--required-complete-before-s4),
and approved `S4` (`DR #63`) contingent on the clean post-seal retained-baseline closeout, which passed on `59b85e3`.

## 1. Evidence & Digest Ledger

| Artifact | Command / Origin | Outcome | `git_dirty` | `source_tree_fnv1a128` | SHA-256 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [`verify_m4c_holdout_60200_60299.json`](verify_m4c_holdout_60200_60299.json) | `target/release/arkhe verify-m4c --holdout --banks 5 --seed-offset 60200 --seeds 20 --binding-trace … --witness-out …` on clean `eefae81` | `overall_passed = true`, `excluded_cases = 0`, `368.86s` | `false` | `40c99f36a3db41fe1f02013337190b31` | `d41b23570442941f46b0c64d116391108882edcc46eacfb89ace3ed73287f6ad` |
| [`reusable_axiom_m4c_level2_witness.json`](reusable_axiom_m4c_level2_witness.json) | Holdout `--witness-out`: `T4:Level2Composite:k2:clean` seed `60200`, sources `spatial_ca_kernel` + `shared_tap_lfsr`; independently re-verified by `archived_m4c_level2_witness_replays_and_verifies_independently` in [`tests/m4c_pilot.rs`](../../../tests/m4c_pilot.rs) | `reuse_depth = 3`, `2` active source families, `net_savings_bits = 5.59`, Arm C `t_lock = 66`, `speedup_ac = 7934` ticks | `false` | `40c99f36a3db41fe1f02013337190b31` | `e7623b936dbddd788c81c64f3cd2039c6e20f0dbc680db7aa3498bcf58779394` |
| `/tmp/m4c_p4_dev_3200_3399.json` *(not archived)* | `verify-m4c --banks 10 --seed-offset 3200 --seeds 20` on clean `eefae81` | `overall_passed = true`, `excluded_cases = 0`, `719.97s` | `false` | `40c99f36a3db41fe1f02013337190b31` | `561dc56c69f59fbc73643108e02887ac1e41b845df13a8497c4352d2cbb2a162` |
| `/tmp/m4c_p4_conf_20600_20699.json` *(not archived)* | `verify-m4c --banks 5 --seed-offset 20600 --seeds 20` (untouched, run once) on clean `eefae81` | `overall_passed = true`, `excluded_cases = 0`, `355.93s` | `false` | `40c99f36a3db41fe1f02013337190b31` | `4089a6d24920b9e81a5f91e8c5f20025337b3b7227df657841ab9a14dbc91b21` |
| `/tmp/m4c_p4_retained_baselines.json` *(verifier-p4, not archived)* | `python3 scripts/check_retained_baselines.py --require-clean --rebuild` on clean `eefae81` | `passed = true`, `golden_traces = pass`, `m2a`/`m2b`/`m3`/`m4a`/`m4b` pass, `sprout_blocked_max_nodes = 0` | `false` | `40c99f36a3db41fe1f02013337190b31` | `3c39a65bb90dfeaa49d4292d3e836a50b7a259cb244e3898bb8834faf8ede932` |
| [`retained_baselines_closeout.json`](retained_baselines_closeout.json) | `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out …` on clean `59b85e3` (`Phase 5a`, post-seal, `m4c` registered) | `passed = true`, `golden_traces = pass`, `m2a`/`m2b`/`m3`/`m4a`/`m4b`/`m4c` standard pass, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `24m16s` | `false` | `43355c1cde1e60b59f1fa75d5d1cbad1` | `ac73cc17067b837a3ec5bd47315ef88281a584f1a2a43875a66313a60b56ec17` |

## 2. Gate Summary (Dev, Confirmation, Holdout)

| Gate | Dev `3200..=3399` (`10 × 20`) | Confirmation `20600..=20699` (`5 × 20`) | **Holdout `60200..=60299` (`5 × 20`)** |
| :--- | :--- | :--- | :--- |
| `G4C.1` | `4000/4000` | `2000/2000` | **`2000/2000`** (Clean/Noisy CP99 `0.9954`) |
| `G4C.2` | `4000/4000` | `2000/2000` | **`2000/2000`** (Clean/Noisy CP99 `0.9954`) |
| `G4C.3` | Clean `1400/1400`; Noisy `311/800` (CP99 `0.3487`) | Clean `700/700`; Noisy `156/400` (CP99 `0.3334`) | **Clean `700/700` (CP99 `0.9934`); Noisy `160/400` (CP99 `0.3430`)** |
| `G4C.4` | Clean `200/200`; Noisy `60/200` (CP99 `0.2268`) | Clean `100/100`; Noisy `32/100` (CP99 `0.2156`) | **Clean `100/100` (CP99 `0.9550`); Noisy `32/100` (CP99 `0.2156`)** |
| `G4C.5` | Clean `2000/2000`; Noisy `1979/2000` (CP99 `0.9829`) | Clean `1000/1000`; Noisy `996/1000` (CP99 `0.9884`) | **Clean `1000/1000` (CP99 `0.9954`); Noisy `992/1000` (CP99 `0.9827`)** |
| Overall | **PASS** (`excl = 0`, `93` finite tail maps) | **PASS** (`excl = 0`, `93` finite tail maps) | **PASS** (`excl = 0`, `93` finite tail maps) |

### Holdout Per-Task Cells Below `100%` (all pass per-task FWER)

| Gate | Stratum | Task | Pass/Trials | CP99 LB | Passed |
| :--- | :--- | :--- | ---: | ---: | :--- |
| `G4C.3` | `noisy` | `T4:Level2Composite:k2:noisy` | `32/100` | `0.2156` | `true` |
| `G4C.3` | `noisy` | `T4:RhythmRecombination:k2:noisy` | `5/100` | `0.0130` | `true` |
| `G4C.3` | `noisy` | `T4:SharedTapLfsr:k2:noisy` | `99/100` | `0.9355` | `true` |
| `G4C.3` | `noisy` | `T4:SpatialCA:k2:noisy` | `24/100` | `0.1478` | `true` |
| `G4C.4` | `noisy` | `T4:Level2Composite:k2:noisy` | `32/100` | `0.2156` | `true` |
| `G4C.5` | `noisy` | `T4:Level2Composite:k2:noisy` | `94/100` | `0.8604` | `true` |
| `G4C.5` | `noisy` | `T4:RhythmRecombination:k2:noisy` | `99/100` | `0.9355` | `true` |
| `G4C.5` | `noisy` | `T4:UnrelatedControl:k1:noisy` | `99/100` | `0.9355` | `true` |

All other holdout task cells are `100/100` (or `200/200` pooled) with CP99 `>= 0.9550`.

## 3. Cliff & Binding Counters

| Run | `excluded` | `sprout_blocked_max_nodes` | `candidate_list_truncated` | `lag_horizon_bound` | `ring_period_bound` | `replay` / `eval` / `episode` / `surgery` budget exhausted |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| Dev | `0` | `0` | `148676` | `1` | `40` | `0` / `923794` / `53718` / `84` |
| Confirmation | `0` | `0` | `74006` | `0` | `12` | `0` / `461795` / `26646` / `37` |
| Holdout | `0` | `0` | `73989` | `0` | `18` | `0` / `461850` / `26942` / `52` |

Holdout also records `candidate_undecidable = 544596` and `reserve_clipped_count = 34401898`.

### Failing-Case Binding Attribution (`scripts/binding_attribution.py`, dev + confirmation + holdout, `29200` cases)

| Gate | Task (failing cases, dev+conf+holdout) | Fail cases | `eval_cap` bound | `episode_envelope` bound | `surgery_cap` bound | `cand_trunc` bound |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: |
| `G4C.3` | `T4:Level2Composite:k2:noisy` | `276` | `273` | `175` | `0` | `276` |
| `G4C.3` | `T4:RhythmRecombination:k2:noisy` | `381` | `377` | `27` | `0` | `381` |
| `G4C.3` | `T4:SharedTapLfsr:k2:noisy` | `7` | `7` | `5` | `1` | `7` |
| `G4C.3` | `T4:SpatialCA:k2:noisy` | `309` | `299` | `117` | `0` | `309` |
| `G4C.4` | `T4:Level2Composite:k2:noisy` | `276` | `273` | `175` | `0` | `276` |
| `G4C.5` | `T4:Level2Composite:k2:noisy` | `24` | `21` | `12` | `0` | `24` |
| `G4C.5` | `T4:RhythmRecombination:k2:noisy` | `1` | `1` | `1` | `0` | `1` |
| `G4C.5` | `T4:UnrelatedControl:k1:noisy` | `8` | `7` | `6` | `0` | `8` |

`eval_cap_exhausted` binds on `98.1%` (`1258/1282`) of all failing case×gate rows versus `79.5%` (`22199/27918`) of
all passing rows. Within the k=2 Noisy related `G4C.3` cells it binds on `98.3%` of failing and `99.7%` of
passing cases, so the counter cannot discriminate outcome there; because no paired budget-relaxation rerun
has ruled the cap out as the limiter, these cells take disposition **(b)** (see
[plan §6.1](../../archive/milestone_4c_plan.md#61-binding-dispositions-dr-58-rule-5--required-complete-before-s4)).

## 4. Verdict

`H8` (cross-task axiom transfer with verified Level-2 hierarchical composition) is **attained** on the
single-shot holdout: all five pre-registered gates `G4C.1`–`G4C.5` pass on both strata with
`excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, and finite Option D tails, reproducing the dev
and untouched confirmation results. The Noisy k=2 related cells remain the binding-limited frontier
handed to M5 under disposition (b).
