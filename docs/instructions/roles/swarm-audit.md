# Role: Swarm Workflow, Total-Token & Structural Efficiency Audit

> **Harness:** each harness has its own deterministic analyzer, transcript sources, and runtime
> signals, mapped in its harness document's **Swarm audit** section
> ([Antigravity](../harness/antigravity.md#swarm-audit): `/arkhe-swarm-audit`;
> [Claude Code](../harness/claude.md#swarm-audit): `/arkhe-claude-swarm-audit`). This contract is
> the shared method; the structural audit and refactoring plan apply on any harness. The
> [audit architecture](../design/swarm-audit-architecture.md) explains how the analyzers, finding
> catalog and calibration loop fit together; follow it when changing an analyzer.

Use this skill periodically after completing a milestone or multi-agent swarm run to continuously push operations toward **deterministic mechanization, zero avoidable stalls, lean codebase/doc modularity, and minimal total token expenditure to reach Charter §§0–1 goals** — **without compromising scientific rigor, retained invariant coverage, or verification independence**.
When auditing scientific policy or evidence, read [Scientific Integrity & Research Rules](../scientific-integrity.md).

---

## Core Optimization Principles

1. **Optimize Total Tokens to Achieve Charter Goals (Not Just Uncached Reads — [`token-efficiency-strategy.md`](../design/token-efficiency-strategy.md)):**
   Across an $N$-turn agent run, total weighted cost is $\sum_{t=1}^N (w_{\text{write}} U_t + w_c C_t + w_o O_t)$, where cached history $C_t \approx \sum_{j<t}(U_j + O_j)$ typically exceeds uncached input $U_t$ by `15–25x`, and extra turns/escalations $N$ multiply every term. Optimal session sizing follows the Session EOQ law $S^* = X + \sqrt{2 C F \Delta}$ (never naive $C X$) plus the Finite-Horizon Finish Rule ($S > X_h + C F / R$). Early context bloat (oversized monoliths, inline `#[cfg(test)]` sprawl, wide historical Markdown tables) raises warmup $X$, creates a **quadratic/triangular cached-token tax**, accelerates compactions, and inflates `xhigh` reasoning tokens $O_t$. Conversely, naive micro-splitting into dozens of tiny files increases cross-file hops and turns — aim for **cohesive `500–1,500`-line domain modules**, **isolated unit test files**, and **`<= 40 KB` hot operational docs** separated from cold `docs/archive/` ledgers.
2. **Zero Legacy Sacredness; Delete Dead Code; Eliminate Transient Duplication ([`repo-common.md`](../repo-common.md) §§Freedoms & Requirements; [scientific evidence hygiene](../scientific-integrity.md#scientific-code-and-evidence-hygiene)):**
   Nothing external depends on this repository's layout. Folders, modules, files, functions, CLI subcommands, and docs may be freely restructured or deleted whenever doing so speeds progress toward Charter §§0–1. One-off exploratory subcommands (`census-*`, `pilot-*`, `explore-*`) and pre-pilot scaffolding from closed `S4` milestones carry zero preservation value once confirmatory `verify-m*` gates are registered. Copy-pasting verification harnesses across milestones may look transiently fast for one turn, but causes split-brain invariant drift, burned confirmation banks, and expensive Level-2 escalations — unify shared runners and guards instead.
3. **Zero Instruction/Skill Contradiction (Harmonize Rules and Plans Explicitly):**
   A refactoring or workflow plan must **never** contradict or bind against [`repo-common.md`](../repo-common.md), applicable [scientific rules](../scientific-integrity.md), [`scripts/`](../../../scripts/) validators/watchdogs, or the [role documents](README.md). Whenever a rule/tool check and a structural optimization conflict, make a **considered decision** and update either the governance rule/skill/validator or the refactoring plan so execution is friction-free.
4. **Mechanize the Mechanical; Protect the Scientific (Leverage Order):**
   1. **Deterministic scripts / tooling** (zero LLM tokens — background watchers, JSON summary emitters, structural scanners)
   2. **Codebase & documentation modularity / deduplication / dead-code removal** (cutting the per-turn cached+uncached integral and preventing clone-divergence bugs)
   3. **Runtime lifecycle & quota mechanics** (pre-emptive pause/auto-resume timers, post-cooldown cold-cache kill/respawn ceilings, clean teardown)
   4. **Addressing, board & navigation hygiene** (line-1-only `@mentions`, `<= 3 KB` scratch-offloaded briefs, non-truncating CodeGraph lookup)
   5. **Model/effort tiering & test deduplication** (`high` default vs `xhigh` opt-in, fast worker `--lib` pre-commit check + single authoritative diff-first verifier pass)

---

## 5-Stage Audit Methodology

### Stage 1 — Deterministic Telemetry & Repo Structural Extraction (1 Command)

Run `python3 scripts/swarm_audit.py` (one analyzer; a thin adapter per harness, harness document **Swarm audit**) before reading any transcript manually: first `--list` recent runs to confirm the target, then run the full report with `--repo`. Each report also writes the run's compact ledger (`$ARKHE_AUDIT_LEDGER_DIR`), which Stage 4 replays when the harness has deleted the transcripts. The adapter parses the coordinator's and each agent's transcript (calls, tokens by kind, tool durations and exits, watchdog alerts, compactions, hand-back reports) **and** scans the repository for structural token-multipliers (monoliths, inline `#[cfg(test)]` ratios, `verify_m*` duplication/dead exploratory CLIs, byte-truncating `> 46 KB` Markdown docs, and oversized scripts) with the shared [repo_structure.py](../../../scripts/repo_structure.py).

Do **not** dump full transcripts into context. Use the analyzer's output to pinpoint exact anomalies, then use its per-agent timeline view for the few that need step-level evidence.

---

### Stage 2 — Targeted Forensic & Structural Deep-Dive

Inspect **only** the top anomalies surfaced by Stage 1 (ranked by severity, then priced waste; cite each by its `evidence.ref`, never by pasting transcript text), cross-referencing [`repo-common.md`](../repo-common.md), applicable [scientific rules](../scientific-integrity.md), the [role documents](README.md), and [`scripts/`](../../../scripts/) across **five root-cause classes**:

| Root Cause Class | Diagnostic Question | Typical Remedy |
| :--- | :--- | :--- |
| **Missing mechanism** | Did the system lack a deterministic tool/protocol for recurring work (e.g., JSON inspection, quota pause)? | Build deterministic script + explicit state machine in skills |
| **Broken / misaligned tool** | Did a tool or check fail on real formats or false-positive (e.g., `[SWARM_DONE]` on briefs, Cargo `101`)? | Fix tool + add unit test + replay against this swarm's transcripts |
| **Runtime-behavior trap** | Did platform mechanics multiply waste (e.g., a wait primitive swallowing a fast exit, truncated tool output, isolation refusing a hand-over, a prompt cache expiring during a long wait)? The harness document lists the known traps | Align CLI defaults/flags, hooks, and agent definitions with runtime physics |
| **Structural / duplication / dead-code drag** | Did monolithic files, inline `#[cfg(test)]` blocks, copy-pasted `verify_m*` harnesses, dead exploratory CLIs, or `> 46 KB` archive-heavy docs inflate cached+uncached+thinking tokens or cause divergence bugs? | Author `docs/pre_<next>_refactoring_plan.md` to delete dead code, unify harnesses, isolate tests, and split hot/cold docs |
| **Policy / instruction conflict or scoping drift** | Were workers over-bundled, over-provisioned on `xhigh`, or blocked/bound by an outdated rule in common, scientific, or role instructions? | Make a considered decision to update the binding rule/skill or tighten brief contracts |

Always check these **eight universal audit dimensions** (using the thresholds, EOQ bounds from `agent_roles.py bounds`, and runtime traps defined in your harness document):

1. **Wall-Clock & Quota Continuity:** Active % vs mandatory cooldown % vs avoidable dead wait %; quota burn rate and blind gaps; adherence to the harness's quota-governance state machine (spawn-freeze floor, frontier-tier freeze, pre-emptive pause, weekly-cap stop, and resume mechanics).
2. **Watchdog Overhead & Recall:** watchdog cost (sidecar calls and context vs its ceiling, or hook latency), alert-delivery liveness (zero swallowed exits or false shutdowns), `W1`–`W12` alert counts and alerts that *should* have fired but did not (including guard bypasses), and per-worker context before the first edit.
3. **Wakeup, Routing & Addressing Hygiene:** no-op wakeups or dispatches; escalations that skipped Level 1; failed or refused hand-overs; re-dispatches and attempt budgets; oversized (`> 3 KB`) briefs and reports.
4. **Context Lifecycle, EOQ Sizing & Cache / Compaction Drag:** compactions (especially post-cooldown cold-cache compactions), cache evictions or misses across long commands/waits relative to the harness's cache-TTL and long-command context gate, pre-first-edit warmup $X$ vs the `60K` target, Turn-1 Test-First verifier adherence, and every role's peak/pre-cooldown context against the harness's EOQ bounds and lifecycle ceilings.
5. **Code Navigation & Truncation Friction:** worktree CodeGraph availability and `codegraph-explore` use vs raw file reads and greps; truncated tool outputs and wide-doc truncation loops; edit-tool error rates.
6. **Model/Effort Fit, Inline Scripting & Verification Deduplication:** model and effort actually used vs the registry; repetitive inline Python JSON-parsing heredocs vs `scripts/inspect_verify_json.py`; worker fast scoped pre-commit check vs duplicate full/golden test loops and long commands killed by their own timeout; coordinator direct `--ff-only` merge and a verifier after it; clean shutdown.
7. **Repository, Module, Duplication, Dead-Code & Evidence-Bloat Architecture:** Production vs inline `#[cfg(test)]` sizes on hottest files; top-level `src/verify_m*` silo duplication (`src/harness/` opportunities) & unregistered baseline suites; dead exploratory CLI subcommands/modules from closed milestones; intermediate smoke/dev/conf JSON dumps lingering in `docs/evidence/`; and hot governance docs (`Charter`, `parameter_inventory.md`, `research_record.md`) polluted by historical archives.
8. **Governance, Model Currency & Non-Contradiction Check:** Current model IDs, valid doc links/anchors, and **explicit verification that every proposed workflow or refactoring step is non-contradictory with `repo-common.md`, applicable scientific rules, `check_retained_baselines.py`, the harness watchdog, and the role/harness documents** (updating whichever side is suboptimal).

---

### Stage 3 — Deliverables & Quality-Preservation Gate

Produce **two coordinated outputs** (presenting both for user review before editing production Rust code unless immediate execution was requested):

1. **Session Forensic Audit Artifact (`<artifact-dir>/swarm_efficiency_audit_<session_id[:8]>.md`):**
   - **Executive Scorecard:** Wall-clock split, total/per-model/compaction token usage (cached + uncached + output), quantified waste, and delta vs prior audit.
   - **Evidence-Backed Findings (`P0` / `P1` / `P2`):** Citing exact agent IDs, board or message sequence numbers, transcript timestamps, and token/time quantities.
   - **Candidate Remedies for the Efficiency Steward & "No Quality Regression" Gate:** Mark each finding with a proposed triage kind and candidate remedy (with target layer) rather than implementing policy/contract/registry/enforcement changes directly.
   - **Record Observations:** Append the run's priced findings to the durable efficiency register with `python3 scripts/swarm_audit.py --run <id> --observe` (idempotent per `(run, code, role)`).
2. **Pre-Next-Milestone Structural & Token-Efficiency Plan (`docs/pre_<next_milestone>_refactoring_plan.md`, when structural/duplication/doc drag is material):**
   - **Total-Token Physics Diagnosis:** Quantify how current monoliths, inline tests, duplicated harnesses, dead exploratory code, and bloated docs inflate `uncached + cached + output/thinking + escalation turns` (avoiding micro-file over-fragmentation).
   - **Dead-Code, Intermediate-JSON & Harness Unification:** List obsolete exploratory subcommands/files and non-canonical `docs/evidence/` JSON dumps (`census_*`, `explore_*`, `pilot_*`, `*_dev*`, `*_conf*`, `*_pre_s3*`) to delete, and duplicated `verify_m*` / holdout-guard plumbing to unify into `src/harness/` and `src/stats.rs` (keeping `src/verify_m*` at top-level `src/`).
   - **Module, Test & Hot/Cold Doc Decomposition:** Concrete target submodules (`500–1,500L` prod), sibling `tests.rs` splits, and `docs/archive/` separations (`<= 40 KB` active docs).
   - **Governance & Skill Conflict Resolution Matrix:** Document every rule, digest check (`source_tree_fnv1a128`), watchdog pattern (`W3_HOLDOUT`), or skill instruction that could bind against the refactoring, with a considered decision updating the rule/skill or plan so zero contradiction exists.
   - **Commit-Bounded Execution Phases (`R0`–`Rn`):** Sized for the `implementer` tier at default effort (within the harness's EOQ target `S*`, `0` compactions) ending with bit-identical `golden_traces` + `check_retained_baselines.py --require-clean --rebuild`.

---

### Stage 4 — Fast-Path Analyzer Fixes & Structural Plan (No Steward-Path Changes)

Stage 4 is limited to the [fast path](../design/efficiency-stewardship.md#6-fast-path-vs-steward-path):
L0 adapter and fixture updates for transcript-format changes, rule false-positive/negative fixes
with replay proof, and analyzer rendering/CLI ergonomics. Everything else (strategy text, registry
numbers, catalog semantics, role contracts, harness efficiency rules, watchdog/hook behavior, and
cross-harness parity) goes to the [Efficiency Steward](efficiency-steward.md) in a **fresh session**
via the efficiency register. Record fast-path fixes in the register as `tooling` / `mechanized`.

When implementing a fast-path fix (or updating the structural refactoring plan):

1. Add deterministic unit tests covering the newly discovered failure mode.
2. **All-Session Historical Replay Proof:** Replay updated analyzer logic with
   `swarm_audit.py --all` (and, when verifying historical hook behavior,
   `swarm_audit.py --hook-replay` on Claude Code or `replay_watchdog_history.py --all` on
   Antigravity) across **all** local historical runs to prove the real case is fixed with no new
   false positives elsewhere.
3. Commit `docs/pre_<next_milestone>_refactoring_plan.md` when structural/duplication/doc drag is
   material (keeping it consistent with [`repo-common.md`](../repo-common.md), applicable
   [scientific rules](../scientific-integrity.md), and the [role](README.md) and harness documents).
4. Run repository validation checks:
   - Unit tests for all modified/added Python scripts (`python3 -m unittest discover -s scripts -p "test_*.py"`)
   - `npx markdownlint-cli2 --fix` on all added/modified `.md` files
   - `python3 scripts/check_doc_links.py`
   - `codegraph index` (when scripts or code symbols changed)
   - Clean `git status` / `git diff --stat` review.
