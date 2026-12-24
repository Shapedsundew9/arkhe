# Decision Records (DR #68 onward; DR #1–#62 archived, DR #63–#67 in git history)

Each row records a design decision and its rationale. Rows #1–#50 are in [decision_records_m0_m4a.md](archive/decision_records_m0_m4a.md), #51–#56 in [decision_records_m4b.md](archive/decision_records_m4b.md), #57–#62 in [decision_records_m4c.md](archive/decision_records_m4c.md), and #63–#67 are retained in git history (up through tag `MILESTONE_5_COMPLETE`). Active records begin at #68.

| # | Topic | Earlier Baseline (v1/v2) | Direction (v2/v3) | Why |
| :--- | :--- | :--- | :--- | :--- |
| 68 | `M5` `S3` Single-Shot Holdout Authorization (`60_300..=60_399`), Immediate Seal, Phase 7a Cleanup & `S4` Closeout (§2.4, §2.8, §7, Rules 5/6/7) | `2b8d9eb` sealed `M5_Confirmation` (`20_700..=20_799`, `allow_with_flag: false`) after dev (`4_200..=4_399`) and confirmation (`20_700..=20_799`) passed all gates, and passed clean `check_retained_baselines.py --require-clean` (`m2a`–`m4c` `32/32` gates, `golden_traces` PASS, `4ed54d0f7571ab094736c44e83dd7e17`); `M5_HOLDOUT` (`60_300..=60_399`) awaited single-shot execution, sealing, `explore-m5`/`LegacyFixedScaffolding` retirement, and Rule-5 reconciliation | **`S3` AUTHORIZED & EXECUTED (`2026-12-14`); `S4` APPROVED & `M6` AUTHORIZED (`2026-12-18`, Level-2 Chief Scientist):** **(1) `S3` & holdout on clean `2b8d9eb` (`4ed54d0f7571ab094736c44e83dd7e17`, `git_dirty=false`):** [`verify_m5_holdout_60300_60399.json`](evidence/m5/verify_m5_holdout_60300_60399.json) (`sha256=3f00daa39e2cb4299a8e615ff44962b9c52188927f80461431db6d16d22f9207`, `4398.49s`) passed all 6 gates (`G5.1` `5700/5700`, `G5.2` `200/200`, `G5.3a` `2400/2400`, `G5.3b` `1400/1400`, `G5.4` `200/200`, `G5.5` `400/400`), `PairedEffectAudit` (`Clean 38/38,24/24`; `Noisy 32/32,20/20`), `excluded_cases=0`, `sprout_blocked_max_nodes=0`, and `112` finite tail maps. **(2) Witness:** [`reusable_axiom_m5_trunc_witness.json`](evidence/m5/reusable_axiom_m5_trunc_witness.json) (`TRUNC:RhythmRecombination:k4->k1:clean`, seed `60300`, `speedup_ac=36`) re-verified in [`tests/m5_trunc_lifting.rs`](../tests/m5_trunc_lifting.rs). **(3) Seal & Phase 7a cleanup:** `60_300..=60_399` and retired `4_000..=4_199` permanently closed (`allow_with_flag: false` in [`src/stats.rs`](../src/stats.rs)); `explore-m5` and `LegacyFixedScaffolding` deleted; `"m5"` wired into [`retained_baselines.json`](retained_baselines.json) and [`check_retained_baselines.py`](../scripts/check_retained_baselines.py). **(4) Rule-5 dispositions:** `DR #63(b)`/`#64` discharged; `eval_cap_exhausted` (`666`/case on passing `G5.4`), `candidate_list_truncated`, `lag_horizon_bound` take **(a)**; `ring_period_bound` (`T2_MultiView:k4`/noisy) takes **(b)** (owner Chief/Senior Scientist, `M6+`). | Verifies `H9` on untouched single-shot holdout with full Rule-5 reconciliation and permanent seed closure; `S4` closeout ratified (`2026-12-18`) |
| 69 | M6 interventional design lock (`s2`, 2026-12-22) | Plan §2.1; execution §2 requirements (`DR #70.13`) | **Ruled, rows 69.1-69.8: full text in [DR #69](#dr-69-rows-691698) below.** | See each row. |
| 70.1 | `C4` `X-dB` order `d_q = 1` | Plan §2.2(1): order `W_obs(k)` (infeasible); code `c88273d`: order 1 | **Ratified as symbol coverage only; packet option (b) (`n = 3, 2, 1`) rejected as written.** Read `C4` `F3` and `F4` from `X-U` alone; an `X-dB` failure is not evidence. If the go/split packet would rest on `C4` failing `F3`, first run `X-dB` at the derived order: least `n` with `2^(k(n-1)) > max(max_ring_period, deepening_max_lag) = 12`, so `n = 5, 3, 2` for `k = 1, 2, 4` (code fix + `C4` rerun). Plan §2.2(1) amended. | On the order-1 cycle `q_t - q_(t-d) = d` for every `d`, so two wrong laws fit `X-dB` exactly at every `k` and `P`: query-blind `O(t+1) = O(t+1-P) + P` and lag-aliased `s(t) + q_(t-d) + d`. Option (b) keeps `n = 1` at `k = 4`, so it keeps both. The aliases are derived, not observed in a run. **Record amended 2026-12-23 (Chief Scientist):** the order law `n = 5, 3, 2` stands. An earlier ruling of 2026-12-21, unknown to this one, proposed a tape covering every joint (phase, query) context. That tape is rejected: it has `q_(t+P) = q_t + 1`, so the query-blind law `O(t+1) = O(t+1-P) + 1` fits it exactly. Its coverage aim is valid. In a probe (Python copy, `P = 2..6`, not verifier-checked) the ratified tape covers all (phase, query) pairs at `k = 1, 2`, but only 46/64 at `k = 4`, `P = 4`; the rotation and relabelling of 70.11 cannot fix that. Phase 4 reports `k = 4` `X-dB` by `P`. Phase 2 adds a coverage test for `k = 1, 2`. No rerun: an `X-dB` failure is not evidence (70.11). |
| 70.2 | Two Noisy `q` levels (36 cells) | Plan §2.2(2) | **Ratified.** Report `q = 0.01` and `q = 0.025` separately; never pool. | As ruled. |
| 70.3 | Noise-free `C4` query echo `Q` | Plan §2.1(1) | **Ratified.** | `step_frame` also keeps overridden channels exact, so `C1`–`C4` agree. |
| 70.4 | `C4` causal loss on `O` only | Plan §3.3(2): all observation channels | **Ratified.** Plan §3.3(2) amended to all non-action observation channels (`O`). | `Q` is a random action tape. |
| 70.5 | `C3` identity `h`, `g(x) = x + 1` | Phase 1a choice | **Ratified.** Never pool the passive `C2` and `C3` rows. | Their passive streams are identical, so the rows are not independent. |
| 70.6 | Recovery criterion (`true_mechanism_recovered`) | Clean-input roll-out starts from the noisy last frame and live registers | **(a) accepted, bias bound corrected.** Clean decides `F2` and `F3`. Noisy `F3` is a lower bound: do not rule on a Noisy `F3` failure without fix (b). Fix (b), with a derived warm-up, is required before the Phase 4 census. | A law reading `m` noisy context symbols loses up to `1-(1-eps)^m`: `m = 2` on `C2`, but `m >= P` for a lag-`P` law on `C1`/`C4` (up to 25% at `P = 6`, `k = 4`, `q = 0.025`). Noisy `F2` is biased high: a true law reading noisy inputs still shows regret against the clean oracle. |
| 70.7 | `F4` variant count | Execution §2 `UMQ-M6-3`: buffer sized from `F4` | **Ratified as descriptive only; it may not size the buffer.** Report `X` `F4` beside the passive count. `DR #69` must derive capacity from the enumerable lag and `g` variants. Execution §2 amended. | `X` forks at the lock tick, `F4` counts only cones holding a lock, and do(A) breaks spurious locks, so `X` `F4` on `C1`/`C2` should sit near 1 by construction. |
| 70.8 | Sleep arms' 1280 wake ticks | Plan §3.2 | **Ratified.** Decide `F1` on `P-S(S-A)`, not on `rate_pooled`. | `P-S(S-A)` is the twin of `I` and parent of `X`. `P-W` vs. `P-S` also differs in wake exposure. |
| 70.9 | Lock definition under noise | Plan §2.1(3) | **(a) ratified: definition kept.** `k = 4`, `q = 0.025`: plan §5.1(a) does not apply, and `F3` is descriptive only. `k = 4`, `q = 0.01`: read `F1` against its 0.927 sleep ceiling. In both cells also report passive `final_sensitive_to_a`. `DR #69` must address the trigger. | At `q = 0.025`, `X` forks from `S-A`, so `F3` covers at most ~11.3% of seeds, a selected set. `I` uses the same lock trigger, so a gate at `k = 4`, `q = 0.025` has no Rule-9 basis without a noise-calibrated trigger. |
| 70.10 | `C4` partial `F3` recovery | Plan §5.1(c): "fails on every `X` schedule", no number | **Not a §5.1(c) failure at any `k`.** §5.1(c) is an existence test: a cell fails only with zero recovered seeds over all its schedules. No `C4` cell is at zero (Clean, either schedule: 77/90/44 of 100). `F3` shows that the law is learnable; it does not support a rate. Whether a gate rate is reachable is a separate Rule-9 question (70.12). | `F3` was registered as "any schedule learns the true mechanism". A rate cut-off chosen now would be post hoc. The same reading applies to `C2` Noisy, which also recovers only partly. |
| 70.11 | `C4` `X-dB` at the derived order | `DR #70.1` | **Order law kept. `X-dB` recoveries now count for `F3`; its shortfall against `X-U` is not evidence against `C4`.** The 17 seeds lost at `k = 4` Clean change no ruling, and their cause stays undiagnosed. Phase 4 diagnostic, non-blocking: a per-seed cyclic rotation and symbol relabelling of the same sequence, which keeps every length-`n` word. | At `k = 4` Clean, `X-U` alone recovers 23 seeds and `X-dB` alone 1. Every seed gets the same tape from index 0. That tape is the lexicographic sequence `0 0 1 0 2 0 3 ...`: 16 of its first 32 queries are 0, against 2 expected under `X-U`. Hypothesis, untested: the query-blind incumbent stays rewarded on those ticks. |
| 70.12 | Go / revisit / split | Plan §5.1, §5.6 | **`C1`-`C3`: go. `C4`: Phase 2 opens as exploratory. No split now.** `G6.5` has no absolute target until `DR #71`. (1) `C4`-only code (`QuerySymbols` path, efference inputs, coverage query) lands in separate commits after the `C1`-`C3` path is green. If `DR #69` or Phase 3 finds it cannot be separated, return for the split then. (2) At `DR #71`, a `C4` cell may be gated only if arm `I` in Phase 4 meets the existing plan §4.2(3) power rule at a target with a Rule-9 basis. If no confirmatory `C4` cell (`k = 1, 2`) does, split: `M6a` (`C1`-`C3`, `G6.1`-`G6.4`) proceeds on the registered M6 banks, and `M6b` (`C4`, `G6.5`) gets fresh disjoint banks. (3) No target may be lowered to an observed rate to make a cell pass. | `F1` and `F2` hold for `C1`, `C2` and `C4` on Clean; `C3` headroom is 0 by design. §5.6 is not triggered, because `F3` has not failed (70.10). `X` is not a ceiling for `I`, which can prune the refuted incumbent and `X` cannot. The §5.6 concern (late discovery) is met by (1) and (2). |
| 70.13 | `DR #69` inputs | `DR #70.7`, `70.9` | **Requirements set; `DR #69` locks the laws.** See section C of the ruling, copied into execution §2. The stale `F4` wording is corrected with this ruling. | Plan and execution disagree with `DR #70.7` (Rule 5), and the `DR #69` author reads them first. |
| 70.14 | `G6.3a` denominator and `C2` Noisy support | Plan §3.3(3), §4.1: denominator unstated | **The `spurious_refuted` rate is taken over eligible seeds:** those whose twin `P-S(S-A)` holds the spurious lock at the tick where `I` first becomes eligible to act. Eligibility is read from the twin, never from `I`, and is valid only under `G6.1` digest identity. Other seeds are `spurious_absent`: neither success nor failure, always reported as `n_eligible / N`. The Clean per-seed conjunction runs over a seed's eligible tasks. The paired tests on `L_eval_causal` keep all `N` seeds. `DR #71` computes power at the eligible `n`. Targets are unchanged and provisional; `C2` `k = 1` Noisy is recorded as lacking support at 0.80. Phase 4 reports refutation (zero sensitivity to `A`) and re-learning (causal KT) separately. | Without a pre-action lock, `spurious_refuted` is false for every learner, so over all seeds the rate cannot exceed `F1`: `C1` `k = 1` Clean is 87/100, 99% upper bound 0.942, below 0.95. Eligibility is fixed before the first action, so conditioning on it adds no selection by `I`. Conditioning does not rescue `C2` Noisy: among eligible seeds the best `X` recovers 53/83 and 47/72 at `k = 1` (99% upper bounds 0.769 and 0.790), 52/73 and 50/70 at `k = 2` (0.838 and 0.842). |
| 70.15 | Cone-signature tests (`s2`, 2026-12-23) | A condition of the 2026-12-21 ruling, dropped on 2026-12-22 | **Approved; condition reinstated as a Phase 2 exit requirement.** Test `cone_signature`: cones that differ only in an `A` delay tap (edge hops; `Delay` nodes) must have different signatures. If they do not, fix it and rerun `F4` on all cells. Also test loops that close on different nodes. If those collide, fix it before 69.6 uses the signature; no rerun, because `F4` is descriptive (70.7). **Amended (70.17):** 69.6 compares signatures with `Split` bypassed; the same tests must pass on that signature. `cone_signature` and `F4` keep `Split`; no rerun. | 69.6 excludes hypotheses by signature, so a collision would exclude a hypothesis that was never refuted. By reading, delay taps differ, but `^` does not name the loop target. |
| 70.16 | Counterexample tail (`s2`, 2026-12-23) | 69.6: `L` ticks | **`L+1` ticks; 69.6 amended.** | A lag-`L` tap reads an override at `t` on tick `t+L+1`. |
| 70.17 | `Split` in the exclusion rule (`s2`, 2026-12-23) | 69.6: signature and `L(H')` include `Split` | **Both ignore `Split`; 69.6 and 70.15 amended. A tightening.** The live 69.4 test is unchanged. | A refuted law regrew behind extra `Split` nodes (`C2` `k` = 2 Noisy, tick 339). |
| 70.18 | Consolidation in M6 arms (`s2`, 2026-12-23) | Off in every M6 arm; plan §2.2(2), `G6.2` count promotions | **Approved with changes: on only in the promotion-safety units.** Full text in [DR #70.18-70.19](#dr-7018-7019) below. | `admits_promotion` never runs in an M6 arm, so "0 promotions" is vacuous. Enabling alone is not enough: small cones may offer no macro to promote. |
| 70.19 | Phase 4 before the `C4` code (`s2`, 2026-12-23) | Execution §4: Phase 4 follows all of Phase 3 | **Approved with changes: stage 4a is `C1`-`C3`; stage 4b is `C4` plus promotion safety.** `DR #71` waits for 4b, or for a Level-2 `M6a`/`M6b` split. Full text below. | 70.12(1) already puts `C4` code after `C1`-`C3`, and the seed ranges are disjoint. |
| 70.20 | `Split` in the live test (`s2`, 2026-12-23) | 69.4: any structural change restarts the test; `L(H)` includes `Split` | **Both ignore `Split`; 69.4 amended.** Replaces "the live 69.4 test is unchanged" (70.17). Ruled after seeing `0..=19`. | `Split`-only changes caused 190/265 (`I`) and 191/265 (`I-Rand`) of lost tests. |
| 70.21 | Removal edits and disguised variants in the exclusion rule (`s2`, 2026-12-24) | 69.6 names only sprouts and promotions; a variant is always priced at its own `L(H')` | **Option C accepted with changes; 69.6 amended. A tightening.** 69.6 binds every edit, removals included, and `G6.2` counts returns by any route. An excluded remnant is removed whole. A variant that predicts the same as the refuted law on an entry is judged there at the refuted law's price. Full text in [DR #70.21-70.22](#dr-7021-7022) below. | Removal edits brought a refuted law back in 60 events on `0..=19`; in 52 the admitted variant predicted the same as the refuted law on every stored tick. |
| 70.22 | 4a census after 70.21 (`s2`, 2026-12-24) | 70.19: a changed `C1`-`C3` record means a full 4a rerun | **Full rerun; it may reuse `5_000..=5_099`.** The execution §4.4 table is superseded whole. Full text below. | The range is exploratory and gates nothing, and 70.21 was derived without its `G6.2` data. |
| 70.23 | Test (d) of 70.21(8): failed power check, weak bound check (`s2`, 2026-12-24) | Worker's constants: 40 scored ticks, one false world per law, seeds `7021 + law` | **Failure stays on record; a new power check replaces it, on fresh seeds `7024 + law` (not 7022, which was used). The bound part satisfies (8)(d) as "not violated" only.** Full text in [DR #70.23](#dr-7023) below. | The test lacked power for the law with spacing 2 (about 3% at 40 ticks). The gate agrees with 69.4 there. |

Rows 70.1–70.9 are the Level-2 Chief Scientist `s2` ruling of 2026-12-22 on the M6 Phase 1a harness (`c88273d`), made by an agent that had not seen a census; the same census on `5_000..=5_099` had been run and reported on 2026-12-21, so these rows are not blind. They stand: they rest on derivations and set no gate threshold. Rows 70.10-70.14 close `DR #70`; 70.15-70.20 were added on 2026-12-23, and 70.21-70.22 on 2026-12-24 after `0..=19` and the 4a table were seen. 70.23 was added the same day, after test (d) had failed. Rows 70.10-70.14 were ruled on 2026-12-22 after the 1b and 1c census was seen, and before any arm `I` data. `DR #70.7` supersedes the wording that `F4` sizes the buffer in plan §2.2 (`F4`) and execution §4 (Phase 2).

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
