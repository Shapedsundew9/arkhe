# Pre-M5 WP2 Summary: Paired Exploratory Envelope Perturbation (Budget Bank `3_400..=3_499`)

**Date:** 2026-12-06  
**Status:** Exploratory diagnostic (`DR #63(b)` unchanged; not literal R-G4 compliance; not an M5 gate)  
**Plan:** [`docs/pre_m5_noisy_robustness_plan.md`](../../pre_m5_noisy_robustness_plan.md)

## 0. Provenance & Run Receipt

| Field | Value |
| :--- | :--- |
| **Source commit** | `ffdda378072a44f22a46d394d972e7fb8388ead3` (`ffdda37`, `git_dirty: false`) |
| **Exact command** | `target/release/arkhe pre-m5-diagnostic --allocation budget --seed-offset 3400 --seeds 100 --output /tmp/pre_m5_budget_ffdda37.json` *(16 threads, default `available_parallelism`)* |
| **Frozen manifest** | `PRE_M5_WP0B_DIAGNOSTIC_V1` (`docs/manifests/pre_m5_diagnostic_manifest.json`, `fnv1a128 = 6e0b896cd4116c5fb243d7463788944d`, `4,620` B) |
| **Seed allocation** | `Budget` (`3_400..=3_499`, `100` seeds × `8` Noisy related cells = `800` paired cases/factor) |
| **Raw output (uncommitted)** | `/tmp/pre_m5_budget_ffdda37.json` (`179,574,539` B), SHA-256 `736dca1fe7b38d6a209ca4f5b8ab8c8389dd36c3fef2920bc18740884b95a04c` |
| **Wall-clock elapsed** | `258.54 s` overall (`budget_factor_1 = 0.0431 s`, `budget_factor_2 = 180.2768 s`, shared baseline + source batch `~78.22 s`) |
| **Inspection (`inspect_verify_json.py`)** | `budget_factor_1`: `audit=Failed`, `stop=False`, `analysis_allowed=True`, `errors=0`, `sprout_blocked_max_nodes=0`; `budget_factor_2`: `audit=Failed`, `stop=False`, `analysis_allowed=True`, `errors=0`, `sprout_blocked_max_nodes=0` |

**Audit-stop & identity checks:** Under the 2026-12-06 User ruling (Option 1), zero `SproutBlockedMaxNodes` bindings (`0` across all `800` shared sources and all `800 × 3` target arms at both factors) and complete audit coverage/telemetry (`coverage_complete = true`, `telemetry_complete = true`, `case_errors = 0`) set `stop = false` and `analysis_allowed = true`, retaining `AuditStatus::Failed` non-guardrail bindings for Rule-5 triage. Factor-1 outputs match the canonical baseline identically across all `800` `(task, seed)` pairs.

**Universal `G4C.1`/`G4C.2` invariants:** At both Factor 1 and Factor 2, `max_tick_diff = 0`, `max_conservation_err = 2.342e-14` (F1) and `2.956e-14` (F2) (`<= 1e-11`), `common_stream_nonneg_mdl = 800/800`, `cert_failures = 0`, `atomic_vs_expanded_mismatches = 0`, `dag_violations = 0`, `register_aliasing_violations = 0`, and `unretired_stale_macros = 0`.

---

## 1. Paired Outcomes, Exact McNemar Tests & Exploratory Gate Verdicts

`k=1` cells are reported for **characterization only**; `k=2` cells are the registered Noisy `G4C.3` (`M=4`, `α = 0.01/4 = 0.0025`) and `G4C.4` (`M=1`, `α = 0.01`) cells. CIs use Newcombe Method 10 paired score intervals (`95%`); McNemar tests are exact two-sided binomial tests on `(n10, n01)`.

| Task | Scope | Metric | Factor 1 | Factor 2 | `(n11, n10, n01, n00)` | `Δ (F2 − F1)` [95% Newcombe CI] | Exact McNemar `p` | Sig (`α`) |
| :--- | :---: | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `T4:RhythmRecombination:k1:noisy` | `char_k1` | `G4C.3` | `0/100` | `0/100` | `(0, 0, 0, 100)` | `+0.000` `[-0.0370, +0.0370]` | `1.0` | no |
| `T4:SharedTapLfsr:k1:noisy` | `char_k1` | `G4C.3` | `0/100` | `0/100` | `(0, 0, 0, 100)` | `+0.000` `[-0.0370, +0.0370]` | `1.0` | no |
| `T4:SpatialCA:k1:noisy` | `char_k1` | `G4C.3` | `0/100` | `0/100` | `(0, 0, 0, 100)` | `+0.000` `[-0.0370, +0.0370]` | `1.0` | no |
| `T4:Level2Composite:k1:noisy` | `char_k1` | `G4C.3` | `0/100` | `0/100` | `(0, 0, 0, 100)` | `+0.000` `[-0.0370, +0.0370]` | `1.0` | no |
| `T4:Level2Composite:k1:noisy` | `char_k1` | `G4C.4` | `0/100` | `0/100` | `(0, 0, 0, 100)` | `+0.000` `[-0.0370, +0.0370]` | `1.0` | no |
| `T4:RhythmRecombination:k2:noisy` | `reg_k2` | `G4C.3` | `8/100` | `8/100` | `(8, 0, 0, 92)` | `+0.000` `[-0.0311, +0.0311]` | `1.0` | no |
| `T4:SharedTapLfsr:k2:noisy` | `reg_k2` | `G4C.3` | `98/100` | `100/100` | `(98, 0, 2, 0)` | `+0.020` `[-0.0197, +0.0700]` | `0.50` | no |
| `T4:SpatialCA:k2:noisy` | `reg_k2` | `G4C.3` | `20/100` | `20/100` | `(20, 0, 0, 80)` | `+0.000` `[-0.0222, +0.0222]` | `1.0` | no |
| `T4:Level2Composite:k2:noisy` | `reg_k2` | `G4C.3` | `35/100` | `39/100` | `(35, 0, 4, 61)` | `+0.040` `[+0.0013, +0.0791]` | `0.125` | no |
| `T4:Level2Composite:k2:noisy` | `reg_k2` | `G4C.4` | `35/100` | `28/100` | `(24, 11, 4, 61)` | `-0.070` `[-0.1443, +0.0048]` | `0.1185` | no |

Additional arm-lock and `G4C.5` paired counts:
- **Arm A / Arm B `locked_at_end`:** `0/100` on all cells except `SpatialCA:k2:noisy` (`6/100` at both Factor 1 and Factor 2 for both A and B; `n10 = n01 = 0`).
- **Arm C `locked_at_end`:** identical to `G4C.3` on 7/8 cells; on `SpatialCA:k2:noisy` Arm C locks `25/100` at both factors (`20` via macro calls + `5` from scratch without macro calls).
- **`G4C.5` (on the 8 related cells; full M4c also gates `UnrelatedControl`):** `100/100` at both factors on 7/8 cells; `Level2Composite:k2:noisy` moves from `97/100` (F1: 3 seeds `3403, 3421, 3460` had `target_kt_regret_ca = 0.375, 0.481, 0.449 > 0.05`) to `100/100` (F2: `n01 = 3, p = 0.25`; pooled `g4c5_regret_ca_p95 = 0.00000 <= 0.05` at both factors).

**Exploratory diagnostic gate verdicts (not literal R-G4 compliance):**
- **`G4C.3` (`k=2`, `P_target = 0.06`, `α = 0.0025`, pooled `CP99 >= 0.25`):**
  - Factor 1: `RhythmRecombination` `8/100` (`CP99=0.0297`, `binom_p=0.8537`), `SharedTapLfsr` `98/100` (`0.9186`, `1.0`), `SpatialCA` `20/100` (`0.1156`, `1.0`), `Level2Composite` `35/100` (`0.2420`, `1.0`); pooled `161/400 = 0.4025`, `CP99 LB = 0.3454 >= 0.25` → **DIAGNOSTIC PASS**.
  - Factor 2: `8/100`, `100/100` (`CP99=0.9550`), `20/100`, `39/100` (`CP99=0.2780`); pooled `167/400 = 0.4175`, `CP99 LB = 0.3600 >= 0.25` → **DIAGNOSTIC PASS** *(no verdict flip)*.
- **`G4C.4` (`Level2Composite:k2:noisy`, `P_target = 0.10`, `α = 0.01`):**
  - Factor 1: `35/100` (`CP99=0.2420`, `binom_p=1.0`) → **DIAGNOSTIC PASS**.
  - Factor 2: `28/100` (`CP99=0.1812`, `binom_p=1.0`) → **DIAGNOSTIC PASS** *(no verdict flip, despite `−7` net regressions analyzed in §4)*.

---

## 2. Separate A/B/C Work, Nominal Caps, Ratios, Excess & Stage Caps

Across all `800 × 2` paired cases, `requested_cap == actual_cap` (`0` mismatches) and `cap_overrun == 0` (`0` overruns). At Factor 1, `zero_subsidy_contained = 800/800` and `hindsight_wake_parity_ok = 800/800`. Factor 2 deliberately relaxes B/C caps to `2×` frozen references, breaking equal-compute containment (`zero_subsidy_contained = 532/800`, `hindsight_wake_parity_ok = 380/800`).

| Task (Factor) | Mean Raw `A / B / C` (M evals) | Mean Nominal Cap `B / C` (M) | Mean `B/A` (med, max) | Mean `C/A` (med, max) | Cases `> max(A,B)` `B / C` | Max Excess `B / C` | Arm C Stage Caps Bounded Obs `[min..max]` (`stg2` / `stg3` / `surg`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| `RhythmRecomb:k1` (F1) | `2.87 / 2.87 / 2.86` | `2.87 / 2.87` | `1.000 (1.000, 1.000)` | `1.000 (1.000, 1.000)` | `0 / 0` | `0 / 0` | `1982 [1..4.82M]` / `13 [0.46M..2.60M]` / `71426 [0..4.82M]` |
| `RhythmRecomb:k1` (F2) | `2.87 / 2.87 / 2.89` | `5.73 / 5.73` | `1.000 (1.000, 1.000)` | `1.010 (1.000, 1.703)` | `0 / 4` | `0 / 1.97M` | `1983 [1.75M..9.64M]` / `15 [1.78M..7.42M]` / `74136 [0.83M..9.64M]` |
| `SharedTapLfsr:k1` (F1) | `2.98 / 2.98 / 2.98` | `2.98 / 2.98` | `0.999 (1.000, 1.000)` | `0.999 (1.000, 1.000)` | `0 / 0` | `0 / 0` | `2010 [60.7k..13.65M]` / `18 [0.42M..2.31M]` / `71591 [0..13.65M]` |
| `SharedTapLfsr:k1` (F2) | `2.98 / 3.05 / 2.98` | `5.97 / 5.97` | `1.021 (1.000, 2.000)` | `0.999 (1.000, 1.000)` | `6 / 1` | `2.90M / 2` | `2010 [1.79M..27.30M]` / `18 [3.02M..14.61M]` / `74364 [1.68M..27.30M]` |
| `SpatialCA:k1` (F1) | `2.56 / 2.56 / 2.56` | `2.56 / 2.56` | `1.000 (1.000, 1.000)` | `1.000 (1.000, 1.000)` | `0 / 0` | `0 / 0` | `1934 [55.0k..4.17M]` / `10 [0.25M..1.38M]` / `72640 [0..4.17M]` |
| `SpatialCA:k1` (F2) | `2.56 / 2.63 / 2.56` | `5.12 / 5.12` | `1.027 (1.000, 2.000)` | `1.000 (1.000, 1.000)` | `6 / 0` | `2.78M / 0` | `1934 [1.20M..8.34M]` / `10 [2.67M..5.55M]` / `74007 [1.13M..8.34M]` |
| `Level2Comp:k1` (F1) | `5.44 / 5.44 / 5.44` | `5.44 / 5.44` | `0.999 (1.000, 1.000)` | `1.000 (1.000, 1.000)` | `0 / 0` | `0 / 0` | `3774 [4..9.77M]` / `40 [0.62M..6.45M]` / `147715 [0..9.77M]` |
| `Level2Comp:k1` (F2) | `5.44 / 5.58 / 5.45` | `10.88 / 10.88` | `1.023 (1.000, 1.992)` | `1.002 (1.000, 1.239)` | `6 / 3` | `6.31M / 1.19M` | `3779 [3.49M..19.53M]` / `40 [5.85M..16.22M]` / `147716 [3.35M..19.53M]` |
| `RhythmRecomb:k2` (F1) | `9.77 / 9.64 / 9.48` | `9.77 / 9.77` | `0.986 (0.985, 1.000)` | `0.972 (0.984, 1.000)` | `0 / 0` | `0 / 0` | `1531 [4..14.81M]` / `231 [4..9.68M]` / `36113 [287..14.81M]` |
| `RhythmRecomb:k2` (F2) | `9.77 / 10.04 / 10.86` | `19.55 / 19.55` | `1.028 (1.024, 1.360)` | `1.125 (1.068, 1.979)` | `96 / 93` | `3.56M / 5.71M` | `1534 [3.14M..29.62M]` / `238 [0.65M..24.48M]` / `38347 [10.9k..29.62M]` |
| `SharedTapLfsr:k2` (F1) | `7.14 / 7.14 / 6.92` | `7.14 / 7.14` | `0.999 (1.000, 1.000)` | `0.969 (0.961, 1.000)` | `0 / 0` | `0 / 0` | `1224 [1..9.13M]` / `188 [1..0.57M]` / `34168 [8..9.13M]` |
| `SharedTapLfsr:k2` (F2) | `7.14 / 7.61 / 14.07` | `14.28 / 14.28` | `1.066 (1.058, 1.676)` | `1.970 (1.978, 1.999)` | `98 / 100` | `4.70M / 8.87M` | `1230 [3..18.25M]` / `197 [1..9.69M]` / `35269 [3.38k..18.25M]` |
| `SpatialCA:k2` (F1) | `9.49 / 9.27 / 9.27` | `9.49 / 9.49` | `0.978 (0.989, 0.999)` | `0.978 (0.988, 0.999)` | `0 / 0` | `0 / 0` | `1135 [4..16.55M]` / `298 [4..12.62M]` / `36148 [9..16.55M]` |
| `SpatialCA:k2` (F2) | `9.49 / 10.38 / 9.65` | `18.97 / 18.97` | `1.107 (1.064, 1.733)` | `1.024 (0.998, 1.960)` | `97 / 34` | `5.91M / 6.08M` | `1135 [0.60M..33.10M]` / `282 [0.58M..28.46M]` / `36618 [20.9k..33.10M]` |
| `Level2Comp:k2` (F1) | `16.82 / 16.79 / 16.79` | `16.82 / 16.82` | `0.998 (1.000, 1.000)` | `0.998 (1.000, 1.000)` | `0 / 0` | `0 / 0` | `3472 [1..25.43M]` / `138 [1..7.29M]` / `90124 [0..25.43M]` |
| `Level2Comp:k2` (F2) | `16.82 / 18.89 / 24.63` | `33.64 / 33.64` | `1.125 (1.110, 1.411)` | `1.465 (1.264, 2.000)` | `99 / 100` | `5.92M / 20.72M` | `3509 [3..50.86M]` / `165 [2..32.72M]` / `105748 [1.97k..50.86M]` |

*(Note: `100%` of stage-2, stage-3, and surgery observations were bounded across all cells and factors; `unbounded_observations = 0` everywhere.)*

---

## 3. Source-Cache Attribution & Shared-Source Dependence

All `800` `SourceCacheKey` entries (`8` source families/widths × `100` seeds, `IndependentSubstitution` `ε = 0.05`) are shared identically between Factor 1 and Factor 2 with **`0` `sprout_budget_exhausted`**, **`0` `consolidation_budget_exhausted`**, and **`0` `sprout_blocked_max_nodes`**.

| Source `(source_id, k)` | Prom Seeds (Commits) | Evals / Acc / Checked / Props | NoProp / RejG1 (`dis`, `no_agr`) / G2 / G3 / G4 | `cand_trunc` | `undecidable` | `res_clip` | `lag_deep` (`lag_b`) | Mean Gain (bits) |
| :--- | :---: | :---: | :---: | ---: | ---: | ---: | :---: | :---: |
| `modular_eqz_delay, k=1` | `0/100 (0)` | `2 / 0 / 0 / 0` | `2 / 0 (0,0) / 0 / 0 / 0` | `2,609` | `36,945` | `55,455` | `5,044 (0)` | `—` |
| `rhythm_kernel, k=1` | `5/100 (5)` | `63 / 5 / 33 / 33` | `6 / 52 (0,24) / 0 / 0 / 0` | `2,882` | `30,477` | `1,651,654` | `4,156 (1)` | `32.40` |
| `shared_tap_lfsr, k=1` | `1/100 (1)` | `20 / 1 / 96 / 133` | `9 / 99 (0,4) / 0 / 0 / 0` | `2,659` | `34,169` | `572,811` | `4,438 (0)` | `142.01` |
| `spatial_ca_kernel, k=1` | `0/100 (0)` | `1 / 0 / 0 / 0` | `1 / 0 (0,0) / 0 / 0 / 0` | `3,111` | `42,987` | `2,151` | `7,744 (0)` | `—` |
| `modular_eqz_delay, k=2` | `99/100 (99)` | `252 / 99 / 317 / 1482` | `3 / 218 (0,0) / 0 / 0 / 0` | `4,234` | `6,177` | `205,894` | `3,880 (0)` | `63.39` |
| `rhythm_kernel, k=2` | `99/100 (200)` | `1084 / 200 / 383 / 4031` | `360 / 225 (24,18) / 0 / 0 / 0` | `3,497` | `2,833` | `3,264,249` | `1,862 (0)` | `156.39` |
| `shared_tap_lfsr, k=2` | `100/100 (116)` | `230 / 116 / 136 / 852` | `0 / 21 (0,1) / 0 / 0 / 0` | `4,563` | `7,358` | `658,759` | `3,372 (0)` | `61.26` |
| `spatial_ca_kernel, k=2` | `40/100 (40)` | `164 / 40 / 372 / 652` | `1 / 332 (0,0) / 0 / 0 / 0` | `3,613` | `11,429` | `59,630` | `6,972 (0)` | `31.45` |

*(Note: `apply_budget_rejected = 0` and `ring_period_bound = 0` across all `800` sources.)*

**Shared-source dependence (`SpatialCA`, `SharedTapLfsr`, `Level2Composite`):**
- At `k=1`: `shared_tap_lfsr` promotes on `1/100` seeds and `spatial_ca_kernel` on `0/100` (`both = 0`, `LFSR_only = 1`, `neither = 99`), explaining `0/100` two-family composition in `Level2Composite:k1:noisy`.
- At `k=2`: `shared_tap_lfsr` promotes on `100/100` seeds while `spatial_ca_kernel` promotes on `40/100` (`both = 40`, `LFSR_only = 60`). On `Level2Composite:k2:noisy`, **`G4C.3` succeeds on `35/40` (F1) and `39/40` (F2) when both sources promote, versus `0/60` when `spatial_ca_kernel` fails source promotion** (`two_family_composed = 40/40` on the `both` cluster). Within the `40` `CA`-promoted seeds, `SpatialCA:k2:noisy` passes `G4C.3` on `20/40` at both factors (`(CA_G4C3, L2_G4C3)` joint counts: `(18, 2, 17, 63)` at F1; `(20, 0, 19, 61)` at F2). Thus `60%` of `SpatialCA:k2:noisy` and `Level2Composite:k2:noisy` target episodes fail upstream in `spatial_ca_kernel` Gate-1 (`332` Gate-1 loopback/groundedness rejections across `164` evaluations, `0` Gate-2/3/4 rejections).

---

## 4. Target Per-Arm / Per-Port / Per-Stage Binding & Funnel Attribution

### 4.1 Target Bindings (Arm Totals and Registered Target Ports)

Target-arm `cliff` counters aggregate driver ports (`0, 1`, or `0, 1, 2`), registered target ports (`Port 2`, or `Ports 3, 4, 5` for `Level2Composite`), surgery, and `lag_deepening_steps` (`ports` telemetry omits driver ports and records all deepening bands per check, whereas `arm.cliff.candidate_list_truncated` records `last_band + ring`). Across all `k=1` cells (`400` cases/factor), Arm C had `bex = 80` (`64` eval, `16` episode, `0` surgery) at F1 and **`0`** at F2, yet `G4C.3` stayed `0/400` because `393/400` had empty palettes and `7` had macro rejection/failed lock.

| Task (`k=2`, Arm C) | Factor | Lock (`C`) | Macro `att / acc / calls` | Post-Lock `T / F / N` | Arm `cand_trunc` | Arm `res_clip` | Arm `undec` | Arm `bex (e / ep / su)` | Arm `consol_exh` | Target Port `bex` (`e/ep`) & Dominant Rejections (`dis = 100%`) |
| :--- | :---: | :---: | :---: | :---: | ---: | ---: | ---: | :---: | ---: | :--- |
| `RhythmRecomb:k2` | F1 | `8/100` | `73,503 / 35 / 35` | `8 / 20 / 72` | `3,653` | `583,853` | `7,523` | `274 (267 / 7 / 0)` | `0` | `P2: 113 (107/6)`; `rej=52,233` (`pred_err=45,365`, `mdl=4,537`, `debt=2,117`) |
| `RhythmRecomb:k2` | F2 | `8/100` | `77,098 / 35 / 35` | `8 / 20 / 72` | `4,249` | `588,190` | `7,525` | `2 (2 / 0 / 0)` | `0` | `P2: 2 (2/0)`; `rej=53,202` (`pred_err=46,310`, `mdl=4,545`, `debt=2,117`) |
| `SharedTapLfsr:k2` | F1 | `98/100` | `30,620 / 193 / 208` | `98 / 2 / 0` | `1,950` | `1,026,174` | `6,139` | `885 (824 / 14 / 47)` | `1` | `P2: 382 (378/4)`; `rej=40,854` (`pred_err=36,921`, `debt=2,274`, `mdl=1,610`) |
| `SharedTapLfsr:k2` | F2 | `100/100` | `43,356 / 200 / 215` | `100 / 0 / 0` | `3,514` | `1,060,446` | `6,421` | `268 (214 / 7 / 47)` | `0` | `P2: 91 (90/1)`; `rej=45,662` (`pred_err=41,626`, `debt=2,303`, `mdl=1,622`) |
| `SpatialCA:k2` | F1 | `25/100` | `19,431 / 21 / 21` | `20 / 0 / 80` | `3,181` | `1,060,148` | `3,111` | `145 (126 / 19 / 0)` | `9` | `P2: 127 (108/19)`; `rej=48,883` (`pred_err=43,811`, `debt=2,558`, `mdl=2,411`) |
| `SpatialCA:k2` | F2 | `25/100` | `20,283 / 21 / 21` | `20 / 0 / 80` | `3,236` | `1,179,563` | `3,114` | `2 (2 / 0 / 0)` | `0` | `P2: 2 (2/0)`; `rej=48,885` (`pred_err=43,822`, `debt=2,558`, `mdl=2,411`) |
| `Level2Comp:k2` | F1 | `35/100` | `91,809 / 133 / 264` | `35 / 23 / 42` | `5,361` | `290,951` | `10,933` | `1,295 (1,229 / 65 / 1)` | `140` | `P3/4/5: 161/185/151`; `rej=132k/122k/136k` (`pred_err` `98–99%`) |
| `Level2Comp:k2` | F2 | `39/100` | `125,211 / 147 / 288` | `39 / 19 / 42` | `6,701` | `436,026` | `13,645` | `228 (226 / 2 / 0)` | `80` | `P3/4/5: 57/61/94`; `rej=137k/125k/137k` (`pred_err` `98–99%`) |

*(Arm A had `0` `sprout_budget_exhausted` and `0` `consolidation_budget_exhausted` across all cells; Arm B had `bex = 151` F1 / `12` F2 across `k=1` and `1,154` F1 / `0` F2 across `k=2`, with `0` locks beyond Arm A's `6/100` on `SpatialCA:k2:noisy`.)*

### 4.2 Arm C Funnel Partition & Discordant Cases

Mutually exclusive `G4C.3` funnel buckets (`100` seeds/cell):
- `F0`: empty initial palette (`init_pal == 0`); `F1`: `init_pal >= 1`, `0` macro attempts; `F2`: attempts `>= 1`, `0` wake macro calls; `F3`: wake calls `>= 1`, unlocked at end; `F4`: locked but `!strict_beat_ab` (`0` cases everywhere); `PASS`: `G4C.3` pass.

| Task | Factor | `F0` (Empty Pal) | `F1` (No Att) | `F2` (All Rej) | `F3` (Bound/Unlock) | `F4` (No Beat AB) | `PASS` (`G4C.3`) |
| :--- | :---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `RhythmRecombination:k1:noisy` | F1 / F2 | `95 / 95` | `0 / 0` | `3 / 3` | `2 / 2` | `0 / 0` | `0 / 0` |
| `SharedTapLfsr:k1:noisy` | F1 / F2 | `99 / 99` | `0 / 0` | `1 / 1` | `0 / 0` | `0 / 0` | `0 / 0` |
| `SpatialCA:k1:noisy` | F1 / F2 | `100 / 100` | `0 / 0` | `0 / 0` | `0 / 0` | `0 / 0` | `0 / 0` |
| `Level2Composite:k1:noisy` | F1 / F2 | `99 / 99` | `0 / 0` | `1 / 1` | `0 / 0` | `0 / 0` | `0 / 0` |
| `RhythmRecombination:k2:noisy` | F1 / F2 | `1 / 1` | `0 / 0` | `71 / 71` | `20 / 20` | `0 / 0` | `8 / 8` |
| `SharedTapLfsr:k2:noisy` | F1 / F2 | `0 / 0` | `0 / 0` | `0 / 0` | `2 → 0` | `0 / 0` | `98 → 100` |
| `SpatialCA:k2:noisy` | F1 / F2 | `60 / 60` | `0 / 0` | `20 / 20` | `0 / 0` | `0 / 0` | `20 / 20` |
| `Level2Composite:k2:noisy` | F1 / F2 | `0 / 0` | `0 / 0` | `42 / 42` | `23 → 19` | `0 / 0` | `35 → 39` |

*(In `SharedTapLfsr:k2:noisy`, the two seeds `3411` and `3486` were in `F3` at Factor 1 (`target_wake_macro_calls = 2`, unlocked) and moved to `PASS` at Factor 2 (`calls = 3`, `t_lock = 513, 641`).)*

**Why `F2` (`All Rej`) fails even at Factor 2:** Across `RhythmRecombination:k2` (`71` seeds), `SpatialCA:k2` (`20` seeds), and `Level2Composite:k2` (`42` seeds), `target` budget exhaustion drops from `163 / 38 / 99` at Factor 1 to **`0 / 0 / 0`** at Factor 2, yet **zero** `F2` cases convert to `PASS`. Instead, rejections stay dominated by `after_observed_disagreement = 100%`, specifically `prediction_error` (`87%–98.7%`: `32,862 / 37,640` on `RhythmRecombination`, `10,694 / 11,974` on `SpatialCA`, `237,679 / 240,948` on `Level2Composite`) plus `mdl_not_improved` and `debt_amortization`, alongside Markov-blanket cone rejections (`2,350` / `836` / `3`).

**All discordant cases (`G4C.3`, `G4C.4`, and `Arm C` lock):**
1. **Six `G4C.3` `0 → 1` improvements (all from `F3_macro_bound_unlocked`):**
   - `SharedTapLfsr:k2:noisy` seeds `3411` (`calls 2→3`, `t_lock None→513`, `bex e=8→6, su=1→1`) and `3486` (`calls 2→3`, `t_lock None→641`, `bex ep=1→0, con=1→0`).
   - `Level2Composite:k2:noisy` seeds `3404` (`calls 4→6`, `t_lock None→194`, `G4C.4 0→1`), `3425` (`calls 4→7`, `t_lock None→513`, `G4C.4 0→1`), `3429` (`calls 4→6`, `t_lock None→194`, `G4C.4 0→1`), `3474` (`calls 4→6`, `t_lock None→224`, `G4C.4 0→1`).
   *(In all 4 `Level2Composite` `0→1` seeds, one of ports `3` or `5` was unlocked at F1 with `eval_cap`/`episode_envelope` bindings and locked under F2, enabling `level2_promoted`.)*
2. **Eleven `G4C.4` `1 → 0` regressions on `Level2Composite:k2:noisy` (`3411, 3412, 3419, 3423, 3442, 3443, 3445, 3447, 3472, 3481, 3482`):**
   - Every single one of these 11 seeds **passed `G4C.3` and locked all three ports (`3, 4, 5`) at identical `t_lock` values (`64–192`)** at both Factor 1 and Factor 2, yet `level2_promoted` flipped `True → False` (`l2_commits: 1 → 0`, `active_max_reuse_depth: 2 → 1`).
   - Telemetry shows an exact split: at Factor 1 all 11 had `consolidation_budget_exhausted = 3` and `consolidation_node_evals = 721,258–734,722` (committing 1 Level-2 axiom, `net_savings = 2.31` bits), whereas at Factor 2 all 11 had **`consolidation_budget_exhausted = 0`** and **`consolidation_node_evals = 527`** (`0` commits). By contrast, all `24` `1→1` seeds and all `4` `0→1` seeds had `consolidation_budget_exhausted >= 2` (`2` or `3`) and `consolidation_node_evals >= 308,610` at Factor 2.
   - Code attribution (`src/structural/learner/consolidation_ops.rs:99–108, 359–391`): `run_sleep_consolidation` caches `last_completed_consolidation_key` (keyed by `(structure_epoch, comp_count, active_palette_len, promotions_committed, comp_elig_sig)`, not fact-buffer contents) whenever consolidation returns no commit *without* hitting `budget_exhausted` / `stopped_for_downstream_reserve` / Gate-1 / Gate-2 / `proof_unknown`. Under Factor 1's tighter budget, budget exhaustion prevented latching `last_completed_consolidation_key`, allowing a later sleep segment to retry and commit Level-2 composition; under Factor 2's larger budget, the early 527-eval pass finished without budget exhaustion (`consolidation_budget_exhausted = 0`), latched `last_completed_consolidation_key`, and suppressed subsequent Level-2 consolidation.

---

## 5. Answers to the Four R-G4 Review Questions (`WP2`)

1. **Did any diagnostic gate verdict flip?**  
   **No.** `G4C.3` (`k=2`: `161/400 → 167/400`, both diagnostic PASS) and `G4C.4` (`k=2`: `35/100 → 28/100`, both diagnostic PASS) retained their exact verdicts at Factor 1 and Factor 2. (`G4C.5` on the 8 related cells moved `97/100 → 100/100` on `Level2Composite:k2:noisy` and remained `100/100` on the other 7 cells.)
2. **Did any task's paired pass count change significantly by exact two-sided McNemar at `α = 0.01 / M_stratum`?**  
   **No.** Across all 8 cells for `G4C.3` (`α = 0.0025`, smallest `p = 0.125` on `Level2Composite:k2:noisy`) and both `Level2Composite` cells for `G4C.4` (`α = 0.01`, smallest `p = 0.1185` on `Level2Composite:k2:noisy`), **zero** cells reached statistical significance.
3. **Did any metric with an existing pre-registered margin move beyond that margin?**  
   - **Deliberately violated equal-compute margins (`G4C.1` causal containment):** As expected when doubling B/C envelopes, `zero_subsidy_contained` (`raw_C <= max(raw_A, raw_B)`) dropped from `800/800` to `532/800` and `hindsight_wake_parity_ok` dropped from `800/800` to `380/800` (`raw_C` up to `2.000×` `raw_A`).
   - **Retained margins:** `G4C.2` (`0` violations), `G4C.1` universal invariants (`max_tick_diff = 0`, `max_conservation_err <= 2.956e-14`), `G4C.3` `CP99 >= 0.25` (`0.3454 → 0.3600`), and `G4C.5` `regret_ca_p95 <= 0.05` (`0.00000` at both factors; the 3 single-seed `regret > 0.05` outliers at F1 cleared to `<= 0.05` at F2) all stayed within their margins.
4. **Do bindings attribute to unsolvable/control cases or cases that pass at both envelope factors, or to the failures whose outcomes change?**  
   - **Primarily to `pass-both` (`11`) and `fail-both` (`00`) cases, not to outcome-changing (`01`/`10`) `G4C.3` failures — with one key secondary caveat:**
     - Across the `4` `k=2` `G4C.3` cells (`400` cases), `161` passed at both factors (`11`), `233` failed at both (`00`), and only `6` changed (`01`: `2` `SharedTapLfsr`, `4` `Level2Composite`).
     - In `RhythmRecombination:k2:noisy` (`8` `11`, `92` `00`, `0` discordant) and `SpatialCA:k2:noisy` (`20` `11`, `80` `00`, `0` discordant), dropping Arm C `eval/episode` bindings from `274 → 2` (`89/92 → 1/92` `00` cases) and `145 → 2` (`42/80 → 0/80` `00` cases) changed **0** outcomes (`0` `01` flips). Those failures are instead bound upstream by `spatial_ca_kernel` source Gate-1 (`60/100` `F0`) and target `after_observed_disagreement` `prediction_error` candidate rejections (`F2`: `71` and `20`) or bound-but-unlocked target dynamics (`F3`: `20` on `RhythmRecombination`).
     - In `SharedTapLfsr:k2:noisy` and `Level2Composite:k2:noisy`, `eval/episode` bindings still occur heavily in `11` pass-both cases (`98/98 → 59/98` and `35/35 → 34/35`), while the `6` `01` `G4C.3` flips came from `F3` cases whose remaining unlocked port locked under Factor 2. Meanwhile, `candidate_list_truncated` bound on `100%` (`800/800`) of cases at both factors.
     - On `G4C.4` (`Level2Composite:k2:noisy`), the `11` `1→0` regressions revealed a **consolidation-backoff caching interaction** (`consolidation_ops.rs:382–391`) triggered specifically when `consolidation_budget_exhausted` dropped from `3` to `0`.

**Governance note:** Under `docs/pre_m5_noisy_robustness_plan.md` §3 WP2, no significant McNemar change does not establish equivalence or justify disposition `(a)`. `DR #63(b)` remains unchanged pending WP3 (`3_500..=3_519`, matched-per-bit noise sweep) and WP4 Chief Scientist adjudication.
