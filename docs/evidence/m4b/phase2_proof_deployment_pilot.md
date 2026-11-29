# M4b Phase 2 Proof & Deployment Pilot Report

**Date:** 2026-11-27  
**Scope:** Milestone M4b Phase 2 (Small Deterministic Explorer, Independent Proof Checker, Charter §4.3 Promotion Transaction, Atomic Per-Call Wake Macro Execution, Adversarial Rejection Tests, and Development Smoke Pilot) per [the M4b plan (§§3.1, 4–7)](../../archive/milestone_4b_plan.md) and [Charter §§2.5, 3.4, 4.3–4.4](../../foundational_research_charter_v3.md).\
**Provenance (`pilot_smoke_0_19.json`):** `schema_version = 1`, Rust `1.99.1 (58cf8f9c3 2026-10-13)`, base commit `90287d1f431d1eb14176a51a31d6f310cd0eaaec`, `axiom_set_version = "arkhe_level0_v1"`, `cargo_lock_fnv1a128 = 8d29cd24b1fbdbb743cf5c0b3933b22d`, `source_tree_fnv1a128 = 033f6fad30936db21a944cec01e63cc5`.  
**Artifacts:** `pilot_smoke_0_19.json` (`0..=19`, 20 seeds × 16 SP tasks = 320 episodes + combinational positive control + 6 adversarial rejection probes; `155,067` bytes).

## 1. Phase 2 Architecture & Implemented Components

1. **Opt-In Consolidation Discipline (`GrowthConfig::consolidation_enabled`):**
   - Consolidation is strictly opt-in (`consolidation_enabled: false` by default in [`src/structural/growth/mod.rs`](../../../src/structural/growth/mod.rs), enabled explicitly on exploratory forks via `ArkheLearner::enable_consolidation_for_fork`), leaving `tests/golden_traces.rs` and pre-M4b M1–M4a trajectories 100% bit-identical (`consolidation_default_off_keeps_pre_m4b_trajectories_bit_identical`).
2. **Frozen Level-0 Primitive Axioms, Canonicalisations, & Explorer ([`src/structural/egraph/mod.rs`](../../../src/structural/egraph/mod.rs)):**
   - Froze `AXIOM_SET_VERSION = "arkhe_level0_v1"` with 6 primitive axioms (`PRIMITIVE_AXIOMS`: `A_Add`, `A_Sub`, `A_Mul`, `A_Eqz`, `A_Delay`, `A_Split`, plus `A_TicksPerHop`), 4 canonicalisations (`CANONICALISATION_RULES`: `C1_CommutativeOperandOrder`, `C2_SplitPortSymmetry` using deterministic `BoundaryOut`-rooted DFS orientation across `Split` slots `0`/`1`, `C3_TopologicalNodeOrder`, `C4_TypedPortBijectionNormalForm`), and 10 elementary local rewrites (`ELEMENTARY_REWRITE_RULES`: `R1_AddZeroIdentity`..=`R10_DoubleSubCancel`).
   - Seeds held learner cones (`ExplorerConfig` defaults: `max_inputs = 4`, `max_outputs = 2`, `max_total_ports = 4`, `max_subgraph_nodes = 12`, `max_cones_per_root = 48`, `max_egraph_nodes = 512`, `max_egraph_classes = 256`, `max_rewrite_steps = 32`, `max_compositions = 32`, `max_semantic_joins = 64`, `semantic_probe_ticks = 24`) filtering out comparator `sub_node`/`eqz_node` sites and mixed causal arms (`HostConeRole`).
   - Enforces the H7 discovery rubric cleanly: retains both held origins (`orig_body`, `HostConeRole`, typed port bijection), explicit derivation lineage (`MultiStepRewrite` vs `SemanticSignatureJoin`), and extracted whole-graph optimal replacement while rejecting Class (a) identical repeats (including `Split`-port symmetry swaps), `TrivialIdentity` (single-node identities, width-1 GF(2) `Add`/`Sub` aliases, dead-`Split` detours, constant outputs, unused inputs), and 1-step read-backs of any supplied rewrite rule.
   - Meters every search step via `ExplorerTelemetry`: `cones_seeded`, `cones_filtered_comparator`, `cones_filtered_causal_mix`, `compositions_attempted`, `compositions_inserted`, `matches_attempted`, `matches_applied`, `egraph_insertions`, `egraph_unions`, `egraph_nodes`, `egraph_classes`, `extractions`, `semantic_joins_attempted`, `semantic_joins_verified`, `checker_steps`, `proof_unknown_count`, `proof_refuted_count`, `excluded_class_a_repeats`, `excluded_trivial_identities`, `excluded_one_step_rewrites`, `saturated`, and `truncated`.
3. **Independent Equivalence Proof Checker & Replayable Archive ([`src/structural/proof_checker.rs`](../../../src/structural/proof_checker.rs), [`src/verify_m4b/proof.rs`](../../../src/verify_m4b/proof.rs)):**
   - Architecturally isolated (`proof_checker` depends solely on `crate::substrate`; `recheck_promotion_archive` never imports or invokes `egraph.rs`).
   - `verify_subcircuit_equivalence` / `check_equivalence_certificate` independently recompute from scratch: (a) exhaustive $2^{k m}$ input valuation sweeps on combinational pairs, and (b) exact finite product-state bisimulation from **both** reset register state (`lhs_reset_regs`, `rhs_reset_regs`) **and** explicit per-instance live register pairs (`live_pairs`) across all $2^{k m}$ input vectors per reachable product state from tick `0`, covering both `Primitive::Delay` registers and `WireDelayMode::TicksPerHop` edge FIFO pipeline stages.
   - `ProofBudget` default caps: `max_input_valuations = 65_536`, `max_sequential_input_valuations = 256`, `max_product_states = 4_096`, `max_transitions = 131_072`. Any counterexample (`Refuted`), unmappable live register state (`Incompatible`), or budget exhaustion (`Unknown` / `proof_unknown`) aborts promotion with zero learner mutation.
   - `recheck_promotion_archive` independently rebuilds held origins from `original_circuit`, verifies all 4 §4.3 gates, recomputes `B = L_before - L_after` without explorer assistance, re-runs `check_equivalence_certificate` from scratch, and checks wake execution parity.
4. **Charter §4.3 Transactional Promotion & Atomic Per-Call Wake Runtime ([`src/structural/promotion.rs`](../../../src/structural/promotion.rs), [`src/structural/surgery/mod.rs`](../../../src/structural/surgery/mod.rs), [`src/structural/learner/mod.rs`](../../../src/structural/learner/mod.rs), [`src/metrics/mdl.rs`](../../../src/metrics/mdl.rs)):**
   - Enforces all 4 §4.3 promotion gates atomically at end of `run_sleep_segment` after restoring remapped pre-sleep wake registers:
     - **Gate (i) Loopback unrefuted:** `segment_loopback_disagreements == 0`, active agreeing comparators `>= 1`, and `0` suspended comparators on promoted routes (suspended comparator never counts as agreeing).
     - **Gate (ii) Fact stats:** bounded trailing `FactBuffer` frames and free-run sleep loopback summary recorded (and `S-B` KT homogeneity test verified when required).
     - **Gate (iii) Exact 4-term MDL ledger:** evaluates `L = L(palette) + L(circuit | palette) + L(facts | circuit) + L(corroboration | circuit)` on the same `FactBuffer` frames and frozen wake scorer state; requires strict positive savings `B = L_before - L_after > 0` and invariance of `L(facts | circuit)` and `L(corroboration | circuit)` (`<= 1e-9` bits).
     - **Gate (iv) Certificate & causal safety:** independent proofs for all instances, disjoint interiors, causal-route support preservation (no comparator node/corroboration collapse or duplication), and per-call isolated register slices.
   - `ActivePaletteRuntime::step_atomic` executes every `MacroNode::Call` atomically in wake with its own isolated private register slice (`MacroCallRuntime`), matching `expand_macros_to_primitives` bit-for-bit (`ShiftChain` `last()` read & `rotate_right(1)` latch), while `compute_ledger().live_step_node_evals` charges `active_expanded_node_count()` expanded Level-0 primitive evaluations per synchronous step (never 1 cheap evaluation per macro call). `I4` epistemic conservation reads `active_code_bits_with_tax` cleanly across structural promotions.

## 2. Seed-Range Isolation & Mandatory Adversarial Rejections

1. **CLI Guard (`arkhe pilot-m4b`):**
   - `check_pilot_m4b_seed_range` enforces `check_m4b_exploratory_seed_range("pilot-m4b", ...)` unconditionally before any `--seeds == 0` check or execution, blocking all M1–M4a closed holdouts (`10000..=10019`, `30000..=30019`, `40000..=40019`, `50000..=50019`, `50100..=50199`, `60000..=60099`) and M4b reserved development (`2220..=2419`), confirmation (`20300..=20399`), and proposed holdout (`60100..=60199`) banks even under `--holdout` (`cli_pilot_m4b_refuses_closed_holdouts_and_reserved_m4b_banks` passed).
2. **Adversarial Zero-Mutation Probes (`pilot_smoke_0_19.json` & [`tests/m4b_pilot.rs`](../../../tests/m4b_pilot.rs)):**
   - Every adversarial test compares both structural/register state vs pre-sleep AND bitwise identity of circuit, palette, registers, structure epoch, node economy slices, net flux, and `ComputeLedger` against an identical `consolidation_enabled = false` sleep control (`assert_learner_unmutated`).

| Probe ID | Scenario verified | Rejected | Zero learner mutation | Observed diagnostic |
| :--- | :--- | :---: | :---: | :--- |
| `adv_a_sub_commutativity` | `x - y = y - x` proved at `k=1`, refuted at `(1, 0) -> 1 vs 3` at `k=2` in checker and live learner | true | true | `k1=true, k2_refuted=true` |
| `adv_b_phase_shift_1tick` | 1-tick shifted toggle oscillator with identical eventual orbit (`d=0` vs `d=1`) | true | true | `Refuted` in `ResetBisimulation` at `tick: 0`, `expected=[1]`, `actual=[0]` |
| `adv_c_tampered_cert_and_ledger` | Corrupted certificate input permutation and tampered 4-term `savings_b_bits` | true | true | `cert_errs=1, ledger_errs=1` |
| `adv_d_shared_state_and_double_corr` | Shared per-call register slice removal and duplicated comparator corroboration route | true | true | `shared_ok=true, dup_corr_ok=true`; paired two-call test confirms disjoint `[1]/[0]` then `[0]/[1]` state |
| `adv_e_nonpositive_b_and_single_call_debt` | Negative saving `B <= 0` in archive recheck and single-call minimal chain in live learner | true | true | `neg_b_rejected=true` |
| `adv_f_proof_budget_exhaustion_unknown` | Tight `ProofBudget(1, 1, 1, 1)` hitting `proof_unknown` + suspended comparator Gate (i) rejection | true | true | `unknown_count=6, committed=0, susp_rejected=true` |

## 3. Combinational Positive Control & Spontaneous `0..=19` Smoke Pilot

- **Runtime Extrapolation Gate (`0..=19`, 20 seeds × 16 SP tasks):** release command `target/release/arkhe pilot-m4b --seed-offset 0 --seeds 20 --output docs/evidence/m4b/pilot_smoke_0_19.json` completed in **`t_20 = 31.125 s`**, projecting **`311.255 s` (`5.19 min`)** at 200 seeds (well under the `1800 s` / `30 min` limit), with `all_invariants_passed = true`.
- **Combinational Distributive Positive Control (`comb_distrib_k2`):** `k=2` circuit holding `1× x*(y+z)` (`2` nodes) + `3× (x*y)+(x*z)` (`4` nodes each) across 5 grounded channels promoted atomically with `B = +147.7770 bits` (`L_palette = 48.3892 bits`, `L_circuit|palette: 590.8357 -> 394.6694 bits`, `data_terms_invariant = true`), checked `16` atomic wake steps with `0` mismatches against `expand_macros_to_primitives`, charged `22` expanded primitive evals/tick, passed `archive_recheck_passed = true`, and achieved `i4_energy_flux_err = 7.11e-15`.

### 3.1 Spontaneous S-A Task Table (`0..=19`, 20 Seeds per Task)

| Task | Regime | Ep | Onset | Prom ep (tot) | Mean `B` bits | Mean `L_pal` | Mean `L_c` (`bef -> aft`) | Wake ticks (`mis`) | Exp eval match | Recheck (`pass/fail`) | Max `I4` err | Joins (`att/ver`) | Chk steps | Excl (`ClassA / Triv / 1Step`) | Gate1 rej |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- | ---: | :---: | :---: | ---: | ---: | ---: | ---: | ---: |
| `SP:MV_Periodic:k1:clean` | `Clean` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `1.36e-14` | `0 / 0` | 0 | `9900 / 0 / 0` | 0 |
| `SP:MV_Lfsr:k1:clean` | `Clean` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `2.87e-14` | `120 / 60` | 600 | `14500 / 0 / 0` | 0 |
| `SP:Period6_LagRedundancy:k1:clean` | `Clean` | 20 | 20 | 20 (20) | 38.14 | 64.36 | `234.19 -> 131.69` | 71680 (0) | true | `20 / 0` | `6.79e-15` | `60 / 60` | 1680 | `15420 / 0 / 0` | 0 |
| `SP:ChannelFault:k1:clean` | `Clean` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `8.62e-15` | `0 / 0` | 0 | `0 / 0 / 0` | 20 |
| `SP:MV_Periodic:k1:noisy` | `Noisy` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `2.09e-14` | `0 / 0` | 0 | `3504 / 51 / 0` | 180 |
| `SP:MV_Lfsr:k1:noisy` | `Noisy` | 20 | 1 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `6.50e-15` | `0 / 0` | 0 | `0 / 0 / 0` | 3 |
| `SP:Period6_LagRedundancy:k1:noisy` | `Noisy` | 20 | 9 | 9 (9) | 38.14 | 64.36 | `234.19 -> 131.69` | 23900 (0) | true | `9 / 0` | `4.58e-15` | `29 / 28` | 766 | `5297 / 0 / 0` | 5 |
| `SP:ChannelFault:k1:noisy` | `Noisy` | 20 | 1 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `6.70e-16` | `0 / 0` | 0 | `0 / 0 / 0` | 1 |
| `SP:MV_Periodic:k2:clean` | `Clean` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `2.21e-14` | `120 / 20` | 83500 | `21240 / 0 / 0` | 0 |
| `SP:MV_Lfsr:k2:clean` | `Clean` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `1.88e-14` | `0 / 0` | 0 | `14280 / 0 / 0` | 0 |
| `SP:Period6_LagRedundancy:k2:clean` | `Clean` | 20 | 0 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `0.00e+00` | `0 / 0` | 0 | `0 / 0 / 0` | 0 |
| `SP:ChannelFault:k2:clean` | `Clean` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `1.22e-14` | `0 / 0` | 0 | `0 / 0 / 0` | 40 |
| `SP:MV_Periodic:k2:noisy` | `Noisy` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `3.96e-14` | `0 / 0` | 0 | `6489 / 44 / 6` | 179 |
| `SP:MV_Lfsr:k2:noisy` | `Noisy` | 20 | 0 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `0.00e+00` | `0 / 0` | 0 | `0 / 0 / 0` | 0 |
| `SP:Period6_LagRedundancy:k2:noisy` | `Noisy` | 20 | 20 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `1.36e-14` | `0 / 0` | 0 | `0 / 0 / 0` | 42 |
| `SP:ChannelFault:k2:noisy` | `Noisy` | 20 | 0 | 0 (0) | 0.00 | 0.00 | `0.00 -> 0.00` | 0 (0) | true | `0 / 0` | `0.00e+00` | `0 / 0` | 0 | `0 / 0 / 0` | 0 |

### 3.2 Spontaneous Findings & Phase 3 Pilot Diagnostics

1. **End-to-End Spontaneous Non-Trivial H7 Retiming Achieved (`29/29` Onset-Accessible Episodes on `Period6_LagRedundancy:k1`):**
   - Across `0..=19`, `Period6_LagRedundancy:k1:clean` (`20/20`) and onset-accessible `Period6_LagRedundancy:k1:noisy` (`9/9`) spontaneously seeded held cones, verified non-trivial sequential retiming (`5`-node `DLY -> SPL -> (O0, DLY^2 -> O1)` vs `4`-node `SPL -> (DLY -> O0, DLY^3 -> O1)`, canonical `4`-node `MacroDef`), satisfied all 4 §4.3 gates (`B = +38.1362 bits`, `L_palette = 64.3594`, `L_circuit|palette: 234.1867 -> 131.6910`, `max_data_term_drift_bits = 0.0000`), committed atomically with isolated per-call registers, executed `95,580` post-promotion atomic wake ticks (`1,433,700` expanded primitive evaluations charged) with `0` mismatches against `expand_macros_to_primitives`, preserved `I4 <= 6.79e-15`, and passed `29/29` `recheck_promotion_archive` replays.
2. **Enforcing `C2_SplitPortSymmetry` Eliminated Class (a) Misattribution:**
   - Canonical DFS branch orientation on `Split` ports (`0` vs `1`) cleanly moved `90,630` graph-isomorphic `Split`-swapped repeats into `excluded_class_a_repeats` (plus `95` `TrivialIdentity` and `6` 1-step rewrite exclusions), preventing Class (a) delay-tap swaps in `MV_Lfsr:k1` / `MV_Periodic` from masquerading as Class (b) H7 discoveries.
   - Gate (i) cleanly rejected `463` ungrounded/disagreeing attempts across `ChannelFault` (`20 + 40 + 1`) and `Noisy` (`180 + 3 + 5 + 179 + 42`), with `0` `proof_unknown` or `Gate3`/`Gate4` leaks.
3. **Diagnostic Scope for Phase 3:**
   - While `SP:MV_Lfsr:k1:clean` (`60` joins verified) and `SP:MV_Periodic:k2:clean` (`20` joins verified) passed independent sequential proof under `ExplorerConfig::default()` (`max_total_ports = 4, max_subgraph_nodes = 12, max_cones_per_root = 48`), their verified pairs under those bounds did not trigger `B > 0` promotion in this smoke config (whereas Phase 1 also observed `H7` candidates on `MV_Lfsr:k1/k2:clean` with larger/higher-node cones and `MV_Periodic:k2:noisy` on `I0O2` cycles over `200` seeds), informing bounded explorer tuning before Phase 3 Experiment Lock.

## 4. Verification Summary

- `cargo test --locked --lib egraph` (2 passed, 0 failed)
- `cargo test --locked --lib proof_checker` (3 passed, 0 failed)
- `cargo test --locked --lib verify_m4b::proof` (1 passed, 0 failed)
- `cargo test --locked --test m4b_pilot` (6 passed, 0 failed)
- `cargo test --locked --test cli` (10 passed, 0 failed)
- Release exploratory smoke: `target/release/arkhe pilot-m4b --seed-offset 0 --seeds 20 --output docs/evidence/m4b/pilot_smoke_0_19.json` (`all_invariants_passed = true`, `t_20 = 31.125 s`)
