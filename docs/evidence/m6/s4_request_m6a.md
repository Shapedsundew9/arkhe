# `M6a` `S4` request to Level 2 (draft), 2026-12-25

**Asked:** rulings on the `M6a` holdout evidence (`C1`-`C3`, `G6.1`-`G6.4`) and on the open questions in section 5. **`S4` cannot be granted on this draft alone:** section 6 lists what is still owed. This request authorizes nothing.

Files named without a path are in `scratchpad/m6/` (not committed). Governing ruling: `chief_verify_m6_holdout_ruling.md` ("the holdout ruling").

## 1. Result

**The one holdout run on `60_400..=60_499` passed.** Verifier J: PASS, pass tests A, B and D hold, no failing cell. Run at `3f31dac`, clean tree, `rustc 1.100.1`, exit 0. The bank is spent and sealed: `b5472c0` is on `main`.

| Item | Result | File, SHA-256 |
| :--- | :--- | :--- |
| Audit A | PASS on seal, run brief, environment | `handback_m6-holdout-seal-audit.md`, `069c72e79d1f35e111103ecd215b4b802a5c8542a2fe667caa5597e6330eb84e` |
| Run R | Started and ended, exit 0, 2044 s | `handback_m6-holdout-run.md`, `4eb97bf6c3cdc9e1b1c54914f4f48214819f60956ab5c25f73ad186b2b3b4917` |
| Judge J | PASS | `handback_m6-holdout-judge.md`, `cbca40edba4c89f5677b23e87c59368893a5f3c22db3f0ae735e959441901aec` |
| Full JSON, 77,072,187 B | `passed: true`, 0 blocked sprouts | `verify_m6_holdout_s60400.json`, `285ca3b9a9bd3adffac3d6241c31ae327503d59eedd22590534bd89350d2fd45` |
| Binding trace | - | `verify_m6_holdout_s60400.jsonl`, `b3e42aef81fdc21c58e187e168405a60b089d31f3bab870f0178931b7356da8c` |
| Per-task tables and every `tail_metrics` value, copied from the JSON by Level 1 | - | `s4_holdout_tables.txt`, `6fbd22cf3aec2d3ca49eada558b61460b4ae95974403d0e1b99b995f3f7944c2` |
| Strict baselines at `283ac86`, **before the seal** | `passed: true`, golden traces pass, 0 excluded | `retained_strict_283ac86.json`, `e12b7a4f1caf562557a83bb392340cafbc98929057345d49b69e0027f27df077` |

`inspect_verify_json.py --tails` on both JSON files, rerun by Level 1: holdout `ALL_FINITE`, 99 cells, 804 values, 0 missing keys; baselines 7 of 7 suites pass.

**Per-task rates** (FWER alpha 0.005 per task; every row passed)

| Gate | Stratum, target | Task | Rate |
| :--- | :--- | :--- | ---: |
| `G6.3a` | Clean, 0.95 | `C2` `k1` | 100/100 |
| `G6.3a` | Clean, 0.95 | `C2` `k2` | 100/100 |
| `G6.4` | Clean, 0.95 | `C3` `k1` | 100/100 |
| `G6.4` | Clean, 0.95 | `C3` `k2` | 100/100 |
| `G6.4` | Noisy, 0.85 | `C3` `k1` 0.025 | 77/77 |
| `G6.4` | Noisy, 0.85 | `C3` `k2` 0.01 | **67/68** |

`G6.3a` has no Noisy rate stratum. The per-seed Clean conjunction is true for both gates. The four Clean rows carry limit 2 below.

## 2. Limits, to state with every result

1. **71.24 and 71.19**, as J states them: "71.18 and 71.19 stand. The Clean refutation rate rests on C2 alone (C1 k1 Clean refuted 0.726 of eligible seeds, not gated; development-era figure). Under noise G6.3a gates one cell, C2 k1 0.01, on causal superiority only; no refutation rate under noise is claimed. G6.3b shows faster refutation, not fewer interventions (development evidence: C2 k1 Clean guided used more action ticks than random in 84/100). G6.4 rates are n/n and do not show 99% power; "holds under noise" only naming C3 k1 0.025 and k2 0.01. G6.2 and G6.2b are not claimed as passed; no H10 claim under noise." Corrections: section 3.
2. **Repeated outcomes:** in `C2` and `C3` Clean, `k1` and `k2`, arm `I` gave one outcome in all 200 development seeds, and the same one in all 100 holdout seeds (check E). 100/100 there is one outcome repeated, not 100 independent cases. No printed bound or p-value of these cells is evidence of a rate. In both `C3` Clean cells the comparator `P-S(S-A)` also gives one outcome.
3. "**Condition 5:** three gated verdicts read `X`: `G6.1` and `G6.2a` for exact integrity checks, `G6.3a` for one value that must be present and has no bound. None compares `I` with `X`. The gap to `X` is confounded by masking and supports no claim."
4. **`G6.2b`** is report only: 4 of 18 cells exercised (`C1` `k2` 0.01 and 0.025, `C1` `k4` Clean and 0.01), 0 exclusions. The other 14 are "not exercised", not passes.

## 3. Corrections to J's statement 1, found by Level 1

They change no gate verdict. All values are from the saved JSON files; no verifier has checked this section.

- **"G6.4 rates are n/n" is not true of the holdout.** `C3` `k2` 0.01 is 67/68. The gate passes, and "does not show 99% power" still holds. The two development runs and the confirmation were n/n.
- **0.726 is the confirmation value**, not a development one. For `C1` `k1` Clean, by run: development 0.692 and 0.776, confirmation 0.726, holdout **0.663**. Not gated.
- **84/100 is the count in the confirmation and in the first development range** (`5_200..=5_299`, rerun). The second gives 88, the holdout **87**. The limit stands on the holdout itself.

## 4. Archive files (ruling, section 1.4)

Prepared by `make_holdout_archive.py` and committed on `main`, commit `c3c93c0ed4ee5221832c2cb8b5230f3d9baf54a7`, in `docs/evidence/m6/`. The same content is on branch `m6-holdout-archive`, commit `6e7c252f25619757d85ad04ce760d3760263ba52`.

| File | Bytes | SHA-256 |
| :--- | ---: | :--- |
| `verify_m6_holdout_60400_60499.json` | 551,555 | `048f48ca3a4826c1341e43d25a7471cac1ed7527494e0f8c46e607bd6917e56f` |
| `verify_m6_holdout_60400_60499_outcomes.json` | 1,272,331 | `def4ee37f7af29244a72ece985fcaca432708813d86bfbb4e4704951eb3adde3` |

- The first is the full JSON without `records` (2700 entries), `active_records` (2700) and `promotion_records` (1800). Every other field is unchanged in value; only the whitespace differs.
- The second has one entry per seed for the 11 gated cells and the arms `I`, `I-Rand` and `P-S(S-A)`, with the fields of check E. Its distinct-outcome counts equal all 11 lines of J's check E.
- Each commit holds these two files and nothing else. The parent is `b4c31a0` on `main` and `888c68a` on the branch. The SHA-256 of both committed files equals the table.

## 5. Open questions for Level 2

1. **Which limits does J's statement 1 cover?** It is headed "Limits (71.24, 71.19)" but says "71.18 and 71.19 stand". The run brief and the holdout ruling, section 4, name 71.19 and 71.24. For reference, the text of 71.24 itself says "State with every result: 71.18 and 71.19 stand". Is J's wording accepted as the statement of the limits of 71.24 and 71.19, or must it be restated? Level 1 does not decide this.
2. **Are the corrections of section 3 accepted**, and must a verifier check them? 71.18 also says "All rates are n/n"; what wording replaces it for the holdout?
3. **Can `M6a` get its own `S4` while `M6b` (`C4`, `G6.5`) is open?** `M6b` is not started and needs its own plan and banks (71.11).
4. **Holdout binding counts:** do the dispositions of 71.24 cover them? All 13 nonzero counters already have a row in [execution §2.1](../../milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4), disposition (a). None is new.

   | Counter | Holdout | Confirmation |
   | :--- | ---: | ---: |
   | `action_query_budget_exhausted` | 1,667,700 | 1,621,635 |
   | `candidate_list_truncated` | 481,497 | 481,106 |
   | `candidate_undecidable` | 488,813 | 499,316 |
   | `consolidation_budget_exhausted` | 3,146 | 3,016 |
   | `episode_envelope_exhausted` | 91,435 | 88,979 |
   | `eval_cap_exhausted` | 186,249 | 201,266 |
   | `gate_rejected_unpaid` | 43 | 35 |
   | `lag_deepening_steps` | 775,324 | 793,505 |
   | `lag_horizon_bound` | 2 | 0 |
   | `refutation_cones_lost` | 1,433 | 1,415 |
   | `reserve_clipped_count` | 97,230,711 | 97,700,516 |
   | `sprout_budget_exhausted` | 277,889 | 290,441 |
   | `surgery_cap_exhausted` | 205 | 196 |

   The 2 `lag_horizon_bound` events are not attributed here. The confirmation also had `promotion_apply_budget_rejected` 2; the holdout has none.
5. **Witness run:** which development range and command? The readiness ruling has this request ask for it. The witness is labelled "development seeds, not holdout evidence". Level 1 proposes `5_200..=5_299`, with `--witness-out`; it is not authorized.
6. **Compiler record** (asked for by the holdout ruling, section 5). Level 1 proposes: set `channel` in `rust-toolchain.toml` to an exact version instead of `stable`, and have `check_retained_baselines.py` fail when a suite's `rustc_version` differs from it. Which version: `1.100.1`, which every pass used, or `1.101.0`, which needs a new strict pass? The change touches `rust-toolchain.toml` and `scripts/`, so it needs a ruling and a lifted freeze.

**For the User, not Level 2:** may `main` take one commit with exactly the two archive files, as an exception to the Markdown-only freeze? The archive ruling recommends yes. Until there is an answer, they go on `m6-holdout-archive` only.

## 6. Owed before `S4`

- **Strict baselines and full `cargo test` after the seal.** `b5472c0` changed `src/stats.rs`, `src/stats_tests.rs`, `src/verify_m6/mod.rs` and tests, so the source digest is no longer that of the pass at `283ac86`. The audit ran focused tests on the seal, not this gate.
- **Strict clippy** on `stable` (`1.101.0`) fails on one lint, at `src/verify_m6/gates.rs:194`, older than the seal. It needs its own commit before the strict pass, and the freeze lifted for it.
- **Phase 7 closeout** ([execution §4](../../milestone_6_execution.md#4-phase-by-phase-deliverables-runnable-tooling--executable-allowlists), row 7): delete `explore-m6` and retire `5_000..=5_199`; add `m6` to the retained baselines; the closeout baseline JSON; holdout counts in §2.1; the attainment summary; the updates to the plan and the other records.

## 7. Not claimed

No cause is named for the repeated outcome, for the seed not preserved in `C3` `k2` 0.01, or for any counter. `G6.2` and `G6.2b` are not called passed. No claim of H10 under noise. This pass is not `S4`. Level 1 ran no test, seed range or `verify-*` command for this request.
