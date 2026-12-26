# Milestone M7a: Execution

**Status:** `User approved 2026-12-26; D1-D10 ruled in DR #74`. Science, gates, files and reasons are in the [plan](milestone_7_plan.md); this document tracks status only.

## 1. Phase table

Suite-hours use pre-lowering speed ([plan §7](milestone_7_plan.md#7-phases-checks-and-cost)).

| Phase | Deliverable | Depends on | Suite-hours | Status | Evidence |
| :---: | :--- | :--- | ---: | :--- | :--- |
| **0** | Seeds, counter telemetry, inventory headroom | Plan sign-off (met) | 0 | Done, verifier `PASS` | `64c9225` |
| **1** | Feasibility census C1-C5, reference reports | 0 | 1.38 (0.666 used) | Run, verifier `PASS`; C1-C3 wait for Level 2 | `3ac9b7e`, [census](evidence/m7/phase1_feasibility_census.md) |
| **2** | Bit-identical lowering (`G7a.1`), speed-up | 1; Level-2 rulings on census C1 and C3 | 1.14 | Held | - |
| **3** | Macro-atomic credit (`G7a.2`), replay reserve | 2; D2 | 0.87 | Not started | - |
| **4** | Event-driven search (`G7a.3`) | 3; D3, D4, D10 | 1.14 | Not started | - |
| **5** | Scaling curves, period and node laws (`G7a.4`) | 4; D10. D5, D6 and the gate lock come at its end | 1.64 | Not started | - |
| **6** | `verify-m7a`, development, confirmation, seal, strict pass | Gate lock after 5; D8 | 6.61 | Not started | - |
| **7** | `S3`, single-shot holdout, `S4` | 6 | 0.30 | Not started | - |
| | **Total** | | **13.08** | | |

One commit per phase, except: Phases 0 and 1 are separate commits in one merge, with one verifier and one full `cargo test`; Phase 2 has two commits, one merge, one gate; the Phase 5 default switch and the Phase 6 seal are their own commits.

## 2. Resume Checkpoint

The coordinator reads only this section; Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-26. **M7a Phases 0 and 1 are done and verified. Phase 2 is held:** the User ordered a stop here, and three census rows need Level 2.

- **State:** Phase 0 `64c9225`, census code `3ac9b7e`, both on `main`. Verifier `PASS` at `dc4cc5a`: full `cargo test`, golden traces identical, 0 differences in 8 suites. Do not rerun any of it.
- **Record:** [census C1-C5](evidence/m7/phase1_feasibility_census.md). Raw files and the reference binary: `scratchpad/m7/*_dc4cc5a*`; full tables: `scratchpad/m7/census_tables_dc4cc5a.md`.
- **Open for the Chief Scientist (`s2`), before Phase 2:**
  1. **C1 undecided** in `m5` (`f_upper` 0.148, `f_lower` 0.058) and `m6` (0.112, 0.064), threshold 0.107: full Phase 2, or 2a only?
  2. **C3 flag:** ancestry in `N`, last exponent 3.77 against degree 2, no named law.
- **Open for the Chief Scientist, before Phase 5:**
  1. **C2 mixed** in all four strata: raised limits fix period 8 everywhere, and 10 (`k`=2) and 12 (`k`=2 Noisy); they fail in the other payable cells. Does Phase 5 go on, and in what form?
  2. **D5** (period and node laws), with the gate lock at the end of Phase 5. Census C5 is a misfit, so Level 1 first drafts a node law sized by the task's circuit. Three raised-limit C2 runs also hit the node cap.
- **Next step:** the User decides when to go on. Then one Chief Scientist (`s2`) rules on C1, C2 and C3; after that Level 1 writes the Phase 2 brief from the plan, `DR #74` and those rulings.
- **Phase 2 references:** `scratchpad/m7/ref_m5_dc4cc5a.json`, `ref_m6_dc4cc5a.json`, `ref_dc4cc5a/` and `arkhe_ref_dc4cc5a`, source digest `5002f2da72b01a54f874d0f1ae2a575d`.
- **`M6a`** is closed. `M6b` is open and follows M7a ([DR #73](decision_records.md#dr-73)); census C4 informs it.
- **Standing rules:** no holdout or confirmation seed; golden traces identical in Phases 0-3, re-blessed in Phases 4 and 5 only under D10; one strict pass, in Phase 6, after the seal commit.
