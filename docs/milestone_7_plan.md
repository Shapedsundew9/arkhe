# Milestone M7a: Faster Execution, Cheaper Accounting and Derived Scale Limits (`H11`, infrastructure) — Pre-Registration Plan

**Date:** 2026-12-26\
**Status:** `User approved 2026-12-26; D1-D10 ruled in DR #74`. Phases 0 and 1 are done; [DR #75](decision_records.md#dr-75) rules on the census and governs where this plan differs (Phases 2, 4 and 5, D5, `G7a.4`).\
**Scope:** `M7a` only. `M6b` and `M7b` need their own plans ([DR #73](decision_records.md#dr-73)).\
**Companion:** [execution document](milestone_7_execution.md) (phase status, Resume Checkpoint)\
**Charter links:** [Charter v4 §6.2](foundational_research_charter_v4.md#62-phase-ii-active-roadmap-charter-v4-m7m12), [parameter inventory](parameter_inventory.md), [research record §9](research_record.md#9-m6a-interventional-falsification-h10-on-c1-c3)

## 1. What M7a should prove

**In plain language.** Arkhe is about to be asked to learn larger worlds. Today it runs slowly, pays bookkeeping for the inside of parts it has already proved, keeps searching when there is nothing left to learn, and has two size limits that were picked by hand. M7a should show four things:

1. **Same answers, less time.** Compiled execution gives bit-identical results and identical logical work counts.
2. **Proved parts count as one part.** A verified macro is credited as one node, and the energy books still balance to $10^{-11}$ bits. Postponed by [DR #76](decision_records.md#dr-76); M7a does not claim it.
3. **No search without surprise.** A port that is locked at its noise floor stops searching and wakes when its predictions get worse, without learning less.
4. **Limits come from a law.** `max_ring_period = 6` and `max_nodes = 32` are replaced by formulas with no free constant, and cost curves against $K$, $N$, period and $k$ show whether larger problems are affordable.

**What would kill it** (Charter §6.2): lowering that cannot be made bit-identical; credit drift above $10^{-11}$ bits; or super-polynomial cost growth that no derived law removes. The third goes to Level 2 before `M7b`. If M7a is killed or split, the milestone order also returns to Level 2 (DR #73).

**What it does not claim:** anything about conditional sprouting or new primitives (`M7b`), active queries (`M6b`), `H10` under noise, or noise robustness (risk R1). Speed is reported, not gated. `H11` is not attained by M7a alone.

**Decision rights:** [scientific rules](instructions/scientific-integrity.md) 2, 4, 5 and 7. Every binding is reported and needs a disposition before `S4`.

## 2. Starting point, read from the code

| Fact | Where | Consequence |
| :--- | :--- | :--- |
| The evaluator is already a flat instruction list, but the sensitivity wiring and its buffers are rebuilt on every tick | `sensitivity.rs:474`, `sensitivity_tree.rs:13` | Caching by structure epoch is the first bit-identical gain |
| With macros active, each tick runs the atomic path, then the expanded path. The expanded wires are what credit reads | `surgery/editable/runtime.rs:45`, `learner/wake.rs:24` | Macros cost more time than no macros, and only the atomic step can be dropped. `m4b` and `m5` gate on the mismatch counter |
| At $k \le 8$, sensitivity depends only on the circuit and its wire values; no random draw | `sensitivity.rs:474` | Repeated states can reuse a stored result exactly |
| The 64-lane $k = 1$ evaluator has no caller | `substrate/eval.rs` | A ready base for batched counterfactuals |
| The compute cap counts logical node evaluations and reserves sensitivity work per remaining tick | `growth_bridge.rs:76` | Lowering cannot relax the cap; only less logical work can |
| When no ring is found up to period 6, the learner already tries periods up to $W_{\text{diag}}/2$, unmetered, only to count `ring_period_bound` | `growth/ring.rs:806` | The longer search is mostly already paid for in time |
| A ring of period $P$ needs $P + 1$ nodes, and the node check comes first | `growth/ring.rs:381` | Raising the period alone makes `max_nodes` bind and excludes cases. The two laws must be derived together |
| `sprout_blocked_max_nodes` counts a block only if no other candidate won | `growth/sprout.rs:935` | A zero count does not prove the cap never acted. Fix the telemetry first (Rule 3) |
| Sensitivity and the guided probe enumerate $2^k$ values | `sensitivity.rs:364`, `action_ops.rs:405` | Cost in $k$ is exponential by construction. See decision D6 |

## 3. Design

### 3.1 Lowering (Phase 2)

Two commits, one merge, one gate.

- **2a, remove repeated work:** cache wiring, node-evaluation counts and buffers per structure epoch; reuse the sensitivity result when the circuit and wire values repeat ($k \le 8$); run only the expanded step once the atomic one has been checked (D7). A reused result is still charged in full to `ComputeLedger`.
- **2b, kernels:** fused bytecode for static regions, and 64-lane batches in which each lane is one counterfactual ($k = 1$ first, wider only if the profile justifies it).

**Speed measurement.** In the Phase 1 reference and again in the Phase 2 gate: `m5` fast tier, then 20 `m6` seeds, one after the other with nothing else running, then the other suites together; same machine and compiler. This adds no suite run, but it adds elapsed time: at most 48 min instead of about 25, so up to 23 min each time and 46 min in all. `m5` is reported first, because it sets the elapsed time of the strict pass. The `us/tick` grid of §4 (repeated, median and range) shows where the gain comes from. The later strict pass is compared with 126 min.

**Target.** None is justified until the profile exists: the ceiling is $1/(1-f)$, where $f$ is the share of time in the lowered code. There is a **break-even**. The Phase 2 gate costs 1.14 suite-hours and 10.56 follow it (§7), so lowering repays itself inside M7a at a mean speed-up of $1/(1 - 1.14/10.56) = 1.12\times$. The Charter's $10$–$100\times$ applies to raw simulation, not to whole suites.

### 3.2 Macro-atomic credit (Phase 3)

**Postponed by [DR #76](decision_records.md#dr-76). Only the replay price below is in M7a.**

A call site becomes one node for credit, eligibility and sensitivity: one energy, one debt equal to its exact MDL cost, and a share set by perturbing its outputs. Shares stay normalised per port, so each payout is conserved. On promotion the call receives the sum of its nodes' energies; on dissolution the sum is handed back. The call can still starve, as a whole.

This is **conservation-identical, not bit-identical**: energies inside a call no longer differ, so a call may starve at another tick. It reaches only suites with live macro calls (`m4b`, `m4c`, `m5`, `m6` promotion units). The golden traces contain none.

**Replay price of an unpaid promotion:** `promotion/evaluation.rs:209` reserves for later promotion steps but not for the exclusion gate's replay ([DR #70.24](archive/decision_records_m6.md#dr-7024)). Phase 3 adds that price whenever counterexamples are stored, because it touches the same code and the same `m6` units.

### 3.3 Event-driven diagnostics (Phase 4)

**Off by default ([DR #77](decision_records.md#dr-77)),** from the first Phase 5 commit.

- **Suspend** the search for new candidates (lag bands, rings, macros, deeper-lag probe) on a port that holds the M6 evidence lock (DR #69.2), once a complete search since the lock, on a full $W_{\text{obs}}(k)$ window of the current structure epoch and not cut by a budget, has accepted nothing. The lock alone is not enough: its guard does not look at rings or macros. Excision, pruning, comparator handoff, Stage 3 and sleep go on. An edit or a library change also ends the suspension.
- **Wake** when a KT model restarted at some tick $s$ since the lock beats the locked rate by $L_{\min} + \log_2 j(j+1)$ bits, where $L_{\min}$ is the shortest sprout and $j$ numbers the port's wake tests. This is the form of DR #69.4, with no new constant. A false wake only restores today's behaviour, so its bound is reported, not required; the wake delay is what matters.
- **Sensitivity** is not skipped on locked ports, because credit needs it every tick. The exact reuse of §3.1 removes most of its time there without approximating (D3).
- **Lock-guard counters:** `lock_guard_short_buffer` and `lock_blocked_by_growth_guard` now matter on every port of every suite, because a withheld lock means search is not suspended. Both join the printed list in Phase 0 and get a per-task table in Phase 4.
- The lock keeps one running sum per start tick, so its cost grows with the square of the episode. Phase 4 must bound this exactly before using it on all ports.

### 3.4 Derived limits (Phase 5)

**Period.** A period is testable only if each phase is seen at least twice in the diagnostic window:
$$P_{\max}(k) = \lfloor W_{\text{diag}}(k)/2 \rfloor = 32,\ 32,\ 64,\ 128 \quad (k = 1, 2, 4, 8).$$
Periods $2..6$ are searched exactly as now. Longer ones are tried, and metered, only if none of those is accepted. Runs can then change only where the counter fires today (1,689 in `m5`, 45 in `m4a`–`m4c`, 1 in `m6`), or where the newly metered search uses up a budget.

**Two alternatives (D5).** $W_{\text{obs}}/2$ allows longer periods at higher cost. The **payable period** is a tighter idea: search upward and stop at the first period whose cheapest possible ring code already reaches the port's current description. It cannot cut an acceptable ring. On paper the longest period that pays is about 17, 30, 74 and 189 at $k = 1, 2, 4, 8$, so $W_{\text{diag}}/2$ is too loose at $k = 1$ and too tight at $k \ge 4$. Phase 5 compares all three, and the node law below uses whichever period law is ruled.

**Nodes.** One channel must be able to hold the largest structure the learner may propose:
$$N_{\max}(K, k) = K\,[\max(2\tau_{\text{deep}} + 8,\ P_{\max}(k) + 1) + A], \quad A = \tau_{\text{deep}} + 4 \text{ if redundancy is on and } K > 1, \text{ else } 0.$$
At $P_{\max} = 6$ this returns today's 32 and $48K$ exactly. With the new period law it gives 33 at $K = 1$, $k \le 2$. It stays a compute guardrail: a binding still excludes the case.

**Known weakness.** This law bounds one proposal per channel. The cap must hold the whole circuit a task needs, which grows over many proposals. Census part C5 tests that. If a benchmark family does not fit, the law has the wrong shape: Level 1 drafts one sized by the task's circuit before the Phase 5 sweep, and it goes to Level 2 with D5.

Both laws are proposals. Phase 5 builds them behind configuration, with today's limits as the default, until D5 is ruled.

### 3.5 Scaling characterisation (Phases 1 and 5)

Curves of ticks-to-lock, ledger evaluations and wall-clock against $K \in \{1,2,4,8,16\}$, $N \in \{8,\dots,128\}$, period $\in \{4,\dots,64\}$ and $k \in \{1,2,4,8\}$, one axis at a time, on existing task families. Reported, never gated.

**Super-polynomial rule, fixed now.** On a doubling grid, the local exponent is $e_i = \log_2(c(2x)/c(x))$. An axis is flagged if $e_i$ rises at every step **and** ends above the degree derived from the code's loops, which the census writes down before the sweep.

## 4. Feasibility census (Phase 1; Charter §6.3)

**After the census, Phase 2 starts without a ruling**, unless a row below gives a result that stops or re-scopes M7a. That result goes to Level 2 first.

It uses only the current learner, existing generators and hand-built circuits; the limits are raised through existing configuration fields. Charter §6.3 puts the census before any substrate change, so lowering comes directly after it. The census also supplies the profile and the reference outputs that lowering needs.

| Part | Question | Result that stops or re-scopes M7a |
| :--- | :--- | :--- |
| **C1** Profile of `m5` fast and `m6` 20 seeds | What share $f$ of time is stepping, sensitivity, search, e-graph, lock? | $1/(1-f) < 1.12$: Phase 2 shrinks to 2a and Level 2 rules on the rest |
| **C2** Periods 4–32, $k = 1, 2$, Clean and 0.01, 20 seeds: current limits, raised limits, hand-built ring. Judged on payable cells only (D5) | Does the cap cause failures, and does raising it fix them? | Baseline already locks (a lag tap may cover periods $\le 12$): the period law stays, its solve-rate gate goes. Raised limits also fail in payable cells: the cap is not the cause; stop Phase 5 and return to Level 2 |
| **C3** `us/tick` and evaluations per tick on fixed circuits over $K$, $N$, $k$ | Is any axis already flagged by §3.5? | A flagged axis with no named law: escalate before Phase 2 |
| **C4** Replay of development seeds 5331, 5349 and 5359 (`C1`, `k4`) with site-level telemetry | Which code site raises `lag_horizon_bound`? | None: it informs `M6b`. A learner change would return to Level 2 |
| **C5** On paper: nodes of a hand-built reference circuit for each `M7b` family (piecewise modular automata; `T3b_CounterModN`; bit-serial arithmetic; 1D/2D rule machines up to $K = 16$, $N = 128$; encoded-position gridworld laws) | Does each fit the proposed $N_{\max}$ at its own $K$ and $k$ (33 at $K = 1$, $k \le 2$)? | A family does not fit: the node law is the wrong shape and returns to Level 2 with D5 (§3.4). Phase 2 is not held up |

## 5. Gates

All are provisional until the Chief Scientist locks them after Phase 5. Clean and Noisy are never pooled.

| Gate | Stratum | Definition | Threshold | Feasibility (Rule 9) |
| :--- | :---: | :--- | :--- | :--- |
| `G7a.1` Lowering identity | Exact | Reports of all 8 suites (`m2a`–`m5` fast tier, `m6` 20 seeds) equal the Phase 1 references, apart from provenance and time; golden traces; lowered vs reference on random circuits, all widths and wire modes | 0 differences, ledger included | Same integer operations; `m6` outcomes already repeated exactly across runs (DR #72, item 6) |
| `G7a.2` Conservation | Exact | $\lvert\Delta E + \Delta L_{\text{null}}\rvert$ in every run with live macro calls | $\le 10^{-11}$ bits | `M5` reached $1.13 \times 10^{-13}$ |
| `G7a.3` Event-driven vs always-on | Clean, Noisy | Paired non-inferiority of KT loss; wake delay after a regime shift reported. **A failure ships the feature off (D4) and is recorded; it does not kill M7a.** One-port learners. A pass does not turn the feature on (DR #77) | Clean margin $10^{-9}$, $\pi_{\max} = 0.10$; Noisy 0.05, 0.15 | The `M5` margins (DR #67); Phase 4 must show power |
| `G7a.4` Period law | Clean, Noisy | Solve rate per payable period cell above 6 | 0.95 Clean, 0.85 Noisy | Only cells whose Phase 1 raised-limit arm shows the power; otherwise reported only |

`excluded_cases == 0` throughout. Per-task FWER uses $\alpha = 0.01/M_{\text{stratum}}$. Finite tails: maximum conservation error, wake delay p95, KT difference and nodes used.

**Seeds** (free in `src/stats.rs`; registered in Phase 0): smoke `0..=19`; exploratory `6_000..=6_199`; locked development `6_200..=6_299`; confirmation `21_000..=21_099`; holdout `60_600..=60_699`. The last three are 5 × 20 and sealed or owner-scoped as in M6. `M6b` needs other ranges.

## 6. Points left by M6, risks and parameters

| Point | Where it goes |
| :--- | :--- |
| Both lock-guard counters | Phase 0 (printed list) and Phase 4 (used by the suspension law) |
| `lag_horizon_bound` trigger | Phase 0 splits the counter by site; Phase 1 C4 replays three seeds. The holdout seed is not replayed |
| Replay price of an unpaid promotion | Phase 3 |
| `max_ring_period` | Phase 5, together with `max_nodes` |
| Planner cost under the compute cap | **Measured in Phase 5, change deferred** to the first milestone that gates a capped guided arm. Lowering cannot help (§2), and cheaper logical planning changes which probe is chosen. `C4` queries cost no node evaluations, so `M6b` does not depend on it; this is narrower than the wording of DR #73 |

**Risk register** (Charter §6.4): **R2** owned here. **R5** touched: ledger counts must not move. **R6** touched: Phase 5 logs the first persistent-library canary run, not gated. **R7** applied: small census, one strict pass. **R1** is not addressed. The end-to-end pathfinder starts at `M7b`, since M7a adds no organ to swap in.

**Parameters.** `max_ring_period` and the $K \le 1$ `max_nodes` move from constants to Derived. The wake threshold is Derived. No constant is added. The parameter inventory is 4 bytes below its size limit, so Phase 0 first moves cold rows to the archive.

**Binding dispositions** (needed before `S4`): `ring_period_bound` closes its (b) in Phase 5; every other `(suite, counter)` pair is copied from the strict pass.

## 7. Phases, checks and cost

**Unit.** A suite-hour is one suite's wall time as recorded in the [closeout pass](evidence/m6/retained_baselines_closeout.json), where eight suites shared 16 cores. Strict pass: 5.71 suite-hours, 126 min elapsed. Fast tier (`m2a`–`m5`, 20 of 100 seeds): 0.88. The fast tier skips `m6`, so a 20-seed `verify-m6` run (0.26) is added wherever `m6` can change: together 1.14. All figures use pre-lowering speed, so they are upper estimates. Rows marked † rest on assumed workloads, not measurements.

| Phase | Work and files | Exit test | Checks (gate table) | Suite-hours |
| :---: | :--- | :--- | :--- | ---: |
| **0** | Seeds (`src/stats.rs`); lag-counter split, uncounted node blocks (`growth/sprout.rs`, `learner/{wake,telemetry}.rs`, `config.rs`); lock-guard counters in the report and printed list (`src/verify_m6/`, `scripts/baseline_checks/`); inventory headroom | Counters visible; seed-guard tests; golden traces identical | Telemetry only, so results cannot change: script tests; the rest is shared with Phase 1 | 0 |
| **1** | Census C1–C5 (`src/harness/m7_census.rs`, `src/lib.rs`, `docs/evidence/m7/`); saves the reference reports and binary | Every row of §4 answered; Phase 2 follows directly unless a row stops or re-scopes M7a | One merge with Phase 0, in separate commits: one verifier, one full `cargo test`. Reference run 1.14, which also checks Phase 0; sweeps 0.20†; C4 0.04; C5 none | 1.38 |
| **2** | Lowering 2a, 2b (`substrate/eval.rs`, new `substrate/lowered.rs`, `sensitivity.rs`, `sensitivity_tree.rs`, `learner/growth_bridge.rs`, `surgery/{palette.rs,editable/runtime.rs}`) | `G7a.1`; speed-up reported | Substrate: full `cargo test`, `--fast --skip-golden --rebuild`, `m6` 20 seeds | 1.14 |
| **3** | Replay reserve (macro-atomic credit postponed, DR #76) (`economy.rs`, `sensitivity.rs`, `learner/{wake,sleep_ops}.rs`, `promotion/evaluation.rs`) | `G7a.2`; gates of the touched suites pass | Full `cargo test`; fast `m4b`, `m4c`, `m5`; `m6` 20 seeds. The others hold no macro calls (confirmed from the Phase 1 reports) | 0.87 |
| **4** | Event-driven search (`interventions.rs`, `learner/{wake,growth_bridge}.rs`, `growth/mod.rs`) | Paired comparison with Phase 3 outputs meets the provisional `G7a.3` margins, or the feature is set off; regime-shift tests; guard-counter table; golden traces identical or re-blessed under D10 | Learner, all suites: as Phase 2 | 1.14 |
| **5** | Scaling sweep on the lowered learner; laws (`growth/{mod,ring}.rs`, `config.rs`, inventory); planner cost; canary | Curves published; then Level 2 rules D5 and locks the gates; then the laws become the default, with golden traces identical or re-blessed under D10 | Learner, all suites: 1.14; sweep 0.50† | 1.64 |
| **6** | `src/verify_m7a/`, manifest, checker; development run; delete `explore-m7`; commit H; confirmation run; seal commit S; **the one strict pass** | `S3` evidence complete, all bindings listed | Development 0.30†, confirmation 0.30†, strict pass of 9 suites 6.01 | 6.61 |
| **7** | Holdout once, attainment record, `S4` request | `S4` ruling | Holdout 0.30†; strict pass reused; documents: link and size checks | 0.30 |
| | | | **Total** | **13.08** |

Elapsed time is at most about 9 hours, since the strict pass overlaps its suites. Six full `cargo test` runs (Phases 0 and 1 share one) add about 11 min each, plus builds.

**Reusing the strict pass at `S4`.** Sealing the holdout edits `src/stats.rs` and changes the source digest; in M6 that alone forced another pass (DR #72). Order: land all other code; build the confirmation and holdout binary at commit H; make the seal commit S, whose only change is the seal and its tests; run the strict pass on S; request `S3`; run the holdout with the H binary; close on S. Approved as D8.

**Stop rules:** two failed fixes for one cause; any golden difference in Phases 0–3; any golden difference in Phases 4–5 that does not meet every condition of D10; any `sprout_blocked_max_nodes` in an accepted run; a 20-seed run projecting a sweep beyond 30 min.

## 8. Decisions for the Chief Scientist

Ruled 2026-12-26 in [DR #74](decision_records.md#dr-74), which governs.

| # | Decision | Ruling |
| :---: | :--- | :--- |
| **D1** | Census before lowering | Approved |
| **D2** | Ledger price of macro-atomic credit | Approved: expanded price; the saving has its own counter |
| **D3** | Exact reuse instead of skipping sensitivity | Approved for the sensitivity snapshot only; ancestry is always recomputed |
| **D4** | Suspend and wake laws, default | **Changed:** suspend candidate search only, and only after one complete search since the lock accepted nothing. On by default only if `G7a.3` passes; the development run settles this, and switching off reverts any re-blessing it caused. **Default amended by [DR #77](decision_records.md#dr-77)** |
| **D5** | Period and node laws | **Evidence rules set; laws ruled after Phase 5, with the gate lock.** A third period law, the payable period, joins the sweep |
| **D6** | Kill rule and cost in $k$ | Approved: known cost, bounded at $k \le 8$, reported against $2^k$ |
| **D7** | Macro double step | **Changed:** keep the expanded step every tick; drop the atomic one after $W_{\text{diag}}$ ticks of each epoch |
| **D8** | Seal before the strict pass | Approved: all other code at or before commit H; S is the seal only |
| **D9** | Planner cost | Approved: measure in Phase 5, change later |
| **D10** | Golden re-blessing, Phases 4 and 5 | Approved in advance under three conditions, confirmed by the verifier |

## 9. Sign-off and attainment record

- **Pre-registration sign-off:** User, 2026-12-26, with the amendments included above. D1–D10: [DR #74](decision_records.md#dr-74).
- **Census ruling:** [DR #75](decision_records.md#dr-75), 2026-12-26.
- **Gate lock, strict pass, confirmation, holdout, dispositions, seal, source digest, independent review:** to be filled.
