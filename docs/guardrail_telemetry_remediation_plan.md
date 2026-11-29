# Guardrail Telemetry Discrepancy: Origin Analysis and Remediation Plan

Status: **Proposed (awaiting User / Chief Scientist ruling)**. Investigation performed 2026-11-29
from the git record and tracked non-holdout documents only. No holdout bank or holdout JSON was
opened, and no new experiments were run.

## 1. The discrepancy

The pre-M4c R5 retained-baseline run (see
[pre_m4c_refactoring_plan.md](pre_m4c_refactoring_plan.md)) passed all 27 gates with zero
exclusions and zero `SproutBlockedMaxNodes`. However, every suite also reported nonzero
`sprout_budget_exhausted`, `candidate_list_truncated`, `lag_horizon_bound`, and (M4a)
`ring_period_bound` counts. Under the **current** text of
[repo-common.md](instructions/repo-common.md) Rule 5, any of these binding requires a stop and
escalation, and the agent skills list `SproutBudgetExhausted` as a guardrail beside
`SproutBlockedMaxNodes`. The question was whether earlier milestones hid limit hits, broke the rules
in force at the time, or followed a correctly approved design that the rules later misdescribed.

## 2. Findings from the record

| # | Date / commit | Finding | Evidence |
| :--- | :--- | :--- | :--- |
| F1 | 2026-11-08 `2ed11fd` | The original scaling plan defined separate classes. A **compute guardrail** "must never bind in an accepted run" (`max_nodes`; bind = exclusion). A **search bound** limits search depth and is allowed to bind observably. Lag search was specified to "stop at `TickBudget` exhaustion". | `git show 2ed11fd:doc/coordinate_free_scaling_plan.md` lines 86, 142–145, 199–202 |
| F2 | DR #32 | `max_reactive_lag`, `.take(6)` candidate cap, and ring range `2..=6` were reclassified as **pre-registered search bounds** with binding telemetry (`LagHorizonBound`, `CandidateListTruncated`, `RingPeriodBound`). | [decision_records_m0_m4a.md](archive/decision_records_m0_m4a.md) row 32 |
| F3 | M2a `e9fc185` | The per-port replay budget slice is classed **Derived** (a fairness allocation that stops unsolved exogenous drivers starving other ports). It is not a compute guardrail. `SproutBudgetExhausted` is its observation counter. | [parameter_changelog_m2_m4b.md](archive/parameter_changelog_m2_m4b.md#parameter-028); [parameter_inventory.md](parameter_inventory.md) |
| F4 | M2a → M4b | Every milestone acceptance record **published** these counts as observable totals, for example M2a `sprout_budget_exhausted=93,819` and 50-bank `4,692,105`, M3 `1,231,141`, M4a `367,612`, and the M4b preservation total `83,072`. Nothing was concealed. | [research_record_m0_m4b.md](archive/research_record_m0_m4b.md) §9.2 and lines 438–441, 524–525, 566–570, 672, 713 |
| F5 | M4b plan, DR #53 | The Chief Scientist explicitly ruled that a binding compute guardrail excludes the case, while "a depleted search allocation (`consolidation_budget_exhausted`) is an observable missed opportunity, never a passing discovery". | [milestone_4b_plan.md](archive/milestone_4b_plan.md) line 87; [decision_records.md](decision_records.md) DR #53 |
| F6 | 2026-11-21 `787b0bf` | A **governance refactor** (swarm escalation hierarchy and role skills) rewrote Rule 5 to "stop and escalate when … a structural limit, guardrail (`SproutBlockedMaxNodes`, `SproutBudgetExhausted`), starvation cliff, **search bound**, or … constant binds". It also added `SproutBudgetExhausted` to the worker "never mask guardrail" list. No DR reclassified the counter, and the code, inventory, and checker were not changed. | `git show 787b0bf -- docs/instructions/repo-common.md` |
| F7 | Code | [`guardrail_bound`](../src/config.rs) and [`classify_case_outcome`](../src/stats.rs) exclude only on max-node hits. [check_retained_baselines.py](../scripts/check_retained_baselines.py) asserts zero max-node/exclusions only. This matches F1–F5 and does not match the F6 wording. | Source |
| F8 | Gap | The original plan (F1) intended the `.take(6)` candidate cap to receive the same **iterative deepening** as lag search. DR #32 deferred deepening, and only lag deepening landed (M2a). The candidate cap's "sensitivity evidence" is gate pass rates at cap 6, not a sweep over alternative caps. M3 records 843K truncations per 100 seeds. | Changelog parameters 005–007; R5 counter table |
| F9 | Tooling | `inspect_verify_json.py` defaults missing counter fields to `0`. Older receipts that lack a field must not be read as a verified zero. | [inspect_verify_json.py](../scripts/inspect_verify_json.py) |

## 3. Diagnosis

1. **Root cause: documentation drift, not hidden failures.** Through M2b, the rules in force
   (F1–F3) permitted search bounds and derived budget allocations to bind observably, and the counts
   were published (F4). M2a and M2b closed before `787b0bf`, so they complied with their rules.
2. **M3, M4a, and M4b closed after `787b0bf`** while the new Rule 5 wording was in force. Their
   nonzero counts were published, not escalated as Rule-5 events. M4b's plan carries an explicit
   Chief Scientist classification for the consolidation budget (F5), but no DR applies the same
   classification to `sprout_budget_exhausted` or to the search-bound counters. Those closeouts were
   therefore *procedurally unratified* under the then-current wording. They were not *scientifically
   invalid* under the classification framework in F1–F3 and F5.
3. **Equal-compute claims are unaffected by design.** H5 compares arms under the same total tick
   budget (Charter "Equal compute"). An arm that exhausts its allocation has used exactly its share.
   Exhaustion bounds the *optimality* of what each arm found. It does not create *unfair* compute.
   Cases that failed because of exhaustion counted as failures, never as exclusions, so gate
   attainment is conservative.
4. **One residual scientific gap is real (F8).** The candidate cap was meant to be adaptive and
   never was. Gates passed with it, so attainment claims stand. However, claims of near-optimality
   against the Bayes/ε-machine yardstick (Charter §5.2) and M3 compression (H4) are qualified until
   the cap's sensitivity is measured.
5. **Aggregated counts are not per-seed failure rates.** The large totals repeat across ticks,
   ports, arms, and gates. The record does not yet attribute them to solved or unsolved cases, so
   their effect on any individual result is unknown.

## 4. Remediation plan

The steps run in order. R-G1 to R-G3 are documentation and tooling only, and R-G4 is
non-holdout experimentation. None reopens a consumed holdout range.

### R-G1 — Chief Scientist classification ruling (Level 2, required first)

Record a DR that classifies each counter explicitly.

| Counter | Proposed class | Accepted-run rule |
| :--- | :--- | :--- |
| `sprout_blocked_max_nodes` | Compute guardrail | Must be 0; bind = exclusion (unchanged) |
| `sprout_budget_exhausted` | Derived compute allocation (equal-compute share) | May bind; must be reported per arm and per task; never a passing discovery |
| `consolidation_budget_exhausted` | Derived compute allocation (DR #53) | Same as above (ratify existing ruling) |
| `candidate_list_truncated`, `lag_horizon_bound`, `ring_period_bound` | Pre-registered search bound (DR #32) | May bind; report; escalate only if a gate fails or the R-G4 attribution threshold is exceeded |

The DR must state that M3/M4a/M4b closeouts are **ratified retrospectively** under this
classification. If the Chief Scientist instead rules that any of these is a true guardrail, go
directly to R-G5 for that counter.

### R-G2 — Align governance text with the ruling

- Amend [repo-common.md](instructions/repo-common.md) Rules 3 and 5 and Rule 7 worker item 1, plus
  the orchestrator, chief-scientist, and watchdog skills. Make "guardrail" mean compute guardrails
  only, and make the stop-and-escalate trigger for search bounds and derived allocations
  conditional: a gate failure, or the R-G4 attribution signal.
- Record the 2026-11-21 drift and this ratification in
  [research_record.md](research_record.md). Annotate the R5 entry in
  [pre_m4c_refactoring_plan.md](pre_m4c_refactoring_plan.md) to say the waivers are superseded by
  the DR.

### R-G3 — Tooling: make allowed-bind counters explicit

- `check_retained_baselines.py`: emit per-suite totals for every classified counter and fail if an
  expected counter field is **missing** rather than zero.
- `inspect_verify_json.py`: report missing counter fields as `missing`, not `0` (F9).
- Keep `classify_case_outcome` unchanged. Add a test that asserts budget and search-bound hits do
  not exclude a case while max-node hits still do.

### R-G4 — Attribution study (non-holdout seeds, M4c dev-scale budget)

On the existing non-holdout confirmation banks only:

1. Break the counters down by task × seed × port × arm, and by solved or unsolved outcome. Show
   whether hits concentrate on unsolvable exogenous drivers and controls, which is expected and
   benign, or on failed target ports, which would be a material missed opportunity.
2. Run a **candidate-cap sensitivity sweep** (`candidate_feature_cap ∈ {6, 12, 24}`) and an
   iterative-deepening variant on M2a and M3 dev banks. Measure gate attainment, Bayes-yardstick
   gap, and compression (H4) deltas. Measure `t_20` first and apply the 30-minute extrapolation gate.
3. Run a budget-headroom check (`TickBudget × {1, 2}`) on the same banks. This shows whether
   exhaustion limits attainment; it does not test fairness.

Decision rule, to be pre-registered in the R-G1 DR: if no gate's attainment or yardstick gap
moves beyond its pre-registered margin, the results stand and are only annotated. Otherwise, go to
R-G5.

### R-G5 — Conditional re-work (only if R-G4 shows material effect)

- Replace the fixed cap with a reasoned Derived Scaling Law, such as iterative deepening as
  originally intended in F1, or re-derive the budget allocation. Re-bless golden traces under Rule 4.
- Re-validate the affected milestones' hypotheses on **fresh, disjoint, pre-registered** banks.
  Allocate a fresh 100-seed holdout only with Chief Scientist `S3` authorization. Never reopen
  consumed ranges.
- Downgrade any affected near-optimality claims in the research record until re-validation passes.

## 5. Affected claims (interim status until R-G1 and R-G4 complete)

| Milestone / hypothesis | Gate attainment | Qualification needed |
| :--- | :--- | :--- |
| M2a / H2, M2b / H3 | Stands (rules in force were followed) | Near-optimality vs. yardstick pending R-G4 (candidate cap) |
| M3 / H4 | Stands | Procedural ratification (R-G1); compression optimality pending R-G4 |
| M4a / H5–H6 | Stands; equal compute intact | Procedural ratification (R-G1) |
| M4b / H7 | Stands; theorem witnesses are independently checked and unaffected | Procedural ratification for sprout counters (R-G1) |

## 6. Pickup notes

If this work is interrupted, resume at the first incomplete R-G step. Evidence pointers: the
commits `2ed11fd`, `787b0bf`, and `e9fc185`; DR #32 and DR #53; and the R5 counter table in
[pre_m4c_refactoring_plan.md](pre_m4c_refactoring_plan.md). R5 raw non-holdout reports exist only
in the prior session workspace and are not tracked, so regenerate them with
`python3 scripts/check_retained_baselines.py --require-clean` if needed.
