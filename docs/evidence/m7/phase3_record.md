# M7a Phase 3 Record: Replay Reserve Kept, Macro-Atomic Credit Postponed

Ruling: [DR #76](../../decision_records.md#dr-76). Contract: [plan §3.2](../../milestone_7_plan.md#32-macro-atomic-credit-phase-3) and `G7a.2`. Tables: [phase3_tables_837740b.md](phase3_tables_837740b.md).

**Result.** Phase 3 had two parts. **3a**, the replay reserve and the `G7a.2` report fields, is on `main` and verified. **3b**, macro-atomic credit, made `G4C.5` fail and was taken out. M7a does not claim it.

| Commit | Content | Verifier |
| :--- | :--- | :--- |
| `3a447f7` | 3a | Covered by the pass at `837740b`: `src`, `tests` and `Cargo.*` are identical |
| `bc6cb0d` | 3a and 3b; kept on the local branch `archive/m7a-p03b` | **`FAIL`**, `G4C.5` |
| `837740b` | Revert of 3b | **`PASS`** |

## Why 3b failed

- **Gate:** clean `T4:UnrelatedControl:k1` in `m4c` fell from 20 to 0 of 20 seeds; `G4C.5` as a whole from 399 to 380 of 400 cases.
- **Harm behind the gate:** given an unrelated library, port 1 is never learned. It makes about 59 errors per 512 ticks to the end; before, 0 from about tick 2560.
- **Mechanism, traced by Level 1 on seed 0:** a call earns one self-credit instead of five, so other new nodes earn about 7% more. A 46-node candidate on port 0 then pays back in 5093 ticks instead of 5463. The limit is 5376, so it is now accepted, and its long grace stops growth on every port.
- **The verifier's first guess, the replay reserve, was wrong.** A bisect on seed 0 passes at `3a447f7` and first fails at `d065b49`, the one-node ancestry commit.
- **Not a refutation of 3b.** `G7a.2` held with 3b in place (largest error 1.7e-13 bits). The cell looks like one deterministic case, not 20 independent ones. Only seed 0 was traced in full, and why a grace on port 0 stops port 1 is not known.
- **The revert does not remove the hazard.** The old rule refuses the same candidate by only 1.6%.

## The pass at `837740b`

Reference: the Phase 2 reports at `e6e8ac8`. Source digest `9ad7392aa96cf200fc0fc015b4f9c6b1`.

- **Tests:** `cargo test --locked` exit 0, 598 passed, 0 failed, 2 ignored; `golden_traces_are_bit_identical` is among those passed. Clippy and format pass.
- **`G7a.2`: pass.** The limit is 1e-11 bits per symbol; no value is missing or non-finite.

| Suite | Clean | Noisy |
| :--- | ---: | ---: |
| `m4b` | 1.02e-13 | 6.82e-14 |
| `m4c` | 3.09e-14 | 4.73e-14 |
| `m5` | 1.13e-13 | 1.71e-13 |
| `m6` | 6.55e-14 | 8.00e-14 |

- **`m2a`-`m5`:** all gates pass. `G4C.5` passes with 399 of 400, as in Phase 2. The only differences are 11 `m4c` cells and 2 `m5` cells of the conservation maximum, all rises, which the second ruling below allows.
- **`m6`, 20 seeds:** 0 gate or cell verdicts changed. `G6.3a`, `G6.3b` and `G6.4` fail before and after, as expected: 20 seeds lack the power. 56 paths differ: 9 cells of the conservation maximum, and 47 from six promotion units or totals over them.

**Bindings.** Only four `m6` counters moved; `m2a`-`m5` are unchanged and `sprout_blocked_max_nodes` is 0. Dispositions are due before `S4`.

| Counter (`m6`) | Phase 2 | New | From units (all `C1` `k4`, `S-B`, guided) |
| :--- | ---: | ---: | :--- |
| `consolidation_budget_exhausted` | 587 | 580 | clean seeds 8, 11, 12 (-2 each); 0.01 seed 9 (-1) |
| `action_query_budget_exhausted` | 306,983 | 306,971 | 0.01 seed 11 (-6); 0.025 seed 12 (-6) |
| `reserve_clipped_count` | 19,160,910 | 19,160,917 | 0.01 seed 11 (+20); 0.025 seed 12 (-13) |
| `gate_rejected_unpaid` | 4 | **5** | 0.01 seed 9 (+1) |

**Limits of this evidence**

- **3a did not reduce unpaid refusals.** The four in Phase 2 (`C1` `k2` Clean, `S-B`, seeds 8 and 11) are unchanged, and there is one new one. This per-unit reading is a Level 1 recount of the saved reports, not checked by a verifier. DR #70.24 left the cause open; it still is. An unpaid promotion is refused, which is the safe direction.
- No report field gives the reserve charge itself. All six changed units have stored counterexamples and promotion evaluations, which is necessary for a charge but does not prove one.
- `m4c` and `m5` have no separate source field. The rise there is attributed to the source episodes by the 3a diff and the absence of other differences, not measured.
- No speed was measured in Phase 3. No strict pass, holdout seed or confirmation seed was run.

**Suite hours:** 0.82 of 0.87 planned: 0.40 at `bc6cb0d` (`m5`, `m6`, `m4b`, `m4c` twice) and 0.42 at `837740b` (all 8 suites). Phases 2 and 3 together: 1.47 of 2.01. Not counted: `cargo test`, builds and the Level 1 traces.

## Before 3b returns

Owner: Level 2, before `M7b` is pre-registered.

1. Why does a grace on port 0 stop port 1? Level 2's guess, untested: a new shared `Split` carries it into port 1's cone.
2. Should an unrelated entry in paid, exact use have to retire? Decide by argument before any run, then test on fresh seeds.

## Raw files

In `scratchpad/m7/`, uncommitted. The JSON files contain timings, so a rerun gives other hashes.

| File | SHA-256 |
| :--- | :--- |
| `phase3c_tables_837740b.md` | `9cc67de27ae43eeba605be631510ca919ee2c9743ddd0e78e4f480dc17b263a9` |
| `verifier_pass_m7a_p03c.md` | `0be3b3afbdec2c38e5e827590b3fad64636bd54a2bf6db1e69f7293faca302db` |
| `cargo_test_837740b.log` | `f846534f1651ea4dbfa4a76aafe05ff6adb12798dc8e637f2a15dd949684ee2c` |
| `p03c_m5_837740b.json` | `6b01ecc8059c69dbf2ddbde89d3bba973c3d52fddb753360f1c38f5ed1773ec3` |
| `p03c_m6_837740b.json` | `08959161c7f729fa35957809ee511d35e2324333e0496136cbe8f86cafb247c8` |
| `p03c_837740b/m4b_dev20.json` | `5e5a152957f205e21f1653f0720d4054ebefd304c7885c3ce84bf7631ac694ee` |
| `p03c_837740b/m4c_dev20.json` | `ce6b511002af2ab3f5616d2246a15f92d5acf537741d66c8ec5eb8227c6e5cd8` |
| `verifier_fail_m7a_p03.md` | `3e6c19720bd995e294ccd5ffcdfc2c44afba3e8885277943fbfe1d95eced8765` |
| `phase3_tables_bc6cb0d.md` | `7f6c543d1cce1900d3689098163b3e4979bb4cbe21f5622cdbdd10185f8382ea` |
| `diag_p03_m4c_bc6cb0d.json` | `a96ae2e83eb35547d5d9531f64bf4d95b493608a11d092f77bee543ffde46696` |
| `p03_m5_bc6cb0d.json` | `b2355ce6f761897c7fc0c63135b878a1c0dc01b0e3d60daf14d6385a44af4b17` |
| `p03_m6_bc6cb0d.json` | `c790cd185bcb3b3a0a4f82228c51496a24a23019b23f83776911ce89ce5f0f57` |
| `triage_p03_fail/bisect_seed0.txt` | `ac4bb494131f9391eb9f7ce65c07692170d81c5d2e19be88d76d3915fa44240b` |
| `arkhe_p03c_837740b` | `a491d112f3806637b23036d504a4adf47d84bee0449ddded756bf0ecc5b48810` |

`triage_p03_fail/` holds the traces, the bisect and the instrumentation patches.

## Level 2 ruling on the failure (verbatim)

> # Level 2 ruling, M7a Phase 3 FAIL (G4C.5, bc6cb0d), 2026-12-26
>
> **Ruling: option 4. Take 3b out of M7a, keep 3a.** Nothing run; seed 0 traces checked. No gate, constant or golden trace changes.
>
> ## Why
> - **1 refused.** The gate found real harm: with an unrelated library, port 1 is never learned (about 59 errors per 512 ticks to the end; before, 0).
> - **2 refused.** Per-member ancestry pays a call for each inner node, against Charter v4 §2.3(1). Its only support is this cell, seed 0.
> - **3 refused.** It tunes a constant to one case.
> - **3b is postponed, not refuted.** `G7a.2` held: table maximum 1.7e-13 (the FAIL note's 1.1e-11 is a slip). 3b fails because it admits a 46-node candidate whose 5093-tick grace stops growth on all ports.
> - **The revert does not cure that hazard.** The old rule refuses the same candidate by only 1.6% (5463 against 5376).
>
> ## Next step: worker, then verifier
> A fresh Senior Scientist writes `scratchpad/m7/brief_m7a_p03c_worker.md`, then `brief_m7a_p03c_verifier.md`.
>
> **Worker:** branch `archive/m7a-p03b` at bc6cb0d; then one commit reverting `3a447f7..bc6cb0d`. `git diff 3a447f7 -- src tests Cargo.toml Cargo.lock` must be empty. No other edit.
>
> **Verifier, on merged main:**
> 1. Full `cargo test --locked`, clippy, fmt; golden traces bit-identical.
> 2. Fast `m2a`-`m5`: all gates pass, `G4C.5` as registered. 0 differences from the Phase 2 reports (e6e8ac8), apart from provenance, time and the fields 3a added.
> 3. `m6`, 20 seeds: 0 gate verdicts changed. List every difference; each must come from a unit where the replay reserve was charged.
> 4. `G7a.2` <= 1e-11; all bindings listed.
>
> Any other difference: back to Level 2. Drop timing that only measured 3b. No strict, holdout or confirmation seed.
>
> ## Record step, after the pass (Senior Scientist)
> - **`decision_records.md`:** add DR #76 (or next free number): this ruling in short, with a link to the evidence, copied to `docs/evidence/m7/`.
> - **Plan §1, item 2:** append "Postponed by DR #76; M7a does not claim it."
> - **Plan §3.2:** insert at the top "Postponed by DR #76. Only the replay price below is in M7a." Keep the rest.
> - **Plan §7, row 3, Work:** replace "Macro-atomic credit and the replay reserve" with "Replay reserve (macro-atomic credit postponed, DR #76)".
> - **DR #74, D2:** append "Not in use in M7a (DR #76); applies again if 3b returns."
> - **Execution document:** Phase 3 row and checkpoint.
> - **Charter:** not edited. DR #76 narrows the M7a row of §6.2; that part of `H11` stays open.
>
> ## Before 3b returns (owner: Level 2, before `M7b` pre-registration)
> 1. Why does a grace on port 0 stop port 1? My guess, untested: a new shared `Split` carries it into port 1's cone.
> 2. Should an unrelated entry in paid, exact use have to retire? Decide by argument before any run, then test on fresh seeds.
>
> **Phases 4 and 5:** if this cell flips again, return to Level 2; do not tune.
>
> **Tell the User:** this removes most of the Phase 3 scope they set; they may overrule. Stop after Phase 3 as ordered.

## Level 2 ruling on the three conservation keys (verbatim)

> # Level 2 ruling, M7a Phase 3c: three conservation keys, 2026-12-26
>
> **Allowed.** `g4c1_`, `g51_` and `g61_max_conservation_err` count as fields 3a added, for this comparison only. The keys are old, so my earlier wording did not cover them; this extends it.
>
> **Reason.** 3a (3a447f7) takes the same maximum over more episodes: source episodes in m4c and m5, the promotion twin in m6. That changes what is measured, not the learner, and matching Phase 2 would mean removing the `G7a.2` coverage we keep 3a for.
>
> Saved reports support this: all nine m6 rises at bc6cb0d equal the largest twin error of their cell exactly.
>
> ## Limits
> 1. **A wider maximum cannot fall.** In m4c and m5 each value must be >= Phase 2. A lower one is "any other difference": back to Level 2. (bc6cb0d has one such m4c cell, `T4:SpatialCA:k1:clean`, where 3b also changed other fields.)
> 2. **m6:** each value must equal exactly max(Phase 2 value, both twin fields over the cell's `promotion_records`). If not, section 3, item 3 of the brief applies.
> 3. **Every value** finite and <= 1e-11. Gate unchanged.
> 4. **Nothing else is exempt.** `g4b1_max_conservation_err` and all other m2a-m5 keys must match Phase 2.
>
> ## The verifier lists
> In the tables file, for each of the three keys and each cell that differs: suite, cell, Phase 2 value, new value, and whether limit 1 or 2 holds. m4c repeats its values under `gates` and `task_summaries`; list both paths. In the message: number of changed cells and maximum per suite, and the count of all other differences, which must be 0 in m2a-m5.
>
> These are measured errors, not limit counters: do not put them in the bindings list.
>
> **Not shown:** m4c and m5 have no separate source field, so a rise there is attributed to the source episodes by the 3a diff and the absence of other differences, not measured directly.
>
> The HOLD in `brief_m7a_p03c_verifier.md` is lifted with these limits.

## Level 1 analysis of the failure (verbatim)

> # Level 1 ruling on the M7a Phase 3 FAIL (G4C.5, bc6cb0d): escalate to Level 2
>
> **Verdict:** a real change caused by the Phase 3b credit rule. The code does what plan 3.2 says; I found no coding error. The replay reserve (3a447f7) is not the cause. No worker brief: every remedy changes plan 3.2 or a gate.
>
> ## Evidence (task `T4:UnrelatedControl:k1:clean`, Arm B; dev seeds 0 and 1 give the same result)
> - **Bisect, seed 0:** 3a447f7, 6bf8243 and 5da6244 retire the entry; d065b49 and all later commits do not.
> - **Switches at bc6cb0d:** only the one-node ancestry (`CallLayout`, `sensitivity_ancestry.rs`) matters. Off: the entry retires again. Shared excision verdict off, or equal debts off: still fails.
> - **Mechanism, tick 255, port 0, 46-node candidate holding one call:** a call now earns one self-credit, not five. Shares are normalised, so the other new nodes earn about 7% more. The slowest is a plain `Delay` outside the call. Its payback time falls from 5463 to 5093 ticks; the limit is 5376 (`compute_debt_amortization_juvenile_ticks`, `growth/replay.rs`). Before: refused by 1.6%. Now: accepted.
> - **Effect:** the call is in live use to the end, so its entry cannot retire.
> - **Budget count:** per seed, Arm B 5 -> 13 and Arm C 5 -> 5, so 20 x 10 = 200 -> 20 x 18 = 360.
>
> ## Not only a gate artefact
> - Port 0 becomes exact, sooner than before. The target port stays exact.
> - Port 1 is never learned: about 59 errors per 512 ticks to the end (before: 0 from about tick 2560). The 5093-tick grace keeps every port's cone immature, so growth stops.
> - Consolidation spends 3.0M of the 5.59M evaluations by tick 1536 and promotes nothing.
> - Arm B total at horizon 512: 1095 -> 1227 bits (at 128 it is lower: 1090 -> 924).
>
> **Limits of the evidence:** the 20 seeds look like one deterministic case, not 20 independent ones. Old and new sit close to one threshold. Mechanism traced on seed 0 only; other tasks not traced. Elsewhere G4C.3 successes rose 185 -> 194.
>
> ## Options for Level 2
> 1. **Keep the rule, amend G4C.5** (retire only entries without a live call). A gate change after the result, and it hides the harm above.
> 2. **Keep one energy, debt and excision verdict per call; return to per-member ancestry.** Passes this task on seed 0. Amends plan 3.2 and conflicts with skipping member rows (DR #74 D2). Not run on other tasks.
> 3. **Change the grace limit or the consolidation budget.** Tunes a constant to one case; a budget change alone would not retire a call in use. Not recommended.
> 4. **Drop 3b, keep 3a.** Safe for the gates; gives up macro-atomic credit in M7a.
>
> My lean: 4, unless Level 2 can justify 2 on grounds other than this cell.
>
> **Until ruled:** main stays at bc6cb0d, unverified. m2a-m4a checks and the paired timing are still due. No Phase 4.
>
> Files: `scratchpad/m7/triage_p03_fail/` (traces, bisect, instrumentation patches). `src/` is untouched.
