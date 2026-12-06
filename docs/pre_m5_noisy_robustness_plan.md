# Pre-M5 Noisy-Robustness Diagnostic Work Plan

**Date:** 2026-12-05

**Status:** Complete (`WP0`–`WP4`, `DR #64`); exploratory diagnostic record only — not an M5 pre-registration or gate change

**Purpose:** Resolve the M4c Noisy k=2 binding question and characterize the noisy
transfer failure modes before M5/H9 is pre-registered.

**Protocol amendment, 2026-12-06 (Chief Scientist):** M4c's source and target
loops use unbounded `TickBudget` (`src/harness/transfer_runner/mod.rs`); the
study scale leaves unbounded budgets unchanged and does not directly multiply
equal-compute node-eval caps (`src/harness/study.rs`). Thus the literal DR #58
tick-budget intervention is a no-op, not a relaxed-limit test. Verify it by
deterministic tests, not seed runs. WP2 instead uses the explicitly defined
exploratory target-envelope intervention below; it is not literal R-G4
compliance. DR #63 and its M5 scaling-law obligation remain unchanged.

## 1. Decision Context and Scope

M4c is closed under DR #63, recorded in the [decision-record index](./decision_records.md).
Its confirmation range `20_600..=20_699` and single-shot holdout
`60_200..=60_299` are permanently closed. Do not rerun, inspect for tuning, or use
either range to choose a mechanism, threshold, or noise level.

DR #63 assigned disposition (b) to `eval_cap_exhausted` /
`episode_envelope_exhausted` on M4c's k=2 Noisy related cells, with a Noisy
eval/envelope Derived Scaling Law owed in M5. This plan gathers non-gating
diagnostic evidence for that obligation and for M5/H9's width comparison. It
does not revoke that disposition: any change requires a separate Chief Scientist
ruling and decision record.

The evidence motivating this work is in [the archived M4c plan](./archive/milestone_4c_plan.md#61-binding-dispositions-dr-58-rule-5--required-complete-before-s4)
and [M4c holdout attainment summary](./evidence/m4c/phase5_holdout_attainment.md).
In brief, the Noisy k=2 family rates ranged from 5% to 99%; a pooled gate passed
because of the SharedTapLfsr cell; the k=1 Noisy related cells had no transfer;
and the DR #58 paired `TickBudget × {1, 2}` rerun was not performed before the
k=2 Noisy disposition.

### Questions to answer

1. Does doubling the frozen target eval envelopes change paired outcomes or the
   G4C.3/G4C.4 diagnostic verdict for the affected Noisy cells? Which arm and
   pipeline stage changes, and how much extra work is used?
2. Are failures concentrated in source promotion, target macro binding,
   post-binding lock, or noise-sensitive acceptance/refutation?
3. Does transfer decline sharply with noise, or degrade gradually, when noise
   is matched per bit across widths?
4. What evidence and theoretical derivation are needed before M5 can lock a
   Noisy allocation law and an H9 comparison that separates width from noise?

### Non-goals

- Do not reopen M4c, change its gates, reinterpret its consumed holdout, or
  revise DR #63 by inference.
- Do not treat exploratory rates, this plan's diagnostic runs, or an epsilon
  sweep as confirmatory evidence or new gates.
- Do not change learner acceptance/refutation rules or Charter §§2–3 in these
  diagnostic phases. Any mechanism change requires a separate scoped decision.
- Do not claim that matching symbol noise or per-bit noise makes all widths
  equivalent; report the declared channel and derived noise quantities.

## 2. Governance and Seed Isolation

Follow Charter §2.8 and repository Rules 5–9. Keep `Clean` and `Noisy` strata
separate; publish each family and width separately; report shared-source
dependence rather than treating source-related cells as independent replicates.
Only `SproutBlockedMaxNodes` excludes a case. All other bindings count as
failures and must be attributed by task, arm, and pipeline stage.

The following non-holdout diagnostic allocations are reserved before any run:

| Purpose | Reserved seeds | Design |
| :--- | :--- | :--- |
| Paired exploratory envelope diagnostic | `3_400..=3_499` | 100 identical seeds at each envelope factor |
| Noise characterization sweep | `3_500..=3_519` | 20 identical seeds across all sweep points |

### WP0a collision check and reservation ledger

At `afd8703`, the canonical and exploratory registries in
[`src/stats.rs`](../src/stats.rs), tracked test fixtures and seed-range tests,
the documented run ledgers and ranges, and `docs/retained_baselines.json` were
checked without opening holdout evidence data. No collision was found.
The nearest documented M4c exploratory and locked-development banks are
`3_000..=3_199` and `3_200..=3_399`
([ledger](archive/milestone_4c_plan.md#43-disjoint-seed-bank-ledger--retained-baseline-gate));
the latter ends immediately before the first reservation. The registry overlap
check is retained as `pre_m5_reservations_are_disjoint_from_registered_banks`.

| Reservation | Inclusive range | Dedicated owner | Status |
| :--- | :--- | :--- | :--- |
| Paired envelope-budget diagnostic | `3_400..=3_499` | `PreM5DiagnosticOwner::Budget` | Released for unchanged exploratory design; see §6 |
| Noise characterization | `3_500..=3_519` | `PreM5DiagnosticOwner::Noise` | Released for unchanged exploratory 5-point `q` sweep; see §6 |

`PRE_M5_DIAGNOSTIC_RANGES` centrally blocks unrelated milestone, exploratory,
and study runs, including with `--holdout`; only the corresponding dedicated
diagnostic owner can pass its reservation guard. All canonical holdout banks
are still checked for both owners, and no existing `allow_with_flag` changed.
`tests/pre_m5_seed_guard.rs` covers ownership, overlaps, boundaries and
refusals. These are not confirmation or holdout banks; never silently
substitute seeds. WP0b's CLI/configuration path and enforced manifest, and the
authorized smoke, are complete; see the verified execution record in §6.

### WP0b verification incident, 2026-12-06

At worktree commit `760893a`, a verifier mistakenly launched the following
command before the CLI and manifest passed independent verification:

```text
target/debug/arkhe pre-m5-diagnostic --allocation budget --seed-offset 3400 --seeds 100 --output /tmp/pre_m5_no_run.json
```

The verifier reports stopping it after 120 seconds. The coordinator confirmed
that no matching process remained and the requested output file was absent.
The binary provenance and which seeds or trajectories actually executed are
unknown. The verifier attests that no partial outcomes or counters appeared in
its session or were used for decisions; it saw only the 120-second running
status and stopped the process without reading further output. Unobserved
internal computation or lost process output cannot be ruled out. No
confirmation or holdout range was requested.

**Chief Scientist ruling:** treat the Budget bank as possibly exercised, not
unused. It may be reused for the unchanged exploratory design only if the
verifier rules out exposure to or use of partial outcomes, the CLI, manifest,
output-path and scientific-semantics prerequisites pass independent
verification, and the coordinator records release. The Chief Scientist confirmed
that the attestation satisfies the no-observed-or-used condition; unobserved
computation does not itself establish exposure. If evidence of
outcome exposure later emerges, stop for further adjudication. Keep all 100
seeds, factors, and arms; do not select seeds or make confirmatory claims.
Diagnostic runs and analysis remain frozen until release.

Before each finite run, record the source commit, clean/dirty status, exact
command, configuration, seed range, and output path. Raw JSON/JSONL and
intermediate traces belong in `/tmp/`; commit only concise scientific summaries
and canonical evidence required by repository policy.

## 3. Work Packages

### WP0 — Freeze the diagnostic protocol and seed map

**Owner:** Level 1 coordinator  
**Inputs:** This plan, DR #58, DR #63, the M4c task registry and closed-range
registry.

1. Confirm the eight Noisy related cells:
   `RhythmRecombination`, `SharedTapLfsr`, `SpatialCA`, and `Level2Composite`,
   each at `k = 1` and `k = 2`.
2. Confirm the two proposed seed allocations are unused, add the appropriate
   central run guards, and record the reservation in the run ledger. Do not
   change `allow_with_flag` for any consumed bank.
3. Resolve the exact CLI/configuration path for the explicit envelope
   intervention. Reuse the canonical paired transfer runner and task registry;
   do not clone the M4c verifier or weaken its scoring predicates.
4. Freeze a run manifest containing task IDs, seed IDs, arm IDs, envelope factors,
   noise settings, source-cache identity, expected output fields, and commands.

**Exit evidence:** committed manifest/guard change and a smoke run on no more
than 20 seeds, with no holdout or confirmation access and no gate interpretation.

**Isolation repair, 2026-12-06 (Chief Scientist):** before diagnostic runs,
close the previously consumed M1–M3 v1, M3 v2, and M4a confirmation ranges in
the canonical registry and reject seed spans that overflow `u64`. Historical
receipts remain unchanged; guard tests do not execute the closed seeds.

### WP1 — Add stage-attributed diagnostic telemetry

**Owner:** implementation worker, scoped by Level 1  
**Goal:** make the existing Noisy funnel observable without changing learner
decisions.

For each task × seed × arm, report:

- source promotion attempts, acceptances, rejections, promotion count, and net
  MDL gain;
- target macro-sprout attempts/acceptances and `target_wake_macro_calls`;
- post-binding lock result and lock time;
- per-port eval and episode-envelope consumption and every relevant binding
  counter;
- candidate rejection/pruning reason where available, including whether the
  decision followed an observed disagreement;
- source-cache key or equivalent source identity, so shared-source outcomes can
  be clustered and attributed.

Telemetry must distinguish “no candidate was attempted” from “candidate tried
and rejected.” Do not infer a mechanism from an aggregate lock rate alone. Keep
telemetry finite and deterministic; do not silently substitute missing values.

**Exit evidence:** focused tests showing telemetry is emitted for source
rejection, no macro attempt, accepted macro with failed lock, and a successful
lock; existing behavior and gate calculations remain unchanged.

**WP1a source instrumentation:** source promotion evaluation, rejection
reasons, commits, and committed MDL gain are recorded in the source outcome;
Arm B also records its selected source identities. Focused fixtures are
`source_promotion_telemetry_distinguishes_no_attempt_disagreement_and_other_gate1`,
`source_promotion_candidate_guard_rejection_is_not_no_attempt`, and
`source_promotion_telemetry_records_actual_commit_and_mdl_gain`.
The library test suite intentionally exercises a max-node refusal in
`src/structural/growth/tests/core.rs`; this is a synthetic guard test, not a
diagnostic case or a scientific exclusion.

**WP1b target/per-port instrumentation:** implemented in `4b867ef` with
verification fixes `2d68199` and `b69d070`. Arm and port observations preserve
unknown values; shared episode-envelope consumption is reported only at arm
level. `target_wake_macro_calls` counts added call sites, not runtime
invocations. The four `wp1_exit_*` tests in
[`telemetry_tests.rs`](../src/harness/transfer_runner/telemetry_tests.rs)
exercise production source/target runners and oracle-derived lock results.
The failed-lock fixture adds a second target port to the fixed SpatialCA test
task; it is not a diagnostic run. A fresh verifier passed
`cargo test --locked && cargo test --locked --test golden_traces` at `b69d070`
(352 passed, 2 ignored; golden trace bit-identical), plus
`source_accounting_does_not_change_retained_gate_outputs`.

**Source accounting ruling, 2026-12-06 (Chief Scientist):** the retained M4c
summary omits Arm B's selected source counters. Do not infer a historical
binding or revise DR #63. Add a separate forward-only verifier audit, preserving
the retained gate predicates and results, and enforce it before diagnostics.
Audit every generated source-cache entry once by source ID, width, regime, and
seed; attribute each case to related sources, selected Arm B sources, and
consulted candidates including empty candidates skipped before selection.
Unconsulted sources are run-level observations only. Missing telemetry is
unknown, not zero. Deduplicate run totals and keep case references separate.
Stop and report a max-node binding anywhere in the cache; a dependent case is
excluded. Other dependent bindings count as failures and require triage. Keep
the four-component `sprout_budget_exhausted` identity without double-counting
its aggregate, and do not claim Rule-5 cleanliness when this audit disagrees
with the retained gates. Synthetic tests must cover selected, skipped-empty,
unconsulted, shared, missing, and multi-source entries, both binding classes
and precedence; verify unchanged predicates, factor-1 identity, deterministic
attribution, and golden traces before seeds.

**User ruling, 2026-12-06 (interpretation of "stop" and audit stop semantics):** `SproutBlockedMaxNodes`
is a guardrail against excessive compute; when it binds it is a limit to be
evaluated, not a reason to abort shared runners. "Stop" therefore means *halt
analysis and report for evaluation*, applied after the run by the audit and the
diagnostic pipeline. Only `SproutBlockedMaxNodes` (`AuditStatus::Excluded`) or
incomplete/unknown telemetry sets `stop = true` and refuses analysis;
non-guardrail bindings (including in unconsulted source-cache entries) remain
`AuditStatus::Failed` run-level observations for WP2/WP4 triage with
`stop = false` and `analysis_allowed = true`. Canonical source/target loops and
retained gate behavior (exclude-and-log) are unchanged; no runner panic or batch
cancellation is committed. Any experiment-only runner modification must be
applied in a throwaway worktree and never committed.

**Forward source-accounting subphase:** `SourceAccountingAudit` is separate
from the retained M4c gate verdicts and task summaries. It records each cache
key once, the related/consulted/selected case references, target-arm counters,
and independent Rule-5 statuses. Absent candidate lookups are recorded as
known not generated, not as zero counters; a missing referenced entry or
unrecorded telemetry is unknown. Case coverage must match the observed
task-by-seed product, and target totals are unavailable if it does not.
Wake-only source reference counters are reported separately because the fork
shares their prefix; they are not added to source totals. `lag_deepening_steps`
is an observation, not a binding; budget component totals include the aggregate
once, with its identity checked. A binding in an unconsulted entry remains a
run-level observation; only a max-node binding sets `stop`, while non-guardrail
bindings in unconsulted entries record `AuditStatus::Failed` with `stop = false`
(per the User ruling above). Any max-node binding sets `stop`, and
`require_complete_for_diagnostics` then refuses analysis; the runner itself is
not interrupted. The separate audit's status,
not retained `all_passed`, is the Rule-5 accounting result. Counters are read
after the run and never feed learner decisions.

The synthetic `source_accounting_synthetic_dependencies_totals_missing_and_precedence`,
`source_accounting_does_not_change_retained_gate_outputs`, and
`synthetic_selection_records_skipped_empty_and_stops_before_unconsulted`
fixtures exercise the accounting and selection paths. The first deliberately
injects a max-node counter and checks the audit's stop flag: this is a
synthetic guard test, not a scientific-run exclusion. No diagnostic seeds are
authorized by these tests. The future diagnostic runner must call
`require_complete_for_diagnostics` before analysis and satisfy the remaining
protocol prerequisites; the CLI and manifest remain pending.

**WP0b-a paired-cap checkpoint:** `7fd9b63` implements the paired cap core;
`b2e55b7` proves the M4c runner's unbounded `TickBudget` no-op without seed
runs. A fresh verifier passed `cargo test --locked` (356 passed, 2 ignored),
`cargo test --locked --test golden_traces`,
`cargo test --locked --test paired_target_envelope`, and
`cargo test --locked --test m4c_unbounded_tick_budget`; factor-1 identity and
retained-gate invariance passed. The ordinary SpatialCA/k1/clean seed-0
fixture, not a diagnostic run, had `candidate_list_truncated` A/B/C =
`16/16/15` at baseline and
`16/16/19` at factor 2. Baseline C had `eval_cap_exhausted = 34` and
`episode_envelope_exhausted = 218` (aggregate `252`); these were zero at
factor 2. No max-node guardrail bound. The Chief Scientist confirmed these as
Rule-5 bindings, not a general scaling law: candidate truncation is pending
Level-1 arm/port/stage/outcome attribution; C eval/envelope bindings are
pending WP2 paired attribution and Chief Scientist disposition. Implementation
may continue; the smoke still requires the manifest, isolation, and audit
prerequisites. Non-guardrail bindings count as failures in scored cases.

**WP0b-b source-cache isolation:** `8d7ddfa` keys source trajectories by the
effective noise model as well as source, width, regime, and seed. The
`source_accounting` integration test checks same-noise sharing and
different-noise isolation in a real batch; historical missing noise identity
remains unknown. A fresh verifier passed `cargo test --locked` (358 passed,
2 ignored), `cargo test --locked --test golden_traces`, the source-accounting
tests, factor-1 identity, and retained-gate invariance. Only ordinary seed 0
was used for this checkpoint.

### WP2 — Paired exploratory envelope perturbation

**Owner:** verification worker under Level 1; Chief Scientist reviews the
scientific disposition  
**Runs:** all eight cells from WP0, with Arms A/B/C, on the same 100 seeds at
target-envelope factors `{1, 2}`. For each task and seed, first execute the
canonical baseline and freeze `a = raw_A₁`, `b = raw_B₁`. Baseline caps are
`B₁ = a`, `C₁ = max(a, b)`; perturbed caps are `B₂ = 2a`,
`C₂ = 2max(a, b)`. Do not derive `C₂` from relaxed B, which would compound the
intervention. Preserve A, source libraries, common stream, horizon, learner
rules, and all other configuration. Derived stage caps follow the ordinary
envelope machinery; log actual values rather than assuming they doubled. Stop
on overflow or unusable zero references, and report any actual-cap overrun.

Factor 2 breaks equal-compute and may break causal containment. Report A/B/C
separately, with raw work, nominal caps, B/A and C/A ratios, and excess over
`max(A, B)`. Results estimate only this specified cap intervention; they do not
demonstrate an equal-compute transfer advantage or establish a scaling law.
Do not substitute a finite `TickBudget` baseline: its derivation and use
require a separate Level-2 protocol.

For every pair, publish pass-to-fail and fail-to-pass discordance counts,
exact two-sided McNemar p-values, paired outcome rates, effect-size estimates
with intervals, `G4C.3`/`G4C.4` diagnostic predicates, and per-arm/per-port
binding attribution. Report the `k=1` cells as characterization only; they are
not part of the locked Noisy G4C.3 gate.

Use the existing DR #58 R-G4 criteria to inform review of the relevant
registered cells, not as a claim of literal R-G4 compliance:

1. Did any diagnostic gate verdict flip?
2. Did any task's paired pass count change significantly by exact two-sided
   McNemar at the already-established `α = 0.01 / M_stratum`?
3. Did any metric with an existing pre-registered margin move beyond that
   margin?
4. Do bindings attribute to unsolvable/control cases or cases that pass at both
   envelope factors, or to the failures whose outcomes change?

Use `α = 0.01 / 4` for G4C.3 and `α = 0.01 / 1` for G4C.4; k=1 is
characterization only. Do not invent a new margin or pool tasks to create a
pass. No change does not establish equivalence or justify disposition (a).
This exploratory result does not automatically amend DR #63. If the evidence
supports a different disposition, request a separate ruling before changing
the recorded (b). If relaxation changes outcomes, retain the binding
attribution and use the observed relationship as input to the M5 Derived
Scaling Law—do not set a scalar multiplier from this run.

Before running seeds, test factor-1 identity with the canonical runner,
effective factor-2 caps and derived-cap telemetry, tick-scale no-op,
overflow/zero handling, deterministic pairing, and unchanged predicates and
binding counters.

**Exit evidence:** paired machine-readable output in `/tmp/`, deterministic
analysis command, and a concise report with per-task/arm results and all
discordant cases attributable to pipeline stage.

### WP3 — Per-bit-matched exploratory noise characterization

**Owner:** characterization worker under Level 1  
**Runs:** the eight Noisy related cells from WP0, all three arms, on the same 20
seeds across the following exploratory per-bit flip probabilities:

`q ∈ {0, 0.0251, 0.0267, 0.0333, 0.05}`.

The nonzero points are the per-bit flip rates induced at `ε_symbol = 0.05` for
the existing `k ∈ {8, 4, 2, 1}` encodings, respectively; they are therefore
derived from the existing width/noise setup, not selected from outcomes. For
each `k`, compute the symbol-substitution parameter needed to realize each
`q` under the implementation's declared channel:

`q = ε_symbol · 2^(k−1) / (2^k−1)`.

Verify the mapping against the channel implementation before running. Log both
`ε_symbol` and `q`, plus `channel_substitution_entropy_bits` and the
per-target-port `compound_reactive_entropy_bits` model using each port's
actual noisy-driver dependencies. For Level2Composite, ports 3, 4, and 5
depend on drivers `(0,1)`, `(1,2)`, and `(2,0)`, respectively: `m = 2` per
port, with a three-driver union reported separately. This `m + 1` channel
composition is a per-port proxy, not the exact entropy of the nonlinear target
or joint task. Derive and document dependencies for every registered target.
Do not compare widths using only a shared symbol-level epsilon. This sweep is
exploratory and small-sample: show per-seed outcomes and uncertainty, but do not
apply acceptance thresholds or select a confirmatory point from the resulting
curve.

**Analysis:** plot or tabulate source promotion, macro binding, lock, and
per-arm budget outcomes against both `q` and reactive entropy. Look for an
abrupt transition versus gradual degradation, and report family-specific
curves. Include the `q=0` control and do not pool across families or widths.

**Exit evidence:** a reproducible table/plot and the exact transformation from
per-bit to symbol-level noise, checked against
[`epsilon_machine.rs`](../src/env/epsilon_machine.rs).

### WP4 — Mechanism adjudication and M5 handoff

**Owner:** Chief Scientist, with Level 1 evidence synthesis  
**Inputs:** WP1–WP3 summaries and archived M4c evidence.

Deliver a short decision memo answering the four questions in §1. The memo must
separate measured facts from hypotheses:

- If doubled envelopes remove binding-associated failures, specify the
  mathematical quantity the M5 allocation law must scale
  with (including width, reactive entropy, and observed work); derive it before
  proposing constants.
- If envelope relaxation does not account for failures, identify which measured
  funnel stage dominates and propose a separately scoped mechanism investigation.
  Any noise-aware decision rule must preserve Charter §§0–1's fallibilist
  asymmetry; it may model declared channel noise but must not make disagreement
  inconclusive by fiat.
- If the epsilon curve suggests a sharp boundary, state the mechanism that
  could produce it and a falsifiable follow-up. If it is gradual, state which
  budget/sample-complexity relationship remains to be derived.
- Record the k=1 Noisy zero-transfer result as a revisit finding; do not repeat
  DR #62's information-theoretic exclusion as a settled impossibility.

The M5/H9 pre-registration must then specify matched-noise comparisons across
`k ∈ {1, 2, 4, 8}`, per-family reporting, width-specific feasibility evidence,
and a separate test of `TRUNC` lifting within the ring fragment. Gate thresholds,
yardsticks, and any Derived Scaling Law require a reasoned Rule-9 basis and
Chief Scientist sign-off before confirmation. This diagnostic plan does not
authorize a new M5 holdout.

**Exit evidence:** Chief Scientist decision record or explicit disposition memo,
updates to `parameter_inventory.md` and the M5 plan only if a law or gate is
approved, and an identified owner for each unresolved mechanism question.

## 4. Phase and Validation Rules

Keep each implementation phase to one commit. A telemetry-only change must
leave behavior and existing gate results unchanged; run focused tests and
`golden_traces` for behavior-preserving commits. If behavior, a parameter, or a
pre-registered predicate changes, stop and obtain the required Level-2 decision
before implementing it. Never weaken a test to fit these diagnostics.

Before any later M5 `S3`/`S4` request, follow the full retained-baseline and
statistical evidence requirements in [repository Rule 6](./instructions/repo-common.md#architectural-integrity--parameter-discipline)
and the [milestone plan template](./templates/milestone_plan_template.md).
These exploratory runs do not satisfy confirmation, holdout, or `S3`/`S4`
preconditions.

## 5. Completion Checklist

- [x] M4c consumed ranges remain closed and were not accessed (`src/stats.rs`,
      `f988a34`, `tests/pre_m5_seed_guard.rs`; WP2 `3_400..=3_499`, WP3
      `3_500..=3_519`).
- [x] Diagnostic seed ranges passed collision checks and were centrally guarded
      before execution (`0196567`, `f988a34`; `tests/pre_m5_seed_guard.rs`).
- [x] Paired envelope runs preserve identical seeds and arm pairing; A/B/C
      results, equal-compute deviations, and exact McNemar outputs are published
      per cell without literal R-G4 claims
      ([`wp2_budget_summary.md`](evidence/pre_m5/wp2_budget_summary.md)).
- [x] Bindings and outcomes are attributed by task, arm, port, and pipeline
      stage, with shared-source clustering
      ([`wp2_budget_summary.md`](evidence/pre_m5/wp2_budget_summary.md)).
- [x] The noise sweep uses a verified per-bit-to-symbol mapping and reports
      both channel and reactive entropy
      ([`wp3_noise_summary.md`](evidence/pre_m5/wp3_noise_summary.md)).
- [x] Exploratory findings are not presented as new gates or confirmatory
      evidence ([`wp4_disposition_memo.md`](evidence/pre_m5/wp4_disposition_memo.md),
      [`DR #64`](decision_records.md)).
- [x] Chief Scientist separately adjudicated `DR #63(b)`, parameter laws,
      Charter §§2–3, and M5 gates ([`DR #64`](decision_records.md);
      [`wp4_disposition_memo.md`](evidence/pre_m5/wp4_disposition_memo.md) §3).
- [x] M5 pre-registration inputs deconfounding width from noise and retaining
      per-family results are specified with named owners `UMQ-1`..`UMQ-5`
      ([`wp4_disposition_memo.md`](evidence/pre_m5/wp4_disposition_memo.md) §5;
      [`DR #64`](decision_records.md)).
- [x] Every completion claim links to a command/output, test, commit, or
      decision record (§5–§6, [`wp2_budget_summary.md`](evidence/pre_m5/wp2_budget_summary.md),
      [`wp3_noise_summary.md`](evidence/pre_m5/wp3_noise_summary.md),
      [`wp4_disposition_memo.md`](evidence/pre_m5/wp4_disposition_memo.md),
      [`DR #64`](decision_records.md)).

## 6. Next Actions (execution state, 2026-12-06)

Committed: seed reservations/guards (`0196567`, `f988a34`), WP1a source
telemetry (`6ea0689`), forward source-accounting audit (`a5f1412`, verified
PASS), Copilot model correction (`90764bd`), and WP1b target telemetry
(`4b867ef`, `2d68199`, `b69d070`, verified PASS). WP0b-a paired caps and the
unbounded-budget proof (`7fd9b63`, `b2e55b7`), and WP0b-b noise-aware source
cache (`8d7ddfa`), are also verified PASS. The stopped Budget attempt is
recorded above; confirmation and holdout ranges were not requested. CLI and
manifest repairs (`3685871`) passed scoped verification for the validation-only
mode and the fixed seed-0 fixture. Output writing is deliberately simple:
accept only a direct `/tmp/<name>` and never overwrite an existing file or
symlink. Hostile-process threat modelling is out of scope (user ruling,
2026-12-06), and the over-engineered `O_TMPFILE` and trust-boundary layers
(`03221a4`, `ec7db04`) were replaced by that simple writer. The three blockers
in item 2 are resolved below; no reserved seeds ran during their repair.

**Resuming in a fresh context:** act as Level-1 coordinator; run each item as
one worker phase (one commit, hooks on) followed by a fresh verifier. Seed
guards protect reserved/closed banks from each other but do not by themselves
enforce a run manifest, so the WP0b CLI must check its own allocation. The
deterministic `m4c_unbounded_tick_budget` test proves the M4c
`TickBudget × {1,2}` no-op without seed runs. Archived witness re-verification
in ordinary tests is invariant checking, not seed use.

**Current handoff — WP0–WP4 complete (`DR #64`); ready for M5 planning:**
See [`wp2_budget_summary.md`](evidence/pre_m5/wp2_budget_summary.md),
[`wp3_noise_summary.md`](evidence/pre_m5/wp3_noise_summary.md),
[`wp4_disposition_memo.md`](evidence/pre_m5/wp4_disposition_memo.md), and
[`DR #64`](decision_records.md). No M5 holdout is authorized here.

1. **WP1b target/per-port telemetry — verified PASS:** the four real-runner
   `wp1_exit_*` fixtures, retained-gate invariance test, and independent full
   test/golden pass provide the evidence above. Verification corrections were
   landed as separate follow-up commits with hooks enabled.
2. **WP0b diagnostic CLI + manifest:** the paired-cap core, factor-1 identity,
   `TickBudget` no-op, overflow/zero tests, noise-point source-cache isolation,
   CLI, enforced manifest, and smoke-span validation are verified above. Before
   any analysis, use only the assigned reserved bank and call
   `require_complete_for_diagnostics`; the manifest is frozen. The three former
   blockers, each completed as one worker phase followed by a fresh verifier:
   - **(a) Smoke span — verifier PASS (`c580c999`):** the full Cargo suite
     passed (374 passed, 2 ignored) and the golden suite passed (1 passed).
     `validate_pre_m5_diagnostic_seed_range` permits any owned, contained
     partial span of at most 20 seeds or the exact full allocation; the
     runner retains manifest-allocation containment and every other manifest,
     canonical reservation, ownership, and overflow check. Focused
     validation-only worker evidence:
     `cargo test --locked --test pre_m5_diagnostics direct_seed_validation_covers_exact_boundaries_without_executing_them -- --exact`
     (`1 passed`) and
     `cargo test --locked --test pre_m5_diagnostics validation_only_cli_accepts_a_twenty_seed_in_allocation_subspan -- --exact`
     (`1 passed`). No reserved trajectory executed.
   - **(b) Manifest enforcement — verified enforcement, User-accepted coverage
     (`6b01e01`):** the fresh verifier confirmed
     all frozen enforcement, the full suite (`378 passed`, `2 ignored`), and
     golden (`1 passed`). The four-field mutation coverage is accepted under
     the User ruling: **“Accept the four-field mutation coverage; proceed to
     (c).”** This records no verified PASS for the disputed demand for
     individual nested `audit_policy` mutation tests; no (b) repair was
     authorized or made. Focused rejection evidence:
     `cargo test --locked --test pre_m5_diagnostics mutated_ -- --nocapture`
     (`5 passed`). No reserved trajectory executed.
   - **(c) Per-port entropy dependencies — verifier PASS (`836e09f`):** the
     authoritative `cargo test --locked && cargo test --locked --test golden_traces`
     passed (379 passed, 2 ignored; separate golden 1 passed). Target dependency
     metadata now derives from
     the registered `T4GeneratorSpec` combiner topology and
     `T4SubTaskSpec.target_ports`. Every composed diagnostic target reports
     port 2 with drivers `(0,1)`. Level2Composite reports ports 3/4/5 with
     pairs `(0,1)/(1,2)/(2,0)`, so `m = 2` per port and the separately
     reported driver union has 3 members. Compound reactive entropy is labeled
     `compound_reactive_entropy_bits_per_port_proxy`; it is not a joint-task
     entropy. The focused registry test
     `cargo test --locked --test pre_m5_diagnostics
     registered_diagnostic_targets_derive_exact_per_port_driver_dependencies
     -- --exact` passed (`1 passed`). Worker pre-commit evidence:
     `cargo test --locked --lib` (`260 passed`),
     `cargo test --locked --test pre_m5_diagnostics` (`18 passed`),
     `cargo fmt --check`, and
     `cargo clippy --all-targets --all-features -- -D warnings` all passed.
     No reserved trajectory executed.

   **Budget-bank release, 2026-12-06 (Level 1):** (a) and (c) passed fresh
   verification; (b)'s enforcement and full/golden checks passed, with the
   User accepting the four-field mutation coverage over the verifier's
   additional nested-member test demand. The earlier no-observed-or-used
   attestation remains accepted under the Chief Scientist ruling above.
   CLI, frozen manifest, isolation, output-writing and scientific-semantics
   prerequisites are satisfied. Release `3_400..=3_499` only for the unchanged
   exploratory eight-cell, A/B/C, factors `{1,2}` design; no seed selection,
   confirmatory claim, or Noise-bank run is authorized by this release.

   **Next finite run (20-seed smoke):** use the clean release-record commit
   containing this entry, resolve and record its SHA before execution, and
   build `cargo build --locked --release`. Exact command:
   `target/release/arkhe pre-m5-diagnostic --allocation budget --seed-offset 3400 --seeds 20 --threads 1 --output /tmp/pre_m5_budget_smoke_836e09f.json`.
   Range `3_400..=3_419`; all eight frozen cells, three arms, factors `{1,2}`,
   canonical symbol epsilon `0.05`, independent substitution on all channels.
   Measure `t_20` and extrapolate the 100-seed paired run as `5 * t_20`;
   if it exceeds 30 min, escalate before any larger sweep. Apply the
   source-accounting analysis refusal before scientific analysis. No larger
   sweep is part of this resume request. Do not reopen output-path hardening.

   **Smoke receipt, 2026-12-06:** the exact command above completed at clean
   source commit `2dc2db4f6a1bae39e988204d0b277d2b642e2311`, using the freshly
   built release binary. Output SHA-256:
   `b4f9ca12080887ff21191a2978c124ee7dccef0b2bdc8577714b06e3b0cc057f`;
   frozen manifest FNV-1a-128 `6e0b896cd4116c5fb243d7463788944d`.
   `t_20 = 148.85137621 s`; `5 * t_20 = 744.25688105 s` (12.40 min),
   so the 30-minute runtime gate **passes**. This is a runtime projection,
   not permission to enlarge or select the seed bank.

   `python3 scripts/inspect_verify_json.py /tmp/pre_m5_budget_smoke_836e09f.json`
   recorded the receipt and elapsed time; its generic top-level provenance
   and binding summary does not recognize this diagnostic schema (missing
   fields are not zero). Targeted `jq` checks of the actual nested fields
   confirmed source SHA, clean provenance, seeds `3_400..=3_419`, A/B/C,
   factors `{1,2}`, eight tasks and 160 cases per factor, no case errors,
   complete audit coverage/telemetry, zero source/target max-node counters,
   and `5 * elapsed_seconds <= 1800` (`jq -e` returned `true`).
   Both audits report `status = Failed`, `stop = false`,
   `analysis_allowed = true`: this is **not Rule-5 cleanliness**.

   | Observed binding total | Factor 1 | Factor 2 |
   | :--- | ---: | ---: |
   | Shared source candidate truncation | 5,384 | 5,384 |
   | Shared source reserve clips | 1,279,893 | 1,279,893 |
   | Target candidate truncation | 14,594 | 15,582 |
   | Target reserve clips | 1,665,864 | 1,749,234 |
   | Target eval / episode / surgery exhaustion | 798 / 38 / 9 | 86 / 1 / 9 |
   | Target budget aggregate (not added again) | 845 | 96 |
   | Target consolidation exhaustion | 24 | 8 |

   Source totals describe the same shared cache, not two independent runs.
   Undecidable-candidate observations were 34,634 for shared sources and
   96,361 / 97,665 for targets; they are not silently interpreted as bindings.
   Chief Scientist triage leaves the listed bindings pending WP2
   arm/port/stage/outcome attribution; dependent non-guardrail bindings count
   as failures, never exclusions. DR #63(b) is unchanged; no scaling law,
   paired-outcome inference, or scientific acceptance follows from this smoke.

   **User ruling, 2026-12-06 (audit stop semantics — Option 1):** the User
   clarified that only `SproutBlockedMaxNodes` (`AuditStatus::Excluded`) or
   incomplete/unknown telemetry sets `stop = true` and refuses analysis, while
   non-guardrail bindings—including in unconsulted source-cache entries—remain
   `AuditStatus::Failed` observations for WP2/WP4 triage with `stop = false`
   and `analysis_allowed = true`. [`audit.rs`](../src/harness/transfer_runner/audit.rs)
   already implements this behavior, so no runner or audit code changes are
   required. DR #63(b), thresholds, and the frozen manifest remain unchanged.
   WP2 (100-seed Budget-bank run and analysis) is now unblocked.
3. **WP2 runs + analysis — complete (`ffdda37`):** executed
   `target/release/arkhe pre-m5-diagnostic --allocation budget --seed-offset 3400 --seeds 100 --output /tmp/pre_m5_budget_ffdda37.json`
   (`git_dirty: false`, `258.54 s`, SHA-256
   `736dca1fe7b38d6a209ca4f5b8ab8c8389dd36c3fef2920bc18740884b95a04c`,
   manifest `6e0b896cd4116c5fb243d7463788944d`). Both factor audits returned
   `status = Failed`, `stop = false`, `analysis_allowed = true` with `0` case
   errors and `0` `sprout_blocked_max_nodes`. No diagnostic gate verdict flipped
   (`G4C.3` `k=2`: `161/400 → 167/400`; `G4C.4` `k=2`: `35/100 → 28/100`), zero
   cells were significant by exact two-sided McNemar, and `DR #63(b)` stays
   unchanged. Full paired, A/B/C, source-cluster, port/stage, and discordant
   (`F3` `0→1` and `consolidation_ops.rs` `1→0` caching interaction) attribution
   is in [`wp2_budget_summary.md`](evidence/pre_m5/wp2_budget_summary.md).
4. **WP3 matched-per-bit noise sweep — complete (`531e06d`):** verified
   `q ↔ ε_symbol` (`ε_symbol = q·(2^k−1)/2^(k−1)`) against `noise.rs`,
   `epsilon_machine.rs`, `pre_m5_diagnostics.rs` (`18 passed`), and
   `PRE_M5_WP0B_DIAGNOSTIC_V1`; released `3_500..=3_519` at `531e06d` and ran
   `target/release/arkhe pre-m5-diagnostic --allocation noise --seed-offset 3500 --seeds 20 --output /tmp/pre_m5_noise_531e06d.json`
   (`git_dirty: false`, `16` threads, `114.68 s`, SHA-256
   `eafcbb431e54a52b25c49661cc84284f3b198a3cef8ab971d583a38dd81b2d97`). All 5
   points had `audit=Failed`, `stop=False`, `analysis_allowed=True`, `errors=0`,
   `sprout_blocked_max_nodes=0`. `q=0` passed `20/20` on all 8 cells (`G4C.3` /
   `k1` L2 / `G4C.4`); for `q >= 0.0251`, `k=1` collapsed (`0/20` `G4C.3`)
   despite lower entropy than `k=2`, while `k=2` split by family
   (`SharedTapLfsr` `20..16/20`, `RhythmRecombination` `1,0,1,1/20` target
   cliff, `SpatialCA` `11..0/20` source-driven, `Level2Composite` `12..0/20`
   gated on `spatial_ca_kernel`). See
   [`wp3_noise_summary.md`](evidence/pre_m5/wp3_noise_summary.md); ready for WP4.
5. **WP4 — complete (`DR #64`):** Chief Scientist disposition and M5/H9 handoff
   recorded in [`wp4_disposition_memo.md`](evidence/pre_m5/wp4_disposition_memo.md)
   and [`DR #64`](decision_records.md) (all four §1 questions, facts vs
   hypotheses, `DR #63(b)` scope refinement, `consolidation_ops.rs` Case-A fix,
   `k = 1` revisit finding, and M5/H9 owners `UMQ-1`..`UMQ-5`).
