# Milestone M7a: Execution

**Status:** `User approved 2026-12-26; D1-D10 ruled in DR #74`. Science, gates, files and reasons are in the [plan](milestone_7_plan.md); this document tracks status only.

## 1. Phase table

Suite-hours use pre-lowering speed ([plan §7](milestone_7_plan.md#7-phases-checks-and-cost)).

| Phase | Deliverable | Depends on | Suite-hours | Status | Evidence |
| :---: | :--- | :--- | ---: | :--- | :--- |
| **0** | Seeds, counter telemetry, inventory headroom | Plan sign-off (met) | 0 | Not started | - |
| **1** | Feasibility census C1-C5, reference reports | 0 | 1.38 | Not started | - |
| **2** | Bit-identical lowering (`G7a.1`), speed-up | 1, with no stop or re-scope result; no ruling needed | 1.14 | Not started | - |
| **3** | Macro-atomic credit (`G7a.2`), replay reserve | 2; D2 | 0.87 | Not started | - |
| **4** | Event-driven search (`G7a.3`) | 3; D3, D4, D10 | 1.14 | Not started | - |
| **5** | Scaling curves, period and node laws (`G7a.4`) | 4; D10. D5, D6 and the gate lock come at its end | 1.64 | Not started | - |
| **6** | `verify-m7a`, development, confirmation, seal, strict pass | Gate lock after 5; D8 | 6.61 | Not started | - |
| **7** | `S3`, single-shot holdout, `S4` | 6 | 0.30 | Not started | - |
| | **Total** | | **13.08** | | |

One commit per phase, except: Phases 0 and 1 are separate commits in one merge, with one verifier and one full `cargo test`; Phase 2 has two commits, one merge, one gate; the Phase 5 default switch and the Phase 6 seal are their own commits.

## 2. Resume Checkpoint

The coordinator reads only this section; Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-26. **The User approved the M7a plan. D1-D10 are ruled ([DR #74](decision_records.md#dr-74)). No phase has started.**

- **State:** planning only. No M7a code, test, baseline or seed run exists. The plan and this document are uncommitted.
- **Baseline:** source at `f67f27a`; later commits touch no `src/`, `tests/` or `Cargo.*`. The [M6 closeout pass](evidence/m6/retained_baselines_closeout.json) is valid for it. Do not rerun it.
- **`M6a`** is closed and nothing is owed for it. `M6b` is open and follows M7a ([DR #73](decision_records.md#dr-73)).
- **Open ruling:** only D5 (period and node laws), after Phase 5 with the gate lock. D4 and D7 differ from the first draft: briefs for Phases 2 and 4 follow `DR #74`. Census C2 judges payable periods only.
- **Next dispatch: Phases 0 and 1.** Level 1 writes one brief; one worker, one merge, one verifier, one full `cargo test`. After the census, go on to Phase 2 unless plan §4 gives a stop or re-scope result. Phase 0 first makes room in the parameter inventory, which is 4 bytes below its size limit.
- **Standing rules:** no holdout or confirmation seed; golden traces identical in Phases 0-3, re-blessed in Phases 4 and 5 only under D10; one strict pass, in Phase 6, after the seal commit.
