# M7a Phase 4 Record: Event-Driven Search

Ruling: [DR #77](../../decision_records.md#dr-77). Contract: [plan §3.3](../../milestone_7_plan.md#33-event-driven-diagnostics-phase-4), [DR #74](../../decision_records.md#dr-74) D4 and [DR #75](../../decision_records.md#dr-75) item 3. Tables: [phase4_tables_1104275.md](phase4_tables_1104275.md).

**Result.** `G7a.3` passes, and every gate that passed before still passes with event-driven search on. **Level 2 nevertheless ruled it off by default for the rest of M7a.** At `1104275` it is still on; the first Phase 5 commit switches it off. **It has not been shown to save time: `m5` became slower.** `m6` became faster, but because of a cheaper guard, not because of event-driven search. The feature also changed the compute caps of other arms, which spoiled some comparisons in `m6` and probably one in `m4c`.

## What was checked, and by whom

| Pass | Verdict | Meaning |
| :--- | :--- | :--- |
| 1. Tests, suites, timing, `G7a.3` | `PASS`, two code reads left open | All gate verdicts below come from this pass |
| 2. Code reads | **`FAIL`** on check 1.5 | The switch can change the budget of a port that is not suspended. Ruled in DR #77 |
| 3. Tables and pairing | **`FAIL`** on `m4b` pairing | Copied arms were counted twice in Level 1's sums. Corrected here |

- Passes 2 and 3 ran out of context. **No verifier has checked** the caps, the tick budgets, macros in `m6`, the one-port claim for `G7a.3`, the flips or the `m4b` consolidation line. They are marked † below: Level 1 readings and recounts. The flips and the `m4b` line were recounted twice, with separate scripts.
- No gate verdict rests on a † item. Because the switch goes off, these checks do not hold Phase 5; they are due before it can be on again.

## Gates and tests

Base `837740b`, 20 seeds per suite unless stated. Source digest `6b66db8286a89cdd4f3594c8dc4232b2`.

- **Tests:** `cargo test --locked`, clippy and format pass. The golden traces pass and their fixtures are unchanged, so nothing was re-blessed.
- **`G7a.1` (identity)** is a Phase 2 gate; with the switch on, results may differ. With it **off**, `m4b`, `m4c` and `m6` show 0 differences from `837740b`, and the `m6` binding trace is identical. The other suites were not run with it off at 20 seeds.
- **`G7a.2`: pass.** Largest error 1.7e-13 bits, limit 1e-11.

| Suite | Clean | Noisy |
| :--- | ---: | ---: |
| `m4b` | 1.0e-13 | 6.8e-14 |
| `m4c` | 3.1e-14 | 4.7e-14 |
| `m5` | 1.1e-13 | 1.7e-13 |
| `m6` | 6.5e-14 | 8.0e-14 |

- **Suites, switch on:** `m2a`-`m5` pass all gates. In `m6` all 99 cell verdicts are unchanged; `G6.3a`, `G6.3b` and `G6.4` fail before and after. `G4C.5` for clean `T4:UnrelatedControl:k1` holds in 20 of 20 seeds. `excluded_cases` and `sprout_blocked_max_nodes` are 0.
- **Differing report values:** `m2a`, `m2b`, `m3` 0; `m4a` 7; `m4b` 425; `m4c` 966; `m5` 442; `m6` 2,425.

## `G7a.3`: pass

Seeds 6100-6199, both strata, 18 of 18 cells, 0 failing seeds, 0 missed wakes.

| | Clean | Noisy |
| :--- | ---: | ---: |
| Pairs whose loss differs, of 1,800 | 0 | 13 (4 worse, by at most 0.0127; margin 0.05) |
| Suspended when the stream changed, of 900 | 777 | **46** |
| Wake delay in ticks, median / p95 / max | 1 / 3 / 5 | 2 / 4 / 7 |
| Failing seeds a cell could have had and still pass† | 1-3 | 4-6 |

- **Noisy evidence is thin:** noisy ports are rarely suspended, and `p3:k4` with a change had none suspended at the change.
- **It covers learners with one port only†** (`harness/m7_census/paired.rs:106`), so it cannot show effects between ports.

## Speed

One seed, 3 alternating pairs each. Ratio = old time / new time, so **below 1 is slower**. Old is `837740b`.

| Comparison | Wall, median (range) | CPU, median (range) |
| :--- | :--- | :--- |
| `m5`, switch on | **0.617** (0.586-0.649) | **0.761** (0.758-0.777) |
| `m6`, switch on | 1.972 (1.937-2.057) | 1.810 (1.706-1.816) |
| `m6`, switch off | 3.012 (2.960-3.013) | 1.928 (1.917-1.935) |

- **`m5` is slower in all three pairs.** Pair 2, the median: 79.8 s to 129.3 s wall, 516 to 680 CPU s.
- **The `m6` gain comes from the cheaper guard:** `m6` is faster with the switch off than on.
- **Event-driven search costs time** in two of the three suites where on and off can be compared (20 seeds, one run each, not paired):

| Suite | Off, CPU s | On, CPU s |
| :--- | ---: | ---: |
| `m4b` | 528 | 516 |
| `m4c` | 1,222 | **3,080** |
| `m6` | 2,230 | 2,410 |

- `m5` has no on/off comparison, so how much of its slowdown is due to the switch is not measured.
- **2c stays.** In `m6` it used less CPU in 3 of 3 pairs (104.2 against 112.3 s, 106.4 against 112.8, 105.6 against 112.2) with equal reports. Wall time shows no gain.
- With the switch on, `m4c`'s projected run exceeds its 30-minute limit: 788 s to 2,019 s for 200 seeds, and `within_30_min_gate` is false.
- The cause of the extra time is unknown. The load average was 4.5-10 before the pairs.

## Flips: a defect in the comparison†

Arms are capped at the node evaluations a reference arm used. The reference now searches less, so other arms lose compute even where nothing was suspended in them.

| `m6` run | Used before | New cap | Effect |
| :--- | ---: | ---: | :--- |
| `C1/k4/clean` seed 4, `X-U` and `X-O` | 6,486,939 | 5,809,985 | mechanism lost, loss 0.013 to 4.07 |
| `C1/k4/clean` seed 19, `X-U` and `X-O` | 13,506,283 | 12,776,499 | mechanism lost, loss 0.013 to 3.92 |
| `C1/k1/clean` seed 13, `I` | 596,722 | 557,900 | sensitivity to `A` lost; passive loss 0.019 to 0.737, causal 0.987 to 0.737 |

- These five are the only changes of loss or flags in the census records. The promotion runs of seed 13 show the same change in `I`. Of 104 arm-runs that had used more than their new cap, 99 kept their outcome.
- The cap as the cause is inferred: no run was made with the old caps.
- **This is a defect in the evaluation, not an expected result.** The `C1/k4` flips flatter `I`. In `m6`, no gate reads them.
- **`G6.3a`, `C1/k1/clean`:** seed 13 raises `I`'s passive losses against the twin from 3 to 4 of 20. That is a real loss for `I`. The gated bound rose from 0.269 to 0.328 only because `I` changed; it is not an improvement. The cell passes before and after.
- **`m4b`, `SP:MV_Lfsr:k1:clean`:** consolidation now runs out of budget in **20 of 20 seeds, before in 0**. The gate passes. The printed binding list calls this counter "missing", so it does not show there.

**A gated cell in `m4c` was affected too†** (found by Level 2). `G4C.3`, `T4:SpatialCA:k2:clean`, 20 seeds:

| | Switch off | Switch on |
| :--- | ---: | ---: |
| Arm B (unrelated library) locked at the end | 20 of 20 | **0 of 20** |
| Median lead of C over B, ticks | 504 | **7,935** |
| Seeds where C beats both A and B | 20 | 20 |

- Arm A had 100 suspensions in this cell, B none, and B is capped by what A used. The cap is the likely cause, not isolated by a run.
- The verdict is unchanged, but the lead over B is inflated about 16 times. Do not quote it. In the same task, the largest lock delay under `G4C.5` rose from 256 to 7,687 ticks and the median break-even family size under `G4C.1` from 15 to 290,021; both gates still pass.
- Level 1 confirmed the medians, the suspensions and the verdict in the saved reports. The lock counts are Level 2's reading.

## Ports that are not suspended (check 1.5)

If no port of a learner is suspended, the switch changes nothing in it, apart from caps set by other arms. A suspended port, however, can change the budgets of its siblings: the macro cap (`wake.rs:826`) and Stage 3 replay share (`wake.rs:1242`) can grow, the Pass 1 replay share (`growth_bridge.rs:557`) can shrink, and all ports share one evaluation envelope. DR #74 D4 does not say who gets the compute saved. The macro cap is live in `m4c` and `m5`†; its effect was not measured.

**Ruled in DR #77:** the three places must agree, and a paired test with several ports must pass, before the switch can be on by default.

## Wrong rings and guard counters (DR #75 item 3)

A wrong ring has a delay count other than the period of the clean stream. The counts are per suspension and are **upper bounds, not errors made permanent**: in `m2a` `DeepLag(d=5)`, a ring of 5 delays counts as wrong because the stream's period is 4,094. No ring is unclassified; `m4c` suspends none.

**Correction for `m4b`.** Level 1's sums over arms (788 wrong rings, 469,434 short-buffer refusals) are withdrawn. Where no episode reaches a sleep onset, arms B and C are clones of A (`paired_runner.rs:958-962`), and the table lists the same run three times. Other forked arms share their first ticks too, so rows of different arms must never be added. Values per arm:

| `m4b` arm | Suspensions | Short buffer | Growth guard | Rings suspended | Wrong |
| :--- | ---: | ---: | ---: | ---: | ---: |
| A | 836 | 157,667 | 8,886 | 468 | 344 |
| B | 590 | 155,836 | 8,897 | 344 | 222 |
| C | 590 | 155,931 | 8,783 | 344 | 222 |

- In B and C together, five tasks that are pure copies hold 280 of these suspensions, 163,232 short-buffer refusals, 348 growth-guard refusals, 280 rings and 40 wrong rings. Four more copied episodes, in two noisy tasks, cannot be separated from the saved report.
- **No gate is affected:** the cliff counters take the maximum of the three arms, so a copy counts once.
- **Open code item, needs no reopening of Phase 4:** `m4b` should clear the copies as `m4a` does (`sleep_runner.rs:1104`). It changes only this report table. With the switch off no port is suspended, so it is due before the switch can be on again.
- **Clearest evidence:** in `G7a.3`, where the period is the task, 58 wrong rings were suspended (39 Clean, 19 Noisy), all at period 6, with no cell beyond its margin.

## Bindings, `837740b` to `1104275`

The brief expected the two guard counters to become numbers in every suite. It allowed other changes but did not predict them. **They need no disposition:** the strict pass runs with the switch off. The `m4b` consolidation counter is the exception: it is nonzero with the switch off too (73 episodes in `G4B.1`, against 93 with it on†), so it must be printed and needs a disposition before `S4`.

| Suite | Changed counters |
| :--- | :--- |
| `m4b` | sprout budget 218 to 2,098; evaluation cap 164 to 2,044 (1,880 of the rise from `SP:MV_Lfsr:k1:clean`†) |
| `m4c` | sprout budget 96,369 to 70,309; evaluation cap 89,863 to 63,503; envelope 6,596 to 7,056; reserve clipped 7,276,557 to 7,358,417 |
| `m5` | sprout budget 26,640 to 5,000; evaluation cap 26,640 to 4,960; envelope 0 to 40; ring period 176 to 177; undecidable 63,490 to 63,530; lag deepening 157,092 to 157,080; reserve clipped 23,604,253 to 23,605,173 |
| `m6` | evaluation cap 40,681 to 36,913; sprout budget 58,138 to 53,983; envelope 17,411 to 17,022; candidate list 96,338 to 96,440; undecidable 98,655 to 98,648; consolidation 580 to 594; lag deepening 150,827 to 150,526; cones lost 268 to 267; reserve clipped 19,160,917 to 19,177,548; surgery 46 to 48; guards 539,677 / 1,965 to 1,848,911 / 461,589 |

The cause of the new envelope stops in `m4c` and `m5` was not traced.

## Limits

- **M7a may claim:** on one-port learners, suspending the search was non-inferior in loss. It may not claim that event-driven search saves time, or that it is safe with several ports.
- The conditions in DR #77 were added after the results were seen.
- No macro-atomic credit, compiled or SIMD execution, or learning of periods up to 32 is claimed.
- No strict pass, holdout seed or confirmation seed was run.
- **Checker message:** in Part C it refused a binary built from another source tree. That was correct; the Level 1 command was wrong. The gates passed when it ran from the right tree.

**Suite hours:** the verifier reports about 1.1 of 1.14 planned. The saved logs of suites, pairs and `G7a.3` add up to 0.83, or 1.06 with `cargo test` (0.23), which the Phase 3 figure left out. The 2.01 h plan covers Phases 2 and 3 only.

## Raw files

In `scratchpad/m7/`, uncommitted. The JSON files contain timings, so a rerun gives other hashes.

| File | SHA-256 |
| :--- | :--- |
| `verifier_report_m7a_p04.md` | `878f84c649086ee18598e5a7928bb34641843ab7dbb399c816c4e8006a430b99` |
| `verifier_report_m7a_p04_a45.md` | `881411ddd0eb6f2df707642710d40a004ab3ea4f4d4decbcf52168ef6a399160` |
| `verifier_report_m7a_p04_a45b.md` | `5352f950b92d20a1a878ac980f453be58d69fcfc8d7f3cc8a4adba23abf2246d` |
| `audit_p04_a45_1104275.md` | `6d0796db4edd3dce84aa8817c991605f48068129aba3f832c3b3caebcd1575d8` |
| `audit_p04_a45b_1104275.md` | `75412967a09becc7004af4289fd20323f95427f9cf7387223fbc5d2a1dacc120` |
| `rulings_m7a_p04_record.md` | `d67c22d61ce0b9d04a8d8e5d27d3c906248d0ea98a2e9effd7842979b8495d5a` |
| `triage_m7a_p04_a45.md` | `46dd3942de36d5294db86bd424eff3f389e498c2031988b601e641ab2582b911` |
| `cargo_test_1104275.log` | `c5a8db971847634cade614ecbe67f7f63f3afc6cdbe44e9f0b1cbb0cc74d3a9d` |
| `g7a3_1104275.json` | `8c06013b449ac50746a35c559cb026cfb6bb2d0bc482e9941a116cc104def263` |
| `p04_m5_1104275.json` | `50a460373583e466c66e446c790af020717c49cc41f593d21c993f74f9e09aeb` |
| `p04_m6_1104275.json` | `ba4da3751c584731065f4ce9f1db5a5a089686f5428386746325d6d05fcdccbf` |
| `p04off_m6_1104275.json` | `ce8b8b3eb32bc636b9f4e2f78509d6ef8e82d3a0250a2eb608e52f7eea3fc1a2` |
| `p04_1104275/m4b_dev20.json` | `6480ce0c79ac776f8df386f85b78628f2bc2eb941a25943307a5a8ffd90a0c81` |
| `p04_1104275/m4c_dev20.json` | `6f4636dad1ec1c6104d3d91f303901e909d1271cddd2998e200980a30b772f9f` |
| `pairs_p04_2c_m6_1104275.log` | `a88b5b7491200af5b655c79bedecbab8a705436515c5909a0ba310d4306790c2` |
| `pairs_p04_old_off_m6_1104275.log` | `4322b3d7219f0b1017d2a5fb8ad700d16327874de2282ad6cbfbba6543a63f2e` |
| `pairs_p04_old_on_m5_1104275.log` | `aef08bec492c917ed4b8b3e44c46f6bcf5da0c421546aeab509d3eeeadf9abaf` |
| `pairs_p04_old_on_m6_1104275.log` | `a9d8e24f36b0c5e256ba0691fd338ab351104b5a49fbc2744670022403b91118` |
| `arkhe_p04_on_1104275` | `b83464c635ad3c393734b92c3f9d3e6135a25626f490e9a3f932c191b30a3dac` |
| `recount_p04_flips_m4b_a3.py` | `ab5af0c05a10b9831840416eae0525e00b771a8acc736914a4f7d8300db1b633` |
| `recount_p04_timing_g7a3_a3.py` | `ee3f3a56a2a6b67cdfaff7007d77b264588c99af72d9c955c523d7508630140a` |
| `ruling_m7a_p04_l2.md` | `7d39eb38e49130e8810f293e93af15f43a61bc34f38ead030a1940e0c7bf3b80` |

## Level 2 ruling (verbatim)

> # Level 2 ruling: event-driven search after Phase 4
>
> Chief Scientist, `s2`, 2026-12-27, at 1104275. I ran no suite. Figures marked † are my own reading of the saved 20-seed reports; no verifier has checked them.
>
> ## Ruling
>
> 1. **Event-driven search is off by default for the rest of M7a.** The code, its tests and `G7a.3` stay.
> 2. **Question 1: B, when the switch is next turned on.** With the switch off, the caps are what they were before Phase 4, so nothing has to be built now.
> 3. **Question 2: B and C, both before the switch can be on by default.** Neither is M7a work.
> 4. **Phase 4 can be recorded now.** `G7a.3` is recorded as `PASS`. No gate, margin or golden trace changes.
>
> ## A new finding: a gated comparison was affected
>
> The brief says no gate reads the arms that lost out. That holds for `m6`, but not for `m4c`†. In `T4:SpatialCA:k2:clean`, a gated `G4C.3` cell (20 seeds):
>
> | | Switch off | Switch on |
> | :--- | ---: | ---: |
> | Arm B (unrelated library) locked at the end | 20 of 20 | **0 of 20** |
> | Median lead of C over B, ticks | 504 | **7,935** |
> | Seeds where C beats both A and B | 20 | 20 |
>
> - Arm A had 100 suspensions in this cell and arm B had none. B is capped by what A used, so the cap is the likely cause. It was not isolated by a run.
> - The verdict did not change, because C beats B either way. The lead over B is still inflated about 16 times.
>
> ## Reasons
>
> **Default off**
>
> - D4 says "on by default *only if* `G7a.3` passes". A pass is necessary; D4 does not say it is enough. I am adding conditions after seeing the results, and the record must say so.
> - No on/off comparison shows a time saving. `m4c` takes about 2.5 times the CPU time, and its projected run now exceeds its 30-minute limit† (788 s to 2,019 s). These are single, unpaired runs, and the cause of the extra time is unknown.
> - It does save logical work, unevenly: mean wake evaluations in `m4b` fall 19%†, but total evaluations in `m6` fall by less than 0.5% per arm group†. So "saves nothing" would be wrong.
> - `G7a.3` tested one-port learners only.
>
> **Question 1**
>
> - **Not A:** a comparator can fail because the reference was thrifty. The table shows it in a gated cell.
> - **Not C:** the suites would no longer test what ships.
> - **B** gives all arms one budget that does not depend on the feature under test.
>
> **Question 2.** The three places must agree whatever a test shows, so a test alone (C) is not enough.
>
> ## Conditions for turning it on by default
>
> Owner: Level 2, no earlier than the `M7b` plan. All four must hold.
>
> 1. **One meaning.** A suspended port does not count as searching at `wake.rs:826`, `wake.rs:1242` and `growth_bridge.rs:557`. Its unused share goes to the idle pool, as for an exhausted port.
> 2. **A paired test with several ports:** a suspended port beside one still learning, with a finite tick budget, a node-evaluation cap and macros on. Judge each port's loss by the `G7a.3` margins, and show the power first. Report the wake delay, because a sibling may already have spent the share a woken port needs.
> 3. **Caps from a switch-off reference,** at every link of the chain, including the `m6` twin that caps `I`. Compute-parity ratios must then use that cap as their base. This changes how gates are computed, so Level 2 rules on the exact text first.
> 4. **Time saved:** same binary, on against off, less CPU time in 3 of 3 pairs, in each of `m4c`, `m5` and `m6`. This is the rule used for 2c. Find the cause of the extra cost first.
>
> ## Work to do
>
> **First commit of Phase 5, before any Phase 5 run** (worker; the User's stop after Phase 4 stands):
>
> - Revert `ebadd8a`, including its test change. Keep the cheaper guard (`cb9ac43`), 2c and the report tables.
> - Check: unit tests and `golden_traces` pass with unchanged fixtures, and the source digest equals that of `arkhe_p04_off_1104275`. If the digest differs, explain why before going on.
> - Phase 5 compares with the `837740b` reports. Switch-off runs matched them at 20 seeds in `m4b`, `m4c` and `m6`. For the other suites the only switch-off check is the worker's 1-seed run. Do not use the switch-on reports of 1104275 as references.
>
> **Separate commit, scripts only:** print the `m4b` consolidation counter, which now shows as "missing". It is nonzero with the switch off too (73 episodes in `G4B.1`†), so it needs a disposition before `S4`.
>
> **Phase 4 record** (Level 1):
>
> - Add the table above, and limit "no gate reads these arms" to `m6`.
> - Say that the switch-on bindings need no disposition, because the strict pass runs with the switch off.
> - Say that M7a may claim: "on one-port learners, suspending the search was non-inferior in loss". It may not claim that event-driven search saves time, or that it is safe with several ports.
>
> **Plan and inventory:**
>
> - §3.3: add "Off by default (DR #77)".
> - §5, `G7a.3`: add "One-port learners. A pass does not turn the feature on (DR #77)".
> - §7, Phase 6: delete "which settles D4".
> - §8, D4: add "Default amended by DR #77".
> - Inventory, wake threshold, Switch line: add "off by default (DR #77)".
>
> ## Entry for `decision_records.md`
>
> > **DR #77** (`s2`, 2026-12-27; amends DR #74 D4). Event-driven search is off by default in M7a, although `G7a.3` passed: it saved no measured time, its test covered one-port learners only, and it lowered the caps of other arms, probably including arm B in a gated `m4c` cell (locked 20 of 20 to 0 of 20). These conditions were added after the results were seen. Turning it on needs one meaning of "suspended" in the budget code, a paired test with several ports, caps from a switch-off reference, and less CPU time in 3 of 3 pairs in `m4c`, `m5` and `m6`. Owner: Level 2, no earlier than the `M7b` plan. This narrows the M7a row of Charter v4 §6.2; §2.3(2) stays a goal and the Charter is not edited.
