# Milestone M6: resume checkpoint before the `M6a` closure

Moved from the [M6 execution document](../milestone_6_execution.md), section 6, on 2026-12-26, after Level 2 approved `S4` for `M6a`. Superseded by the
checkpoint there. Verbatim; only relative link targets changed.

## 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-26, `main` = `f433122` plus this docs commit. **`M6a` is complete, pending `S4`. Items 1-6 of [`DR #72`](../decision_records.md#dr-72) are done; 7 and 8 are written. `S4` is not granted. Next: §6.3.**

### 6.1 Status

- **Code is final at `f67f27a`.** Later commits touch no `src/`, `tests/` or `Cargo.*`: `07e97f4` (closeout JSON) and `f433122` (merge of `process-pragmatism`), both authorized by the User.
- **Closeout pass: PASS at `f67f27a`**, 8 suites and golden traces, 0 excluded: [`retained_baselines_closeout.json`](../evidence/m6/retained_baselines_closeout.json). It closes `W7_BASELINE`; do not rerun it.
  Full `cargo test`: passed, as reported by the User; no log is on file.
- **Witness run: PASS at `f67f27a`** on `5_200..=5_299`, development seeds, not holdout evidence. Files in `scratchpad/m6/`; hashes in the attainment summary.
- **Written:** [attainment summary](../evidence/m6/phase7_holdout_attainment.md) and [second `S4` request](../evidence/m6/s4_request_m6a_second.md).
- **Three counters need a disposition** in that ruling (request, section 3).
- **Nothing owed by** any dispatch up to `senior-m6-paperwork`; this answers their `RESUME_STALE` lines. Do not redispatch them.
- **`M6b` (`C4`, `G6.5`) and M7: not started.** Their order is ruled at this `S4`.

### 6.2 Standing rules

- **Never run a holdout or confirmation seed.** Never delete the full holdout JSON, or the closeout and witness files in `scratchpad/m6/`.
- **Freeze:** only Markdown under `docs/` and the witness JSON may change until `S4` is ruled. No tests, baselines or seed runs are owed.
- **Every result carries the limits** in `DR #72`. Never pool the runs.
- Do not merge, remove or edit branches `m6-phase4b-removal-fix` and `m6-holdout-archive`.

### 6.3 Next dispatch

1. **One verifier:** the attainment summary's figures against the archive files it names. Wording or path faults are fixed without a second check; a wrong figure goes to Level 1.
2. **Chief Scientist, `S4`:** the second request.
3. **After approval:** the records in section 5 of the request. **Then stop: do not start `M6b` or M7.**

Earlier checkpoint: [archive](milestone_6_checkpoint_before_second_s4_request.md).
