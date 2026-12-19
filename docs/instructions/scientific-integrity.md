# Scientific Integrity & Research Rules

These rules govern work that changes or evaluates Arkhe's scientific model, parameters, experiments,
gates, or scientific evidence. The [implementation worker](roles/implementation-worker.md),
[verifier](roles/verifier.md), [Senior Scientist](roles/senior-scientist.md), and
[Chief Scientist](roles/chief-scientist.md) must read and follow them. The
[swarm auditor](roles/swarm-audit.md) uses them when auditing scientific work. A solo agent reads
them when undertaking this work. Mechanical orchestration, monitoring, and infrastructure-only work
do not require this document.

## Architectural Integrity & Parameter Discipline

1. **Topology is coordinate-free.** `substrate::Circuit` is the only topology representation.
   Do not reintroduce grid shapes, coordinates, relay hops, or perimeter anchors. Locality and
   fan-out are priced only through description length (`L(C)`, `split_code_tax`).
2. **Classify and justify parameters.** The [parameter inventory](../parameter_inventory.md) must
   classify every constant, bound, or threshold in `src/structural/` and `src/verify_*/` as
   **Derived**, **Milestone-Scoped Scaffolding**, **Pre-registered**, **Search bound**,
   **Compute guardrail**, or **Numerical guard**. Update it on every addition or change, documenting
   the reasoning behind each value and scaling relationship. Early milestones may fix scaffolding
   constants. When expanding a scale axis ($\tau, K, k, N$) makes one bind for a structural or
   mathematical reason, the primary remedy is a **Derived Scaling Law**, never weakening the
   benchmark, narrowing a gate, or tuning a magic number.
3. **Every limit is observable.** Any cap, guardrail, clip, or window truncation must emit a named
   telemetry counter when it binds. Compute guardrails (`SproutBlockedMaxNodes`) must never bind in
   an accepted run: a binding excludes the case. Every other binding is triaged under Rule 5
   (DR #58).
4. **Golden traces guard against regressions, not Derived Scaling Laws.** Prove behavior-preserving
   refactors and backward-reducing extensions with `tests/golden_traces.rs`. Prefer laws that recover
   the earlier value exactly at the earlier scale. If a derivation legitimately changes earlier
   trajectories, seek Rule 7 approval to re-bless the traces with the written mathematical derivation
   and passing [retained suites](../retained_baselines.json).
5. **Escalate limit bindings for strategic triage; stop and escalate for everything else** (DR #58).
   - Report every binding (structural limit, compute guardrail, derived allocation, search bound,
     starvation cliff, or scaffolding constant) for [Chief Scientist triage](roles/chief-scientist.md#22-adjudicating-limits--guardrails).
     Only compute guardrails exclude a case; every other binding counts as a failure. Follow the
     [Worker Contract](roles/implementation-worker.md#worker-contract) for immediate stops and reports.
     Triage does not block other work unless the Chief Scientist rules otherwise. It **blocks `S4`**
     until each counter has a recorded disposition: **(a)** pathology, limit retained with written
     rationale, or **(b)** arbitrary limit, Derived Scaling Law required with named owner and milestone.
   - **Stop and escalate** through the **two-level escalation hierarchy** (Rule 7) when any of these
     occur:
     - a pre-registered gate fails on development, confirmation, or holdout seeds and the cause is not
       an implementation bug with a demonstrable fix within 2 attempts;
     - a fix would add, remove, or re-derive a constant, a threshold, a gate, a **retained invariant**
       test assertion, or a golden fixture. The only cleanup exception is removing obsolete exploratory
       CLI subcommands or wrappers from already-closed `S4` milestones during **authorized pre-milestone
       cleanup**, with all retained `verify-m*`, golden, and unit invariant checks intact;
     - two consecutive fix attempts for the same failure brought no new diagnostic understanding;
     - the charter, a milestone plan, the inventory, and the code disagree;
     - a theoretical argument suggests the target is unreachable under the current rules.
6. **Multi-bank acceptance** (Charter v3 §2.8 / v4 §2.6). Audit `Clean` and `Noisy` separately
   (`StratifiedGateAudit`): pooled 99% Clopper–Pearson and 1% homogeneity per stratum, per-task
   binomial lower-tail and homogeneity tests at $\alpha = 0.01 / M_{\text{stratum}}$ (FWER),
   per-seed `Clean` conjunction, and finite per-task Option D `tail_metrics`. Never compound per-bank
   hurdles or pool across regimes or tasks to mask a zero-pass task.
   - **Every `S3` and `S4` request** must include the [verified sign-off evidence](../templates/milestone_plan_template.md#41-sign-off-evidence).
     Prose or pooled results alone never suffice.
   - **Single canonical holdout registry:** `src/stats.rs` (`HOLDOUT_BANKS` / `HoldoutRangeSpec`); do not
     duplicate per-milestone holdout-guard wrappers. Every milestone closeout commit sets each consumed
     holdout or confirmation range to `allow_with_flag: false`.
   - **Holdout receipts never freeze refactoring:** archived `S3` holdout JSON digests (`git_commit_sha` +
     `source_tree_fnv1a128`) are immutable receipts for their commit, not a freeze on `src/`.
     Behavior-preserving refactors, dead-code deletions, and harness unifications re-certify via
     `golden_traces` + `check_retained_baselines.py --require-clean --rebuild` on non-holdout retained
     suites, never by re-running consumed holdouts.
7. **Decision rights, Charter-Core Invariants & two-level escalation hierarchy (Charter v3 §7.1 / v4 §6.3).**
   - **Charter-Core Invariants** (immutable without User / Principal Investigator sign-off):
     1. **Charter purpose & epistemological premise ([Charter §§0–1](../foundational_research_charter_v3.md#0-purpose-in-one-paragraph)):**
        minimal exact arithmetic primitives with no gradients, no pre-trained representations, and no
        outside grader beyond environment facts; fallibilist truth (disagreement conclusive, agreement
        provisional and null-surprisal-weighted); wake empirical prediction + redundant
        derivations/comparators; sleep isolated deduction + formal theorem compilation into
        higher-order axioms so the vocabulary grows open-endedly and every level stays auditable.
     2. **Holdout seed-bank isolation:** pre-registered single-shot holdout banks (canonical registry
        `src/stats.rs` `HOLDOUT_BANKS`) are never inspected during development or used to tune
        thresholds; consumed holdout and confirmation ranges stay permanently closed
        (`allow_with_flag: false`).
   - **Decision rights:** Follow the [division of authority](roles/chief-scientist.md#1-division-of-authority).
     Workers and verifiers stay within the brief; the Coordinator and Watchdog make no scientific
     decisions. The Senior Scientist (Level 1) directs technical execution. The Chief Scientist
     (Level 2) rules on architecture, parameters, golden re-blessing, gates, holdouts and milestones.
     The User decides Charter-Core Invariants and unresolvable risk to the Charter §§0–1 goal.
   - In a solo session without a Senior Scientist, apply the [Worker Contract](roles/implementation-worker.md#worker-contract)
     and escalate Level-1 and Level-2 decisions to the User.
8. **Exploratory vs. confirmatory.** Before a threshold is pre-registered, runs are exploratory:
   they measure and report and never gate. Confirmatory runs use thresholds signed off in the
   milestone plan (or recalibrated by the Chief Scientist with a documented Rule-9 feasibility bound
   prior to opening the single-shot holdout bank). Never tune toward an exploratory or holdout
   number.
9. **Feasibility before targets.** Every gate threshold must cite a theoretical bound or a measured
   baseline that shows it is reachable. A threshold without one is a characterisation metric, not
   a gate.
10. **Definition of done.** A plan item is done only when it links to evidence: a test name, a commit,
    or a recorded command plus its output. "Complete" with no evidence is a defect.
11. **Kill criteria are results.** Reaching a charter kill or revisit criterion is a finding to report,
    not an obstacle to engineer around. One phase per commit; golden traces verified at each
    behavior-preserving commit, or accompanied by the written Derived Scaling Law rationale and
    retained-suite invariance proof (`docs/retained_baselines.json`).

## Scientific code and evidence hygiene

- Delete obsolete exploratory CLI subcommands (`explore-*`, `census-*`, `pilot-*`) and pre-pilot
  scaffolding from closed `S4` milestones once confirmatory gates land. Write intermediate
  smoke/development/confirmation/pre-`S3` JSON to `/tmp/` or remove it from `docs/evidence/` at `S4`
  closeout. Commit only canonical `retained_baselines_closeout*.json`, single-shot
  `verify_*_holdout*.json`, `reusable_axiom_*_witness.json`, and concise Markdown attainment summaries.
- Keep retained milestone verifiers (`src/verify_m*`) at top-level `src/`. Do not copy a prior
  milestone's verification harness (`verify_m*/explore.rs`) into a new milestone silo; extract shared
  task registries, paired episode runners, and bank evaluators into `src/harness/` so invariants
  cannot drift across clones.
- **Never search for magic numbers.** Do not tune a value to make tests or benchmarks pass. Stop and
  discuss the issue with the User.
