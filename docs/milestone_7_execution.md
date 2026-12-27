# Milestone M7a: Execution

**Status:** `User approved 2026-12-26; D1-D10 ruled in DR #74`. Science, gates, files and reasons are in the [plan](milestone_7_plan.md); this document tracks status only.

## 1. Phase table

Suite-hours use pre-lowering speed ([plan §7](milestone_7_plan.md#7-phases-checks-and-cost)).

| Phase | Deliverable | Depends on | Suite-hours | Status | Evidence |
| :---: | :--- | :--- | ---: | :--- | :--- |
| **0** | Seeds, counter telemetry, inventory headroom | Plan sign-off (met) | 0 | Done, verifier `PASS` | `64c9225` |
| **1** | Feasibility census C1-C5, reference reports | 0 | 1.38 (0.666 used) | Done, verifier `PASS`; C1-C3 ruled in [DR #75](decision_records.md#dr-75) | `3ac9b7e`, [census](evidence/m7/phase1_feasibility_census.md) |
| **2** | 2a lowering and 2c exact evidence-lock change (`G7a.1`); 2b deferred | 1 | 1.14 (0.45 used) | Done, verifier `PASS`; `m5` faster, **`m6` slower** | `63da5ab`, `e6e8ac8`, [record](#2-phase-2-record) |
| **3** | Replay reserve, `G7a.2` report fields; macro-atomic credit postponed ([DR #76](decision_records.md#dr-76)) | 2; D2 | 0.87 (0.82 used) | Done, verifier `PASS` after one `FAIL` and a revert | `3a447f7`, `837740b`, [record](evidence/m7/phase3_record.md) |
| **4** | Event-driven search (`G7a.3`) | 3; D3, D4, D10 | 1.14 (about 1.1 used) | Done: gates `PASS`, `m5` **slower**. Two later code reads `FAIL`: one corrected, one ruled. Off by default from Phase 5 ([DR #77](decision_records.md#dr-77)) | `1104275`, [record](evidence/m7/phase4_record.md) |
| **5** | Scaling curves, period and node laws (`G7a.4`) | 4; D10. D5, D6 and the gate lock come at its end | 1.64 | Not started | - |
| **6** | `verify-m7a`, development, confirmation, seal, strict pass | Gate lock after 5; D8 | 6.61 | Not started | - |
| **7** | `S3`, single-shot holdout, `S4` | 6 | 0.30 | Not started | - |
| | **Total** | | **13.08** | | |

One commit per phase, except: Phases 0 and 1 are separate commits in one merge, with one verifier and one full `cargo test`; Phase 2 has two commits, one merge, one gate; the Phase 5 default switch and the Phase 6 seal are their own commits.

## 2. Phase 2 record

Base `882cd42`; 2a, the search clock split and the probe sizes are `63da5ab`, 2c is `e6e8ac8`. The verifier returned `PASS` at `e6e8ac8` (source digest `0118b782a3609f52f10ddbab982a0eaa`). Timed window: 2026-12-26, 16:43:05-17:23:34 UTC. Full tables: `scratchpad/m7/phase2_tables_e6e8ac8.md`.

**`G7a.1`: pass.** 0 differences and 0 new keys in all 8 suites against the saved Phase 1 reports; the `m6` binding trace is identical. Full `cargo test` passed, golden traces identical. Bindings are therefore unchanged, and `sprout_blocked_max_nodes` is 0.

**Speed: `m5` faster, `m6` slower.** One seed, 3 alternating pairs, ratio = old time / new time, so below 1 is slower.

| Suite | Wall, median (range) | CPU, median (range) |
| :--- | :--- | :--- |
| `m5` | 1.069 (1.041-1.364) | 1.047 (1.029-1.152) |
| `m6` | **0.957** (0.949-0.972) | **0.970** (0.954-0.972) |

- The new binary was slower in all three `m6` pairs. 2c gives identical results but no measured gain: the lock is still 58.5% of `m6` (3,033 s of 5,181 s).
- **Where the lock's time goes (added after Phase 3):** the Phase 2 worker timed it on one `m6` seed. In the first 200,000 lock calls the growth guard took **98.7 s**; the whole lock entry took about 114 s, over 838,656 calls. 2c does not touch the guard, so it could save little.
  - Limits: temporary instrumentation, since removed; the host was busy; one seed; the two figures cover different numbers of calls, so they give no exact share. No verifier checked them. Why `m6` became slower, rather than staying equal, is still not measured.
  - Source: final message of `agent-adb97b85a52dc2ad1`, session `92cd0118`, 2026-12-26 16:30 UTC. By order of the User it is not measured again.
- `m5` pair 1 is marked: its old-binary run was slow. The host sample just before `m5` pair 2, the median pair, showed the CPU 44% busy with no process to account for it. No pair was discarded.

**Search split** (share of the phase sum, which exceeds CPU time in both suites):

| Entry | `m5` | `m6` |
| :--- | ---: | ---: |
| Short lag | 52.2% | 5.6% |
| Deep lag | 16.3% | 7.9% |
| Stage 3 | 3.9% | 6.1% |
| Excision | 3.8% | 0.2% |
| Ring | 2.0% | 0.1% |
| Node evaluation, whole run (upper estimate) | 14.9% | 10.1% |
| The same without the sensitivity snapshot | 9.1% | 6.3% |

**2b stays deferred.** DR #75.1 sends it back to Level 2 only if node evaluation reaches 10.7% in both suites. `m6` stays below in both versions, by 0.6 points in the higher one. 2b waits for the first later milestone whose profile shows that share.

**Ancestry probe (DR #75.2): no flag, so closed by the rule fixed there. Cause not found.** Exponents in `N` over the doublings from 8 to 256:

| Part | Time exponents | Last evaluation-count exponent |
| :--- | :--- | ---: |
| Ancestry | 0.95, 1.13, 1.45, 3.93, 1.80 | 2.00 |
| Sensitivity | 1.19, 1.75, 1.84, 1.92, 1.99 | 1.99 |

- The jump at `N` = 128 is still there. Ancestry costs 2.23 ns per evaluation at 128 and 1.95 at 256, but 0.50 at 120 and 0.51 at 136.
- **Sensitivity along `N`, open to watch:** not flagged here (last exponent 1.99, degree 2). In the quiet repeats of the old binary, `N` up to 128, it was flagged in 2 of 3 (last exponents 1.91, 2.19, 2.04), and ancestry in 3 of 3. No verifier checked those repeats (`scratchpad/m7/quiet_rerun_dc4cc5a/README.md`). The two results are not reconciled.

**Suite hours:** gate 0.45 (planned 1.14); paired timing 0.20; probe 3.4 s. Phases 2 and 3 together are planned at 2.01.

**Files** in `scratchpad/m7/`, uncommitted: `phase2_tables_`, `compare_p02_`, `pairs_p02_`, `host_p02_`, `cargo_test_`, `c3_probe_`, `profile_m5_`, `profile_m6_`, `p02_m5_`, `p02_m6_`, `p02_` and `arkhe_p02_`, each followed by `e6e8ac8`; `timed_p02.start` and `timed_p02.end`. SHA-256 of the tables file: `ac64be4986f5515eb16aa0b7f81009ea30fa7e5ae057f86787d259ace227296d`.

## 3. Resume Checkpoint

The coordinator reads only this section; Level 1 keeps it `<= 3 KB`.

**Checkpoint:** 2026-12-27. **M7a Phases 0 to 4 are done. Stop here by order of the User; Phase 5 needs a new order.** Files named below without a path are in `/workspaces/arkhe/scratchpad/m7/`.

- **State, on `main`:** code `1104275`. `G7a.3` and all earlier gates pass, but `m5` is slower (old/new 0.617 wall, 0.761 CPU). [Phase 4 record](evidence/m7/phase4_record.md).
- **Ruled, [DR #77](decision_records.md#dr-77):** event-driven search goes **off by default** for the rest of M7a. The code still has it on.

**When the User orders Phase 5:** a Senior Scientist briefs one worker, two commits, before any Phase 5 run:

1. Revert `ebadd8a` with its test change; keep `cb9ac43`, 2c and the tables. Golden traces unchanged; the source digest equals that of `arkhe_p04_off_1104275`. Compare Phase 5 with the `837740b` reports, never with the switch-on ones.
2. Scripts only: print the `m4b` consolidation counter.

Then the probe of too-short rings (DR #75.3) and a new node law from Level 1, both before the sweep.

**Open items:**

- If clean `T4:UnrelatedControl:k1` (`G4C.5`) flips again, return to Level 2; do not tune.
- Before `S4`: dispositions for `gate_rejected_unpaid` and the `m4b` consolidation counter.
- Before event-driven search can return: the four conditions of DR #77, the copied `m4b` arms (`paired_runner.rs:958`), and two verifier checks (`brief_m7a_p04_verifier_flips.md`, `brief_m7a_p04_verifier_caps.md`).
- Before macro-atomic credit returns: the two questions in [DR #76](decision_records.md#dr-76).
- 2b stays deferred (DR #75.1); 2c stays. Watch sensitivity along `N` in the sweep.

**Standing rules:**

- No claim that event-driven search saves time, or of macro-atomic credit, compiled or SIMD execution, or learning of periods up to 32.
- No holdout or confirmation seed. One strict pass, in Phase 6. Golden traces may be re-blessed only in Phase 5, under D10.
- **Do not clean `scratchpad/m7/`**; do not delete branches `archive/m7a-p03b` and `m7a-p04-no2c`.
- `M6b` is open and follows M7a ([DR #73](decision_records.md#dr-73)).
