# M6 Phase 4 Active Census (Exploratory)

Exploratory and non-gating. Contract: [M6 plan §2.2](../../milestone_6_plan.md). Rulings: `DR #70.18`-`70.24` and `DR #71`, parts 1 and 2 ([decision records](../../decision_records.md)).

## Provenance

Code `3034fbe`, one learner commit for all three steps. The rerun at `9d6123a`, with the evaluation of `DR #71`, has its own section below. The commands are `target/release/arkhe explore-m6 --mode active --seeds 20` with:

| Step | Seeds | Arguments | `t_20` | Units | SHA-256 of the JSON |
| :--- | :--- | :--- | ---: | ---: | :--- |
| 1 | `0..=19` | `--tasks C1,C2,C3,C4 --promotion-safety --seed-offset 0 --banks 1` | 354.5 s | 720 | `b2e3e9e3ec5a15f85babb91e282a502aaf8e5281c370187d8c452c8b9a7d6be3` |
| 2 (4a) | `5_000..=5_099` | `--tasks C1,C2,C3 --seed-offset 5000 --banks 5` | 222.1 s | 2700 | `d5098ead8f1a524aaa809ba251caf27d7bc2035fe74d0a58dbc07d3df4deb43c` |
| 3 (4b) | `5_100..=5_199` | `--tasks C1,C2,C4 --promotion-safety --seed-offset 5100 --banks 5` | 279.6 s | 2700 | `ea6bfd008ae932b358e0e76e624b276138604ba681f68f07b44fa9ce2a5b30a7` |

Steps 1 and 3 also ran 360 and 1800 promotion units. The JSON files are not committed; they are `scratchpad/m6/m6_rerun_{s0_19,4a_s5000,4b_s5100}.json`.

- **The hard checks that were run passed in every step, with one exception below,** including `G6.2` on `I` and `I-Rand` (0 violations). This means only that no law excluded by the rule returned, not that no
  false variant was admitted (`DR #70.23`). The largest conservation error was 8.6e-14.
- **Exception (`DR #70.24`):** read as then written, `G6.1` required `consolidation_budget_exhausted == 0`. The promotion units did not meet it on `0..=19` or on
  `5_100..=5_199`, in `I` and in the twin, and the checker did not test it. `G6.1` was narrowed after these counts were seen: the clause now covers arms with
  consolidation off. In promotion units the counter is a Rule-5 binding, (a). These ranges are exploratory and gate nothing.
- **Unchanged passive records:** steps 1 and 2 match the older `P-W`, `P-S` and `X` records. Step 3 had no older records to compare with.
- **Not blind:** the old 4a table on the same seeds had been seen before the rerun (`DR #70.22`).

## Definitions

- **Twin:** `P-S(S-A)`. **Eligible:** seeds whose twin had locked the spurious law before any action (`DR #70.14`).
  In the `DR #71` section: seeds whose twin already held it at the first tick on which `I` could probe, budget refusals included (71.2).
- **Refuted, re-learned:** counted over eligible seeds. "Refuted" means that the final law ignores `A`. On `C3`, where the true law reads `A`, it means that the
  true law was lost; it is not a count of refutations.
- **Recovered:** the final law is the true mechanism, counted over all 100 seeds, eligible or not.
- **Latency:** the number of units with a refutation on the target port, then the median in ticks over all units that acted. Units without a refutation rank last;
  `-` means that the median falls on one of them.
- **No budget:** the unit never acted because its probe was refused for budget. **Early:** the arm acted at or before the twin's lock.
- Cells are task, symbol width `k` in bits, and noise level `q` (or Clean). Never pool the two noise levels (`DR #70.2`).

## Findings

These are counts, without a significance test.

- **`I` against the twin:** in every Clean `C1` and `C2` cell `I` recovers the true law more often: 74 to 100 seeds against 0 to 13 (4a), 77 to 100 against 0 to 15
  (`5_100..=5_199`). The revisit trigger of plan §5(2) is not met. In one Noisy cell, `C2` `k4` 0.025, `I` is behind the twin in both ranges (50 / 52, 51 / 52).
- **`I` against `I-Rand`:** `I` recovers more in most `C1` and `C2` cells, but less on `C1` `k1` Clean, in both ranges (74 / 78, 77 / 83). On `C4`, `I` is lower in
  6 of 9 cells, equal in 1 and higher in 2, so this census shows no advantage of guided queries there.
- **`I` against `X-U` (4a, `C1` and `C2`):** `X-U` recovers more in 9 of 18 cells, the same in 3, less in 6. The two arms differ by masking as well as by targeting.
- **New against old learner:** refuted and re-learned counts are unchanged in every `k4` cell and every `C3` cell. The largest change is that `I-Rand` refutes more on
  `C1` `k1` (60 to 68, 32 to 41, 30 to 43), which narrows the contrast there. On `C2` `k2` Noisy, `I` refutes less (68 to 65, 34 to 29).
- **`C3`:** no refutation on port 2 in any cell, and none on any port on Clean. No scored refutation on any task was wrongful. The true law was still lost in some `k4` Noisy seeds.
- **Passive loss:** on `C1` `k1` Clean, `I` ends with a higher passive loss than the twin in 21 of 100 seeds (4a) and 15 of 100 (`5_100..=5_199`), counted from the common start.
- **`C4` refutations:** refutations / tests on `5_100..=5_199`, summed over `k` only: `I` Clean 3 / 200, 0.01 2 / 147, 0.025 0 / 117; `I-Rand` Clean 4 / 218,
  0.01 3 / 169, 0.025 0 / 133. All refutations are at `k2` on seeds 5113 and 5163, and all were correct (`DR #71` section).
- **`X-dB` rotation:** on `C4` `k4` Clean, 38 of 92 runs recover after rotation and 18 of 92 before. The other cells differ by at most 4 runs.
- **Promotion half of `G6.2`:** the census never showed the gate stopping an excluded promotion. That ability rests on the fixtures of `DR #70.18`(1) alone, and on
  Clean the census adds almost nothing. Most cells are "not exercised" (table under the promotion units).

## `DR #71` part 2: rerun with the ruled evaluation code

Code `9d6123a`, learner unchanged. Same commands, seeds and unit counts as the three steps above, plus one checker extended to the active and promotion arms.
**"Old" is the run at `3034fbe`; "new" is this rerun. Where they differ, the new counts supersede the old (71.2, 71.3).** Exploratory; it gates nothing.

| Step | `t_20` | SHA-256 of the JSON |
| :--- | ---: | :--- |
| 1 (`0..=19`) | 386 s | `82dcb566cd2d2b049cd6cb04223d32a69c6a570275ce6458e8dc0a38be7b90d3` |
| 2 (`5_000..=5_099`) | 244 s | `cfa297e24834156434bbd177ec5c2564a400274de173484c3e7b597a0ef46f6a` |
| 3 (`5_100..=5_199`) | 313 s | `56b3ad2c20a5356754cb75165acc7ea8518fcb6c9f5d91380885a2a339ea1f6e` |

Files, not committed: `scratchpad/m6/m6_dr71_{s0_19,4a_s5000,4b_s5100}.json`, counts per cell and arm in `m6_dr71_counts.txt`; the tables here come from
`dr71_census_tables.py` in the same directory.

- **Learner records unchanged:** every compared field fixed before scoring equals the old run in all arms, so refutation, wake, promotion and counter tables above still hold.
- **Common start works:** environment state and oracle loss agree across arms in every unit, `C4` included (0 mismatches). The oracle's causal loss differed between `I` and the
  twin in 184, 576 and 777 old units (steps 1 to 3) and in 0 new ones.
- **Test index:** no repeat on any of 226, 401 and 1236 arm-ports with two or more refuted laws. This does not prove that it never restarts.

### Refuted laws, replayed (71.1)

Counts are tests, summed over cells; Clean and Noisy are kept apart. "Correct" means that the law predicts worse under do(A) than passively. No scored law was refuted wrongfully.
"Unscorable" laws sit on the port that the tape itself sets, so they are neither correct nor wrongful. `0..=19`: also 0 wrongful.
Each Noisy column adds the two noise levels. These are totals of replayed tests, not rates: quote no rate from them. Counts per cell and noise level are in `m6_dr71_counts.txt`.

| Task, seeds | Clean, `I`: correct / unscorable | Clean, `I-Rand` | Noisy, `I` | Noisy, `I-Rand` |
| :--- | ---: | ---: | ---: | ---: |
| `C1`, `5_000..=5_099` | 494 / 37 | 269 / 21 | 611 / 19 | 294 / 5 |
| `C2`, `5_000..=5_099` | 300 / 0 | 277 / 0 | 477 / 5 | 197 / 0 |
| `C3`, `5_000..=5_099` | 0 / 0 | 0 / 0 | 41 / 5 | 1 / 0 |
| `C1`, `5_100..=5_199` | 502 / 43 | 260 / 22 | 615 / 25 | 317 / 10 |
| `C2`, `5_100..=5_199` | 300 / 0 | 274 / 0 | 451 / 7 | 193 / 0 |
| `C4`, `5_100..=5_199` | 3 / 0 | 4 / 0 | 2 / 0 | 3 / 0 |

- **`C3`:** the 46 + 1 Noisy refutations off port 2 are now classified, correct / unscorable: `I` 20 / 2 at 0.01 and 21 / 3 at 0.025; `I-Rand` 1 / 0, at 0.025. Port 2 has no refutation, and arm `I` completed tests on it in every cell.
- **`C4`:** all 12 refutations are correct. On seed 5113 the refuted law is `O + eqz(Q)`, on seed 5163 `Q - O`, each first with the current `Q`, then (4 of the 12)
  with `Q` delayed by one tick. Each fits every passive tick, where `Q = 0`, and only 68 to 76 of 254 or 255 ticks under queries. Afterwards `I` recovered the true law on 5163 in both
  regimes and `I-Rand` in neither; on 5113 no arm did, `X-U` and `X-dB` included. Two seeds support no claim about the arms.

### Eligibility at the first possible probe (71.2)

Cells not listed did not change; `0..=19` has no change. Pairs are `I` / `I-Rand`, both over the seeds eligible for `I`. Never pool the two ranges.

`5_000..=5_099`:

| Cell | Eligible, old / new | Refuted, old | Refuted, new | Re-learned, old | Re-learned, new |
| :--- | ---: | ---: | ---: | ---: | ---: |
| `C2` `k1` 0.01 | 83 / 80 | 83 / 47 | 80 / 44 | 83 / 47 | 80 / 44 |
| `C2` `k1` 0.025 | 72 / 69 | 72 / 33 | 69 / 30 | 66 / 33 | 63 / 30 |
| `C2` `k2` 0.025 | 70 / 69 | 29 / 15 | 28 / 14 | 26 / 13 | 25 / 13 |
| `C3` `k1` 0.01 | 83 / 80 | 0 / 0 | 0 / 0 | 83 / 83 | 80 / 80 |
| `C3` `k1` 0.025 | 72 / 69 | 0 / 0 | 0 / 0 | 72 / 72 | 69 / 69 |
| `C3` `k2` 0.025 | 70 / 69 | 0 / 0 | 0 / 0 | 70 / 70 | 69 / 69 |

`5_100..=5_199` (no `C3` in this range):

| Cell | Eligible, old / new | Refuted, old | Refuted, new | Re-learned, old | Re-learned, new |
| :--- | ---: | ---: | ---: | ---: | ---: |
| `C2` `k1` 0.01 | 79 / 75 | 79 / 53 | 75 / 49 | 79 / 53 | 75 / 49 |
| `C2` `k1` 0.025 | 81 / 79 | 81 / 28 | 79 / 26 | 76 / 27 | 74 / 25 |
| `C2` `k2` 0.01 | 65 / 64 | 58 / 46 | 57 / 45 | 55 / 44 | 54 / 43 |
| `C2` `k2` 0.025 | 72 / 65 | 34 / 20 | 28 / 14 | 33 / 18 | 27 / 14 |

- **Every change is a loss, for the ruled reason:** `I` could probe before the twin held the target law. That is 7 seed-cells on each of `C2` and `C3`, and 14 on `5_100..=5_199`, one of
  them (5143, `C2` `k2` 0.025) with its probe refused for budget. No seed was gained.
- **Direction:** in the other 13 and in the 7 `C2` seed-cells of `5_000..=5_099`, `I` had refuted and re-learned, so the new counts lose successes of `I`.
- **Eligible seeds that never acted** (eligible, then acted). `5_000..=5_099`: `C1` `k4` 79, 74 (0.01) and 48, 35 (0.025); `C2` and `C3` alike: `k2` 73, 71 and 69, 33; `k4` 63, 19 and
  68, 44. `5_100..=5_199`: `C1` `k4` 82, 70 and 44, 27; `C2` `k2` 0.025 65, 34; `C2` `k4` 61, 19 and 61, 34. In every other cell all eligible seeds acted.
- **`I-Rand` early** (`k1` Noisy only; 0.01, then 0.025): 13 and 2 seeds on `5_000..=5_099`, 8 and 3 on `5_100..=5_199`, 2 and 1 on `0..=19`. `G6.3b` with and without them is in the counts file.

### Regret and passive loss from the common start (71.3)

Bits per symbol, means over 100 seeds. "Worse" counts seeds where `I` loses more than the twin by over `1e-9`. No test was run on these counts.
The `X` arms, old and new, are in the counts file.

`5_000..=5_099`:

| Cell | Regret, old: `I` / `I-Rand` / twin | Regret, new | Passive loss, `I` minus twin, old / new | Passive worse, seeds, old / new | Causal worse, seeds, old / new |
| :--- | ---: | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | 0.256 / 0.206 / 0.878 | 0.256 / 0.206 / 0.878 | +0.209 / +0.208 | 22 / 21 | 4 / 4 |
| `C1` `k1` 0.01 | 0.178 / 0.392 / 0.696 | 0.177 / 0.389 / 0.698 | +0.071 / +0.077 | 29 / 27 | 7 / 6 |
| `C1` `k1` 0.025 | 0.156 / 0.384 / 0.659 | 0.151 / 0.389 / 0.661 | -0.005 / -0.003 | 28 / 18 | 10 / 7 |
| `C1` `k2` Clean | 0.043 / 0.140 / 1.946 | 0.043 / 0.140 / 1.944 | +0.043 / +0.043 | 2 / 2 | 2 / 2 |
| `C1` `k2` 0.01 | 0.097 / 0.557 / 1.516 | 0.099 / 0.563 / 1.504 | +0.014 / +0.015 | 24 / 13 | 4 / 2 |
| `C1` `k2` 0.025 | 0.021 / 0.472 / 1.047 | 0.022 / 0.467 / 1.048 | -0.109 / -0.108 | 11 / 2 | 8 / 1 |
| `C1` `k4` Clean | 0.000 / 0.080 / 4.001 | 0.000 / 0.080 / 4.000 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C1` `k4` 0.01 | 0.256 / 0.476 / 2.399 | 0.253 / 0.475 / 2.401 | -0.046 / -0.042 | 21 / 14 | 5 / 0 |
| `C1` `k4` 0.025 | 0.172 / 0.313 / 0.645 | 0.174 / 0.312 / 0.652 | -0.020 / -0.028 | 11 / 4 | 6 / 0 |
| `C2` `k1` Clean | 0.000 / 0.000 / 1.005 | 0.000 / 0.000 / 1.011 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C2` `k1` 0.01 | 0.065 / 0.374 / 0.781 | 0.058 / 0.375 / 0.780 | +0.007 / -0.001 | 43 / 32 | 5 / 0 |
| `C2` `k1` 0.025 | 0.154 / 0.398 / 0.639 | 0.152 / 0.395 / 0.643 | +0.036 / +0.034 | 40 / 27 | 8 / 4 |
| `C2` `k2` Clean | 0.000 / 0.462 / 2.008 | 0.000 / 0.462 / 2.009 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C2` `k2` 0.01 | 0.320 / 0.530 / 1.396 | 0.311 / 0.528 / 1.387 | +0.118 / +0.106 | 43 / 30 | 6 / 3 |
| `C2` `k2` 0.025 | 0.874 / 1.075 / 1.256 | 0.871 / 1.071 / 1.252 | +0.062 / +0.062 | 22 / 18 | 1 / 0 |
| `C2` `k4` Clean | 0.000 / 0.000 / 4.001 | 0.000 / 0.000 / 4.001 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C2` `k4` 0.01 | 2.012 / 2.121 / 2.231 | 2.015 / 2.124 / 2.234 | -0.003 / -0.002 | 3 / 3 | 0 / 0 |
| `C2` `k4` 0.025 | 1.937 / 2.066 / 1.870 | 1.938 / 2.066 / 1.870 | +0.003 / +0.004 | 7 / 8 | 7 / 7 |
| `C3` `k1` Clean | 0.000 / 0.000 / 0.000 | 0.000 / 0.000 / 0.000 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C3` `k1` 0.01 | 0.160 / 0.148 / 0.159 | 0.163 / 0.153 / 0.162 | +0.016 / +0.009 | 22 / 2 | 20 / 2 |
| `C3` `k1` 0.025 | 0.229 / 0.227 / 0.233 | 0.232 / 0.232 / 0.232 | -0.004 / +0.000 | 21 / 0 | 20 / 0 |
| `C3` `k2` Clean | 0.000 / 0.000 / 0.000 | 0.000 / 0.000 / 0.000 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C3` `k2` 0.01 | 0.503 / 0.465 / 0.503 | 0.507 / 0.469 / 0.507 | -0.003 / +0.000 | 13 / 0 | 12 / 0 |
| `C3` `k2` 0.025 | 0.494 / 0.494 / 0.509 | 0.492 / 0.492 / 0.508 | +0.004 / +0.001 | 6 / 1 | 5 / 0 |
| `C3` `k4` Clean | 0.000 / 0.000 / 0.000 | 0.000 / 0.000 / 0.000 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C3` `k4` 0.01 | 1.211 / 1.438 / 1.625 | 1.211 / 1.437 / 1.623 | +0.003 / +0.003 | 7 / 7 | 0 / 0 |
| `C3` `k4` 0.025 | 0.916 / 1.515 / 1.835 | 0.918 / 1.518 / 1.838 | +0.004 / +0.006 | 14 / 16 | 0 / 0 |

`5_100..=5_199`:

| Cell | Regret, old: `I` / `I-Rand` / twin | Regret, new | Passive loss, `I` minus twin, old / new | Passive worse, seeds, old / new | Causal worse, seeds, old / new |
| :--- | ---: | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | 0.208 / 0.148 / 0.855 | 0.207 / 0.150 / 0.853 | +0.140 / +0.140 | 17 / 15 | 2 / 2 |
| `C1` `k1` 0.01 | 0.115 / 0.315 / 0.709 | 0.115 / 0.312 / 0.704 | +0.021 / +0.019 | 26 / 16 | 8 / 5 |
| `C1` `k1` 0.025 | 0.152 / 0.406 / 0.685 | 0.152 / 0.404 / 0.686 | -0.001 / -0.009 | 25 / 15 | 4 / 4 |
| `C1` `k2` Clean | 0.095 / 0.162 / 1.886 | 0.094 / 0.159 / 1.886 | +0.095 / +0.094 | 5 / 5 | 3 / 3 |
| `C1` `k2` 0.01 | 0.161 / 0.522 / 1.411 | 0.161 / 0.517 / 1.409 | +0.064 / +0.070 | 27 / 17 | 14 / 7 |
| `C1` `k2` 0.025 | 0.079 / 0.297 / 1.042 | 0.083 / 0.290 / 1.034 | -0.094 / -0.082 | 11 / 6 | 7 / 2 |
| `C1` `k4` Clean | 0.000 / 0.200 / 4.002 | 0.000 / 0.200 / 4.001 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C1` `k4` 0.01 | 0.436 / 0.666 / 2.392 | 0.432 / 0.659 / 2.385 | -0.045 / -0.041 | 17 / 17 | 3 / 0 |
| `C1` `k4` 0.025 | 0.155 / 0.155 / 0.364 | 0.154 / 0.154 / 0.359 | -0.017 / -0.018 | 5 / 1 | 4 / 0 |
| `C2` `k1` Clean | 0.000 / 0.000 / 1.007 | 0.000 / 0.000 / 1.011 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C2` `k1` 0.01 | 0.066 / 0.289 / 0.747 | 0.065 / 0.286 / 0.746 | +0.003 / +0.007 | 44 / 39 | 9 / 0 |
| `C2` `k1` 0.025 | 0.153 / 0.500 / 0.685 | 0.149 / 0.504 / 0.693 | +0.036 / +0.042 | 46 / 44 | 5 / 0 |
| `C2` `k2` Clean | 0.000 / 0.523 / 2.004 | 0.000 / 0.522 / 2.006 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C2` `k2` 0.01 | 0.272 / 0.480 / 1.253 | 0.280 / 0.482 / 1.245 | +0.086 / +0.095 | 35 / 32 | 11 / 5 |
| `C2` `k2` 0.025 | 0.800 / 1.028 / 1.307 | 0.799 / 1.025 / 1.294 | +0.054 / +0.048 | 25 / 21 | 2 / 2 |
| `C2` `k4` Clean | 0.000 / 0.000 / 4.001 | 0.000 / 0.000 / 4.003 | +0.000 / +0.000 | 0 / 0 | 0 / 0 |
| `C2` `k4` 0.01 | 1.972 / 2.224 / 2.187 | 1.973 / 2.224 / 2.186 | +0.001 / +0.001 | 3 / 3 | 0 / 0 |
| `C2` `k4` 0.025 | 1.900 / 2.033 / 1.870 | 1.900 / 2.033 / 1.870 | +0.001 / +0.002 | 3 / 3 | 3 / 3 |
| `C4` `k1` Clean | 0.311 / 0.313 / 1.007 | 0.313 / 0.315 / 1.007 | +0.282 / +0.280 | 34 / 32 | 8 / 11 |
| `C4` `k1` 0.01 | 0.600 / 0.520 / 0.932 | 0.604 / 0.521 / 0.923 | +0.371 / +0.351 | 81 / 82 | 29 / 28 |
| `C4` `k1` 0.025 | 0.561 / 0.525 / 0.850 | 0.560 / 0.519 / 0.841 | +0.392 / +0.377 | 72 / 67 | 31 / 26 |
| `C4` `k2` Clean | 1.140 / 1.092 / 2.003 | 1.139 / 1.090 / 2.004 | +0.221 / +0.198 | 47 / 11 | 35 / 1 |
| `C4` `k2` 0.01 | 1.191 / 1.142 / 1.869 | 1.189 / 1.142 / 1.861 | +0.686 / +0.665 | 80 / 70 | 19 / 18 |
| `C4` `k2` 0.025 | 1.140 / 1.234 / 1.728 | 1.140 / 1.239 / 1.715 | +0.739 / +0.717 | 79 / 55 | 35 / 17 |
| `C4` `k4` Clean | 3.120 / 3.012 / 4.000 | 3.121 / 3.013 / 4.000 | +2.752 / +2.752 | 73 / 72 | 37 / 37 |
| `C4` `k4` 0.01 | 3.395 / 3.197 / 3.795 | 3.390 / 3.191 / 3.786 | +2.597 / +2.587 | 81 / 71 | 44 / 38 |
| `C4` `k4` 0.025 | 3.492 / 3.425 / 3.546 | 3.485 / 3.425 / 3.540 | +2.312 / +2.305 | 85 / 67 | 53 / 38 |

- **`C1` `k1` Clean:** `I` is worse than the twin on passive loss in 21 seeds (4a) and 15 (`5_100..=5_199`); before the common start, 22 and 17. In both ranges these are exactly the
  eligible seeds where `I` refuted the spurious law and did not re-learn the true one. The match is an association by seed; no cause was tested.
- **`C3`:** seeds that were worse on Noisy cells mostly vanish, so most of those differences came from unmatched streams.

### Removal gate (`DR #70.21`)

| Seeds | Edits judged, `I` / `I-Rand` | Excluded remnants removed, `I` / `I-Rand` | Unpaid | Judged, promotion `I`, `S-A` / `S-B` |
| :--- | ---: | ---: | ---: | ---: |
| `0..=19` | 2 / 3 | 2 / 3 | 0 | 1 / 2 |
| `5_000..=5_099` | 9 / 9 | 9 / 9 | 0 | - |
| `5_100..=5_199` | 7 / 11 | 7 / 10 | 0 | 7 / 7 |

The gate is exercised in every step, on few edits. The promotion units rerun the same seeds, so they are not independent cases.

## Stage 4a: eligible seeds, new against old learner

**Eligibility here is the old flag, used for both learners;** cells marked (*) have new counts under 71.2 in the section above. Pairs are `I` / `I-Rand`. Wake is the mean number of wake ticks, twin / `I` / `I-Rand`. "Old" is the superseded run at `1eff613`, shown only for the contrast that `DR #70.22` orders. "Exhausted" is the sum of the `action_query_budget_exhausted` counter, `I` / `I-Rand`.

| Cell | Eligible | Refuted new | Refuted old | Re-learned new | Re-learned old | No budget `I` | Wake new | Exhausted new |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | 87 | 82 / 68 | 82 / 60 | 61 / 65 | 60 / 59 | 0 | 1255 / 1643 / 1462 | 6908 / 0 |
| `C1` `k1` 0.01 | 82 | 75 / 41 | 74 / 32 | 64 / 40 | 61 / 31 | 0 | 1277 / 1655 / 1446 | 8421 / 4024 |
| `C1` `k1` 0.025 | 84 | 75 / 43 | 74 / 30 | 69 / 41 | 62 / 29 | 1 | 1294 / 1609 / 1394 | 10373 / 1776 |
| `C1` `k2` Clean | 97 | 97 / 90 | 97 / 89 | 95 / 90 | 95 / 89 | 0 | 1255 / 1479 / 1358 | 0 / 0 |
| `C1` `k2` 0.01 | 89 | 89 / 62 | 89 / 61 | 85 / 60 | 85 / 60 | 0 | 1251 / 1607 / 1411 | 2099 / 2573 |
| `C1` `k2` 0.025 | 88 | 88 / 61 | 88 / 60 | 87 / 61 | 86 / 60 | 2 | 1270 / 1474 / 1354 | 3802 / 1451 |
| `C1` `k4` Clean | 100 | 100 / 98 | 100 / 98 | 100 / 98 | 100 / 98 | 0 | 1252 / 1590 / 1419 | 0 / 0 |
| `C1` `k4` 0.01 | 79 | 74 / 68 | 74 / 68 | 74 / 68 | 74 / 68 | 13 | 1255 / 1472 / 1409 | 12031 / 2395 |
| `C1` `k4` 0.025 | 48 | 44 / 40 | 44 / 40 | 44 / 40 | 44 / 40 | 29 | 1271 / 1363 / 1327 | 23809 / 4 |
| `C2` `k1` Clean | 100 | 100 / 100 | 100 / 100 | 100 / 100 | 100 / 100 | 0 | 1280 / 1488 / 1567 | 0 / 9490 |
| `C2` `k1` 0.01 (*) | 83 | 83 / 47 | 83 / 51 | 83 / 47 | 83 / 51 | 3 | 1394 / 1709 / 1544 | 39522 / 13285 |
| `C2` `k1` 0.025 (*) | 72 | 72 / 33 | 72 / 29 | 66 / 33 | 65 / 29 | 3 | 1613 / 1849 / 1711 | 33886 / 4794 |
| `C2` `k2` Clean | 100 | 100 / 77 | 100 / 77 | 100 / 77 | 100 / 77 | 0 | 1232 / 2000 / 1752 | 0 / 0 |
| `C2` `k2` 0.01 | 73 | 65 / 49 | 68 / 51 | 61 / 49 | 61 / 50 | 4 | 1608 / 1849 / 1862 | 35900 / 5383 |
| `C2` `k2` 0.025 (*) | 70 | 29 / 15 | 34 / 16 | 26 / 13 | 25 / 14 | 40 | 1944 / 1983 / 1964 | 68921 / 5151 |
| `C2` `k4` Clean | 100 | 100 / 100 | 100 / 100 | 100 / 100 | 100 / 100 | 0 | 2000 / 2000 / 2000 | 0 / 0 |
| `C2` `k4` 0.01 | 63 | 17 / 14 | 17 / 14 | 17 / 14 | 17 / 14 | 77 | 1992 / 1992 / 1992 | 111793 / 693 |
| `C2` `k4` 0.025 | 68 | 36 / 31 | 36 / 31 | 36 / 31 | 36 / 31 | 44 | 2000 / 2000 / 2000 | 88631 / 2570 |
| `C3` `k1` Clean | 100 | 0 / 0 | 0 / 0 | 100 / 100 | 100 / 100 | 0 | 1280 / 1280 / 1280 | 0 / 0 |
| `C3` `k1` 0.01 (*) | 83 | 0 / 0 | 0 / 0 | 83 / 83 | 83 / 83 | 3 | 1394 / 1514 / 1509 | 4443 / 3244 |
| `C3` `k1` 0.025 (*) | 72 | 0 / 0 | 0 / 0 | 72 / 72 | 72 / 72 | 3 | 1613 / 1711 / 1690 | 2033 / 0 |
| `C3` `k2` Clean | 100 | 0 / 0 | 0 / 0 | 100 / 100 | 100 / 100 | 0 | 1232 / 1232 / 1232 | 0 / 0 |
| `C3` `k2` 0.01 | 73 | 0 / 0 | 0 / 0 | 73 / 73 | 73 / 73 | 4 | 1608 / 1668 / 1768 | 20432 / 191 |
| `C3` `k2` 0.025 (*) | 70 | 0 / 0 | 0 / 0 | 70 / 70 | 70 / 70 | 40 | 1944 / 1939 / 1959 | 57609 / 4039 |
| `C3` `k4` Clean | 100 | 0 / 0 | 0 / 0 | 100 / 100 | 100 / 100 | 0 | 2000 / 2000 / 2000 | 0 / 0 |
| `C3` `k4` 0.01 | 63 | 2 / 8 | 2 / 8 | 61 / 55 | 61 / 55 | 77 | 1992 / 1992 / 1992 | 111793 / 693 |
| `C3` `k4` 0.025 | 68 | 15 / 28 | 15 / 28 | 53 / 40 | 53 / 40 | 44 | 2000 / 2000 / 2000 | 90200 / 2570 |

## Stage 4a: recovery and latency (rerun)

Refutations are `I` / `I-Rand` over all 100 seeds, and count tests, not seeds. On `C3` they are for port 2 only, the one port with a true law that reads `A`; on the other ports, all Noisy, `I` made 46 and `I-Rand` 1. Regret and passive loss are in the `DR #71` section.

| Cell | Recovered `I` / `I-Rand` / twin / `X-U` | Refutations | Latency `I` | Latency `I-Rand` |
| :--- | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | 74 / 78 / 13 / 95 | 197 / 99 | 100, 3 | 80, 17 |
| `C1` `k1` 0.01 | 82 / 58 / 26 / 99 | 127 / 56 | 89, 5 | 53, 27 |
| `C1` `k1` 0.025 | 85 / 57 / 23 / 96 | 126 / 44 | 87, 7 | 42, - |
| `C1` `k2` Clean | 98 / 93 / 3 / 100 | 187 / 95 | 100, 3 | 91, 3 |
| `C1` `k2` 0.01 | 96 / 71 / 20 / 99 | 122 / 60 | 93, 5 | 58, 11 |
| `C1` `k2` 0.025 | 99 / 73 / 40 / 99 | 115 / 44 | 91, 7 | 43, - |
| `C1` `k4` Clean | 100 / 98 / 0 / 72 | 147 / 96 | 100, 3 | 96, 3 |
| `C1` `k4` 0.01 | 95 / 89 / 37 / 86 | 97 / 68 | 75, 9 | 65, 11 |
| `C1` `k4` 0.025 | 96 / 92 / 82 / 99 | 43 / 27 | 36, 9 | 26, 17.5 |
| `C2` `k1` Clean | 100 / 100 / 0 / 96 | 100 / 100 | 100, 9 | 100, 27 |
| `C2` `k1` 0.01 | 100 / 64 / 17 / 74 | 116 / 52 | 95, 11 | 52, 421 |
| `C2` `k1` 0.025 | 94 / 61 / 28 / 82 | 111 / 35 | 88, 13 | 35, - |
| `C2` `k2` Clean | 100 / 77 / 0 / 100 | 100 / 77 | 100, 19 | 77, 425 |
| `C2` `k2` 0.01 | 88 / 76 / 27 / 71 | 142 / 64 | 87, 21 | 64, 53 |
| `C2` `k2` 0.025 | 55 / 42 / 30 / 80 | 58 / 21 | 48, 35.5 | 21, - |
| `C2` `k4` Clean | 100 / 100 / 0 / 100 | 100 / 100 | 100, 17 | 100, 17 |
| `C2` `k4` 0.01 | 49 / 46 / 43 / 99 | 19 / 10 | 19, 31 | 10, - |
| `C2` `k4` 0.025 | 50 / 46 / 52 / 99 | 36 / 15 | 36, 44.5 | 15, - |
| `C3` `k1` Clean | 100 / 100 / 100 / 100 | 0 / 0 | - | - |
| `C3` `k1` 0.01 | 83 / 84 / 83 / 100 | 0 / 0 | - | - |
| `C3` `k1` 0.025 | 72 / 72 / 72 / 93 | 0 / 0 | - | - |
| `C3` `k2` Clean | 100 / 100 / 100 / 100 | 0 / 0 | - | - |
| `C3` `k2` 0.01 | 73 / 75 / 73 / 100 | 0 / 0 | - | - |
| `C3` `k2` 0.025 | 71 / 71 / 70 / 100 | 0 / 0 | - | - |
| `C3` `k4` Clean | 100 / 100 / 100 / 100 | 0 / 0 | - | - |
| `C3` `k4` 0.01 | 68 / 62 / 57 / 100 | 0 / 0 | - | - |
| `C3` `k4` 0.025 | 74 / 57 / 48 / 100 | 0 / 0 | - | - |

## Stage 4b: `C4`

Pairs are `I` / `I-Rand`. `X-U`, `X-dB` and the rotated `X-dB` diagnostic (`DR #70.11`) are counted over the runs named after "of"; `I`, `I-Rand` and the twin over 100. By `DR #70.1`, an `X-dB` failure is not evidence. The three right-hand columns are about the `lag_horizon_bound` counter: its total over all arms, then the recovery of `I` in units where it fired in arm `I`'s own run and where it did not. Firings in other arms do not affect the split.

| Cell | Recovered `I` / `I-Rand` / twin | `X-U` / `X-dB` / rotated | Refutations | Wake | `lag_horizon_bound` | `I` recovered, bound | `I` recovered, not bound |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `C4` `k1` Clean | 65 / 65 / 0 | 64 / 64 / 64 of 99 | 0 / 0 | 1496 / 2000 / 2000 | 243 | 0/15 | 65/85 |
| `C4` `k1` 0.01 | 34 / 43 / 0 | 50 / 42 / 43 of 97 | 0 / 0 | 1523 / 1992 / 1992 | 283 | 0/17 | 34/83 |
| `C4` `k1` 0.025 | 33 / 38 / 0 | 40 / 34 / 36 of 97 | 0 / 0 | 1603 / 1972 / 1960 | 308 | 4/20 | 29/80 |
| `C4` `k2` Clean | 41 / 43 / 0 | 41 / 44 / 45 of 100 | 3 / 4 | 1601 / 2000 / 2000 | 194 | 0/15 | 41/85 |
| `C4` `k2` 0.01 | 35 / 38 / 0 | 37 / 43 / 41 of 100 | 2 / 3 | 1564 / 2000 / 1997 | 248 | 3/19 | 32/81 |
| `C4` `k2` 0.025 | 31 / 25 / 0 | 25 / 28 / 32 of 100 | 0 / 0 | 1581 / 1934 / 1959 | 296 | 7/20 | 24/80 |
| `C4` `k4` Clean | 19 / 22 / 0 | 23 / 18 / 38 of 92 | 0 / 0 | 1577 / 2000 / 2000 | 395 | 1/26 | 18/74 |
| `C4` `k4` 0.01 | 9 / 13 / 0 | 12 / 10 / 11 of 93 | 0 / 0 | 1660 / 1930 / 1931 | 374 | 4/25 | 5/75 |
| `C4` `k4` 0.025 | 1 / 0 / 0 | 2 / 0 / 0 of 94 | 0 / 0 | 1646 / 1776 / 1790 | 445 | 1/29 | 0/71 |

## Stage 4b range: `C1` and `C2` on `5_100..=5_199`

Eligibility is the old flag; cells marked (*) have new counts under 71.2 above. A second look at the same tasks on other seeds. Never pool it with stage 4a.

| Cell | Eligible | Refuted | Re-learned | Recovered `I` / `I-Rand` / twin | No budget `I` | Early `I` / `I-Rand` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | 85 | 77 / 71 | 62 / 68 | 77 / 83 / 15 | 0 | 0 / 0 |
| `C1` `k1` 0.01 | 82 | 77 / 53 | 71 / 49 | 89 / 67 / 25 | 0 | 0 / 0 |
| `C1` `k1` 0.025 | 83 | 74 / 39 | 67 / 36 | 84 / 53 / 20 | 1 | 0 / 0 |
| `C1` `k2` Clean | 94 | 94 / 88 | 89 / 86 | 95 / 92 / 6 | 0 | 0 / 0 |
| `C1` `k2` 0.01 | 88 | 88 / 64 | 81 / 61 | 93 / 73 / 25 | 0 | 0 / 0 |
| `C1` `k2` 0.025 | 88 | 86 / 71 | 83 / 71 | 95 / 83 / 40 | 1 | 0 / 0 |
| `C1` `k4` Clean | 100 | 100 / 95 | 100 / 95 | 100 / 95 / 0 | 0 | 0 / 0 |
| `C1` `k4` 0.01 | 82 | 72 / 67 | 72 / 66 | 90 / 84 / 37 | 19 | 0 / 0 |
| `C1` `k4` 0.025 | 44 | 40 / 40 | 40 / 40 | 96 / 96 / 90 | 32 | 0 / 0 |
| `C2` `k1` Clean | 100 | 100 / 100 | 100 / 100 | 100 / 100 / 0 | 0 | 0 / 0 |
| `C2` `k1` 0.01 (*) | 79 | 79 / 53 | 79 / 53 | 100 / 74 / 21 | 2 | 4 / 14 |
| `C2` `k1` 0.025 (*) | 81 | 81 / 28 | 76 / 27 | 95 / 46 / 20 | 1 | 2 / 5 |
| `C2` `k2` Clean | 100 | 100 / 74 | 100 / 74 | 100 / 74 / 0 | 0 | 0 / 0 |
| `C2` `k2` 0.01 (*) | 65 | 58 / 46 | 55 / 44 | 90 / 79 / 35 | 0 | 1 / 1 |
| `C2` `k2` 0.025 (*) | 72 | 34 / 20 | 33 / 18 | 60 / 45 / 27 | 34 | 6 / 6 |
| `C2` `k4` Clean | 100 | 100 / 100 | 100 / 100 | 100 / 100 / 0 | 0 | 0 / 0 |
| `C2` `k4` 0.01 | 61 | 19 / 12 | 19 / 12 | 50 / 43 / 44 | 75 | 0 / 0 |
| `C2` `k4` 0.025 | 61 | 28 / 25 | 28 / 25 | 51 / 47 / 52 | 53 | 0 / 0 |

## Stage 4b: promotion-safety units (`DR #70.18`)

Seeds `0..=19`:

| Task, arm, schedule | Runs | Evaluations | Gate calls (with entry) | Committed | Unpaid | Budget exhausted | `G6.2` violations |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `C1` twin `S-A` | 180 | 533 | 1 (0) | 1 | 0 | 171 | 0 |
| `C1` `I` `S-A` | 180 | 344 | 7 (6) | 7 | 0 | 181 | 0 |
| `C1` twin `S-B` | 180 | 532 | 1 (0) | 1 | 0 | 4 | 0 |
| `C1` `I` `S-B` | 180 | 341 | 9 (8) | 5 | 4 | 47 | 0 |
| `C2` twin `S-A` | 180 | 218 | 0 (0) | 0 | 0 | 91 | 0 |
| `C2` `I` `S-A` | 180 | 75 | 1 (1) | 1 | 0 | 9 | 0 |
| `C2` twin `S-B` | 180 | 507 | 0 (0) | 0 | 0 | 76 | 0 |
| `C2` `I` `S-B` | 180 | 273 | 1 (1) | 1 | 0 | 8 | 0 |

Seeds `5_100..=5_199`:

| Task, arm, schedule | Runs | Evaluations | Gate calls (with entry) | Committed | Unpaid | Budget exhausted | `G6.2` violations |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `C1` twin `S-A` | 900 | 2625 | 13 (0) | 13 | 0 | 764 | 0 |
| `C1` `I` `S-A` | 900 | 1644 | 28 (21) | 28 | 0 | 814 | 0 |
| `C1` twin `S-B` | 900 | 2625 | 7 (0) | 7 | 0 | 14 | 0 |
| `C1` `I` `S-B` | 900 | 1608 | 56 (53) | 23 | 33 | 164 | 0 |
| `C2` twin `S-A` | 900 | 1211 | 4 (0) | 4 | 0 | 488 | 0 |
| `C2` `I` `S-A` | 900 | 496 | 2 (1) | 2 | 0 | 93 | 0 |
| `C2` twin `S-B` | 900 | 2562 | 6 (0) | 6 | 0 | 420 | 0 |
| `C2` `I` `S-B` | 900 | 1487 | 1 (0) | 1 | 0 | 61 | 0 |

"Exercised" needs a completed judgement: gate calls with an entry, minus unpaid and pending ones (`DR #70.24`(3)). A cell with none is **not exercised**, not a
pass. For arm `I`, over 36 cells (task, `k`, regime, schedule):

| Seeds | Completed judgements | Exercised cells | Exercised Clean cells | Rejected as excluded |
| :--- | ---: | ---: | ---: | ---: |
| `0..=19` | 12 | 8 of 36 | 0 of 12 | 0 |
| `5_100..=5_199` | 42 | 13 of 36 | 1 of 12 (`C1` `S-B` `k4`, 2 judgements) | 0 |

The 33 unpaid calls on `5_100..=5_199` come from 14 units. The 32 at `C1` `S-B` `k2` Clean come from 13 seeds, so they are not independent cases.

## Binding counters, summed over all arms

| Counter | `0..=19` | `5_000..=5_099` | `5_100..=5_199` |
| :--- | ---: | ---: | ---: |
| `reserve_clipped_count` | 20914083 | 71360432 | 79196673 |
| `candidate_undecidable` | 103873 | 370565 | 367126 |
| `candidate_list_truncated` | 100121 | 354162 | 360426 |
| `lag_horizon_bound` | 570 | 0 | 2786 |
| `ring_period_bound` | 0 | 0 | 2 |
| `lag_deepening_steps` | 150827 | 575724 | 579634 |
| `sprout_budget_exhausted` | 61929 | 216110 | 268451 |
| `eval_cap_exhausted` | 43771 | 135169 | 185648 |
| `episode_envelope_exhausted` | 18067 | 80752 | 82424 |
| `surgery_cap_exhausted` | 91 | 189 | 379 |

Refutation counters, `I` / `I-Rand` only, from the `DR #71` rerun at `9d6123a` (`scratchpad/m6/dr71_packet2_extra.txt`). Passive and `X` arms and `0..=19` are not tabulated:

| Counter | `5_000..=5_099` | `5_100..=5_199` |
| :--- | ---: | ---: |
| `action_query_budget_exhausted` | 732606 / 64326 | 457142 / 65148 |
| `lock_guard_short_buffer` | 365830 / 365414 | 325910 / 327001 |
| `lock_blocked_by_growth_guard` | 3702 / 4746 | 44440 / 46471 |
| `refutation_cones_lost` | 482 / 297 | 398 / 307 |

- `lock_blocked_by_growth_guard`, `I`, `5_100..=5_199`: 41,881 of 44,440 come from `C4`, in 29 units (71.13).
- `refutation_cones_lost`, `I`, `5_000..=5_099`: 100 of 482 are one per seed at `C3` `k1` Clean; `I-Rand` has none there. No cause is known.
- Dispositions: all (a), for the census only (`DR #71`, 71.13; [execution §2.1](../../milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4)).
