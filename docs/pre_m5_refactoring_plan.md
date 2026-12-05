# Pre-M5 Structural, Duplication & Total-Token Refactoring Plan

> [!NOTE]
> **Status:** `Stage G and R0–R6 complete; ready for M5 Phase 1.`
> **As executed:** Stage G + `R0`–`R5` landed together in `3d12b2f`; the `R6` receipt in `7b4a33c` (not one commit per phase). `fmt`, `clippy -D warnings`, full `cargo test --locked` (incl. `golden_traces`), all `scripts/` + `analyze_swarm` unittests, `check_size_budgets.py --all` and `check_doc_links.py` pass; test counts unchanged (`240` lib, `93` integration).
> **Ordering:** Stage G is `0` Rust edits (Python, shell hooks, skills, docs), so `source_tree_fnv1a128` is unchanged and no golden/retained-baseline rerun is needed for it. Land it first so the `R0`–`R6` swarm run itself is protected. Then execute `R0`–`R6` cleanly on `main` before opening M5 Phase 1 (`k in {1, 2, 4, 8}`, `TRUNC`/`EXT`, `H9`), per [coordinator.md](instructions/roles/coordinator.md) (formerly `arkhe-orchestrator/SKILL.md`) §1.1.

**Baseline Audit:** Milestone M4c Phases 0–3 forensic audit (`fdd64ebf`, `464.27M` total tokens across `2,260` calls; `src/` Rust footprint `3,896,921 B` across `src/verify_*` `856,881 B` = `22.0%` + `14` holdout guard definitions).  
**Governing Rules:** [repo-common.md](instructions/repo-common.md) (§§Freedoms, Requirements, Rules 1–11), [foundational_research_charter_v3.md](foundational_research_charter_v3.md), [parameter_inventory.md](parameter_inventory.md), [retained_baselines.json](retained_baselines.json).

---

## 1. Total-Token Physics Diagnosis (Why Monoliths Multiply Cost Quadratically)

Across an $N$-turn worker run, total token consumption is:

$$\text{Total} = \sum_{t=1}^{N} (U_t + C_t + O_t), \qquad C_t \approx \sum_{j < t} (U_j + O_j)$$

In M4c (`fdd64ebf`), cached input (`445.85M`) was **`29.7×` larger than uncached input (`15.02M`)**. Whenever a worker reads a `2,200–3,700`-line file during turns `1–5` (to locate a `150`-line target function or skip past `700–1,100` lines of inline `#[cfg(test)]` code), every unneeded token enters the prompt prefix early and is replayed `50–100` times across subsequent edit/test turns — triggering `W9_CTX` (`300K`) prematurely and forcing `2×–3×` worker respawns that each re-pay the entire prefix!

### 1.1 Empirical M4c Read-Heat × Monolith Multiplier Table

The exact files hammered most heavily during M4c are **also the exact files M5 (`k in {1, 2, 4, 8}`, `TRUNC`/`EXT`, width-consistent prequential scoring, `T5` tasks) will edit most heavily**. Sizes are the **pre-refactor** (`e10b564`) baseline; links point to the post-split modules (see §3.1 for current sizes):

| File | Pre-Refactor Size (Lines / Bytes) | Prod vs. Inline `#[cfg(test)]` | M4c Reads (Agents) | M5 Edit Exposure |
| :--- | :--- | :--- | :---: | :--- |
| [`src/harness/t4_tasks/mod.rs`](../src/harness/t4_tasks/mod.rs) | `2,198L` / `78.0 KB` (`~19.5K` tok) | `2,198L` prod + `0L` test | **`125` (`20` ag)** | Pattern template for `t5_tasks`; retained in `verify-m4c` |
| [`src/structural/promotion/mod.rs`](../src/structural/promotion/mod.rs) | `2,545L` / `107.8 KB` (`~27.0K` tok) | `2,187L` prod + `358L` test | **`92` (`18` ag)** | **High** (width-aware MDL & consolidation gates) |
| [`src/structural/surgery/editable/mod.rs`](../src/structural/surgery/editable/mod.rs) | `2,641L` / `105.7 KB` (`~26.4K` tok) | `1,913L` prod + `728L` test | **`72` (`14` ag)** | **High** (`TRUNC`/`EXT` node splicing & width typing) |
| [`src/structural/learner/mod.rs`](../src/structural/learner/mod.rs) | `1,937L` / `73.0 KB` (`~18.2K` tok) | `1,574L` prod + `363L` test | **`71` (`16` ag)** | **High** (width-consistent prequential learner config) |
| [`src/metrics/mdl/`](../src/metrics/mdl/) | `3,261L` before R1 | `2,776L` prod + `485L` test | **`63` (`15` ag)** | **Critical** (width-heterogeneous $L(C)$ / $L(\text{palette})$) |
| [`src/structural/proof_checker/`](../src/structural/proof_checker/) | `3,711L` before R1 | `2,599L` prod + `1,112L` test | **`62` (`14` ag)** | **Critical** (ring-fragment `TRUNC`/`EXT` theorem lifting) |
| [`src/structural/growth/motifs/mod.rs`](../src/structural/growth/motifs/mod.rs) | `2,323L` / `88.5 KB` (`~22.1K` tok) | `2,323L` prod + `0L` test | **`61` (`14` ag)** | **Critical** (width-scaling motif scoring & prequential test) |
| [`src/harness/transfer_runner/mod.rs`](../src/harness/transfer_runner/mod.rs) | `1,834L` / `68.2 KB` (`~17.1K` tok) | `1,834L` prod + `0L` test | **`43` (`9` ag)** | Retained harness + shared runner for `verify-m4c` |
| [`src/env/tiers/mod.rs`](../src/env/tiers/mod.rs) | `2,325L` / `82.5 KB` (`~20.6K` tok) | `1,881L` prod + `444L` test | **`25` (`7` ag)** | **Critical** (new `T5` heterogeneous-width generators) |
| [`src/structural/learner/wake.rs`](../src/structural/learner/wake.rs) | `1,768L` / `78.4 KB` (`~19.6K` tok) | `1,347L` prod + `421L` test | **`40` (`13` ag)** | **High** (width-consistent `W_diag` & wake scoring) |
| [`src/verify_m3/mod.rs`](../src/verify_m3/mod.rs) + [`detours.rs`](../src/verify_m3/detours.rs) | `7,295L` / `291.4 KB` | `5,765L` prod + `1,530L` test | Cold | Cold retained verifier; inline test bloat (`1,530L`) |
| [`scripts/check_retained_baselines.py`](../scripts/check_retained_baselines.py) | `2,128L` / `84.8 KB` | Monolithic single script | Every `S3`/`S4` | **High** (registering `m4c` + `m5` suites) |
| [`docs/foundational_research_charter_v3.md`](foundational_research_charter_v3.md) | `530L` / `68.4 KB` | **`> 46,080 B` one-read cap** | Repeated | Requires `<= 40`-line slices; approved file budget is `61,440 B` |

### 1.2 Anti-Fragmentation Design Principle

Do **not** micro-split files into dozens of `100–250`-line fragments (which increases cross-file hops and turns $N$). Target **cohesive `500–1,400`-line production domain modules**, **sibling `tests.rs` files** (`#[cfg(test)] mod tests;` keeping production files `100%` test-free), and **`<= 40 KB` active Markdown docs** with cold historical tables moved to `docs/archive/`.

---

## 2. Dead-Code Removal, Intermediate-JSON Hygiene & Harness/Guard Unification

Per [repo-common.md](instructions/repo-common.md) §Requirements and Rule 6:

1. **Delete Closed-Milestone Exploratory Scaffolding (After M4c `S4` Closeout):**
   - Delete any temporary M4c exploratory CLI hooks or census-only helpers added during M4c Phases 1–3 that are not called by registered `verify-m4c`, `tests/m4c_*.rs`, or `docs/retained_baselines.json`.
   - Audit [`src/verify_m4b/explore.rs`](../src/verify_m4b/explore.rs) (`1,462L`) and `pilot.rs` for unreferenced M4b exploratory-only code.
   - Verify [`src/lib.rs`](../src/lib.rs) and [`src/main.rs`](../src/main.rs) expose **zero** `explore-*`, `census-*`, or `pilot-*` subcommands (only canonical `verify-m2a`, `verify-m2b`, `verify-m3`, `verify-m4a`, `verify-m4b`, `verify-m4c`).
   - **Outcome:** every symbol in `explore.rs`/`pilot.rs` is still referenced, so both are unchanged (`explore.rs` stays grandfathered) and no `summary.rs` was created; no `explore-*`/`census-*`/`pilot-*` subcommands exist.
2. **Unify the `14` Duplicated Holdout-Guard Definitions Onto Canonical [`src/stats.rs`](../src/stats.rs):**
   - Route every `verify-m*` CLI entry point through [`src/stats.rs`](../src/stats.rs) (`HOLDOUT_BANKS` + `check_milestone_seed_range`), keeping at most thin wrappers where `tests/cli.rs` imports a symbol, while preserving every `allow_with_flag: false` closure.
   - **Outcome (no `src/` change needed):** `check_m2a/m2b/m3/m4a_seed_range_holdout` and `check_explore_m4a_seed_range_holdout` were already one-call delegates to `check_milestone_seed_range`; `check_verify_m4b/m4c_seed_range` call it first and add only the exact single-shot bank check; and `VERIFY_M4A/M4B/M4C_HOLDOUT_BANKS` alias `stats::HOLDOUT_BANKS`. `R5` left them untouched.
3. **Canonical `docs/evidence/` Hygiene:**
   - Keep **only** canonical closeout receipts (`retained_baselines_closeout*.json`), pre-milestone refactor handoff receipts (`retained_baselines_pre_m*_refactor.json`), single-shot holdout receipts (`verify_*_holdout*.json`), replayable witness JSONs (`reusable_axiom_*_witness.json`), and concise `phase5_holdout_attainment.md` summaries. Move the superseded `m3_v2/verdict.json` receipt to `docs/archive/m3_v2_verdict.json`.
   - Confirm zero intermediate `*_smoke*`, `*_dev*`, `*_conf*`, `*_char*`, or `*_pre_s3*` JSONs exist in `docs/evidence/m4c/` at M4c closeout.
4. **Keep All `src/verify_m*` at Top-Level `src/`:** Never relocate `src/verify_m2a`..`src/verify_m4c` out of top-level `src/` (`repo-common.md` §Requirements).

---

## 3. Concrete Module, Inline-Test, Script & Hot/Cold Doc Decomposition

### 3.1 Core Rust Engine & Harness Splits (M5 Hot Path — `500–1,400L` Prod Modules)

| Target | Pre-Refactor Layout | Implemented Layout (`pub use` re-exports, zero public API breakage) | Peak Prod-Module Read |
| :--- | :--- | :--- | :--- |
| **`src/structural/proof_checker/`** | `proof_checker.rs` (`2,599L` prod + `1,112L` tests) | `mod` `250L`, `symbolic` `771L`, `isomorphism` `695L`, `verify_calls` `936L`, `tests` `1,112L` | **`3,711L` $\to$ `936L` (`-75%`)** |
| **`src/metrics/mdl/`** | `mdl.rs` (`2,776L` + `485L`) | `mod` `1,230L`, `epistemic` `255L`, `palette` `1,304L`, `tests` `484L` | **`3,261L` $\to$ `1,304L` (`-60%`)** |
| **`src/structural/promotion/`** | `promotion.rs` (`2,187L` + `358L`) | `mod` `455L`, `evaluation` `1,249L`, `mapping` `500L`, `tests` `352L` | **`2,545L` $\to$ `1,249L` (`-51%`)** |
| **`src/structural/surgery/editable/`** | `editable.rs` (`1,913L` + `728L`) | `mod` `293L`, `ledger` `212L`, `runtime` `672L`, `surgery` `760L`, `tests` `724L` | **`2,641L` $\to$ `760L` (`-71%`)** |
| **`src/structural/growth/motifs/`** | `motifs.rs` (`2,323L`) | `mod` `15L`, `palette` `736L`, `screen` `1,049L`, `sources` `552L` | **`2,323L` $\to$ `1,049L` (`-55%`)** |
| **`src/env/tiers/`** | `tiers.rs` (`1,881L` + `444L`) | `mod` `764L`, `spatial_ca` `129L`, `tier_gen` `1,002L`, `tests` `441L` | **`2,325L` $\to$ `1,002L` (`-57%`)** |
| **`src/harness/t4_tasks/`** | `t4_tasks.rs` (`2,198L`) | `mod` `324L`, `generators` `1,047L`, `specs` `835L` | **`2,198L` $\to$ `1,047L` (`-52%`)** |
| **`src/harness/transfer_runner/`** | `transfer_runner.rs` (`1,834L`) | `mod` `1,338L`, `summary` `389L`, `batch` `180L` | **`1,834L` $\to$ `1,338L` (`-27%`)** |
| **Inline Test Extraction** | `learner/{mod,wake}.rs`, `stats.rs`, `verify_m3/{mod,detours}.rs`, `verify_m4b/{verify,proof}.rs` | Moved verbatim to `learner/{tests,wake_tests}.rs`, `stats_tests.rs`, `verify_m3/{tests,detours_tests}.rs`, `verify_m4b/{verify_tests,proof_tests}.rs`; zero assertion edits | Removes **`3,789L`** of inline tests from production reads |

### 3.2 Script Modularization (`scripts/check_retained_baselines.py`: `2,128L` $\to$ Package)

Implemented: [`scripts/check_retained_baselines.py`](../scripts/check_retained_baselines.py) is now a `274L` CLI entry point (`from baseline_checks import *`, so `test_check_retained_baselines.py` and external callers stay backward-compatible) backed by `scripts/baseline_checks/`:

- `__init__.py` (`157L`: shared `ValidationError`, strict JSON parsing, re-exports)
- `provenance.py` (`151L`: `fnv1a_128_hex`, `source_tree_fnv1a128`, `cargo_lock_fnv1a128`, `collect_live_provenance`, `_validate_provenance`)
- `stats_audit.py` (`701L`: `binomial_lower_tail_p_value`, `clopper_pearson_lower_bound`, `_validate_multi_bank`, `_validate_task`, `_validate_stratum`, `_validate_tail_metrics`)
- `legacy_m3.py` (`534L`: `_validate_m3_*` helpers, isolated from M4+/M5 edits)
- `suite_runner.py` (`450L`: `validate_suite_report`, `_validate_h6_decision`, `_validate_arm_audit`, `bindings_requiring_disposition`)

### 3.3 Hot/Cold Documentation Slimming (`<= 40 KB` Active Docs, Explicit Slicing for the Charter Exception)

| Doc | Current Size | Action (Preserving All Normative Charter §§0–10 Text) | Target Size |
| :--- | ---: | :--- | ---: |
| [`docs/foundational_research_charter_v3.md`](foundational_research_charter_v3.md) | `68,895 B` initially (`530L`) | Move non-normative §11 to `docs/archive/charter_intellectual_lineage.md` and condense completed M0–M4c §7 status cells. Keep protected Charter sections verbatim and use `<= 40`-line slices. The immutable sections alone are `51,691 B`, so the original `46,080 B` cap was infeasible. | **`60,382 B` after R0; approved maximum `61,440 B`** |
| [`docs/parameter_inventory.md`](parameter_inventory.md) | `43,544 B` (`533L`) | Archive retired M4a/M4b/M4c verification and changelog detail to `docs/archive/parameter_changelog_m2_m4c.md`, keeping active M2a–M4c/M5 parameter rows concise. | **`35,138 B` (target `<= 36,000 B`)** |
| [`docs/decision_records.md`](decision_records.md) | `25,434 B` actual | Archive full text of completed `DR #57`–`#62` to `docs/archive/decision_records_m4c.md` (keeping concise stubs in the active index and full active `DR #63+`). | **`6,352 B` (target `<= 10,000 B`)** |
| Completed M4c Plan | `52,696 B` | Archived [`docs/archive/milestone_4c_plan.md`](archive/milestone_4c_plan.md) after M4c `S4`, leaving only the next milestone plan active. | `0 B` in hot `docs/` |

---

## 4. Governance & Skill Conflict Resolution Matrix

Every potential conflict between this refactoring plan and existing repository rules, scripts, digests, or skills is resolved explicitly below so execution has **zero friction**:

| Rule / Check / Skill | Potential Conflict | Considered Resolution (Zero Contradiction) |
| :--- | :--- | :--- |
| **`source_tree_fnv1a128` digest ([`baseline_checks/provenance.py`](../scripts/baseline_checks/provenance.py#L32))** | Refactoring `src/**/*.rs` changes `source_tree_fnv1a128`, whereas archived M3/M4a/M4b/M4c holdout JSONs record older digests. | **Already aligned in [repo-common.md](instructions/repo-common.md) Rule 6:** Archived `S3` holdout JSONs are immutable historical receipts for their commit SHA, *never* a freeze on refactoring `src/`. Re-certify behavior-preserving refactors via bit-identical `tests/golden_traces.rs` + `python3 scripts/check_retained_baselines.py --require-clean --rebuild` (on non-holdout retained suites) without ever re-running consumed holdouts, saving `docs/evidence/m4c/retained_baselines_pre_m5_refactor.json`. |
| **`W3_HOLDOUT` in [`swarm_watchdog.py`](../scripts/swarm_watchdog.py#L1082)** | Phase `R5` was expected to unify holdout wrappers, touching `HOLDOUT_BANKS` / `allow_with_flag` identifiers and triggering `[W3_HOLDOUT]`. | **Explicit authorization:** `@coordinator` includes `"allow_with_flag"` / `"HOLDOUT_BANKS"` authorization in the `R5` brief (the watchdog's `PROTECTED_HOLDOUT_PATTERNS` and coordinator `auth_tokens` keywords live at `swarm_watchdog.py:69–70` and `:505–512`), and `verifier-r5` confirms every closed range stays `allow_with_flag: false` + `cargo test --locked --test cli`. **As executed:** no holdout identifiers changed (§2.2). |
| **`golden_traces.rs` ([repo-common.md](instructions/repo-common.md) Rule 4)** | Splitting `proof_checker`, `mdl`, `promotion`, `editable`, `motifs`, `tiers` must not alter any deterministic trace or RNG order. | **Zero behavior change:** Every `R1`–`R5` phase is purely structural (`pub use` re-exports, verbatim code moves). `verifier-r*` runs `cargo test --locked --test golden_traces` bit-identically with zero re-blessing. |
| **`arkhe-orchestrator` §1.1 pre-flight timing** | [coordinator.md](instructions/roles/coordinator.md) (formerly `arkhe-orchestrator/SKILL.md`) §1.1 checks for `docs/pre_m*_refactoring_plan.md` before Phase 1 of the *upcoming* milestone. | **Named `pre_m5_refactoring_plan.md` with explicit Timing Guardrail banner:** Does not block M4c Phases 4–5; automatically triggers at M5 startup pre-flight right after M4c `S4` closeout. |
| **`analyze_swarm.py` prunable evidence heuristic** | `analyze_swarm.py` could flag `retained_baselines_pre_m*_refactor.json` as prunable intermediate JSON, conflicting with `milestone_4c_plan.md` §2.1 (`DO NOT DELETE`). | **Already resolved before execution** (`1590e2d`): `analyze_swarm.py` treats `retained_baselines_pre_m*` as canonical. Stage G (`G7`) added only `W10`–`W12` alert and pre-first-edit context counts. |
| **`docs/foundational_research_charter_v3.md` Charter-Core Invariants** | Charter §§0–1 are immutable without Principal Investigator approval (`repo-common.md` Rule 7). | **Strictly untouched:** Phase `R0` touches *only* non-normative §11 (moved to `docs/archive/` with a link), completed `M0`–`M4c` status paragraphs in §7, and the Appendix A archive pointer (now listing DR #51–#56 and #57–#62 archives), leaving §§0–6 and §§8–10 byte-for-byte intact. |
| **Parameter discipline ([repo-common.md](instructions/repo-common.md) §Architectural Integrity Rule 2)** | Stage G adds numeric thresholds (`120K`, `1,400L`, `40 KB`, respawn budget `3`). | Rule 2 covers constants in `src/structural/` and `src/verify_*/`. Stage G thresholds are **operational swarm limits**, not research parameters: they live in `WatchdogConfig`/CLI flags and `docs/size_budgets.json`, each with a one-line audit-derived rationale (§5.2). They are **not** added to `parameter_inventory.md`. |
| **Size budgets vs. `R1`–`R5` splits** | `G0` blocks commits that grow over-budget files. | Splits only shrink grandfathered files, and new submodules/sibling `tests.rs` are designed `<= 1,400L`. Each `R*` worker runs `check_size_budgets.py --tighten` in its phase commit so the grandfathered list only shrinks. |
| **`swarm_merge.py` vs. raw `git merge --ff-only && codegraph index`** | The orchestrator previously named a raw merge command. | The orchestration skill and shared instructions now use `python3 scripts/swarm_merge.py <branch>`; the internal `git merge --ff-only` is confined to that checked wrapper. Shepherd-on-conflict behavior is unchanged (`MERGE_FAIL not_ff`). |

---

## 5. Stage G — Mechanical Swarm Safeguards (`G0`–`G7`, Before `R0`)

### 5.1 Why and Design Rules

Audit `fdd64ebf` showed that prompt-level rules do not stop a degraded agent. Workers without a working `codegraph` silently fell back to `50–78` `read_file` calls, reaching `260K–310K` tokens before their first edit despite the `<= 120K` pre-code rule. `17/23` then tripped `W9_CTX`, and the resulting churn (`23` implementation workers instead of `~14`) drove the coordinator to `69.1M` tokens. Stage G makes these limits **mechanical**:

1. **Scripts decide, LLMs relay.** Every check prints greppable one-line results with a fixed prefix (`*_OK` / `*_FAIL <what> ... hint=<fix>`) and exits `0` (pass), `1` (fail), or `2` (usage/config error). Agent instructions say: on `*_FAIL`, post the line verbatim to `@coordinator` and stop. Never work around it.
2. **Local only (user decision).** No GitHub branch protection, PRs, or Actions. Local hooks can be bypassed (`--no-verify`, raw `git merge`), so the backstop is the watchdog re-checking every new `main` commit at `0` tokens (`W12_BUDGET`).
3. **Python stdlib only.** Tests go in `scripts/test_*.py` (`python3 -m unittest discover -s scripts -p "test_*.py"`). Factor `discover_latest_swarm_id`, `load_json_file`, and `save_json_atomic` from [`swarm_watchdog.py`](../scripts/swarm_watchdog.py) into `scripts/swarm_common.py` (the watchdog re-imports them so `test_swarm_watchdog.py` stays green). Put shared constants there (worker model prefix `gemini-4-hydrogen-`, chief `gemini-4-carbon-high`, state paths).
4. **State:** `/tmp/arkhe_swarm_<swarm_id[:8]>/` (`preflight/*.json`, `indexed_head`) sits beside the existing `/tmp/arkhe_watchdog_state_<id8>.json`. The phase ledger (`G5`) goes in `<brain>/<swarm_id>/scratch/` so it survives container restarts.

**Antigravity facts the implementer needs** (verified on the `fdd64ebf` run, brain root `/home/vscode/.gemini/antigravity-cli/brain`):

- **Members:** `<brain>/<swarm_id>/.system_generated/swarm/members.json` → `members.<name>.{conversation_id, role, applied_model, workspace_mode, workspace, killed, phase}`. `workspace` is the worktree path for `workspace_mode: "share"` (`.../worktrees/<swarm_id>/swarm-<name>-<hash>`).
- **Transcripts:** `<brain>/<cid>/.system_generated/logs/transcript.jsonl`. Row `type` is one of the following:
  - `PLANNER_RESPONSE`: has `input_tokens`, `cache_read_tokens`, `output_tokens`, `tool_calls[{name, arguments}]`. Context = `input_tokens + cache_read_tokens` (the watchdog's `peak_ctx`).
  - `GENERIC`: tool results.
  - `SYSTEM_MESSAGE`.
  - `CHECKPOINT`.
- **Tool names:** `read_file` (`Path`, `StartLine`, `EndLine`; values are JSON-quoted strings, so strip the quotes), `edit_file`, `write_file`, `run_command` (`CommandLine`), `post_message`, `swarm`, `swarm_wait`, `read_board`.
- **CodeGraph:**
  - `codegraph explore -p /workspaces/arkhe --max-files N "<q>"` works from any CWD.
  - `status`, `sync`, and `index` take a **positional** path (`codegraph status /workspaces/arkhe`); `-p` is rejected. `sync` is incremental.
- **Spawning is an LLM tool call** (`swarm{action:"spawn"}`), so a script cannot wrap it, and the worktree only exists after spawn. Preflight is therefore two-stage (`G2`), and the watchdog enforces the second stage (`W11`).

### 5.2 Phases

Each phase was planned as one commit; as executed, Stage G landed in `3d12b2f` together with `R0`–`R5`. `G0`–`G5` and `G7` are single-agent jobs (a swarm is not needed). Thresholds are CLI flags with these defaults; the rationale is the audit evidence.

**`G0` — Size budgets + local hooks** (prevents re-bloating after `R1`–`R5`)

- **`docs/size_budgets.json`:**
  - `rules`, matched in order:
    - `src/**/*.rs`, `tests/**/*.rs`, `scripts/**/*.py`, `.agents/**/*.py`: `max_lines: 1400` (§1.2 cohesive-module ceiling).
    - `docs/foundational_research_charter_v3.md`: explicit `max_bytes: 61440` exception; immutable sections exceed the former cap, so use `<= 40`-line slices.
    - Other `docs/**/*.md`: `max_bytes: 40960`.
    - `.agents/skills/**/SKILL.md`: `max_bytes: 24576` (skills load into every agent; largest today is `22.1 KB`).
  - `exempt: ["docs/archive/**"]`.
  - `slack_pct: 2`.
  - `evidence_json_allow`: regexes for `verify_*_holdout*.json`, `retained_baselines_closeout*.json`, `retained_baselines_pre_m*_refactor.json`, and `reusable_axiom_*_witness.json`.
  - `grandfathered: {path: {lines|bytes: N}}`, generated by `--init-baseline`. After `R0`–`R5` and `--tighten`, `20` entries remain: `19` `.rs` files plus `scripts/test_check_retained_baselines.py` (`check_retained_baselines.py`, now `274L`, dropped off). The Charter has a specific enforced `61,440 B` maximum and archived plans are exempt.
- **`scripts/check_size_budgets.py`** modes:
  - `--staged`: measures **index** content via `git diff --cached --name-only --diff-filter=ACMR` and `git show :<path>`.
  - `--range A..B`: files changed in the range, measured at `B`.
  - `--all`.
  - `--init-baseline`.
  - `--tighten`: lowers recorded sizes to current and drops entries now under the limit. It **never raises**.
  - `--json`.
- **Fail rules:**
  - A non-grandfathered file over its limit fails.
  - A grandfathered file over `recorded × (1 + slack)` fails.
  - Any file under `docs/evidence/**` that is neither `.md` nor allow-listed fails.
- **Output contract:**
  - Per file: `SIZE_BUDGET_FAIL src/x.rs lines=1520 limit=1400 (+120) hint=split into 500–1,400L submodules or move inline #[cfg(test)] to sibling tests.rs (pre_m5 §1.2)`.
  - Per-kind hints:
    - `.md`: `hint=move cold history to docs/archive/ and link`.
    - Evidence: `hint=keep intermediate JSON in /tmp/ (pre_m5 §2.3)`.
  - Final line: `SIZE_BUDGET_OK` or `SIZE_BUDGET_FAIL count=N`.
- **Hooks:** add tracked executables (`git update-index --chmod=+x`):
  - `.githooks/pre-commit` (**blocking**): `exec python3 "$(git rev-parse --show-toplevel)/scripts/check_size_budgets.py" --staged`.
  - `.githooks/post-merge` (**warn-only**, always exit `0`): `--range ORIG_HEAD..HEAD`.
- **Activation:**
  - Add `[[ -d .githooks ]] && git config core.hooksPath .githooks` to [`post-create.sh`](../.devcontainer/post-create.sh).
  - Run it once in the current container.
  - `core.hooksPath` lives in the shared `.git/config`, so **every swarm worktree inherits it**.
- **Tests (`scripts/test_check_size_budgets.py`, temp git repo):**
  - A new oversized file fails.
  - Grandfathered growth within slack passes; growth beyond slack fails.
  - `--tighten` never raises.
  - Archive files are exempt.
  - The evidence allow-list works.
  - `--staged` measures the index, not the worktree.

**`G1` — `scripts/swarm_merge.py`** (the only sanctioned way to land a branch on `main`)

- **`python3 scripts/swarm_merge.py <branch>`** (run in `/workspaces/arkhe`):
  1. Refuse unless the repo is on `main` and the main worktree is clean.
  2. Run `check_size_budgets.py --range main..<branch>`. On failure: `MERGE_FAIL size_budget`, with no merge.
  3. Run `git merge --ff-only <branch>`. On failure: `MERGE_FAIL not_ff`, and the coordinator spawns a shepherd as today.
  4. Run `codegraph sync /workspaces/arkhe`, falling back to `index` on error.
  5. Write HEAD to `<state>/indexed_head`.
  6. Print `MERGE_OK <old>..<new> files=N`.
- **`--reindex-only`:** runs steps 4–5, after coordinator direct commits on `main`.

**`G2` — `scripts/swarm_preflight.py`** (no `PREFLIGHT_OK`, no work; target `< 15 s`)

- **`--stage spawn`:** the coordinator runs this in `/workspaces/arkhe` immediately before every `swarm{action:"spawn"}`. Arguments: `--name <n> --subphase <id> --model <m> --brief <path>`.
  - **Checks:**
    - (a) `codegraph explore -p /workspaces/arkhe --max-files 1 "Circuit"` exits `0`, and its output contains `src/substrate/circuit.rs`.
    - (b) `indexed_head == git rev-parse main`.
    - (c) The main worktree is clean.
    - (d) `cargo --version` succeeds.
    - (e) Watchdog state: `last_quota.pct > 22` and `quota_paused_reset` is null. This is the orchestrator's no-spawn threshold.
    - (f) The model matches the role, using the same rule as `W1_MODEL`.
    - (g) The brief exists and is `<= 16 KB`.
    - (h) **Respawn budget:** fewer than `3` prior spawn attempts for `--subphase` (initial + `2` respawns; the audit's `core1→core2→core3` churn is exactly the case to stop). **As implemented**, every attempt, including a *failed* preflight, is appended to `<state>/preflight/spawn_history.json` and counts toward the budget, so three failed preflights also park the sub-phase. On a budget failure, the coordinator must escalate to `@chief-scientist` and park the sub-phase. The only override is `--budget-override "DR #<n>"`, which is recorded.
    - Also implemented: a `branch` check (the main worktree must be on `main`).
  - **Record:** `<state>/preflight/spawn_<name>.json` with `{result, main_head, subphase, model, ts}`.
- **`--stage worker --name <n>`:** the worker's **mandatory first command** (the brief template gives the literal line), run from its worktree CWD via `python3 /workspaces/arkhe/scripts/swarm_preflight.py`.
  - **Checks** (as implemented, (d) runs first, then (a), (b), (c), (e)):
    - (a) The CodeGraph probe from this CWD.
    - (b) The CWD is a git worktree whose HEAD descends from the spawn record's `main_head` (`git merge-base --is-ancestor`).
    - (c) The worktree is clean.
    - (d) A spawn record exists for `<n>`.
    - (e) `cargo metadata --no-deps --format-version 1 --offline` succeeds.
  - **Record:** `<state>/preflight/worker_<name>.json`.
- **Output:** `PREFLIGHT_OK <stage> <name>` or `PREFLIGHT_FAIL <stage> <name> <check>: <detail> hint=<fix>`.
- **Failure rule:** a failed preflight stops that sub-phase. Never "spawn anyway" or respawn into the same failure.
- **Tests:** each check, with stubbed commands (inject a runner function).

**`G3` — Watchdog checks** (in [`swarm_watchdog.py`](../scripts/swarm_watchdog.py) `inspect_once`; new `WatchdogConfig` fields + CLI flags; `0` LLM tokens)

- **`W10_PROGRESS`** (*tokens since last progress*).
  - **Tracking:** per agent, store `ctx_at_progress`. It starts at `0` and is set to the current `peak_ctx` on each progress event.
  - **Progress events by role** (role by name, as the existing code does):
    - Worker: `edit_file`/`write_file`, or `run_command` containing `git commit`.
    - `verifier*`: `post_message`.
    - `chief-scientist`: `post_message` containing `DR #`.
    - `coordinator`: `swarm` spawn/kill, or `run_command` containing `swarm_merge.py`.
  - **Alert when `peak_ctx − ctx_at_progress` ≥ limit:**

    | Role / situation | Default limit |
    | :--- | ---: |
    | Worker, before first edit | `120K` (the existing prose cap, now enforced) |
    | Worker, between progress events | `100K` |
    | Verifier | `120K` |
    | Chief-scientist | `120K` |
    | Coordinator | `150K` |

  - **Message:** `[W10_PROGRESS] <name> +<n> tok since last <event> (limit <L>)`.
- **`W10_REREAD`:** count `read_file` calls per repo-relative path, stripping the worktree or repo prefix. Warn on the 5th read of the same file (the audit saw `125` reads of `t4_tasks.rs`). Persist the per-phase counts in state for `G5`'s heat report.
- **`W11_PREFLIGHT`:** applies to every live non-`coordinator`/`monitor`/`chief-scientist` member.
  - Alert if it has made any `read_file`/`edit_file`/`write_file` call without an OK `worker_<name>.json`.
  - Alert if its record is `FAIL`.
- **`W12_BUDGET`:**
  - **Range check:** when `git rev-parse main` ≠ `state.last_budget_head`, run `check_size_budgets.py --range <last>..main` as a subprocess. This catches `--no-verify` commits and raw merges.
  - **Budget raises:** also alert on any raised value in `docs/size_budgets.json` unless a `size-budget` token is present in `auth_tokens`. Add it to the existing coordinator/chief-scientist keyword list.
  - **Init:** `--init` sets `last_budget_head`.
- **`W9` coordinator ceiling:** add a coordinator context limit (default `250K`). When it fires, the coordinator writes the ledger and requests a reset (`G6`).
- **Tests:** extend `test_swarm_watchdog.py` with synthetic transcripts. Include an audit replay: `78` reads and `308K` context before the first edit must fire `W10_PROGRESS` at `<= 120K`.

**`G4` — Thin, table-driven monitor**

- **Action suffixes:** every alert line gets an `ACTION=<HALT_WORKER|KILL_WORKER|PAUSE_SWARM|NOTIFY_COORDINATOR|WARN_ONLY>` suffix from one dict in the watchdog:
  - `W10_PROGRESS`, `W2_*`: `HALT_WORKER`.
  - `W11_PREFLIGHT`, `W1_MODEL`: `KILL_WORKER`.
  - `W8_PAUSE`, `W8_429`: `PAUSE_SWARM`.
  - `W12_BUDGET`, `W9_*`: `NOTIFY_COORDINATOR`.
  - `W10_REREAD`, `W1_SIZE`: `WARN_ONLY`.
- **Skill rewrite:** rewrite the alert-handling sections of [watchdog.md](instructions/roles/watchdog.md) (formerly `arkhe-watchdog/SKILL.md`) as that lookup table. The monitor posts the alert line verbatim with the mapped `@mention`, and **never reads transcripts or repo files**.
- **Diagnosis:** when an alert needs judgement (a second `HALT_WORKER` in the same sub-phase), the coordinator spawns a short-lived `investigator-<subphase>`:
  - `hydrogen-high`, fresh.
  - Brief: the alert lines plus transcript paths.
  - Budget: `60K`.
  - It posts one verdict, then is killed.
- **Board writes:** scripts must **not** write `board.jsonl` (it is runtime-owned), so the thin LLM monitor remains the relay.

**`G5` — Phase ledger + end-of-phase hygiene gate**

- **`scripts/phase_ledger.py set|show`** maintains `<brain>/<swarm_id>/scratch/phase_ledger.json`:
  - Fields: `{milestone, phase, subphase, phase_start_head, main_head, open_drs, parked_workers, spawn_counts, quota, next_action}`.
  - The coordinator updates it at every phase transition and before every quota pause.
  - `plan.json` is rewritten **only at phase boundaries** (the audit counted `32` rewrites).
- **`scripts/phase_hygiene.py --phase <id>`:** the coordinator runs it after the phase verifier passes and **before** opening the next phase.
  - **Checks:**
    1. `check_size_budgets.py --range <phase_start_head>..main` plus `--all`.
    2. The evidence allow-list.
    3. Untracked/stray `*.json` under `docs/` or at the repo root.
    4. **Heat report:** files with `>= 5` reads this phase (from `W10_REREAD` state) that are over `1,400L`.
    5. `check_doc_links.py`.
  - **Output:** `HYGIENE_OK`, or `HYGIENE_ACTION <item>` lines plus `scratch/hygiene_<phase>.md` (a ready-made brief).
  - **Cost:** zero LLM tokens when clean.
- **On `HYGIENE_ACTION`:** the coordinator spawns one preflighted `cleanup-<phase>` worker.
  - Docs, evidence, and temporary data are always in scope.
  - A Rust split is in scope **only** if the file is in the next phase's edit set and over `1,400L`. It requires a full `golden_traces` verifier.
  - The cleanup worker commits `check_size_budgets.py --tighten`.

**`G6` — Restartable coordinator + mechanical dispatcher**

1. **Always:**
   - **Triggers:** at each phase boundary, or on `W9` coordinator ceiling, the coordinator writes the ledger and posts `[coordinator-reset]`.
   - **Session restart:** a fresh coordinator boots from `phase_ledger.py show` plus `board.jsonl` tail only.
   - **Within a session:** without nested spawning, a fresh coordinator can only start in a new session. Steps 2–3 provide in-session respawn.
2. **Capability probe (record the result in this plan and in the orchestrator skill):**
   - Can a spawned agent spawn and kill its own workers?
   - Does the board survive a coordinator kill and respawn?
   - Can a non-root agent arm `schedule` timers?
   - **Execution result:** The current VS Code Copilot SDK tool surface exposes no Antigravity swarm/board/schedule controls, so these runtime capabilities could not be exercised here. No dispatcher is added; until an Antigravity capability probe is available, use the session-restart-from-ledger fallback below.
3. **If supported:** add a `dispatcher` root role (new `arkhe-dispatcher` skill, `<= 6 KB`, `hydrogen-high`, target `< 20K` context):
   - **Startup:** spawns the coordinator from the ledger, plus `monitor` and on-demand `chief-scientist`, so they survive coordinator respawns.
   - **Waiting:** waits `mentions_only` for `[phase-done]`, `[coordinator-reset]`, `[quota-pause]`.
   - **On wake:** it kills and respawns the coordinator (arming the quota-resume `schedule` itself, fixing audit Finding 3).
   - **Decisions:** it makes **no** decisions. Escalations go coordinator → chief-scientist directly.
4. **If not supported:** stop at step 1 and document session restart from the ledger.

**`G7` — Wiring, docs, acceptance**

- **[coordinator.md](instructions/roles/coordinator.md) (formerly `arkhe-orchestrator/SKILL.md`):**
  - **Spawn protocol:** preflight spawn stage, the brief's mandatory first line, `*_FAIL` semantics, respawn budget.
  - **Merges:** use `swarm_merge.py`.
  - **Phase end:** `phase_hygiene.py` + ledger.
  - **Prose cleanup:** replace prose rules that are now enforced (`120K` cap, raw merge command) with one-line pointers, keeping the skill `<= 24 KB`.
- **[repo-common.md](instructions/repo-common.md) §Agent Execution:** add one bullet: "Never bypass `.githooks` (`--no-verify`); on `*_FAIL` lines, post verbatim and stop."
- **Audit tooling:** teach `analyze_swarm.py` to count `W10`–`W12` alerts and per-worker pre-first-edit context.
- **Acceptance (all mechanical; verified post-execution, ✓ = re-run, T = covered by unittest):**
  - ✓ The unittest suite is green.
  - ✓ A commit of a new `1,500L` `.rs` file is rejected with `SIZE_BUDGET_FAIL`.
  - T A `--no-verify` version of that commit fast-forwarded onto `main` raises `W12_BUDGET` in one tick.
  - ✓ Preflight against a path with no `.codegraph/` returns `PREFLIGHT_FAIL ... codegraph`.
  - T A fourth spawn attempt (after initial + `2` respawns) for one sub-phase returns `PREFLIGHT_FAIL ... respawn_budget`.
  - T The audit replay fires `W10_PROGRESS`.
  - `git diff --stat <pre-G0>..HEAD -- src tests` is empty: not separately checkable, as Stage G shares `3d12b2f` with `R1`–`R5`.

---

## 6. Commit-Bounded Execution Phases (`R0`–`R6`, After Stage G)

Every phase is sized for a single fresh, preflighted **`gemini-4-hydrogen-high`** worker (`< 180K` context, `0` compactions, using `codegraph explore -p /workspaces/arkhe --max-files 3`) $\to$ `python3 scripts/swarm_merge.py <branch>` $\to$ `phase_hygiene.py` $\to$ fresh diff-first verifier (`<= 120K` target, `150K` ceiling). Each `R1`–`R5` commit also runs `check_size_budgets.py --tighten`:

| Phase | Scope & Deliverables | Pre-Commit Worker Gate | Verifier Gate |
| :---: | :--- | :--- | :--- |
| **`R0`** | **Hot/Cold Doc Slimming & M4c Plan Archival:** Move Charter §11 to `docs/archive/charter_intellectual_lineage.md` and tighten closed M0–M4c §7 summaries (final size `60,382 B`, within the approved `61,440 B` maximum); archive closed M4c plan, `DR #57`–`#62`, and parameter changelog; verify zero non-canonical JSONs in `docs/evidence/`. | `check_doc_links.py`, `markdownlint-cli2`, empty `git diff -- src/` | Diff-first doc & Charter §§0–1 invariance audit (`0` Rust changes). |
| **`R1`** | **Split `proof_checker/` & `metrics/mdl/`:** Decompose `proof_checker.rs` (`3,711L`) into `proof_checker/{mod,symbolic,isomorphism,verify_calls,tests}.rs` and `mdl.rs` (`3,261L`) into `metrics/mdl/{mod,epistemic,palette,tests}.rs` with `pub use` parity. | `cargo test --locked --lib`, `fmt --check`, `clippy -D warnings` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R2`** | **Split `promotion/`, `surgery/editable/` & `growth/motifs/`:** Decompose `promotion.rs` (`2,545L`), `editable.rs` (`2,641L`), and `motifs.rs` (`2,323L`) per §3.1 + extract inline tests from `learner/{mod,wake}.rs` into `learner/{tests,wake_tests}.rs`. | `cargo test --locked --lib`, `fmt --check`, `clippy -D warnings` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R3`** | **Split `env/tiers/`, `harness/t4_tasks/` & `harness/transfer_runner/`:** Decompose `tiers.rs` (`2,325L`), `t4_tasks.rs` (`2,198L`), and `transfer_runner.rs` (`1,834L`) into the §3.1 submodules (`transfer_runner/mod.rs` landed at `1,338L`, above the `~900L` target but under `1,400L`). | `cargo test --locked --lib`, `--test m4c_tasks --test m4c_transfer`, `fmt`, `clippy` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R4`** | **Extract Inline Tests From `stats.rs` & Retained `verify_m*` + Prune Dead Explore Scaffolding:** Extract `2,922L` of inline `#[cfg(test)]` blocks from `stats.rs`, `verify_m3/{mod,detours}.rs`, and `verify_m4b/{verify,proof}.rs` to sibling `*_tests.rs`; prune any unreferenced M4b/M4c exploratory-only helpers while keeping all `src/verify_m*` at top-level `src/`. **As executed:** none were unreferenced (§2.1). | `cargo test --locked --lib`, `--test cli`, `fmt`, `clippy` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R5`** | **Unify Holdout-Guard Wrappers (`14` $\to$ Canonical `src/stats.rs`) & Modularize `scripts/check_retained_baselines.py`:** Route `verify_m2a`..`verify_m4c` / `sleep_runner` directly through `src/stats.rs` `check_milestone_seed_range` (preserving every `allow_with_flag: false` seal); split `check_retained_baselines.py` (`2,128L`) into `scripts/baseline_checks/*` with full re-export compatibility. **As executed:** routing was already in place (§2.2), so only the script split landed. | `cargo test --locked --lib`, `--test cli`, `python3 -m unittest discover -s scripts -p "test_*.py"`, `fmt`, `clippy` | Full `cargo test --locked && cargo test --locked --test golden_traces` + holdout-seal audit. |
| **`R6`** | **Pre-M5 Retained-Baseline Re-Certification Receipt:** Run `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m4c/retained_baselines_pre_m5_refactor.json`, inspect via `scripts/inspect_verify_json.py --tails`, update `docs/research_record.md` with receipt pointer, run `codegraph index`. | `check_retained_baselines.py --require-clean --rebuild`, `inspect_verify_json.py`, `check_doc_links.py`, `markdownlint-cli2` | **Complete:** receipt confirms `all_passed: true`, `git_dirty: false`, `excluded_cases == 0`, `sprout_blocked_max_nodes == 0`, and all `6` suites (`m2a`–`m4c`) green. |
