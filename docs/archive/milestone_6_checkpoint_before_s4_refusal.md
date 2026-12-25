# Milestone M6: resume checkpoint before the `S4` refusal

Moved from the [M6 execution document](../milestone_6_execution.md), section 6, on 2026-12-25, after Level 2 refused the first `S4` request. Superseded by the
checkpoint there. Verbatim, headings one level down; only relative link targets changed.

### 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-25, `main` = `c3c93c0` plus this docs commit. **Phases 0a-5 are closed; Phase 7 (holdout and closeout) has begun. The one `M6a` holdout run passed; its bank is spent and sealed. This is not `S4`. Next: §6.3.**

#### 6.1 Status

Files are in `scratchpad/m6/`. Governing ruling: `chief_verify_m6_holdout_ruling.md`.

- **Step 1: PASS on `283ac86`** (`handback_m6-63-step1.md`). It predates the seal, which changed `src/`.
- **Audit A: PASS at `b5472c0`** (`handback_m6-holdout-seal-audit.md`). Level 1 seal review: `handback_senior-m6-seal-review.md`.
- **Run R: once, exit 0**, at `3f31dac` (`handback_m6-holdout-run.md`). Files `verify_m6_holdout_s60400.*`, SHA-256:
  - `.json` `285ca3b9a9bd3adffac3d6241c31ae327503d59eedd22590534bd89350d2fd45`
  - `.jsonl` `b3e42aef81fdc21c58e187e168405a60b089d31f3bab870f0178931b7356da8c`
  - `.log` `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`
  - `.exit` `19eaf43821a7660ec323a87c8457bf74823beb296c39f5e01aa8a683aa50f061`
- **Seal `b5472c0`: merged** (fast-forward).
- **Judge J: PASS** (`handback_m6-holdout-judge.md`).
- **Nothing owed by** `m6-63-step1`, `m6-seal-audit`, `m6-holdout-run`, `m6-holdout-judge`, `senior-m6-seal-review`, `senior-m6-s4-request-sha` (`handback_senior-m6-s4-request-sha.md`), `senior-m6-ckpt-s4` (`b4c31a0`) or `senior-m6-ckpt-s5` (this commit): these answer any `RESUME_STALE` line. Do not redispatch them.
- **Archive: on `main`** at `c3c93c0`, two files (User-approved one-time freeze exception); same files on branch `m6-holdout-archive` at `6e7c252`. Its worktree's "1 unmerged commit" is intended and is not steward work: do not merge, remove or edit it.
- **[`S4` request](../evidence/m6/s4_request_m6a.md): drafted**, cites the archive at `c3c93c0`. Not yet sent to Level 2.
- **`M6b` (`C4`, `G6.5`): not started**; needs its own plan and banks (71.11).

#### 6.2 Standing rules

- **Never rerun the holdout or diagnose on its seeds.** Never delete the full JSON.
- **On `main`:** only Markdown under `docs/` may change until Level 2 lifts the freeze.
- **Every result carries the limits** in the `S4` request, section 2, with the corrections in section 3. Never say that `G6.2` or `G6.2b` passed, or claim H10 under noise. Never pool the runs.
- Keep branches `m6-phase4b-removal-fix` (§4.5) and `m6-holdout-archive`.

#### 6.3 Next dispatch

1. **Coordinator:** send the `S4` request to the Chief Scientist. **Level 2:** rule on the [`S4` request](../evidence/m6/s4_request_m6a.md) (six questions, its section 5). `S4` itself waits for the items in its section 6.

Earlier checkpoint: [archive](milestone_6_checkpoint_before_s4_request.md).

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.`
