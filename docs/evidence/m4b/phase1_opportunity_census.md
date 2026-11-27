# M4b Phase 1 Opportunity Census & Controls Report

**Date:** 2026-11-27  
**Scope:** Milestone M4b Phase 1 (Opportunity Census & Controls) per [the M4b plan (§§2, 4, 5, 6, 7)](../../milestone_4b_plan.md) and [Charter §§2.8, 3.2–3.4, 4.3–4.4](../../foundational_research_charter_v3.md).  
**Provenance (`census_dev_20_219.json`):** Rust `1.99.1 (58cf8f9c3 2026-10-13)`, base `git_commit_sha = a909b495d6b9a63b03a1c8d9ce2fa97e4623d880`, `cargo_lock_fnv1a128 = 8d29cd24b1fbdbb743cf5c0b3933b22d`, `source_tree_fnv1a128 = c421da40c97fd230df506323815210e8`.  
**Artifacts:** [census_smoke_0_19.json](census_smoke_0_19.json) (`0..=19`, 20 seeds) and [census_dev_20_219.json](census_dev_20_219.json) (`20..=219`, 10 × 20 = 200 seeds).

## 1. Apparatus, Bank Isolation, and Palette MDL Summary

1. **Seed-Bank Isolation (`src/stats.rs`, `src/lib.rs`, `tests/cli.rs`):**
   - Wired `arkhe census-m4b` using `check_m4b_exploratory_seed_range` BEFORE any task execution.
   - Kept M1–M4a closed/consumed holdout banks (`10000..=10019`, `30000..=30019`, `40000..=40019`, `50000..=50019`, `50100..=50199`, `60000..=60099`) unconditionally closed (`allow_with_flag: false`) and rejected overlap with M4b locked development (`2220..=2419`), confirmation (`20300..=20399`), and proposed holdout (`60100..=60199`) in [src/stats.rs](../../../src/stats.rs) and [tests/cli.rs](../../../tests/cli.rs).
2. **Read-Only S-A Snapshot Instrumentation ([census.rs](../../../src/verify_m4b/census.rs)):**
   - Evaluated the 16 tasks of the unchanged M4a spontaneous (`SP`) registry ([src/verify_m4a/tasks.rs](../../../src/verify_m4a/tasks.rs)): `Period6_LagRedundancy`, `MV_Periodic`, `MV_Lfsr`, and `ChannelFault`, each at uniform `k = 1, 2` and `Clean` / `Noisy` under reference schedule **S-A** (`SleepSchedule::ConsistencyOnly`), compute-paired via `wake_node_evals` identically to `explore-m4a`.
   - Stratified explicitly into `clean_sp` (6 tasks), `noisy_sp` (6 tasks), `fault_stress_clean` (2 tasks), and `fault_stress_noisy` (2 tasks), isolating `ChannelFault` even in nominally Clean runs (`fault_stress_*`).
   - Retained zero-onset episodes (`episodes_without_onset`) and collected strictly read-only circuit snapshots at both **scheduled sleep opportunities** (including skipped segments) and **actual sleep onsets** (zero learner/RNG/economy mutation; `golden_traces` untouched). Evaluator oracle correctness labels never enter the learner.
   - Deduplicated each structural occurrence once per circuit across repeated snapshots/ticks (`is_maximal` non-subsumed canonical key + structural boundary context + ordinal instance index) while tracking `actual_onset_accessible` vs `skipped_onset_only`.
3. **Uniquely-Decodable Palette MDL & Candidate Classes ([src/metrics/mdl.rs](../../../src/metrics/mdl.rs), [subgraphs.rs](../../../src/verify_m4b/subgraphs.rs)):**
   - Added `L(palette) + L(circuit | palette)` (`palette_circuit_code_bits_with_tax`) reducing bit-identically (`0.0` bit diff) to `circuit_code_bits_with_tax` when the palette is empty. Encodes each macro definition + typed boundary interface (`input_arity`, `output_arity`, `wire_delay`, `body`) once, pays call opcodes and whole-graph opcode/wire/`SPLIT` repricing across the host circuit, retains definition debt even on 1 call, rejects overlapping interiors and hidden external dependencies, and verifies §4.4 stateful port-history determinism (combinational exhaustively up to `2^(k*m) <= 4096`; bounded sequential state-space product + reset alignment up to `4096` product states / `64` unroll steps).
   - Default bounded interface envelope: `max_inputs <= 4`, `max_outputs <= 2`, `max_total_ports <= 6`, `max_nodes <= 12`, with sensitivity reported across `max_total_ports in 2..=6`.
   - Separated **Class (a)** identical / port-permuted repeated cones (normalizing symmetric `Split` outputs `0`/`1` and commutative operand order) from **Class (b)** distinct equivalent held forms (H7), filtering dead-`Split` detours, subset overlaps, single-node identities, and width-1 `Add`/`Sub` GF(2) aliases into `TrivialIdentity` while retaining `NonTrivialCombinational` and `NonTrivialSequential` candidates.

## 2. Runtime Gate & Aggregate Stratum Summary

- **Smoke run (`0..=19`, 20 seeds × 16 tasks = 320 episodes):** wall clock `33.873 s` (`1.694 s/seed`), projected 200-seed runtime `338.733 s` (~`5.65 min`, well inside the `<= 30 min` / `1800 s` gate); `guardrail_bound_runs_total = 0` (`sprout_blocked_max_nodes = 0`); `controls.all_passed = true` (`10/10`).
- **Development exploratory sweep (`20..=219`, 200 seeds × 16 tasks = 3,200 episodes):** wall clock `336.425 s` (~`5.61 min`, `1.682 s/seed`); `guardrail_bound_runs_total = 0` (`sprout_blocked_max_nodes = 0`, `reserve_mismatch_floored = 0`); `controls.all_passed = true` (`10/10`). (`sprout_budget_exhausted = 148,136`, `candidate_undecidable = 90,288`, `candidate_list_truncated = 59,458` reflect normal R2/M4a operational budgets with zero structural guardrail violations.)

| Stratum | Tasks | Episodes | Actual onset ep (`no-onset`) | Target correct end | `B > 0` actual onset | `B > 0` skipped only | Non-trivial H7 any | Dedup rep (`act / skip`) | Dedup H7 (`act / skip`) | Max `B` (`B_opt`) bits |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `clean_sp` | 6 | 1200 | 1000 (200) | 1200 | 1000 | 0 | 800 | 87000 / 8800 | 5400 / 0 | 568.26 (575.60) |
| `noisy_sp` | 6 | 1200 | 792 (408) | 1200 | 577 | 342 | 251 | 19253 / 24250 | 712 / 53 | 531.98 (539.99) |
| `fault_stress_clean` | 2 | 400 | 400 (0) | 400 | 400 | 0 | 400 | 47160 / 42803 | 1289 / 2390 | 650.83 (655.28) |
| `fault_stress_noisy` | 2 | 400 | 40 (360) | 277 | 37 | 305 | 55 | 1926 / 23260 | 36 / 219 | 519.20 (525.87) |

In `noisy_sp`, `339` episodes meet `B_opt > 0` only at skipped opportunities (`585` at actual onsets, `924` total), compared with `342` exact skipped-only (`577` actual onset, `919` total) because 3 episodes pass `B_opt > 0` at actual onset while failing exact whole-graph `B > 0` there and passing `B > 0` later at skipped slots.

## 3. Per-Task Census (`20..=219`, 200 Seeds per Task)

All counts below are over `held_circuits = 200` per task under paired S-A (`ConsistencyOnly`).

### 3.1 Episode Access, Correctness, Size, and Profitable Opportunity Rates

| Task | Stratum | Ep act (`none`) | Onsets / skip | Target ok end | Nodes med `[min..max]` | Rep any (`B > 0`) | H7 any (`B > 0`) | `B > 0` (`act / skip_only`) |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `SP:MV_Periodic:k1:clean` | `clean_sp` | 200 (0) | 3000 / 200 | 200 | 27.0 `[27..27]` | 200 (200) | 200 (0) | 200 / 0 |
| `SP:MV_Lfsr:k1:clean` | `clean_sp` | 200 (0) | 2800 / 600 | 200 | 65.0 `[65..65]` | 200 (200) | 200 (200) | 200 / 0 |
| `SP:Period6_LagRedundancy:k1:clean` | `clean_sp` | 200 (0) | 3000 / 400 | 200 | 16.0 `[16..16]` | 200 (200) | 200 (200) | 200 / 0 |
| `SP:MV_Periodic:k2:clean` | `clean_sp` | 200 (0) | 3000 / 400 | 200 | 48.0 `[48..48]` | 200 (200) | 0 (0) | 200 / 0 |
| `SP:MV_Lfsr:k2:clean` | `clean_sp` | 200 (0) | 2800 / 600 | 200 | 77.0 `[77..77]` | 200 (200) | 200 (200) | 200 / 0 |
| `SP:Period6_LagRedundancy:k2:clean` | `clean_sp` | 0 (200) | 0 / 6200 | 200 | 7.0 `[7..7]` | 200 (0) | 0 (0) | 0 / 0 |
| `SP:MV_Periodic:k1:noisy` | `noisy_sp` | 198 (2) | 2879 / 459 | 200 | 17.0 `[5..30]` | 200 (179) | 42 (13) | 186 / 1 |
| `SP:MV_Lfsr:k1:noisy` | `noisy_sp` | 62 (138) | 393 / 5421 | 200 | 28.0 `[7..69]` | 197 (195) | 29 (28) | 61 / 135 |
| `SP:Period6_LagRedundancy:k1:noisy` | `noisy_sp` | 138 (62) | 1523 / 3196 | 200 | 16.0 `[7..16]` | 200 (138) | 119 (119) | 136 / 2 |
| `SP:MV_Periodic:k2:noisy` | `noisy_sp` | 198 (2) | 2558 / 1129 | 200 | 27.0 `[11..44]` | 200 (198) | 60 (47) | 193 / 5 |
| `SP:MV_Lfsr:k2:noisy` | `noisy_sp` | 1 (199) | 13 / 6175 | 200 | 38.0 `[30..76]` | 200 (200) | 1 (1) | 1 / 199 |
| `SP:Period6_LagRedundancy:k2:noisy` | `noisy_sp` | 195 (5) | 390 / 5420 | 200 | 7.0 `[7..7]` | 200 (0) | 0 (0) | 0 / 0 |
| `SP:ChannelFault:k1:clean` | `fault_stress_clean` | 200 (0) | 200 / 1000 | 200 | 45.0 `[27..46]` | 200 (200) | 200 (200) | 200 / 0 |
| `SP:ChannelFault:k2:clean` | `fault_stress_clean` | 200 (0) | 400 / 800 | 200 | 71.0 `[71..71]` | 200 (200) | 200 (200) | 200 / 0 |
| `SP:ChannelFault:k1:noisy` | `fault_stress_noisy` | 39 (161) | 50 / 1300 | 200 | 11.0 `[2..70]` | 197 (180) | 55 (54) | 36 / 144 |
| `SP:ChannelFault:k2:noisy` | `fault_stress_noisy` | 1 (199) | 1 / 1398 | 77 | 8.0 `[0..32]` | 200 (162) | 0 (0) | 1 / 161 |

### 3.2 Optimistic Bound vs Exact Whole-Graph Re-Encoding Bits & Deduplicated Occurrences

`Best B` covers all classes (Class (a) repeated cones, non-trivial H7, and trivial aliases tracked separately); `Rep B` and `H7 B` isolate Class (a) repeated cones and Class (b) non-trivial H7 candidates respectively (`—` indicates no non-trivial H7 candidate found in that task).

| Task | Final `L_bef` med bits | `B_opt` med (`max`) | Best `B` med (`max`) | `Rep B` med | Non-trivial `H7 B` med (`max`) | Dedup rep (`act / skip`) | Dedup H7 (`act / skip`) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `SP:MV_Periodic:k1:clean` | 472.19 | 47.64 (47.64) | 44.30 (44.30) | 21.31 | -1.29 (-1.29) | 5200 / 2000 | 800 / 0 |
| `SP:MV_Lfsr:k1:clean` | 1160.26 | 447.15 (447.15) | 440.70 (440.70) | 440.70 | 162.53 (162.53) | 32600 / 3000 | 3400 / 0 |
| `SP:Period6_LagRedundancy:k1:clean` | 234.19 | 39.69 (39.69) | 38.14 (38.14) | 4.92 | 38.14 (38.14) | 3200 / 800 | 800 / 0 |
| `SP:MV_Periodic:k2:clean` | 894.45 | 64.09 (64.09) | 55.42 (55.42) | 55.42 | — | 15400 / 0 | 0 / 0 |
| `SP:MV_Lfsr:k2:clean` | 1440.98 | 575.60 (575.60) | 568.26 (568.26) | 568.26 | 111.02 (111.02) | 30600 / 2600 | 400 / 0 |
| `SP:Period6_LagRedundancy:k2:clean` | 95.45 | -2.95 (-2.95) | -3.62 (-3.62) | -3.62 | — | 0 / 400 | 0 / 0 |
| `SP:MV_Periodic:k1:noisy` | 276.79 | 23.30 (109.86) | 20.27 (106.30) | 19.96 | -2.84 (64.89) | 5136 / 714 | 110 / 9 |
| `SP:MV_Lfsr:k1:noisy` | 446.53 | 128.19 (524.17) | 125.08 (517.72) | 125.08 | 8.14 (134.38) | 3692 / 6996 | 66 / 9 |
| `SP:Period6_LagRedundancy:k1:noisy` | 234.19 | 39.69 (40.97) | 38.14 (39.19) | 4.92 | 38.14 (39.19) | 2195 / 1825 | 248 / 29 |
| `SP:MV_Periodic:k2:noisy` | 460.93 | 43.49 (241.10) | 37.48 (236.21) | 37.48 | 217.61 (236.21) | 7649 / 2756 | 284 / 6 |
| `SP:MV_Lfsr:k2:noisy` | 662.02 | 152.84 (539.99) | 147.95 (531.98) | 147.95 | 129.99 (129.99) | 191 / 11559 | 4 / 0 |
| `SP:Period6_LagRedundancy:k2:noisy` | 95.45 | -2.95 (-2.95) | -3.62 (-3.62) | -3.62 | — | 390 / 400 | 0 / 0 |
| `SP:ChannelFault:k1:clean` | 752.74 | 436.84 (655.28) | 431.50 (650.83) | 431.50 | 205.30 (424.95) | 13000 / 35258 | 402 / 2390 |
| `SP:ChannelFault:k2:clean` | 1296.84 | 582.23 (582.23) | 576.45 (576.45) | 568.26 | 111.02 (124.94) | 34160 / 7545 | 887 / 0 |
| `SP:ChannelFault:k1:noisy` | 167.34 | 128.19 (525.87) | 125.08 (519.20) | 125.08 | 120.96 (143.12) | 1884 / 10960 | 36 / 219 |
| `SP:ChannelFault:k2:noisy` | 131.77 | 152.84 (163.20) | 147.95 (159.87) | 147.95 | — | 42 / 12300 | 0 / 0 |

Note on `SP:MV_Periodic:k1:clean` and `SP:ChannelFault:k2:clean`: `trivial_equiv_circuits_any = 200/200` (width-1 `Add`/`Sub` alias on `MV_Periodic:k1:clean` or dead-wire detour on `ChannelFault:k2:clean`) gives `Best B = 44.30` / `576.45`, while separating `TrivialIdentity` leaves Class (a) repeated `B = 21.31` / `568.26` and non-trivial H7 `B = -1.29` / `111.02` respectively.

## 4. Candidate Morphology, Sensitivity to Interface Size, and Break-Even Economics

1. **Observed Spontaneous Non-Trivial H7 Motifs:**
   - **`SP:Period6_LagRedundancy:k1:clean` (`200/200` profitable, `B = 38.14 bits`, `B_opt = 39.69 bits`, break-even `2` instances) & `:k1:noisy` (`119/200` profitable, `B = 38.14..39.19 bits`):** Retiming equivalence over `I1O2` (`4` vs `5` nodes, `3` vs `4` registers): `DLY@0(I0) -> SPL -> (O0, DLY@0(DLY@0) -> O1)` vs `SPL(I0) -> (DLY@0 -> O0, DLY@0^3 -> O1)`. Both compute `(x[t-1], x[t-3])`, saving one `Delay` across `Split` at 2 uses (`L_bef = 234.19`, `L_pal = 64.36`, `L_circ = 131.69`). A related `I2O2` variant (`DLY@0(I0) -> SPL -> (DLY@0 -> O0, SUB(I1,·) -> O1)` vs `SPL(I0) -> (ADD(I1, DLY@0) -> O0, DLY@0^2 -> O1)`) saves `B = 26.85 bits`.
   - **`SP:MV_Periodic:k2:noisy` (`47/200` profitable, `B = 217.61` median / `236.21 bits` max, break-even `2`):** Autonomous `I0O2` period-6 shift-register rings (`11` nodes, `7` registers) tapping different phase pairs along isomorphic rotated cycles (e.g. seed `156`, `L_bef = 791.47`, `L_pal = 174.04`, `L_circ = 381.23`, saving `236.21 bits` at multiplicity `2`).
   - **`SP:MV_Lfsr:k1:clean`, `:k2:clean`, `ChannelFault:k1:clean`, `:k2:clean`, and `MV_Lfsr:k1/k2:noisy`:** Rich non-trivial sequential equivalences (`162.53 bits` in `MV_Lfsr:k1:clean`, `111.02 bits` in `MV_Lfsr:k2:clean`, up to `424.95 bits` in `ChannelFault:k1:clean`); repeated shift-register lag chains (`DLY^4`, `DLY^8`, `SPL + DLY^7`) achieve higher exact `B` (`440.70–650.83 bits`), so top-3 per-task witness slots are dominated by Class (a) cones while `best_h7_exact_savings_stats` tracks Class (b) separately.
2. **Observed Class (a) Repeated Cones & Break-Even Multiplicity:**
   - Shift-register lag prefixes (`DLY^3`, `DLY^4`, `DLY^8` with `I1O1`, `mult = 3..12`) and split-delay motifs (`SPL + DLY^7` with `I1O2`, `SPL(I0) + SUB(DLY^4(I1), ·)` with `I2O2`) consistently break even at `exact_break_even_multiplicity = 2` (except shorter `2`-node cones such as `SPL + DLY` in `MV_Periodic:k1:clean`, which break even at `3` and yield `+21.31 bits` at `mult = 4`, and `DLY@1 -> DLY@0` in `Period6_LagRedundancy:k2`, which breaks even at `3` so stays unprofitable at `mult = 2` with `B = -3.62 bits`).
3. **Sensitivity to Interface Size (`max_total_ports in 2..=6` across strata):**

| Stratum (`episodes`) | `ports <= 2` Rep (`H7`) `B > 0` | `ports <= 3` Rep (`H7`) `B > 0` | `ports <= 4` Rep (`H7`) `B > 0` | `ports <= 5` Rep (`H7`) `B > 0` | `ports <= 6` Rep (`H7`) `B > 0` |
| :--- | ---: | ---: | ---: | ---: | ---: |
| `clean_sp` (1200) | 600 (0) | 1000 (600) | 1000 (600) | 1000 (600) | 1000 (600) |
| `noisy_sp` (1200) | 626 (40) | 873 (202) | 910 (207) | 910 (208) | 910 (208) |
| `fault_stress_clean` (400) | 400 (0) | 400 (400) | 400 (400) | 400 (400) | 400 (400) |
| `fault_stress_noisy` (400) | 341 (0) | 342 (52) | 342 (52) | 342 (54) | 342 (54) |

- At `ports <= 2`, `SP:MV_Periodic:k1:clean` (`max_rep_B = -4.77 bits`) and `SP:Period6_LagRedundancy:k1:clean` (`max_rep_B = -3.17 bits`) show **zero** profitable Class (a) or Class (b) candidates because their reusable motifs are `I1O2` (`3` ports).
- Expanding to `ports <= 3` captures nearly all Clean opportunity (`clean_sp`: `600 -> 1000` repeated, `0 -> 600` H7) and `fault_stress_clean` H7 (`0 -> 400`).
- Expanding to `ports <= 4` captures `I2O2` motifs in `noisy_sp` (`rep: 873 -> 910`, `H7: 202 -> 207`) and surfaces `SP:MV_Periodic:k1:clean` `I2O2` H7 (`B_opt = +3.38` optimistic vs `B = -1.29` exact whole-graph repricing — confirming exact whole-graph pricing suppresses optimistic false positives). `ports >= 5` adds only `3` noisy H7 episodes (`207 -> 208` in `noisy_sp`, `52 -> 54` in `fault_stress_noisy`), saturating by `ports = 5..6`.

## 5. Positive & Negative Controls (`k = 1, 2`, Excluded from Spontaneous Counts)

| Control ID | `k` | Verdict | `L_before` | `L_after` | `B` (`B_opt`) | Outcome detail |
| :--- | ---: | :--- | ---: | ---: | ---: | :--- |
| `control_a1_planted_repeated_cone_k1` | 1 | PASS | 507.793 | 213.217 | +294.576 (+294.576) | `mult=4` × 6-node cone |
| `control_a2_planted_distinct_equivalent_k1` | 1 | PASS | 333.952 | 201.619 | +132.334 (+132.334) | `instances=4`, `x*(y+z)` (`2` nodes) vs `x*y+x*z` (`4` nodes) |
| `control_b_already_minimal_k1` | 1 | PASS | 41.974 | 64.782 | -22.807 (`None`) | Minimal circuit `B <= 0`; single-call debt `-22.807` |
| `control_c_wrong_width_and_sub_k1` | 1 | PASS | — | — | — | `x-y == y-x` combinational (4 vals), cross-width & iface rejected |
| `control_d_shared_interior_hidden_dep_k1` | 1 | PASS | 70.340 | — | — | Overlap rejected, hidden external dep rejected, no double count |
| `control_a1_planted_repeated_cone_k2` | 2 | PASS | 507.793 | 213.217 | +294.576 (+294.576) | `mult=4` × 6-node cone |
| `control_a2_planted_distinct_equivalent_k2` | 2 | PASS | 333.952 | 201.619 | +132.334 (+132.334) | `instances=4`, `x*(y+z)` (`2` nodes) vs `x*y+x*z` (`4` nodes) |
| `control_b_already_minimal_k2` | 2 | PASS | 41.974 | 64.782 | -22.807 (`None`) | Minimal circuit `B <= 0`; single-call debt `-22.807` |
| `control_c_wrong_width_and_sub_k2` | 2 | PASS | — | — | — | Refuted at tick 0 on `(1,0)`: `out_a=[1]`, `out_b=[3]` |
| `control_d_shared_interior_hidden_dep_k2` | 2 | PASS | 70.340 | — | — | Overlap rejected, hidden external dep rejected, no double count |

## 6. Scientific Readout & Implications for Phase 2

1. **Both Class (a) dictionary repetition and Class (b) non-trivial H7 equivalences exist abundantly in spontaneous S-A circuits (`20..=219`):**
   - `clean_sp` achieves `1000/1200` profitable exact re-encodings and `600/1200` profitable non-trivial sequential H7 candidates (`Period6_LagRedundancy:k1:clean` `200/200`, `MV_Lfsr:k1:clean` `200/200`, `MV_Lfsr:k2:clean` `200/200`). No Phase 1 kill criterion (§5 Opportunity) triggers.
2. **All observed profitable non-trivial H7 equivalences in SP are sequential (`NonTrivialSequential`), not combinational:**
   - Combinational cones in learned `SP` predictors are small relative to register/split chains, so non-trivial H7 opportunities arise via register retiming (`DLY -> SPL -> DLY^k` vs `SPL -> DLY, DLY^{k+1}`) and phase-rotated shift-register equivalence. Phase 2's verifier and transactional surgery must therefore support **bounded sequential state-map certification and stateful macro instantiation/expansion** from the outset (not combinational-only cones), while keeping combinational exact enumeration covered by controls (`control_a2`).
3. **Access-gating split is sharp in noisy and fault regimes (not in Clean SP except `Period6:k2`):**
   - In `clean_sp`, every profitable episode (`1000/1000`) is accessible at an **actual S-A sleep onset**; `SP:Period6_LagRedundancy:k2:clean` stays tiny (`7` nodes, `0/200` onsets, `B = -3.62 <= 0`).
   - Conversely, in `noisy_sp` and `fault_stress_noisy`, `342/919` (`37.2%`) and `305/342` (`89.2%`) profitable episodes occur **exclusively at skipped S-A sleep opportunities** where no scoreable comparator passed S-A gating (`MV_Lfsr:k2:noisy`: `199/200` skipped-only; `ChannelFault:k2:noisy`: `161/162` skipped-only). Under §2/§5, those represent an S-A sleep-trigger / comparator-accessibility gap on Noisy/Fault tasks rather than absence of circuit structure, whereas `clean_sp` provides direct onset-accessible targets for Phase 2–3.
4. **Interface sizing recommendation for Phase 2:**
   - `max_total_ports = 4` (`max_inputs <= 4`, `max_outputs <= 2`) captures essentially the full opportunity frontier (`99.7%` of `max_ports = 6` profitable H7 episodes across all 4 strata) while pruning unnecessary `5..6`-port combinatorics.

## 7. Verification Record

- `cargo test --locked --lib metrics::mdl` (14 passed, 0 failed)
- `cargo test --locked --lib stats` (10 passed, 0 failed)
- `cargo test --locked --lib verify_m4b` (1 passed, 0 failed)
- `cargo test --locked --test m4b_census` (9 passed, 0 failed)
- `cargo test --locked --test cli` (9 passed, 0 failed)
- `cargo clippy --all-targets --all-features -- -D warnings` (passed cleanly)
- Smoke `census-m4b --seed-offset 0 --seeds 20 --banks 1` (`t_20 = 33.873 s`, projected `200`-seed `338.733 s <= 1800 s`, `guardrail_bound_runs_total = 0`, `10/10` controls passed)
- Exploratory census `census-m4b --seed-offset 20 --seeds 20 --banks 10` (`336.425 s`, `guardrail_bound_runs_total = 0`, `10/10` controls passed)
