# Archived Decision Records: M6 (full text of DR #70.18-70.19, #70.21-70.24, of #71, parts 1 to 5, and of #69 and #72)

Moved verbatim from [`docs/decision_records.md`](../decision_records.md) on 2026-12-24 to keep it within its size budget. The rows stay there. The
rules of `DR #70.21` remain in force; only their text moved. `DR #71`, parts 2 and 5, moved the same way on 2026-12-25 and remain in force.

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

## DR #70.24

Level-2 Chief Scientist `s2` ruling of 2026-12-24 on `scratchpad/m6/l2_phase4b_bindings.md`; code read at `cc249ac`. Nothing was run except a
read-only tabulation of the stored rerun reports (`m6_rerun_s0_19.json`, `m6_rerun_4b_s5100.json`). Not blind: every count below was seen first.

**1. `lag_horizon_bound`: (a), limit retained.** `deepening_max_lag` = 12 and `C4` lags are at most 6, so the true lag is inside the searched range
and a longer range cannot add it. The counter fires only if nothing sprouted, so its association with low recovery (20 of 186 `I` units against
248 of 714) is expected and shows no cause. Why `C4` recovery is low stays open; `DR #71` may not cite this counter as the reason.

**2. `gate_rejected_unpaid`: (a), limit retained, no learner change in M6.** An unpaid promotion is refused, so no unjudged law goes live. In both
reports every gate call is accounted for as committed or rejected (1,440 and 7,200 audits, 0 mismatches).

- On `5_100..=5_199` the 33 unpaid calls come from 14 units; the 32 at `C1` `S-B` `k2` Clean come from 13 seeds, 2 or 3 calls each. Do not
  report them as 32 independent cases.
- The cause is not established. Known from the code: the explorer's downstream reserve (`promotion/evaluation.rs`) does not include the price of
  the exclusion gate's replay. The 14 units ended at 0.968-0.988 of their twin's node evals, which fits a tight cap but does not show that the
  reserve is what failed.
- No fix is ordered: no M6 claim needs these promotions to commit. A later milestone that relies on promotion with counterexamples stored must
  first add the gate's replay price to that reserve (owner: Chief Scientist, M7 pre-registration).

**3. "Exercised" means a completed judgement (70.18 tightened).** Count gate calls with an entry, minus unpaid and pending ones. If that is 0, the
cell is "not exercised". The label applies well beyond the cell in the packet. For arm `I`, over 36 cells (task, `k`, regime, schedule):

| Seeds | Completed judgements | Exercised cells | Exercised Clean cells | Rejected as excluded |
| :--- | ---: | ---: | ---: | ---: |
| `0..=19` | 12 | 8 of 36 | 0 of 12 | 0 |
| `5_100..=5_199` | 42 | 13 of 36 | 1 of 12 (`C1` `S-B` `k4`, 2 judgements) | 0 |

So the census never showed the gate stopping an excluded promotion. That ability rests on the fixtures of 70.18(1) alone, and on Clean the census
adds almost nothing to the promotion half. State both next to the `G6.2` result.

**4. `consolidation_budget_exhausted` and `G6.1`: option A with changes.** B and C are rejected.

- **Record first.** `G6.1` names no scope. Read as written, the promotion units did not meet its zero clause on `0..=19` or on `5_100..=5_199`, in
  `I` and in the twin. The rerun's checker did not test the clause, so "hard checks passed" must carry that exception. These ranges are exploratory
  and gate nothing (Rule 8).
- **Amended scope.** The zero clause applies to every arm with consolidation off. Only consolidation code raises the counter, so there the clause
  checks the configuration and is not evidence of anything else.
- **Promotion units.** The counter is a Rule-5 binding, (a). Report it per task, `k`, regime, schedule and arm, with units affected, beside the gate
  counts. Never fold it into a `G6.1` pass. All other `G6.1` clauses stay exact there, `raw_ratio_i <= 1.0` included.
- **New exact clause for those units.** `gate_calls` = committed + excluded + pending + unpaid + refused or failed at apply. An unpaid promotion that
  goes live is a `G6.1` failure.

Why zero is not a sound requirement with consolidation on:

- The twin is capped at the evals of `P-W`, and `I`, once it acts, at those of its twin. The sites read raise the counter when work does not fit
  under that cap. Raising the cap to clear the counter would break equal compute, which the same gate protects.
- The Rule-9 basis quoted for `G6.1` covers conservation and metering, not this count. The M4b plan calls it "an observable missed opportunity", M4c
  gave it (a), and `verify-m5` emits it with no effective bound (`f64::MAX`). The 0 in M5 was an observation, not a requirement.
- It binds without any action: the `C2` `k1` Clean twin has 300 in 100 units, all of them affected, under both schedules.

**This narrows a locked gate after a nonzero count was seen**, and it removes a failure that would otherwise be recorded. 70.21 rejected option D for
doing that to `G6.2`. The difference: D would have dropped a soundness claim from edits that the claim must cover. This clause is not a soundness
claim, and when it was locked (`ae13925`, 2026-12-18) the plan named no arm with consolidation on. 70.18 should have settled the scope before the first
promotion run; that omission is Level 2's. No learner, cap or threshold changes, and the M6 dev, confirmation and holdout banks are not used here.

**5. For Level 1.** No rerun. (i) Plan §4.1 `G6.1` and §4.3: scope, new clause, pointer here. (ii) Execution §2.1: an (a) row for each of the three
counters, with the attribution above. (iii) Phase 4 result: the exception in item 4, and the table and labels of item 3. (iv) The `verify-m6` brief:
both clauses of item 4 and the label of item 3, tested in code. These dispositions cover the census; the `verify-m6` counts need their own rows
before `S4`. Not authorized: golden re-blessing, confirmation, holdout, guard edits, push.

## DR #71, part 1

Level-2 Chief Scientist `s2` ruling of 2026-12-24 at `87056c9`, condensed by Level 1. Full text, which governs: `scratchpad/m6/chief_dr71_ruling.md`
(uncommitted). Not blind: every count was seen first. **It locked no gate; [part 2](../decision_records.md#dr-71-part-2) locks `G6.3a` and `G6.3b`.**

- **71.1 (a) `G6.4`.** *Wrongful* = the 69.4 null was true of the refuted law: replay its stored cone noise-free from one start state, passively and
  under the causal tape; it is wrongful if its match rate on the same do-ticks is not lower under do(A) (ties are wrongful). Any scored port counts.
  Clean: 0 wrongful refutations of exact laws; one of an inexact law is reported and returns to Level 2. Noisy: seeds with a wrongful refutation
  against the 71.4 bound, reported as "violated" or "not violated", never "met". The 46 + 1 off-port-2 refutations are unclassified until signatures are stored.
  Denominator of `true_invariant_preserved`: eligible seeds in which `I` acted at least once. Preserved = final law sensitive to `A` and exact on
  clean inputs. Report `n / N`, seeds that never acted and seeds with a completed port-2 judgement; none = "not exercised". KT tests keep all 100
  seeds. Targets 0.95 and 0.85 do not move.
- **71.2 (b) Eligibility.** The code changes to the 70.14 tick: the first on which `I` could probe any port, budget refusals included. The twin must
  already hold the spurious lock then. Re-score every cell; old eligible counts are superseded. `G6.3b` also drops seeds where `I-Rand` acted before
  the twin's lock, reported with and without them.
- **71.3 (c) KT noise.** Common roll-out start: after freezing, advance all arms passively and unscored to one tick at least `deepening_max_lag + 1`
  after the largest wake budget, without jumping the environment. Hard check: environment state and oracle loss are identical across arms at the
  start and end of each roll-out. Registered `L_eval` metrics stay. If the check fails on `C4`, its paired tests are characterisation, reported as regret.
  Every field fixed before `finalize` must equal the `3034fbe` run; otherwise stop and escalate.
- **71.4 (d) `L_min`** `= 4 + log2(inputs * outputs)`, confirmed: 6.00 (`C1`), 7.17 (`C2`, `C3`), 5.00 (`C4`). The 6.16 of 70.21 is withdrawn.
  Bound per Noisy seed, live plus replay: 1/16, 1/24, 1/16; half if only live refutations count. On `C3` (N = 100, alpha = 0.01) "violated" is at
  least 10 seeds, or 7 live only. Check in code that `j` never restarts within a unit (else multiply by restarts plus one); unit-test the three values.
- **71.5 (e) `C1` `k1` Clean.** `G6.3a` rate: characterisation, final. Passive non-inferiority: `pi_max` stays 0.10; the 22 and 17 are provisional, to be
  recounted after 71.3, and the part is characterisation if it then misses the power rule. Superiority over the twin on causal loss stays a gate
  candidate, never reported as "`G6.3a` passed". No learner change. Report the passive loss under Rule 11 and cross-tabulate by seed before naming a
  cause. If no `C1` Clean cell can carry the rate gate, return to Level 2 before the lock.
- **71.6 (f) `G6.4` calculation:** ordered once 71.1-71.3 are in the code. Until then no text may call `G6.4` met or feasible.

**Order:** (1) one evaluation and telemetry commit, learner unchanged, verifier PASS; (2) rerun `0..=19`, `5_000..=5_099`, `5_100..=5_199`, exploratory, old
and new side by side; (3) one diagnostic job, then packet 2 to Level 2.

**Needed before the lock:** exact power table (all `C1`-`C4` cells, both ranges); tail bounds (a key without a basis is reported, not enforced);
`G6.4` as a gate (71.6); dispositions of the other pending counters, plus `action_query_budget_exhausted` (77 of 100 `C2` `k4` 0.01 units never acted).

**Two gaps, found by Level 1, not ruled in part 1 (both ruled in 71.10):** (i) the causal tape of 71.1 overrides `A` on every tick, so a
refuted law on `A`'s own port (5 of the 46 off-port-2 `C3` refutations) has no scored do-tick and cannot be classified; (ii) `C3` ran only on
`5_000..=5_099` and `C4` only on `5_100..=5_199`, one range each, while the power rule says "either range". Neither gap blocks the recode worker.

Separate items, not gaps in part 1: the `G6.5` target and `C4` gate-or-split (ruled in 71.11); `I` / `X` masking (execution §4.2, open).

Not authorized: golden re-blessing, confirmation, holdout, guard edits, push.

## DR #71, part 3

Level-2 Chief Scientist `s2` ruling of 2026-12-24 at `25e79c0`, condensed by Level 1. Full text, which governs: `scratchpad/m6/chief_dr71_ruling_3.md`
(uncommitted). Not blind: all counts were seen first; the rule of 71.10 was fixed before the run. **`G6.4` is locked on four `C3` cells: `k1` and `k2` Clean,
`k1` 0.025, `k2` 0.01. `DR #71` closes.** Locked only: the confirmation and holdout banks decide the gate. No target, `pi_max`, limit or learner changes.

| Gated cell | Range | Eligible and acted = port-2 test completed = preserved |
| :--- | :--- | ---: |
| `k1` Clean, `k2` Clean | both | 100 each |
| `k1` 0.025 | 5000 / 5100 | 69 / 79 |
| `k2` 0.01 | 5000 / 5100 | 71 / 64 |

- **71.15 "Exercised" by corroborations only: sufficient.** A corroboration is a completed judgement that the law could have failed. State three limits wherever `G6.4` is
  reported: (1) `C3` does not show that the test would refute a wrong port-2 law; that rests on `G6.3a`, so the claim needs both gates and only their gated cells.
  (2) "Corroborated" does not mean "true": in the two Noisy cells 9 to 19 of 100 seeds per range, all ineligible, have a corroborated port-2 law but do not end with the
  true one. (3) The rate covers eligible seeds in which `I` acted: a law already held is kept, not that `C3` is learned under noise.
- **71.16 Provenance: sufficient for a lock.** The first audit FAIL stays on record; the re-check passed. Before any run on `5_200..=5_399`, a fresh verifier replays the
  `C3` run from a clean checkout of `25e79c0` and compares every field except wall time, thread count and paths. It adds no data and changes no cell; it amends "once" in
  71.10 for this only. Any difference stops the work and returns to Level 2.
- **71.17 Locked** (tail bounds: 71.12, unchanged):

  | Part | Gated cells | Rule |
  | :--- | :--- | :--- |
  | Clean rate | `k1`, `k2` | `>= 0.95`, per-seed conjunction, 0 wrongful refutations of exact laws; `M` = 2 |
  | Noisy rate | `k1` 0.025, `k2` 0.01 | `>= 0.85`; `M` = 2 |
  | Non-inferiority, passive and causal | the same four | `delta_NI`, `pi_max`: Clean `1e-9`, 0.10; Noisy 0.05, 0.15. Holm 0.01, `M` = 4 per stratum; p95 clause (71.12) |
  | Characterisation | `k1` 0.01, `k2` 0.025, all `k4` | reported, never gating, no substitution |

  `k1` 0.01 misses in the first range (0.9857; second 0.9998). A gated cell with no completed port-2 judgement is "not exercised", not a pass. "Undecided" (71.10) is not a
  pass on any bank and returns to Level 2. `verify-m6` prints per gated cell, as reports and not thresholds: eligible, acted, never acted, seeds with a completed port-2
  judgement, preserved seeds without one, and seeds where the twin keeps the true law and `I` does not.
- **71.18 Risk.** All rates are n/n: power 1 is by construction and **does not show 99% power**. At the 99% lower bounds the power is about 0.0001 (Clean rate), 0.81 (Noisy
  rate) and at most 0.08 (non-inferiority). Planning figures, not results: `G6.4` Clean is 100/100 on one new bank with chance about 0.82, on confirmation and holdout together
  about 0.71; with `G6.3a` `C2` Clean, if independent, about 0.67 and 0.50. The conjunction is not relaxed. **Stop rule: one failing `C3` Clean seed on the development bank
  (`5_200..=5_399`) stops the work and returns to Level 2** before the confirmation bank is opened; one on confirmation or holdout is a failure, reported as one.
- **71.19 Wording.** Allowed: "`G6.4` is locked on four cells", and "feasible at the observed rates on the four gated cells (exploratory, n/n; does not show 99% power)"; the ban
  of 71.6 ends for that sentence only. Not allowed: "met" or "passed" before the registered banks; "holds under noise" without naming the two cells. Counters that bound in the
  run: (a) as in 71.13, census only; `refutation_cones_lost` recurs (`I`: 171 and 167), cause unknown.

**Next:** the 71.16 replay; the `verify-m6` brief; development bank, confirmation, then an `S3` request. Not authorized: golden re-blessing, confirmation or holdout runs, guard
edits beyond execution row 5 (opening `M6_HOLDOUT` there grants no run), push.

**`closeout` ruling (`s2`, 2026-12-24, `scratchpad/m6/chief_verify_m6_closeout.md`, uncommitted):** the token covers only `verify-m6` commit 1: `M6_Holdout` opens for `verify-m6 --holdout`, offset 60,400, 20 x 5. Telemetry scope accepted with conditions. No run; seals need their own ruling.

## DR #71, part 4

Verbatim from `scratchpad/m6/chief_verify_m6_l2_runs.md` (uncommitted), whose title is "[ruling] s2: `verify-m6` runs (2026-12-25)".
Added here directly, not moved.

**1. `G6.2`: A, allowed as an amendment.** Needing a promotion judgement in every cell has no Rule-9 basis. Plan text:

> **Amended 2026-12-25 after counts were seen (promotion cells exercised: 5 of 18 on `0..=19`, 8 of 18 on `5_100..=5_199`).** `G6.2a` gates all cells: every exact clause, including 0 excluded laws live by re-sprout, promotion or removal. A violation in any cell fails it, exercised or not. `G6.2b` is reported, never gates: completed promotion judgements and exclusions per cell. A cell with no judgement is "not exercised". Never write "`G6.2` passed" or "`G6.2b` passed". That the gate stops an excluded promotion rests on the `DR #70.18`(1) fixtures unless a run shows it.

`S3`/`S4` need `G6.2a`. The growth/removal half keeps its "exercised" rule; the smoke label stands. Audited verdict-only commit, no token. Tests: a planted violation in an unexercised cell fails; an unexercised promotion cell alone does not block.

**2. Runs: A, approved after item 1.** Amends the 10 x 20 layout before any seed there ran. `5_200..=5_299`, then `5_300..=5_399`, on one clean commit where the fixtures pass. Each is judged alone at limit 7; both must pass; never pool. If the first does not pass, stop and return to Level 2. 57 min accepted, no exception needed: the limit I found is `t_20 <= 30 min` (20 seeds; smoke 344 s). If the seed guard refuses, stop.

**3. Seal: `closeout` token needed**, for one commit: `20_800..=20_899` in `HOLDOUT_BANKS`, `allow_with_flag: false`, replacing its reservation.
- Files: `src/{stats,stats_tests}.rs`, `tests/{m6_seed_guard,cli}.rs`, `docs/{parameter_inventory,milestone_6_plan,milestone_6_execution}.md`. Others return to Level 2.
- Tests: refused with or without `--holdout`; other ranges unchanged.
- Audit on a branch before the run; merge once it ends (pass, fail or crash); clear the token. Any start consumes the bank.
- Holdout seal: ruled with `S3`.

Not authorized: confirmation (return with both JSONs), holdout.

## DR #71, 71.22 amendment

Level-2 ruling of 2026-12-25, condensed by Level 1. Full text, which governs: `scratchpad/m6/chief_verify_m6_seal_seed_guard.md` (uncommitted).

- The seal commit may also change `tests/m5_seed_guard.rs`, by one deletion only: line 123 at `627f1e3`, the row for `20_800..=20_899`. The other three rows, the
  count check and every assertion stay. Any other change there, or any other file, returns to Level 2. It is the same single `closeout` commit; no second token.
- `m6_confirmation_is_refused_with_and_without_the_holdout_flag` must also call `check_m4b_exploratory_seed_range` and `check_m4c_exploratory_seed_range` and expect
  refusal at 20,800, at 20,899 and for the two-seed range from 20,799, because the deleted row carried that coverage.
- The audit also checks that the diff of `tests/m5_seed_guard.rs` is exactly one deleted line.
- **Level 1 decision, 2026-12-25 (not part of the ruling):** the seal takes `src/stats.rs` to 1,404 lines, 4 over its budget. The same commit also shortens four `///`
  comments there by one line each, to exactly 1,400. The file is on the ruling's list, and no code, guard, range or budget changes. The audit checks the four
  replacements against the brief. The file then has no room left: split it before the next change that adds lines, in its own commit after the seal merges.

## DR #71, 71.23

Level-2 ruling of 2026-12-25, condensed by Level 1. Full text, which governs: `scratchpad/m6/chief_verify_m6_dev_run_fail.md` (uncommitted).

- **Failed run, on record:** `verify-m6` on `5_200..=5_299` at `627f1e3`. `G6.1` failed on `g61_observation_first_violations` in 3 of 27 cells, 5 arms: `C1` `k1` Clean (seed 5292),
  0.01 (5257), 0.025 (5270, three arms). `G6.2a`, `G6.3a`, `G6.3b` and `G6.4` passed on this range. JSON: `scratchpad/m6/verify_m6_dev_s5200.json` (uncommitted), SHA-256
  `156b831e7d99f9d0c8bc30c4e9a5da375ec41d9e6351075c36f919ed63a4cd17`. The stop rule for a first run that does not pass applied; `5_300..=5_399` was not opened.
- **Cause, from code and the saved JSON:** the plan requires the lock before firing; the check read whether any port was locked at the end of the episode. A refutation
  resets the lock, so a lawful arm can be flagged. An unlocked probe can also be missed, so the 24 passing cells do not show compliance either.
- **Expected, not shown:** 0 real violations, because the planner considers only locked ports.
- **Fix, made after a failed run:** at every probe, record whether the tested port held its lock before planning. A violation is any probe without it, or a first action
  on tick 0. Gate text, limit 0 and learner behaviour do not change, so this is no gate amendment. At most 2 attempts.
- **Runs after the audit, on one clean commit:** first `5_200..=5_299` again, reported as a rerun after a measurement fix, beside the failed run. It must pass, and every record must
  equal the failed run's except timing, provenance and the new fields. Only then `5_300..=5_399`, once, judged alone at limit 7. Never pool. Any violation, record
  difference or gate failure returns to Level 2.
- **Seal:** dispatched only after the fix is merged and audited, on that base. It may overlap the runs and merges only after the confirmation run.

Level 1 checks ordered by the ruling:

- **Earlier evidence:** I found no committed evidence file that cites observation-first compliance from the end-of-episode flag. The `verify-m6` smokes on `0..=19` passed `G6.1` with
  the old check, so that clause is **untested** there. The census counts units that never acted for lack of a lock from the same flag. That use is sound: the lock is lost only by a
  refutation, and no idle arm has one in the two saved `verify-m6` reports (the census files were not rechecked).
- **Bindings:** the failed run has 14 nonzero counters. All fall under the pending `verify-m6` rows of execution §2.1; none has a disposition yet. That blocks `S4`, not these runs.

Not authorized: confirmation, holdout.

## DR #71, 71.23 results

Recorded by Level 1 on 2026-12-25. Development results only: they confirm no gate and authorize no confirmation run. Report and JSONs are in `scratchpad/m6/` (uncommitted).

- **Code:** both runs at `5beeb21`, one release build, clean tree. The fix was merged there after a verifier PASS (recorded in `brief_verify_m6_dev_runs_rerun.md`).
- **`5_200..=5_299`, rerun after the measurement fix: passed.** `G6.1` and `G6.2a` in 27 of 27 cells; `G6.3a`, `G6.3b` and `G6.4` in every gated cell. Compared with the failed run: 0 unexpected
  differences. `verify_m6_dev_s5200_rerun.json`, SHA-256 `c4ff316b0c3605d440101449eb750c98321ac88b1cc77c561cb54e28106b6c6e`. The failed run stays on record (hash above).
- **`5_300..=5_399`, run once, judged alone: passed**, with the same gate counts. `verify_m6_dev_s5300.json`, SHA-256 `7f5d6ffc586a230d56664e37cef6d8c47eeda0666ebffec62683db13564fd19d`.
- **Observation-first compliance is now tested on these two ranges:** in all 9,000 arms of each run, every probe was checked, none lacked a lock and no arm acted on tick 0.
- **`G6.2b`, reported only:** promotion judgements were completed in 8 of 18 cells of run 1 and 6 of 18 of run 2, with no exclusions. The other cells were not exercised.
- **Nonzero bindings, run 1 / run 2** (dispositions pending, execution §2.1): `action_query_budget_exhausted` 1624319 / 1498478; `candidate_list_truncated` 483197 / 481089;
  `candidate_undecidable` 494624 / 487099; `consolidation_budget_exhausted` 3089 / 2972; `episode_envelope_exhausted` 87555 / 93185; `eval_cap_exhausted` 190445 / 189425;
  `gate_rejected_unpaid` 28 / 35; `lag_deepening_steps` 775860 / 749576; `lag_horizon_bound` 0 / 88; `promotion_apply_budget_rejected` 2 / 1; `refutation_cones_lost` 1371 / 1533;
  `reserve_clipped_count` 95527802 / 95476272; `ring_period_bound` 1 / 0; `sprout_budget_exhausted` 278217 / 282781; `surgery_cap_exhausted` 217 / 171.
- `lag_horizon_bound` was seen only in `C4` in the census. Here it is in `C1` `k4` (Clean 44, 0.01 33, 0.025 11; 55 cases). Cause not established.

## DR #71, 71.22 results

Recorded by Level 1 on 2026-12-25. Ruling, which governs: `scratchpad/m6/chief_verify_m6_confirmation_run.md`. All files named here are in `scratchpad/m6/` (uncommitted).
A passed confirmation does not authorize the holdout.

- **Confirmation, `20_800..=20_899`, run once at `6c06db1`, judged alone: passed** (`handback_verify_m6_conf_judge.md`: tests A, B and D). Clean tree; source
  `071aa6eab0aee5846e4c26c525008392`, the same as both development runs of 71.23. `G6.1` and `G6.2a` in 27 of 27 cells; `G6.3a`, `G6.3b` and `G6.4` in every gated cell; no stop
  rule; 0 blocked sprouts, the only source of exclusions; all 805 tail values finite. In all 9,000 arms no probe lacked a lock.
- **SHA-256:** `verify_m6_conf_s20800.json` `4156c94cb65242295743e2431f5aca77c0c7b9da72ded109df42c73e3bc0f37e`; `.jsonl`
  `3a3853ac6608e3ffcf319d5d50a3ab6e9c76f02941c21d20d6f6eb17794eda54`; `.log` is empty.
- **Exit code:** 0, observed, as reported by the Coordinator. No file records it: the verifier could only infer it, and no handback of the run itself is on file.
- **`G6.2b`, reported only:** judgements completed in 7 of 18 cells, no exclusions. The other 11 were not exercised.
- **Nonzero bindings, 13** (dispositions pending, execution §2.1): `action_query_budget_exhausted` 1621635; `candidate_list_truncated` 481106; `candidate_undecidable` 499316;
  `consolidation_budget_exhausted` 3016; `episode_envelope_exhausted` 88979; `eval_cap_exhausted` 201266; `gate_rejected_unpaid` 35; `lag_deepening_steps` 793505;
  `promotion_apply_budget_rejected` 2; `refutation_cones_lost` 1415; `reserve_clipped_count` 97700516; `sprout_budget_exhausted` 290441; `surgery_cap_exhausted` 196.
- **`lag_horizon_bound` is 0 here.** That does not dispose of the 88 seen in `5_300..=5_399` (71.23), which still blocks `S4`. Triage uses development seeds only.
- **Seal:** merged by fast-forward at `a19f713`, parent `6c06db1`, after the run ended. The bank is closed to all.
- **Breach in the seal commit (ruling, section 11).** The worker moved the bank with `git apply`; its contract allows only editor tools for the holdout registry. The ruling lets the seal
  stand, since its content was audited and the code diff read in full. No redo; not a precedent. **Was `closeout` active at the bank move? Not verified.** The token was checked only after the
  merge, and then only as cleared. The later check says nothing about its state at the move.
- **No seal audit report is on file.** The ruling asked Level 1 to file it; none was found in `scratchpad/m6/`. The PASS rests on the request to Level 2 and on the ruling's reading of the diff.
- **Strict retained baselines at `a19f713`** (`--require-clean --rebuild`): `golden_traces` and all 7 suites, `m2a` to `m5`, passed; exit 0 as reported by the Coordinator.
  Log: `retained_strict_a19f713.txt`, SHA-256 `62e835e8c9da1053e8ba6ca1a545eb2677cc662e46a87f7fe0516737761260c7`. Every counter it prints equals the Phase 4 closing run at `e32fae1`
  (`retained_phase4_close.json`).
- **Gap:** that run saved no JSON, and the log shows neither commit nor tree state. The sign-off rules for `S3` require the JSON, so Level 1 asks for one rerun with `--json-out` before the
  request goes out. The full `cargo test` that the seal brief orders after the merge has no record on file either; the same verifier runs it.

## DR #71, part 4, condensed

Moved from `docs/decision_records.md` on 2026-12-25; only link paths changed. The ruling itself is in [part 4](#dr-71-part-4).

Level-2 Chief Scientist `s2` ruling of 2026-12-25. Verbatim, and it governs: [archive](#dr-71-part-4). It amends a locked gate after counts were seen.

- **71.20 `G6.2` split.** Text: [plan §4.1](../milestone_6_plan.md#41-provisional-gate-matrix--feasibility-dr-71-locks-final-margins-in-phase-5). `S3` and `S4` need `G6.2a`. The growth/removal half keeps its "exercised" rule. Never write that `G6.2` or `G6.2b` passed.
- **71.21 Development runs:** `5_200..=5_299`, then `5_300..=5_399`, on one clean commit, after the audit of 71.20. Each is judged alone at the limit of 7, both must
  pass, never pooled. If the first does not pass, stop and return to Level 2. The 57 min total is accepted.
  Level 1 check of "30 min": the limit is on `t_20`, the time for 20 seeds (smoke: 344 s), not on 100 seeds. The ruling does not mention that `verify-m6` also prints
  an inherited 200-seed projection (3,439 s, `within_30_min_gate: false`); it is no part of `passed`.
- **71.22 Confirmation seal:** one `closeout` commit for `20_800..=20_899`, audited on a branch before the run, merged once it ends (pass, fail or crash). Any start
  consumes the bank. The holdout seal is ruled with `S3`. [Amended](#dr-71-7122-amendment) for `tests/m5_seed_guard.rs`.
- **71.23 First development run failed `G6.1`** (`5_200..=5_299`; stays on record). The check read the lock at the episode end, not before each probe. Only the measurement is
  fixed; then the same range is rerun, and `5_300..=5_399` opens only if it passes. The seal waits for the fix. [Record](#dr-71-7123).

**Confirmation passed 2026-12-25 and is sealed (`a19f713`):** [71.22 results](#dr-71-7122-results), with a contract breach on record. Not authorized: holdout.

## DR #71, part 5

Level-2 Chief Scientist `s3` ruling of 2026-12-25, condensed by Level 1. Full text, which governs: `scratchpad/m6/chief_verify_m6_s3_review.md` (uncommitted). The
ruling cites the record; it ran no test and no seed.

**71.24 Evidence accepted for `S3`, `M6a` only. The holdout is not authorized and needs its own request.** No seed range and no `verify-m6` run is authorized.

- **Basis:** the confirmation at `6c06db1`; the strict baselines at `229178f` (golden traces and 7 suites passed, 0 excluded); between the two, `src/` changed only in
  `src/stats.rs` (seal and comment trims). The record gaps of 71.22 stay on record as they are; no seal audit report is written after the fact.
- **State with every result:** 71.18 and 71.19 stand. The Clean refutation rate rests on `C2` alone (`C1` `k1` Clean refuted 0.726 of eligible seeds, not gated). Under noise
  `G6.3a` gates one cell, `C2` `k1` 0.01, on causal superiority only; no refutation rate under noise is claimed. `G6.3b` shows faster refutation, not fewer
  interventions: in `C2` `k1` Clean, guided used more action ticks than random in 84 of 100 seeds. `G6.2b`: 11 of 18 cells not exercised.
- **Before a holdout request, all six:**
  1. The `src/stats.rs` split is merged and its checks pass: full `cargo test`, strict baselines with `--json-out`. The registry and seed guards stay there, unedited.
  2. `lag_horizon_bound` has a disposition, and each of the 13 counters nonzero in the confirmation has a proposed one that says whether it changes the learner or a
     limit. If any does: back to Level 2, and a fresh confirmation bank is needed.
  3. A test catches wrong masked-reward wiring in `wake.rs` (test-only commit). Today that `G6.1` input rests on code reading.
     Level 1 note, 2026-12-25: merged as `c7ce6ac`; the file is `src/structural/learner/wake.rs`. The verifier's five wiring mutants were each caught. Known limit: the
     comparator-reward check takes `alt_val` and `target_port` from the audit event itself, so it does not check those two fields independently.
  4. `inspect_verify_json.py --tails` reads `verify-m6` tails correctly.
  5. The request says whether any gated verdict uses an `X` arm, since `I` and `X` also differ by masking (execution §4.2).
  6. The draft holdout brief saves the exit code to a file, keeps check D, and has the holdout seal audited on a branch first.
- **Freeze:** only the split and items 3 and 4 may change code or scripts. Anything else returns to Level 2.

**71.24, readiness ruling of 2026-12-25 (Level 2, `s3`). The holdout is still not authorized; `closeout` is not active.** Full text, which governs:
`scratchpad/m6/chief_verify_m6_holdout_readiness.md` (uncommitted).

- **Conditions:** 2-6 met. 1 unmet: full `cargo test` and strict baselines are owed once, on the final commit, before the holdout request. After that commit only Markdown under
  `docs/` may change on `main`; once the seal branch is cut, nothing.
- **Dispositions:** `lag_horizon_bound` and the 13 counters (a), limits kept; `ring_period_bound` (b), M7.
- **Holdout run:** without `--witness-out`; the `S4` witness comes from development seeds and is labelled so. The run needs no token; `closeout` covers only the seal commit and its merge.
- **New limit, state with every result:** in `C2` and `C3` Clean, `k1` and `k2`, arm `I` gave one outcome in all 200 development seeds (11 fields compared, not verifier-checked, cause
  not established). n/n there repeats one outcome, and the planning figures of 71.14 and 71.18 do not apply to it.

**71.24, holdout ruling of 2026-12-25 (Level 2, `S3`): one `verify-m6 --holdout` run on `60_400..=60_499` is allowed, `M6a` only.** Full text, which governs:
`scratchpad/m6/chief_verify_m6_holdout_ruling.md` (uncommitted).

- **Condition 1 met.** The step 1 pass on `283ac86` stands; two devcontainer files changed after it are accepted by name. `m6-final-commit-verify` is closed.
- **Compiler:** a container rebuild moved `stable` from `rustc 1.100.1` to `1.101.0`. Every pass and the confirmation used `1.100.1`, so the holdout is built with `1.100.1`.
- **Roles:** three different fresh verifiers run, judge and audit. The run needs no token; `closeout` covers only the seal commit and its merge.
- **Outcome counts:** the table in `docs/evidence/m6/holdout_request.md`, section 4, replaces the counts of the readiness ruling.

## DR #71, part 2

Level-2 Chief Scientist `s2` ruling of 2026-12-24 at `435e56d`, condensed by Level 1. Full text, which governs: `scratchpad/m6/chief_dr71_ruling_2.md`
(uncommitted). Not blind: all counts were seen first. **`G6.3a` and `G6.3b` are locked as below. `G6.4` was not locked
here; [part 3](#dr-71-part-3) locks it and closes `DR #71`.** No target, `pi_max`, limit or learner changes.

- **71.7 `C1` Clean rate: characterisation.** Target 0.95 and the per-seed conjunction stay. The Clean rate claim rests on `C2` alone; every text must say so.
- **71.8 `G6.3a`.** Superiority keeps all three comparators (twin, `P-W`, `P-S(S-B)`).

  | Part | Gated cells |
  | :--- | :--- |
  | Whole gate: rate, superiority, passive non-inferiority | `C2` `k1`, `k2` Clean |
  | "Causal superiority only" | `C1` `k1`, `k2` Clean; `C2` `k1` 0.01 |
  | Characterisation | everything else, including every Noisy rate and every Noisy passive non-inferiority |

  A superiority-only pass is never "`G6.3a` passed". Print next to it the failed or ungated parts and the passive losses (seeds of 100, `5_000..=5_099` and
  `5_100..=5_199`): `C1` `k1` 21 and 15, `C1` `k2` 2 and 5, `C2` `k1` 0.01 15 and 17. Report the Noisy rates; do not call them low for being ungated.
  M6 has no whole Noisy `G6.3a` gate: no text may claim H10 confirmed under noise.
- **71.9 `G6.3b`.** Gate `ticks_to_refutation` on `C1` `k1`, `C2` `k1`, `k2` Clean, and `C2` `k1` 0.01, `k1` 0.025, `k2` 0.01; report with and without the
  seeds where `I-Rand` acted before the twin's lock. Causal loss and action ticks: characterisation.
- **71.10 `G6.4`: one `C3` run on `5_100..=5_199` approved, before any lock.** All nine cells, all stage 4a arms, code identical to `9d6123a`. This amends 70.19
  and plan §2.2(2). It stands whatever it shows; ranges are never pooled. Rule, fixed before the run:
  1. Candidates: `k1`, `k2` Clean; `k1` 0.025 and `k2` 0.01.
  2. Characterisation whatever it shows: `k1` 0.01 and `k2` 0.025.
  3. A candidate gates only if its rate test and both non-inferiority tests meet 99% in both ranges, inside the full `k1`, `k2` family of its stratum, and it
     is "exercised". Otherwise it is characterisation; no other cell replaces it.
  4. The stratum audit over the remaining cells must also reach 99% in both ranges. If not, return to Level 2; do not shrink the set.
  5. Clean: a wrongful refutation of an exact law stops the lock and goes to Level 2 (plan §5(3)); one of an inexact law follows 71.1.

  Unscorable refutations are never correct and never wrongful. Also count the seeds with a scored wrongful or an unscorable refutation: 7 or more in a Noisy cell
  is "undecided" and returns to Level 2 (7 holds for live refutations only). The run alone locks nothing; a short Level-2 lock ruling follows.
- **71.11 Split (70.12(2)).** `M6a` = `C1`-`C3`, `G6.1`-`G6.4`, on the registered M6 banks. `M6b` = `C4`, `G6.5`: own plan and fresh disjoint banks, approved by
  Level 2 before any `C4` confirmatory run. Stored `C4` data stay exploratory; `C4` units leave the `M6a` confirmation and holdout. `M6a` may not claim H10 item 4
  (active queries), and its `S4` must list `M6b` as open. The order of `M6b` and M7 is ruled at that `S4`.
- **71.12 Tail bounds:** accepted with three changes, table below. Gated keys follow 71.8-71.10. A key with no data is a missing item, not a pass.
  `verify-m6` must emit the keys absent from the census JSON: `g61_self_intervened_reward_abs_max`, `g61_action_port_scored_max`, `g62_adv_controls_failed`,
  `g63a_passive_regret_vs_oracle_p95`, `g64_early_corroboration_ticks_p95`, `g64_min_refuted_hypothesis_bits` (the two `g65_*` ones go to `M6b`).
- **71.13 Counters: all (a), census only** ([execution §2.1](../milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4)). The two lock-guard
  counters only withhold a lock: that protects against wrongful probes but can cost power, so do not write "safe" without it. `DR #59` and `#63` are not M6
  evidence. If a gated cell fails on the development bank, run a paired relaxation of the search and budget limits there before naming a cause.
- **71.14 n/n: accepted as a measured baseline, risk recorded.** 100/100 in each range meets plan §4.2(3) at the observed rate; it does **not** show 99% power. Planning figure, not a result: with a Jeffreys
  prior on the 200 `C2` Clean seeds, a new 100-seed bank is 100/100 with chance about 0.82, and confirmation and holdout together about 0.71 (uniform prior: 0.67 and
  0.50). The conjunction is not relaxed. One failing `C2` Clean seed on `5_200..=5_399` stops the work and returns to Level 2 before the confirmation bank is
  opened; one on confirmation or holdout is a failure and is reported as one.

| Tail keys (71.12) | Bound |
| :--- | :--- |
| `sprout_blocked_max_nodes`; `g61_max_tick_diff`, `g61_self_intervened_reward_abs_max`, `g61_action_port_scored_max`, `g61_pre_action_digest_mismatches`, `g61_observation_first_violations`, `g61_promotion_gate_unaccounted`, `g61_unpaid_promotions_live`; `g62_adv_controls_failed`, `g62_refuted_spurious_resprouts`, `g62_refuted_spurious_promotions`, `g62_counterexample_buffer_evictions` | 0 |
| `consolidation_budget_exhausted` | 0 with consolidation off; else reported |
| `g61_max_conservation_err`; `g61_raw_ratio_i_max`, `_p95` | `<= 1e-11`; `<= 1.0` |
| `g63a_causal_kt_advantage_vs_ps_hl_lcb`, `_vs_pw_hl_lcb` | `> 0` where superiority is gated |
| `g63b_speedup_refutation_hl_lcb`, `g63b_paired_p_value` | `> 0`; `<=` Holm alpha, on gated cells |
| `g64_wrongful_refutations_total` | Clean, exact laws: 0. Noisy: below 7 seeds, live only, plus the "undecided" rule of 71.10. The 10-seed form needs stored verdicts for replay exclusions |
| `g64_passive_regret_diff_p95`, `g64_causal_regret_diff_p95` | `<= delta_NI` (`1e-9` Clean, 0.05 Noisy); part of the non-inferiority test in `verify-m6` too |
| `g64_min_refuted_hypothesis_bits` | `>=` the computed `4 + log2(inputs * outputs)` (7.169925 on `C3`, not 7.17); "no refutation" if none |
| every other key of plan §4.3 | reported, not enforced; the audit tests the rates |

**Order:** this record; the `C3` run, power table and a fresh verifier; the `G6.4` lock ruling, which closes `DR #71`; then the `verify-m6` brief, with the open test that
`j` never restarts. Not authorized: golden re-blessing, guard edits, push.

## DR #69 (rows 69.1–69.8)

Level-2 Chief Scientist `s2` ruling of 2026-12-22, recorded verbatim (only Markdown layout changed). The plan and execution edits it orders are applied in those documents. "This directory" below is the Chief Scientist's scratch directory; its scripts are not committed.

Status of figures: `h*`, latencies and simulation rates below were recomputed by the Chief Scientist in
`check.py` and `corr.py` (this directory; closed form and synthetic Bernoulli streams, no learner runs). They
are not verifier-checked. `L(H)` = 7.17 bits for a one-wire cone is the packet's figure and was not re-derived.

**69.1 Trigger input (Q1).** Arm `I` may not read the clean target. The trigger compares the port's prediction
with the observed `y`. One trigger serves every arm, including the tick at which `X` forks.
`PortLockTracker` on the clean target stays as a census label only. A "comparator that agrees" is no longer an
alternative trigger. Masked ticks are skipped: they are neither a match nor an error. The `DR #70.14` definition
is unchanged, but "the tick where `I` first becomes eligible" now means this trigger, so Noisy `F1` and the
eligible counts must be re-read (69.3). Clean is unaffected by the change of input.

**69.2 Lock law (Q2).** For port `p`, over scored ticks since the last evidence reset:

```text
S_t  = max over starts s <= t of  sum_{i=s..t} [ log2 p_H(y_i) - log2 2^-k ]
p_H  = existing q_hat form, counts started at s: (M + 1/2) / (n + 2^k / 2) on the predicted symbol,
       remaining mass uniform on the other symbols
lock when S_t >= h*(k) and growth_criterion_met == false on the current W_diag(k) window,
       for every lag band the learner itself searches (progressive_lag_bands, up to deepening_max_lag)
h*(k) = k*W + sum_{i=0..W-1} log2( (i + 1/2) / (i + 2^k/2) ),  W = W_diag(k)
```

- `h*` = 60.17 / 118.15 / 470.66 bits at `k` = 1 / 2 / 4. Compute it; do not store the decimals.
- Counts must restart at `s`. With one running count, an earlier bad stretch lowers `p_H` and can delay the lock.
- Consequences: an error-free run of `W` always locks at its `W`-th tick, because its window has `zero_error`, so
  the guard passes. The lock is therefore never later than the streak rule on the same input. It never comes
  before `W` scored ticks after a reset. It can come earlier than the streak rule only when the run contains errors
  (one error at `k` = 1: 72 ticks from the start of the run).
- Reset only on a refutation at `p`. Structural edits do not reset it.
- False-lock bound: `P(lock by T) <= T * 2^-h*` if the target is uniform given the past. For a non-uniform target
  there is no such bound. There the lock claims only that passive learning has no admissible step left, not that `H`
  is true. The truth of `H` is decided by 69.4, whose bound does not depend on the lock.
- `h = k*W` is rejected: it fails `DR #70.13(i)` on a fresh error-free run.

**69.3 Replay, required before the Phase 3 brief.** Harness only. Run the 69.2 trigger beside the old label on the
Phase 1 seeds (`5_000..=5_099`), then rerun the census with the `X` fork at the new trigger. Decision rule, fixed now:

- (a) No Clean seed may lock later than under the streak rule. A violation is a defect.
- (b) No Clean seed may lock a law that makes any error on the frozen Clean passive roll-out, unless the streak rule
  also locks an inexact law on that seed. A violation rejects 69.2.
- (c) Clean seeds that lock earlier on an exact law are accepted. Use the re-read `F1`-`F3`.
- If (b) fails, fall back to the error-free streak of `W` on the observed `y`. Its mean wait at `q` = 0.01 / 0.025 is
  132 / 497 ticks (`k` = 1), 199 / 1797 (`k` = 2), 3397 / 2.4e6 (`k` = 4), against 1280 wake ticks. So `k` = 2 at
  `q` = 0.025 and both Noisy `k` = 4 cells would then be non-gating.
- Open until the replay: whether the growth guard blocks laws wrong on a small share of Clean ticks, and whether it
  stays quiet under noise. `k` = 4, `q` = 0.025 stays non-gating until then (`DR #70.9`).

**69.4 Refutation law (Q3).** `r_lo` is not needed. Test the claim that intervention does not lower the match rate
of `H`. Count matches only: `(M_p, N_p)` on passive ticks and `(M_d, N_d)` on do-ticks, both since the test of `H`
began. A do-tick is a tick on which a tap in the support of `H` reads an overridden sample.

```text
KT(M, N)  = log2 [ Beta(M + 1/2, N - M + 1/2) / Beta(1/2, 1/2) ]
Lambda    = KT(M_p, N_p) + KT(M_d, N_d) - max_{theta_d >= theta_p} log2 [ Bern(M_p, N_p; theta_p) Bern(M_d, N_d; theta_d) ]
            (separate empirical rates if M_d/N_d >= M_p/N_p, otherwise one pooled rate)
refute    when Lambda >= L(H) + log2( j (j + 1) )      j = 1, 2, ... index of the test on this port in this episode
corroborate when the same Lambda, with M_d replaced by N_d - M_d, reaches the same threshold
```

- Basis: the maximised null likelihood is at least the true one for every pair of rates in the null, so Ville applies to
  passive and do-ticks jointly. No calibration of `q_hat` is assumed.
- Re-opened tests: `sum_j 1/(j(j+1)) = 1`, so all tests on one port in one episode together have
  `P(false refutation) <= 2^-L_min`, with `L_min` the smallest `L(H)` tested. `H` and `L(H)` are taken with every `Split`
  bypassed (as in 69.6). A change that leaves this law on the port keeps its counts, `j`, threshold and verdict. Any other
  change opens test `j + 1` with fresh counts (70.20).
- **Spacing (required).** The bound needs independent match indicators. A law that reads several noisy symbols of one
  channel makes correlated errors. On synthetic streams with 6 noisy reads the false-refutation rate was 0.13-0.15
  against a bound of 0.007; with 1 or 2 reads it was within the bound. So count a tick for `H` only if at least `s(H)`
  ticks have passed since the last counted tick, where `s(H) = 1 +` the largest lag between two reads of the same channel
  by `H` (the target is a read at lag 0). A one-wire `A -> B` cone has `s = 1`. The choice of tick may not
  depend on its outcome. Then no noise symbol enters two counted ticks. A cone that holds observations in unbounded state has no
  finite `s`: it is not tested, and `refutation_span_unbounded` counts it as a failure, not an exclusion.
- Remaining assumption: a constant match rate per regime. The Phase 2 synthetic test must include multi-tap laws.
- Clean: a true law matches every do-tick, so `Lambda <= 0` and it is never refuted. A law that misses every probe is
  refuted after 2 to 3 counted probes at 8.17 bits with `N_p >= 64`.
- `G6.4`: sufficient. At most three scored ports on `C3` give `<= 3 * 0.007 = 0.021` per Noisy seed, against 0.15
  allowed by the provisional target. This depends on the packet's `L(H)`; Phase 2 must compute it from `circuit_code_bits`.
- Corroboration by swapping `p_H` and `p_alt` is withdrawn. The KT alternative also learns "always matches", so it
  needs about 6600 matching probes for 7.17 bits. The replacement tests against "the target ignores `c`". It counts
  only do-ticks where `H` predicts a change from its value at the predicted natural input. Its bound is exact only when port `c`'s
  natural value is predicted correctly; an error there costs power, not soundness.
- **Defect in plan §2.1(3), Query Type 2:** it picks `a*` different from `x_c(t)`. The action is applied before frame `t`
  is emitted (`InteractiveNoisyEnvironment::step_frame`), so the learner never sees `x_c(t)` on a do-tick. Use port
  `c`'s own prediction. If port `c` has no driven prediction, probe any `a*` and do not count it for corroboration.

**69.5 Counterexample capacity (Q4).** The enumerator bound in `DR #70.13` (26 / 195 / 3510 per `(p, c)`) is superseded.
Store one entry per refutation, not one per enumerable hypothesis. Each refutation resets the lock evidence (69.2), and a
new lock needs at least `W_diag(k)` scored ticks. So port `p` has at most `floor(T_wake / W_diag(k))` refutations by wake
tick `T_wake`: 20 at `k` = 1, 2 and 10 at `k` = 4 for 1280 ticks. This holds for multi-tap cones, two-source motifs and
repeated sprouts, because it counts refutations, not hypotheses. The fallback trigger (69.3) obeys the same bound.
Capacity is that number per scored port. `counterexample_buffer_evictions` must be 0; any eviction is a defect. The packet's
two-context argument is correct for functions of `A` alone, but it is not needed.

**69.6 Entry content and exclusion rule (Q5).**

- An entry holds every tick of the refuting test, matches and misses, its `W_obs(k)` input context, and the
  `deepening_max_lag + 1` ticks after the last probe (`t+1..=t+L+1` for an override at `t`; tap `tau` at tick `u` reads frame
  `u-1-tau`), so that every variant up to lag `L` also meets the last overridden input (70.16).
  Keeping only misses would select corrupted symbols and void the bound.
- No exact-match gate. A candidate `H'` is excluded if and only if the 69.4 law refutes it on one stored entry, with its
  own passive counts from passive replay, its own `L(H')` and `s(H')`, and `j` = the entry's index. If `H'` predicts the same as
  the refuted law on every unmasked test and tail tick of that entry, the smaller of the two code lengths is used (70.21). A cone with the same
  signature as the refuted one is excluded by the stored verdict. Signature and `L(H')` are both taken on the cone with every
  `Split` bypassed: each reader connects to the `Split`'s source, and hops add up (70.17).
- A variant with a longer code that makes a different prediction may survive the gate. It must then lock again and face its own probes.
- The rule binds every edit, removals included. A removal that would leave an excluded law removes that law's cone as well.
  `adv_act_6` and `G6.2` count excluded hypotheses that become live by any route: re-sprout, promotion or removal (70.21).
- The rule is the same for Clean and Noisy, and for `S-A` and `S-B`.
- Every tick on which any tap up to `deepening_max_lag` could read an overridden sample is tagged and kept out of the
  passive `FactBuffer` and the S-B statistics, not only the probe tick.

**69.7 `max_ring_period` (Q6).** Keep 6. Disposition (b): owner Chief Scientist, at the first Charter v4 milestone
pre-registration (M7). M6 generators draw `P <= 6`, so the bound cannot hide a true M6 law, and changing it would re-bless
retained suites with no M6 benefit. Decouple the environment: `PeriodicPattern::draw` must read its own
pre-registered range constants (2 and 6), not `GrowthConfig`, so a later search-bound change cannot alter a registered task.
Output must stay bit-identical. Phase 4 attributes the M6 bindings.

**69.8 Ports, masking, efference (Q7).** Plan §2.1(1)-(2) is locked with three amendments.

- Efference `BoundaryIn` inputs exist only on query tasks (`C4`), for every arm. On `C1`-`C3` the realised value
  already arrives on `BoundaryIn(c)`.
- They land with the other `C4`-only code, last in Phase 3 (`DR #70.12`), not in Phase 2.
- Masked ticks are also withheld from port `c`'s residual diagnostics, growth targets, lock evidence and match counts.

**Open items:**

| Item | Evidence needed | Blocks |
| :--- | :--- | :--- |
| 69.2 guard on Clean and Noisy | The 69.3 replay | Phase 3 brief, not Phase 2 |
| `k` = 4, `q` = 0.025 as a gate | The 69.3 replay, then Phase 4 | `DR #71` |
| `L(H)` in code units; bound with multi-tap laws | Phase 2 unit test | Phase 2 exit |
| Signature injectivity: delay taps, loop targets (70.15) | Phase 2 unit tests | Phase 2 exit |

## DR #72

Level-2 Chief Scientist `s4` ruling of 2026-12-25 on the [first request](../evidence/m6/s4_request_m6a.md), condensed by Level 1. Full text, which governs:
`scratchpad/m6/handback_chief-m6-s4.md` (uncommitted), SHA-256 `e23634836eab0f51dfd529fe1784cd4306e6f0c397a9209b098ee3703a484ffd`.

**`S4` for `M6a` is refused on this request; the holdout evidence is accepted.** The ground is not scientific: sign-off evidence is incomplete and may not be waived.
`G6.1`, `G6.2a`, `G6.3a`, `G6.3b` and `G6.4` passed on `60_400..=60_499`, with the limits below. A short second request is needed. `M6b` is neither started nor approved.
`W7_BASELINE` stays open: the strict pass at `283ac86` is valid for the holdout run, but the seal `b5472c0` changed code after it. One pass on the final closeout commit is enough.

**Six answers:**

1. **Limits.** Judge J's file stays as it is. Use this wording from now on; limits 2 and 3 of the request's section 2 also stay:
   > 71.18, 71.19 and 71.24 apply. Holdout `G6.4`: 100/100, 100/100, 77/77 and 67/68, over eligible seeds in which `I` acted (77 of 77; 68 of 69). This does not show 99% power. "Holds under noise" only when naming `C3` `k1` 0.025 and `k2` 0.01. The Clean refutation rate rests on `C2` alone; `C1` `k1` Clean, not gated, refuted 0.663 of eligible seeds. Under noise `G6.3a` gates only `C2` `k1` 0.01, on causal superiority; no refutation rate under noise is claimed. `G6.3b` shows faster refutation, not fewer interventions: in `C2` `k1` Clean, guided used more action ticks than random in 87 of 100 seeds. `G6.2` and `G6.2b` are not claimed as passed; 14 of 18 `G6.2b` cells were not exercised. No H10 claim under noise, and none on active queries. Every solve rate is a rate at this compute cap.
2. **Corrections (request, section 3): accepted**, recounted by Level 2. 71.18 stands for the earlier runs.
3. **`M6a` has its own `S4`** (71.11). The second request lists `M6b` as open and proposes the order of `M6b` and M7. Execution §4, Phase 7: "`M6a` closed, `M6b` open", not "`M0`–`M6` complete".
4. **Bindings: covered, all (a).** Widen the `lag_horizon_bound` row of execution §2.1 from `C1` `k4` to `C1`: 2 holdout events, seed 60454, `C1` `k1` Noisy 0.025, arms
   `X-U` and `X-O`, both unsolved; `I` is not affected. The trigger stays an M7 question.
5. **Witness: one run**, on the closeout commit: `verify-m6 --banks 5 --seed-offset 5200 --seeds 20 --witness-out <path> --output <path>`, both paths in `scratchpad/m6/`.
   The attainment summary carries "development seeds, not holdout evidence", the commit and the SHA-256.
6. **Compiler: pin `1.100.1`.** `check_retained_baselines.py` fails on another `rustc_version`, with a self-test; `inspect_verify_json.py` should print it. A move to
   `1.101.0` is its own commit with its own strict pass.

**Eight items gate `S4`:**

1. The compiler pin and check (answer 6).
2. Clippy and format pass on the pin. The `gates.rs:194` lint fix is allowed as its own commit; it does not gate.
3. `explore-m6` deleted, `5_000..=5_199` retired. The `C4` generator and its tests stay; if `C4` code would have to go, stop and return to Level 2.
4. `m6` in the retained baselines: standard tier `5_200..=5_299`, 5 x 20, the five gates at their locked thresholds; `G6.2b` reported only.
5. On the final closeout commit, clean tree, by a verifier: full `cargo test`, then `check_retained_baselines.py --require-clean --rebuild --json-out
   docs/evidence/m6/retained_baselines_closeout.json`. 8 suites and golden traces pass, 0 excluded.
6. The `m6` run of item 5 gives the same per-seed outcomes (check E fields) as `verify_m6_dev_s5200_rerun.json`. Any difference returns to Level 2.
7. Execution §2.1 complete: holdout counts with task and arm, and a disposition pointer for every `(suite, counter)` pair in the closeout JSON. A pair without one returns to Level 2.
8. The witness, the attainment summary and the record updates; a verifier checks the summary's figures against the archive.

**Freeze and tokens:** the freeze is lifted only for items 1-4 and the lint fix, in separate commits, golden traces passing at each. After the closeout commit only Markdown under
`docs/`, the closeout JSON and the witness JSON may change. `closeout` covers only the item 3 and 4 commits and their merge; `golden_traces` and `size-budget` are not granted.
The only seed runs allowed are the closeout pass and the witness run; no holdout or confirmation seed.

**Not rechecked by Level 2:** J's check E counts and the `m2a`-`m5` dispositions. Not known: whether clippy passes on `1.100.1`.
