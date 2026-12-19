# Role: Swarm Workflow, Total-Token & Structural Efficiency Audit (`/arkhe-swarm-audit`) — Antigravity only

> **Harness:** Antigravity CLI only — the analyzer parses Antigravity swarm transcripts. The
> structural-audit and refactoring-plan stages remain useful on any harness when run manually.

Use this skill periodically after completing a milestone or multi-agent swarm run to continuously push operations toward **deterministic mechanization, zero avoidable stalls, lean codebase/doc modularity, and minimal total token expenditure to reach Charter §§0–1 goals** — **without compromising scientific rigor, retained invariant coverage, or verification independence**.
When auditing scientific policy or evidence, read [Scientific Integrity & Research Rules](../scientific-integrity.md).

---

## Core Optimization Principles

1. **Optimize Total Tokens to Achieve Charter Goals (Not Just Uncached Reads — [`token_efficiency_strategy.md`](../../token_efficiency_strategy.md)):**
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

Run the bundled analyzer script [analyze_swarm.py](../../../.agents/skills/arkhe-swarm-audit/scripts/analyze_swarm.py) before reading any transcripts manually. It parses `members.json`, `board.jsonl`, `messages/*.json`, every member's `transcript.jsonl` (including per-agent `CHECKPOINT` compaction tokens), **and** scans `--repo` for structural token-multipliers (monoliths, inline `#[cfg(test)]` ratios, `verify_m*` duplication/dead exploratory CLIs, byte-truncating `> 46 KB` Markdown docs, and oversized scripts):

```bash
# List recent swarm sessions to confirm the target conversation ID
python3 .agents/skills/arkhe-swarm-audit/scripts/analyze_swarm.py --list

# Run full quantitative swarm + repository structural report
python3 .agents/skills/arkhe-swarm-audit/scripts/analyze_swarm.py --latest --repo /workspaces/arkhe
# or: --swarm-id <coordinator_conversation_id> --repo /workspaces/arkhe
```

Do **not** dump full transcripts into context. Use the analyzer's output to pinpoint exact anomalies.

---

### Stage 2 — Targeted Forensic & Structural Deep-Dive

Inspect **only** the top anomalies surfaced by Stage 1, cross-referencing [`repo-common.md`](../repo-common.md), applicable [scientific rules](../scientific-integrity.md), the [role documents](README.md), and [`scripts/`](../../../scripts/) across **five root-cause classes**:

| Root Cause Class | Diagnostic Question | Typical Remedy |
| :--- | :--- | :--- |
| **Missing mechanism** | Did the system lack a deterministic tool/protocol for recurring work (e.g., JSON inspection, quota pause)? | Build deterministic script + explicit state machine in skills |
| **Broken / misaligned tool** | Did a tool or check fail on real formats or false-positive (e.g., `[SWARM_DONE]` on briefs, Cargo `101`)? | Fix tool + add unit test + replay against this swarm's transcripts |
| **Runtime-behavior trap** | Did platform mechanics multiply waste (e.g., parallel `swarm_wait` swallowing `<500ms` exit, `run_command` middle-truncating `codegraph explore` output, post-cooldown cold-cache compactions)? | Align CLI defaults/flags (`--min-watch-secs`, MCP `codegraph_explore` + `read_file` / `codegraph node`, post-pause respawn) with runtime physics |
| **Structural / duplication / dead-code drag** | Did monolithic files, inline `#[cfg(test)]` blocks, copy-pasted `verify_m*` harnesses, dead exploratory CLIs, or `> 46 KB` archive-heavy docs inflate cached+uncached+thinking tokens or cause divergence bugs? | Author `docs/pre_<next>_refactoring_plan.md` to delete dead code, unify harnesses, isolate tests, and split hot/cold docs |
| **Policy / instruction conflict or scoping drift** | Were workers over-bundled, over-provisioned on `xhigh`, or blocked/bound by an outdated rule in common, scientific, or role instructions? | Make a considered decision to update the binding rule/skill or tighten brief contracts |

Always check these **eight universal audit dimensions**:

1. **Wall-Clock & Quota Continuity:** Active % vs mandatory cooldown % vs avoidable post-reset dead wait %; final-20% burn rate (`%/min`); `W8` pre-emptive pause + `TimerCondition: "never"` auto-resume; zero spawns `<= 18%`.
2. **Watchdog Overhead & Recall:** `@monitor` calls, uncached tokens, peak context (`< 25K`), alert-delivery liveness (zero swallowed exits or false `[SWARM_DONE]` shutdowns), `W1`–`W12` alert counts, and per-worker context before the first edit.
3. **Wakeup & Addressing Hygiene:** Pure no-op wakeups on sleeping roles (`chief-scientist`, `verifier*`, `monitor`); casual mid-body `@mentions`; board volume and oversized (`> 3 KB`) inline briefs.
4. **Context Lifecycle, EOQ Sizing & Cache-Timeout / Compaction Drag:** `CHECKPOINT` compactions (especially post-cooldown cold-cache compactions!), **active mid-session cache misses from `>= 3–5 min` commands launched at `> 80K` context (`W9_LONG_CMD` / `W9_CACHE_MISS`)**, pre-first-edit warmup $X$ vs the `60K` target, Turn-1 Test-First verifier adherence, workers `>= 300K` (`>= 200K` across cooldown), `chief-scientist` `>= 180K` across cooldown, and verifiers `>= 150K`.
5. **Code Navigation & Truncation Friction:** Local worktree `.codegraph/codegraph.db` seeding, MCP `codegraph_explore` (with `read_file` on spilled outputs) + `codegraph node`/`callers` CLI usage vs raw `read_file` / `rg`; middle-truncated `run_command` outputs; `46,080`-byte Markdown truncation loops; `edit_file` error rates.
6. **Model/Effort Fit, Inline Scripting & Verification Deduplication:** `high` vs `xhigh` assignment; repetitive inline Python JSON-parsing heredocs vs `scripts/inspect_verify_json.py`; worker fast `--lib` pre-commit check vs duplicate full/golden test loops; `@coordinator` direct `--ff-only` merge vs unnecessary shepherd spawns; clean shutdown kills.
7. **Repository, Module, Duplication, Dead-Code & Evidence-Bloat Architecture:** Production vs inline `#[cfg(test)]` sizes on hottest files; top-level `src/verify_m*` silo duplication (`src/harness/` opportunities) & unregistered baseline suites; dead exploratory CLI subcommands/modules from closed milestones; intermediate smoke/dev/conf JSON dumps lingering in `docs/evidence/`; and hot governance docs (`Charter`, `parameter_inventory.md`, `research_record.md`) polluted by historical archives.
8. **Governance, Model Currency & Non-Contradiction Check:** Current model IDs, valid doc links/anchors, and **explicit verification that every proposed workflow or refactoring step is non-contradictory with `repo-common.md`, applicable scientific rules, `check_retained_baselines.py`, `swarm_watchdog.py`, and the role documents** (updating whichever side is suboptimal).

---

### Stage 3 — Deliverables & Quality-Preservation Gate

Produce **two coordinated outputs** (presenting both for user review before editing production Rust code unless immediate execution was requested):

1. **Session Forensic Audit Artifact (`<artifact-dir>/swarm_efficiency_audit_<swarm_id[:8]>.md`):**
   - **Executive Scorecard:** Wall-clock split, total/per-model/compaction token usage (cached + uncached + output), quantified waste, and delta vs prior audit.
   - **Evidence-Backed Findings (`P0` / `P1` / `P2`):** Citing exact agent IDs, board `#seq`, step numbers, timestamps, and token/time quantities.
   - **Prioritized Workflow/Tooling Remediation Plan & "No Quality Regression" Gate.**
2. **Pre-Next-Milestone Structural & Token-Efficiency Plan (`docs/pre_<next_milestone>_refactoring_plan.md`, when structural/duplication/doc drag is material):**
   - **Total-Token Physics Diagnosis:** Quantify how current monoliths, inline tests, duplicated harnesses, dead exploratory code, and bloated docs inflate `uncached + cached + output/thinking + escalation turns` (avoiding micro-file over-fragmentation).
   - **Dead-Code, Intermediate-JSON & Harness Unification:** List obsolete exploratory subcommands/files and non-canonical `docs/evidence/` JSON dumps (`census_*`, `explore_*`, `pilot_*`, `*_dev*`, `*_conf*`, `*_pre_s3*`) to delete, and duplicated `verify_m*` / holdout-guard plumbing to unify into `src/harness/` and `src/stats.rs` (keeping `src/verify_m*` at top-level `src/`).
   - **Module, Test & Hot/Cold Doc Decomposition:** Concrete target submodules (`500–1,500L` prod), sibling `tests.rs` splits, and `docs/archive/` separations (`<= 40 KB` active docs).
   - **Governance & Skill Conflict Resolution Matrix:** Document every rule, digest check (`source_tree_fnv1a128`), watchdog pattern (`W3_HOLDOUT`), or skill instruction that could bind against the refactoring, with a considered decision updating the rule/skill or plan so zero contradiction exists.
   - **Commit-Bounded Execution Phases (`R0`–`Rn`):** Sized for the `implementer` tier at `high` effort (`< 180K` context, `0` compactions) ending with bit-identical `golden_traces` + `check_retained_baselines.py --require-clean --rebuild`.

---

### Stage 4 — Implementation & Historical Replay Verification (On User Approval)

When the user approves implementing the remediation plan:

1. Implement deterministic script/tooling fixes first with unit tests covering every newly discovered failure mode.
2. **All-Swarm Historical Replay Proof:** Replay updated watchdog/analyzer logic across **all** local historical swarms with `python3 scripts/replay_watchdog_history.py --all` (zero LLM tokens, catches cross-session edge cases across both short and long runs) plus targeted assertions on the audited swarm's *actual* transcripts to prove mechanically that all real failures are caught with zero false positives.
3. Write/update `docs/pre_<next_milestone>_refactoring_plan.md` and align [`repo-common.md`](../repo-common.md), applicable [scientific rules](../scientific-integrity.md), and the [role](README.md)/[harness](../harness/antigravity.md) documents (then `python3 scripts/sync_agent_shims.py`) so zero rule/plan contradictions remain.
4. Run repository validation checks:
   - Unit tests for all modified/added Python scripts (`python3 -m unittest discover -s scripts -p "test_*.py"` and `.agents/skills/arkhe-swarm-audit/scripts/test_analyze_swarm.py`)
   - `npx markdownlint-cli2 --fix` on all added/modified `.md` files
   - `python3 scripts/check_doc_links.py`
   - `codegraph index` (when scripts or code symbols changed)
   - Clean `git status` / `git diff --stat` review.
