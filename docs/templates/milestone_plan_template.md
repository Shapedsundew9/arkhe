# Milestone [ID]: [Title] Pre-Registration Plan

**Date:** YYYY-MM-DD  
**Status:** `Draft awaiting user sign-off`  
**Charter Links:** [Foundational Research Charter v3](../foundational_research_charter_v3.md), [Parameter Inventory](../parameter_inventory.md), [Research Record](../research_record.md)

## 1. Charter Hypotheses & Decision Rights

- **Hypotheses tested:** `<H_x, ...>`
- **Explicit non-goals / deferred hypotheses:** `<What this milestone does NOT claim>`
- **Decision rights & escalation levels:** Follow [`scientific-integrity.md`](../instructions/scientific-integrity.md) Rules 2, 4, 5, and 7 and the [role contracts](../instructions/roles/README.md). The Coordinator handles dispatch, not scientific decisions. The Senior Scientist (Level 1) handles technical escalations and prepares `S3`/`S4` requests for the Chief Scientist (Level 2).

## 2. Exploratory Characterisation Summary

Document exploratory measurements recorded prior to pre-registration (Rule 8: exploratory runs measure and report without gating).

## 3. Pre-Registered Hypotheses & Falsifiable Success Criteria (Regime-Stratified)

Separate `Clean` ($\varepsilon = 0.0$) and `Noisy` ($\varepsilon > 0.0$) tasks strictly (`GateRegime::Clean` vs. `GateRegime::Noisy` in `StratifiedGateAudit`, [Charter §2.8](../foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)); never pool across regimes or hide single-task failures behind pooled empirical averages.

### 3.1 Gate Thresholds & Feasibility

| Gate ID | Regime Stratum (`Clean` / `Noisy`) | Definition (metric, generator, width `k`, noise, equal-compute baseline) | Target Threshold (`P_target`, margin, FWER $\alpha = 0.01 / M_{\text{stratum}}$) | Feasibility Argument (Rule 9: theoretical bound or measured baseline) |
| :--- | :---: | :--- | :--- | :--- |
| `G...` | `Clean` / `Noisy` | ... | ... | ... |

### 3.2 Option D Per-Task Tail Metrics (`tail_metrics`)

Record finite per-task extrema and 95th-percentile bounds emitted via `update_max_finite` / `update_min_finite` (`src/stats.rs`, preventing non-finite `INFINITY` from serializing as JSON `null`):

| Gate / Task Label | Tail Metric Key | Pre-Registered Bound / Diagnostic Expectation |
| :--- | :--- | :--- |
| `G...:<task>` | ... | ... |

## 4. Verification Protocol & 100-Seed Confirmation / Holdout Ledger

- **Fast development smoke only (non-confirmatory):** `0..20` (`20` seeds).
- **Development multi-bank sweep:** `<explicit range, e.g. 20..1020 (50 × 20)>`
- **Confirmation bank (`100` seeds = `5` banks $\times$ `20` seeds, fresh dev):** `<explicit range, e.g. 20200..=20299 for M4a+>`
- **Holdout seeds (`100` seeds = `5` banks $\times$ `20` seeds, single-shot only, disjoint from permanently closed ranges `10000..=10019`, `30000..=30019`, `40000..=40019`, `50000..=50019`, `50100..=50199`, `60000..=60099`, `60100..=60199`, `60200..=60299`, and consumed confirmation `20300..=20699`):** `<explicit range, e.g. 60300..=60399>`
- **Unconditional closure:** The closeout commit must keep every consumed holdout and confirmation range permanently closed (`allow_with_flag: false` in `HoldoutRangeSpec`), even with `--holdout`.
- **Statistical Policy Option A (`src/stats.rs` `StratifiedGateAudit`):**
  1. Never pool `Clean` ($\varepsilon = 0.0$) and `Noisy` ($\varepsilon > 0.0$) tasks into one gate criterion.
  2. Within each stratum of $M_{\text{stratum}}$ tasks, enforce per-task FWER exact binomial lower-tail check at $\alpha = 0.01 / M_{\text{stratum}}$ (exact `total_successes == total_trials` when `target_rate >= 1.0`) and per-task across-bank homogeneity at $\alpha = 0.01 / M_{\text{stratum}}$ (`evaluate_bank_homogeneity_with_alpha`).
  3. Enforce per-seed `Clean` conjunction across all clean tasks in a gate (`seed_conjunction_multi_bank`), plus stratum-level 99% Clopper–Pearson lower confidence bound and 1% homogeneity checks.
- **Guardrail invariant:** Any run where a compute guardrail (`SproutBlockedMaxNodes`) binds is marked `excluded` and never counted as `passed`.

### 4.1 Sign-off evidence

Before **each** `S3` holdout authorization or `S4` closeout request:

1. Run the full retained-baseline gate below against `docs/retained_baselines.json` on a clean tree.
   It must pass without `--fast`, `--skip-golden`, or `git_dirty: true`. A saved pass on identical source counts
   ([gate rule](../instructions/roles/senior-scientist.md#1-phase-brief-authoring--60k-target-per-phase-start)).
2. Inspect **both** the verification JSON (confirmation for `S3`, holdout for `S4`) and the retained-baseline
   JSON with `python3 scripts/inspect_verify_json.py <verification.json> <baseline.json> --tails`, never
   ad-hoc inline Python. Check each artifact's provenance (`git_commit_sha`, `source_tree_fnv1a128`,
   `git_dirty: false`) against the run it documents. Review `StratifiedGateAudit` and confirm all
   per-task Option D `tail_metrics` are finite.
3. Attach both verified JSON artifacts by path, the `Clean` and `Noisy` per-task FWER tables, and the
   per-task `tail_metrics` outputs to the request. Prose-only or pooled-only sign-off is forbidden.

| Check | Command | Required Outcome | Clean-Tree JSON Evidence |
| :--- | :--- | :--- | :--- |
| Golden traces + all retained gates (`S3` and `S4`) | `python3 scripts/check_retained_baselines.py --require-clean --json-out <baseline.json>` | `passed: true`, `git_dirty: false`, golden traces bit-identical | `<baseline JSON path>` |
| 100-seed confirmation (`S3` precondition) | `cargo run --locked --release -- verify-<m> --banks 5 --seed-offset <conf> --seeds 20` | `StratifiedGateAudit` clean & noisy strata pass, `excluded_cases == 0`, finite Option D tails | `<verification JSON path>` |
| 100-seed single-shot holdout (`S4` precondition) | `cargo run --locked --release -- verify-<m> --banks 5 --seed-offset <holdout> --seeds 20 --holdout` | `StratifiedGateAudit` clean & noisy strata pass, `excluded_cases == 0`, finite Option D tails | `<verification JSON path>` |

## 5. Kill & Revisit Criteria

> [!IMPORTANT]
> Per Charter §7 and Rule 11, a kill or revisit outcome is a valid experimental result. If triggered on development or holdout runs, the agent records the finding, writes a blocker report, and escalates rather than altering mechanisms, thresholds, or tasks to avoid it.

- **Kill / revisit condition:** `<exact Charter §7 trigger and observable threshold>`

## 6. Parameter Inventory Changes

List every constant added, reclassified (e.g., **Milestone-Scoped Scaffolding** evolved into a reasoned **Derived Scaling Law**—with no magic numbers—as scale axes $\tau, K, k, N$ expand), derived, or bounded in [`docs/parameter_inventory.md`](../parameter_inventory.md), with its classification, config path, telemetry counter, backward-reduction behavior on golden traces, and sensitivity sweep plan.

### 6.1 Binding Dispositions (Rule 5, DR #58; required before `S4`)

Copy every `(suite, counter)` entry from the `bindings_requiring_disposition` list in the
`check_retained_baselines.py --require-clean` verdict, plus any binding seen in dev or confirmation
banks. The Chief Scientist records one disposition per entry. An empty or incomplete table blocks
`S4`.

| Suite / bank | Counter | Total | Attribution (task × port × arm; solved/unsolved) | Disposition | Rationale or Derived Scaling Law owner + milestone |
| :--- | :--- | ---: | :--- | :---: | :--- |
| ... | `candidate_list_truncated` | ... | ... | (a) pathology, limit retained / (b) scaling law required | ... |

## 7. Phased Implementation Plan

| Phase | Scope | Golden-Trace Gate / Rationale | Expected Commit Unit |
| :---: | :--- | :--- | :--- |
| Phase 1 | ... | Behavior-preserving (`golden_traces` bit-identical) | 1 commit |

## 8. User Sign-Off & Attainment Record

- **Pre-registration sign-off:** `<Pending user / Chief Scientist approval / commit hash>`
- **Retained-baseline gate (`python3 scripts/check_retained_baselines.py --require-clean`):** `<To be filled from clean-tree JSON output>`
- **Dev bank & 100-seed confirmation (`5 × 20`) summary:** `<To be filled post-implementation with StratifiedGateAudit + Option D tail_metrics>`
- **100-seed single-shot holdout (`5 × 20`) outcome:** `<To be filled once after confirmation + retained-baseline gate pass>`
- **Binding dispositions (§6.1) complete:** `<Chief Scientist DR # / commit hash>`
- **Consumed holdout closure commit (`allow_with_flag: false`):** `<To be filled at S4 closeout>`
- **Source digest (`source_tree_fnv1a128`):** `<To be filled>`
- **Independent review status:** `<Open / Reviewed>`
