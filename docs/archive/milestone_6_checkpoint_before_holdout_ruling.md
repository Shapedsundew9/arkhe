# Milestone M6: resume checkpoint before the holdout ruling

Moved from the [M6 execution document](../milestone_6_execution.md), section 6, on 2026-12-25. Superseded by the holdout ruling in
[DR #71, part 5](../decision_records.md#dr-71-part-5). Verbatim, headings one level down; only relative link targets changed.

### 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-25, code base `21e4e3b`, `F` = `283ac86`. **Phases 0a-5 are closed. Phase 6 is open. `S3` accepted the evidence for `M6a` (`C1`-`C3`) only ([DR #71, part 5](../decision_records.md#dr-71-part-5)). The holdout is NOT authorized: no seal, token, seed range or `verify-m6` run. Next: Level 2 rules on the [holdout request](../evidence/m6/holdout_request.md).**

#### 6.1 Status

Files are in `scratchpad/m6/`. Ruling, which governs: `chief_verify_m6_holdout_readiness.md`.

- **Step 1: PASS on `283ac86`** (verifier `m6-63-step1-283ac86`): 565 passed, 0 failed, 2 ignored; strict baselines passed, 0 excluded. Report `handback_m6-63-step1.md`; JSON `retained_strict_283ac86.json`, SHA-256 `e12b7a4f1caf562557a83bb392340cafbc98929057345d49b69e0027f27df077`. This resolves its `RESUME_STALE` line and the `RESUME_ACTION` line.
- **Condition 1: Level 2 decides whether that pass stands.** Since `283ac86`, `main` also changed `.devcontainer/devcontainer.json` and `.shared/devcontainer/docker-compose.shared.yml`, which §6.2 does not allow. No `src/` or `tests/` change; same source digest.
- **OWED: verifier `m6-final-commit-verify`** (dispatched 2026-12-25 11:50Z, killed, no verdict or JSON). Step 1 appears to cover it; its scope is not confirmed, so Level 2 decides. Do not redispatch it before that.
- **Conditions 2-6: met.** Dispositions confirmed (§2.1).
- **Confirmation, `20_800..=20_899`: passed** at `6c06db1`; sealed. No rerun, no diagnosis on its seeds.
- **`M6b` (`C4`, `G6.5`): not started and not next.** It needs its own plan and banks from Level 2 (71.11). Open for `S4`.
- Keep branch `m6-phase4b-removal-fix` (failed check `440e595`, §4.5).

#### 6.2 Standing rules

- **After `F`:** only Markdown under `docs/` may change on `main`; any other path voids the pass. Once the seal branch is cut, no commit to `main` until the seal merges.
- **New limit, with every result:** in `C2` and `C3` Clean, `k1` and `k2`, arm `I` gave one outcome in all 200 development seeds, so 100/100 there is not 100 independent cases.
- **Wording:** also the limits of 71.24; 71.19 for `G6.4`; never that `G6.2` or `G6.2b` passed; never H10 under noise. Never pool the runs; tune nothing to seen rates.

#### 6.3 Next dispatch

1. Done: step 1 (§6.1).
2. Done: the request, with the distinct-outcome table, and the draft brief `brief_verify_m6_holdout_DRAFT.md`. A fresh verifier runs it in the main checkout; a different fresh verifier judges.
3. **Next, Level 2:** rule on the request (five decisions, its section 1). No seal, token or holdout run before that ruling.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.`
