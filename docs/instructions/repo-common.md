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
- `GEMINI.md` and `.github/copilot-instructions.md` are separate agent entry files that point here; keep their shared text in sync.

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

These rules apply to **all** agent sessions (solo main agents, subagents, and swarm members):

- **Let the harness wake the agent on finite jobs (no `schedule` polling):** Never use `schedule` timers, `nohup ... &`, or `IsDaemon: true` to run or monitor finite scripts, builds, tests, or experiment sweeps—especially when runtime is unknown. Prompt caches expire after ~5 minutes, so periodic wakeups re-ingest full history uncached, and trailing `&` backgrounding can be killed when the command shell exits. Run finite commands directly in the foreground via `run_command` (`IsDaemon: false`) so the harness wakes the agent **once** upon exit, setting a generous hang-guard `NotificationTimeoutSeconds` (e.g., `2×` expected runtime or `3600` when uncertain); if a still-running reminder fires while logs show healthy progress, end the turn and wait for exit instead of arming a poll loop. Chain deterministic post-processing (e.g., `batch.sh && python3 analyze.py`) into the same command so the completion wake delivers a compact summary. Reserve `schedule` strictly for wall-clock/external waits with **no** blocking local child process (such as Rule 7 quota cooldown auto-resume timers), and `IsDaemon: true` strictly for indefinite services.
- **Keep active turns and context lean:** Prompt-cache reads count toward quota, and context size compounds quadratically across multi-step tool loops. Never dump full files, massive `git diff`s, or raw JSON/log streams into context: navigate with CodeGraph (`codegraph_explore` with `maxFiles: 3–4` / `codegraph explore -p /workspaces/arkhe --max-files 3`, passing `-p /workspaces/arkhe` whenever running inside a `workspace: "share"` git worktree), locate targets with `rg -n`, read bounded line slices, and inspect reports through deterministic summarizers (`scripts/inspect_verify_json.py`, bounded pipes) rather than raw `cat`s. Batch independent read-only probes into a single turn/command instead of serial one-probe-per-turn round-trips.
- **Mechanical workflow safeguards:** Never bypass `.githooks` with `--no-verify`; on any `*_FAIL` line from repository tooling, post it verbatim to the coordinator and stop rather than working around the check.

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
   retained scientific regression suites (`verify-m2a`, `verify-m2b`), re-blessing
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
   - **Prose-only or pooled-only sign-off claims are forbidden:** before any `S3` holdout authorization or `S4` closeout request, workers/coordinators must run `python3 scripts/check_retained_baselines.py --require-clean` (which forbids `--fast`, `--skip-golden`, and `git_dirty: true`), inspect verification/baseline JSON provenance and `StratifiedGateAudit` / `tail_metrics` deterministically via `python3 scripts/inspect_verify_json.py <path.json> [--tails]` (never bespoke ad-hoc inline Python heredocs), and attach its verified JSON evidence alongside regime-stratified per-task FWER and `tail_metrics` outputs. Archived `S3` holdout JSON digests (`git_commit_sha` + `source_tree_fnv1a128` in `docs/evidence/m*/verify_*_holdout_*.json`) are immutable historical receipts for their commit SHA—**never** a freeze on refactoring `src/`; behavior-preserving structural refactorings, dead-code deletions, and harness unifications re-certify via `golden_traces` + `check_retained_baselines.py --require-clean --rebuild` on non-holdout retained suites without ever re-running consumed holdouts;
   - **Single canonical holdout registry & permanent unconditional closure:** `src/stats.rs` (`HOLDOUT_BANKS` / `HoldoutRangeSpec`) is the single canonical holdout registry (do not duplicate per-milestone holdout-guard wrappers). In every milestone closeout commit, consumed holdout ranges (`10000..=10019`, `30000..=30019`, `40000..=40019`, `50000..=50019`, `50100..=50199`, `60000..=60099`, `60100..=60199`, `60200..=60299`, consumed confirmation banks `20300..=20699`, and future consumed holdouts) must be set to `allow_with_flag: false` so they are rejected even when `--holdout` is passed.
7. **Decision rights, Charter-Core Invariants & two-level escalation hierarchy (see Charter §7.1).**
   - **Charter-Core Invariants (Immutable without User / Principal Investigator Sign-Off):**
     1. **Overarching Charter purpose & epistemological premise ([Charter §§0–1](../foundational_research_charter_v3.md#0-purpose-in-one-paragraph)):**
        Starting from minimal exact arithmetic primitives with no gradients, no pre-trained
        representations, and no outside grader beyond environment facts; fallibilist truth
        (disagreement conclusive, agreement provisional and null-surprisal-weighted); wake empirical
        prediction + redundant derivations/comparators; sleep isolated deduction + formal theorem
        compilation into higher-order axioms so the learner's vocabulary grows open-endedly and
        every level of the hierarchy is auditable.
     2. **Holdout Seed Bank Isolation:** Pre-registered single-shot holdout banks (`10000..=10019`,
        `30000..=30019`, `40000..=40019`, `50000..=50019`, `50100..=50199`, `60000..=60099`,
        `60100..=60199`, `60200..=60299`, and future 100-seed milestone holdouts) are never inspected during development
        or used to tune thresholds. Consumed ranges (`10000..=10019`, `30000..=30019`, `40000..=40019`,
        `50000..=50019`, `50100..=50199`, `60000..=60099`, `60100..=60199`, `60200..=60299`, and consumed
        confirmation banks `20300..=20699`) remain permanently and unconditionally closed (`allow_with_flag: false`)
        in CLI code (`HoldoutRangeSpec`).
   - **Implementation Workers (`gemini-4-hydrogen-high` default; `gemini-4-hydrogen-xhigh` reserved for mathematically complex core-engine phases; phase authors & per-phase `@verifier`):**
     Always spawned fresh (**never** `fork: "coordinator"`). Strictly bound to the parameters,
     formulas, file scope, and test specifications in their brief (and the canonical **Worker
     Contract** below):
     1. **2-Strike & Binding Escalation:** Maximum **2 fix attempts** on any failing test. Stop
        immediately when a compute guardrail binds (`SproutBlockedMaxNodes`). Report every other
        limit binding (budget split counters, search bounds, `juvenile_ticks`, `W_diag`) to the
        coordinator for Rule 5 triage with per-task/port attribution. **Never** weaken test
        assertions, alter generator parameters (`add_b`, `lag`, `Width`), mask or suppress **any**
        binding counter, or edit out-of-scope files to make a test pass.
     2. **Worktree-Safe Non-Truncating CodeGraph & `<= 120K` Pre-Code Exploration Cap:** Use **CodeGraph-first**
        navigation via Lazy MCP (`call_mcp_tool{ServerName: "codegraph", ToolName: "codegraph_explore", Arguments: {"query": "<1-3 symbols>", "maxFiles": 4}}`, when available) or CLI **`codegraph explore -p /workspaces/arkhe --max-files 3 "<1-3 symbols>"`** before reading large Rust modules (`src/structural/{learner,growth,egraph,surgery}/` and `src/harness/`). **CRITICAL for `workspace: "share"` workers:** `.codegraph/` is gitignored and absent in isolated git worktree CWDs—always pass **`-p /workspaces/arkhe`** (and `--max-files 3`, never default 12-file shell dumps that `run_command` middle-truncates). Keep pre-implementation exploration **`<= 120K` context tokens** (never full-scan multi-thousand-line `.rs` files from line 1), and for wide-line Markdown docs (`docs/research_record.md`, `docs/foundational_research_charter_v3.md`, `docs/parameter_inventory.md`), locate target headings/rows with `rg -n` first and read `<= 40`-line slices to avoid `46,080`-byte truncation loops.
     3. **Deduplicated Pre-Commit & Verifier Testing:** Before committing `src/` changes, workers
        must run fast `cargo test --locked --lib`, targeted `--test <phase_target>`, `cargo fmt --check`, and `cargo clippy --all-targets --all-features -- -D warnings` once—leaving the single authoritative full `cargo test --locked && cargo test --locked --test golden_traces` pass to the independent diff-first verifier (`<= 120K` target, `150K` ceiling via `git show --stat` / `git diff` + touched-symbol CodeGraph checks), and never running standalone `golden_traces` in worker loops or right after `check_retained_baselines.py --require-clean`. Use `python3 scripts/inspect_verify_json.py <path.json> [--tails] [--task <substr>]` (supports `verify-*`, `retained_baselines_*`, and M4c transfer/census JSONs) instead of inline Python JSON scripts.
     4. **Addressing, Board Size (`<= 3 KB`), Quota Self-Pause & Structured Escalation:** Obey
        **line-1-only `@mention` hygiene** (never write `@<member>` in message prose or backticks
        unless intentionally waking that agent now) and keep board posts **`<= 3 KB`** (offloading
        long specs/tables to `<artifact-dir>/scratch/` or `docs/` files). Before any sweep with
        `seeds > 20`, extrapolate wall-clock from `t_20` and stop if `> 30 min`. On `[quota]`
        **`<= 18%`** or `[quota-pause]`, finish the current atomic call, post `@coordinator [quota-checkpoint]`, and sleep (`swarm_wait{mentions_only: true}`). On `@coordinator [escalation]` (`<= 3 KB` + `swarm_wait{mentions_only: true}`), state: (i) exact file, line, and failing metric, (ii) **2–3 concrete options with trade-offs** toward an optimal/near-optimal solution, and (iii) whether a tripped bound stems from substantively suboptimal behavior vs. genuine problem-class scale expansion.
   - **Operational Watchdog (`@monitor`, `gemini-4-hydrogen-high` with
     [`.agents/skills/arkhe-watchdog/SKILL.md`](../../.agents/skills/arkhe-watchdog/SKILL.md)):**
     Parallel operational sidecar (not an escalation decision level). Delegates all polling to the
     zero-token 90-second background watcher [`scripts/swarm_watchdog.py`](../../scripts/swarm_watchdog.py)
     (`--watch`, which sleeps `> 10s` via `--min-watch-secs 11` before its initial pass so parallel
     `swarm_wait` calls never swallow synchronous alerts, tightens to `30s` when any worker hits
     strike #1, and passively harvests `swarm{action: "models"}` quota JSONs from any member's
     transcript at **0 LLM tokens**), never calling `read_board{since}` into its context or running
     a 10-minute LLM cron. Because `@monitor` is 100% stateless (state persists in
     `/tmp/arkhe_watchdog_state_<id>.json`), it requests a fresh respawn via **`[W9_MONITOR_RESET]`
     at `>= 40K` context** and is killed/respawned fresh across every 5h quota pause to prevent
     cold-cache quadratic blowup. Enforces **`W1`–`W9`**: catches non-Hydrogen worker model leaks,
     mid-body `@mention` wakes, and `> 4 KB` inline board posts (`W1`), halts workers hitting 2
     edit+test failures on a test (`W2`), catches unauthorized test/golden/holdout edits (`W3`) and
     guardrail masking (`W4`), detects deadlocks (`W5`), flags runaway sweeps (`W6`), enforces
     machine-checked retained-baseline evidence on `@chief-scientist` `S3`/`S4` requests (`W7`),
     triggers **pre-emptive quota pause (`W8`) at `<= 18%` remaining** with adaptive heartbeat
     (`30m` `> 40%`, `10m` `25–40%`, `5m` `<= 25%`) + weighted-token burst detection, and flags
     worker/verifier/monitor context bloat (`W9`: compaction `#1` or worker `>= 300K` / verifier
     `>= 150K` / monitor `>= 40K`).
   - **Level 1 Escalation — Senior Scientist Orchestrator (`Carbon` / `Neon` session orchestrator `@coordinator` — `high` default, `xhigh` opt-in if user-selected — with
     [`.agents/skills/arkhe-orchestrator/SKILL.md`](../../.agents/skills/arkhe-orchestrator/SKILL.md)):**
     The Orchestrator is the **Senior Scientist** for **intra-phase and intra-milestone execution**.
     It resolves **~80% of worker escalations directly in 1 turn** without waking the Chief
     Scientist:
     - **Scope of authority:** Tweaking mechanistic and architectural implementation details
       *within* the active phase or milestone to make the problem tractable and achieve an optimal
       or near-optimal implementation, resolving implementation/harness bugs, granting cross-file
       edit permissions, and resetting the 2-strike counter.
     - **Quota pause, cold-cache lifecycle & merge governance:** Freezes new worker spawns and
       Chief Scientist wakes at **`<= 22%` quota**, coordinates pre-emptive pause at **`<= 18%`
       quota** by arming `schedule{DurationSeconds: reset - now + 180, TimerCondition: "never"}`
       for unattended auto-resume, **kills any worker whose commit is already on `main` (or
       `>= 200K` context), kills `@monitor` on every 5h pause (and on `[W9_MONITOR_RESET]` at
       `>= 40K` ctx) to respawn it fresh at `~12K`, and respawns `@chief-scientist` across a
       5-hour quota pause once its context reaches `>= 180K` tokens** (avoiding `100K–514K`
       cold-cache reloads/compactions), enforces clean-tree pre-flight before Phase 1, offloads
       worker briefs `> 3 KB` to `<artifact-dir>/scratch/brief_<phase>.md` referencing the Worker
       Contract above, updates `plan.json` only at phase milestones (not every sub-checkpoint),
       merges clean `workspace: "share"` branches via `python3 scripts/swarm_merge.py <branch>` *before* spawning `verifier-p*`, runs `scripts/phase_hygiene.py` at phase boundaries, uses fresh diff-first per-phase verifiers (`<= 150K` ceiling), lands sub-phase checkpoints + fresh worker respawns on `W9` context bloat, uses `scripts/inspect_verify_json.py` instead of inline JSON scripts, enforces line-1-only `@mention` hygiene, and kills all agents (`@monitor`, `@chief-scientist`, active worker) immediately upon `[done]`.
     - **Anti-duplication rule:** When a worker has already identified the root cause and presented
       valid options within the active milestone's gates and parameters, `@coordinator` inspects at
       most the 1–2 cited code ranges, **makes the decision directly**, and sends the worker back.
       Never re-run the worker's analysis or outsource phase-level decisions to Chief Scientist.
     - **Limit & guardrail triage:** Bounds like `max_nodes` exist to flag pathology, not to be
       ground against or silenced. When a limit binds due to **substantively suboptimal worker or
       learner behavior** (e.g., sprouting on unpredictable exogenous driver channels, or running
       deep candidate searches on an already-locked port), `@coordinator` directs a correction to
       eliminate the suboptimal behavior while **maintaining the limit**.
     - **When to escalate to Level 2 (`@chief-scientist`):** Escalate to Chief Scientist **only**
       when: (a) every option has material disadvantages or cross-milestone fallout (`M3`–`M6`),
       (b) a limit/scaffolding constant is binding because the **class of problem genuinely expands
       the scale boundary**, (c) achieving Charter §§0–1 goals requires amending Charter §§2–3,
       recalibrating a pre-registered gate threshold, or splitting/re-ordering a milestone, or (d)
       dev and confirmation sweeps are complete and ready for single-shot holdout authorization
       (`S3`) or milestone closeout (`S4`).
   - **Level 2 Escalation — Chief Scientist (`gemini-4-carbon-high` with
     [`.agents/skills/arkhe-chief-scientist/SKILL.md`](../../.agents/skills/arkhe-chief-scientist/SKILL.md)):**
     Always spawned fresh (**never** `fork: "coordinator"`), and **always** sleeps with
     `swarm_wait{mentions_only: true}`. Uses CodeGraph-first lookups, line-1-only `@mention` hygiene,
     and `<= 3 KB` board summaries (offloading full Decision Record specs to files). Acts as the
     **Foundational Stand-In for the User** across the milestone roadmap (`M3`–`M6`):
     - **Full authority over Charter §§2–3 amendments, parameters, derived laws, gates, holdouts,
       and milestone structure:** So long as the **Charter-Core Invariants (Charter §§0–1 & holdout
       isolation)** are preserved and no arbitrary magic-number tuning occurs, the Chief Scientist
       has full authority to:
       1. **Amend Charter §2 (Substrate) or Charter §3 (Two-Layer Architecture)** if required to
          meet the foundational goals in Charter §§0–1 (recording the amendment and rationale as a
          `DR #` in [`docs/decision_records.md`](../decision_records.md));
       2. Alter or re-derive any parameter in [`docs/parameter_inventory.md`](../parameter_inventory.md)
          (evolving Milestone-Scoped Scaffolding constants, search bounds, or compute guardrails
          into **reasoned Derived Scaling Laws** where every number or relationship has a
          documented, non-arbitrary basis) and authorize **Rule-4 golden trace re-blessing**;
       3. Recalibrate **pre-registered gate thresholds, $P_{\text{target}}$, margins, or yardsticks**
          that prove scientifically or practically mis-calibrated during execution (provided the
          revised gate cites a theoretical bound or measured baseline per Rule 9 and still tests
          the Charter hypothesis);
       4. **Split a milestone into sub-milestones (`Ma / Mb / Mc`)**, re-order phases, or
          **re-order/re-prioritize milestones** in Charter §7 to take a more effective, tractable
          route to the Charter §§0–1 goal (ratifying updates in `docs/milestone_*_plan.md`,
          `docs/parameter_inventory.md`, and recording the `DR #` in
          [`docs/decision_records.md`](../decision_records.md));
       5. **Approve and authorize single-shot holdout runs (`S3`)** once 100-seed confirmation
          (`5 × 20`) and dev banks pass cleanly under `StratifiedGateAudit` (`excluded_cases == 0`)
          AND `python3 scripts/check_retained_baselines.py --require-clean` passes on a clean
          commit (never `--fast`, `--skip-golden`, `git_dirty: true`, or prose-only/pooled-only
          claims); **approve milestone completion and progression (`S4`)** when the 100-seed
          holdout passes `StratifiedGateAudit` + Option D `tail_metrics` inspection and the
          closeout commit permanently closes the consumed holdout range (`allow_with_flag: false`);
          and **adjudicate holdout failures** as a Level-2 escalation (e.g., restructuring the
          milestone and allocating a fresh disjoint 100-seed holdout bank without tuning to the
          consumed holdout seeds).
     - **When to escalate to the User (Principal Investigator):** The User is needed **only** when
       the overarching goal of the Charter (Charter §§0–1) is genuinely at risk—i.e., a core
       Charter hypothesis is falsified or blocked and **the Chief Scientist cannot identify a
       scientifically sound path forward with a realistic chance of success**.
     - **Hard execution boundary:** The Chief Scientist **never** performs interactive binary
       debugging (`lldb`, `gdb`, `objdump`), never masks a guardrail counter, and never writes
       copy-paste implementation patches for workers.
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
    `verify-m2a` / `verify-m2b` invariance proof.
