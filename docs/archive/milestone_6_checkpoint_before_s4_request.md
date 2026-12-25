# Milestone M6: resume checkpoint before the `S4` request

Moved from the [M6 execution document](../milestone_6_execution.md), section 6, on 2026-12-25, after the holdout run. Superseded by the checkpoint there.
Verbatim, headings one level down; only relative link targets changed.

### 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-25, code base `21e4e3b`, `F` = `283ac86`. **Phases 0a-5 are closed. Phase 6 is open. Level 2 allowed one `M6a` holdout run ([DR #71, part 5](../decision_records.md#dr-71-part-5)), only after the release items in section 5 of the run brief are on file. Next: §6.3.**

#### 6.1 Status

Files are in `scratchpad/m6/`. Ruling, which governs: `chief_verify_m6_holdout_ruling.md`. Run brief: `brief_verify_m6_holdout_FINAL.md`.

- **Condition 1: met.** The step 1 pass on `283ac86` stands (`handback_m6-63-step1.md`, `retained_strict_283ac86.json`); two devcontainer files are accepted by name. Conditions 2-6: met.
- **`m6-final-commit-verify`: closed, nothing owed.** Do not redispatch.
- **Compiler: `1.100.1`.** The container's `stable` is now `1.101.0`, which no pass covers. If `1.100.1` fails: Level 2, never `stable`.
- **Outcome counts:** the table in the [holdout request](../evidence/m6/holdout_request.md), section 4, supersedes the readiness ruling's section 8 counts (182, 165, 173 and range 5 to 28). Its `P-S(S-A)` column is a Level 1 count.
- **Confirmation, `20_800..=20_899`: passed**; sealed. No rerun, no diagnosis on its seeds.
- **`M6b` (`C4`, `G6.5`): not started**; needs its own plan and banks (71.11). Open for `S4`.
- **Archive** (`handback_s3-m6-archive-ruling.md`): after J, commit both JSON files on `m6-holdout-archive`, cut from `main` after the seal merge. `main`: Markdown only; JSON needs the user's OK after J.
- Keep branch `m6-phase4b-removal-fix` (§4.5). Earlier checkpoint: [archive](milestone_6_checkpoint_before_holdout_ruling.md).

#### 6.2 Standing rules

- **On `main`:** only Markdown under `docs/` may change; once the seal branch is cut, nothing until the seal merges.
- **State with every result:** in `C2` and `C3` Clean, `k1` and `k2`, 100/100 is not 100 independent cases (one outcome in all 200 development seeds).
- **Wording:** also the limits of 71.24 and 71.19; never that `G6.2` or `G6.2b` passed; never H10 under noise. Never pool the runs; tune nothing to seen rates.

#### 6.3 Next dispatch

1. Commit the docs edits.
2. Coordinator installs `1.100.1` (command: run brief, section 5). No container rebuild until the run ends.
3. Briefs written: `brief_m6_seal_worker.md` (sha256 `e7a29d92bc425e28d98728f4921560f1af4456d1a37f096f782754ced20742af`), `brief_verify_m6_seal_audit.md` (`2178b96b200f5fc2505b166a4c2fa18a0978e571124f0be8e3170ac1b221af1a`). Order: seal commit on `m6-seal-holdout` (`closeout`, then clear); A audits; R once; seal merge (`closeout`, then clear); J; Level 2 `S4`.
4. A audits the seal diff, the run brief and the environment.
5. R runs once, `closeout` inactive. Any start spends the bank.
6. Seal merge (`closeout`), before J.
7. J judges the saved files.
8. Level 2, for `S4`. A pass is not `S4`.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.`
