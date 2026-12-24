# Archived Decision Records: M6 (full text of DR #70.18-70.19, #70.21-70.23)

Moved verbatim from [`docs/decision_records.md`](../decision_records.md) on 2026-12-24 to keep it within its size budget. The rows stay there. The
rules of `DR #70.21` remain in force; only their text moved.

## DR #70.21-70.22

Level-2 Chief Scientist `s2` ruling of 2026-12-24. Evidence: the read-only diagnostic on `628c173`, seeds `0..=19` (execution §4.5). Nothing
was run for this ruling. The bounds below are derived, not simulated.

**70.21 The exclusion rule binds every edit.** Options A (refuse the removal) and D (leave removals out) are rejected. A keeps code that
pays no rent or is certified redundant. D would narrow the locked `G6.2` after it failed. B alone lets the same padding return in a cycle.

1. **Scope.** 69.6 applies to every committed edit, in wake and sleep, `S-A` and `S-B`: sprout, promotion, prune, excision. After an edit, each
   scored port whose law changed (`Split` bypassed) is judged by the full rule, signature and law. A law already live on that port before
   the edit is not judged again. This includes a second port that shares the edited nodes.
2. **Excluded remnant.** If a removal would leave an excluded law, the same edit removes that law's cone (or comparator arm) from the port, with the
   existing refutation actuators. The excluded law is never live, not even for one tick. The stored verdict is used: no new entry, no
   test index used, no reset of the lock evidence. So the capacity law (69.5) is unchanged. Nodes shared with other ports stay.
3. **Pending or unpaid.** If the port has a pending entry, or the replay cannot be paid, a removal that would leave a new law is not committed and is
   tried again on the next tick. No energy is granted meanwhile. The refutation actuator, and removals that leave no new law, never wait. Count the
   unpaid deferrals (`removal_gate_unpaid`); a nonzero count is a Rule-5 binding and returns to Level 2.
4. **Price of a disguised variant.** Replay `H'` and the refuted law `H_j` from the context of entry `j`. If they predict the same symbol on every
   unmasked test and tail tick, the 69.4 law judges `H'` on that entry with `L(H_j)` in place of `L(H')` if that is smaller. `H'` keeps its own reads,
   do-tick labels and `s(H')`. Compare predicted symbols, not match flags: at `k > 1` two laws can miss with different symbols.
   Otherwise `H'` keeps its own price. Reason: extra code buys a separate test only if it makes a different prediction.
5. **Why not exclude on equality alone.** The packet's bound assumes that `H'` and `H_j` have the same do-ticks and the same spacing. A variant with
   extra reads may not, and the Ville step then fails for the reason given in 69.4 (spacing). With its own labels and spacing it holds: a fixed true law
   is excluded by entry `j` with probability at most `2^-L(H_j) / (j(j+1))`, so at most `2^-L_min` per port and episode, under the 69.4
   assumptions. This adds to the live-test bound. A law that matches every replayed tick has `Lambda <= 0` and is never excluded.
   By derivation, a variant with the same reads and spacing as `H_j` gets the same `Lambda` as `H_j` and is excluded; the 52 variants
   appear to be of this kind. A variant with extra dead reads may still pass the gate; item 2 then catches it.
6. **What stays open.** `Add(in0, Eqz(in1))` (8 events) makes a different prediction on 1 tick, so it stays admissible, and item 2 removes its remnant.
   It may be admitted again. That is not a defect, because it has not been refuted. Report repeats per port and parent; do not add a cap.
7. **`G6.2`.** A violation is a law that this rule excludes becoming live on a scored port by any route. The target stays exact: 0. The checker
   recomputes this from the live circuit and the store, not from the gate's answer. It ignores `Split`-only changes. Report the number
   of removal edits judged and of remnants removed, by site. If no removal was judged, the removal half is "not exercised", not a pass.
8. **Tests before any census.** (a) Paired fixtures for each removal site, sleep included: without an entry the edit commits as before; with one the
   excluded remnant's cone goes too. (b) The four parent forms of the diagnostic at the gate: three excluded, `Add(in0, Eqz(in1))` admitted.
   (c) A variant with an extra read keeps its own labels and spacing. (d) A Noisy synthetic test of the bound in item 5, multi-tap laws
   included. (e) The checker reports a planted return by removal.
9. **No effect without an entry.** Golden traces, retained suites and the `P-W`, `P-S` and `X` records must not change. If one does, stop and escalate.

For `DR #71`: the event table implies a first-test threshold of at most 7.16 bits for the one-wire law at `k` = 2, so `L(H) <= 6.16` there, not the
7.17 of the 69.4 packet. This is inferred, not read from code. Compute `L_min` in code units before `G6.4` cites it. At 6.16 bits, three ports and
both bounds together give at most about 0.084 per Noisy seed, still below the 0.15 cited in 69.4.

**70.22 The 4a census is rerun in full and may reuse `5_000..=5_099`.** The range is exploratory, plan §2.2(2) assigns it to this census, and it
gates nothing. No constant or rule in 70.21 was fitted to it. This is not blind: the old table was seen. Confirmation and holdout banks are untouched.

- Order: verifier PASS on the 70.21 code; `0..=19` for 4a and 4b step A; then `5_000..=5_099`; then `5_100..=5_199`. Go to the next step only if every
  hard check passes. One learner commit serves 4a and 4b; a later change to `C1`-`C3` records means a rerun (70.19).
- All arms and all `C1`-`C3` cells are rerun. The `G6.2` check is a hard check on `I` and `I-Rand`, in 4a and 4b.
- The §4.4 table is superseded whole, including its `I` / `I-Rand` contrast. Move it to the archive with that label; do not delete it or mix its rows
  with new ones. The rerun stands whatever it shows. Report the old and new contrast side by side.
- A further change to the learner prompted by the rerun's rates, rather than by a failed hard check, returns to Level 2.
- `t_20 <= 30 min` still applies to 4a plus 4b.

Level 1, in the same brief: align plan §2.1(4) and `G6.2`, execution §2 and §4.4-§4.5, and the exclusion line in the parameter inventory with this
text. Not authorized: golden re-blessing, confirmation, holdout, guard edits, push.

## DR #70.23

Level-2 Chief Scientist `s2` ruling of 2026-12-24 on test (d) in `src/structural/action/gate_removal_tests.rs` at `440e595`. Evidence: the Senior's
replica (`scratchpad/m6/sim_gate_test_d.py`), and a rerun of it for this ruling with extra read-outs (Python only; no repository code was run).

**1. The change after the result is allowed.** Option 2 is authorized with the changes in item 3. Options 1 and 3 are rejected: 1 drops the
assertion that failed, 3 does not address it. The reasons, all of which are needed:

- The failed assertion is a power check that the worker added. It is not a milestone gate or a retained assertion, and 70.21(8)(d) does not ask for it.
- The cause was found without changing the gate. For law 2 (`s = 2`) the false world gives `Lambda = 3.04` against 8.17, as 69.4 prescribes.
- The new check asks for more than the old one (200 worlds per law, not one), covers all three laws, and uses fresh seeds.
- It is not blind. Its length was chosen from the replica after the failure, and the record says so.

**2. Record of the failure.** Execution §4.5 states: commit `440e595`; the test name; the constants (10,000 trials, 40 scored ticks, noise 1/10, seeds
7021-7023, fixed before the run); the result (bound part 0 / 0 / 0 exclusions; false world excluded for laws 0 and 1, **failed for law 2**); the
cause; and this DR. Call it a failed check, not a passed or a corrected one. Do not amend, squash or drop `440e595`. The test file carries a one-line
comment that points here where the law-2 check was.

**3. The new power check.** A separate test. For each of the 3 laws: 200 false worlds (`y` misses exactly on overridden ticks, no noise), 240 scored
ticks, seeds `7024 + law`. Pass: at least 195 of 200 excluded for each law.

- **Seeds.** The packet's 7022 is not fresh: the failed test uses `SEED + law`, so 7022 and 7023 were the streams of laws 1 and 2.
- **Length.** In 10,000 replica worlds per law, laws 0 / 1 / 2 were excluded 10,000 / 10,000 / 9,995 times at 200 ticks and 10,000 times each at 240.
- **195.** With a true rate of 0.99 the check passes with probability 0.98; with 0.95, 0.06; with 0.93, 0.004. So it separates a working gate from one that
  misses more than about 1 false world in 20, and at the replica's rate a false alarm is negligible.
- **One run decides.** The constants are committed before the first run. Later runs of the same commit only repeat it. Any failure returns to Level 2; no
  constant, seed, law or world may change first.

The bound part, its constants, and the 40-tick checks of laws 0 and 1 stay as they are.

**4. The bound part satisfies 70.21(8)(d), as a one-sided check.** It is a Noisy synthetic test of the bound with a multi-tap law, and the bound was not
violated: 0 of 10,000 per law, limit 66. That is weak evidence, and the record must say what it does not show:

- 34.7 is an upper bound, not an expected count. Zero is the normal result and does not confirm the size of the bound.
- In the replica a true law reached `Lambda >= 1` in 121 / 115 / 27 of 10,000 trials and `>= 2` in 38 / 40 / 9. So the part fails only if the threshold
  falls from 8.17 to below about 2 bits. It detects the loss of nearly the whole code price, not a smaller error.
- It cannot detect wrong do-tick labels or wrong spacing. The noise is on the target only and is independent on each tick, so a true law passes
  with any labels. Those two properties rest on the exact fixtures of (8)(c). The bound itself rests on the derivation in 70.21(5).

No further test is ordered. At real code prices a redesign with nonzero counts would need far more trials and would test the same derivation.

**5. A limit of the gate, not only of the test.** A false variant whose reads force `s = 2` is excluded about 3% of the time on an entry with 40 scored
ticks. That is a loss of power, not of soundness, and 69.4 and 70.21 do not change. But a `G6.2` count of 0 means only that no law *excluded by
the rule* returned. It does not mean that no false variant was admitted. State this next to the `G6.2` result.

**6. The brief must contain, and nothing more:**

1. Base `440e595` on `m6-phase4b-removal-fix`; new commits on top, no history edits.
2. In test (d): remove only the law-2 false-world assertion, add the comment of item 2, and print "upper bound" where it now prints "expected bound".
3. Add the check of item 3 with exactly those constants. Commit, then run it once. On a failure, stop and return `[request-l2]` with the three counts.
4. Report the three counts of the new check, the three counts of the bound part, and the result of each (8)(a)-(c) and (e) test by name.
5. No change to gate code, thresholds, or the fixtures of (8)(a)-(c) and (e).

The Senior writes the texts of items 2, 4 and 5 into execution §4.5. The census order of 70.22 is unchanged: it starts after a verifier PASS on the
70.21 code. Not authorized: golden re-blessing, confirmation, holdout, guard edits, push.

## DR #70.18-70.19

Level-2 Chief Scientist `s2` ruling of 2026-12-23, recorded verbatim (only Markdown layout changed). Code read at `1af342e`; nothing run.

**70.18 Consolidation is on only in the promotion-safety units** (`I` and its twin; `C1`, `C2`; `S-A`, `S-B`; default
`ExplorerConfig`; `5_100..=5_199`). The default and all other arms stay off. Before these units run:

1. Paired fixture tests, same circuit and facts: with no entry the promotion commits; with a stored entry that excludes one of its
   cones it is rejected; likewise while an entry is pending.
2. The consolidation memo key includes the counterexample store and pending state, with a test. Without interventional state the key is
   unchanged.
3. New counters: promotion-gate evaluations with a stored or pending entry, and rejections by cause (excluded, pending, unpaid).
   `counterexample_rejections` mixes growth and promotion.
4. The `adv_act_6` checker expands macro calls before testing cones.

`G6.2` stays exact (0 violations). Every promotion zero is reported with its number of gate evaluations. If that is 0, the cell is "not
exercised", not a pass, and the promotion claim rests on (1) alone. Do not tune tasks to raise it.

**70.19 Phase 4 runs in two stages.** 4a: `C1`-`C3`, all plan arms, seeds `0..=19`, then `5_000..=5_099`. 4b: `C4` and the
promotion-safety units, `5_100..=5_199`, after the `C4` code lands. Phases 3 and 4 stay open until then. Both stages are exploratory:
they measure and gate nothing.

- Before 4a: verifier PASS on `1af342e`, with its evidence in `scratchpad/m6/`; the 70.6 fix (b) confirmed on `main`; the `Split`-only
  lost-test counter, conservation error and `--binding-trace` in `explore-m6`; `feasibility` output unchanged.
- 4a reports wake ticks per arm, `action_query_budget_exhausted`, `n_eligible / N`, refutation and re-learning separately, and unprobed
  units as "not probed". A nonzero `Split`-only count returns to Level 2.
- After 4a, `C4` commits must leave `C1`-`C3` records identical except timing, checked on `0..=19`; otherwise rerun 4a in full. No
  parameter is tuned to 4a results.
- `t_20 <= 30 min` applies to 4a plus 4b.
- `DR #71` waits for 4b, or for a Level-2 `M6a`/`M6b` split.

Not authorized: golden re-blessing, confirmation (`DR #71`), holdout (`DR #71`, then `S3`), guard edits, push.
