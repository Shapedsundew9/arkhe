# Decision Records (DR #68 onward; DR #1–#62 archived, DR #63–#67 in git history)

Each row records a design decision and its rationale. Rows #1–#50 are in [decision_records_m0_m4a.md](archive/decision_records_m0_m4a.md), #51–#56 in [decision_records_m4b.md](archive/decision_records_m4b.md), #57–#62 in [decision_records_m4c.md](archive/decision_records_m4c.md), and #63–#67 are retained in git history (up through tag `MILESTONE_5_COMPLETE`). Active records begin at #68.

| # | Topic | Earlier Baseline (v1/v2) | Direction (v2/v3) | Why |
| :--- | :--- | :--- | :--- | :--- |
| 68 | `M5` holdout (`S3`), seals and closeout (`S4`) | Confirmation passed; holdout pending | **`S3` executed 2026-12-14, `S4` approved 2026-12-18.** In force. Full text: [archive](archive/decision_records_m5.md#dr-68). | `H9` verified on the single-shot holdout; seeds closed. |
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
| 70.24 | Three counters that bind in the M6 census (`s2`, 2026-12-24) | `G6.1` locks `consolidation_budget_exhausted == 0` and names no scope; 70.18 later turned consolidation on in the promotion units and did not address it | **`lag_horizon_bound` and `gate_rejected_unpaid`: (a), limits retained. `G6.1`: amended after a nonzero count was seen.** The zero clause covers arms with consolidation off; the promotion units did not meet it as written, and there the counter is a Rule-5 binding, (a). "Exercised" now needs a completed judgement. Full text in [DR #70.24](#dr-7024) below. | The counter reports work cut short by the equal-compute cap. Zero has no Rule-9 basis with consolidation on, and raising the cap would break equal compute. |
| 71 | Gate lock for `G6.3`-`G6.5`, part 1 (`s2`, 2026-12-24) | Execution §4.4 items (a)-(f), left open by the census | **Definitions and rules only; no comparative gate is locked in this part.** Condensed in [DR #71, part 1](#dr-71-part-1) below. | The lock still needs the power table, tail bounds, `G6.4` computed as a gate and the other counters. Not blind: every count was seen first. |
| 71, part 2 | Lock of `G6.3a` and `G6.3b`; `M6a` / `M6b` split (`s2`, 2026-12-24) | Part 1; packet 2 (`scratchpad/m6/dr71_packet2.md`) | **`G6.3a` and `G6.3b` locked. `G6.4` not locked: `C3` first runs on `5_100..=5_199`. `G6.5` moves to `M6b`.** Condensed in [DR #71, part 2](#dr-71-part-2) below. | Only cells that meet the 99% power rule in both ranges gate. `G6.4` follows in part 3. |
| 71, part 3 | Lock of `G6.4`; `DR #71` closes (`s2`, 2026-12-24) | Part 2, 71.10; the `C3` run on `5_100..=5_199` | **`G6.4` locked on `C3` `k1`, `k2` Clean, `k1` 0.025, `k2` 0.01.** See [DR #71, part 3](#dr-71-part-3) below. | These four meet the 71.10 rule in both ranges. Observed rates are n/n, which does not show 99% power. |
| 71, part 4 | `G6.2` split, development runs, confirmation seal (`s2`, 2026-12-25) | `G6.2` one gate; development 10 x 20 | **`G6.2a` gates every cell; `G6.2b` is reported and never gates. Two runs of 5 x 20.** See [DR #71, part 4](#dr-71-part-4) below. | A required promotion judgement in every cell has no Rule-9 basis. |
| 71, part 5 | `S3` review of the `M6a` confirmation evidence (`s3`, 2026-12-25) | `request_s3_verify_m6.md`; strict baselines rerun at `229178f` | **Evidence accepted for `S3`, `M6a` (`C1`-`C3`) only. Holdout not authorized; no seed range or `verify-m6` run is.** See [DR #71, part 5](#dr-71-part-5) below. | The evidence suffices for `M6a`; six conditions come before a holdout request. |
| 72 | First `S4` request for `M6a` (`s4`, 2026-12-25) | `docs/evidence/m6/s4_request_m6a.md` | **`S4` refused on this request; holdout evidence accepted, `M6a` only.** Eight items gate a second request. See [DR #72](#dr-72) below. | Sign-off evidence is incomplete: no strict pass covers the code after the seal. |
| 73 | Second `S4` request for `M6a` (`s4`, 2026-12-26) | `docs/evidence/m6/s4_request_m6a_second.md` | **`S4` approved, `M6a` only; in effect since 2026-12-26.** Three counters (a); order M7a, `M6b`, M7b, M8. See [DR #73](#dr-73) below. | The gaps of DR #72 are closed or are conditions R1-R6. |
| 74 | M7a decisions D1-D10 (`s2`, 2026-12-26) | [M7a plan §8](milestone_7_plan.md#8-decisions-for-the-chief-scientist) | **D1, D2, D3, D6, D8, D9, D10 approved; D4 and D7 changed; D5: evidence rules only.** See [DR #74](#dr-74) below. | As recommended, D4 would have frozen ports above the noise floor and D7 would have dropped values that credit reads. |
| 75 | M7a census: C1, C2, C3 (`s2`, 2026-12-26) | [Census record](evidence/m7/phase1_feasibility_census.md) | **Phase 2 shrinks to 2a plus an exact speed-up of the evidence lock; 2b deferred. The C3 flag stays open and does not hold Phase 2. Phase 5 goes on, changed.** See [DR #75](#dr-75) below. | 2b cannot repay its cost after 2a; the ancestry work count is quadratic; raised limits help but are not enough. |

Rows 70.1–70.9 are the Level-2 Chief Scientist `s2` ruling of 2026-12-22 on the M6 Phase 1a harness (`c88273d`), made by an agent that had not seen a census; the same census on `5_000..=5_099` had been run and reported on 2026-12-21, so these rows are not blind. They stand: they rest on derivations and set no gate threshold. Rows 70.10-70.14 close `DR #70`; 70.15-70.20 were added on 2026-12-23, and 70.21-70.22 on 2026-12-24 after `0..=19` and the 4a table were seen. 70.23 was added the same day, after test (d) had failed, and 70.24 after all three steps of the 70.22 rerun were seen. Rows 70.10-70.14 were ruled on 2026-12-22 after the 1b and 1c census was seen, and before any arm `I` data. `DR #70.7` supersedes the wording that `F4` sizes the buffer in plan §2.2 (`F4`) and execution §4 (Phase 2).

## DR #70.18-70.19

In force. Full text: [archive](archive/decision_records_m6.md#dr-7018-7019).

## DR #70.21-70.22

In force. Full text: [archive](archive/decision_records_m6.md#dr-7021-7022).

## DR #70.23

Closed. Full text: [archive](archive/decision_records_m6.md#dr-7023).

## DR #70.24

In force. Full text: [archive](archive/decision_records_m6.md#dr-7024).

## DR #71, part 1

In force: definitions 71.1-71.6, as amended by parts 2 and 3. It locked no gate. Text: [archive](archive/decision_records_m6.md#dr-71-part-1).

## DR #71, part 2

In force: 71.7-71.14 lock `G6.3a` and `G6.3b` and move `G6.5` to `M6b` (71.11). No target, limit or learner changed. Text: [archive](archive/decision_records_m6.md#dr-71-part-2).

## DR #71, part 3

In force: 71.15-71.19 lock `G6.4` on `C3` `k1`, `k2` Clean, `k1` 0.025 and `k2` 0.01, and set the wording rules (71.19), the limits to state (71.15, 71.18) and the
stop rule. The `closeout` ruling for `verify-m6` commit 1 is with it. Text: [archive](archive/decision_records_m6.md#dr-71-part-3).

## DR #71, part 4

In force: 71.20 (`G6.2` split; `S3` and `S4` need `G6.2a`; never write that `G6.2` or `G6.2b` passed), 71.21 (development runs), 71.22 (confirmation seal, `a19f713`) and
71.23 (first development run failed `G6.1`; stays on record). Text: [ruling](archive/decision_records_m6.md#dr-71-part-4), [condensed](archive/decision_records_m6.md#dr-71-part-4-condensed).

## DR #71, part 5

In force: 71.24 (`S3` evidence accepted for `M6a`; readiness ruling; one holdout run allowed, now spent). Its limits are restated in [DR #72](#dr-72).
Text: [archive](archive/decision_records_m6.md#dr-71-part-5).

## DR #72

Level-2 Chief Scientist `s4` ruling of 2026-12-25 on the [first request](evidence/m6/s4_request_m6a.md), condensed by Level 1. Full text, which governs:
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

## DR #73

Level-2 Chief Scientist `s4` ruling of 2026-12-26 on the [second request](evidence/m6/s4_request_m6a_second.md), condensed by Level 1 from the Coordinator's relay. The full text, saved by
the Coordinator and not committed: `scratchpad/m6/s4_ruling_m6a.md`, SHA-256 `dd590bedcf8f30e2950f30096967a7817beca3ce74faf3cedfc3457087adc4e5`.

**`S4` is approved for `M6a` only: `C1`-`C3`, `G6.1`-`G6.4`.** For `G6.2` this means `G6.2a` (71.20). The limits of [DR #72](#dr-72), answer 1, go with every result. `M6b` (`C4`, `G6.5`) stays open.

**Status: approval in effect since 2026-12-26.** R1-R6 are confirmed. A verifier passed R1 and R3-R6 at `be6cea1` and found a defect in R2; `9cdc0e6` fixed it by adding the omitted ruled clauses, and the User confirmed R2 at that commit. `M6a` is closed.

**Dispositions:**

- **`lock_guard_short_buffer`, `lock_blocked_by_growth_guard`: (a).** Their scope is wider than the census (71.13): it covers every `verify-m6` run. They can withhold locks and cost power, and no document may
  describe them as free of risk.
- **`counterexample_rejections`: (a), an observation, not a cap.** It counts candidates that the exclusion gate refused, not edits. This corrects section 3 of the request.
- A name search of four saved reports found no other nonzero counter without a disposition.
- **Follow-up for the two lock-guard counters, not a condition:** M7 adds both to the printed list, and the M7a plan covers them if its event-driven diagnostics use this lock.

**Order: M7a, then `M6b`, then M7b, then M8.**

- M7a first: it changes the learner and holds the planner-cost and lag-trigger questions that affect `C4`.
- `M6b` before M7b: H10 item 4 is tested before the growth rule changes again.
- `M6b` needs an `S4` or a recorded kill before M8 pre-registration, because Charter v4 §4.2 reuses M6 queries for exploration.
- The `M6b` plan starts with a new feasibility census on the post-M7a learner.

This ruling starts none of them. `M6b` needs an `S4` or a recorded kill before M8 is pre-registered. If M7a is killed or split, the order returns to Level 2.

**Conditions:**

| Condition | Content |
| :--- | :--- |
| R1, met | Full `cargo test --locked` on `f67f27a`: evidence below |
| R2 | This entry: ruling, dispositions, order, R1 evidence, closeout JSON |
| R3 | [Milestone invariants](milestone_invariants.md): `M6a` on the retained list, `M6b` on the horizon |
| R4 | [Charter v3 §7](foundational_research_charter_v3.md#7-milestones) and its status line: "`M6a` closed, `M6b` open". [Charter v4 §6](foundational_research_charter_v4.md#6-milestones-m7m12-and-governance): the same status in §6.1, an `M6b` row between M7a and M7b in §6.2, and a status line that archives v3 only once `M6a` and `M6b` are both closed |
| R5 | Status lines: [attainment summary](evidence/m6/phase7_holdout_attainment.md), [plan §6](milestone_6_plan.md#6-user-sign-off--attainment-record), [research record §9](research_record.md#9-m6a-interventional-falsification-h10-on-c1-c3), [execution](milestone_6_execution.md) §2.1, §4 row 7 and §6 |
| R6 | [Witness JSON](evidence/m6/reusable_axiom_m6_causal_witness.json) committed unchanged, SHA-256 `cbf0d2d449c384bb220feafe3330d1b16037561104ebde28aeb90f73eca8fc0e`. Development seeds (`5_200..=5_299`), not holdout evidence |

**R1 evidence** (files in `scratchpad/m6/`, not committed): exit 0; 568 passed, 0 failed, 2 ignored; golden traces passed. Log `cargo_test_f67f27a.log`, SHA-256
`9b42f1558c3fd7408594e7322f5f56aec0e2528ea3de87f6e3248a8bec3d24b3`. Verifier report `handback_verify_m6_gate_34.md`, which names the commit and the exit code. This closes the gap in section 1 of the request.

**Closeout JSON:** [`docs/evidence/m6/retained_baselines_closeout.json`](evidence/m6/retained_baselines_closeout.json): `require_clean` true, `passed` true, `git_dirty` false, at `f67f27a`. SHA-256
`f3dd61ddbb39e9ee392a73b14baa89c5c1b947b5cfb9cde9c698bd6a5160d22a`.

## DR #69 (rows 69.1–69.8)

In force, as amended by DR #70 and #71. 69.7 (`max_ring_period`) is continued by [DR #74](#dr-74), D5. Full text, moved unchanged on 2026-12-26: [archive](archive/decision_records_m6.md#dr-69-rows-691698).

## DR #74

Level-2 Chief Scientist `s2` ruling of 2026-12-26 on D1-D10 of the [M7a plan](milestone_7_plan.md#8-decisions-for-the-chief-scientist). Nothing was run. Code was read, and one
calculation was made on paper from the code-length formulas. The recommendations were drafted in the same session, so this is not an independent review.

**D1 Order: approved.** Census first, then lowering.

**D2 Ledger price: approved.** Macro-atomic credit is charged the expanded price. At `k <= 8` that price depends only on the circuit, so it can be charged without doing the work.
The saving goes to its own counter.

**D3 Exact reuse: approved**, and it satisfies Charter v4 §2.3(2). Reuse covers the sensitivity snapshot only, at `k <= 8`, when epoch, wire values and comparator targets are all equal.
Ancestry and eligibility change every tick and are always recomputed.

**D4 Event-driven search: changed.** The lock guard checks lag bands only (`interventions.rs:24`), not rings or macros. A noisy port locked on a lag tap would never be offered the
better ring. The same pass also runs excision, and under noise it is what lets Stage 3 build comparators.

- **Suspend** only the search for new candidates: lag bands, rings, macros and the deeper-lag probe. Excision, pruning, comparator handoff, Stage 3 with its timer, and sleep go on.
- **When:** the port is locked, and one complete search since the lock, on a full `W_obs(k)` window of the current structure epoch and not cut by a budget, accepted nothing.
- **Until:** the wake law fires, the structure epoch changes, or the axiom library changes. A wake resets the lock.
- The wake law is approved. A false wake only restores today's behaviour, so its bound is reported and is not a condition. Report the wake delay: a missed wake is the real risk.
- On by default only if `G7a.3` passes; otherwise it ships off and the result is recorded.

**D5 Limit laws: not ruled; this is the evidence that decides.** A ring is accepted only if its code is shorter than the port's current description. On paper, for one port that has only a
constant and a balanced pattern, the longest period that pays is about 17, 30, 74 and 189 at `k` = 1, 2, 4, 8. `W_diag/2` is 32, 32, 64 and 128: too loose at `k` = 1, too tight at `k` >= 4.
A third candidate therefore joins the sweep, the **payable period**: search upward and stop at the first period whose cheapest possible ring code already reaches the current description.
Ring code grows with the period, so this cannot cut a ring the learner would accept, and it has no constant.

| Law | Accept if | Reject if |
| :--- | :--- | :--- |
| Period | No accepted ring lies beyond the bound; payable cells above 6 meet the `G7a.4` rates; periods 2-6 solve no worse | A payable ring lies beyond the bound, or payable cells fail although they were searched |
| Nodes | Every C5 family fits at its own `K` and `k`, `Split` and `Delay` nodes counted; no node block, with the silent ones of `sprout.rs:935` counted; it holds the ruled period plus 1; `P = 6` gives today's 32 and `48 K` | Any family does not fit, any block in an accepted run, or cost up to the cap is flagged by plan §3.5 |

If two period laws pass, take the payable period: it needs no window argument. A cell is **payable** if the hand-built ring's total description is shorter than the constant's. Census C2 and
`G7a.4` judge payable cells only: at `k` = 1, periods above about 17 fail because of cost, not the cap, and must not stop Phase 5.

**D6 Cost in `k`: approved.** Enumeration is `2^k` by construction and bounded at `k <= 8`. Report it against `2^k`. The kill rule applies to `K`, `N` and period. Use beyond `k` = 8 needs a law first.

**D7 Macro double step: changed.** The expanded step is not only a check: activity, sensitivity and credit read its wire values (`wake.rs:24`). Dropping it would credit stale values.
Keep the **expanded** step on every tick and drop the **atomic** one after the first `W_diag(k)` ticks of each structure epoch. Afterwards, fill the calls' private registers from the expanded
registers before anything reads them. Tests always run both.

**D8 Seal before the strict pass: approved.** All other code, including the deletion of `explore-m7`, lands at or before commit H. Confirmation and holdout both run the H binary. S changes only the
seal lines and their tests, and the `S3` request shows the H-to-S diff. Any other difference would mean the holdout tested code that the strict pass did not. The strict pass on S then serves `S3` and `S4`.

**D9 Planner cost: approved.** Measure in Phase 5; change later. This narrows [DR #73](#dr-73): `C4` queries cost no node evaluations, so `M6b` does not wait for it.

**D10 Golden re-blessing, Phases 4 and 5: approved in advance**, and it grants `golden_traces` when all hold: the first difference in each changed trace falls on a tick where the ruled law acted
(D4, or D5 once ruled); the derivation is written down; that phase's suites pass. The verifier confirms this; no further ruling is needed. Any other difference stops work. Phases 0-3 stay identical.

**Next dispatch:** Phases 0 and 1, one brief, one merge.

## DR #75

Level-2 Chief Scientist `s2` ruling of 2026-12-26 on the [M7a census](evidence/m7/phase1_feasibility_census.md), made after its results were seen. Nothing was run. Figures marked † are a Level-2
recount or calculation from the census files; no verifier has checked them. This entry amends DR #74 (D5) and the M7a plan where they differ. It does not start Phase 2: the User's stop after Phase 1 stands.

**75.1 C1: Phase 2 shrinks to 2a, plus a new part 2c. 2b is deferred.**

- **Why not 2b.** Once 2a has removed the sensitivity time, 2b can only reach the replay loops and the live step. Even at infinite speed, with every replay second counted as node evaluation, it gives at
  most 1.11x in `m5` and 1.08x in `m6`†, below the 1.12x break-even.
- **2a stays** as planned, with D3 and D7. It is kept because the Charter asks for it, not because it repays: on the sensitivity share alone its ceiling is 1.06x in `m5` and 1.05x in `m6`†.
- **2c, new: make the evidence lock cheaper with identical results.** It moves here from Phase 4 (plan §3.3, last item). The lock takes 58.48% of `m6`, because `EvidenceLock::observe` updates every start tick
  on every tick. Phase 4 would put it on every port of every suite. Same lock ticks and same two guard counters, always. The old loop stays in the tests as the reference.
  - Candidate, to be proved before use: only the first start and starts that directly follow a mismatch can hold a maximum that reaches the threshold. The proof must cover rounding.
  - If no exact method is found in two attempts, 2a merges alone and the question returns to Level 2 before Phase 4.
- **Gate:** `G7a.1` unchanged, one merge, one gate run (1.14 suite-hours).
- **Search is the largest unknown:** 75% of `m5` is search outside the timed replay loops. Phase 2 splits that clock phase by stage and reads it in the same gate run. If node evaluation then reaches 0.107 of the time
  in both suites, 2b returns to Level 2; otherwise it waits for the first later milestone whose profile shows that share.
- **Wording:** M7a may not claim compiled or SIMD execution while 2b is deferred. This narrows the M7a row of Charter v4 §6.2.

**75.2 C3: the ancestry flag stands, stays open, and does not hold Phase 2.**

- **Not shown to be super-polynomial.** Evaluations per tick follow `K N^2` (exponents in `N` 1.97-2.00). The jump is in time per evaluation, 0.78 to 2.66 ns, on one step. At the same `N` = 128 with `K` = 16 it is
  1.10 ns. The cause is unknown; memory layout and very small (subnormal) numbers are guesses.
- **Why Phase 2 may go on:** it does not change ancestry (D3), which takes 3.75% of `m5` and 3.10% of `m6`.
- **Probe, after the Phase 2 merge and before the Phase 5 sweep:** C3 ancestry at `K` = 4, `k` = 1, `N` = 8, 16, 32, 64, 128, 256, plus 120 and 136, seed `6_100`, one thread, nothing else running.
- **Rule, fixed now:** apply plan §3.5 to the six doubling points. No flag: closed, cause recorded if found. Still flagged, or evaluations above degree 2: stop, and Level 2 rules before the sweep. `N` = 120 and 136
  only help to find the cause. The flag must be closed before `M7b`.

**75.3 C2: Phase 5 goes on, changed.**

- **The cap is a cause, but not the only one.** Current limits fail in all 32 judged cells. In the 640 payable runs above period 6, raising them wins 244 and loses none†, yet 25 cells still fail.
- **What the 368 unsolved runs look like†:** all still make errors at the end. 167 end in a ring with fewer delays than the period, and only 1 in a ring with the right number. At periods 16 and above, 47 of 48 solves
  lock by tick 442, and the horizon is 2,000. This suggests that an early, too-short structure is accepted and never replaced. That is an inference; accepted edits were not logged. Period 14 differs: it locks late.
- **First step of Phase 5, a probe:** rerun the raised arm on `6_000..=6_019` for Clean `k` = 1, periods 10, 14, 16 and `k` = 2, periods 16, 32. Log every accepted edit, and at that tick the description length of the true ring.

| The true-period ring was | Then |
| :--- | :--- |
| Offered and shorter, but another edit won | Selection fault, case (a): Level 1 drafts one structural rule without a constant; Level 2 rules on it |
| Never offered | Search fault: same route |
| Offered but not shorter at that tick | "Payable" is defined on the wrong window: Level 2 redefines it before the laws are ruled |

- One round of this only. If it fails, the failure is recorded as a known limit, passes to the `M7b` plan, and does not hold M7a.
- **D5, period law, amended.** The reject clause "payable cells fail although they were searched" goes: with these results it would reject any bound, even none. Instead, reject a law if any payable cell solves worse
  than the 32 / 48 arm on the same seeds. The other clauses stay. Compare the laws on fresh seeds `6_020..=6_099`.
- **The plan's order "longer periods only if none of 2-6 is accepted" is not approved yet**, because it could keep a too-short ring in place. The probe decides.
- **`G7a.4` candidates are the six cells at 20/20:** `k` = 1 period 8, `k` = 2 periods 8 and 10, each Clean and Noisy. All others are reported only. The lock still comes after Phase 5.
- **Node law:** C5 already rejects the proposed form. Level 1 drafts one sized by the task's circuit before the sweep, as plan §3.4 says. The sweep, planner cost and canary are unchanged.
- **Phase 4** also reports how many ports with a wrong ring it suspends, since suspension could make that failure permanent.
- **Claim limit:** M7a may say that the hand-picked caps were replaced by laws, if they are. It may not say that Arkhe learns periods up to 32.
