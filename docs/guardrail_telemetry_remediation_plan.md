# Guardrail Telemetry Discrepancy: Origin Analysis and Remediation Plan

Status: **Complete (`DR #59`).** R-G1 (DR #58), R-G2 (governance text), R-G3 (counter split and tooling), and
R-G4 (attribution and paired relaxation study) are complete. Under the pre-registered DR #58
decision rule, DR #59 recorded disposition **(a)** for all bound counters, so R-G5 is not triggered.
Investigation performed 2026-11-29 from the git record, tracked non-holdout documents, and source
only. No holdout bank or holdout JSON was opened. Revised 2026-11-29 after a git-history cross-check
corrected the origin of the Rule 5 conflict (F6) and found a counter conflation (F10). The User has
confirmed the intent of Rule 5 (§3.0).

## 1. The discrepancy

The pre-M4c R5 retained-baseline run (see
[pre_m4c_refactoring_plan.md](pre_m4c_refactoring_plan.md)) passed all 27 gates with zero
exclusions and zero `SproutBlockedMaxNodes`. However, every suite also reported nonzero
`sprout_budget_exhausted`, `candidate_list_truncated`, `lag_horizon_bound`, and (M4a)
`ring_period_bound` counts. [repo-common.md](instructions/repo-common.md) Rule 5 requires
escalation when any of these binds. No milestone record shows such an escalation or a ruling on
it. The question was whether earlier milestones hid limit hits, broke the rules in force at the
time, or followed an approved design that the rules misdescribed.

## 2. Findings from the record

| # | Date / commit | Finding | Evidence |
| :--- | :--- | :--- | :--- |
| F1 | 2026-11-08 `2ed11fd` | The original scaling plan defined separate classes. A **compute guardrail** "must never bind in an accepted run" (`max_nodes`; bind = exclusion). A **search bound** limits search depth and is allowed to bind observably. Lag search was specified as iterative deepening that stops at `TickBudget` exhaustion. | `git show 2ed11fd:doc/coordinate_free_scaling_plan.md` lines 86, 142–145, 199–202 |
| F2 | DR #32 | `max_reactive_lag`, the `.take(6)` candidate cap, and ring range `2..=6` were reclassified as **pre-registered search bounds** with binding telemetry (`LagHorizonBound`, `CandidateListTruncated`, `RingPeriodBound`). Lag deepening was deferred to M2. | [decision_records_m0_m4a.md](archive/decision_records_m0_m4a.md) row 32 |
| F3 | M2a `e9fc185` | The per-port replay budget slice is classed **Derived**. It is a fairness allocation that stops unsolved exogenous drivers from starving other ports, not a compute guardrail. | [parameter_changelog_m2_m4b.md](archive/parameter_changelog_m2_m4b.md#parameter-028); [parameter_inventory.md](parameter_inventory.md) |
| F4 | M2a → M4b | Every milestone acceptance record **published** these counts as observable totals. Examples: M2a `sprout_budget_exhausted=93,819` (50-bank `4,692,105`), M3 `1,231,141`, M4a `367,612`, and the M4b preservation total `83,072`. Nothing was concealed. | [research_record_m0_m4b.md](archive/research_record_m0_m4b.md) §9.2 and lines 438–441, 524–525, 566–570, 672, 713 |
| F5 | M4b plan, DR #53 | The Chief Scientist ruled that a binding compute guardrail excludes the case, while "a depleted search allocation (`consolidation_budget_exhausted`) is an observable missed opportunity, never a passing discovery". | [milestone_4b_plan.md](archive/milestone_4b_plan.md) line 87; [decision_records.md](decision_records.md) DR #53 |
| F6 | 2026-11-13 `5a7c27d` → 2026-11-21 `787b0bf` | **Corrected.** The Rule 5 trigger "a structural limit, guardrail, starvation cliff, **or search bound binds** → stop and escalate" was already in force on **2026-11-13** (`5a7c27d`). That is the same commit that brought in DR #32, so it predates M2a. On 2026-11-20, `33ad211` added "prioritizing a first-principles Derived Scaling Law … whenever a scaffolding constant or bound binds on an expanded scale axis". The 2026-11-21 governance refactor `787b0bf` only added the parenthetical naming `SproutBlockedMaxNodes` and `SproutBudgetExhausted` as guardrails, plus the worker "never mask guardrail" item. | `git log -S'search bound' -- docs/instructions .github doc`; `git show 787b0bf -- docs/instructions/repo-common.md` |
| F7 | Code | [`guardrail_bound`](../src/config.rs) and [`classify_case_outcome`](../src/stats.rs) exclude only on max-node hits. [check_retained_baselines.py](../scripts/check_retained_baselines.py) asserts zero max-node hits and zero exclusions only. This case-level policy matches F1–F5. | Source |
| F8 | Gap | The original plan (F1) intended iterative deepening for the `.take(6)` candidate cap as well as for lag search. DR #32 deferred deepening, and only lag deepening landed (M2a). The cap's "sensitivity evidence" is gate pass rates at cap 6, not a sweep over alternative caps. M3 records 843K truncations per 100 seeds. | Changelog parameters 005–007; R5 counter table |
| F9 | Tooling | `inspect_verify_json.py` defaults missing counter fields to `0`. Older receipts that lack a field must not be read as a verified zero. | [inspect_verify_json.py](../scripts/inspect_verify_json.py) |
| F10 | Code | **`sprout_budget_exhausted` conflates distinct limits.** It increments on (i) the per-port replay budget slice (F3) and (ii) `GrowthEvalAudit` caps. The audit caps are the paired equal-compute `max_episode_node_evals` (via `remaining_candidate_node_eval_budget`), the stage-2 and stage-3 eval caps, and the wake and sleep surgery caps. A total therefore cannot say *which* limit bound. | [redundancy.rs](../src/structural/growth/redundancy.rs) lines 112–153; [redundancy_eval.rs](../src/structural/growth/redundancy_eval.rs) lines 637–643, 762–763; [wake.rs](../src/structural/learner/wake.rs) lines 368, 656, 737, 820, 1149; [sleep_actions.rs](../src/structural/learner/sleep_actions.rs) line 569 |

## 3. Diagnosis

0. **Intent of Rule 5 (confirmed by the User, 2026-11-29).** Most limits, guardrails, and bounds
   were guessed in advance only to constrain the initial research space. A binding is **not a
   blocker. It is a discovery** that warrants a strategic triage by the Chief Scientist, who decides
   between two outcomes:
   - **(a) Wild goose chase:** the binding comes from learner or harness pathology, such as an
     unsolvable driver, a degenerate search, or a bug. The limit stays, and the behaviour is fixed or
     accepted with a recorded rationale.
   - **(b) Genuine arbitrary limit:** the learner followed a legitimate path into a guessed limit.
     The new data should inform a **Derived Scaling Law** that removes the limit in general.

   The case-level exclusion policy (F7: only max-node hits exclude a case) is separate and correct.
   Exclusion decides how a single case is *scored*. Triage decides whether the *limit itself* should
   evolve.
1. **Root cause: a standing rule was never put into practice, not a later rewrite.** The triage
   trigger for search bounds and guardrails was in force from 2026-11-13 (F6), before M2a. DR #32 and
   the inventory define which limits *may* bind without excluding a case, but nothing required the
   triage disposition. Every milestone from **M2a through M4b** published its binding counts (F4)
   and closed without triage. The 2026-11-21 refactor only named `SproutBudgetExhausted`
   explicitly. It did not create the obligation.
2. **No concealment, and gate attainment is conservative.** Counts were published. Cases that
   failed because of exhaustion or truncation counted as failures, never as exclusions (F7), so
   attainment cannot be inflated by these limits.
3. **Equal compute holds by design.** H5 compares arms under the same total tick budget and the
   paired `max_episode_node_evals` cap. Part of `sprout_budget_exhausted` is that paired cap binding
   (F10), which is the mechanism working. Exhaustion bounds the *optimality* of what each arm
   found. It does not create *unfair* compute.
4. **What triage would have examined, and still must.** The candidate cap (F8) is the clearest
   case for outcome (b). It was meant to be adaptive, it binds at large volume (843K truncations per
   100 seeds in M3), and only its lag sibling ever received a scaling law. The residual lag-horizon,
   ring-period, and budget bindings each need a disposition, either (a) or (b).
5. **The evidence cannot support triage yet.** The totals are aggregated across ticks, ports, arms,
   and gates. They are not tied to solved or unsolved cases, and `sprout_budget_exhausted` mixes
   several limits (F10). Without attribution, the Chief Scientist cannot tell (a) from (b).

## 4. Remediation plan

The steps run in order. R-G1 and R-G2 are governance, R-G3 is tooling, and R-G4 is non-holdout
experimentation. None reopens a consumed holdout range.

### R-G1 — Clarify Rule 5 and register the triage obligation (Level 2 DR, first)

Record a DR that:

1. Restates Rule 5 per §3.0. Any binding of a guardrail, search bound, derived allocation,
   structural limit, or scaffolding constant is a **discovery escalated for Chief Scientist
   triage**. It is **non-blocking** for ongoing work unless the Chief Scientist rules otherwise.
   It **blocks milestone closeout (`S4`)** until each binding counter has a recorded disposition:
   (a) pathology, limit retained with rationale; or (b) genuine limit, Derived Scaling Law required
   (owner and milestone named).
2. Keeps case-level scoring unchanged:

   | Counter | Class | Case-level rule | Triage required on bind |
   | :--- | :--- | :--- | :--- |
   | `sprout_blocked_max_nodes` | Compute guardrail | Bind = case excluded (unchanged) | Yes |
   | per-port replay budget slice (split from `sprout_budget_exhausted`) | Derived fairness allocation | Counts as failure, never exclusion or pass | Yes |
   | `max_episode_node_evals` and stage/surgery eval caps (split from `sprout_budget_exhausted`) | Equal-compute cap (H5) | Counts as failure, never exclusion or pass | Yes, for the cap value; binding itself is expected |
   | `consolidation_budget_exhausted` | Derived allocation (DR #53, ratified) | Same as above | Yes |
   | `candidate_list_truncated`, `lag_horizon_bound`, `ring_period_bound` | Pre-registered search bound (DR #32) | Counts as failure, never exclusion or pass | Yes |

3. Records that M2a–M4b closeouts lacked triage dispositions, and opens a **retrospective triage**
   for each counter. The triage is decided on R-G4 evidence. Gate attainment stands meanwhile (§3.2).
4. Pre-registers the R-G4 decision thresholds (see R-G4) before R-G4 runs.

### R-G2 — Align governance text with the ruling

- Amend [repo-common.md](instructions/repo-common.md) Rule 5. Replace "Stop and escalate" for
  bindings with "escalate for strategic triage (non-blocking; blocks `S4` until dispositioned)".
  Keep stop-and-escalate for the other Rule 5 triggers (gate failures, constant changes, and so
  on). Split the guardrail parenthetical into the classes in the R-G1 table.
- Amend Rule 7 worker item 1, plus the orchestrator, chief-scientist, and watchdog skills.
  "Never mask" applies to **every** binding counter. The chief-scientist skill gains the (a)/(b)
  triage procedure and the `S4` disposition check.
- Add a "Binding dispositions" section to the milestone plan and closeout templates.
- Record the corrected origin (F6) and this clarification in
  [research_record.md](research_record.md). Annotate the R5 entry in
  [pre_m4c_refactoring_plan.md](pre_m4c_refactoring_plan.md) to say the waivers are superseded by
  the R-G1 DR.

### R-G3 — Tooling: separate and surface every binding counter

- **Split `sprout_budget_exhausted` (F10)** into per-source counters, for example
  `replay_slice_exhausted`, `episode_eval_cap_hit`, `stage_eval_cap_hit`, and
  `surgery_eval_cap_hit`. Keep the old field as their sum for receipt compatibility. This is
  telemetry-only and must leave golden traces bit-identical.
- `check_retained_baselines.py`: emit per-suite totals for every classified counter. Fail if an
  expected counter field is **missing** rather than zero. Emit a "bindings requiring disposition"
  list that the `S4` check consumes.
- `inspect_verify_json.py`: report missing counter fields as `missing`, not `0` (F9).
- Keep `classify_case_outcome` unchanged. Add a test asserting that budget and search-bound hits
  do not exclude a case while max-node hits still do.

### R-G4 — Attribution study to inform retrospective triage (non-holdout, M4c dev-scale budget)

On the existing non-holdout confirmation banks only, using the R-G3 split counters:

1. **Attribution (separates (a) from (b)).** Break counters down by task × seed × port × arm, and
   by solved or unsolved outcome. Hits concentrated on unsolvable exogenous drivers or controls
   point to (a). Hits on target ports that failed, or that solved late or sub-optimally, point to
   (b).
2. **Candidate-cap sensitivity (F8).** Sweep `candidate_feature_cap ∈ {6, 12, 24}` and an
   iterative-deepening variant on the M2a and M3 dev banks. Measure deltas in gate attainment, the
   Bayes-yardstick gap, and compression (H4). Measure `t_20` first and apply the 30-minute
   extrapolation gate.
3. **Budget headroom.** Run `TickBudget × {1, 2}`, keeping the paired cap equal across arms, on the
   same banks. This shows whether exhaustion limits attainment. It does not test fairness.
4. Repeat 1 for `lag_horizon_bound` and `ring_period_bound`. Their residual bindings after
   M2a deepening are candidates for extending the existing scaling law.

Decision rule (pre-registered in R-G1): for each counter, if raising the limit moves no gate's
attainment, yardstick gap, or H4 compression beyond its pre-registered margin, and the attribution
shows hits concentrated on unsolvable or control ports, record disposition (a). Otherwise record
(b) and go to R-G5.

### R-G5 — Derived Scaling Law for each (b) disposition

- Replace each fixed limit with a reasoned Derived Scaling Law that reduces to the current value at
  earlier-milestone scale where possible (Rule 4). For the candidate cap, iterative deepening as
  originally intended (F1) is the default candidate. Re-bless golden traces under Rule 4 when
  trajectories change.
- Re-validate the affected milestones' hypotheses on **fresh, disjoint, pre-registered** banks.
  Allocate a fresh 100-seed holdout only with Chief Scientist `S3` authorization. Never reopen
  consumed ranges.
- Downgrade affected near-optimality claims in the research record until re-validation passes.

## 5. Affected claims (resolved by DR #59)

| Milestone / hypothesis | Gate attainment | Qualification needed |
| :--- | :--- | :--- |
| M2a / H2, M2b / H3 | Stands (failures conservative) | Resolved (`DR #59` disposition `(a)` for candidate-cap, lag, and replay bindings) |
| M3 / H4 | Stands | Resolved (`DR #59` disposition `(a)`; non-gating `G3.5a` VLE compression note recorded) |
| M4a / H5–H6 | Stands; equal compute intact | Resolved (`DR #59` disposition `(a)`, including `ring_period_bound` and `eval_cap`) |
| M4b / H7 | Stands; theorem witnesses are independently checked and unaffected | Resolved (`DR #59` disposition `(a)` for sprout/eval/lag counters) |

## 6. Pickup notes

If this work is interrupted, resume at the first incomplete R-G step. Evidence pointers: commits
`2ed11fd`, `5a7c27d`, `33ad211`, `787b0bf`, and `e9fc185`; DR #32 and DR #53; the R5 counter table
in [pre_m4c_refactoring_plan.md](pre_m4c_refactoring_plan.md); and the F10 increment sites. R5 raw
non-holdout reports exist only in the prior session workspace and are not tracked, so regenerate
them with `python3 scripts/check_retained_baselines.py --require-clean` if needed. Regenerate them
after R-G3 so the split counters are present.
