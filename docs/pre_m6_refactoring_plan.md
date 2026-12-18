# Pre-M6 Structural & Token-Efficiency Refactoring Plan

Prepared from the post-M5 swarm audit (`2f5b9ad5`, *Milestone M5 Execution*) under
[`swarm-audit.md`](instructions/roles/swarm-audit.md) and
[`token_efficiency_strategy.md`](token_efficiency_strategy.md). All workflow/tooling fixes (P0
`swarm_watchdog.py` short-prefix bug, `W10_NO_CODEGRAPH`, `W9_LONG_CMD`/`W9_CACHE_MISS`, parallel
`check_retained_baselines.py --jobs`, `phase_ledger.py plan`, and `xhigh → high` continuation
step-down) are already landed; this plan covers the **behavior-preserving Rust decomposition**
phases (`R0`–`R4`) to execute at M6 Phase 0 before feature work starts.

## 1. Total-Token Physics Diagnosis

In `2f5b9ad5`, implementation workers averaged `~235K` tokens before their first edit and suffered
repeated full-module reads across grandfathered monoliths (`src/verify_*` accounts for `1.18 MB` =
`24.4%` of all `src/` bytes):

| File | Lines | Bytes (~Tokens) | M5 Reads | Root Drag |
| :--- | ---: | ---: | ---: | :--- |
| `src/verify_m3/mod.rs` | `4,545` | `177 KB` (`~44K`) | `48` | #1 most-read file in M5; gates, tasks, runner, and controls in one file |
| `src/verify_m2b/mod.rs` | `3,273` | `117 KB` (`~29K`) | high | Monolithic retained verifier + `114L` inline tests |
| `src/verify_m2a/mod.rs` | `3,124` | `105 KB` (`~26K`) | med | Monolithic retained verifier + `208L` inline tests |
| `src/harness/sleep_runner.rs` | `2,239` | `82 KB` (`~21K`) | high | Combined sleep harness + `361L` inline tests |
| `src/structural/egraph/explorer.rs` | `1,855` | `76 KB` (`~19K`) | med | E-graph explorer + `210L` inline tests |
| `src/structural/learner/growth_bridge.rs` | `1,580` | `63 KB` (`~16K`) | `33` | Hot learner/growth bridge (7 agents read it in M5) |
| `src/structural/learner/sleep_ops.rs` | `1,507` | `71 KB` (`~18K`) | med | Sleep consolidation operations monolith |
| `src/verify_m4b/verify.rs` & `explore.rs` | `3,206` | `131 KB` (`~33K`) | med | Shared types stranded in `explore.rs` (`1,462L`) |
| `src/verify_m4c/verify.rs` & `controls.rs` | `3,772` | `134 KB` (`~34K`) | med | Duplicated multi-bank evaluation boilerplate |

Per [`token_efficiency_strategy.md`](token_efficiency_strategy.md), reducing warmup $X$ from
`120–235K` down to `<= 60K` cuts steady-state worker cost per productive turn by **`~28–40%`** and
keeps sessions inside the EOQ target (`110–160K`, zero compactions). Avoid micro-splitting: target
cohesive **`500–1,300`-line** submodules and sibling `tests.rs` files.

## 2. Governance & Skill Conflict Resolution Matrix

| Potential Constraint | Assessment | Resolution |
| :--- | :--- | :--- |
| Archived `S3` holdout digests (`source_tree_fnv1a128` in `docs/evidence/m*/verify_*_holdout_*.json`) | Immutable historical receipts for their closeout SHA — **never** a freeze on refactoring `src/` ([`repo-common.md`](instructions/repo-common.md) Rule 6). | Re-certify via `golden_traces` + `python3 scripts/check_retained_baselines.py --require-clean --rebuild` (non-holdout retained suites) without re-running consumed holdouts. |
| `W3` watchdog holdout/test guard (`allow_with_flag`, `HOLDOUT_BANKS`) | Moving `verify_m*` code must not alter any holdout range or `allow_with_flag: false` seal. | Keep all holdout specs untouched in `src/stats.rs` (`HOLDOUT_BANKS`); move only pure task/eval helpers; `git diff` proves zero edits to `HOLDOUT_BANKS` or test assertions. |
| `docs/size_budgets.json` `grandfathered` table | Refactoring files below `1,400L` shrinks the grandfathered list. | Remove each refactored file from `docs/size_budgets.json` `grandfathered` in the same commit that brings it `<= 1,400L`. |
| `docs/foundational_research_charter_v3.md` (`60.6 KB`) | Approved immutable Charter exception in `docs/size_budgets.json` (`61,440 B`). | **Do not modify.** Continue reading via `rg -n` + `<= 40`-line slices. |
| `docs/evidence/` intermediate JSONs | Audited post-M5: zero stray smoke/dev/conf JSON files remain. | No cleanup action needed; keep intermediate runs in `/tmp/`. |

## 3. Commit-Bounded Execution Phases (`R0`–`R4`)

Each phase is sized for one `implementer`-tier worker (`gemini-4-hydrogen-high`, `< 160K` target,
`0` compactions) followed by one Turn-1 Test-First verifier. Every phase must preserve bit-identical
`cargo test --locked --test golden_traces` and remove completed files from
[`docs/size_budgets.json`](size_budgets.json) `grandfathered`.

### Phase R0 — Split `src/verify_m3/mod.rs` (`4,545L → 4 × ~900–1,200L`)

- **Scope:** `src/verify_m3/{mod.rs,tasks.rs,controls.rs,gates.rs,tests.rs}` and
  `docs/size_budgets.json`.
- **Goal:** Eliminate the #1 most-read monolith (`48` reads in M5) by splitting task definitions,
  control/excision runners, gate evaluators, and tests while keeping top-level `src/verify_m3/`
  entry points and JSON schema bit-identical.
- **Gate:** `cargo test --locked --lib && cargo clippy --all-targets --all-features -- -D warnings`
  - verifier `golden_traces` + `check_retained_baselines.py --suite m3 --fast`.

### Phase R1 — Split `src/verify_m2a/mod.rs` (`3,124L`) & `src/verify_m2b/mod.rs` (`3,273L`)

- **Scope:** `src/verify_m2a/{mod.rs,tasks.rs,eval.rs,tests.rs}`,
  `src/verify_m2b/{mod.rs,tasks.rs,eval.rs,tests.rs}`, and `docs/size_budgets.json`.
- **Goal:** Bring both retained M2 verifiers under `1,300L` per file and extract inline
  `#[cfg(test)]` blocks (`322L`) into sibling `tests.rs` files.
- **Gate:** Verifier `golden_traces` + fast `m2a`/`m2b` suite checks.

### Phase R2 — Split Hot Core Modules (`growth_bridge.rs`, `sleep_ops.rs`, `sleep_runner.rs`)

- **Scope:** `src/structural/learner/growth_bridge.rs` (`1,580L`, `33` reads in M5),
  `src/structural/learner/sleep_ops.rs` (`1,507L`), `src/harness/sleep_runner.rs` (`2,239L`,
  including `361L` inline tests → sibling `sleep_runner_tests.rs`), and `docs/size_budgets.json`.
- **Goal:** Cut the hottest active learner/harness files below `1,300L` so M6 workers stay within
  the `<= 60K` pre-edit warmup budget.
- **Gate:** Verifier full `cargo test --locked && cargo test --locked --test golden_traces`.

### Phase R3 — Split `src/structural/egraph/explorer.rs` & `src/verify_m4{b,c}/`

- **Scope:** `src/structural/egraph/explorer.rs` (`1,855L`, extract `210L` inline tests + helper
  submodules), `src/verify_m4b/{explore.rs → types.rs,verify.rs}`,
  `src/verify_m4c/{verify.rs,controls.rs}`, and `docs/size_budgets.json`.
- **Goal:** Rename/prune `verify_m4b/explore.rs` down to only the shared types used by `verify.rs`
  (deleting any unreachable exploratory helpers) and split `verify_m4{b,c}` files `<= 1,300L`.
- **Gate:** Verifier `golden_traces` + fast `m4b`/`m4c` suite checks.

### Phase R4 — Full Parallel Re-Certification (`--require-clean --rebuild`)

- **Scope:** Zero `src/` edits; Turn-1 Test-First verification worker on `gemini-4-hydrogen-medium`.
- **Command:** `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m5/retained_baselines_pre_m6_refactor.json`
  (runs all 7 retained suites concurrently via `--jobs` after rebuilding and verifying bit-identical
  `golden_traces`).
- **Definition of done:** `verdict.passed == true`, `golden_traces.passed == true`, `git_dirty == false`,
  and `python3 scripts/check_size_budgets.py` passes with every R0–R3 file removed from
  `grandfathered`.
