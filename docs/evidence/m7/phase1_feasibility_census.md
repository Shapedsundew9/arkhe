# M7a Phase 1 Feasibility Census (C1-C5)

Exploratory and non-gating. Contract: [M7a plan §4](../../milestone_7_plan.md#4-feasibility-census-phase-1-charter-63), as ruled in [DR #74](../../decision_records.md#dr-74).

**Result: no row met a stop or re-scope rule outright, but three rows need Level 2.** C1 is undecided, C2 is mixed, and C3 has a flag that must be escalated before Phase 2. **Phase 2 has not started.**

| Part | Verdict | Consequence |
| :--- | :--- | :--- |
| **C1** profile | **Undecided** in `m5` and in `m6` | Level 2 |
| **C2** periods | **Mixed** in all four strata | Level 2 |
| **C3** cost curves | **One flag:** ancestry in `N`, last exponent 3.77 against degree 2, no named law | Level 2, before Phase 2 |
| **C4** lag sites | 88 events, as expected, all at `lag_bound_no_winner` | None; informs `M6b` |
| **C5** node counts, on paper | **Misfit:** 4 of 5 families have a member that does not fit | Recorded for D5; stops nothing |

## Provenance

- Phase 0 is `64c9225`, the census code `3ac9b7e`. Everything ran at `dc4cc5a`, which adds only scripts and instructions. Clean tree, `rustc 1.100.1`, 16 threads on 8 cores, source digest `5002f2da72b01a54f874d0f1ae2a575d`.
- The verifier returned `PASS`: full `cargo test` with golden traces, and 0 differences from the reports saved before Phase 0 in all 8 suites. The `m6` run exits 1 as expected, because 20 seeds lack the power for `G6.3a`, `G6.3b` and `G6.4`.
- Seeds: suites `0..=19`; C2 `6_000..=6_019`; C3 `6_100`; C4 `5_331`, `5_349`, `5_359`. No strict pass, holdout seed or confirmation seed was run.
- The verdict rules for C1 and C2 were written in the verifier brief before the runs.
- Raw files are in `scratchpad/m7/`, which git ignores; the last section gives their hashes. Rows marked "recount" were computed by Level 1 from those files for this record, after the verdicts. They change no verdict and no verifier has checked them.

## C1: where the time goes

| Phase | `m5` s | `m5` share | `m6` s | `m6` share |
| :--- | ---: | ---: | ---: | ---: |
| Search, Stages 1 and 2 (outside replay loops) | 11,699.8 | 75.44% | 718.6 | 14.19% |
| Replay loops | 1,395.7 | 9.00% | 344.2 | 6.80% |
| Sensitivity snapshot | 893.3 | 5.76% | 219.8 | 4.34% |
| Search, Stage 3 (outside replay loops) | 665.6 | 4.29% | 321.9 | 6.36% |
| Ancestry | 582.0 | 3.75% | 156.9 | 3.10% |
| Rest of wake | 209.5 | 1.35% | 300.9 | 5.94% |
| E-graph | 55.5 | 0.36% | 5.2 | 0.10% |
| Sleep | 4.5 | 0.03% | 9.6 | 0.19% |
| Live step | 1.9 | 0.01% | 1.5 | 0.03% |
| Evidence lock | 0.0 | 0.00% | 2,961.7 | 58.48% |
| Planner | 0.0 | 0.00% | 24.0 | 0.47% |

**The whole.** In `m5` the phase sum (15,507.8 s) exceeds CPU time (14,375.3 s) by 1,132.5 s, 7.9%. The clock reads wall time on each thread. By the rule fixed in advance, `m5` shares therefore use the phase sum. `m6` shares use CPU time (5,064.6 s; phase sum 5,064.1 s).

**Verdict** against $f = 0.107$, the share at which $1/(1-f) = 1.12$. "Stop or re-scope" needs `f_upper` below 0.107 in either suite; "no stop" needs `f_lower` at or above 0.107 in both.

| Quantity | `m5` | `m6` |
| :--- | ---: | ---: |
| `f_upper`: live step + sensitivity + replay loops | 0.148 | 0.112 |
| `f_lower`: live step + sensitivity | 0.058 | 0.044 |
| `f_lower` with ledger evaluations at the C3 step cost (2.03 / 2.2 / 3.25 ns) | not available | 0.062 / 0.064 / 0.073 |
| Verdict | **undecided** | **undecided** |

Over CPU time instead, `m5` gives 0.159 and 0.062. The verdict is the same.

Limits:

- `m6` clears the stop threshold by only 0.0046.
- The ledger row for `m6` counts shared fork prefixes once per arm and includes evaluations already timed elsewhere. It can only be too high, so it is not a strict lower bound.
- Search time outside the timed replay loops is not in `f_upper` and is not broken down further. It is 75% of `m5`.
- Clock overhead, one seed, medians of 3: `m5` +0.35%, `m6` -0.18%. One `m6` repeat with the clock on was an outlier (236 s against about 189 s).

## C2: periods 4-32

Solved seeds of 20. "Solved" means that the port lock rule fired within 2,000 ticks. A cell fails at 15 or fewer (Clean) or 11 or fewer (Noisy, 0.01). Current limits: period 6, 32 nodes. Raised limits: period 32, 48 nodes. The hand-built ring solves 20/20 in every cell. Bold: raised limits meet the target.

| Period | `k`=1 Clean, current / raised | `k`=1 Noisy | `k`=2 Clean | `k`=2 Noisy |
| ---: | ---: | ---: | ---: | ---: |
| 4, 5, 6 (not judged) | 20 / 20 each | 20 / 20 each | 20 / 20 each | 20 / 20 each |
| 8 | 13 / **20** | 10 / **20** | 2 / **20** | 2 / **20** |
| 10 | 0 / 12 | 0 / 6 | 0 / **20** | 0 / **20** |
| 12 | 0 / 8 | 0 / 7 | 1 / 13 | 0 / **12** |
| 14 | 0 / 15 | 0 / 11 | 0 / 13 | 0 / 7 |
| 16 | 0 / 6 | 0 / 2 | 0 / 4 | 0 / 3 |
| 17 | 0 / 3 | 0 / 3 | 0 / 3 | 0 / 3 |
| 20 | not payable (0 / 6) | not payable (0 / 5) | 0 / 4 | 0 / 1 |
| 24 | not payable (0 / 1) | not payable (0 / 0) | 0 / 4 | 0 / 2 |
| 28 | not payable (0 / 0) | not payable (0 / 0) | 0 / 4 | 0 / 1 |
| 32 | not payable (0 / 0) | not payable (0 / 0) | 0 / 4 | 0 / 1 |

| Stratum | Cells judged; current limits fail in all | Raised limits meet | Raised limits fail | Verdict |
| :--- | ---: | :--- | :--- | :--- |
| `k`=1 Clean | 6 | 8 | 10, 12, 14, 16, 17 | **mixed** |
| `k`=1 Noisy | 6 | 8 | 10, 12, 14, 16, 17 | **mixed** |
| `k`=2 Clean | 10 | 8, 10 | 12, 14, 16, 17, 20, 24, 28, 32 | **mixed** |
| `k`=2 Noisy | 10 | 8, 10, 12 | 14, 16, 17, 20, 24, 28, 32 | **mixed** |

- **Lag taps.** They solve some period-4 and period-8 (`k`=1) runs. No cell above period 6 meets the target that way.
- **Node blocks with raised limits.** `sprout_blocked_max_nodes` is above 0 in 3 of 20 seeds, once each, in one cell only: period 32, `k`=2, Clean. This is a census sweep, not a suite; the counter is 0 in all 8 suites. `max_nodes_block_masked` is 0 in every C2 run.
- **Those three runs (recount):** seeds 6001, 6003 and 6010. All were solved, with a period-32 ring in a 36-node circuit. The proposed node law gives 33 at `K`=1, `k`=2.
- **Unsolved payable runs above period 6, raised limits (recount):** 368. The final mechanism is a ring in 168, a combinational input in 66, a lag tap in 59, a ring plus input in 44, and nothing driving the port in 31.
- **Late locks (recount):** at period 14, 31 of the 46 solved raised-limit runs still had errors in the last 512 ticks. All 31 locked after tick 1,650, close to the 2,000-tick horizon. Whether a longer horizon would solve more cells was not tested.

## C3: cost per tick on fixed circuits

An axis is flagged if its local time exponent rises at every step and ends above the degree derived from the code. One seed, one thread.

| Axis | Part | Time exponents | Evaluation-count exponents | Reference | Flag |
| :--- | :--- | :--- | :--- | :--- | :---: |
| `N` 8-128 | step | 0.71, 0.98, 1.15, 0.82 | 1.00, 1.00, 1.00, 1.00 | 1 | no |
| `N` | sensitivity | 1.47, 1.92, 1.94, 1.96 | 1.92, 1.96, 1.98, 1.99 | 2 | no |
| `N` | **ancestry** | **1.01, 1.12, 1.50, 3.77** | 1.97, 1.99, 1.99, 2.00 | 2 | **yes** |
| `K` 1-16 | step | 0.49, -0.06, 0.06, 0.52 | 0.00, 0.00, 0.00, 0.00 | 1 | no |
| `K` | sensitivity | 0.53, -0.36, 0.13, 0.18 | 0.00, 0.00, 0.00, 0.00 | 1 | no |
| `K` | ancestry | 0.54, 0.45, 0.84, 0.92 | 1.06, 0.96, 0.95, 0.88 | 1 | no |
| `k` 1-8 | step | 0.16, -0.22, 0.04 | 0.00, 0.00, 0.00 | $2^k$: 0, 0, 0 | no |
| `k` | sensitivity | 0.34, 1.32, 3.47 | 1.58, 2.32, 3.85 | $2^k$: 1, 2, 4 | no |
| `k` | ancestry | 0.03, 0.05, 0.08 | 0.30, 0.00, 0.00 | $2^k$: 0, 0, 0 | no |

**The flag.** Ancestry (`K`=4, `k`=1), median per tick:

| `N` | ns/tick | Range | Evaluations/tick | ns/evaluation |
| ---: | ---: | :--- | ---: | ---: |
| 8 | 774 | 764-856 | 200 | 3.87 |
| 16 | 1,563 | 1,542-1,608 | 784 | 1.99 |
| 32 | 3,394 | 3,158-5,133 | 3,104 | 1.09 |
| 64 | 9,611 | 9,188-10,565 | 12,352 | 0.78 |
| 128 | 131,298 | 127,264-146,416 | 49,280 | 2.66 |

The evaluation count stays quadratic; the excess is in time per evaluation. The cause was not investigated. At `N`=128, `K`=16, ancestry costs 1.10 ns per evaluation (`k`=1) and 1.70 (`k`=4). The plan names no law for ancestry, and D3 of DR #74 says it is always recomputed.

## C4: site of `lag_horizon_bound`

Task `C1`, `k`=4, 11 arms per cell. Every event is at `lag_bound_no_winner`; the other four sites are 0. The five sites sum to `lag_horizon_bound` in all 756 trace rows.

| Seed | Regime | Per arm | Total |
| ---: | :--- | ---: | ---: |
| 5331 | Clean | 2 | 22 |
| 5349 | Noisy 0.01 | 1 | 11 |
| 5359 | Clean | 2 | 22 |
| 5359 | Noisy 0.01 | 2 | 22 |
| 5359 | Noisy 0.025 | 1 | 11 |
| | | **Total** | **88** (expected 88) |

## C5: reference circuits against the proposed node law (on paper)

Hand-built circuits, each simulated against its law, `Split` and `Delay` nodes counted. No suite or seed was run.

| Family | Fits | Does not fit (nodes / $N_{\max}$) |
| :--- | :--- | :--- |
| Piecewise modular automata | 8 of 9 circuits | Two pieces split at half range, `K`=1, `k`=8: 776 / 129 |
| `T3b_CounterModN` | 3 of 3 (12 nodes each) | None |
| Bit-serial arithmetic | 3 of 4 | 16 x 16-bit multiplier, `K`=4, `k`=1: 384 / 196 |
| 1D and 2D rule machines | 5 of 6 | 4 x 4 Life as single bits, `K`=16, `k`=1: 865 / 784 |
| Gridworld laws | 6 of 8 | Perfect mazes, `K`=2: 4 x 4, `k`=4, 208 / 162; 8 x 8, `k`=8, 738 / 290 |

Circuit size grows with modes, guard values, operand width and walls, and none of these is in the law. By plan §3.4, Level 1 drafts a law sized by the task's circuit before the Phase 5 sweep. The counts are upper bounds: no search for smaller circuits was made, so a misfit does not prove that no circuit fits. Level 1 chose the family members.

## Phase 0 counters

20 seeds per suite. The five `lag_bound_*` sites sum to `lag_horizon_bound`; `no_motif`, `deferred_no_growth` and `deferred_no_winner` are 0 everywhere.

| Suite | `lag_horizon_bound` | `lag_bound_no_growth` | `lag_bound_no_winner` | `max_nodes_block_masked` |
| :--- | ---: | ---: | ---: | ---: |
| `m2a` | 380 | 380 | 0 | 0 |
| `m2b`, `m3`, `m4c`, `m6` | 0 | 0 | 0 | 0 |
| `m4a` | 2 | 1 | 1 | 0 |
| `m4b` | 2 | 1 | 1 | 0 |
| `m5` | 592 | 473 | 119 | 0 |

Reported by `m6` only: `lock_blocked_by_growth_guard` 1,965 and `lock_guard_short_buffer` 539,677.

## Suite hours

| Part | Hours | Planned |
| :--- | ---: | ---: |
| Reference run, 8 suites (`m5` 974.3 s, `m6` 345.7 s) | 0.442 | 1.14 |
| Sweeps C1-C3, including the C1 overhead runs | 0.198 | 0.20 |
| C4 | 0.026 | 0.04 |
| **Total** | **0.666** | **1.38** |

**Corrected 2026-12-26:** this line first said that these runs had the machine to themselves. That was wrong: the User reported other load on the host during Phase 1, and its size was not logged. The times above are unchanged, but they are not a speed baseline. A few one-seed timings were repeated on a quiet host, not checked by a verifier: `scratchpad/m7/quiet_rerun_dc4cc5a/README.md`. The planned figures come from suites sharing 16 threads. **The lower total is not a speed-up.** Not counted: `cargo test` 713.9 s, release build 35.9 s.

## Raw files

All in `scratchpad/m7/`, uncommitted. The JSON files contain timings, so a rerun gives other hashes.

| File | SHA-256 |
| :--- | :--- |
| `census_tables_dc4cc5a.md` | `39eaa1196a33a7f4b61b4f167f6b389e98794ae468de7d09ba678eea978ccd0c` |
| `profile_m5_dc4cc5a.json` | `34dc97009a21ab58da617949465f237841e09d0e62f9e3a134a890d1e1e414f0` |
| `profile_m6_dc4cc5a.json` | `437b0234a6bcd0f24d3c11f9a588f948e9a00920a2bf3b33e40d7b8c5d96c3f2` |
| `c1_overhead_dc4cc5a.log` | `bc6f6632ca8e18f02a12d1eeefa52b21f3a60591c8a3b4047b0a0e14d75468c2` |
| `c2_dc4cc5a.json` | `440574452086790bd1946fcf41f206c81c166e44cce5a098df72a481f1570d7c` |
| `c3_dc4cc5a.json` | `3574f67515cf6a5dba806efdf62a406363cc708ec7bd622bed9bb172bfa85b76` |
| `c4_5331_dc4cc5a.jsonl` | `773769b435dc46448e15fe148f5e216fb657dcfe5abc863f59df3551ee07e674` |
| `c4_5349_dc4cc5a.jsonl` | `f4f575146814df2c9882789d87aecc0962d163e473808cd6bd4e55fba8f3a054` |
| `c4_5359_dc4cc5a.jsonl` | `607f04bdce264394104cdcd7e4434e2cc8c754a51393c5d2c389394fb796674d` |
| `census_c5_paper.md` | `b0d29bdbceebe297d5fa88fe5d36bc369f41385f68babf997f99c380ad39b88e` |
| `ref_m5_dc4cc5a.json` | `5062493965b79df73f30a73f2ce7b59a902ecb7cde1e06a4b036dbbac1a8661c` |
| `ref_m6_dc4cc5a.json` | `6f8024dca7573139047822984d540481c1a6490a4b1f5ae711082cd3c2be775a` |
| `arkhe_ref_dc4cc5a` | `aa9ec29e4c031763dbddebe38da342e429e0cde28d33c36c23e6d1b33bc3e34d` |
