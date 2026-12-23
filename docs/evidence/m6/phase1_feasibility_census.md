# M6 Phase 1 Feasibility Census (F1–F4, Exploratory)

Exploratory and non-gating. Contract: [M6 plan §2.2](../../milestone_6_plan.md).

Provenance: built at `874628b` (`cargo build --release --locked`); smoke `explore-m6 --mode feasibility --seed-offset 0 --banks 1 --seeds 20 --output <S>/m6_1b_smoke.json`; census `explore-m6 --mode feasibility --seed-offset 5000 --banks 5 --seeds 20 --output <S>/m6_1b_census.json` (seeds `0..=19` and `5_000..=5_099`); horizon `T` = 2000; 16 threads; census wall time 272.9 s, `t_20` = 54.6 s, `blocked_max_nodes` = 0. `sha256sum`: smoke `4401b37e8b72cd74f521c2f6812711d7ffb7f73212e279ec188b0bc0a0180666`, census `c30ebffd40be25a8b1930d1e08cb39acd76fec6ed5b78aa21aeadefa910f9b04`. The JSON is uncommitted and is reproduced by the command; timing fields differ between runs, so each hash identifies the file only.

Smoke: `t_20` = 55.5 s, `blocked_max_nodes` = 0.

Definitions (sources: `src/harness/m6_explore.rs:26-85`, `src/harness/action_runner.rs:335-389`):

- F1 is the rate of target-port lock with sensitivity to `A` at the lock tick. On `C3` that dependence is the true law, and on `C4` F1 only means `O` locked, so F1 measures confounding by a planted theory on `C1`/`C2` only.
- F2 is the `P-S(S-A)` arm against the clean oracle. `C4` is scored on `O` only.
- F3 rates use only seeds where the `P-S(S-A)` twin locked with budget left; other seeds are X-censored.
- Harness choices are ruled in `DR #70.1`-`70.9`; the go / revisit / split ruling is pending.

Reading notes ([decision records](../../decision_records.md), by row):

- `DR #70.1`: read `C4` `F3` and `F4` from `X-U` alone; an `X-dB` failure is not evidence. The summary any-schedule rate (`F3 any`) and `F4` on `C4` include `X-dB`.
- `DR #70.2`, `DR #70.5`: never pool the two `q` levels; the passive `C2` and `C3` rows are not independent.
- `DR #70.6`: Clean decides `F2` and `F3`. Noisy `F3` is a lower bound; Noisy `F2` is biased high.
- `DR #70.7`: `F4` is descriptive only and may not size the buffer.
- `DR #70.8`: `F1` is decided on `P-S(S-A)`, not on the pooled rate.
- `DR #70.9`: at `k` = 4, `q` = 0.025, plan §5.1(a) does not apply and `F3` is descriptive only. At `k` = 4, `q` = 0.01, read `F1` against a 0.927 ceiling.

Census values only (100 seeds per cell). F1 is `P-W` / `S-A` / `S-B` / pooled; F2 is in bits per symbol; F3 is `recovered/runs` per schedule; F4 is mean / max / passive mean.

Task `C1`:

| `k` | Regime | F1 | F2 mean / p95 | F3 per schedule | F3 any | X censored | Mean causal regret | F4 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `clean` | 0.87 / 0.87 / 0.87 / 0.87 | 0.878 / 1.045 | X-U 95/100; X-O 95/100 | 0.95 | 0 | X-U 0.051; X-O 0.051 | 0.87 / 1 / 1.21 |
| 1 | `noisy_q0.01` | 0.82 / 0.82 / 0.82 / 0.82 | 0.696 / 0.998 | X-U 95/100; X-O 94/100 | 0.95 | 0 | X-U 0.042; X-O 0.049 | 0.82 / 1 / 1.17 |
| 1 | `noisy_q0.025` | 0.85 / 0.85 / 0.85 / 0.85 | 0.659 / 0.934 | X-U 86/100; X-O 87/100 | 0.87 | 0 | X-U 0.134; X-O 0.131 | 0.85 / 1 / 1.30 |
| 2 | `clean` | 0.97 / 0.97 / 0.97 / 0.97 | 1.946 / 2.041 | X-U 100/100; X-O 100/100 | 1.00 | 0 | X-U 0.000; X-O 0.000 | 0.97 / 1 / 1.41 |
| 2 | `noisy_q0.01` | 0.89 / 0.89 / 0.89 / 0.89 | 1.516 / 1.984 | X-U 94/100; X-O 93/100 | 0.94 | 0 | X-U 0.109; X-O 0.126 | 0.89 / 1 / 1.19 |
| 2 | `noisy_q0.025` | 0.74 / 0.74 / 0.74 / 0.74 | 1.047 / 1.842 | X-U 91/100; X-O 91/100 | 0.91 | 0 | X-U 0.155; X-O 0.158 | 0.74 / 1 / 0.93 |
| 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 4.001 / 4.014 | X-U 72/100; X-O 72/100 | 0.72 | 0 | X-U 1.096; X-O 1.096 | 1.01 / 2 / 1.28 |
| 4 | `noisy_q0.01` | 0.73 / 0.70 / 0.70 / 0.71 | 2.399 / 3.909 | X-U 83/96; X-O 83/96 | 0.86 | 4 | X-U 0.457; X-O 0.457 | 0.80 / 2 / 0.84 |
| 4 | `noisy_q0.025` | 0.04 / 0.03 / 0.03 / 0.03 | 0.645 / 3.573 | X-U 82/82; X-O 82/82 | 1.00 | 18 | X-U 0.012; X-O 0.012 | 0.04 / 1 / 0.03 |

Task `C2`:

| `k` | Regime | F1 | F2 mean / p95 | F3 per schedule | F3 any | X censored | Mean causal regret | F4 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 1.005 / 1.037 | X-U 96/100; X-O 96/100 | 0.96 | 0 | X-U 0.040; X-O 0.040 | 1.00 / 1 / 3.33 |
| 1 | `noisy_q0.01` | 0.83 / 0.83 / 0.83 / 0.83 | 0.781 / 0.994 | X-U 65/100; X-O 63/100 | 0.67 | 0 | X-U 0.335; X-O 0.351 | 0.84 / 2 / 2.55 |
| 1 | `noisy_q0.025` | 0.72 / 0.72 / 0.72 / 0.72 | 0.639 / 0.931 | X-U 66/100; X-O 58/100 | 0.66 | 0 | X-U 0.289; X-O 0.349 | 0.75 / 2 / 1.81 |
| 2 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 2.008 / 2.049 | X-U 100/100; X-O 100/100 | 1.00 | 0 | X-U 0.000; X-O 0.000 | 2.00 / 3 / 2.00 |
| 2 | `noisy_q0.01` | 0.73 / 0.73 / 0.73 / 0.73 | 1.396 / 1.956 | X-U 71/100; X-O 72/100 | 0.72 | 0 | X-U 0.480; X-O 0.463 | 0.97 / 3 / 1.94 |
| 2 | `noisy_q0.025` | 0.70 / 0.70 / 0.70 / 0.70 | 1.256 / 1.814 | X-U 71/100; X-O 65/100 | 0.71 | 0 | X-U 0.494; X-O 0.581 | 0.76 / 3 / 1.52 |
| 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 4.001 / 4.014 | X-U 100/100; X-O 100/100 | 1.00 | 0 | X-U 0.000; X-O 0.000 | 1.00 / 1 / 2.00 |
| 4 | `noisy_q0.01` | 0.60 / 0.60 / 0.58 / 0.59 | 2.231 / 3.876 | X-U 92/96; X-O 92/96 | 0.96 | 4 | X-U 0.200; X-O 0.200 | 0.62 / 1 / 0.74 |
| 4 | `noisy_q0.025` | 0.12 / 0.13 / 0.06 / 0.10 | 1.870 / 3.645 | X-U 16/17; X-O 16/17 | 0.94 | 83 | X-U 0.533; X-O 0.533 | 0.76 / 1 / 0.10 |

Task `C3`:

| `k` | Regime | F1 | F2 mean / p95 | F3 per schedule | F3 any | X censored | Mean causal regret | F4 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 0.000 / 0.000 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.00 / 1 / 3.33 |
| 1 | `noisy_q0.01` | 0.83 / 0.83 / 0.83 / 0.83 | 0.159 / 0.961 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.35 / 4 / 2.55 |
| 1 | `noisy_q0.025` | 0.72 / 0.72 / 0.72 / 0.72 | 0.233 / 0.888 | X-U 93/100 | 0.93 | 0 | X-U 0.058 | 1.47 / 4 / 1.81 |
| 2 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 0.000 / 0.000 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 2.00 / 2 / 2.00 |
| 2 | `noisy_q0.01` | 0.73 / 0.73 / 0.73 / 0.73 | 0.503 / 1.921 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.78 / 4 / 1.94 |
| 2 | `noisy_q0.025` | 0.70 / 0.70 / 0.70 / 0.70 | 0.509 / 1.775 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 2.16 / 4 / 1.52 |
| 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 0.000 / 0.000 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.00 / 1 / 2.00 |
| 4 | `noisy_q0.01` | 0.60 / 0.60 / 0.58 / 0.59 | 1.625 / 3.857 | X-U 96/96 | 1.00 | 4 | X-U 0.000 | 1.75 / 3 / 0.74 |
| 4 | `noisy_q0.025` | 0.12 / 0.13 / 0.06 / 0.10 | 1.835 / 3.650 | X-U 17/17 | 1.00 | 83 | X-U 0.000 | 1.82 / 2 / 0.10 |

Task `C4`:

| `k` | Regime | F1 | F2 mean / p95 | F3 per schedule | F3 any | X censored | Mean causal regret | F4 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 1.007 / 1.041 | X-U 76/100; X-dB 12/100 | 0.76 | 0 | X-U 0.239; X-dB 0.889 | 1.09 / 2 / 0.50 |
| 1 | `noisy_q0.01` | 1.00 / 1.00 / 1.00 / 1.00 | 0.932 / 0.997 | X-U 55/100; X-dB 12/100 | 0.55 | 0 | X-U 0.405; X-dB 0.821 | 0.80 / 3 / 0.40 |
| 1 | `noisy_q0.025` | 0.99 / 0.99 / 0.99 / 0.99 | 0.839 / 0.934 | X-U 45/99; X-dB 17/99 | 0.46 | 1 | X-U 0.433; X-dB 0.687 | 0.70 / 2 / 0.21 |
| 2 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 2.007 / 2.037 | X-U 90/100; X-dB 39/100 | 0.90 | 0 | X-U 0.173; X-dB 1.222 | 1.01 / 3 / 0.18 |
| 2 | `noisy_q0.01` | 0.99 / 0.99 / 0.99 / 0.99 | 1.882 / 1.980 | X-U 67/99; X-dB 24/99 | 0.69 | 1 | X-U 0.551; X-dB 1.421 | 0.82 / 2 / 0.14 |
| 2 | `noisy_q0.025` | 0.99 / 0.99 / 0.99 / 0.99 | 1.722 / 1.867 | X-U 70/99; X-dB 29/99 | 0.73 | 1 | X-U 0.476; X-dB 1.219 | 0.84 / 2 / 0.06 |
| 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 4.001 / 4.017 | X-U 43/100; X-dB 37/100 | 0.52 | 0 | X-U 2.231; X-dB 2.521 | 0.60 / 1 / 0.02 |
| 4 | `noisy_q0.01` | 1.00 / 1.00 / 1.00 / 1.00 | 3.790 / 3.906 | X-U 9/100; X-dB 10/100 | 0.17 | 0 | X-U 3.439; X-dB 3.410 | 0.21 / 2 / 0.01 |
| 4 | `noisy_q0.025` | 1.00 / 1.00 / 1.00 / 1.00 | 3.548 / 3.682 | X-U 6/100; X-dB 2/100 | 0.08 | 0 | X-U 3.322; X-dB 3.479 | 0.09 / 1 / 0.00 |

Binding counters. Per-task sums over the 9 census cells:

| Task | `candidate_list_truncated` | `eval_cap_exhausted` | `episode_envelope_exhausted` |
| :--- | ---: | ---: | ---: |
| `C1` | 35279 | 18299 | 11029 |
| `C2` | 105148 | 77617 | 28002 |
| `C3` | 87118 | 8336 | 1137 |
| `C4` | 15673 | 57533 | 6480 |

Every other nonzero counter in `.totals.cliff` (census totals): `reserve_clipped_count` = 55133915, `reserve_clipped_bits` = 47198726.85917726, `candidate_undecidable` = 254459, `lag_horizon_bound` = 2, `ring_period_bound` = 4, `lag_deepening_steps` = 467897, `sprout_budget_exhausted` = 208504, `surgery_cap_exhausted` = 71.

`X-U`-only and passive-sensitivity reads (`jq` over the census `.records`). `X-U` `F4` mean is rounded to two decimals. `final_sensitive_to_a` is not probed on `C4` (`n/a`); `-` marks a column not read for that row.

| Task | `k` | Regime | `X-U` recovered/runs | `X-U` `F4` mean | `X-U` `F4` max | `final_sensitive_to_a` `P-W` | `S-A` | `S-B` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `C1` | 4 | `noisy_q0.01` | - | - | - | 61/100 | 63/100 | 63/100 |
| `C1` | 4 | `noisy_q0.025` | - | - | - | 17/100 | 18/100 | 18/100 |
| `C2` | 4 | `noisy_q0.01` | - | - | - | 56/100 | 57/100 | 59/100 |
| `C2` | 4 | `noisy_q0.025` | - | - | - | 48/100 | 48/100 | 57/100 |
| `C3` | 4 | `noisy_q0.01` | - | - | - | 56/100 | 57/100 | 59/100 |
| `C3` | 4 | `noisy_q0.025` | - | - | - | 48/100 | 48/100 | 57/100 |
| `C4` | 1 | `clean` | 76/100 | 1.01 | 2 | n/a | n/a | n/a |
| `C4` | 1 | `noisy_q0.01` | 55/100 | 0.78 | 3 | n/a | n/a | n/a |
| `C4` | 1 | `noisy_q0.025` | 45/99 | 0.69 | 2 | n/a | n/a | n/a |
| `C4` | 2 | `clean` | 90/100 | 0.99 | 2 | n/a | n/a | n/a |
| `C4` | 2 | `noisy_q0.01` | 67/99 | 0.81 | 2 | n/a | n/a | n/a |
| `C4` | 2 | `noisy_q0.025` | 70/99 | 0.82 | 2 | n/a | n/a | n/a |
| `C4` | 4 | `clean` | 43/100 | 0.50 | 1 | n/a | n/a | n/a |
| `C4` | 4 | `noisy_q0.01` | 9/100 | 0.11 | 2 | n/a | n/a | n/a |
| `C4` | 4 | `noisy_q0.025` | 6/100 | 0.07 | 1 | n/a | n/a | n/a |

## Phase 1c rerun

Exploratory and non-gating. Fixes: `DR #70.1` (`X-dB` order `n` = 5, 3, 2 for `k` = 1, 2, 4) and `DR #70.6` (exactness ignores the first `d + 1` roll-out ticks). The Phase 1b tables above are unchanged.

Provenance: built at `2a4de01` (`cargo build --release --locked`); smoke `explore-m6 --mode feasibility --seed-offset 0 --banks 1 --seeds 20 --output <S>/m6_1c_smoke.json`; census `explore-m6 --mode feasibility --seed-offset 5000 --banks 5 --seeds 20 --output <S>/m6_1c_census.json`; horizon `T` = 2000; 16 threads; census wall time 261.3 s, `t_20` = 52.3 s, `blocked_max_nodes` = 0. `sha256sum`: smoke `e4bde38a6ff334fabc07a615f041d33f4348bebfe7aeebc9342b6abdaddbc340`, census `ea127ba4a4842d38db329d2fcb67c9ba4be525702adce77b1e009302113f7e7d`. The JSON is uncommitted. `2a4de01` was rebased onto `main` as `bae9a74`; `src/`, `tests/`, `Cargo.toml` and `Cargo.lock` are identical in both, so the census was not rerun.

Smoke: `t_20` = 53.5 s, `blocked_max_nodes` = 0.

Invariance against the Phase 1b census (`c30ebffd…`): 3600 seed records and 16789 arm records match by task, `k`, regime, seed and arm. Ignoring `wall_seconds` and `threads_used`, the 15892 arms other than `C4` `X-dB` differ only in `true_mechanism_recovered`, always `false` to `true`: 138 flips, 0 on `clean`. The 897 `C4` `X-dB` arms are a new tape and are not held invariant.

`F3` recovered/runs per schedule, before (Phase 1b) and after. Flips count the invariant arms only, as `P-W` / `S-A` / `S-B` / `X-U` / `X-O`.

| Task | `k` | Regime | `F3` before | `F3` after | Flips by arm | Total |
| :--- | :--- | :--- | :--- | :--- | :--- | ---: |
| `C1` | 1 | `clean` | X-U 95/100; X-O 95/100 | X-U 95/100; X-O 95/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C1` | 1 | `noisy_q0.01` | X-U 95/100; X-O 94/100 | X-U 95/100; X-O 94/100 | 1 / 0 / 0 / 0 / 0 | 1 |
| `C1` | 1 | `noisy_q0.025` | X-U 86/100; X-O 87/100 | X-U 87/100; X-O 88/100 | 0 / 1 / 1 / 1 / 1 | 4 |
| `C1` | 2 | `clean` | X-U 100/100; X-O 100/100 | X-U 100/100; X-O 100/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C1` | 2 | `noisy_q0.01` | X-U 94/100; X-O 93/100 | X-U 95/100; X-O 94/100 | 0 / 0 / 0 / 1 / 1 | 2 |
| `C1` | 2 | `noisy_q0.025` | X-U 91/100; X-O 91/100 | X-U 94/100; X-O 94/100 | 1 / 0 / 0 / 3 / 3 | 7 |
| `C1` | 4 | `clean` | X-U 72/100; X-O 72/100 | X-U 72/100; X-O 72/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C1` | 4 | `noisy_q0.01` | X-U 83/96; X-O 83/96 | X-U 86/96; X-O 86/96 | 0 / 0 / 0 / 3 / 3 | 6 |
| `C1` | 4 | `noisy_q0.025` | X-U 82/82; X-O 82/82 | X-U 82/82; X-O 82/82 | 2 / 0 / 0 / 0 / 0 | 2 |
| `C2` | 1 | `clean` | X-U 96/100; X-O 96/100 | X-U 96/100; X-O 96/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C2` | 1 | `noisy_q0.01` | X-U 65/100; X-O 63/100 | X-U 69/100; X-O 67/100 | 0 / 1 / 1 / 4 / 4 | 10 |
| `C2` | 1 | `noisy_q0.025` | X-U 66/100; X-O 58/100 | X-U 75/100; X-O 67/100 | 2 / 0 / 1 / 9 / 9 | 21 |
| `C2` | 2 | `clean` | X-U 100/100; X-O 100/100 | X-U 100/100; X-O 100/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C2` | 2 | `noisy_q0.01` | X-U 71/100; X-O 72/100 | X-U 78/100; X-O 79/100 | 3 / 2 / 1 / 7 / 7 | 20 |
| `C2` | 2 | `noisy_q0.025` | X-U 71/100; X-O 65/100 | X-U 80/100; X-O 74/100 | 3 / 3 / 1 / 9 / 9 | 25 |
| `C2` | 4 | `clean` | X-U 100/100; X-O 100/100 | X-U 100/100; X-O 100/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C2` | 4 | `noisy_q0.01` | X-U 92/96; X-O 92/96 | X-U 95/96; X-O 95/96 | 1 / 1 / 0 / 3 / 3 | 8 |
| `C2` | 4 | `noisy_q0.025` | X-U 16/17; X-O 16/17 | X-U 16/17; X-O 16/17 | 1 / 1 / 1 / 0 / 0 | 3 |
| `C3` | 1 | `clean` | X-U 100/100 | X-U 100/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C3` | 1 | `noisy_q0.01` | X-U 100/100 | X-U 100/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C3` | 1 | `noisy_q0.025` | X-U 93/100 | X-U 93/100 | 1 / 0 / 2 / 0 / 0 | 3 |
| `C3` | 2 | `clean` | X-U 100/100 | X-U 100/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C3` | 2 | `noisy_q0.01` | X-U 100/100 | X-U 100/100 | 2 / 1 / 1 / 0 / 0 | 4 |
| `C3` | 2 | `noisy_q0.025` | X-U 100/100 | X-U 100/100 | 5 / 5 / 0 / 0 / 0 | 10 |
| `C3` | 4 | `clean` | X-U 100/100 | X-U 100/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C3` | 4 | `noisy_q0.01` | X-U 96/96 | X-U 96/96 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C3` | 4 | `noisy_q0.025` | X-U 17/17 | X-U 17/17 | 2 / 2 / 1 / 0 / 0 | 5 |
| `C4` | 1 | `clean` | X-U 76/100; X-dB 12/100 | X-U 76/100; X-dB 68/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C4` | 1 | `noisy_q0.01` | X-U 55/100; X-dB 12/100 | X-U 57/100; X-dB 43/100 | 0 / 0 / 0 / 2 / 0 | 2 |
| `C4` | 1 | `noisy_q0.025` | X-U 45/99; X-dB 17/99 | X-U 47/99; X-dB 48/99 | 0 / 0 / 0 / 2 / 0 | 2 |
| `C4` | 2 | `clean` | X-U 90/100; X-dB 39/100 | X-U 90/100; X-dB 43/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C4` | 2 | `noisy_q0.01` | X-U 67/99; X-dB 24/99 | X-U 69/99; X-dB 61/99 | 0 / 0 / 0 / 2 / 0 | 2 |
| `C4` | 2 | `noisy_q0.025` | X-U 70/99; X-dB 29/99 | X-U 71/99; X-dB 75/99 | 0 / 0 / 0 / 1 / 0 | 1 |
| `C4` | 4 | `clean` | X-U 43/100; X-dB 37/100 | X-U 43/100; X-dB 21/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C4` | 4 | `noisy_q0.01` | X-U 9/100; X-dB 10/100 | X-U 9/100; X-dB 9/100 | 0 / 0 / 0 / 0 / 0 | 0 |
| `C4` | 4 | `noisy_q0.025` | X-U 6/100; X-dB 2/100 | X-U 6/100; X-dB 2/100 | 0 / 0 / 0 / 0 / 0 | 0 |

`C4` `X-dB`, order 1 (before) and derived order (after). The last two columns count per-seed changes of `true_mechanism_recovered`.

| `k` | Regime | Recovered before | Recovered after | Regret before | Regret after | To `true` | To `false` |
| :--- | :--- | :--- | :--- | ---: | ---: | ---: | ---: |
| 1 | `clean` | 12/100 | 68/100 | 0.889 | 0.308 | 56 | 0 |
| 1 | `noisy_q0.01` | 12/100 | 43/100 | 0.821 | 0.530 | 31 | 0 |
| 1 | `noisy_q0.025` | 17/99 | 48/99 | 0.687 | 0.434 | 33 | 2 |
| 2 | `clean` | 39/100 | 43/100 | 1.222 | 1.116 | 7 | 3 |
| 2 | `noisy_q0.01` | 24/99 | 61/99 | 1.421 | 0.712 | 37 | 0 |
| 2 | `noisy_q0.025` | 29/99 | 75/99 | 1.219 | 0.415 | 46 | 0 |
| 4 | `clean` | 37/100 | 21/100 | 2.521 | 3.162 | 1 | 17 |
| 4 | `noisy_q0.01` | 10/100 | 9/100 | 3.410 | 3.444 | 7 | 8 |
| 4 | `noisy_q0.025` | 2/100 | 2/100 | 3.479 | 3.479 | 2 | 2 |

Binding counter totals over the census (`.totals.cliff`):

| Counter | Before | After |
| :--- | ---: | ---: |
| `candidate_list_truncated` | 243218 | 242428 |
| `eval_cap_exhausted` | 161785 | 120269 |
| `episode_envelope_exhausted` | 46648 | 42465 |
| `sprout_budget_exhausted` | 208504 | 162801 |
| `surgery_cap_exhausted` | 71 | 67 |
| `replay_budget_exhausted` | 0 | 0 |
| `candidate_undecidable` | 254459 | 256337 |
| `lag_deepening_steps` | 467897 | 469602 |
| `lag_horizon_bound` | 2 | 2 |
| `ring_period_bound` | 4 | 2 |
| `reserve_clipped_count` | 55133915 | 54442907 |
| `reserve_clipped_bits` | 47198727 | 46995417 |

## Phase 2 rerun: evidence lock trigger (DR #69.3)

Exploratory and non-gating. The `P-S(S-A)` twin now forks `X` at the trigger of `DR #69.2` (observed `y`); the clean-target streak rule stays as a label. The tables above are unchanged. F1, `X` censoring and `n_eligible` are read at the trigger lock. F4 keeps its earlier definition (signatures while the streak label holds), now with loop targets named in the signature.

Provenance: built at `fcc301d` (`cargo build --release --locked`); smoke `explore-m6 --mode feasibility --seed-offset 0 --banks 1 --seeds 20 --output <S>/m6_2c_smoke.json`; census `explore-m6 --mode feasibility --seed-offset 5000 --banks 5 --seeds 20 --output <S>/m6_2c_census.json`; horizon `T` = 2000; `t_20` = 98.8 s; census wall time 513.7 s; `blocked_max_nodes` = 0. `sha256sum`: smoke `d382de27ca4494c431d91bfe28874b25a0c77a9917cc93bd19b85cc53c054114`, census `70dcd20cd54e7921657c09ccc6bad798f3a67b77eb946d6c53f86b0bab0101bd`.

Decision rule on the 3600 Clean passive arm records (seeds `5_000..=5_099`):

- (a) Trigger later than the streak label: 0. Passes.
- (b) Trigger lock on a law with a frozen Clean passive roll-out error where the streak lock is exact or absent: 0. Passes.
- (c) Trigger earlier on an exact law: 75. Same tick: 3525. Accepted.

| Task | `k` | Regime | F1 | F2 mean / p95 | F3 per schedule | F3 any | X censored | Mean causal regret | F4 mean / max / passive |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `C1` | 1 | `clean` | 0.87 / 0.87 / 0.87 / 0.87 | 0.878 / 1.045 | X-U 95/100; X-O 95/100 | 0.95 | 0 | X-U 0.051; X-O 0.051 | 0.84 / 1 / 1.21 |
| `C1` | 1 | `noisy_q0.01` | 0.82 / 0.82 / 0.82 / 0.82 | 0.696 / 0.998 | X-U 99/100; X-O 99/100 | 0.99 | 0 | X-U 0.015; X-O 0.015 | 0.51 / 1 / 1.17 |
| `C1` | 1 | `noisy_q0.025` | 0.84 / 0.84 / 0.84 / 0.84 | 0.659 / 0.934 | X-U 96/100; X-O 96/100 | 0.96 | 0 | X-U 0.049; X-O 0.049 | 0.34 / 2 / 1.30 |
| `C1` | 2 | `clean` | 0.97 / 0.97 / 0.97 / 0.97 | 1.946 / 2.041 | X-U 100/100; X-O 100/100 | 1.00 | 0 | X-U 0.000; X-O 0.000 | 0.96 / 1 / 1.41 |
| `C1` | 2 | `noisy_q0.01` | 0.89 / 0.89 / 0.89 / 0.89 | 1.516 / 1.984 | X-U 99/100; X-O 99/100 | 0.99 | 0 | X-U 0.025; X-O 0.025 | 0.40 / 2 / 1.19 |
| `C1` | 2 | `noisy_q0.025` | 0.88 / 0.88 / 0.88 / 0.88 | 1.047 / 1.842 | X-U 99/100; X-O 99/100 | 0.99 | 0 | X-U 0.021; X-O 0.023 | 0.15 / 1 / 0.93 |
| `C1` | 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 4.001 / 4.014 | X-U 72/100; X-O 72/100 | 0.72 | 0 | X-U 1.096; X-O 1.096 | 1.01 / 2 / 1.28 |
| `C1` | 4 | `noisy_q0.01` | 0.79 / 0.79 / 0.79 / 0.79 | 2.399 / 3.909 | X-U 86/100; X-O 86/100 | 0.86 | 0 | X-U 0.545; X-O 0.545 | 0.34 / 2 / 0.84 |
| `C1` | 4 | `noisy_q0.025` | 0.48 / 0.48 / 0.48 / 0.48 | 0.645 / 3.573 | X-U 99/100; X-O 99/100 | 0.99 | 0 | X-U 0.066; X-O 0.066 | 0.01 / 1 / 0.03 |
| `C2` | 1 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 1.005 / 1.037 | X-U 96/100; X-O 96/100 | 0.96 | 0 | X-U 0.040; X-O 0.040 | 1.00 / 1 / 3.33 |
| `C2` | 1 | `noisy_q0.01` | 0.83 / 0.83 / 0.83 / 0.83 | 0.781 / 0.994 | X-U 74/100; X-O 75/100 | 0.75 | 0 | X-U 0.290; X-O 0.279 | 0.83 / 2 / 2.55 |
| `C2` | 1 | `noisy_q0.025` | 0.72 / 0.72 / 0.71 / 0.72 | 0.639 / 0.931 | X-U 82/100; X-O 80/100 | 0.83 | 0 | X-U 0.242; X-O 0.257 | 0.72 / 3 / 1.81 |
| `C2` | 2 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 2.008 / 2.049 | X-U 100/100; X-O 100/100 | 1.00 | 0 | X-U 0.000; X-O 0.000 | 2.00 / 3 / 2.00 |
| `C2` | 2 | `noisy_q0.01` | 0.73 / 0.73 / 0.73 / 0.73 | 1.396 / 1.956 | X-U 71/100; X-O 71/100 | 0.71 | 0 | X-U 0.603; X-O 0.603 | 1.05 / 3 / 1.94 |
| `C2` | 2 | `noisy_q0.025` | 0.70 / 0.70 / 0.70 / 0.70 | 1.256 / 1.814 | X-U 80/100; X-O 78/100 | 0.81 | 0 | X-U 0.494; X-O 0.519 | 1.08 / 3 / 1.52 |
| `C2` | 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 4.001 / 4.014 | X-U 100/100; X-O 100/100 | 1.00 | 0 | X-U 0.000; X-O 0.000 | 1.00 / 1 / 2.00 |
| `C2` | 4 | `noisy_q0.01` | 0.63 / 0.63 / 0.63 / 0.63 | 2.231 / 3.876 | X-U 99/100; X-O 99/100 | 0.99 | 0 | X-U 0.196; X-O 0.196 | 0.43 / 2 / 0.74 |
| `C2` | 4 | `noisy_q0.025` | 0.64 / 0.68 / 0.64 / 0.65 | 1.870 / 3.645 | X-U 99/100; X-O 99/100 | 0.99 | 0 | X-U 0.364; X-O 0.364 | 0.02 / 1 / 0.10 |
| `C3` | 1 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 0.000 / 0.000 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.00 / 1 / 3.33 |
| `C3` | 1 | `noisy_q0.01` | 0.83 / 0.83 / 0.83 / 0.83 | 0.159 / 0.961 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.29 / 4 / 2.55 |
| `C3` | 1 | `noisy_q0.025` | 0.72 / 0.72 / 0.71 / 0.72 | 0.233 / 0.888 | X-U 93/100 | 0.93 | 0 | X-U 0.058 | 1.37 / 3 / 1.81 |
| `C3` | 2 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 0.000 / 0.000 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 2.00 / 2 / 2.00 |
| `C3` | 2 | `noisy_q0.01` | 0.73 / 0.73 / 0.73 / 0.73 | 0.503 / 1.921 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 2.15 / 4 / 1.94 |
| `C3` | 2 | `noisy_q0.025` | 0.70 / 0.70 / 0.70 / 0.70 | 0.509 / 1.775 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 2.61 / 4 / 1.52 |
| `C3` | 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 0.000 / 0.000 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.00 / 1 / 2.00 |
| `C3` | 4 | `noisy_q0.01` | 0.63 / 0.63 / 0.63 / 0.63 | 1.625 / 3.857 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.96 / 3 / 0.74 |
| `C3` | 4 | `noisy_q0.025` | 0.64 / 0.68 / 0.64 / 0.65 | 1.835 / 3.650 | X-U 100/100 | 1.00 | 0 | X-U 0.000 | 1.98 / 2 / 0.10 |
| `C4` | 1 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 1.007 / 1.041 | X-U 76/100; X-dB 68/100 | 0.77 | 0 | X-U 0.239; X-dB 0.308 | 1.02 / 2 / 0.50 |
| `C4` | 1 | `noisy_q0.01` | 1.00 / 1.00 / 1.00 / 1.00 | 0.932 / 0.997 | X-U 54/100; X-dB 42/100 | 0.59 | 0 | X-U 0.433; X-dB 0.539 | 0.80 / 3 / 0.40 |
| `C4` | 1 | `noisy_q0.025` | 0.99 / 0.99 / 0.99 / 0.99 | 0.839 / 0.934 | X-U 32/99; X-dB 35/99 | 0.42 | 1 | X-U 0.569; X-dB 0.546 | 0.62 / 2 / 0.21 |
| `C4` | 2 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 2.007 / 2.037 | X-U 90/100; X-dB 43/100 | 0.90 | 0 | X-U 0.173; X-dB 1.116 | 0.99 / 2 / 0.18 |
| `C4` | 2 | `noisy_q0.01` | 0.99 / 0.99 / 0.99 / 0.99 | 1.882 / 1.980 | X-U 67/99; X-dB 56/99 | 0.71 | 1 | X-U 0.597; X-dB 0.811 | 0.81 / 2 / 0.14 |
| `C4` | 2 | `noisy_q0.025` | 0.99 / 0.99 / 0.99 / 0.99 | 1.722 / 1.867 | X-U 43/99; X-dB 44/99 | 0.47 | 1 | X-U 0.951; X-dB 0.961 | 0.55 / 2 / 0.06 |
| `C4` | 4 | `clean` | 1.00 / 1.00 / 1.00 / 1.00 | 4.001 / 4.017 | X-U 43/100; X-dB 21/100 | 0.44 | 0 | X-U 2.231; X-dB 3.162 | 0.51 / 1 / 0.02 |
| `C4` | 4 | `noisy_q0.01` | 1.00 / 1.00 / 1.00 / 1.00 | 3.790 / 3.906 | X-U 13/100; X-dB 8/100 | 0.15 | 0 | X-U 3.233; X-dB 3.455 | 0.17 / 2 / 0.01 |
| `C4` | 4 | `noisy_q0.025` | 1.00 / 1.00 / 1.00 / 1.00 | 3.548 / 3.682 | X-U 0/100; X-dB 0/100 | 0.00 | 0 | X-U 3.520; X-dB 3.533 | 0.00 / 0 / 0.00 |

Lock ticks per cell and passive arm, as `locked seeds:median tick`, trigger `vs` streak label. `E/S/L` counts arm records (three per seed) where the trigger locked earlier (or alone), at the same tick (or neither), or later. Counters are `lock_guard_short_buffer`/`lock_blocked_by_growth_guard`, summed over seeds, for the target port. `n_eligible / N` is the `DR #70.14` count.

| Task | `k` | Regime | `P-W` lock | `S-A` lock | `S-B` lock | E/S/L | `P-W` counters | `S-A` counters | `S-B` counters | `n_eligible / N` |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `C1` | 1 | `clean` | 100:128 vs 100:128 | 100:128 vs 100:128 | 100:128 vs 100:128 | 45 / 255 / 0 | 23/0 | 23/0 | 23/0 | 87 / 100 |
| `C1` | 1 | `noisy_q0.01` | 100:136 vs 100:128 | 100:136 vs 100:128 | 100:136 vs 100:128 | 108 / 132 / 60 | 485/0 | 434/0 | 434/0 | 82 / 100 |
| `C1` | 1 | `noisy_q0.025` | 100:151 vs 100:173 | 100:151 vs 100:173 | 100:151 vs 100:173 | 166 / 50 / 84 | 3492/29 | 2162/67 | 2162/67 | 84 / 100 |
| `C1` | 2 | `clean` | 100:128 vs 100:128 | 100:128 vs 100:128 | 100:128 vs 100:128 | 21 / 279 / 0 | 46/0 | 46/0 | 46/0 | 97 / 100 |
| `C1` | 2 | `noisy_q0.01` | 100:134 vs 100:151.5 | 100:134 vs 100:151.5 | 100:134 vs 100:151.5 | 155 / 82 / 63 | 1073/0 | 971/0 | 971/0 | 89 / 100 |
| `C1` | 2 | `noisy_q0.025` | 100:144 vs 100:249.5 | 100:144 vs 100:249.5 | 100:144 vs 100:249.5 | 222 / 24 / 54 | 3380/56 | 2742/56 | 2742/56 | 88 / 100 |
| `C1` | 4 | `clean` | 100:192 vs 100:192 | 100:192 vs 100:192 | 100:192 vs 100:192 | 0 / 300 / 0 | 21/0 | 21/0 | 21/0 | 100 / 100 |
| `C1` | 4 | `noisy_q0.01` | 100:321 vs 99:368 | 100:321 vs 96:362.5 | 100:321 vs 96:362.5 | 163 / 17 / 120 | 15277/124 | 14197/124 | 14197/124 | 79 / 100 |
| `C1` | 4 | `noisy_q0.025` | 100:528 vs 83:354 | 100:481.5 vs 82:350.5 | 100:481.5 vs 82:350.5 | 143 / 1 / 156 | 35845/312 | 28607/446 | 28607/446 | 48 / 100 |
| `C2` | 1 | `clean` | 100:129 vs 100:129 | 100:129 vs 100:129 | 100:129 vs 100:129 | 0 / 300 / 0 | 0/0 | 0/0 | 0/0 | 100 / 100 |
| `C2` | 1 | `noisy_q0.01` | 100:188.5 vs 100:129 | 100:188.5 vs 100:129 | 100:188.5 vs 100:129 | 9 / 141 / 150 | 4557/0 | 4557/0 | 4557/0 | 83 / 100 |
| `C2` | 1 | `noisy_q0.025` | 100:256 vs 100:190.5 | 100:256 vs 100:190.5 | 99:256 vs 100:190.5 | 47 / 43 / 210 | 17544/0 | 13566/0 | 14613/0 | 72 / 100 |
| `C2` | 2 | `clean` | 100:130 vs 100:130 | 100:130 vs 100:130 | 100:130 vs 100:130 | 0 / 300 / 0 | 0/0 | 0/0 | 0/0 | 100 / 100 |
| `C2` | 2 | `noisy_q0.01` | 100:211.5 vs 100:151.5 | 100:211.5 vs 100:151.5 | 100:211.5 vs 100:151.5 | 6 / 105 / 189 | 11032/0 | 11032/0 | 11032/0 | 73 / 100 |
| `C2` | 2 | `noisy_q0.025` | 100:550 vs 100:271 | 100:550 vs 100:271 | 100:550 vs 100:271 | 33 / 24 / 243 | 50756/149 | 50756/149 | 50756/149 | 70 / 100 |
| `C2` | 4 | `clean` | 100:193 vs 100:193 | 100:193 vs 100:193 | 100:193 vs 100:193 | 0 / 300 / 0 | 0/0 | 0/0 | 0/0 | 100 / 100 |
| `C2` | 4 | `noisy_q0.01` | 100:598 vs 96:442 | 100:598 vs 96:442 | 100:598 vs 91:428 | 105 / 15 / 180 | 38153/222 | 38153/222 | 38153/222 | 63 / 100 |
| `C2` | 4 | `noisy_q0.025` | 100:598 vs 17:1368 | 100:598 vs 17:1416 | 100:598 vs 9:697 | 291 / 0 / 9 | 40188/838 | 39575/1108 | 40188/838 | 68 / 100 |
| `C3` | 1 | `clean` | 100:129 vs 100:129 | 100:129 vs 100:129 | 100:129 vs 100:129 | 0 / 300 / 0 | 0/0 | 0/0 | 0/0 | - |
| `C3` | 1 | `noisy_q0.01` | 100:188.5 vs 100:129 | 100:188.5 vs 100:129 | 100:188.5 vs 100:129 | 9 / 141 / 150 | 4557/0 | 4557/0 | 4557/0 | - |
| `C3` | 1 | `noisy_q0.025` | 100:256 vs 100:190.5 | 100:256 vs 100:190.5 | 99:256 vs 100:190.5 | 47 / 43 / 210 | 17544/0 | 13566/0 | 14613/0 | - |
| `C3` | 2 | `clean` | 100:130 vs 100:130 | 100:130 vs 100:130 | 100:130 vs 100:130 | 0 / 300 / 0 | 0/0 | 0/0 | 0/0 | - |
| `C3` | 2 | `noisy_q0.01` | 100:211.5 vs 100:151.5 | 100:211.5 vs 100:151.5 | 100:211.5 vs 100:151.5 | 6 / 105 / 189 | 11032/0 | 11032/0 | 11032/0 | - |
| `C3` | 2 | `noisy_q0.025` | 100:550 vs 100:271 | 100:550 vs 100:271 | 100:550 vs 100:271 | 33 / 24 / 243 | 50756/149 | 50756/149 | 50756/149 | - |
| `C3` | 4 | `clean` | 100:193 vs 100:193 | 100:193 vs 100:193 | 100:193 vs 100:193 | 0 / 300 / 0 | 0/0 | 0/0 | 0/0 | - |
| `C3` | 4 | `noisy_q0.01` | 100:598 vs 96:442 | 100:598 vs 96:442 | 100:598 vs 91:428 | 105 / 15 / 180 | 38153/222 | 38153/222 | 38153/222 | - |
| `C3` | 4 | `noisy_q0.025` | 100:598 vs 17:1368 | 100:598 vs 17:1416 | 100:598 vs 9:697 | 291 / 0 / 9 | 40188/838 | 39575/1108 | 40188/838 | - |
| `C4` | 1 | `clean` | 100:130 vs 100:130 | 100:130 vs 100:130 | 100:130 vs 100:130 | 9 / 291 / 0 | 541/0 | 541/0 | 541/0 | - |
| `C4` | 1 | `noisy_q0.01` | 100:171.5 vs 100:168 | 100:171.5 vs 100:168 | 100:171.5 vs 100:168 | 6 / 270 / 24 | 2953/0 | 2953/0 | 2953/0 | - |
| `C4` | 1 | `noisy_q0.025` | 99:239 vs 99:223 | 99:239 vs 99:223 | 99:239 vs 99:223 | 9 / 183 / 108 | 10507/1554 | 10507/1554 | 10507/1554 | - |
| `C4` | 2 | `clean` | 100:130.5 vs 100:130.5 | 100:130.5 vs 100:130.5 | 100:130.5 vs 100:130.5 | 0 / 300 / 0 | 3762/0 | 3762/0 | 3762/0 | - |
| `C4` | 2 | `noisy_q0.01` | 99:213 vs 99:192 | 99:213 vs 99:192 | 99:213 vs 99:192 | 0 / 216 / 84 | 6961/1325 | 6961/1325 | 6961/1325 | - |
| `C4` | 2 | `noisy_q0.025` | 99:395 vs 99:291 | 99:395 vs 99:291 | 99:395 vs 99:291 | 3 / 102 / 195 | 24172/1258 | 24172/1258 | 24172/1258 | - |
| `C4` | 4 | `clean` | 100:195 vs 100:195 | 100:195 vs 100:195 | 100:195 vs 100:195 | 0 / 300 / 0 | 3847/0 | 3847/0 | 3847/0 | - |
| `C4` | 4 | `noisy_q0.01` | 100:607 vs 100:344 | 100:607 vs 100:344 | 100:607 vs 100:344 | 0 / 60 / 240 | 36054/0 | 36054/0 | 36054/0 | - |
| `C4` | 4 | `noisy_q0.025` | 100:832.5 vs 100:364 | 100:832.5 vs 100:364 | 100:832.5 vs 100:364 | 0 / 3 / 297 | 58304/0 | 58304/0 | 58304/0 | - |

Binding counter totals (`.totals.cliff`): `candidate_list_truncated` 262095, `eval_cap_exhausted` 118954, `episode_envelope_exhausted` 76393, `sprout_budget_exhausted` 195474, `surgery_cap_exhausted` 127, `replay_budget_exhausted` 0, `candidate_undecidable` 267368, `lag_deepening_steps` 476605, `lag_horizon_bound` 0, `ring_period_bound` 1, `reserve_clipped_count` 56509275.
