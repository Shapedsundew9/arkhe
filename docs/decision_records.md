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
| 71, part 3 | Lock of `G6.4`; `DR #71` closes (`s2`, 2026-12-24) | Part 2, 71.10; the `C3` run on `5_100..=5_199` | **`G6.4` locked on `C3` `k1`, `k2` Clean, `k1` 0.025, `k2` 0.01.** Condensed in [DR #71, part 3](#dr-71-part-3) below. | These four meet the 71.10 rule in both ranges. Observed rates are n/n, which does not show 99% power. |
| 71, part 4 | `G6.2` split, development runs, confirmation seal (`s2`, 2026-12-25) | `G6.2` one gate; development 10 x 20 | **`G6.2a` gates every cell; `G6.2b` is reported and never gates. Two runs of 5 x 20.** See [DR #71, part 4](#dr-71-part-4) below. | A required promotion judgement in every cell has no Rule-9 basis. |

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
- **71.13 Counters: all (a), census only** ([execution §2.1](milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4)). The two lock-guard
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

Level-2 Chief Scientist `s2` ruling of 2026-12-25. Verbatim, and it governs: [archive](archive/decision_records_m6.md#dr-71-part-4). It amends a locked gate after counts were seen.

- **71.20 `G6.2` split.** Text: [plan §4.1](milestone_6_plan.md#41-provisional-gate-matrix--feasibility-dr-71-locks-final-margins-in-phase-5). `S3` and `S4` need `G6.2a`. The growth/removal half keeps its "exercised" rule. Never write that `G6.2` or `G6.2b` passed.
- **71.21 Development runs:** `5_200..=5_299`, then `5_300..=5_399`, on one clean commit, after the audit of 71.20. Each is judged alone at the limit of 7, both must
  pass, never pooled. If the first does not pass, stop and return to Level 2. The 57 min total is accepted.
  Level 1 check of "30 min": the limit is on `t_20`, the time for 20 seeds (smoke: 344 s), not on 100 seeds. The ruling does not mention that `verify-m6` also prints
  an inherited 200-seed projection (3,439 s, `within_30_min_gate: false`); it is no part of `passed`.
- **71.22 Confirmation seal:** one `closeout` commit for `20_800..=20_899`, audited on a branch before the run, merged once it ends (pass, fail or crash). Any start
  consumes the bank. The holdout seal is ruled with `S3`. [Amended](archive/decision_records_m6.md#dr-71-7122-amendment) for `tests/m5_seed_guard.rs`.
- **71.23 First development run failed `G6.1`** (`5_200..=5_299`; stays on record). The check read the lock at the episode end, not before each probe. Only the measurement is
  fixed; then the same range is rerun, and `5_300..=5_399` opens only if it passes. The seal waits for the fix. [Record](archive/decision_records_m6.md#dr-71-7123).

**Confirmation passed 2026-12-25 and is sealed (`a19f713`):** [71.22 results](archive/decision_records_m6.md#dr-71-7122-results), with a contract breach on record. Not authorized: holdout.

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
