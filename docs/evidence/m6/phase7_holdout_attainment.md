# Milestone M6a Phase 7: holdout attainment and closeout evidence

**Date:** 2026-12-26. **Status:** `M6a` closed; `S4` approved, in effect once a verifier confirms R1-R6 ([DR #73](../../decision_records.md#dr-73)). **Scope:** `M6a` only (`C1`-`C3`, `G6.1`-`G6.4`). `M6b` (`C4`, `G6.5`) is open and not started.
**Rulings:** [DR #72](../../decision_records.md#dr-72) and `DR #71` ([archive](../../archive/decision_records_m6.md)). **Request:** [second `S4` request](s4_request_m6a_second.md).

## 1. Limits, to state with every result

> 71.18, 71.19 and 71.24 apply. Holdout `G6.4`: 100/100, 100/100, 77/77 and 67/68, over eligible seeds in which `I` acted (77 of 77; 68 of 69). This does not show 99% power. "Holds under noise" only when naming `C3` `k1` 0.025 and `k2` 0.01. The Clean refutation rate rests on `C2` alone; `C1` `k1` Clean, not gated, refuted 0.663 of eligible seeds. Under noise `G6.3a` gates only `C2` `k1` 0.01, on causal superiority; no refutation rate under noise is claimed. `G6.3b` shows faster refutation, not fewer interventions: in `C2` `k1` Clean, guided used more action ticks than random in 87 of 100 seeds. `G6.2` and `G6.2b` are not claimed as passed; 14 of 18 `G6.2b` cells were not exercised. No H10 claim under noise, and none on active queries. Every solve rate is a rate at this compute cap.

Limits 2 and 3 of the [first request](s4_request_m6a.md), section 2, also apply. Limit 2: in `C2` and `C3` Clean, `k1` and `k2`, arm `I` gave one repeated outcome, so 100/100 there is not 100
independent cases, and no bound or p-value of those cells is evidence of a rate. Limit 3: no gated verdict compares `I` with `X`, and the gap to `X` supports no claim.

## 2. Evidence and digests

| Artifact | Run | Outcome | SHA-256 |
| :--- | :--- | :--- | :--- |
| [`verify_m6_holdout_60400_60499.json`](verify_m6_holdout_60400_60499.json) | The one holdout run, `60_400..=60_499`, 5 x 20, at `3f31dac`, clean tree, 2044 s; per-seed records removed | `passed: true` | `048f48ca3a4826c1341e43d25a7471cac1ed7527494e0f8c46e607bd6917e56f` |
| [`verify_m6_holdout_60400_60499_outcomes.json`](verify_m6_holdout_60400_60499_outcomes.json) | Same run: outcomes by seed for the 11 gated cells | - | `def4ee37f7af29244a72ece985fcaca432708813d86bfbb4e4704951eb3adde3` |
| `scratchpad/m6/verify_m6_holdout_s60400.json` (not committed) | Same run, full report | `passed: true` | `285ca3b9a9bd3adffac3d6241c31ae327503d59eedd22590534bd89350d2fd45` |
| `scratchpad/m6/verify_m6_holdout_s60400.jsonl` (not committed) | Same run, binding trace | - | `b3e42aef81fdc21c58e187e168405a60b089d31f3bab870f0178931b7356da8c` |
| [`retained_baselines_closeout.json`](retained_baselines_closeout.json) | Strict pass (`--require-clean --rebuild`) at `f67f27a`, after the seal | `passed: true`: golden traces, 8 suites, 43 gates, 0 excluded | `f3dd61ddbb39e9ee392a73b14baa89c5c1b947b5cfb9cde9c698bd6a5160d22a` |
| `scratchpad/m6/closeout_artifacts/m6_dev100.json` (not committed) | The `m6` suite of that pass, `5_200..=5_299` | `passed: true` | `a98f2dfffa00fbc4612f46bdcc47ffcb2478468613a5a2dcccb3e95e28783d17` |
| `scratchpad/m6/verify_m6_witness_run.json` (not committed) | Witness run at `f67f27a`, `5_200..=5_299` | `passed: true` | `58916cded327ceef99021fab54e85369b0896361609fbbeb255e3a0dedc78492` |
| [`reusable_axiom_m6_causal_witness.json`](reusable_axiom_m6_causal_witness.json) | Witness of that run (section 5), copied unchanged from `scratchpad/m6/` | **development seeds, not holdout evidence** | `cbf0d2d449c384bb220feafe3330d1b16037561104ebde28aeb90f73eca8fc0e` |

- Every run used `rustc 1.100.1`. Source digest: holdout `49534acca64442ae6adb32073ffa8212`; closeout and witness `d8eed66bb50dfec7626e57894f65f24f`.
- The code changed between the two: the seal, the compiler pin, one lint fix and the removal of `explore-m6`. The holdout is evidence for `3f31dac`. On `5_200..=5_299` the outcomes compared
  by `scratchpad/m6/compare_m6_closeout.py` did not change: 8100 compared, 0 differences, for the closeout against `verify_m6_dev_s5200_rerun.json` and for the witness run against the closeout.
- Seeds closed in `src/stats.rs`: holdout `60_400..=60_499` (`b5472c0`), confirmation `20_800..=20_899` (`a19f713`), exploratory `5_000..=5_199` (`8d6da57`).

## 3. Holdout gates

`G6.1` and `G6.2a` passed in 27 of 27 cells. All 6 adversarial controls passed; the stop rule did not trigger; 0 blocked sprouts. All 804 tail values in 99 cells are finite, with no missing key
(printed by `inspect_verify_json.py --tails`). The largest conservation error is 7.1e-14, against a bound of 1e-11.

**Rates.** FWER alpha is 0.005 per task. Each stratum also passed its pooled bound and homogeneity test.

| Gate | Cell | Target | Rate | 99% lower bound |
| :--- | :--- | ---: | ---: | ---: |
| `G6.3a` Clean | `C2` `k1` | 0.95 | 100/100 | 0.9550, see limit 2 |
| `G6.3a` Clean | `C2` `k2` | 0.95 | 100/100 | 0.9550, see limit 2 |
| `G6.4` Clean | `C3` `k1` | 0.95 | 100/100 | 0.9550, see limit 2 |
| `G6.4` Clean | `C3` `k2` | 0.95 | 100/100 | 0.9550, see limit 2 |
| `G6.4` Noisy | `C3` `k1` 0.025 | 0.85 | 77/77 | 0.9419 |
| `G6.4` Noisy | `C3` `k2` 0.01 | 0.85 | 67/68 | 0.9063 |

The Clean per-seed conjunction is 100/100 for both gates. In all four `G6.4` cells, passive and causal non-inferiority to the twin held with 0 failures in 100 seeds.

**`G6.3a`, causal superiority of `I`** over the twin `P-S(S-A)`, `P-W` and `P-S(S-B)`. The win counts are the same for all three; HL is the lower bound against the twin (`L_eval_causal`).

| Cell | Role | Wins / ties / losses | HL lower bound | Passive losses, of 100 |
| :--- | :--- | ---: | ---: | ---: |
| `C2` `k1` Clean | whole gate | 100 / 0 / 0 | 0.998 | 0 |
| `C2` `k2` Clean | whole gate | 100 / 0 / 0 | 1.997 | 0 |
| `C1` `k1` Clean | causal superiority only | 86 / 12 / 2 | 0.513 | 18, non-inferiority did not hold |
| `C1` `k2` Clean | causal superiority only | 100 / 0 / 0 | 1.997 | 2 |
| `C2` `k1` 0.01 | causal superiority only | 78 / 22 / 0 | 0.454 | 11, non-inferiority did not hold |

A "causal superiority only" cell is never "`G6.3a` passed".

**`G6.3b`, ticks to refutation,** `I` against `I-Rand`:

| Cell | Wins / ties / losses | HL lower bound, ticks |
| :--- | ---: | ---: |
| `C1` `k1` Clean | 71 / 29 / 0 | 7 |
| `C2` `k1` Clean | 96 / 4 / 0 | 22 |
| `C2` `k2` Clean | 96 / 4 / 0 | 283.5 |
| `C2` `k1` 0.01 | 92 / 8 / 0 | 94 |
| `C2` `k1` 0.025 | 93 / 6 / 1 | 997.5 |
| `C2` `k2` 0.01 | 80 / 19 / 1 | 18 |

**`G6.2b`, reported only.** Completed judgements: `C1` `k2` 0.01 9, `C1` `k2` 0.025 19, `C1` `k4` Clean 1, `C1` `k4` 0.01 9; 0 exclusions. The other 14 cells were not exercised.

## 4. Holdout counters by task and arm

Each cell is `C1/C2/C3`; "-" means that the arm does not run on the task or has no such counter. The two promotion columns sum both schedules. Source: the full report and the trace, by
`scratchpad/m6/attribute_m6_holdout.py`; output `scratchpad/m6/m6_holdout_attribution.txt`, SHA-256 `63cf23bedae790e775fae34483f4427fd8ff62193ed336cc311e8ce8b73baa84`.
Each total equals the report's own total where the report lists the counter, and the trace total where the trace holds it. The two `lock_*` guards are in neither; they are summed from the per-seed records.

| Counter | Total | P-W | P-S(S-A) | P-S(S-B) | X-U | X-O | I | I-Rand | promotion twin | promotion I |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `action_query_budget_exhausted` | 1667700 | -/-/- | -/-/- | -/-/- | -/-/- | -/-/- | 77501/392425/316188 | 8955/47352/13496 | -/-/- | 180589/631194/- |
| `candidate_list_truncated` | 481497 | 7279/25271/25271 | 7800/25279/25279 | 7799/25260/25260 | 6070/20542/17140 | 6063/20528/- | 7958/23609/22885 | 7624/22932/22720 | 15617/50556/- | 15811/46944/- |
| `candidate_undecidable` | 488813 | 5129/24240/24240 | 5129/24239/24239 | 5129/24239/24239 | 8199/27890/22954 | 8245/28145/- | 5755/25966/23879 | 5568/25173/24077 | 10238/48475/- | 11493/51933/- |
| `consolidation_budget_exhausted` | 3146 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/0 | 0/0/- | 0/0/0 | 0/0/0 | 821/952/- | 1207/166/- |
| `episode_envelope_exhausted` | 91435 | 0/0/0 | 2099/516/516 | 1537/221/221 | 3011/31268/1218 | 2975/31273/- | 1877/318/809 | 715/569/605 | 4353/1563/- | 5238/533/- |
| `eval_cap_exhausted` | 186249 | 0/0/0 | 7671/4226/4226 | 5780/3606/3606 | 2121/36398/631 | 2126/36481/- | 15896/1309/496 | 10005/1717/438 | 12560/6694/- | 27699/2563/- |
| `gate_rejected_unpaid` | 43 | -/-/- | -/-/- | -/-/- | -/-/- | -/-/- | -/-/- | -/-/- | 0/0/- | 43/0/- |
| `lag_deepening_steps` | 775324 | 17737/36518/36518 | 17841/36517/36517 | 17841/36518/36518 | 14631/54057/53807 | 14635/54078/- | 8288/28233/27817 | 11007/27400/27297 | 35475/73027/- | 16600/56447/- |
| `lag_horizon_bound` | 2 | 0/0/0 | 0/0/0 | 0/0/0 | 1/0/0 | 1/0/- | 0/0/0 | 0/0/0 | 0/0/- | 0/0/- |
| `lock_blocked_by_growth_guard` | 36513 | 1704/795/795 | 1749/799/799 | 1749/795/795 | 1749/799/799 | 1749/799/- | 1749/2255/799 | 1749/911/799 | 3498/1594/- | 3498/3786/- |
| `lock_guard_short_buffer` | 3217178 | 70063/151771/151771 | 57757/150838/150838 | 57757/151285/151285 | 56695/150838/150838 | 56695/150838/- | 57757/151198/150838 | 57757/152115/150838 | 116220/302123/- | 116220/302843/- |
| `refutation_cones_lost` | 1433 | -/-/- | -/-/- | -/-/- | -/-/- | -/-/- | 208/122/166 | 116/100/65 | -/-/- | 417/239/- |
| `reserve_clipped_count` | 97230711 | 7592333/6322204/6322204 | 2555440/5148089/5148089 | 1921948/2590930/2590930 | 1563688/2185663/1661692 | 1570693/2179161/- | 2337051/4479929/5159951 | 2315864/4534156/5142368 | 4421039/7731965/- | 4373442/7381882/- |
| `sprout_budget_exhausted` | 277889 | 0/0/0 | 9771/4742/4742 | 7318/3827/3827 | 5136/67709/1856 | 5105/67795/- | 17777/1631/1305 | 10797/2287/1043 | 16917/8258/- | 32942/3104/- |
| `surgery_cap_exhausted` | 205 | 0/0/0 | 1/0/0 | 1/0/0 | 4/43/7 | 4/41/- | 4/4/0 | 77/1/0 | 4/1/- | 5/8/- |

Dispositions: [execution §2.1](../../milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4). The last three, `lock_guard_short_buffer`, `lock_blocked_by_growth_guard` and `counterexample_rejections`, were ruled in [DR #73](../../decision_records.md#dr-73).

## 5. Witness

File: [`reusable_axiom_m6_causal_witness.json`](reusable_axiom_m6_causal_witness.json). Label: **development seeds, not holdout evidence.** One run at `f67f27a`: `verify-m6 --banks 5 --seed-offset 5200 --seeds 20`, seeds `5_200..=5_299`. The witness is `C1` `k1` Clean, seed 5201: two
refuted cones on port 1, at ticks 131 and 546. On replay both refutations are not wrongful: every passive tick matched, but only 121 of 255 and 125 of 249 do-ticks.

## 6. Verdict

Within the limits of section 1: on the untouched holdout, `G6.1`, `G6.2a`, `G6.3a`, `G6.3b` and `G6.4` passed. In the gated Clean `C2` cells, intervention refuted the
spurious law that the passive twin kept. This supports the `M6a` part of `H10` on Clean only.
