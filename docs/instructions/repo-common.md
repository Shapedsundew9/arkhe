# Project Guidelines

Read `.shared/ai/core/service-instructions.md`.
Read `.shared/ai/core/common-instructions.md`.

## Freedoms

- Backwards compatibility is **NOT** necessary.
- Breaking changes are allowed.
- The project prioritizes flexibility, performance and innovation over compatibility.
- No implementation or dependency is sacred; everything can be changed if necessary.
- Nothing depends on the contents of this repo being stable or fixed.
- If something needs cleaning up or refactoring to reduce future effort, do it.

## Requirements

- If something needs to be done more than once, it shall be mechanically automated if viable.
- If a persistent inefficiency in the development process is identified, it shall be addressed systematically rather than repeatedly worked around.
- **Delete dead code & intermediate evidence dumps; unify duplicated harnesses:** Unused code, obsolete exploratory CLI subcommands (`explore-*`, `census-*`, `pilot-*` from closed `S4` milestones), and pre-pilot duplicate scaffolding carry zero preservation value and must be deleted once confirmatory gates land. Likewise, write intermediate smoke/dev/confirmation/pre-`S3` JSON outputs to `/tmp/` (or delete them from `docs/evidence/` upon `S4` closeout), committing only canonical `retained_baselines_closeout*.json`, single-shot `verify_*_holdout*.json`, `reusable_axiom_*_witness.json`, and concise Markdown attainment summaries. Keep retained milestone verifiers (`src/verify_m*`) at top-level `src/`, but never copy-paste a prior milestone's verification harness (`verify_m*/explore.rs`) into a new milestone silo—extract shared task registries, paired episode runners, and bank evaluators into `src/harness/` so invariants cannot drift across clones.
- **NEVER, EVER** search for magic numbers. If you find yourself tuning a value to get tests or benchmarks to pass - STOP immediately & discuss it with the user.

## Repository Layout

- This is a pure Rust package repository.
- The crate/package project is configured by the repository-root `Cargo.toml`.
- Reusable package code belongs in `src/lib.rs` (and submodules under `src/`).
- Executable entry points belong in `src/main.rs` (or `src/bin/`).
- Integration tests belong in `tests/` and should import the package as `arkhe`.
- Put one-off developer utilities or scripts in `scripts/`.
- Keep build artifacts such as `target/` out of commits unless the repository explicitly tracks them.
- `GEMINI.md` and `.github/copilot-instructions.md` are vendor entry files that point here; keep their shared text in sync.
- Agent roles, harness mappings, and the model registry live under `docs/instructions/` (see [Roles & Harnesses](#roles--harnesses)); vendor skill/agent shims in `.agents/skills/` and `.github/agents/` are **generated** by `python3 scripts/sync_agent_shims.py`—edit the sources, never the shims.

## Rust Development

- Use the official Cargo toolchain (stable Rust) managed via `rustup`.
- Build and verify the project from the repository root with `cargo check` and `cargo build`.
- Declare runtime and development dependencies in `Cargo.toml`; do not add ad hoc dependency files.
- Keep the supported Rust edition, version (`rust-version`), and package metadata in `Cargo.toml` accurate.
- Follow standard code style and public APIs (`cargo fmt`, `cargo clippy`).
- Never hard-code, print, or commit credentials, API keys, tokens, or other secrets.

## Validation

- Run Rust tests with `cargo test`.
- Run linter checks with `cargo clippy --all-targets --all-features -- -D warnings`.
- Check formatting with `cargo fmt --check`.
- When changing packaging metadata or preparing for release, package the crate with:
  `cargo package`.
- Inspect the generated package archive in `target/package/` when packaging changes affect included files or binaries.
- Run focused checks for the files and behavior changed before running broader validation.
- Keep intentional Markdown exceptions narrow.

## Dependencies

- Prefer well-established, maintained crates when a dependency is genuinely needed.
- Add every new dependency to the appropriate section of `Cargo.toml` and verify with `cargo check`.
- Avoid introducing a dependency for functionality that is small and clear to implement with the standard library.

## Agent Execution & Token Hygiene

These rules apply to **all** agent sessions on every harness (solo agents, subagents, and multi-agent
runs). Harness-specific mechanics live in the [harness documents](harness/).

- **Let the harness wake you on finite jobs:** run finite builds, tests, and sweeps as a single
  foreground/blocking command with a generous hang guard (`2×` expected runtime, or 1 hour when
  uncertain), chaining deterministic post-processing (`batch.sh && python3 analyze.py`) so completion
  delivers a compact summary. Never poll a finite job with timers or detached background processes;
  reserve timers for wall-clock/external waits with no local child process and detached processes for
  indefinite services.
- **Keep turns and context lean:** cached context still costs, and it compounds across tool loops. Never
  dump whole files, large `git diff`s, or raw JSON/log streams: navigate with CodeGraph
  (MCP `codegraph_explore` with 3–4 files—reading the saved output file if the harness spills it—or
  compact CLI `codegraph node <symbol>`, `codegraph node -f <file> --symbols-only`, and
  `codegraph callers <symbol>` against the local auto-seeded `.codegraph/`), locate targets with `rg -n`, read bounded slices (`<= 40` lines in wide docs such as the
  Charter, `research_record.md`, and `parameter_inventory.md`), and inspect reports with
  `python3 scripts/inspect_verify_json.py <path.json> [--failed-gates] [--tails] [--task <substr>]`. Batch independent read-only probes.
- **Session sizing & Test-First long-command gate ([`token_efficiency_strategy.md`](../token_efficiency_strategy.md)):**
  optimal worker session length follows the EOQ band $S^* = X + \sqrt{2 C F \Delta}$ (never wait to
  $C X$ across multi-turn work, and never restart with `<= 10` turns left to commit — Finite-Horizon
  Finish Rule). Keep fast tests (`< 2 min`, e.g., `cargo check`, `cargo test --lib`) inside the edit
  loop; allow `2–5 min` runs only at `<= 150K` context; **never** launch `>= 5 min` sweeps or
  baseline rebuilds (`verify-*` multi-bank sweeps, `check_retained_baselines.py`) at `> 80K`
  context — commit clean code, stack the slow commands into a `<= 2 KB` handoff, and run them on
  **Turn 1** of a fresh worker/verifier *before* reading source files (or pre-run deterministically)
  so any cache timeout re-ingests `~15K` instead of `300K+` uncached tokens.
- **Mechanical workflow safeguards:** never bypass `.githooks` with `--no-verify`; on any `*_FAIL` line
  from repository tooling, report it verbatim to your coordinator (or the User) and stop rather than
  working around the check.

## Roles & Harnesses

Multi-agent work uses vendor-neutral **roles** — [coordinator](roles/coordinator.md) (mechanical
dispatcher), [senior-scientist](roles/senior-scientist.md) (Level 1, respawnable),
[chief-scientist](roles/chief-scientist.md) (Level 2, respawnable),
[implementation-worker](roles/implementation-worker.md), [verifier](roles/verifier.md), and the
Antigravity-only [watchdog](roles/watchdog.md) and [swarm-audit](roles/swarm-audit.md) — described in
[roles/README.md](roles/README.md). Each role names a model **tier** and default effort in
[`agent_roles.json`](agent_roles.json), which maps tiers to concrete models per harness
(`python3 scripts/agent_roles.py model <role> --harness <h>`). Role documents use abstract primitives
(`spawn-fresh`, `post`, `sleep-until-addressed`, `scratch-dir`, …) that each
[harness document](harness/) maps to concrete tools: [Antigravity CLI](harness/antigravity.md) and
[VS Code GitHub Copilot](harness/copilot.md). A solo agent working directly with the User follows this
file and, when it takes on a role, that role's document. Contributors changing the instruction system
follow the [authoring guide](README.md).

## Architectural Integrity & Parameter Discipline

1. **Topology is coordinate-free.** `substrate::Circuit` is the only topology representation.
   Do not reintroduce grid shapes, coordinates, relay hops, or perimeter anchors. Locality and
   fan-out are priced only through description length (`L(C)`, `split_code_tax`).
2. **Parameter classification and evolution of scaffolding constants into derived scaling laws.**
   Every constant, bound, or threshold in `src/structural/` and `src/verify_*/` is classified in
   `docs/parameter_inventory.md` (migrated from retired `doc/coordinate_free_scaling_plan.md` §2.1)
   as **Derived**, **Milestone-Scoped Scaffolding**, **Pre-registered**, **Search bound**,
   **Compute guardrail**, or **Numerical guard**. Adding or changing a constant requires updating
   that inventory. Early milestones may fix **Milestone-Scoped Scaffolding** constants (e.g.,
   `juvenile_ticks = 128`, `diagnostic_window = 64` calibrated at $K=1, \tau \le 3$) to keep initial
   experiments tractable. Scaffolding constants are **not** immutable across new scale axes
   ($\tau, K, k, N$). When a later milestone expands a scale axis and a scaffolding constant binds
   for a reasoned structural or mathematical cause (e.g., $\gamma^{\tau-1}$ credit attenuation,
   $\tau$-tick pipeline fill latency, alphabet size $2^k$, or description debt $\Delta L_v$), the
   **primary remedy** is replacing the fixed scalar with a **reasoned Derived Scaling Law** (no
   magic numbers—every constant or scaling relationship must have a documented, reasoned explanation
   for why it is what it is)—never weakening the benchmark task, narrowing a gate, or tuning an
   arbitrary magic number.
3. **Every limit is observable.** Any cap, guardrail, clip, or window truncation must emit a named
   telemetry counter when it binds. Compute guardrails (`SproutBlockedMaxNodes`) must never bind in
   an accepted run: a binding excludes the case. Every other binding is triaged under Rule 5
   (DR #58).
4. **Golden traces serve the science and never block derived scaling laws.** Behavior-preserving
   refactors and backward-reducing extensions are proven by golden traces (`tests/golden_traces.rs`).
   Golden traces guard against accidental regressions; they must **never** block replacing a
   Milestone-Scoped Scaffolding constant with a Derived Scaling Law. Prefer derived scaling laws
   that reduce identically to the earlier milestone's value at that milestone's scale
   ($K=1, \tau \le 3$), which keeps golden traces bit-identical automatically. When a more
   fundamental derivation legitimately changes earlier-milestone trajectories while passing the
   retained scientific regression suites (`docs/retained_baselines.json`), re-blessing
   `tests/golden_traces.rs` with the written mathematical derivation is the expected scientific path.
5. **Escalate limit bindings for strategic triage; stop and escalate for everything else** (DR #58).
   - **Bindings are discoveries, not blockers.** Most limits were guessed in advance only to
     constrain the initial research space. When a structural limit, compute guardrail
     (`SproutBlockedMaxNodes`), derived compute allocation (`replay_budget_exhausted`,
     `eval_cap_exhausted`, `episode_envelope_exhausted`, `surgery_cap_exhausted`, summed as
     `SproutBudgetExhausted`; `consolidation_budget_exhausted`), search bound
     (`CandidateListTruncated`, `LagHorizonBound`, `RingPeriodBound`), starvation cliff, or
     milestone-scoped scaffolding constant binds, escalate it to the Chief Scientist for triage.
     Ongoing work continues unless the Chief Scientist rules otherwise. Milestone closeout (`S4`) is
     **blocked** until each binding counter has a recorded disposition: **(a)** pathology (learner,
     harness, or bug) with the limit retained and a written rationale, or **(b)** a genuine arbitrary
     limit that needs a Derived Scaling Law, with a named owner and milestone. Case-level scoring is
     separate: only compute guardrails exclude a case; every other binding counts as a failure,
     never an exclusion or a pass.
   - **Stop and escalate** through the **two-level escalation hierarchy** (Rule 7) when any of these
     occur:
     - a pre-registered gate fails on development, confirmation, or holdout seeds and the cause is not
       an implementation bug with a demonstrable fix within 2 attempts;
     - a fix would add, remove, or re-derive a constant, a threshold, a gate, a **retained invariant** test assertion (note: deleting obsolete exploratory CLI subcommands/wrappers from already-closed `S4` milestones during authorized pre-milestone cleanup is expected hygiene, provided all retained `verify-m*`, golden, and unit invariant checks remain intact), or a golden fixture;
     - two consecutive fix attempts for the same failure brought no new diagnostic understanding;
     - the charter, a milestone plan, the inventory, and the code disagree;
     - a theoretical argument suggests the target is unreachable under the current rules.
6. **Multi-bank acceptance uses regime-stratified, per-task FWER statistics plus tail telemetry (Charter §2.8, `src/stats.rs`),** never compound per-bank hurdles and never cross-regime or cross-task pooling that masks a zero-pass task:
   - `Clean` ($\varepsilon = 0.0$) and `Noisy` ($\varepsilon > 0.0$) tasks are stratified separately (`StratifiedGateAudit`);
   - Each stratum enforces pooled 99% Clopper–Pearson + 1% homogeneity, per-task FWER binomial lower-tail & homogeneity at $\alpha = 0.01 / M_{\text{stratum}}$, per-seed `Clean` task conjunction, and finite per-task Option D `tail_metrics`;
   - **Prose-only or pooled-only sign-off claims are forbidden:** before any `S3` holdout authorization or `S4` closeout request, workers/coordinators must run `python3 scripts/check_retained_baselines.py --require-clean` (which forbids `--fast`, `--skip-golden`, and `git_dirty: true`), inspect verification/baseline JSON provenance and `StratifiedGateAudit` / `tail_metrics` deterministically via `python3 scripts/inspect_verify_json.py <path.json> [--failed-gates] [--tails] [--task <substr>]` (never bespoke ad-hoc inline Python heredocs), and attach its verified JSON evidence alongside regime-stratified per-task FWER and `tail_metrics` outputs. Archived `S3` holdout JSON digests (`git_commit_sha` + `source_tree_fnv1a128` in `docs/evidence/m*/verify_*_holdout_*.json`) are immutable historical receipts for their commit SHA—**never** a freeze on refactoring `src/`; behavior-preserving structural refactorings, dead-code deletions, and harness unifications re-certify via `golden_traces` + `check_retained_baselines.py --require-clean --rebuild` on non-holdout retained suites without ever re-running consumed holdouts;
   - **Single canonical holdout registry & permanent unconditional closure:** `src/stats.rs` (`HOLDOUT_BANKS` / `HoldoutRangeSpec`) is the single canonical holdout registry (do not duplicate per-milestone holdout-guard wrappers). In every milestone closeout commit, every consumed holdout or confirmation range must be set to `allow_with_flag: false` so they are rejected even when `--holdout` is passed.
7. **Decision rights, Charter-Core Invariants & two-level escalation hierarchy (Charter §7.1).**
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
   - **Decision rights:**

     | Level | Role | Decides |
     | :--- | :--- | :--- |
     | Execution | [Implementation Worker](roles/implementation-worker.md) / [Verifier](roles/verifier.md) | Nothing outside the brief: bound by the [Worker Contract](roles/implementation-worker.md#worker-contract) (2 failed fix attempts for the same failure, stop on compute guardrail, never weaken assertions or mask counters, structured escalation). |
     | Operational | [Coordinator](roles/coordinator.md) / [Watchdog](roles/watchdog.md) | Purely mechanical lifecycle, merges, preflight, hygiene, and quota timers; zero scientific decisions. |
     | Level 1 | [Senior Scientist](roles/senior-scientist.md) | Respawnable technical lead: phase briefs, intra-phase/intra-milestone execution, localized bugs, file scope, harness alignment, correcting suboptimal behavior while keeping limits (~80% of escalations). |
     | Level 2 | [Chief Scientist](roles/chief-scientist.md) | Charter §§2–3 amendments, parameter/Derived Scaling Law changes, Rule-4 re-blessing, gate recalibration, milestone split/re-order, `S3` holdout authorization, `S4` closeout, holdout-failure adjudication. |
     | User | Principal Investigator | Charter-Core Invariants; unresolvable risk to the Charter §§0–1 goal. |

     Without a Senior Scientist (a solo session), the agent applies the Worker Contract and escalates
     Level-1 and Level-2 decisions to the User.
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
