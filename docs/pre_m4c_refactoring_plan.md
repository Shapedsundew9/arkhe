# Pre-M4c Repository, Module & Documentation Refactoring Plan

- **Date:** 2026-11-29
- **Origin:** Stage 3/4 Structural Output (`P2.8`) of `/arkhe-swarm-audit` on Milestone M4b (`fead587d`)
- **Target Window:** Execute as a standalone Pre-M4c Swarm / Cleanup Session (`Phases R0–R5`) **before** opening Milestone M4c (`T4` Cross-Task Transfer & Reusable Axiom Compilation, `H8`)
- **Governing Objective:** Minimize the **total tokens (`uncached + cached + output/thinking + extra turns/escalations`) and wall-clock cycles required to achieve Charter §§0–1 goals**, exercising full structural freedom under [`docs/instructions/repo-common.md`](instructions/repo-common.md) (§Freedoms & §Requirements) with zero legacy-preservation debt and zero compromise to scientific invariants, retained baselines, or holdout isolation.

---

## 1. Why Repo Structure Drives Total Token Burn (Beyond Uncached Reads)

Reducing uncached `read_file` tokens is necessary but insufficient. Across an $N$-turn agent conversation ($N = 80\text{–}220$ turns in core implementation phases), total token expenditure is governed by three coupled terms:

$$\text{Total Tokens} = \sum_{t=1}^{N} U_t \;+\; \sum_{t=1}^{N} C_t \;+\; \sum_{t=1}^{N} O_t, \qquad C_t \approx \sum_{j=1}^{t-1} (U_j + O_j)$$

In Milestone M4b (`fead587d`), uncached input was `11.44M` tokens, whereas **cached input was `257.73M` tokens (`22.5x` larger)** and **output + thinking was `2.22M` tokens**. Repository structure multiplies all three terms through four distinct mechanisms:

1. **Triangular Cached-Context Drag & Premature Compaction:**
   Ingesting `+50K` tokens of irrelevant inline unit tests, historical milestone changelogs, or oversized monoliths at Turn 5 adds `~9.5M` cached input tokens over a `200`-turn worker, triggers `CHECKPOINT` compaction `~40` turns earlier (wiping exact line numbers from working memory), and inflates post-compaction `edit_file` target-not-found retries and `xhigh` reasoning tokens $O_t$.
2. **Copy-Paste Harness Divergence (Turn & Escalation Multiplier $N$):**
   Cloning `src/verify_m4a/explore.rs` (`3,679L`) into `src/verify_m4b/explore.rs` (`2,615L`) + `src/verify_m4b/verify.rs` (`2,244L`) saved ~15 minutes transiently in Phase 3, then caused **three Level-2 Chief Scientist escalations (`DR #54`, `DR #55`, `DR #56`), two burned confirmation banks (`20300..=20399`, `20400..=20499`), an extra worker (`phase4b`), and ~40% of M4b's total token burn** due to subtle invariant drift (`enforce_pooled_cp`, `passive_live_only` vs. raw parity, and `explore.rs:639` single-macro state-map checks). Repeating that clone into `src/verify_m4c/` would compound a third parallel copy.
3. **Dead Exploratory Code Polluting Search, Compilation & Cognitive Load:**
   Retaining completed pre-registration scaffolding (`explore-m4a`, `census-m4b`, `pilot-m4b`, `explore-m4b`, and a duplicate subgraph equivalence prover in `src/verify_m4b/subgraphs.rs`) forces CodeGraph, `rg`, `cargo clippy --all-targets`, `cargo test`, and future workers to disambiguate two equivalence checkers and four obsolete CLI entrypoints.
4. **Anti-Goal — Avoiding Over-Fragmentation:**
   Splitting a cohesive 700-line algorithm into 15 tiny 50-line files *increases* total tokens by multiplying cross-file CodeGraph hops, `use` boilerplate, and reasoning turns. The target grain for Arkhe production Rust is **cohesive `500–1,500`-line domain modules** with **zero inline test sprawl**, **one canonical implementation per concept**, and **hot active docs (`<= 40 KB`) cleanly separated from cold historical archives**.

---

## 2. Quantitative Diagnosis of Current Repository Token-Multipliers

Current non-artifact repository footprint: `71` Rust files (`3.75 MB`, `~938K` tokens: `2.54 MB` production + `1.21 MB` tests), `12` Python scripts (`398 KB`), and `7` active Markdown docs (`457 KB`) plus `37` archived JSON/MD files in `docs/evidence/` (`8.71 MB`).

| ID | Structural Hotspot | Current Footprint | Empirical M4b Friction | Root Structural Defect |
| :--- | :--- | :--- | :--- | :--- |
| **S1** | **Dead Exploratory CLI Subcommands & Duplicate Pre-Pilot Prover** (`ExploreM4a`, `CensusM4b`, `PilotM4b`, `ExploreM4b`, `src/verify_m4b/{census,subgraphs}.rs`, `tests/m4b_census.rs`) | `~8,500+` lines (`~320 KB`, `~80K` tok) | `subgraphs.rs` (`2,320L`), `pilot.rs` (`51` reads), `census.rs` (`1,450L`) read repeatedly despite `proof_checker.rs` superseding `subgraphs.rs` equivalence checks | Exploratory Phase 1–2 scaffolding and CLI subcommands were left in `src/` and `src/lib.rs` after `S4` closeout instead of being retired once confirmatory `verify-m4a` / `verify-m4b` landed. |
| **S2** | **Five Milestone-Cloned Verification Silos + Missing `m3` Baseline Registration** (`src/verify_m2a`, `m2b`, `m3`, `m4a`, `m4b`) | `32,898` lines (`1.25 MB` — **`33.3%` of all Rust**) | `7` separate holdout-guard functions/consts; manual `verify-m3` runs outside `check_retained_baselines.py`; `explore.rs` read `60` times across `m4a`/`m4b` | Copy-pasted multi-bank runners, CLI arg structs (`u32` vs `u64`), provenance wrappers, paired wake/sleep harnesses, and `verify-m3` omitted from [`docs/retained_baselines.json`](retained_baselines.json). |
| **S3** | **Four `src/structural/` Monoliths + Inline `#[cfg(test)] mod tests` Sprawl** (`learner.rs`, `growth.rs`, `egraph.rs`, `surgery.rs`, etc.) | `30,147L` (`1.15 MB`) across 4 files; `~10,200L` (`~360 KB`) inline `mod tests` across `src/` | `egraph.rs` (`148` reads), `learner.rs` (`127` reads); `phase2` (`61s`) & `phase3` (`121s`) hit `500K` compaction before first edit | `learner.rs` has a single `5,715`-line `impl ArkheLearner` + `2,126L` inline tests; `growth.rs` has `2,460L` inline tests; `egraph.rs` (`5,581L`) and `surgery.rs` (`5,315L`) bundle 4–5 distinct subsystems + `1,668L` inline tests. |
| **S4** | **Hot Operational Docs Mixed With Cold Historical Archives + `8.71 MB` `docs/evidence/` Bloat** (`research_record.md`, `foundational_research_charter_v3.md`, `parameter_inventory.md`, `docs/evidence/**/*.json`) | `381,464 B` (`~95.4K` tok) in 3 `.md` files + `8,706,527 B` across 37 evidence files (`7.17 MB` in 24 intermediate JSONs) | `parameter_inventory.md` read `32` times; `phase5` hit `502,110` peak ctx on routine holdout/closeout due to `46,080 B` `read_file` byte-truncation loops | `Charter` carries `41 KB` of `DR #1..#57` in Appendix A (`38%`); `research_record.md` (`174 KB`) dumps retired `M1`–`M4b` plans; `parameter_inventory.md` (`99 KB`) retains `§§4–8` changelogs; `docs/evidence/` tracks 24 obsolete exploratory/dev/conf/pre-`S3` JSON dumps (`7.17 MB`). |
| **S5** | **Embedded Test Fixtures Inside `scripts/check_retained_baselines.py`** | `2,890` lines (`112 KB`, `~28K` tok) | `phase5` read `2,617` lines (`+48K` prompt jump) to add `m4b` around `1,382` lines of synthetic self-tests | `L1345..L2726` (`48%` of `check_retained_baselines.py`) are synthetic unit-test report builders embedded inside the production CLI script instead of `scripts/test_check_retained_baselines.py`. |

---

## 3. Governance & Skill Conflict Resolution Matrix

Per repository guidelines, a refactoring plan must never silently contradict or grind against active instructions, watchdog checks, or baseline gates. Each potential conflict has been resolved via an explicit design decision:

| Conflict Area | Current Instruction / Tool Binding | Considered Decision | Where Updated |
| :--- | :--- | :--- | :--- |
| **G1. Historical `S3` `source_tree_fnv1a128` vs. Active Code Refactoring** | Agents in M4b treated `source_tree_fnv1a128` in archived `docs/evidence/m*/verify_*_holdout_*.json` as freezing `src/`. | Historical `S3` holdout JSON digests are **immutable point-in-time receipts for their git commit SHA**, never a freeze on `src/`. Structural refactorings validate via `golden_traces` + `check_retained_baselines.py --require-clean --rebuild` on non-holdout dev banks without ever re-opening consumed holdouts. | [`docs/instructions/repo-common.md`](instructions/repo-common.md) Rule 6 (updated now); Phase `R5` closeout gate. |
| **G2. Deleting Dead Exploratory CLIs & Smoke Tests vs. Rule-5 Test Protection** | Rule 5 requires escalating before removing a test assertion; `tests/cli.rs` and `tests/m4b_census.rs` test `census-m4b`, `pilot-m4b`, `explore-m4a`, `explore-m4b`. | Distinguish **retained scientific invariant tests** (`verify-m*` confirmatory suites, golden traces, core unit/integration tests) from **disposable exploratory scaffolding** (`census-*`, `pilot-*`, `explore-*` CLI subcommands from closed `S4` milestones). Pre-milestone cleanup is explicitly authorized to delete retired exploratory subcommands and their CLI wrappers once all retained controls live in `verify-m*` / core unit tests. | [`docs/instructions/repo-common.md`](instructions/repo-common.md) Rules 5–6 & [`.agents/skills/arkhe-orchestrator/SKILL.md`](../.agents/skills/arkhe-orchestrator/SKILL.md) (updated now). |
| **G3. Consolidating Holdout Guards vs. Watchdog `[W3_HOLDOUT]`** | `7` files define `HOLDOUT_BANKS` / `check_*_holdout`; `swarm_watchdog.py` `[W3_HOLDOUT]` alerts on diffs touching `HoldoutRangeSpec` / `allow_with_flag` unless authorized on board. | Make `src/stats.rs` (or `src/holdout.rs` re-exported from `stats`) the **single canonical holdout registry and range guard**, deleting per-milestone wrapper duplicates while keeping every consumed bank unconditionally `allow_with_flag: false`. `@coordinator`'s Phase `R2` brief includes explicit `HOLDOUT_BANKS` consolidation authorization so `W3_HOLDOUT` recognizes it cleanly. | [`docs/instructions/repo-common.md`](instructions/repo-common.md) Rule 6 (updated now); Phase `R2` brief. |
| **G4. Extracting Charter Appendix A & Archiving `research_record.md` / `parameter_inventory.md` Changelogs** | `repo-common.md` and `arkhe-chief-scientist/SKILL.md` reference "Charter Appendix A Decision Record `DR #`"; M4b briefs ran ad-hoc `! rg -n "milestone_4a_plan..."` shell checks. | Move `DR #1..#50` to `docs/archive/decision_records_m0_m4a.md` and active `DR #51+` to `docs/decision_records.md` (linked from a 5-line Charter Appendix A pointer); move retired `M1–M4b` narratives to `docs/archive/research_record_m0_m4b.md` and parameter changelogs to `docs/archive/parameter_changelog_m2_m4b.md`. Update skill links **atomically in Phase `R0`** so `scripts/check_doc_links.py` stays `100%` green at every commit, and drop ad-hoc `! rg` filename checks in favor of `check_doc_links.py`. | Executed atomically in **Phase `R0`** across `docs/` and `.agents/skills/*`. |
| **G5. Monolith Filenames, Top-Level `src/verify_m*` Layout & Anti-Duplication Mandate** | Skills cite monolithic paths (`learner.rs`, `egraph.rs`) and lacked a hard rule against cloning `verify_m*/explore.rs` across milestones. | Keep `src/verify_m2a`, `src/verify_m2b`, `src/verify_m3`, `src/verify_m4a`, and `src/verify_m4b` at the top level of `src/`, update skills to reference module paths (`src/structural/{learner,growth,egraph,surgery}/`), and enforce a **No Milestone Harness Copy-Paste Rule**: shared task registries, paired episode runners, and bank evaluators live in `src/harness/` rather than `verify_m4c` clones. | [`docs/instructions/repo-common.md`](instructions/repo-common.md) & [`.agents/skills/arkhe-orchestrator/SKILL.md`](../.agents/skills/arkhe-orchestrator/SKILL.md) (updated now + Phase `R4`). |
| **G6. Post-`S4` Intermediate Evidence JSON Retention (`docs/evidence/`)** | Workers committed 24 intermediate smoke/dev/conf/pre-`S3` JSON dumps (`7.17 MB`) into `docs/evidence/` across `M3`–`M4b` and linked them in `.md` summaries. | Once a milestone passes `S4`, delete intermediate exploratory/dev/conf/pre-`S3` JSON dumps from `docs/evidence/`, retaining **only** canonical closeout/holdout/witness JSONs (`retained_baselines_closeout*.json`, `verify_*_holdout*.json`, `verdict.json`, `reusable_axiom_*_witness.json`) and Markdown summaries (converting prose links to deleted intermediate JSONs into inline code so `check_doc_links.py` stays green). | [`docs/instructions/repo-common.md`](instructions/repo-common.md) & [`.agents/skills/arkhe-orchestrator/SKILL.md`](../.agents/skills/arkhe-orchestrator/SKILL.md) (updated now); executed in **Phase `R0`**. |

---

## 4. Target Architecture & Concrete Decomposition (`Phases R0–R5`)

Every phase below is sized for a single **`gemini-4-hydrogen-high`** worker (`< 180K` context, `0` compactions), landing one clean commit per phase on `main` followed by `codegraph index`.

### Phase `R0` — Hot/Cold Documentation Split, Intermediate `docs/evidence/` JSON Pruning & `check_retained_baselines.py` Test Extraction (`0` Rust Changes)

1. **Separate Active Operational Docs from Historical Archives (`381 KB` $\to$ `~115 KB`, $-70\%$ active doc tokens):**
   - **Charter Decision Records:** Move historical `DR #1`–`DR #50` rows from [`docs/foundational_research_charter_v3.md`](foundational_research_charter_v3.md) Appendix A (`41 KB`) to `docs/archive/decision_records_m0_m4a.md`, place active `DR #51`–`DR #57+` in `docs/decision_records.md`, and replace Charter Appendix A with a concise pointer table (`Charter` drops from `109 KB` $\to$ `~68 KB`).
   - **Research Record:** Move completed milestone execution logs (`§§4–16`, `M1`–`M4b`) from [`docs/research_record.md`](research_record.md) (`174 KB`) into `docs/archive/research_record_m0_m4b.md`, keeping `docs/research_record.md` (`<= 22 KB`) strictly for active cross-milestone mathematical/substrate traps, retained invariant summary, and links to archive sections.
   - **Parameter Inventory:** Move historical milestone addition logs (`§§4–8`, `M2a`–`M4b` exploratory notes) from [`docs/parameter_inventory.md`](parameter_inventory.md) (`99 KB`, `367 B/line`) into `docs/archive/parameter_changelog_m2_m4b.md`, fold active `M4b` `DR #53`/`#54` constants into `§1`, and cap `§1` table row width (`<= 160 B/line`, linking `DR #` derivations instead of inlining multi-paragraph essays) so `docs/parameter_inventory.md` shrinks to **`~30 KB`** (single untruncated `read_file` call).
   - Atomically update relative links across `docs/` and `.agents/skills/*`, and retire `docs/milestone_4b_plan.md` into `docs/archive/milestone_4b_plan.md` once M4b's reusable-axiom handoff note (`m4b_f0f7c250777c612d`) is indexed in `docs/research_record.md`.
2. **Delete `24` Intermediate Exploratory / Dev / Conf / Pre-`S3` JSON Dumps from `docs/evidence/` (`8.71 MB` $\to$ `1.54 MB`, $-82.4\%$):**
   - Delete `docs/evidence/m3_v2/{m2a_dev100,m2b_dev100,verify_m3_conf100,verify_m3_dev100,verify_m3_dev20}.json`, `docs/evidence/m4a/{r2_dev_ledger_comparison,retained_baselines_pre_s3,verify_m4a_conf100,verify_m4a_dev20,verify_m4a_dev200}.json`, and `docs/evidence/m4b/{census_dev_20_219,census_smoke_0_19,explore_dev_20_219,explore_smoke_0_19,pilot_smoke_0_19,retained_baselines_pre_s3,verify_m3_pre_s3,verify_m4b_conf_20300_20399,verify_m4b_conf_20400_20499,verify_m4b_conf_20500_20599,verify_m4b_dev_2220_2419,verify_m4b_dev_2420_2619,verify_m4b_recheck_20_219}.json` (plus `m4b/verify_m3_closeout.json` in Phase `R5` once `m3` is covered by `retained_baselines_pre_m4c_refactor.json`).
   - Retain **only** canonical closeout/holdout/witness JSONs (`m3_v2/{verdict,verify_m3_holdout_50100}.json`, `m4a/{retained_baselines_closeout_3582242,verify_m4a_holdout_60000}.json`, `m4b/{retained_baselines_closeout,verify_m4b_holdout_60100_60199,reusable_axiom_m4b_witness}.json`) and Markdown summaries, converting any Markdown links referencing deleted intermediate JSONs into plain inline code spans.
3. **Extract `1,382` Lines of Self-Tests Out of [`scripts/check_retained_baselines.py`](../scripts/check_retained_baselines.py):**
   - Move `_make_*` synthetic report builders and `run_self_test()` (`L1345..L2726`) into `scripts/test_check_retained_baselines.py` (standard `unittest.TestCase`, auto-discovered by `python3 -m unittest discover -s scripts -p "test_*.py"`), keeping `--self-test` on `check_retained_baselines.py` as a 5-line wrapper that invokes `test_check_retained_baselines` (`check_retained_baselines.py` drops from `2,890L / 112 KB` $\to$ `~1,460L / 54 KB`).
4. **Gate:** `python3 -m unittest discover -s scripts -p "test_*.py"`, `python3 scripts/check_retained_baselines.py --self-test`, `npx markdownlint-cli2`, `python3 scripts/check_doc_links.py`.

**R0 verification (2026-11-29):** Python discovery: `12` tests passed; the retained-baseline self-test: `52/52`; `python3 scripts/check_doc_links.py`: `19` Markdown files passed; `npx markdownlint-cli2 'README.md' 'docs/**/*.md' '.agents/**/*.md'`: passed. The installed markdownlint-cli2 requires explicit globs; including `.shared/` also reports four pre-existing `MD060` errors in `.shared/ai/core/mermaid.instructions.md`.

---

### Phase `R1` — Retire Dead Exploratory Subcommands & Duplicate Pre-Pilot Subgraph Prover (`-5,800+` Lines)

1. **Remove Obsolete Exploratory CLI Subcommands from [`src/lib.rs`](../src/lib.rs) (`Commands`):**
   - Delete `ExploreM4a`, `CensusM4b`, `PilotM4b`, and `ExploreM4b` CLI variants and dispatch arms (`src/lib.rs` keeps `Run`, `Yardstick`, `VerifyM2a`, `VerifyM2b`, `VerifyM3`, `VerifyM4a`, `VerifyM4b`).
2. **Delete Dead Exploratory Modules & Duplicate Equivalence Checker:**
   - Delete `src/verify_m4b/census.rs` (`1,450L`), `tests/m4b_census.rs` (`628L`), and `run_pilot_m4b` / `run_explore_m4b` / `run_explore_m4a` report wrappers that have zero callers from confirmatory `verify-m*`.
   - Eliminate the pre-Phase-2 duplicate equivalence checker in `src/verify_m4b/subgraphs.rs` (`2,320L`): retain or migrate only the minimal apparatus control helpers required by `verify-m4b` (`controls.rs` / `pilot.rs` positive & adversarial A–F controls, ~`450L` total), routing any equivalence check through the canonical `src/structural/proof_checker.rs` engine.
   - Update `tests/cli.rs` and `tests/m4b_pilot.rs` to remove CLI smoke assertions for deleted exploratory subcommands while preserving **100% of `recheck_promotion_archive`, reusable-axiom witness, holdout-closure, and adversarial proof-rejection tests**.
3. **Gate:** `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --locked --lib --tests`, `cargo test --locked --test golden_traces`.

**R1 verification:** Formatting and Clippy passed; `cargo test --locked --lib --tests` passed `280` tests, including all ten M4b apparatus controls and migrated proof/MDL invariants; `golden_traces` passed bit-identically. The retained repeated-cone control uses canonical cone extraction and proof checking without expanding the explorer's bounded search. Documentation links and scoped Markdown lint passed.

---

### Phase `R2` — Unify Holdout Registry, Shared `src/harness/` Plumbing (Keeping Top-Level `src/verify_m*`) & Register `verify-m3` in Retained Baselines

1. **Single Canonical Holdout Registry (`src/stats.rs`) Across Top-Level `src/verify_m*` Suites:**
   - Keep `src/verify_m2a`, `src/verify_m2b`, `src/verify_m3`, `src/verify_m4a`, and `src/verify_m4b` at the top level of `src/`, while replacing the `7` scattered per-milestone holdout-guard wrappers (`check_m2a_seed_range_holdout`, `check_m2b_seed_range_holdout`, `check_m3_seed_range_holdout`, `check_m4a_seed_range_holdout`, `VERIFY_M4A_HOLDOUT_BANKS`, `VERIFY_M4B_HOLDOUT_BANKS`) with **one** table-driven `check_milestone_seed_range(suite_id, seed_offset, total_seeds, allow_holdout)` in `src/stats.rs` backed by `HOLDOUT_BANKS` (preserving unconditional `allow_with_flag: false` on all 10 consumed ranges `10000..=60199` and `20300..=20599`, verified in `tests/cli.rs`).
2. **Shared Paired Wake/Sleep & Multi-Bank Harness (`src/harness/`):**
   - Extract the duplicated task registry (`M4aTaskSpec`, `PortLanguageOracle`), parallel bank worker pool, `RuntimeProjection`, and paired A/B/C wake–sleep–consolidation episode runner out of `src/verify_m4a/explore.rs` and `src/verify_m4b/explore.rs` into a clean shared **`src/harness/`** module (`src/harness/{mod,tasks,oracle,paired_runner,bank_exec}.rs`) so **Milestone M4c (`verify-m4c`) plugs in `T4` cross-task palette transfer directly as a 4th arm / transfer schedule without cloning 2,600 lines of runner code**.
3. **Register `m3` (`verify-m3`) in [`docs/retained_baselines.json`](retained_baselines.json) & [`scripts/check_retained_baselines.py`](../scripts/check_retained_baselines.py):**
   - Add `m3` (`G3.1`–`G3.5`) to `docs/retained_baselines.json` (`standard` and `fast` tiers) so `python3 scripts/check_retained_baselines.py --require-clean` validates **all** retained milestones (`m2a`, `m2b`, `m3`, `m4a`, `m4b`) in one deterministic command instead of requiring ad-hoc manual `verify-m3` runs.
4. **Gate:** `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --locked`, `python3 -m unittest discover -s scripts -p "test_*.py"`.

**R2 verification:** Formatting, Clippy, the full Rust suite (`282` tests, including `golden_traces`), and Python discovery (`22` tests) passed. After preserving the legacy public guard APIs as thin forwards to the canonical policy, focused Rust tests passed (`216` tests). One-seed non-holdout M4a and M4b reports matched their pre-extraction scientific results exactly after excluding provenance and runtime fields; their underpowered statistical gates were not expected to pass. Legacy guard names and table aliases remain available for API compatibility, without duplicating guard policy.

---

### Phase `R3` — Extract Inline `#[cfg(test)] mod tests` & Modularize `src/structural/{egraph,surgery}.rs`

1. **Decompose `src/structural/egraph.rs` (`5,581L` $\to$ `src/structural/egraph/` submodules, each `<= 1,200L`):**
   - `egraph/mod.rs` (`~450L`): `AxiomRuleSpec`, `ExplorerConfig`, `ConsolidationWorkRates`, `ExplorerBudget`, `ExplorerTelemetry`, public API re-exports (`crate::structural::egraph::*` unchanged).
   - `egraph/graph.rs` (`~1,150L`): `DeterministicEGraph`, union-find, congruence closure, canonical e-node saturation.
   - `egraph/rubric.rs` (`~550L`): `H7ExclusionReason`, `is_trivial_h7`, algebraic non-triviality filters.
   - `egraph/cones.rs` (`~650L`): `SeededHostCone`, `extract_seeded_host_cones`, port-cone boundary slicing.
   - `egraph/explorer.rs` (`~1,700L` $\to$ split discovery vs. candidate scoring if `> 1,200L`): `explore_h7_macro_proposals_budgeted` (primary M4c touchpoint for `T4` transfer!).
   - `egraph/tests.rs` (`1,035L`): `#[cfg(test)]` unit tests isolated out of production files.
2. **Decompose `src/structural/surgery.rs` (`5,315L` $\to$ `src/structural/surgery/` submodules):**
   - `surgery/mod.rs` (`~150L`): `SurgeryError`, `SurgeryEvalAudit`, re-exports.
   - `surgery/palette.rs` (`~650L`): `MacroCallRuntime`, `ActivePaletteRuntime`, macro expansion/invocation (primary M4c touchpoint!).
   - `surgery/editable.rs` (`~2,450L` $\to$ `editable.rs` + `rewire.rs` `~1,200L` each): `EditableCircuit` mutations, topological rebuild, register remapping.
   - `surgery/prune.rs` (`~1,450L`): `primary_cone_nodes`, dead-cone & local-excision helpers.
   - `surgery/tests.rs` (`633L`): `#[cfg(test)]` unit tests.
3. **Isolate `#[cfg(test)]` Blocks in Medium `src/structural/` Modules:**
   - Move `#[cfg(test)] mod tests` (`500–720L` each) in `economy.rs`, `sensitivity.rs`, `proof_checker.rs`, `live.rs`, and `src/metrics/mdl.rs` into sibling `*_tests.rs` (`#[cfg(test)] #[path = "economy_tests.rs"] mod tests;`) so production files shrink by `30–55%` with zero visibility changes.
4. **Gate:** `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --locked --lib`, `cargo test --locked --test golden_traces`, `codegraph index`.

**R3 verification:** Formatting, Clippy, documentation links, and scoped Markdown lint passed. Focused Rust validation passed `257` tests, including all `206` library tests, the golden trace, and the affected CLI, M2b, M3, M4a, and M4b integration tests. All e-graph and surgery module files are at most `1,200` lines; the five extracted test bodies were checked against their originals before formatting.

---

### Phase `R4` — Decompose the Two `9,400+`-Line Core Monoliths (`learner.rs` & `growth.rs`)

1. **Decompose `src/structural/learner.rs` (`9,434L` $\to$ `src/structural/learner/` directory, zero `> 1,600L` files):**
   - `learner/mod.rs` (`~900L`): `ArkheLearner` struct definition, constructors (`new`, `from_editable`), snapshot/telemetry accessors.
   - `learner/wake.rs` (`~1,600L`): Online `predict` / `observe`, developmental epoch stepping, wake credit & starvation integration.
   - `learner/growth_bridge.rs` (`~1,600L`): Stage-1/2/3 sprout orchestration, comparator lifecycle, fault/redundancy hooks.
   - `learner/sleep_consolidation.rs` (`~1,900L` $\to$ `sleep_ops.rs` + `consolidation_ops.rs` `~950L` each): `S-A`/`S-B` sleep segment execution, e-graph consolidation integration, palette installation & metered `raw_total_node_evals` accounting (primary M4c touchpoint!).
   - `learner/baseline.rs` (`~1,270L`): `impl PredictorBaseline for ArkheLearner` & offline loopback reporting.
   - `learner/tests.rs` (`2,126L`): `#[cfg(test)]` unit tests.
2. **Decompose `src/structural/growth.rs` (`9,817L` $\to$ `src/structural/growth/` directory):**
   - `growth/mod.rs` (`~950L`): `GrowthConfig`, `effective_juvenile_ticks`, `FeatureScore`, `SproutTelemetry`, `GrowthError`.
   - `growth/motifs.rs` (`~1,850L` $\to$ `features.rs` + `motifs.rs`): `SourceFeature`, `CandidateMotif`, `generate_candidate_motifs`, lag-deepening enumeration.
   - `growth/sprout.rs` (`~2,700L` $\to$ `sprout_comb.rs` + `sprout_ring.rs` `~1,350L` each): fast combinational scan, band-scored sprouting, autonomous delay-ring proposals.
   - `growth/redundancy.rs` (`~1,800L`): Stage-3 comparator & redundancy-sprout evaluation (`propose_redundancy_sprout_audited`).
   - `growth/tests.rs` (`2,460L`): `#[cfg(test)]` unit tests.
3. **Update Skill File Pointers:** Update module path examples in [`docs/instructions/repo-common.md`](instructions/repo-common.md) and `.agents/skills/*/SKILL.md` to reference `src/structural/{learner,growth,egraph,surgery}/` and `src/harness/`.
4. **Gate:** `cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --locked`, `codegraph index`.

**R4 verification (2026-11-29):** Formatting and Clippy passed; `cargo test --locked` passed all `283` tests, including the unchanged golden trace. The `22` learner and `22` growth test names and their ordering were preserved. Included test fragments also passed standalone formatting checks.

All `learner/` and `growth/` files are at most `1,483` lines. The section 5 projection of a repository-wide maximum of `1,500` lines is not met: [`verify_m3/mod.rs`](../src/verify_m3/mod.rs) remains `4,858` lines, outside the R3/R4 decomposition scope.

---

### Phase `R5` — Full Bit-Identical Golden & Retained-Baseline Re-Certification Gate

1. Verify clean tree (`git status --short` empty) and run full validation:
   - `cargo fmt --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --locked`
   - `cargo test --locked --test golden_traces` (**must pass 100% bit-identically with zero golden re-blessing**, proving `R1`–`R4` are strictly behavior-preserving!)
   - `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m4b/retained_baselines_pre_m4c_refactor.json` (verifying `m2a`, `m2b`, `m3`, `m4a`, `m4b` all pass with `git_dirty: false`, `excluded_cases == 0`, `sprout_blocked_max_nodes == 0`, and finite `tail_metrics` under the new `source_tree_fnv1a128`!)
   - `python3 scripts/inspect_verify_json.py docs/evidence/m4b/retained_baselines_pre_m4c_refactor.json`
   - `python3 scripts/check_doc_links.py` & `npx --no-install markdownlint-cli2 '**/*.md' '.shared/**/*.md' '.agents/**/*.md'`
   - `codegraph index`

**R5 acceptance blocker found during R2:** The clean historical [non-holdout baseline receipt](evidence/m4b/retained_baselines_closeout.json) records nonzero `sprout_budget_exhausted` counts for M2a (`391,564`), M2b (`100,044`), M4a (`90,386`), and M4b (`52,827`); the retired non-holdout M3 closeout (`verify_m3_closeout.json`) records `771,249`. All report `excluded_cases = 0` and passing gates. The current `guardrail_bound` classifies only `sprout_blocked_max_nodes`; the exhausted counter can include skipped per-port opportunities, so its scientific impact remains unresolved. Mechanical refactoring may proceed without changing limits or counters, but a passing checker alone must not be presented as Rule-4 guardrail-free recertification until this conflict is resolved. No holdout may be reopened.

**R5 one-time authorization (2026-11-29):** The user authorized continuing R5 despite the existing credit-budget guardrail. Limits, counters, all other gates, and holdout isolation remain unchanged. Results must disclose any budget exhaustion and cannot establish guardrail-free acceptance.

During read-only triage, a documentation search incidentally surfaced archived holdout-summary lines. The triage agent reported that it did not use them for diagnosis or calibration and did not open any holdout JSON; no holdout was run.

Full-tree Markdown lint previously reported four `MD060` errors in [shared Mermaid guidance](../.shared/ai/core/mermaid.instructions.md); R5 corrects their table formatting mechanically.

**R5 additional stop:** Direct non-holdout, 20-seed preflight runs at clean commit `c187580` also reported bindings of search bounds not covered by the credit-only authorization:

| Suite | `t_20` | Projected `t_100` | `candidate_list_truncated` | `lag_horizon_bound` | `ring_period_bound` | `sprout_budget_exhausted` |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| M2a | 15.00s | 75.00s | 43,865 | 400 | 0 | 77,453 |
| M2b | 13.14s | 65.70s | 15,437 | 0 | 0 | 19,768 |
| M3 | 77.50s | 387.50s | 168,550 | 0 | 0 | 154,224 |
| M4a | 60.66s | 303.30s | 10,997 | 3 | 28 | 16,826 |
| M4b | 51.48s | 257.40s | 5,062 | 8 | 0 | 10,265 |

These are observable counters for limits classified as search bounds in the [parameter inventory](parameter_inventory.md). The current case classifier does not exclude them, but Rule 5 requires escalation when a search bound binds. Their scientific impact is unresolved. All preflight reports had zero exclusions and max-node blocks, and finite inspected tails; M2a, M2b, and M3 had expected underpowered one-bank confidence-bound failures. The full checker was interrupted after its rebuild and golden-trace test passed, before its first 100-seed suite completed; no full R5 verdict was produced.

**R5 additional one-time authorization:** The user authorized continuing R5 once despite these search-bound hits, with full disclosure. This does not resolve their scientific impact or authorize changing limits, counters, other gates, or holdout isolation; a passing run cannot establish guardrail-free acceptance.

**Superseded by DR #58 (2026-11-29):** The two one-time authorizations above are superseded by
[DR #58](decision_records.md) and the
[guardrail telemetry remediation plan](guardrail_telemetry_remediation_plan.md). These bindings are
discoveries for Chief Scientist triage, not run blockers. Their retrospective dispositions were
subsequently resolved in [DR #59](decision_records.md) (below).

**R5 execution under the one-time authorizations:** The initial standard-tier retained-baseline verdict passed all `27` gates at commit `1951a61`, and after `DR #59` closed the retrospective triage, the final [retained-baseline verdict](evidence/m4b/retained_baselines_pre_m4c_refactor.json) passed all `27` gates with clean provenance at commit `13620dc`, zero exclusions, and zero max-node blocks. The rebuild and golden trace passed; all per-task and arm tail maps in the five raw non-holdout reports were inspected and finite. The suite summaries for M2a, M2b, M4a, and M4b matched the historical non-holdout receipt apart from provenance, as did the complete M3 report. No holdout was run.

| Suite | `sprout_budget_exhausted` | `candidate_list_truncated` | `lag_horizon_bound` | `ring_period_bound` |
| :--- | ---: | ---: | ---: | ---: |
| M2a | 391,564 | 219,557 | 2,011 | 0 |
| M2b | 100,044 | 77,277 | 0 | 0 |
| M3 | 771,249 | 843,214 | 0 | 0 |
| M4a | 90,386 | 54,958 | 28 | 175 |
| M4b | 52,827 | 25,210 | 31 | 0 |

This verifies the refactor's registered gates under the authorized exceptions. The retrospective triage opened by [DR #58](decision_records.md) (`R-G1`–`R-G4`) was subsequently completed in [DR #59](decision_records.md) with disposition **(a)** for all bound counters (`R-G5` not triggered), clearing `M2a`–`M4b` closeouts and pre-`M4c` `R5` re-certification.

---

## 5. Expected Token & Velocity Impact on Milestone M4c (`H8`) and M5 (`H9`)

| Dimension | Before Pre-M4c Refactoring | After `Phases R0–R5` | Mechanism of Savings |
| :--- | ---: | ---: | :--- |
| **Largest Production `.rs` File** | `7,357L` (`299 KB`, `learner.rs`) | `4,858L` (`verify_m3/mod.rs`); learner/growth files `<= 1,483L` | Cohesive domain submodules + `6,254L` inline `mod tests` isolated into `tests.rs`; the repository-wide projection was not met |
| **Active Governance Docs (`Charter` + `Inventory` + `Record`)** | `381 KB` (`~95K` tok, byte-truncating) | **`~115 KB` (`~29K` tok, zero truncation)** | Historical `DR #1..#50`, `M1`–`M4b` logs, and parameter changelogs moved to `docs/archive/` |
| **`docs/evidence/` Tracked JSON Volume** | `8.71 MB` (`31` JSON files) | **`~1.4 MB` (`8` canonical closeout/holdout/witness/pre-M4c JSONs, $-84\%$)** | `25` intermediate/superseded JSON dumps (`24` in R0 + `verify_m3_closeout.json` in R5) deleted |
| **`scripts/check_retained_baselines.py`** | `2,890L` (`112 KB`) | **`~1,460L` (`54 KB`)** | `1,382L` synthetic fixtures moved to `scripts/test_check_retained_baselines.py` |
| **Dead Exploratory Rust & Duplicate Provers** | `~5,800L` (`~220 KB`) | **`0L`** | `ExploreM4a`, `CensusM4b`, `PilotM4b`, `ExploreM4b`, and duplicate `subgraphs.rs` prover retired |
| **M4c Harness Implementation Cost** | Copy-paste `2,600L` `explore.rs` + risk 2–3 divergence escalations | **Plug `T4` arm into `src/harness/` (`~350L`)** | Eliminates split-brain harness drift (`DR #54`–`#56` class) |
| **Projected M4c Total Token Burn (Cached + Uncached + Out)** | `~260M` cached / `~11.5M` unc | **`~130M–160M` cached / `~6.5M–8.0M` unc (`-35%` to `-45%`)** | Smaller early context $\implies$ half the triangular cached-token integral, fewer compactions, and fewer escalation rounds |
