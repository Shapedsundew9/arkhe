# Milestone M6: resume checkpoint before the second `S4` request

Moved from the [M6 execution document](../milestone_6_execution.md), section 6, on 2026-12-26, after the closeout pass and the witness run. Superseded by the
checkpoint there. Verbatim; only relative link targets changed.

## 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-25, `main` = `578ea2d` plus this docs commit. **Phases 0a-5 are closed; Phase 7 is open. The `M6a` holdout evidence is accepted, but Level 2 refused `S4` on the first request ([`DR #72`](../decision_records.md#dr-72)): sign-off evidence is incomplete. Next: §6.3.**

### 6.1 Status

Files are in `scratchpad/m6/`. Governing ruling: `handback_chief-m6-s4.md`.

- **Holdout:** run once, sealed (`b5472c0`), archived on `main` (`c3c93c0`). Hashes: [earlier checkpoint](milestone_6_checkpoint_before_s4_refusal.md).
- **[First `S4` request](../evidence/m6/s4_request_m6a.md): answered.** Do not edit or resend it.
- **Gating work:** the User approved starting with the pin and the lint fix. `clippy` and `rustfmt` are installed on `1.100.1`; whether the code passes clippy there is unknown. Report: `handback_senior-m6-gate-work.md`. No dispatch of §6.3 has started.
- **`W7_BASELINE`: open** until the closeout pass is on file. No strict pass covers the code since the seal.
- **Nothing owed by** `senior-m6-gate-work` (four briefs written) or `senior-m6-ckpt-gate` (this commit): these answer their `RESUME_STALE` lines. Do not redispatch them.
- **`M6b` (`C4`, `G6.5`): not started**; needs its own plan and banks (71.11).

### 6.2 Standing rules

- **Never run a holdout or confirmation seed.** Never delete the full holdout JSON.
- **Freeze on `main`:** lifted only for the four dispatches below, in separate commits, golden traces passing at each. Otherwise only Markdown under `docs/`.
- **`closeout`** covers only dispatches 3 and 4 and their merge. `golden_traces` and `size-budget` are not granted.
- **Every result carries the limits** in `DR #72`. Never pool the runs.
- Do not merge, remove or edit branches `m6-phase4b-removal-fix` and `m6-holdout-archive`.

### 6.3 Next dispatch

One at a time, in order, each from `main` after the previous merge and its `verifier:` checks:

1. **Compiler pin:** `brief_m6_gate_pin.md`.
2. **Lint and clippy fix:** `brief_m6_gate_lint.md`.
3. **Delete `explore-m6`, retire `5_000..=5_199`:** `brief_m6_gate_explore.md` (`closeout`).
4. **`m6` retained-baseline entry:** `brief_m6_gate_baseline.md` (`closeout`).

**Then owed, not briefed; the runs need the Chief Scientist's go-ahead:** the strict closeout pass and the one witness run, both on the final closeout commit. After them, Level 1 completes the records and drafts the second `S4` request (`DR #72`, items 5-8).

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.`
