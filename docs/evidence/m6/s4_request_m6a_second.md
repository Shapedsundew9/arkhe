# Second `M6a` `S4` request to Level 2, 2026-12-26

**Asked:** `S4` for `M6a` (`C1`-`C3`, `G6.1`-`G6.4`), three dispositions (section 3) and the order of `M6b` and M7 (section 4). The [first request](s4_request_m6a.md) was refused in
[DR #72](../../decision_records.md#dr-72); that ruling accepted the holdout evidence and set eight items. This request covers those items only.
Figures, digests and limits: [attainment summary](phase7_holdout_attainment.md) ("the summary"). Files without a path are in `scratchpad/m6/` (not committed).

**Outcome, added 2026-12-26:** `S4` approved for `M6a` only, with conditions R1-R6: [DR #73](../../decision_records.md#dr-73), which also corrects the wording of section 3. The rest is as sent, except the note at the gap in section 1.

## 1. The eight items

| Item | State | Evidence |
| :--- | :--- | :--- |
| 1. Compiler pin and check | Done | `f61d357`; `handback_m6-gate-pin-verify.md` |
| 2. Clippy and format on the pin | Done | `12c4d61`; `handback_m6-gate-lint-verify.md` |
| 3. `explore-m6` deleted, `5_000..=5_199` retired | Done | `8d6da57` |
| 4. `m6` in the retained baselines | Done | `f67f27a` |
| 5. Full `cargo test` and strict pass on the closeout commit `f67f27a` | Passed | Strict pass: [`retained_baselines_closeout.json`](retained_baselines_closeout.json), 8 suites, golden traces, 0 excluded. Full `cargo test`: see the gap below |
| 6. Same outcomes as before closeout | 8100 compared, 0 differences | `compare_m6_closeout.py`, rerun by Level 1 on the saved files |
| 7. Dispositions | Complete, except the three counters of section 3 | [Execution §2.1](../../milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4); holdout counts by task and arm: summary, section 4 |
| 8. Witness, summary, records | Witness: verifier PASS. Summary: written; the check of its figures comes before this ruling. Records: section 5 | Summary, sections 2 and 5 |

- **Code since `f67f27a`:** none. `07e97f4` adds the closeout JSON. The merge `f433122` changes instructions, one reporting script and its tests; the User authorized both despite the freeze.
  Under the merged [gate rule](../../instructions/roles/senior-scientist.md#1-phase-brief-authoring--60k-target-per-phase-start) the strict pass still counts.
- **Gap:** the verifier reports for items 3 and 4, the full `cargo test`, the closeout pass and the witness run are not on file in `scratchpad/m6/`. Their results are as reported by the User and the
  Coordinator. For the strict pass and the witness run, Level 1 read the saved JSON files, which agree. For `cargo test` no log or report was found.
  **Closed 2026-12-26, after this request was sent:** the `cargo test` log and the verifier reports are now in `scratchpad/m6/` and support the results above. The log's name, digest and counts are in
  [DR #73](../../decision_records.md#dr-73).
- **Sign-off evidence:** both JSON paths, the per-task tables and the tails result are in the summary, sections 2 and 3; every tail value is in `s4_holdout_tables.txt`.
  Provenance: holdout `3f31dac`, closeout `f67f27a`, both `git_dirty: false`. All consumed ranges are closed.

## 2. Counters with a disposition

All 48 `(suite, counter)` pairs of the closeout JSON have one, and so do all 13 counters that the holdout report lists. Pointers by group are in execution §2.1. The 34 pairs of `m2a`-`m5` have the
same totals as in the [M5 closeout](../m5/retained_baselines_closeout.json). The `lag_horizon_bound` row now reads `C1`, as DR #72 (answer 4) ordered.

## 3. Counters without a disposition: ruling asked

`bindings_requiring_disposition` does not list these three, so neither earlier request named them. They are nonzero in every `verify-m6` run. The first two have a disposition for the census only (71.13).

| Counter | Holdout | Confirmation | `5_200..=5_299` | `5_300..=5_399` | Proposed |
| :--- | ---: | ---: | ---: | ---: | :--- |
| `lock_guard_short_buffer` | 3,217,178 | 3,329,809 | 3,286,071 | 3,225,286 | **(a)** |
| `lock_blocked_by_growth_guard` | 36,513 | 35,735 | 42,927 | 36,089 | **(a)** |
| `counterexample_rejections` | 26,326 | 26,742 | 26,777 | 28,250 | **(a)**, an observation |

- **The two guards:** part of the derived lock law (69.2). They only withhold a lock, in every arm, passive ones included. Limit kept, no learner change; same ground as 71.13. This protects against wrongful
  probes but can cost power, so do not call them safe. In holdout arm `I`, `lock_guard_short_buffer` is nonzero in 982 of 2303 solved and 333 of 397 unsolved units, and
  `lock_blocked_by_growth_guard` in 58 of 2303 and 24 of 397: an association, not a cause. No paired relaxation was run in M6.
- **`counterexample_rejections`:** counts edits refused by the exclusion law (69.6), only in `I` and `I-Rand`. It is not a cap. Holdout by task: `C1` 13,114, `C2` 13,178, `C3` 34.
- **Follow-up, proposed for M7, not a condition:** add the two guards to the list that `verify-m6` prints. It changes code, so it comes after sign-off.

## 4. `M6b` is open; proposed order

`M6b` (`C4`, `G6.5`) is **open and not started**. It needs its own plan and fresh banks (71.11). `M6a` claims nothing on active queries (`H10` item 4).

**Proposed: M7a first, then `M6b`, before M8.** Level 1 view, not a finding:

- **For:** M7a replaces `max_ring_period` and measures scaling, and it holds the open questions on planner cost and on the lag trigger. All three touch `C4`. In the census, guided queries showed no advantage on
  `C4` (`I` recovered less often than `I-Rand` in 6 of 9 cells), so a confirmatory plan now has little to rest on. M8 is the first milestone that uses queries for exploration.
- **Against:** the active-query claim of `H10` stays untested for longer, and M7a changes the learner, so the stored `C4` data would no longer describe it.
- **Alternative:** `M6b` first, on the present learner. This request starts neither.

## 5. Records

**Done with this request:** execution §2.1, §4 row 7 and §6; plan §6; [research record §9](../../research_record.md#9-m6a-interventional-falsification-h10-on-c1-c3).

**To apply only after approval,** because they state that `M6a` is closed:

1. DR entry for this ruling, with the dispositions of section 3 and the order of `M6b` and M7.
2. [Milestone invariants](../../milestone_invariants.md): an `M6a` entry in the retained list; `M6b` stays on the horizon.
3. [Charter v3 §7](../../foundational_research_charter_v3.md#7-milestones) and its status line: "`M6a` closed, `M6b` open", not "`M0`-`M6` complete".
4. The status lines of the summary, plan §6 and research record §9.
5. Commit the witness as `docs/evidence/m6/reusable_axiom_m6_causal_witness.json`, unchanged. DR #72 allows this file. Until then the only copy is in `scratchpad/m6/`.

## 6. Not claimed

The limits of the summary, section 1, apply to every result here. No cause is named for any counter. Level 1 ran no test, baseline or seed for this request; it only read saved files.
