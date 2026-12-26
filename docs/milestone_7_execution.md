# Milestone M7a: Execution

**Status:** `User approved 2026-12-26; D1-D10 ruled in DR #74`. Science, gates, files and reasons are in the [plan](milestone_7_plan.md); this document tracks status only.

## 1. Phase table

Suite-hours use pre-lowering speed ([plan §7](milestone_7_plan.md#7-phases-checks-and-cost)).

| Phase | Deliverable | Depends on | Suite-hours | Status | Evidence |
| :---: | :--- | :--- | ---: | :--- | :--- |
| **0** | Seeds, counter telemetry, inventory headroom | Plan sign-off (met) | 0 | Done, verifier `PASS` | `64c9225` |
| **1** | Feasibility census C1-C5, reference reports | 0 | 1.38 (0.666 used) | Done, verifier `PASS`; C1-C3 ruled in [DR #75](decision_records.md#dr-75) | `3ac9b7e`, [census](evidence/m7/phase1_feasibility_census.md) |
| **2** | 2a lowering and 2c exact evidence-lock speed-up (`G7a.1`); 2b deferred | 1; User resumes the run | 1.14 | Not started | - |
| **3** | Macro-atomic credit (`G7a.2`), replay reserve | 2; D2 | 0.87 | Not started | - |
| **4** | Event-driven search (`G7a.3`) | 3; D3, D4, D10 | 1.14 | Not started | - |
| **5** | Scaling curves, period and node laws (`G7a.4`) | 4; D10. D5, D6 and the gate lock come at its end | 1.64 | Not started | - |
| **6** | `verify-m7a`, development, confirmation, seal, strict pass | Gate lock after 5; D8 | 6.61 | Not started | - |
| **7** | `S3`, single-shot holdout, `S4` | 6 | 0.30 | Not started | - |
| | **Total** | | **13.08** | | |

One commit per phase, except: Phases 0 and 1 are separate commits in one merge, with one verifier and one full `cargo test`; Phase 2 has two commits, one merge, one gate; the Phase 5 default switch and the Phase 6 seal are their own commits.

## 2. Resume Checkpoint

The coordinator reads only this section; Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-26. **M7a Phases 0 and 1 are done and verified. No phase is in progress.** The User's stop after Phase 1 stands: **dispatch nothing until the User resumes the run.**

- **State, on `main`:** Phase 0 `64c9225`, census code `3ac9b7e`, verifier `PASS` at `dc4cc5a`; census record `a1ac281`; DR #75 `26da55f`. Do not rerun any of it.
- **Read:** [census C1-C5](evidence/m7/phase1_feasibility_census.md); [DR #75](decision_records.md#dr-75), which governs where it differs from the [plan](milestone_7_plan.md) or DR #74.
- **Next, once the User resumes:** Level 1 writes the Phase 2 brief from the plan, DR #74 and DR #75. Scope: 2a plus 2c (the exact evidence-lock speed-up, moved forward from Phase 4); 2b is deferred. One merge, one gate run.
- **C3 ancestry flag:** open; does not hold Phase 2. The fixed probe up to `N` = 256 (DR #75.2) runs after the Phase 2 merge and before the Phase 5 sweep.
- **Phase 5:** opens with a probe of why the learner keeps too-short rings; one D5 period-law clause is replaced (DR #75.3). Level 1 drafts a new node law before the sweep. The laws and the gate lock are still to be ruled, at the end of Phase 5.
- **Claim limits:** M7a may not claim compiled or SIMD execution, and may not claim that Arkhe learns periods up to 32.
- **Evidence:** raw reports and the reference binary exist only in `/workspaces/arkhe/scratchpad/m7/` (ignored by git). **Do not clean that directory.** Phase 2 needs `ref_m5_dc4cc5a.json`, `ref_m6_dc4cc5a.json`, `ref_dc4cc5a/` and `arkhe_ref_dc4cc5a` from it; source digest `5002f2da72b01a54f874d0f1ae2a575d`.
- **Open for the User to know:** DR #75.1 narrows the M7a row of Charter v4 §6.2 (compiled/SIMD wording). The Chief Scientist did not edit the Charter.
- **`M6a`** is closed. `M6b` is open and follows M7a ([DR #73](decision_records.md#dr-73)).
- **Standing rules:** no holdout or confirmation seed; golden traces identical in Phases 0-3, re-blessed in Phases 4 and 5 only under D10; one strict pass, in Phase 6, after the seal commit.
