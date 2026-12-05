# Pre-M5 Structural, Duplication & Total-Token Refactoring Plan

> [!NOTE]
> **Status:** `Proposed — Execute AFTER Milestone M4c S4 Closeout (Pre-M5 Gate)`  
> **Timing Guardrail:** Do **NOT** execute `R0`–`R6` during M4c Phases 4–5 (`verify-m4c`, confirmation `20_600..=20_699`, or single-shot holdout `60_200..=60_299`). Execute this plan cleanly on `main` right after M4c `S4` closeout (`DR #63`) and before opening M5 Phase 1 (`k in {1, 2, 4, 8}`, `TRUNC`/`EXT`, `H9`), per [arkhe-orchestrator/SKILL.md](../.agents/skills/arkhe-orchestrator/SKILL.md) §1.1.

**Baseline Audit:** Milestone M4c Phases 0–3 forensic audit (`fdd64ebf`, `464.27M` total tokens across `2,260` calls; `src/` Rust footprint `3,896,921 B` across `src/verify_*` `856,881 B` = `22.0%` + `14` holdout guard definitions).  
**Governing Rules:** [repo-common.md](instructions/repo-common.md) (§§Freedoms, Requirements, Rules 1–11), [foundational_research_charter_v3.md](foundational_research_charter_v3.md), [parameter_inventory.md](parameter_inventory.md), [retained_baselines.json](retained_baselines.json).

---

## 1. Total-Token Physics Diagnosis (Why Monoliths Multiply Cost Quadratically)

Across an $N$-turn worker run, total token consumption is:

$$\text{Total} = \sum_{t=1}^{N} (U_t + C_t + O_t), \qquad C_t \approx \sum_{j < t} (U_j + O_j)$$

In M4c (`fdd64ebf`), cached input (`445.85M`) was **`29.7×` larger than uncached input (`15.02M`)**. Whenever a worker reads a `2,200–3,700`-line file during turns `1–5` (to locate a `150`-line target function or skip past `700–1,100` lines of inline `#[cfg(test)]` code), every unneeded token enters the prompt prefix early and is replayed `50–100` times across subsequent edit/test turns — triggering `W9_CTX` (`300K`) prematurely and forcing `2×–3×` worker respawns that each re-pay the entire prefix!

### 1.1 Empirical M4c Read-Heat × Monolith Multiplier Table

The exact files hammered most heavily during M4c are **also the exact files M5 (`k in {1, 2, 4, 8}`, `TRUNC`/`EXT`, width-consistent prequential scoring, `T5` tasks) will edit most heavily**:

| File | Current Size (Lines / Bytes) | Prod vs. Inline `#[cfg(test)]` | M4c Reads (Agents) | M5 Edit Exposure |
| :--- | :--- | :--- | :---: | :--- |
| [`src/harness/t4_tasks.rs`](../src/harness/t4_tasks.rs) | `2,198L` / `78.0 KB` (`~19.5K` tok) | `2,198L` prod + `0L` test | **`125` (`20` ag)** | Pattern template for `t5_tasks`; retained in `verify-m4c` |
| [`src/structural/promotion.rs`](../src/structural/promotion.rs) | `2,545L` / `107.8 KB` (`~27.0K` tok) | `2,187L` prod + `358L` test | **`92` (`18` ag)** | **High** (width-aware MDL & consolidation gates) |
| [`src/structural/surgery/editable.rs`](../src/structural/surgery/editable.rs) | `2,641L` / `105.7 KB` (`~26.4K` tok) | `1,913L` prod + `728L` test | **`72` (`14` ag)** | **High** (`TRUNC`/`EXT` node splicing & width typing) |
| [`src/structural/learner/mod.rs`](../src/structural/learner/mod.rs) | `1,937L` / `73.0 KB` (`~18.2K` tok) | `1,574L` prod + `363L` test | **`71` (`16` ag)** | **High** (width-consistent prequential learner config) |
| [`src/metrics/mdl.rs`](../src/metrics/mdl.rs) | `3,261L` / `124.5 KB` (`~31.1K` tok) | `2,776L` prod + `485L` test | **`63` (`15` ag)** | **Critical** (width-heterogeneous $L(C)$ / $L(\text{palette})$) |
| [`src/structural/proof_checker.rs`](../src/structural/proof_checker.rs) | `3,711L` / `139.8 KB` (`~35.0K` tok) | `2,599L` prod + `1,112L` test | **`62` (`14` ag)** | **Critical** (ring-fragment `TRUNC`/`EXT` theorem lifting) |
| [`src/structural/growth/motifs.rs`](../src/structural/growth/motifs.rs) | `2,323L` / `88.5 KB` (`~22.1K` tok) | `2,323L` prod + `0L` test | **`61` (`14` ag)** | **Critical** (width-scaling motif scoring & prequential test) |
| [`src/harness/transfer_runner.rs`](../src/harness/transfer_runner.rs) | `1,834L` / `68.2 KB` (`~17.1K` tok) | `1,834L` prod + `0L` test | **`43` (`9` ag)** | Retained harness + shared runner for `verify-m4c` |
| [`src/env/tiers.rs`](../src/env/tiers.rs) | `2,325L` / `82.5 KB` (`~20.6K` tok) | `1,881L` prod + `444L` test | **`25` (`7` ag)** | **Critical** (new `T5` heterogeneous-width generators) |
| [`src/structural/learner/wake.rs`](../src/structural/learner/wake.rs) | `1,768L` / `78.4 KB` (`~19.6K` tok) | `1,347L` prod + `421L` test | **`40` (`13` ag)** | **High** (width-consistent `W_diag` & wake scoring) |
| [`src/verify_m3/mod.rs`](../src/verify_m3/mod.rs) + [`detours.rs`](../src/verify_m3/detours.rs) | `7,295L` / `291.4 KB` | `5,765L` prod + `1,530L` test | Cold | Cold retained verifier; inline test bloat (`1,530L`) |
| [`scripts/check_retained_baselines.py`](../scripts/check_retained_baselines.py) | `2,128L` / `84.8 KB` | Monolithic single script | Every `S3`/`S4` | **High** (registering `m4c` + `m5` suites) |
| [`docs/foundational_research_charter_v3.md`](foundational_research_charter_v3.md) | `530L` / `68.4 KB` | **`> 46,080 B` `read_file` cap** | Repeated | Causes `46 KB` byte-truncation loops |

### 1.2 Anti-Fragmentation Design Principle

Do **not** micro-split files into dozens of `100–250`-line fragments (which increases cross-file hops and turns $N$). Target **cohesive `500–1,400`-line production domain modules**, **sibling `tests.rs` files** (`#[cfg(test)] mod tests;` keeping production files `100%` test-free), and **`<= 40 KB` active Markdown docs** with cold historical tables moved to `docs/archive/`.

---

## 2. Dead-Code Removal, Intermediate-JSON Hygiene & Harness/Guard Unification

Per [repo-common.md](instructions/repo-common.md) §Requirements and Rule 6:

1. **Delete Closed-Milestone Exploratory Scaffolding (After M4c `S4` Closeout):**
   - Delete any temporary M4c exploratory CLI hooks or census-only helpers added during M4c Phases 1–3 that are not called by registered `verify-m4c`, `tests/m4c_*.rs`, or `docs/retained_baselines.json`.
   - Audit [`src/verify_m4b/explore.rs`](../src/verify_m4b/explore.rs) (`1,462L` / `60.7 KB`): retain only the summary types and helpers actually imported by [`src/verify_m4b/verify.rs`](../src/verify_m4b/verify.rs) (moving shared summary structs cleanly into `src/verify_m4b/summary.rs` or `src/harness/`) and delete any unreferenced M4b exploratory-only functions and duplicate tests.
   - Verify [`src/lib.rs`](../src/lib.rs) and [`src/main.rs`](../src/main.rs) expose **zero** `explore-*`, `census-*`, or `pilot-*` subcommands (only canonical `verify-m2a`, `verify-m2b`, `verify-m3`, `verify-m4a`, `verify-m4b`, `verify-m4c`).
2. **Unify the `14` Duplicated Holdout-Guard Definitions Onto Canonical [`src/stats.rs`](../src/stats.rs):**
   - Currently `6` files define parallel holdout wrappers/constants (`check_m2a_seed_range_holdout`, `check_m2b_seed_range_holdout`, `check_m3_seed_range_holdout`, `check_m4a_seed_range_holdout` + `VERIFY_M4A_HOLDOUT_BANKS`, `check_m4b_seed_range_holdout` + `VERIFY_M4B_HOLDOUT_BANKS`, `check_explore_m4a_seed_range_holdout`).
   - Route every `verify-m*` CLI entry point directly through [`src/stats.rs`](../src/stats.rs) (`HOLDOUT_BANKS` + `check_milestone_seed_range`), keeping at most thin re-exports where existing `tests/cli.rs` imports a symbol — eliminating split-brain holdout lists while preserving `100%` of permanent `allow_with_flag: false` closures.
3. **Canonical `docs/evidence/` Hygiene:**
   - Keep **only** canonical closeout receipts (`retained_baselines_closeout*.json`), pre-milestone refactor handoff receipts (`retained_baselines_pre_m*_refactor.json`), single-shot holdout receipts (`verify_*_holdout*.json`), replayable witness JSONs (`reusable_axiom_*_witness.json`), `m3_v2/verdict.json`, and concise `phase5_holdout_attainment.md` summaries.
   - Confirm zero intermediate `*_smoke*`, `*_dev*`, `*_conf*`, `*_char*`, or `*_pre_s3*` JSONs exist in `docs/evidence/m4c/` at M4c closeout.
4. **Keep All `src/verify_m*` at Top-Level `src/`:** Never relocate `src/verify_m2a`..`src/verify_m4c` out of top-level `src/` (`repo-common.md` §Requirements).

---

## 3. Concrete Module, Inline-Test, Script & Hot/Cold Doc Decomposition

### 3.1 Core Rust Engine & Harness Splits (M5 Hot Path — `500–1,400L` Prod Modules)

| Target | Current Layout | Proposed Cohesive Layout (Zero Public API Breakage via `pub use`) | Expected Peak-Read Reduction |
| :--- | :--- | :--- | :--- |
| **`src/structural/proof_checker/`** | `proof_checker.rs` (`2,599L` prod + `1,112L` inline tests) | `mod.rs` (types, `ProofBudget`, `EquivalenceProofCertificate`, `~450L`), `symbolic.rs` (bit-vector / state-relation verifier, `~900L`), `isomorphism.rs` (`DR #61` $O(\|V\|+\|E\|)$ `ProvenIsomorphic` + register mapping, `~850L`), `verify_calls.rs` (Level-2 hierarchical expansion audit, `~450L`), sibling `tests.rs` (`1,112L`, excluded from prod reads) | **`3,711L` $\to$ `450–900L` (`-76%`)** |
| **`src/metrics/mdl/`** | `mdl.rs` (`2,776L` prod + `485L` inline tests) | `mod.rs` (`MdlBreakdown`, `NullCalibratedMdlError`, circuit allocation, `~750L`), `epistemic.rs` (epistemic trace & conservation, `~650L`), `palette.rs` (`MacroDef`, `HierarchicalMacroBody`, `Palette`, `AxiomLibrary`, `~1,350L`), sibling `tests.rs` (`485L`) | **`3,261L` $\to$ `650–1,350L` (`-59%`)** |
| **`src/structural/promotion/`** | `promotion.rs` (`2,187L` prod + `358L` inline tests) | `mod.rs` (telemetry, `FourTermMdlLedger`, `PromotionArchive`, `~650L`), `gates.rs` (Charter §4.3 four-gate evaluator + grounded-cone guard, `~900L`), `commit.rs` (atomic promotion & retirement execution, `~650L`), sibling `tests.rs` (`358L`) | **`2,545L` $\to$ `650–900L` (`-65%`)** |
| **`src/structural/surgery/editable/`** | `editable.rs` (`1,913L` prod + `728L` inline tests) | `mod.rs` (`EditableCircuit` core + `MarginalDebtLedger`, `~950L`), `macro_splice.rs` (`splice_macro_call_motif`, persistent `AxiomLibrary` remap/retire, `~950L`), sibling `tests.rs` (`728L`) | **`2,641L` $\to$ `~950L` (`-64%`)** |
| **`src/structural/growth/motifs/`** | `motifs.rs` (`2,323L` prod) | `mod.rs` (`CandidateMotif` enum + shared scoring, `~750L`), `level0.rs` (Level-0 combinational/delay motifs, `~800L`), `macro_calls.rs` (`CandidateMotif::MacroCall` wake screening & binding, `~770L`) | **`2,323L` $\to$ `~770L` (`-67%`)** |
| **`src/env/tiers/`** | `tiers.rs` (`1,881L` prod + `444L` inline tests) | `mod.rs` (`GeneratorError`, `GeneratorConfig`, shared ops, `~650L`), `spatial_ca.rs` (`SpatialCaRule` / `T3a`), `tier_gen.rs` (`TierGenerator` + multi-channel products, `~1,000L`), sibling `tests.rs` (`444L`) | **`2,325L` $\to$ `650–1,000L` (`-57%`)** |
| **`src/harness/t4_tasks/`** | `t4_tasks.rs` (`2,198L` prod) | `mod.rs` (`T4Family`, `T4Regime`, registry, `~650L`), `generators.rs` (`T4EnvGenerator` & composed states, `~900L`), `specs.rs` (`T4SubTaskSpec`, `T4TaskPairSpec`, census outcomes, `~650L`) | **`2,198L` $\to$ `650–900L` (`-59%`)** |
| **`src/harness/transfer_runner/`** | `transfer_runner.rs` (`1,834L` prod) | `mod.rs` (outcomes, `CommonEvalStream`, hoisting, `~900L`), `summary.rs` (`T4TaskCharSummary` aggregation & gate telemetry, `~930L`) | **`1,834L` $\to$ `~900L` (`-51%`)** |
| **Inline Test Extraction (Other Hot/Cold Files)** | `learner/{mod,wake}.rs` (`784L` test), `stats.rs` (`434L` test), `verify_m3/{mod,detours}.rs` (`1,530L` test), `verify_m4b/{verify,proof}.rs` (`998L` test) | Move inline `#[cfg(test)]` blocks verbatim to sibling `*_tests.rs` / `tests.rs` files (`#[cfg(test)] mod tests;`) with zero assertion edits. | Removes **`~6,400L`** of inline tests from production reads |

### 3.2 Script Modularization (`scripts/check_retained_baselines.py`: `2,128L` $\to$ Package)

Split [`scripts/check_retained_baselines.py`](../scripts/check_retained_baselines.py) (`84.8 KB`) into a thin CLI entry point (`scripts/check_retained_baselines.py`, `~300L` re-exporting all public functions so `test_check_retained_baselines.py` and external callers remain `100%` backward-compatible) backed by `scripts/baseline_checks/`:

- `scripts/baseline_checks/provenance.py` (`fnv1a_128_hex`, `source_tree_fnv1a128`, `cargo_lock_fnv1a128`, `collect_live_provenance`, `_validate_provenance`)
- `scripts/baseline_checks/stats_audit.py` (`binomial_lower_tail_p_value`, `clopper_pearson_lower_bound`, `_validate_multi_bank`, `_validate_task`, `_validate_stratum`, `_validate_tail_metrics`)
- `scripts/baseline_checks/legacy_m3.py` (`_validate_m3_*` helpers, `~510L` isolated from M4+/M5 edits!)
- `scripts/baseline_checks/suite_runner.py` (`validate_suite_report`, `_validate_h6_decision`, `_validate_arm_audit`, `bindings_requiring_disposition`)

### 3.3 Hot/Cold Documentation Slimming (`<= 40 KB` Active Docs, Zero `46 KB` Truncations)

| Doc | Current Size | Action (Preserving All Normative Charter §§0–10 Text) | Target Size |
| :--- | ---: | :--- | ---: |
| [`docs/foundational_research_charter_v3.md`](foundational_research_charter_v3.md) | `68.4 KB` (`530L`) | Move non-normative **§11 Foundational Reading & Intellectual Lineage** (`5.6 KB`) to `docs/archive/charter_intellectual_lineage.md` (with 1-line link) and compress completed `M0`–`M4c` milestone attainment paragraphs in §7 (`10.9 KB`) to crisp 2-line ledger entries pointing to `research_record.md` / `docs/archive/research_record_m0_m4b.md`. Keep §§0–6, §§8–10, and active `M5`–`M6` specs verbatim. | **`~44–45 KB` (`< 46,080 B` single-read cap!)** |
| [`docs/parameter_inventory.md`](parameter_inventory.md) | `41.9 KB` (`529L`) | Archive retired M4b/M4c exploratory changelog notes to `docs/archive/parameter_changelog_m2_m4c.md`, keeping active M2a–M4c/M5 parameter rows concise. | **`<= 36 KB`** |
| [`docs/decision_records.md`](decision_records.md) | `18.9 KB` (`17L`, `1,114 B/L`) | After M4c `S4` closeout, archive full text of closed M4c execution `DR #60`–`#62` to `docs/archive/decision_records_m4c.md` (keeping 1-line stubs in `decision_records.md` and full active `DR #63+`). | **`<= 10 KB`** |
| Completed M4c Plan | `43.5 KB` | Archive [`docs/milestone_4c_plan.md`](milestone_4c_plan.md) $\to$ `docs/archive/milestone_4c_plan.md` once M4c reaches `S4`, leaving only `docs/milestone_5_plan.md` active. | `0 KB` in hot `docs/` |

---

## 4. Governance & Skill Conflict Resolution Matrix

Every potential conflict between this refactoring plan and existing repository rules, scripts, digests, or skills is resolved explicitly below so execution has **zero friction**:

| Rule / Check / Skill | Potential Conflict | Considered Resolution (Zero Contradiction) |
| :--- | :--- | :--- |
| **`source_tree_fnv1a128` digest ([`check_retained_baselines.py`](../scripts/check_retained_baselines.py#L103))** | Refactoring `src/**/*.rs` changes `source_tree_fnv1a128`, whereas archived M3/M4a/M4b/M4c holdout JSONs record older digests. | **Already aligned in [repo-common.md](instructions/repo-common.md) Rule 6:** Archived `S3` holdout JSONs are immutable historical receipts for their commit SHA, *never* a freeze on refactoring `src/`. Re-certify behavior-preserving refactors via bit-identical `tests/golden_traces.rs` + `python3 scripts/check_retained_baselines.py --require-clean --rebuild` (on non-holdout retained suites) without ever re-running consumed holdouts, saving `docs/evidence/m4c/retained_baselines_pre_m5_refactor.json`. |
| **`W3_HOLDOUT` in [`swarm_watchdog.py`](../scripts/swarm_watchdog.py#L702)** | Phase `R5` unifies duplicated holdout wrappers (`check_m2a_seed_range_holdout`..`VERIFY_M4B_HOLDOUT_BANKS`), touching `HOLDOUT_BANKS` / `allow_with_flag` identifiers and triggering `[W3_HOLDOUT]`. | **Explicit authorization:** `@coordinator` explicitly includes `"allow_with_flag"` / `"HOLDOUT_BANKS"` authorization in the `R5` brief on the board (which `swarm_watchdog.py:336` already recognizes in `auth_tokens`), and `verifier-r5` audits the diff line-by-line verifying every closed range stays `allow_with_flag: false` + `cargo test --locked --test cli`. |
| **`golden_traces.rs` ([repo-common.md](instructions/repo-common.md) Rule 4)** | Splitting `proof_checker`, `mdl`, `promotion`, `editable`, `motifs`, `tiers` must not alter any deterministic trace or RNG order. | **Zero behavior change:** Every `R1`–`R5` phase is purely structural (`pub use` re-exports, verbatim code moves). `verifier-r*` runs `cargo test --locked --test golden_traces` bit-identically with zero re-blessing. |
| **`arkhe-orchestrator` §1.1 pre-flight timing** | [arkhe-orchestrator/SKILL.md](../.agents/skills/arkhe-orchestrator/SKILL.md) §1.1 checks for `docs/pre_m*_refactoring_plan.md` before Phase 1 of the *upcoming* milestone. | **Named `pre_m5_refactoring_plan.md` with explicit Timing Guardrail banner:** Does not block M4c Phases 4–5; automatically triggers at M5 startup pre-flight right after M4c `S4` closeout. |
| **`analyze_swarm.py` prunable evidence heuristic** | `analyze_swarm.py` currently flags `retained_baselines_pre_m*_refactor.json` as prunable intermediate JSON, conflicting with `milestone_4c_plan.md` §2.1 (`DO NOT DELETE`). | **Update `analyze_swarm.py` in Stage A** to recognize `retained_baselines_pre_m*_refactor.json` as canonical handoff receipts alongside `retained_baselines_closeout*.json`. |
| **`docs/foundational_research_charter_v3.md` Charter-Core Invariants** | Charter §§0–1 are immutable without Principal Investigator approval (`repo-common.md` Rule 7). | **Strictly untouched:** Phase `R0` touches *only* non-normative §11 (moving reading list to `docs/archive/` with a link) and completed `M0`–`M4c` status paragraphs in §7, leaving §§0–6 and §§8–10 byte-for-byte intact. |

---

## 5. Commit-Bounded Execution Phases (`R0`–`R6`, Post-M4c `S4` Closeout)

Every phase is sized for a single fresh **`gemini-4-hydrogen-high`** worker (`< 180K` context, `0` compactions, using `codegraph explore -p /workspaces/arkhe --max-files 3`) $\to$ direct `git merge --ff-only && codegraph index` $\to$ fresh diff-first verifier (`<= 120K` target, `150K` ceiling):

| Phase | Scope & Deliverables | Pre-Commit Worker Gate | Verifier Gate |
| :---: | :--- | :--- | :--- |
| **`R0`** | **Hot/Cold Doc Slimming & M4c Plan Archival:** Move Charter §11 to `docs/archive/charter_intellectual_lineage.md` & tighten closed M0–M4c §7 summaries (`< 46 KB`); archive closed M4c plan, `DR #60`–`#62`, and parameter changelog; verify zero non-canonical JSONs in `docs/evidence/`. | `check_doc_links.py`, `markdownlint-cli2`, empty `git diff -- src/` | Diff-first doc & Charter §§0–1 invariance audit (`0` Rust changes). |
| **`R1`** | **Split `proof_checker/` & `metrics/mdl/`:** Decompose `proof_checker.rs` (`3,711L`) into `proof_checker/{mod,symbolic,isomorphism,verify_calls,tests}.rs` and `mdl.rs` (`3,261L`) into `metrics/mdl/{mod,epistemic,palette,tests}.rs` with `pub use` parity. | `cargo test --locked --lib`, `fmt --check`, `clippy -D warnings` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R2`** | **Split `promotion/`, `surgery/editable/` & `growth/motifs/`:** Decompose `promotion.rs` (`2,545L`), `editable.rs` (`2,641L`), and `motifs.rs` (`2,323L`) + extract inline tests from `learner/{mod,wake}.rs` into sibling `tests.rs` files. | `cargo test --locked --lib`, `fmt --check`, `clippy -D warnings` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R3`** | **Split `env/tiers/`, `harness/t4_tasks/` & `harness/transfer_runner/`:** Decompose `tiers.rs` (`2,325L`), `t4_tasks.rs` (`2,198L`), and `transfer_runner.rs` (`1,834L`) into cohesive `650–1,000L` submodules. | `cargo test --locked --lib`, `--test m4c_tasks --test m4c_transfer`, `fmt`, `clippy` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R4`** | **Extract Inline Tests From `stats.rs` & Retained `verify_m*` + Prune Dead Explore Scaffolding:** Extract `~2,960L` of inline `#[cfg(test)]` blocks from `stats.rs`, `verify_m3/{mod,detours}.rs`, and `verify_m4b/{verify,proof}.rs` to sibling `*_tests.rs`; prune any unreferenced M4b/M4c exploratory-only helpers while keeping all `src/verify_m*` at top-level `src/`. | `cargo test --locked --lib`, `--test cli`, `fmt`, `clippy` | Full `cargo test --locked && cargo test --locked --test golden_traces` (bit-identical). |
| **`R5`** | **Unify Holdout-Guard Wrappers (`14` $\to$ Canonical `src/stats.rs`) & Modularize `scripts/check_retained_baselines.py`:** Route `verify_m2a`..`verify_m4c` / `sleep_runner` directly through `src/stats.rs` `check_milestone_seed_range` (preserving every `allow_with_flag: false` seal); split `check_retained_baselines.py` (`2,128L`) into `scripts/baseline_checks/*` with full re-export compatibility. | `cargo test --locked --lib`, `--test cli`, `python3 -m unittest discover -s scripts -p "test_*.py"`, `fmt`, `clippy` | Full `cargo test --locked && cargo test --locked --test golden_traces` + holdout-seal audit. |
| **`R6`** | **Pre-M5 Retained-Baseline Re-Certification Receipt:** Run `python3 scripts/check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m4c/retained_baselines_pre_m5_refactor.json`, inspect via `scripts/inspect_verify_json.py --tails`, update `docs/research_record.md` with receipt pointer, run `codegraph index`. | `check_retained_baselines.py --require-clean --rebuild`, `inspect_verify_json.py`, `check_doc_links.py`, `markdownlint-cli2` | Confirm `all_passed: true`, `git_dirty: false`, `excluded_cases == 0`, `sprout_blocked_max_nodes == 0`, all `6` suites (`m2a`–`m4c`) green, ready for M5 Phase 1. |
