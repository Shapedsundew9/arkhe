# Milestone M6: Logs of Closed Phases (0a, 1a, 2) and Phase 3 Rulings

Moved verbatim from the [M6 execution document](../milestone_6_execution.md) §3.1 and §4.1-§4.3 on 2026-12-23 to keep that
document within its size budget; only relative link targets changed. `§` references are to that document.

## Phase 0a — Docs & Archive Hygiene (complete: `9802862`, `d758160`)

1. **Remove completed pre-M6 refactoring plan:** Delete `docs/pre_m6_refactoring_plan.md` (`R0`–`R4` landed in `0917991..4420884`; preserved in git history).
2. **Repair 3 broken archive links from `R3`:** Update the 3 stale `../../src/verify_m4b/explore.rs` references in `docs/archive/{milestone_4b_plan,parameter_changelog_m2_m4c,research_record_m0_m4b}.md` (renamed to `types.rs` in `8cb70f6`, or convert to inline code spans as historical filenames) so `python3 scripts/check_doc_links.py` exits `0`.
3. **Sync handoff pointers:** Cite [`retained_baselines_pre_m6_refactor.json`](../evidence/m5/retained_baselines_pre_m6_refactor.json) (`8cb70f6`) in [`docs/research_record.md`](../research_record.md) §2, and update [`README.md`](../../README.md) with `verify_m5`, `docs/evidence/m5/`, and M6 plan links.

## Phase 1a log (harness built; census not run)

Files: `src/env/{interactive,interactive_tasks}.rs` (`ActionFrame`, `InteractiveGenerator`, `InteractiveNoisyEnvironment`, C1-C4), `src/harness/{action_tasks,action_runner,m6_explore}.rs` (arms `P-W`/`P-S(S-A)`/`P-S(S-B)`, `X-U`/`X-O`/`X-dB`, per-port lock tracker lifted from `verify_m4c/controls.rs`, F1-F4 summaries), `src/lib.rs` (`explore-m6`, `--dry-run`, `--mode`), `src/rng.rs` (`StreamDomain` tags 7, 8), `src/env/noise.rs` (`sample_distinct_symbol` now `pub(crate)`), `tests/m6_interactive_env.rs`, `scripts/inspect_verify_json.py` explore-m6 table. Zero `src/structural/` edits.

Regimes: `Clean`, Noisy `q = 0.01`, Noisy `q = 0.025` (3 regimes) x 4 tasks x `k` in {1, 2, 4} = 36 cells.

Probe (1 seed x 36 cells, 16 threads): wall 3.28 s, cpu 35.2 s, projected `t_20` = 65.6 s (gate 1800 s); `sprout_blocked_max_nodes = 0`. Binding discoveries (1 seed, all arms; per-cell attribution in JSON `cells[].cliff`): `candidate_list_truncated = 2266`, `eval_cap_exhausted = 476`, `episode_envelope_exhausted = 656`. No hoisting needed.

Items flagged for `DR #70`, all ruled in [`DR #70.1`–`70.9`](../decision_records.md) (the list below is the Phase 1a record; the rulings govern):

- X-dB order is `d_q = C4_QUERY_MEMORY_DEPTH = 1` (literal order `W_obs(k)` is infeasible, `2^(k*W_obs)` symbols); needs `DR #70` ratification.
- Noisy regime is two `q` levels; the C4 query echo `Q` is excluded from observation noise.
- C4 causal roll-out is scored on `O` only (the `Q` echo is an action channel and an oracle would read the random query tape); deviates from "all observation channels".
- C3 uses identity `h` (passive stream equals C2 passive, bit-identical test) and `g(x) = x + 1`.
- `true_mechanism_recovered` uses exactness on a clean-input roll-out; sensitivity compares frozen-circuit predictions with `A` versus the passive-twin `A`.
- F4 is the per-seed max over X schedules of distinct A-dependent cone signatures (canonical expression string, ids removed); the passive mean is reported separately.
- Sleep arms execute fewer wake ticks (1280) than `P-W` (2000): ticks inside `T`.

## Phase 2 log: Level-1 rulings (2026-12-23)

Moved verbatim from §4.2 when Phase 2 closed. The two "not yet" statements were settled by the closure recorded in §4.2.

Branch commits `defcf76`..`3b709b0` are not yet verified or merged.

- **A, withholding masked ticks (`DR #69.6`, `69.8`).** Neither option the worker offered. No gate, golden or budget change. On a
  masked tick, port `c`'s diagnostics clear, and its growth is suspended while a masked tick is in `obs_window`. `FactBuffer` holds
  during tagged ticks and restarts after them, so it is always one contiguous run. Reason: only the overridden port is masked, so the
  target port keeps growing. Cost: port `c` cannot re-learn for up to `W_obs` ticks after a probe (counted). Accepted: target-port
  replay still compares sibling errors on port `c`, masked ticks included (a relative check, not a target).
- **`X` arms stay unmasked** (plan §2.2(1)), so `I` and `X` also differ by masking: note for `DR #71`.
- **69.3 replay:** the worker reports (a) 0, (b) 0, (c) 75 of 3600 records, so the pre-set rule accepts the trigger. Not yet
  independently checked.
- **B, size budget.** `SIZE_BUDGET_FAIL` (`learner/mod.rs`, 1642 lines, limit 1606) was transient: 1604 lines at `001d0b0`, `fcc301d`
  and `3b709b0`. No raise; commit E splits the file. Lapse: the worker continued after a `*_FAIL` instead of stopping; it disclosed this.
- **C, golden-text denials (`W3_BASH_EDIT`).** Both denied scripts named `tests/golden_traces.rs` only in documentation text, and
  neither ran.
  - First denial: the predecessor Senior Scientist then removed that text, ran the rest as a script, and made three golden-clause
    edits in this document with the Edit tool. Process lapse: after a halting denial it chose its own way round instead of stopping to
    ask. It disclosed this.
  - Second denial: the next Senior Scientist stopped and asked. No lapse.
  - Chief Scientist (`S2`): content of `316f37a` ratified, no revert. The three clauses (`max_ring_period` row, Phase 2 allowlist and
    exit gate) only tighten, following `DR #69.7`; `316f37a` changes documents only. No `golden_traces` token was issued. Text that
    describes or tightens golden rules may be edited with the Edit tool; text that loosens them needs a new Level-2 ruling.

## Phase 3 rulings (Level 1, 2026-12-23; from reading code, nothing run)

Moved verbatim from §4.3 after the work landed at `64effcc`. Line anchors are older than that commit.

- **Action-port count (option B):** `PaletteCircuit` has no action count, so `expand_macros_to_primitives` returns count 0. After each
  expansion that is installed or compared with a live circuit, chain `.with_action_outputs(<source circuit>.action_output_count())`.
  Grant, for this purpose only: `src/structural/surgery/editable/runtime.rs`, `src/structural/surgery/editable/surgery.rs`,
  `src/structural/surgery/palette.rs`.
  - `runtime.rs:388` is the expansion that becomes the live circuit (`:469`, `:484`); `:152` and `:262` only feed probes.
  - `surgery.rs:578` feeds the equality at `:582` and the edge-order fallback at `:596`. That fallback ignores the count, so today it
    would install a circuit without it. At `:719` a lost count retires the palette.
  - `promotion/evaluation.rs:241` (already allowlisted): a lost count skips the Level-2 proposals.
  - `surgery/palette.rs:187` uses its expansion only for the register layout; no edit is expected.
  - Test with a macro library active and count > 0: promotion, a macro splice and a later edit keep both the count and the palette.
- **Not chosen:** A (a `PaletteCircuit` field) edits many more files for the same result. C (count outside `Circuit`) contradicts plan
  §2.1(1) and `DR #69.8`; no Level-2 ruling is needed, because B works.

## Phase 3 commit 3 escalation (`adv_act_6`, 2026-12-23): a refuted law returns behind `Split` nodes

Moved verbatim from §4.3 after the Level-2 ruling (`DR #70.17`: the exclusion rule ignores `Split`).

Evidence, uncommitted: `scratchpad/m6/diag_senior_3d/` (the 16 cells of the test, seed 0; scratch copy of the worker's code).

- The failing tick is a rewrite: at tick 665 of `C2` `k2` Noisy, port 1 pruned a comparator and two `Split` nodes left port 2's cone.
- The defect is earlier. The law `in1 + 1`, refuted at tick 274, regrew at tick 339 in both schedules, and the gate admitted it. It
  shared nodes with port 1, so it had extra `Split` nodes: another signature, and `L(H')` 74.33 bits (35.80 without any `Split`).
  The test applies the same rule as the gate, so it did not flag tick 339. No other cell shows this.
- **Level 1: the test's assertion stays.** Counting only added structure (worker option 2) would pass while the refuted law is back.
- Making the exclusion rule ignore `Split` changes 69.6 and 70.15, so it is a Level-2 question. In the scratch trial it left no
  excluded law in any of the 16 cells.

## Phase 2 closure and Phase 3 parity defect: closed items

Moved verbatim from §4.2 and §4.3 after commit 3 landed at `1af342e`.

- **69.3 replay reproduced:** the verifier's census equals the worker's except in timing fields. (a) 0, (b) 0, (c) 75 of 3600
  records, so the pre-set rule accepts the `DR #69.2` trigger; the fallback is not used.
- **`learner/telemetry.rs` ratified (Level 1):** the counter `masked_port_growth_suspended_ticks` (three lines) was required by the
  continuation brief; only its allowlist entry was missing (added in §4). It changes no behaviour or gate.
- **Defect, fixed at `de57a23` (verified PASS): node-eval parity.** In 6 of 8 `k = 4` Noisy `C2`/`C3` units both active arms exceeded the
  twin (`I` +187 or +198, `I-Rand` +11 or +22), against plan §3.2. The first probe was checked against the `P-W` cap; the cap dropped to
  the twin's total only afterwards. The twin has 0 or 11 evals to spare there. The first plan is now checked against the twin's total.
  The worker's sweep after the fix (144 arm runs) found no excess.
- **`Split` loophole in the exclusion rule: closed by ruling (`DR #70.17`); code lands with commit 3.** A refuted law regrew behind extra
  `Split` nodes (`C2` `k2` Noisy, tick 339) and the gate admitted it. The gate now takes signature and `L(H')` with `Split` bypassed;
  `adv_act_6` keeps its assertion, with its own bypass code. The live 69.4 test and the `F4` metric are unchanged.

## Rule 5 triage before Phase 4: four-seed diagnostic (moved 2026-12-23)

Moved verbatim from §4.3; superseded by the 20-seed stage 4a reference (`e9038c9`). Scratch diagnostic, `C1`-`C3`, `k` 1/2/4, Clean and
`q = 0.01`, seeds `0..=3`, code of `1e644d1`; uncommitted: `scratchpad/m6/diag_senior_3b.txt`. Four seeds per cell: attribution, not a rate.

- **`action_query_budget_exhausted`** (refused plans, one per tick, not probes). `I` / `I-Rand`: `C2` `k1` Clean 3880 / 0, `C2` `k1` Noisy
  652 / 2461, `C2` `k2` Noisy 135 / 95, `C3` `k1` Noisy 2160 / 0, `C2` and `C3` `k4` Noisy 4261 / 0 each; 0 elsewhere. Every `k` 1, 2
  `C2` unit of `I` still had a refutation; `C3` had none. Provisional disposition **(a)**: the cap is the registered parity, so it stays.
  Part of the spend is waste: on `C2` `k1` (uncapped, wake-only) `I` re-plans on ticks where no value separates the arms (55 ticks per Clean
  seed, 777 on Noisy seed 1). **Does not block Phase 4**, which attributes it by task, `k` and arm. At `k = 4` Noisy (exploratory)
  the fix leaves those six units without a probe: report them as not probed, not as failed refutations.

## Deliverables table, rows 0a to 2 (moved 2026-12-23)

Moved verbatim from §4 after Phase 2 closed; only relative link targets changed.

| Phase | Scope, Runnable Tooling & Deliverables | Role / Effort | Executable File Allowlist | Exit Gate & Golden-Trace Rule |
| :---: | :--- | :---: | :--- | :--- |
| **0a** | **Post-M5 Doc & Archive Hygiene (§3.1) — complete (`9802862`, `d758160`):** Remove completed `pre_m6_refactoring_plan.md` & closed M5 plan/execution docs; repair 3 `R3` archive links; sync `research_record.md` §2 & `README.md`. | `implementer` (`high`) | `docs/*`, `docs/archive/*`, `README.md` | `check_doc_links.py` (`0` broken), `check_size_budgets.py`, `markdownlint-cli2`, `cargo check`; **`0` Rust edits**. |
| **0b** | **Global M6 Seed Protection (§3.2):** Register blocked `60_400..=60_499` in `HOLDOUT_BANKS` and owner-scoped `5_000..=5_199`, `5_200..=5_399`, `20_800..=20_899` in `RESERVED_SEED_RANGES`; clean retired `explore-m5`/`verify-m5` branches; land `tests/m6_seed_guard.rs`. | `implementer` (`high`) | `src/{stats,stats_tests}.rs`, `tests/m6_seed_guard.rs`, `docs/milestone_6_{plan,execution}.md`; stale-fixture moves only (`60_400`→`60_500`, `20_800`→`20_900`, or `is_err`) in `src/{verify_m2a,verify_m2b,verify_m3}/tests.rs`, `src/verify_m4b/verify_tests.rs`, `src/harness/sleep_runner_tests.rs`, `tests/{cli,m5_seed_guard}.rs` | `golden_traces` bit-identical; `m6_seed_guard` + `stats` tests green; `clippy -D warnings`, `fmt --check`; `check_retained_baselines.py --require-clean` (`m2a`–`m5`). |
| **1** | **Interactive Environment, Task Families & Fail-Early Feasibility Census (`DR #70`; zero `src/structural/` edits):** Implement `ActionFrame` / `InteractiveGenerator` / `InteractiveNoisyEnvironment` (`src/env/interactive.rs`), deterministic `C1` (`SpuriousFork`, strict $L(\text{spurious}) < L(\text{true})$), `C2` (`SpuriousComparatorPair`), `C3` (`TrueCausalChain`), `C4` (`ActiveQueryTransducer`; query symbol exposed as an ordinary observed channel until the efference inputs land, last in Phase 3, `DR #69.8`), each in `Clean` and `Noisy`, with the harness-applied open-loop $\text{do}$ schedule set `X-U`/`X-O`/`X-dB` (Plan §2.2) and frozen passive/causal roll-out evaluators (`src/env/interactive_tasks.rs`); shared `src/harness/{action_tasks,action_runner,m6_explore}.rs` (lift `run_wake_until_lock` from `verify_m4c`); wire `arkhe explore-m6` (`0..=19`, `5_000..=5_099`). Run `P-W`, `P-S` (`S-A`, `S-B`), and the exogenous schedule control `X` to measure Plan §2.2 `F1`–`F4`. Escalate a `<= 3 KB` packet: Chief Scientist rules `DR #70` (go / task revisit / `M6a`–`M6b` split). | `implementer` (`high`) + `chief-scientist` (`S2`) | `src/env/{mod,interactive,interactive_tasks}.rs`, `src/harness/{mod,action_tasks,action_runner,m6_explore}.rs`, `src/verify_m4c/controls.rs` *(lift only)*, `src/lib.rs`, `tests/{m6_interactive_env,cli}.rs`, `scripts/{inspect_verify_json,test_inspect_verify_json}.py`, `docs/{milestone_6_plan,milestone_6_execution,decision_records}.md` | `golden_traces` bit-identical; `t_20 <= 30 min`; `0` `SproutBlockedMaxNodes`; `F1`–`F4` tables recorded in Plan §2.2; `DR #70` committed. **Phase 2 does not open on a failed `F1`/`F2`**; an `F3` failure on every `X` schedule is ruled by `DR #70` (Plan §5.1(c)), not an automatic kill. |
| **2** | **`DR #69` Design Lock, Interactive Substrate, Conservation & `CounterexampleBuffer` (`UMQ-M6-0..3`) — complete (verified PASS at `4e8c428`, §4.2):** Chief Scientist (`S2`, `DR #69`) locks the port/masking/efference contract, the Ville-bounded refutation law (Plan §2.1(4)), the counterexample capacity, content and exclusion laws (`DR #69.5`, `69.6`), and the `max_ring_period` (`DR #68` `(b)`) disposition. Worker implements `Circuit::action_output_count` (`substrate/`), masked-port `EconomyState` & `EpistemicAuditEvent::InterventionalTick` (`economy.rs`, `sleep.rs`), and the bounded `CounterexampleBuffer`, and updates `parameter_inventory.md`. Two separate commits, neither changing learner behaviour (a read-only accessor is allowed): the `DR #69.3` trigger replay with census rerun, and the `DR #69.7` decoupling of `PeriodicPattern::draw` from `GrowthConfig`. | `chief-scientist` (`S2`) + `implementer` (`xhigh`) | `src/env/{mod,generator,noise,interactive,interactive_tasks}.rs`, `src/harness/{action_runner,action_tasks,m6_explore}.rs`, `docs/evidence/m6/phase1_feasibility_census.md`, `src/substrate/{circuit,invariants,eval}.rs`, `src/structural/{mod,economy,sleep,interventions}.rs`, `src/structural/growth/{mod,diagnostics/mod}.rs` *(visibility only)*, `src/structural/learner/{mod,wake,comparator_window,masking,telemetry}.rs`, `tests/{m6_substrate_conservation,m6_interactive_env}.rs`, `docs/{parameter_inventory,decision_records,milestone_6_plan,milestone_6_execution}.md` | `golden_traces` bit-identical; `adv_act_1..4` unit proofs green (`conservation <= 1e-11`, `0.0` self-intervened flux); `Lambda` unit test on synthetic streams, including laws with several noisy reads of one channel: 99% Clopper-Pearson lower bound of the false-refutation rate `<= 2^-L(H)`; 0 on Clean. `cone_signature` tests (delay taps; loops closing on different nodes) and the `X-dB` (phase, query) coverage test at `k = 1, 2` green (`DR #70.1`, `70.15`). 69.3 replay recorded and its decision rule applied before the Phase 3 brief. |

## Stage 4a, step A: result and triage (moved 2026-12-24)

Moved verbatim from §4.4 after step B closed. "`I` has none" (early actions) holds for `0..=19` only: see §4.4.

**Step A merged at `e9038c9`, verified PASS** (uncommitted report: `scratchpad/m6/verify_phase4a.txt`): all gates, no hard-check violation in
1080 active arm runs, `t_20` 212 s for 4a. Reference: `scratchpad/m6/m6_p4a_s0_19.json` (seeds `0..=19`, 27 cells, 540 units per arm;
exploratory). The triage below reads that file and the code; nothing was rerun.

- **`Split`-only lost tests: ruled, `DR #70.20` (option C).** `I` 190 of 265 lost tests, `I-Rand` 191 of 265; nonzero in 23 of 27 cells.
  Probed eligible `C1`/`C2` units of `I-Rand` with such a loss and no target refutation: 61, against 50.9 expected from pooled cell rates
  (Level-2 recount; the packet's 45 against 34.9 omitted `C2` `k2` Clean). Ruled after `0..=19` was seen, so not blind.
- **Step B may not run on `e9038c9`.** The 70.20 code is `1eff613` (verified PASS) and the new `0..=19` reference is made on it (§6.1). The
  reference above predates 70.20: use it only to check passive and `X` records.
- **Early actions: 8, all `I-Rand`, no defect.** On `C2`/`C3` `k1` Noisy it acts at or before the twin's lock tick. It probes once any port except
  `A` locks, while the twin's tick is the target port's; pre-action digests are identical, so the earlier lock was on port 0. `I` has none, so
  the `DR #70.14` eligibility holds for `I`. Do not condition `I-Rand` on the twin's flag in those units.
- **Not probed, no defect.** `I`: 73 units with no budget, and 23 "other", all `spurious_absent` in the twin with a final law that ignores `A`.
  `I-Rand`: 96, the same units, because its budget is `I`'s probe count, 0.
- **For `DR #71`:** 24 of the 73 are eligible `C1`/`C2` units, all Noisy (19 at `k` = 4, 5 at `k` = 2). `I` never tests the lock there, which
  lowers the `G6.3a` rate it can reach.

## §4.3 tail: Rule 5 triage and `Split` loophole (moved 2026-12-24)

Moved verbatim after stage 4a closed; only relative link targets changed.

**Rule 5 triage before Phase 4** (scratch diagnostic, `C1`-`C3`, `k` 1/2/4, Clean and `q = 0.01`, seeds `0..=3`, code of `1e644d1`;
uncommitted: `scratchpad/m6/diag_senior_3b.txt`. Four seeds per cell: attribution, not a rate.)

- **Node-eval parity defect: fixed at `de57a23` (verified PASS).** Six of 8 `k = 4` Noisy `C2`/`C3` units had exceeded the twin; details
  in the [archived phase logs](milestone_6_phase_logs.md).
- **`action_query_budget_exhausted`:** provisional disposition **(a)**: the cap is the registered parity, so it stays. Phase 4 attributes it by
  task, `k` and arm; units left without a probe are "not probed", not failed refutations. Four-seed counts:
  [archive](milestone_6_phase_logs.md).
- **Wake-tick excess.** An active arm has more wake ticks than its twin in 57 of 96 `k` 1, 2 arm runs (at most +768): it runs fewer
  sleep segments, so more of `T` is wake. Total ticks are equal: `tests/m6_action_refutation.rs` asserts arm == twin == `T` on its units
  (`1373288`). Not a limit binding and **does not block Phase 4**, but it is a confound: `I` gets more scored wake ticks than the
  twin. Phase 4 reports wake ticks per arm and reads `I` against `P-W` (all wake) beside the twin.

**`Split` loophole in the exclusion rule: closed** (`DR #70.17`, code `1af342e`; [archive](milestone_6_phase_logs.md)).

## §4.2 and §4.3 excerpts (moved 2026-12-24)

Moved verbatim; only relative link targets changed.

**PASS at `4e8c428`** (fresh verifier): full tests, `golden_traces`, retained baselines `m2a`-`m5`, smoke and census rerun. Logs are
uncommitted, in `scratchpad/m6/phase2_verify/`. Level-1 rulings A-C, moved verbatim: [archived phase logs](milestone_6_phase_logs.md).

- **69.3 replay reproduced:** the `DR #69.2` trigger is accepted; the fallback is not used (details in the archive).
- **Action-port count (option B):** done at `64effcc`; the surgery grant covers only this ([archive](milestone_6_phase_logs.md)).

## §4.4 `C3` Noisy refutations (moved 2026-12-24)

**`C3` Noisy refutations (`I` 46 in 43 units, `I-Rand` 1): expected, not a defect.** Port 0 (`C`) 41, port 1 (`A`) 5, target port 2 (`B`) 0.

- **The refuted laws are false under `do(A)`.** Only `A` is ever overridden, and a test starts only when its cone reads an overridden sample, so
  every refuted cone reads `A`. In `C3`, `C` is exogenous and `A(t) = C(t-1)`: no law of `C`, or of `A` from its own past, that depends on `A`
  survives `do(A)`. Such laws fit passively because `A` copies `C`. This is deduced from the code; the records hold no cone signatures.
- **Not chance:** the 69.4 bound is `<= 3.8e-26` per unit on port 0. **`C2` agrees:** its passive stream is identical, and port 0 is refuted in 27 `k1`
  Noisy units against 38 on `C3`, 23 of them the same seed and `q`.
- **Why `I` and not `I-Rand`, and why `k1`.** `I` picks values that change the prediction; at `k1` a random value equals the natural one half the
  time. At 84 bits, 30 missed do-ticks refute, but 100 half-missed ones do not (computed at a 95% passive match rate).
- **`DR #70.20` exposes them, it does not cause them:** tests no longer restart on `Split` edits, so they reach 84 bits (`0..=19`: 1 before,
  6 after). Scope: 6 of 40 `k1` Noisy units there, 40 of 200 here.
- **No cost to the target seen:** in the 43 units the true mechanism is recovered in 34 with `I` and 34 with the twin.
- **The label is wrong, not the count:** `inspect_verify_json.py` prints `false_refutations` for every `C3` port.

## §4.3 status before the `C4` and promotion code (moved 2026-12-24)

Moved verbatim; superseded by the stage 4b verdicts in §4.3.

**Status: open.** Only the `C1`-`C3` path is done: commits 1-3 are on `main`, the last at `1af342e` (verified PASS: 483 tests,
`golden_traces`, retained baselines `m2a`-`m5`, smoke and census with 0 differences outside timing fields; uncommitted report:
`scratchpad/m6/verify_phase3c.txt`). The `C4` code of §4 row 3 (`QuerySymbols` path, efference inputs, coverage query; `DR #70.12`)
does not exist: `run_active_unit` and `run_seed_and_active_unit` refuse query tasks (`src/harness/action_runner.rs:739`, `:769`). So the
`C4` part of the exit gate is unmet.

- **Promotion is not exercised by any M6 arm.** `admits_promotion` runs only if `consolidation_enabled`, which is `false` by default
  and in every M6 arm. "0 promotions" there is vacuous, and no test found runs that gate with a stored entry. `DR #70.18` turns
  consolidation on in the promotion-safety units only (stage 4b), after its conditions (1)-(4) are met.
- **Memoised refusal (verifier note 1): does not block stage 4a.** A promotion refused only because an entry is pending is not retried
  until the consolidation key changes (`consolidation_ops.rs:123`, `:421`). It never admits wrongly. The fix is condition (2) of
  `DR #70.18`.

## Stage 4b code verdicts and checkpoint before harness step A (moved 2026-12-24)

Moved verbatim from execution §4.3, §6.1 and §6.3; superseded by §4.5 and the current checkpoint.

- **Promotion safety, `37817cf`: verifier PASS, no defects** (`DR #70.18` (1)-(4)). 501 tests, `golden_traces` and retained baselines
  `m2a`-`m5` pass. With the memo-key change reverted, 2 tests fail, so the tests detect it.
- **`C4` code, `29baf89` and `2549067`: verifier PASS, no defects** (`DR #70.12`). 509 tests and retained baselines pass; the `C1`-`C3`
  active and feasibility records on `0..=19` equal the references except timing, so 4a stands.
- **Promotion is still not exercised by any M6 arm:** consolidation is off in all of them until the harness brief adds the units.

§6.1:

- **Stage 4b (`C4`, promotion safety):** open. Promotion safety `37817cf` and `C4` code `29baf89`, `2549067`: both verifier PASS, no
  defects (evidence: `scratchpad/m6/phase4b_verify/`). `C1`-`C3` records are unchanged. Natural `C4` refutations on seeds `0..=1`: 0, not
  exercised. The harness (`scratchpad/m6/brief_phase4b_harness.md`) and the census have not started.

§6.3:

No open ruling blocks the next step. In this order:

1. One worker: `brief_phase4b_harness.md` step A (`requires-auth: none`; anchors at `2549067`).
2. A fresh verifier on the merged step A.
3. After PASS: a Senior Scientist writes the step B command; the census on `5_100..=5_199` is its own dispatch. Do not spawn from the 4b
   section of `brief_phase4.md`.

## §4.5 and §6.3 before the regrowth diagnostic returned (moved 2026-12-24)

Moved verbatim; superseded by the current §4.5 and checkpoint.

Harness `628c173` (branch `m6-phase4b-harness`, parent `ae39711`), **not merged**. Seeds `0..=19`; exploratory. Report:
`scratchpad/m6/escalation_phase4b_harness.md`; data: `scratchpad/m6/m6_p4b_s0_19.json`.

- **The exact check "`G6.2` violations `== 0`" fails** in 19 of 720 `I` runs (10 units, `C1` and `C2`, all Noisy) and in 0 twin runs. A refuted
  law is live again behind a `Split`. Two units also fail with consolidation off, so promotion is not needed.
- **Cause not known.** Lead from reading only: removal edits (pruning, comparator excision) install circuits without asking the exclusion
  gate, so they may cut an admitted variant down to the refuted law. A checker error is not ruled out.
- **Decision:** nothing is excluded or loosened, and no fix is written yet. A read-only diagnostic classifies all 19 runs first. A gate or
  actuator fault is a Level-1 fix, because `DR #69.6` already forbids it. If removals cause it, Level 2 rules, because 69.6 names only sprouts
  and promotions.
- **Stage 4a is at risk:** its census never counted `G6.2`, and its `I` arms may have the same fault (not measured). A learner change that alters
  `C1`-`C3` records means a full 4a rerun (`DR #70.19`).
- **Not exercised:** `C2` promotion (0 gate calls) and `C4` refutation (0).

§6.3:

1. One worker (default effort): `scratchpad/m6/brief_phase4b_diag_regrow.md` (`requires-auth: none`; works on `628c173`, commits nothing).
2. Then a fresh Senior Scientist, who writes the fix brief or a `[request-l2]`.
3. Held until that is settled: the merge of `628c173`, its verifier, and step B (`5_100..=5_199`). Do not spawn from the 4b section of
   `brief_phase4.md`.

## §4.4 stage 4a result, superseded whole by `DR #70.22` (moved 2026-12-24)

**Superseded: do not cite as a result and do not mix these rows with the rerun's.** The learner of `1eff613` let removal edits bring refuted laws
back (`DR #70.21`), in both `I` and `I-Rand`. Kept because the old and new `I` / `I-Rand` contrast must be reported side by side. Moved verbatim.

**Closed for `C1`-`C3` (`DR #70.19`).** Step A (`0..=19`): [archived triage](milestone_6_phase_logs.md). Step B: seeds
`5_000..=5_099`, code of `1eff613`, one run, exit 0, all hard checks pass; `t_20` 215 s. Exploratory: it gates nothing. Uncommitted files:
`scratchpad/m6/m6_p4a_c123*`.

- **Records 2700.** Lost tests `I` 470, `I-Rand` 350. `Split`-only losses, buffer evictions, `refutation_actuation_failed`,
  `refutation_span_unbounded`: 0. The set of counters that bind is the same as on `0..=19`; `ring_period_bound` and `lag_horizon_bound` are 0.
- **Not probed:** `I` 387 no budget, 101 `spurious_absent`; `I-Rand` 488 (its budget is `I`'s probe count, 0). Promotions: not exercised.

All counts are over eligible seeds (`DR #70.14`) of `N` = 100 per cell. Refuted: final law ignores `A`. Re-learned: true mechanism recovered.
No budget: units of all 100. Wake: mean ticks, twin / `I` / `I-Rand`. Exhausted: `action_query_budget_exhausted`, `I` / `I-Rand`.

| Cell | Eligible | Refuted `I` / `I-Rand` | Re-learned `I` / `I-Rand` | No budget `I` | Wake | Exhausted |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | 87 | 82 / 60 | 60 / 59 | 0 | 1255 / 1661 / 1516 | 8374 / 0 |
| `C1` `k1` 0.01 | 82 | 74 / 32 | 61 / 31 | 0 | 1277 / 1696 / 1475 | 9031 / 4029 |
| `C1` `k1` 0.025 | 84 | 74 / 30 | 62 / 29 | 1 | 1294 / 1683 / 1437 | 11974 / 1341 |
| `C1` `k2` Clean | 97 | 97 / 89 | 95 / 89 | 0 | 1255 / 1484 / 1366 | 0 / 0 |
| `C1` `k2` 0.01 | 89 | 89 / 61 | 85 / 60 | 0 | 1251 / 1609 / 1416 | 2099 / 2573 |
| `C1` `k2` 0.025 | 88 | 88 / 60 | 86 / 60 | 2 | 1270 / 1479 / 1349 | 3989 / 1444 |
| `C1` `k4` Clean | 100 | 100 / 98 | 100 / 98 | 0 | 1252 / 1590 / 1421 | 0 / 0 |
| `C1` `k4` 0.01 | 79 | 74 / 68 | 74 / 68 | 13 | 1255 / 1475 / 1416 | 12031 / 2395 |
| `C1` `k4` 0.025 | 48 | 44 / 40 | 44 / 40 | 29 | 1271 / 1360 / 1322 | 23809 / 4 |
| `C2` `k1` Clean | 100 | 100 / 100 | 100 / 100 | 0 | 1280 / 1536 / 1301 | 0 / 0 |
| `C2` `k1` 0.01 | 83 | 83 / 51 | 83 / 51 | 3 | 1394 / 1734 / 1509 | 44711 / 7093 |
| `C2` `k1` 0.025 | 72 | 72 / 29 | 65 / 29 | 3 | 1613 / 1860 / 1650 | 36251 / 3568 |
| `C2` `k2` Clean | 100 | 100 / 77 | 100 / 77 | 0 | 1232 / 2000 / 1752 | 0 / 0 |
| `C2` `k2` 0.01 | 73 | 68 / 51 | 61 / 50 | 4 | 1608 / 1856 / 1869 | 34740 / 7699 |
| `C2` `k2` 0.025 | 70 | 34 / 16 | 25 / 14 | 40 | 1944 / 1983 / 1964 | 66051 / 5024 |
| `C2` `k4` Clean | 100 | 100 / 100 | 100 / 100 | 0 | 2000 / 2000 / 2000 | 0 / 0 |
| `C2` `k4` 0.01 | 63 | 17 / 14 | 17 / 14 | 77 | 1992 / 1992 / 1992 | 111793 / 693 |
| `C2` `k4` 0.025 | 68 | 36 / 31 | 36 / 31 | 44 | 2000 / 2000 / 2000 | 88631 / 2570 |
| `C3` `k1` Clean | 100 | 0 / 0 | 100 / 100 | 0 | 1280 / 1280 / 1280 | 0 / 0 |
| `C3` `k1` 0.01 | 83 | 0 / 0 | 83 / 83 | 3 | 1394 / 1514 / 1509 | 4443 / 3244 |
| `C3` `k1` 0.025 | 72 | 0 / 0 | 72 / 72 | 3 | 1613 / 1711 / 1690 | 2033 / 0 |
| `C3` `k2` Clean | 100 | 0 / 0 | 100 / 100 | 0 | 1232 / 1232 / 1232 | 0 / 0 |
| `C3` `k2` 0.01 | 73 | 0 / 0 | 73 / 73 | 4 | 1608 / 1668 / 1768 | 20432 / 191 |
| `C3` `k2` 0.025 | 70 | 0 / 0 | 70 / 70 | 40 | 1944 / 1939 / 1959 | 57609 / 4039 |
| `C3` `k4` Clean | 100 | 0 / 0 | 100 / 100 | 0 | 2000 / 2000 / 2000 | 0 / 0 |
| `C3` `k4` 0.01 | 63 | 2 / 8 | 61 / 55 | 77 | 1992 / 1992 / 1992 | 111793 / 693 |
| `C3` `k4` 0.025 | 68 | 15 / 28 | 53 / 40 | 44 | 2000 / 2000 / 2000 | 90200 / 2570 |

`k` = 4, `q` = 0.025 is non-gating (`DR #70.9`). On `C3` "refuted" means the true law was lost;
at `k4` Noisy this happens with no refutation on port 2, and in the twin too (13 and 37 units).

**`C3` Noisy refutations (`I` 46 in 43 units, `I-Rand` 1): expected, not a defect.** None is on target port 2; the refuted laws read `A` and are
false under `do(A)`. [Archived analysis](milestone_6_phase_logs.md#44-c3-noisy-refutations-moved-2026-12-24).

**For `DR #71` (not ruled here; seen after the data, so not blind):**

- `G6.4` must say which ports count as wrongful. Only port 2 carries a true `A`-reading law; "zero Clean on any port" would penalise correct refutations.
- **`I` acts before the twin's target lock in 8 seed-cells, each on `C2` and `C3`** (7 at `k1`, 1 at `k2`, all Noisy): it probes port 0 first. The
  twin's flag is still free of `I`, but it is read later than 70.14 says. 7 of the 8 on `C2` count as eligible above (3, 3 and 1 in `k1` 0.01,
  `k1` 0.025, `k2` 0.025).
- **Raw KT differences are not noise-matched:** arms end wake at different ticks, and in 584 of 2700 units the oracle's own causal loss differs
  between `I` and the twin. Read causal regret, not raw paired KT, until this is settled.

## §4.5, checkpoint and §6.3 before `DR #70.21` (moved 2026-12-24)

Moved verbatim; superseded by the current §4.5 and checkpoint.

Harness `628c173` (branch `m6-phase4b-harness`), **not merged**. Seeds `0..=19`, exploratory.
[Status before the diagnostic](milestone_6_phase_logs.md). Uncommitted evidence in `scratchpad/m6/`: `diag_regrow_return.md`, `diag_regrow_events.txt`.

- **Cause, found for all 19 failing `I` runs of 720 (25 events):** the gate admits a longer variant of the refuted law, as `DR #69.6` allows.
  A later removal edit strips the extra nodes. Removal edits never ask the gate. The checker is right.
- **Mostly the same law in disguise.** Over 60 events (4a arms included), 52 variants predict exactly what the refuted law predicts on every
  stored test and tail tick. The other 8 (one seed) differ on 1 tick of 149.
- **Stage 4a is affected:** on `0..=19`, 10 `I` and 20 `I-Rand` runs of `C1`-`C2` violate, 4 of them Clean; `C3` has none. `5_000..=5_099` was
  not checked. In 18 `I-Rand` runs and 1 `I` run the law stays to the end, so do not rely on the `I` / `I-Rand` contrast in §4.4.
- **Not observed:** the sleep-side removal sites. By reading, they have the same gap.
- **Decision: Level 2 rules.** 69.6 names only sprouts and promotions, so no fix is authorised yet. Level 1 recommends removing a cone
  that a removal edit cuts down to an excluded law, and excluding variants that predict the same on the stored ticks. Either one changes
  `C1`-`C2` records, so 4a reruns in full (`DR #70.19`). Packet: `scratchpad/m6/l2_removal_exclusion.md`.
- **Level-1 fix, held for the same brief:** the checker can report a returned law twice after a `Split` edit. The 19 are unaffected.
- **Not exercised:** `C2` promotion (0 gate calls) and `C4` refutation (0).

Checkpoint, §6.1 and §6.3:

**Checkpoint:** 2026-12-24. **Stage 4b failed the exact `G6.2` check; the cause is found (§4.5).** Next is a Level-2 ruling (§6.3).
Phases 3 and 4 stay open; `DR #71` waits for 4b.

- **Stage 4a:** closed, but its `I` and `I-Rand` arms have the §4.5 fault; a full rerun is expected. Reference on `0..=19`: `scratchpad/m6/m6_p4a_7020_s0_19.json` and `.jsonl`, made at `1eff613`. Census on
  `5_000..=5_099`: `scratchpad/m6/m6_p4a_c123.json`, hard checks pass, `t_20` 215 s. The 46 `C3` Noisy refutations of `I` are on ports 0
  and 1, none on the target: correct, not a defect.
- **Stage 4b (`C4`, promotion safety):** open. Code on `main`, verifier PASS (§4.3). Harness `628c173` on branch `m6-phase4b-harness`: **do not
  merge it, and do not delete the branch.** 19 of 720 `I` runs bring back a refuted law, by removal edits. The census has not started.

1. **Chief Scientist, `s2`:** `scratchpad/m6/l2_removal_exclusion.md` (does 69.6 bind removal edits; what happens to the 4a census).
2. Then a fresh Senior Scientist, who records the ruling and writes the fix brief, including the checker fix (§4.5) and sleep-side tests.
3. Held until then: the merge of `628c173`, its verifier, any 4a rerun, and step B (`5_100..=5_199`). Do not spawn from the 4b section of
   `brief_phase4.md`.

## Exclusion-rule wording before `DR #70.21` (moved 2026-12-24)

Plan §2.1(4):

- A candidate is excluded if and only if the `DR #69.4` law refutes it on one stored entry, or it has the refuted cone's signature, `Split` nodes ignored (`DR #70.17`); there is no exact-match gate (`DR #69.6`). This is enforced in wake replay (`replay.rs`), candidate sprouting (`sprout.rs`), and as a **schedule-independent** hard promotion gate (`S-A` and `S-B`). Every tick on which any tap up to `deepening_max_lag` could read an overridden sample is tagged and excluded from passive `FactBuffer` statistics and S-B statistic matching, so they never bias the passive distribution.

Execution §2, row `UMQ-M6-3`:

A candidate `H'` is excluded if and only if the `DR #69.4` law refutes it on one stored entry (with its own passive counts, `L(H')` and `s(H')`, and `j` = the entry's index), or it has the refuted cone's signature; signature and `L(H')` ignore `Split` (`DR #70.17`). Enforced in `replay.rs`, `sprout.rs`, and as a schedule-independent promotion hard gate (`S-A` and `S-B`); every tick on which any tap up to `deepening_max_lag` could read an overridden sample is excluded from passive `FactBuffer` and S-B statistics.

Parameter inventory (exclusion; test identity, shortened for size only):

- Exclusion (`69.6`, `70.17`): refuted signature or the `69.4` law on a stored entry; signature and `L(H')` bypass `Split`; an unpaid replay excludes
- Test identity (`70.20`): `H` and `L(H)` are taken with every `Split` bypassed, so a change that leaves this law on the port keeps its counts, `j`, threshold and verdict; any other change opens test `j + 1` with fresh counts. Cones match tests one to one, raw signature first, then `Split`-free identity

## §4.5 before `DR #70.23` (moved 2026-12-24)

Moved verbatim; superseded by the current §4.5.

Harness `628c173` (branch `m6-phase4b-harness`), **not merged**, seeds `0..=19`. Removal edits cut an admitted, longer variant down to the refuted
law in all 19 failing `I` runs. Findings and earlier status: [archive](milestone_6_phase_logs.md).

- **Ruling:** the exclusion rule binds every edit, and an excluded remnant is removed whole; a variant that predicts the same as the refuted law
  on an entry is judged at that law's price. `G6.2` counts returns by any route.
- **Fix: not written yet.** Brief: `scratchpad/m6/brief_phase4b_removal_fix.md`. It branches from `628c173`, because the `G6.2` checker exists only there.
- **Removal sites (read, not run):** three starvation sites in wake, the same three in sleep, the zero-sensitivity prune `wake.rs:656` and the periodic
  excision `wake.rs:739`. The diagnostic saw returns at `wake.rs:369`, `:378` and `:739` only. `wake.rs:656` also commits without asking the gate.
- **The census arms `I` and `I-Rand` have no `G6.2` audit at `628c173`;** the brief adds it as a hard check (`DR #70.22`).
- **Checker fix in the same brief:** it can report a returned law twice after a `Split` edit. The 19 are unaffected.
- **Not exercised:** `C2` promotion (0 gate calls) and `C4` refutation (0).

## §4.3 `C4` bullets, §4.4, §4.5 and §6 before the census rerun was recorded (moved 2026-12-24)

Moved verbatim; only headings and relative link targets changed. Superseded by the current sections.

- **Natural `C4` refutations on seeds `0..=1`: 0, not exercised, not a pass.** 25 of 36 active arm runs started a test, none refuted.
- **`C4` unit refutation (Level 1, 2026-12-24): no law change.** The gate's `C4` test plants a wrong-lag cone, `s(t) + q(t-1)`, Clean and
  Noisy. This tests the mechanism only. A cone born while queries run on every tick has `N_p = 0` and is never refuted, and a query-blind
  cone gets no 69.4 test (derived, not run). Expect about 0 natural `C4` refutations in 4b: "not exercised", not a pass.

**4.4 Stage 4a: superseded, full rerun ordered (`DR #70.22`)**

**The first `C1`-`C3` census (`1eff613`, `5_000..=5_099`) is superseded whole**, including its `I` / `I-Rand` contrast: its learner let removal
edits bring refuted laws back. Old table: [archive](milestone_6_phase_logs.md). Do not mix its rows with new ones.

- **Duty for the rerun:** report the old and the new `I` / `I-Rand` contrast side by side. The rerun stands whatever it shows.
- A learner change prompted by the rerun's rates, not by a failed hard check, returns to Level 2.

**For `DR #71` (not ruled here; seen after the old data, so not blind; recheck the counts on the rerun):**

- `G6.4` must say which ports count as wrongful. Only port 2 carries a true `A`-reading law; "zero Clean on any port" would penalise correct refutations.
- **`I` acts before the twin's target lock** in 8 old seed-cells, each on `C2` and `C3`, all Noisy: it probes port 0 first. The twin's flag is
  still free of `I`, but it is read later than 70.14 says.
- **Raw KT differences are not noise-matched:** arms end wake at different ticks, and in 584 of 2700 old units the oracle's own causal loss
  differs between `I` and the twin. Read causal regret, not raw paired KT, until this is settled.
- **Open: `L_min` for `G6.4`.** Level-1 calculation from `src/metrics/mdl/external.rs:33`, for `DR #71` to confirm: one wire costs
  `4 + log2(inputs * outputs)` at any `k`. That is 6.00 bits for 2 x 2 (`C1`), 7.17 for 3 x 3 (`C2`, `C3`) and 5.00 for 2 x 1 (`C4`). The smallest
  tested values on `0..=19` agree for `C1` (6.00) and `C4` (5.00); on `C2` and `C3` no one-wire law was tested. The 6.16 of 70.21 was inferred from
  an event on `C1`, but 7.16 there is the evidence `Lambda`; the first-test threshold is 7.00. Both bounds together, `ports * 2 * 2^-L_min`, give
  at most 0.063 (`C1`), 0.042 (`C2`, `C3`) and 0.063 (`C4`) per Noisy seed, below 0.15.

**4.5 Stage 4b step A: `G6.2` failed; ruled by `DR #70.21` and `70.23` (2026-12-24)**

Harness `628c173` (branch `m6-phase4b-harness`; merged with the fix as `2bf2836`), seeds `0..=19`. Removal edits cut an admitted, longer variant down to the refuted
law in all 19 failing `I` runs. Findings, removal sites and earlier status: [archive](milestone_6_phase_logs.md).

- **Ruling:** the exclusion rule binds every edit, and an excluded remnant is removed whole; a variant that predicts the same as the refuted law
  on an entry is judged at that law's price. `G6.2` counts returns by any route.
- **What `G6.2 = 0` means:** no law *excluded by the rule* returned. It does not mean that no false variant was admitted: one whose reads force
  spacing 2 is excluded only about 3% of the time on an entry with 40 scored ticks (replica figure). This is a loss of power, not of soundness.
- **Fix: on `main`, verifier PASS at `3034fbe`:** 531 passed, 0 failed, 2 ignored; golden traces and retained baselines pass. Evidence (uncommitted):
  `scratchpad/m6/verify_phase4b_removal_fix_2.log`, `scratchpad/m6/retained_phase4b_removal_fix_2.json`. Not rerun at `3034fbe`: the smoke on `0..=1`
  and the revert checks. The census order of `70.22` stands.
- **Hash pointer:** the branch was rebased before the merge, so `440e595`, which `DR #70.23` cites, is not in `main`'s history. Its replay there is
  `7be3a70`, with the same `src/`, `tests/` and `scripts/`. Keep branch `m6-phase4b-removal-fix`, which holds the original.
- **Failed check on record: `440e595` (replay `7be3a70`),** `a_true_law_is_excluded_no_more_often_than_the_bound`. Constants fixed before the run: 10,000 trials, 40 scored
  ticks, noise 1/10, seeds 7021-7023. Its false-world check passed for laws 0 and 1 and **failed for law 2**. Cause: too little power at 40 ticks
  with spacing 2 (`Lambda = 3.04` against 8.17); the gate follows `69.4` there. Never amend, squash or drop this commit.
- **Replacement power check (`70.23`), passes at `3034fbe`:** 3 laws, 200 false worlds each, 240 scored ticks, seeds `7024 + law`, at least 195 excluded per
  law. The length was chosen after the failure, from a replica, so the check is not blind. The verifier log shows the pass, not the three counts.
- **Bound part of that test:** 0 of 10,000 exclusions per law, limit 66. This says only "bound not violated". 34.7 is an upper bound, not an expected
  count. The test would catch the loss of nearly the whole code price, not a smaller error, and it cannot detect wrong do-tick labels or spacing.
- **Not exercised:** `C2` promotion (0 gate calls) and `C4` refutation (0).

### 6. Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); the Senior
Scientist keeps it current and `<= 3 KB`.

**Checkpoint:** 2026-12-24, base `3034fbe`. **The removal fix (`DR #70.21`-`70.23`) is verified PASS. Next: one worker for the census rerun (§6.3).**
Phases 3 and 4 stay open; `DR #71` waits for 4b.

### 6.1 Status

- **Phases 0a-2:** complete ([F1-F4 census](../evidence/m6/phase1_feasibility_census.md); Phase 2 verified PASS at `4e8c428`, §4.2).
- **Phase 3:** code complete, verified PASS; open until 4b closes (`DR #70.19`).
- **Removal fix:** on `main`, verifier PASS at `3034fbe` (531 passed, 0 failed, 2 ignored; golden and retained pass; evidence in §4.5).
- **Failed check on record:** `440e595` (cited by `DR #70.23`) is not in `main`'s history; its replay is `7be3a70`. Keep branch `m6-phase4b-removal-fix`.
- **Stage 4a:** open. The old census is superseded whole (§4.4); the full rerun has not started.
- **Stage 4b (`C4`, promotion safety):** open. Code and harness on `main`. The census (step B) has not started.
- **Pre-registration (plan §6):** signed; covers Phases 2-4. Confirmatory runs need `DR #71`; the holdout needs `S3`.

### 6.2 Open obligations

- The fix changes `C1`-`C3` active records by design. The `P-W`, `P-S`, `X` records must not change; if one does, stop and escalate. Tune nothing to 4a results. One learner commit serves 4a and 4b.
- `t_20 <= 30 min` covers 4a plus 4b.
- 4b: `X-dB` diagnostic, non-blocking, `k = 4` by `P` (70.1, 70.11).
- After 4b: the plan §2.2 tables and the §2.1 binding rows for `explore-m6`.
- `DR #71` waits for 4b or a Level-2 `M6a`/`M6b` split. It must settle the four §4.4 items (`G6.4` ports, early actions of `I`,
  unmatched KT noise, `L_min`), and that natural `C4` refutations are expected near 0 (§4.3). A `G6.3`-`G6.5` cell with no Rule-9
  basis is characterisation (plan §4.2(3)); `k = 4`, `q = 0.025` stays non-gating (70.9); `I` and `X` differ by masking.

### 6.3 Next dispatch

**One worker** from `main`: `scratchpad/m6/brief_phase4_rerun.md` (`requires-auth: none`; no code, no commit). It runs the `DR #70.22` order and starts a step
only if every hard check of the step before passed: `0..=19` (4a and 4b step A); `5_000..=5_099` (4a); `5_100..=5_199` (4b step B, the census). `G6.2` on
`I` and `I-Rand` is a hard check in every step. The smoke on `0..=1` does not replace `0..=19`. A nonzero `removal_gate_unpaid` returns to Level 2.

Then a fresh Senior Scientist writes the tables and the old and new `I` / `I-Rand` contrast. Older 4a, 4b and removal-fix briefs are spent: do not dispatch them.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.` (The harness weekly-cap band still applies.)

## Plan §5 items 1 and 6: Phase 1 checkpoints closed by `DR #70` (moved 2026-12-24)

Moved verbatim from the [M6 plan](../milestone_6_plan.md) §5; only relative link targets changed. `§` references are to that document.

- **Phase 1 feasibility kill/revisit (`DR #70`, before any substrate investment):** per task family, (a) `F1` low: passive arms do not lock the spurious theory, so the task is not confounded (`adv_act_5`). Tighten the MDL asymmetry (§3.1); never hobble `P-S`. (b) `F2 ≈ 0`: there is no causal headroom; redesign the task. (c) `F3` fails on every `X` schedule: because no single schedule dominates (§2.2), this is not a kill. `DR #70` either revises the true mechanism toward a passively solved motif class, or opens Phase 2 for that family as *exploratory*. In the exploratory case, Phase 4 decides: if `I` passes where every `X` failed, that is a valid targeting finding; if `I` fails too, record the bottleneck as post-refutation re-learning, not interventional epistemology, and escalate. Never compensate by subsidising `I`.
- **Scope split checkpoint (`DR #70`, end of Phase 1):** The Charter M6 success criterion ("planted spurious correlations are refuted by intervention") is carried by `C1`–`C3`. `C4` ($L^*$ queries) adds efference-copy Mealy machinery. If `C4` fails `F1`/`F2` (or `F3` under §5.1(c)), or its projected `t_20 > 30 min`, while `C1`–`C3` pass, the Chief Scientist authorises **`M6a` (`C1`–`C3`, `G6.1`–`G6.4`) / `M6b` (`C4`, `G6.5`)** at this checkpoint rather than discovering the problem in Phase 4 ([Charter §7.1](../foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights)). **Ruled:** `C1`-`C3` go; `C4` exploratory; no split now; split rule in `DR #70.12`.

## Text superseded by `DR #70.24` (moved 2026-12-24)

Verbatim from the plan, the execution document and the census result; only layout and relative links changed.

### Plan §4.1 `G6.1`, §4.3 `G6.1` and §6 Phase 4, before `DR #70.24`

| Gate | Regime | Requirement | Mode | Basis |
| :--- | :--- | :--- | :--- | :--- |
| **`G6.1`** | `Clean` & `Noisy` | **Invariants, Conservation & Compute Parity:** `excluded_cases == 0`, `sprout_blocked_max_nodes == 0`, `consolidation_budget_exhausted == 0`, `max_tick_diff == 0`, `max_conservation_err <= 1e-11`, `raw_ratio_i <= 1.0`, `self_intervened_reward_abs == 0.0`, `action_port_scored == 0`, `common_pre_action_digest_identical`, `observation_first_violations == 0`. | **`exact_mode = true, P_target = 1.0`** (locked now) | Exact analytical conservation ($\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$) and deterministic metering proven in `m2b`–`m5`. |

| Gate / Task Label | Keys |
| :--- | :--- |
| **`G6.1:<task>`** | `sprout_blocked_max_nodes`, `consolidation_budget_exhausted`, `g61_max_tick_diff`, `g61_max_conservation_err`, `g61_raw_ratio_i_max`, `g61_raw_ratio_i_p95`, `g61_self_intervened_reward_abs_max`, `g61_action_port_scored_max`, `g61_pre_action_digest_mismatches`, `g61_observation_first_violations` |

- **Phase 4 active census (`5_000..=5_199`, `I` vs `I-Rand` vs `X`):** run at `3034fbe`, hard checks passed; open until Level 2 rules

### Execution §2.1 rows before `DR #70.24`

| Suite / bank | Counter | Total | Attribution | Disposition | Rationale |
| :--- | :--- | ---: | :--- | :---: | :--- |
| `explore-m6` (`5_000..=5_199`) | `lag_horizon_bound` | 2786 | `C4` only, every arm and cell | Pending Level 2 | Limit 12; true `C4` lags are at most 6. |
| same, promotion units | `gate_rejected_unpaid` | 33 | `C1`, `I`, `S-B`; 32 at `k2` Clean | Pending Level 2 | Replay did not fit in the episode budget. |
| same, promotion units | `consolidation_budget_exhausted` | 2818 | `C1` and `C2`, `I` and twin | Pending Level 2 | `G6.1` requires exactly 0. |
| `verify-m6` (`dev` + `conf` + `holdout`) | `<To be populated Phases 6–7>` | `—` | `<Attribution via binding_attribution.py>` | `<Pending DR #72>` | `<To be completed before S4>` |

### Execution §4.4 opening and §4.5 bullets before `DR #70.24`

All hard checks passed. Old and new `I` / `I-Rand` contrast side by side, definitions and all counts: [census tables](../evidence/m6/phase4_active_census.md). The first census (`1eff613`) stays superseded
([archive](milestone_6_phase_logs.md)).

- **`G6.2` on `I` and `I-Rand`: passed in each of the three steps** (`0..=19`, `5_000..=5_099`, `5_100..=5_199`), 0 violations, `removal_gate_unpaid` 0. The first run of step A
  had failed; `DR #70.21` and `70.23` ruled the fix. History: [archive](milestone_6_phase_logs.md).
- **Promotion safety:** 0 violations, but `C1` `S-B` at `k2` Clean was **not exercised**: all its gate calls were unpaid (4 of 4, 32 of 32). `C2` made 13 gate calls on
  `5_100..=5_199`, 3 of them by `I`.
- **Open at Level 2:** `lag_horizon_bound`, `gate_rejected_unpaid`, and `consolidation_budget_exhausted` against `G6.1` (§2.1). Packet: `scratchpad/m6/l2_phase4b_bindings.md`.

### Execution §6 before `DR #70.24`

**Checkpoint:** 2026-12-24, base `cc249ac`. **The census rerun (4a and 4b) is done and recorded. Next: the Level-2 answer on three counters (§6.3).**

#### §6.1 Status

- **Phases 0a-2:** complete.
- **Phase 3:** code complete, verified PASS. **Phase 4:** all three census steps ran at `3034fbe` and passed their hard checks, `G6.2` on `I` and `I-Rand` included
  (§4.4, §4.5). Step A and the harness brief are closed. **Both phases stay open until the Level-2 answer.**
- **Results:** [census tables](../evidence/m6/phase4_active_census.md). Raw files, uncommitted: `scratchpad/m6/m6_rerun_*`.
- **Failed check on record:** `440e595` (cited by `DR #70.23`) is not in `main`'s history; its replay is `7be3a70`. Keep branch `m6-phase4b-removal-fix`.
- **Pre-registration (plan §6):** signed; covers Phases 2-4. Confirmatory runs need `DR #71`; the holdout needs `S3`.

#### §6.2 Open obligations

- **Level 2, being ruled:** `scratchpad/m6/l2_phase4b_bindings.md` (§2.1, `explore-m6` row). One option there would need a new budget law and a rerun.
- `DR #71` must settle the §4.4 items (`G6.4` ports, early actions of `I`, unmatched KT noise, `L_min`, and the new passive-loss item). A `G6.3`-`G6.5` cell
  with no Rule-9 basis is characterisation (plan §4.2(3)); `k = 4`, `q = 0.025` stays non-gating (70.9); `I` and `X` differ by masking.
- Tune nothing to the census rates. A learner change means a rerun of 4a and 4b (70.19, 70.22).

#### §6.3 Next dispatch

1. Wait for the Level-2 ruling. Do not dispatch a worker before it.
2. Then a fresh Senior Scientist enters the dispositions in §2.1, closes Phases 3 and 4 if the ruling allows it, and writes the `DR #71` packet (Phase 5, §4).
   If the ruling orders a derived change, the Senior writes that worker brief first.

The rerun, 4a, 4b and removal-fix briefs are spent: do not dispatch them.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.` (The harness weekly-cap band still applies.)

### Census result, two bullets before `DR #70.24`

- **Hard checks passed in every step,** including `G6.2` on `I` and `I-Rand` (0 violations). This means only that no law excluded by the rule returned, not that no
  false variant was admitted (`DR #70.23`). The largest conservation error was 8.6e-14.
- **Not exercised:** promotion on `C1`, `I`, `S-B`, `k2` Clean. All its gate calls were unpaid (4 of 4, 32 of 32), so its zero violations say nothing.

## Phase 0b tasks and log, and the Phase 3 deliverables row (moved 2026-12-24)

Verbatim from the execution document §3.2 and §4; only relative links changed.

1. **Register `M6_HOLDOUT` (`60_400..=60_499`)** directly in `HOLDOUT_BANKS` with `allow_with_flag: false` from Phase 0b so every CLI command refuses it globally until Phase 5 (`DR #71`) opens it strictly for `verify-m6 --holdout`.
2. **Register M6 non-holdout ranges in `RESERVED_SEED_RANGES`:**
   - `5_000..=5_199`: owner `"explore-m6"` (`M6_Exploratory`);
   - `5_200..=5_399`: owner `"verify-m6"` (`M6_LockedDev`);
   - `20_800..=20_899`: owner `"verify-m6"` (`M6_Confirmation`, promoted to `HOLDOUT_BANKS` with `allow_with_flag: false` immediately after Phase 6 confirmation runs—pass or fail).
3. **Clean up retired M5 branches in `check_milestone_seed_range`:** Replace stale `"explore-m5"` with `"explore-m6"` (refusing `--holdout`) and disable `allow_holdout && suite_id == "verify-m5"` (since `M5_HOLDOUT` is permanently sealed).
4. **Land `tests/m6_seed_guard.rs`** (and update [`src/stats_tests.rs`](../../src/stats_tests.rs)) testing cross-owner isolation, boundary overlaps (`start - 1`, `end`, `u64::MAX` overflow), `--holdout` attempts, and refusal across `verify-m2a..verify-m5`, `census-m4b`, `explore-m4a`, and `study`.

**Phase 0b log (third attempt; Level-2 Chief Scientist ruling, no DR):**

- Ruling (binding): (1)(b) every edit to `HOLDOUT_BANKS` / `allow_with_flag` / `HoldoutRangeSpec` goes only through the hooked Edit/Write tool (never Bash/sed/heredoc/python); `seal` authorization scoped to `src/stats.rs` (additive `M6_Holdout` entry and removal of the `verify-m5` holdout branch), `src/stats_tests.rs`, `tests/m6_seed_guard.rs`; no `allow_with_flag: true` is introduced; `M5_LockedDev` keeps its specific `status_note`. (2) Option A: in `tests/cli.rs::all_holdout_guards_share_closed_boundaries_and_status` the `(60_000, 60_399)` row uses `upper_safe = 60_500` (`60_400..=60_499` is `M6_Holdout`); other rows keep `end + 1`; `60_400`/`60_499` are `is_err` and `60_500` `is_ok` for every listed suite with `allow ∈ {false, true}`, plus `explore-m4a`, `census-m4b`, `study`, and `verify-m6 --holdout`; `verify_m4b` `60_400`→`60_500` `is_ok` plus `check_verify_m4b_seed_range(60_400, 20, 1, false).is_err()`.
- Disclosure: an earlier Phase 0b attempt applied guard-pattern hunks to `src/stats.rs` through a Bash path, bypassing the Edit/Write hook; that diff was discarded and kept only as a read-only reference. This attempt re-typed every edit with the Edit/Write tools; the only Bash touch of the guard files is the repository-sanctioned `cargo fmt` formatter run.

| Phase | Scope, Runnable Tooling & Deliverables | Role / Effort | Executable File Allowlist | Exit Gate & Golden-Trace Rule |
| :---: | :--- | :---: | :--- | :--- |
| **3** | **Active Interventional Learner (`src/structural/action/`), Sequential KT Refutation & Counterexample-Guided Recovery:** Implement `src/structural/action/{mod,query_planner,refutation,tests}.rs` (observation-first gate on the `DR #69.2` trigger, or the 69.3 fallback, Comparator Distinguishing Query, Sensitivity Falsification Probe, $L^*$ Coverage Query, `RandomExploratory` ablation mode, Ville-bounded sequential refutation per Plan §2.1(4) & early corroboration); wire `CounterexampleBuffer` enforcement into `replay.rs`, `sprout.rs`, and `promotion/` as a schedule-independent hard gate (`S-A` and `S-B`, `adv_act_6`), and exclude tagged interventional frames from passive `FactBuffer`/S-B statistics (`sleep_ops.rs`); meter all query/replay evals `1:1` in `ComputeLedger`; integrate into `learner/wake.rs` & `action_runner.rs`. `C4`-only code (`QuerySymbols` path, efference inputs, coverage query) lands last, in separate commits after the `C1`-`C3` path is green (`DR #70.12`). **Status: code complete, `C1`-`C3` at `1af342e`, `C4` at `2549067`, both verified PASS. Closed with 4b (§6). `C4` unit refutation uses a planted cone: a mechanism test only (§4.3).** | `implementer` (`xhigh`) | `src/structural/{mod,interventions,sleep,action/*,learner/*,growth/{mod,replay,sprout,sprout_comb,redundancy},promotion/*}.rs`, `src/harness/{action_runner,action_tasks,m6_explore}.rs`, `src/metrics/mdl/palette.rs`, `src/structural/surgery/{editable/runtime,editable/surgery,palette}.rs` *(action-port count only, §4.3)*, `src/substrate/{circuit,invariants,eval}.rs` *(efference commits only)*, `tests/m6_action_refutation.rs`, `docs/parameter_inventory.md` | `golden_traces` bit-identical (`ActionMode::Disabled` default); `tests/m6_action_refutation.rs` 100% green (`adv_act_1..6`, Clean & Noisy unit refutation on `C1`/`C2`/`C4` and `0` wrongful refutations on Clean `C3`; Clean `C2` refutation actuated by `excise_port_comparator` from the sequential law, independent of `ComparatorWakeWindow` thresholds). |

## Plan §2.2 item 1: Phase 1 census specification (moved 2026-12-24)

Moved verbatim from the [M6 plan](../milestone_6_plan.md) §2.2 after Phase 1 closed (`DR #70`). `§` references are to that document.

1. **Phase 1 fail-early feasibility census (`5_000..=5_099`; built before any learner, economy, or substrate change).** H10 can fail for reasons detectable with **no action machinery**, so Phase 1 needs only the `InteractiveGenerator` and task families. It runs `P-W`, `P-S` (`S-A`, `S-B`), and an **exogenous-intervention control `X`**: the unmodified passive learner fed the generator under harness-applied open-loop $\text{do}(A)$ schedules (no reward masking needed). The schedules come from a fixed, derived set: `X-U` (seeded uniform $\text{do}(A)$ on every tick, the randomised-trial design), `X-O` (oracle-targeted: $\text{do}(A)$ only on ticks where the planted spurious and true laws predict different $B$, which is known by construction), and for `C4` `X-dB` (a de Bruijn query sequence of least order $n$ with $2^{k(n-1)} > \max(6, 12)$: $n = 5, 3, 2$ at $k = 1, 2, 4$; `DR #70.1`). **Dominance:** because the environment and seeds are deterministic, every realised `I` action tape is itself an open-loop schedule, so the *class* of exogenous schedules contains every `I` trajectory. No *single* schedule dominates context-sensitive actions, though: `X-U` dilutes the discriminating probes and perturbs the passive statistics that re-learning needs. Each `(task, k, regime)` cell reports:
   - **`F1` — confounding holds (`adv_act_5`):** the rate at which the passive arms have locked the spurious dependence at the §2.1(3) lock tick, i.e. the earliest tick at which `I` could act (`spurious_locked_pre_action`). A low rate means the task does not isolate H10.
   - **`F2` — causal headroom:** $L_{\text{eval}}^{\text{causal}}$ of the frozen passive circuit minus that of the clean causal oracle, in bits per symbol. If this is about `0`, no interventional advantage is measurable.
   - **`F3` — recoverability (positive control, not a ceiling):** whether any schedule in the `X` set learns the true mechanism (zero sensitivity to `BoundaryIn(A)` over all delay taps, with causal loss near the oracle) within budget $T$. A pass is *sufficient* evidence that the learner can re-learn the true law from interventional data. A failure across the whole set is strong but *inconclusive* evidence of a re-learning bottleneck, and it is ruled under §5.1(c), not treated as an automatic kill.
   - **`F4` — dependence-variant count:** the number of distinct passively-equivalent $A$-dependent cones `X` passes through (lag and `g` variants), descriptive only; it may not size the `CounterexampleBuffer` (`DR #70.7`).
   `DR #70` reviews `F1`–`F4` per task family *before* Phase 2 opens.

## Execution §4.4: the items for `DR #71`, before its part 2 rerun (moved 2026-12-24)

Superseded: ruled in `DR #71`, part 1, and recounted in the [census tables](../evidence/m6/phase4_active_census.md).

**Ruled since in [`DR #71`, part 1](../decision_records.md#dr-71-part-1), which stays open; it governs over the items below.**

**For `DR #71` (not ruled here; seen after the old data, so not blind). The text is unchanged; "old" is the first census:**

- `G6.4` must say which ports count as wrongful. Only port 2 carries a true `A`-reading law; "zero Clean on any port" would penalise correct refutations.
  *Rerun:* port 2: 0 refutations by either arm. Other ports, all Noisy: `I` 46, `I-Rand` 1.
- **`I` acts before the twin's target lock** in 8 old seed-cells, each on `C2` and `C3`, all Noisy: it probes port 0 first. The twin's flag is
  still free of `I`, but it is read later than 70.14 says.
  *Rerun:* the same 8 on each task. On `5_100..=5_199` (`C2`): `I` 13, `I-Rand` 26.
- **Raw KT differences are not noise-matched:** arms end wake at different ticks, and in 584 of 2700 old units the oracle's own causal loss
  differs between `I` and the twin. Read causal regret, not raw paired KT, until this is settled.
  *Rerun:* 576 of 2700.
- **Open: `L_min` for `G6.4`.** Level-1 calculation from `src/metrics/mdl/external.rs:33`, for `DR #71` to confirm: one wire costs
  `4 + log2(inputs * outputs)` at any `k`. That is 6.00 bits for 2 x 2 (`C1`), 7.17 for 3 x 3 (`C2`, `C3`) and 5.00 for 2 x 1 (`C4`). The smallest
  tested values on `0..=19` agree for `C1` (6.00) and `C4` (5.00); on `C2` and `C3` no one-wire law was tested. The 6.16 of 70.21 was inferred from
  an event on `C1`, but 7.16 there is the evidence `Lambda`; the first-test threshold is 7.00. Both bounds together, `ports * 2 * 2^-L_min`, give
  at most 0.063 (`C1`), 0.042 (`C2`, `C3`) and 0.063 (`C4`) per Noisy seed, below 0.15.
  *Rerun:* smallest tested values unchanged, 6.00 (`C1`) and 5.00 (`C4`).
- **New: passive loss.** On `C1` `k1` Clean, `I` ends with a higher passive loss than the twin in 22 of 100 seeds (4a) and 17 of 100 (`5_100..=5_199`), above the
  provisional `pi_max` of 0.10 (plan §4.2(2)).

## Plan §2.2 item 2 and §6 rows for Phases 0 to 4 (moved 2026-12-25)

Moved verbatim from the [M6 plan](../milestone_6_plan.md); only relative link targets changed. `§` references are to that document.
The "pending" entries in the §6 rows were already out of date: these phases are closed.

### Plan §2.2, item 2

2. **Phase 4 active census (`5_000..=5_199`):** paired equal-compute Arms `P-W`, `P-S` (`S-A`, `S-B`), `X`, `I`, and `I-Rand` on `C1`–`C3` (`5_000..=5_099`), on `C4` plus promotion safety (`5_100..=5_199`), and, before the `G6.4` lock, once on `C3` alone (`5_100..=5_199`, `DR #71`, 71.10) (`0` excluded laws live again by any route, `adv_act_6`, `DR #70.21`; promotion half per `DR #70.18`; the `G6.2` check is hard on `I` and `I-Rand` in both ranges, `DR #70.22`), at $k \in \{1, 2, 4\}$, `Clean` and matched-per-bit `Noisy` ($q \in \{0.01, 0.025\}$). It records `t_20`, conservation error, compute parity, per-cell refutation rates, refutation latency vs. the `DR #69.4` law, causal KT deltas, `C3` false-refutation rates vs. the `DR #69.4` bound, the gap between `I` and the best `X` schedule (`X*`), and `--binding-trace` attribution.

### Plan §6

- **Phase 0a/0b doc hygiene & global M6 seed guards (`5_000..=5_199`, `5_200..=5_399`, `20_800..=20_899`, blocked `60_400..=60_499`):** 0a done; 0b merged `4738392`, verifier pending.
- **Phase 1 fail-early feasibility census (`F1`–`F4`, `5_000..=5_099`) & `DR #70` (go / revisit / `M6a`–`M6b` split):** `C1`-`C3` go; `C4` exploratory; no split then; split rule in `DR #70.12`. Split since by 71.11: `M6a` = `C1`-`C3`, `M6b` = `C4`.
- **Phase 2 Chief Scientist `DR #69` (refutation law, masking, counterexample capacity + `ring_period_bound` disposition) & substrate/conservation commit:** `DR #69` ruled (`bd7f805`); commit `<Pending Phase 2>`
- **Phase 4 active census (`5_000..=5_199`, `I` vs `I-Rand` vs `X`):** run at `3034fbe`, rerun at `9d6123a` (`DR #71`); the checks run passed, but the promotion units did not meet the `G6.1` zero clause as then written. Bindings ruled in `DR #70.24`, no rerun ordered. Phase 4 closed 2026-12-24: verifier PASS at `bd96b62`, strict baselines at `e32fae1`. This locks no gate

## Execution §4.5 and §6 before the confirmation run was recorded (moved 2026-12-25)

Verbatim; only relative link targets changed. The checkpoint below is superseded: the seal has merged and the confirmation run has ended.

### Execution §4.5: Stage 4b: steps A and B done at `3034fbe`

- **Exact `G6.2` clauses on `I` and `I-Rand`: 0 violations in each of the three steps** (`0..=19`, `5_000..=5_099`, `5_100..=5_199`), `removal_gate_unpaid` 0. The first run of step A
  had failed; `DR #70.21` and `70.23` ruled the fix. History: [archive](milestone_6_phase_logs.md).
  The census never showed the gate stopping an excluded promotion: 0 were rejected as excluded. That ability rests on the fixtures of `DR #70.18`(1) alone, and
  on Clean the census adds almost nothing to the promotion half.
- **What `G6.2 = 0` means:** no law *excluded by the rule* returned. It does not mean that no false variant was admitted: one whose reads force
  spacing 2 is excluded only about 3% of the time on an entry with 40 scored ticks (replica figure). This is a loss of power, not of soundness.
- **`C4`:** `I` recovers less often than `I-Rand` in 6 of 9 cells, as often in 1, more often in 2; the twin never does. No advantage of guided queries shows here.
- **Promotion half of `G6.2`: exercised in few cells (`DR #70.24`(3)).** "Exercised" needs a completed judgement: gate calls with an entry, minus unpaid and pending.
  For `I`, 12 judgements in 8 of 36 cells on `0..=19` (Clean 0 of 12), and 42 in 13 of 36 on `5_100..=5_199` (Clean 1 of 12: `C1` `S-B` `k4`, 2 judgements). Every
  other cell is "not exercised", not a pass.
- **Exception to "hard checks passed" (`DR #70.24`(4)):** the promotion units did not meet the `G6.1` clause `consolidation_budget_exhausted == 0` as then written, in `I`
  and in the twin, on `0..=19` (245 / 342) and `5_100..=5_199` (1132 / 1686). The checker did not test it. The clause was narrowed after these counts were seen.
- **Hash pointer:** the branch was rebased before the merge, so `440e595`, which `DR #70.23` cites, is not in `main`'s history. Its replay there is
  `7be3a70`, with the same `src/`, `tests/` and `scripts/`. Keep branch `m6-phase4b-removal-fix`, which holds the original.
- **Failed check on record: `440e595` (replay `7be3a70`),** `a_true_law_is_excluded_no_more_often_than_the_bound`. Constants fixed before the run: 10,000 trials, 40 scored
  ticks, noise 1/10, seeds 7021-7023. Its false-world check passed for laws 0 and 1 and **failed for law 2**. Cause: too little power at 40 ticks
  with spacing 2 (`Lambda = 3.04` against 8.17); the gate follows `69.4` there. Never amend, squash or drop this commit.
- **Replacement power check (`70.23`), passes at `3034fbe`:** 3 laws, 200 false worlds each, 240 scored ticks, seeds `7024 + law`, at least 195 excluded per
  law. The length was chosen after the failure, from a replica, so the check is not blind. The verifier log shows the pass, not the three counts.
- **Bound part of that test:** 0 of 10,000 exclusions per law, limit 66. This says only "bound not violated". 34.7 is an upper bound, not an expected
  count. The test would catch the loss of nearly the whole code price, not a smaller error, and it cannot detect wrong do-tick labels or spacing.

### Execution §6: Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); the Senior
Scientist keeps it current and `<= 3 KB`.

**Checkpoint:** 2026-12-25, code base `5beeb21`. **Phases 0a-5 are closed. Phase 6 is open. The `G6.1` fix is merged and audited (PASS), and both development runs passed on it. The confirmation seal is written on its branch, not committed. Next: finish it. Then Level 2 decides on the confirmation run.**

#### §6.1 Status

Files are in `scratchpad/m6/`.

- **Gates:** `G6.3a`, `G6.3b`, `G6.4` locked on named cells (71.8, 71.9, 71.17). `G6.2a` gates all cells; `G6.2b` is reported and never gates (71.20).
- **Range 1, `5_200..=5_299`: first run FAILED** `G6.1` (`verify_m6_dev_s5200.json`; never overwrite it). **Rerun after the measurement fix: PASSED**, 0 unexpected record differences (`verify_m6_dev_s5200_rerun.json`).
- **Range 2, `5_300..=5_399`: PASSED**, run once (`verify_m6_dev_s5300.json`).
- Each run was judged alone at limit 7. Hashes: [71.23 results](decision_records_m6.md#dr-71-7123-results). Report: `handback_verify_m6_dev_runs_rerun.md`.
- **Confirmation bank:** unopened. **Token:** `closeout`, for the seal only; the Coordinator controls it.
- **Milestone split (71.11):** `M6a` = `C1`-`C3`; `M6b` = `C4`, `G6.5`, not started.
- Keep branch `m6-phase4b-removal-fix` (failed check `440e595`, §4.5).
- **Rule checks:** "Gates sized for the merge" is applied to the seal brief, the only one not yet dispatched. §5 rule 2 already points to the strategy document (`f5979cd`).

#### §6.2 Open obligations

- **Confirmation and holdout runs are not authorized**, and no brief for them may be written.
- **Wording:** 71.19 for `G6.4`; never that `G6.2` or `G6.2b` passed; never H10 under noise. Never pool the runs; tune nothing to seen rates.
- `I` / `X` masking (§4.2) is still unruled. No test covers the masked-reward wiring in `wake.rs`.
- **Before `S4`:** `verify-m6` counts need their own dispositions (§2.1); `S4` lists `M6b` as open.

#### §6.3 Next dispatch

1. **Finish the confirmation seal**, `brief_verify_m6_conf_seal.md` (now with change 4, a comment trim for the `src/stats.rs` budget), default effort. Uncommitted work: `wip_verify_m6_conf_seal.patch`. Ruling: `chief_verify_m6_seal_seed_guard.md`. It needs `closeout`.
2. **Do not merge the branch** `m6-seal-confirmation`. A fresh verifier audits it there, with the checks in the brief's `verifier:` line. Findings go to Level 1; any file outside the brief's list goes to Level 2.
3. After that PASS, return to Level 2 with both passing JSONs, the failed one and the audited branch, to ask for the confirmation run.
4. The seal merges only once that run ends (pass, fail or crash). Then clear the token and repeat the checks. The strict baselines come before `S3`.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.`

## Execution §6 before the `S3` ruling was recorded (moved 2026-12-25)

Superseded by `DR #71`, part 5. Verbatim, headings one level down.

### Execution §6: Resume Checkpoint (Coordinator Handoff)

The coordinator reads only this section (`python3 scripts/claude_watchdog.py resume`); the Senior
Scientist keeps it current and `<= 3 KB`.

**Checkpoint:** 2026-12-25, code base `a19f713`. **Phases 0a-5 are closed. Phase 6 is open. The confirmation run passed, once, and its seal is merged. The strict retained baselines passed at `a19f713`, but were saved as a log only; `S3` needs the JSON. Next: the evidence rerun, then the `S3` review. The holdout is not authorized.**

#### §6.1 Status

Files are in `scratchpad/m6/`.

- **Gates:** `G6.3a`, `G6.3b`, `G6.4` locked on named cells (71.8, 71.9, 71.17). `G6.2a` gates all cells; `G6.2b` is reported and never gates (71.20).
- **Development:** `5_200..=5_299` first FAILED `G6.1` (stays on record), then passed after the measurement fix; `5_300..=5_399` passed.
- **Confirmation, `20_800..=20_899`: PASSED** at `6c06db1`, judged alone (`verify_m6_conf_s20800.json`, `handback_verify_m6_conf_judge.md`). The bank is consumed and sealed at `a19f713`: no rerun, no diagnosis on its seeds.
- **Strict baselines:** `retained_strict_a19f713.txt`. Record of both, and of a contract breach in the seal: [71.22 results](decision_records_m6.md#dr-71-7122-results).
- **Token:** `closeout` cleared after the merge.
- **Milestone split (71.11):** `M6a` = `C1`-`C3`; `M6b` = `C4`, `G6.5`, not started.
- Keep branch `m6-phase4b-removal-fix` (failed check `440e595`, §4.5).

#### §6.2 Open obligations

- **Code freeze until `S3`:** any code change except the `src/stats.rs` split returns to Level 2 (`chief_verify_m6_confirmation_run.md`, 9).
- **`src/stats.rs` split:** 1,400 lines, no room left. Moves code only, in its own audited commit, before any change that adds lines there. Level 1 holds it until the `S3` ruling, which is asked about its timing.
- **Before `S4`:** `verify-m6` counts need dispositions (§2.1). `lag_horizon_bound` = 88 comes from development seeds 5331, 5349 and 5359; triage uses those only. `S4` lists `M6b` as open.
- **Wording:** 71.19 for `G6.4`; never that `G6.2` or `G6.2b` passed; never H10 under noise. Never pool the runs; tune nothing to seen rates.
- `I` / `X` masking (§4.2) is still unruled. No test covers the masked-reward wiring in `wake.rs`.

#### §6.3 Next dispatch

1. **Verifier**, `brief_verify_m6_s3_evidence.md`, on clean `main` after this checkpoint is committed: full `cargo test`, then the strict baselines with JSON output.
2. **After its PASS: Chief Scientist, stage `s3`**, `request_s3_verify_m6.md`. On a FAIL, return to Level 1; do not send the request.
3. No holdout brief or run before the `S3` ruling.

**Restart prompt:** `Run M6 from its resume checkpoint; stop when weekly quota is below 10%.`

## Execution §4.4, results and Level 1 decisions (moved 2026-12-26)

Verbatim; only relative link targets changed. "§4.5" and "plan" refer to the execution document and the M6 plan.

- **`I` beats the twin in every Clean `C1` and `C2` cell** (true law recovered in 74-100 seeds against 0-13), so plan §5(2) is not triggered. On `C2` `k4` 0.025 it does not (50 / 52).
- **Contrast, new against old:** unchanged in every `k4` and `C3` cell. `I-Rand` refutes more on `C1` `k1` (60 to 68, 32 to 41, 30 to 43), and there on Clean it
  recovers more than `I` (78 / 74).
- A learner change prompted by these rates, not by a failed hard check, returns to Level 2.

**`DR #71` part 2 rerun at `9d6123a`** ([rulings](../decision_records.md#dr-71-part-1); [tables](../evidence/m6/phase4_active_census.md); [earlier items](milestone_6_phase_logs.md)).
Exploratory; it gates nothing. All hard checks passed, and the learner records are unchanged. Level 1 decisions:

- **`C4` refutations: Level 1, accepted, no ruling needed.** All 12 (`I` 5, `I-Rand` 7; two seeds) are correct under 71.1: each law fits every passive tick and at most 76
  of 255 under queries. 71.1 sends only wrongful ones to Level 2. "Expect about 0" was a Level 1 forecast, not a gate.
- **Eligibility: new counts accepted, old ones superseded (71.2).** 7 seed-cells lost on each of `C2` and `C3` (`5_000..=5_099`), 14 on `C2` (`5_100..=5_199`), none gained. In each, `I`
  could probe before the twin's lock. The change removes successes of `I`, so it does not favour the hypothesis.
- **Removal gate: exercised in each step, on few edits.** Judged `I` / `I-Rand`: 2 / 3, 9 / 9, 7 / 11; unpaid 0. Not evidence of its power, which rests on the tests of §4.5.
- **Wrongful refutations: 0 among scored laws.** Off port 2 on `C3`, correct / unscorable: `I` 20 / 2 at 0.01, 21 / 3 at 0.025; `I-Rand` 1 / 0 at 0.025. On `C1` Clean, `I` also has 37 and 43 unscorable ones (4a, `5_100..=5_199`), on `A`'s own port.
- **Passive loss on `C1` `k1` Clean, recounted (71.5):** `I` worse in 21 and 15 seeds, still above `pi_max` 0.10. By seed these are exactly the refuted-but-not-re-learned
  ones: an association, not a tested cause. By the power rule it is characterisation (71.8).

## Execution §4 rows 4 to 7, and plan §6 rows for Phases 5 and 6 (moved 2026-12-26, `M6a` closure)

Moved verbatim from the [M6 execution document](../milestone_6_execution.md) and the [M6 plan](../milestone_6_plan.md); only relative link targets changed. `§` references are to those
documents. Some "to do" and "not opened" entries were already out of date when moved.

### Execution §4, rows 4 to 7

| Phase | Scope, Runnable Tooling & Deliverables | Role / Effort | Executable File Allowlist | Exit Gate & Golden-Trace Rule |
| :---: | :--- | :---: | :--- | :--- |
| **4** | **Full M6 Exploratory Census (`5_000..=5_199`), `G6.3b` Ablation & Binding Attribution, in two stages (`DR #70.19`): 4a = `C1`-`C3` on `0..=19`, then `5_000..=5_099`; 4b = `C4` and the promotion-safety units (`DR #70.18`) on `5_100..=5_199`, after the `C4` code lands. Status: closed 2026-12-24, verifier PASS at `bd96b62` (§6.1); runs done at `3034fbe`, rerun at `9d6123a` (§4.4, §4.5), bindings ruled in `DR #70.24`.** Run `arkhe explore-m6` on `0..=19` (`t_20 <= 30 min`) and `5_000..=5_199` (`/tmp/`) comparing `P-W`, `P-S` (`S-A` twin & `S-B`), `X` (exogenous schedule set; `X*` = best), `I` (`EpistemicGuided`), and `I-Rand` (`RandomExploratory`) across `C1`–`C4` ($k \in \{1, 2, 4\}$, `Clean` & `Noisy`) with `--binding-trace`; run `binding_attribution.py`; record measured exploratory feasibility & decomposition tables in `milestone_6_plan.md` §2.2, with separate columns for refutation (zero sensitivity to `A`) and re-learning (causal KT) (`DR #70.14`). Non-blocking `X-dB` diagnostic: a per-seed cyclic rotation and symbol relabelling of the same sequence (`DR #70.11`), with `k = 4` reported by `P` (`DR #70.1`). | `implementer` (`high`) | `src/harness/{action_tasks,action_runner,m6_explore}.rs`, `docs/{milestone_6_plan,milestone_6_execution}.md`; stage 4a adds the counter, CLI, test and script files listed in its brief (Level 1) | `golden_traces` bit-identical; `t_20 <= 30 min` for 4a plus 4b; `0` `SproutBlockedMaxNodes`; conservation `<= 1e-11`; `raw_ratio_i <= 1.0`; feasibility tables recorded. *(Escalate on §5 kill/revisit trigger.)* |
| **5** | **(`G6.1`-`G6.4` locked, `DR #71` closed 2026-12-24, 71.17; `G6.5` is in `M6b`, 71.11. `M6_HOLDOUT` registry opening still to do; it grants no run.) Pre-Registration Gate Lock (`G6.1`–`G6.4`), Exact Power Table & Strict `M6_HOLDOUT` Opening (`DR #71`):** Escalate `<= 3 KB` feasibility & exact power packet from `5_000..=5_199` to Chief Scientist (`S2`); lock `P_target`, `PairedEffectTest` margins, machine-enforced Option D tail bounds, honest Rule-11 characterization boundaries, and preliminary §2.1 binding dispositions; update `milestone_6_plan.md`, `milestone_6_execution.md`, & `parameter_inventory.md`; open `M6_HOLDOUT` (`60_400..=60_499`, `allow_with_flag: true` strictly for `verify-m6 --holdout`) in `src/stats.rs` + `tests/m6_seed_guard.rs`; record `DR #71`. | `chief-scientist` (`S2`) + `implementer` (`high`) | `src/{stats,stats_tests}.rs`, `tests/m6_seed_guard.rs`, `docs/{milestone_6_plan,milestone_6_execution,parameter_inventory,decision_records}.md` | `golden_traces` bit-identical; `m6_seed_guard` & `stats` tests pass; exact power table (`> 99%` on all primary gated cells) & `DR #71` committed before Phase 6. |
| **6** | **Registered `verify-m6`, Dev (`5_200..=5_399`), Confirmation (`20_800..=20_899`), Immediate Confirmation Seal & Pre-`S3`:** Add thin, modular `src/verify_m6/{mod,registry,controls,eval,gates,paired_audit,witness,tests}.rs` (reusing `action_runner.rs` & `stats_paired.rs`; each file `<= 1,400L`), with the `DR #70.24` clauses of `G6.1` and the "exercised" label tested in code; wire `verify-m6` (`src/lib.rs`, `tests/cli.rs`, `scripts/inspect_verify_json.py` + tests); run clean `0..=19`, dev `5_200..=5_399`, and untouched confirmation `20_800..=20_899` (`/tmp/`); **immediately seal `20_800..=20_899` (`allow_with_flag: false` in `HOLDOUT_BANKS`) after confirmation runs—pass or fail**; run `binding_attribution.py` & `check_retained_baselines.py --require-clean`; request `S3`. | `implementer` (`high`) | `src/verify_m6/*`, `src/{lib,stats,stats_tests}.rs`, `tests/{cli,m6_seed_guard}.rs`, `scripts/{inspect_verify_json,test_inspect_verify_json}.py`, `docs/{milestone_6_plan,milestone_6_execution}.md` | `verify-m6` passes `G6.1`, `G6.2a`, `G6.3a`, `G6.3b`, `G6.4` (`M6a`, no `C4`) (`StratifiedGateAudit` + `PairedEffectTest`) on dev & conf (`excluded_cases == 0`, finite enforced tails); `20_800..=20_899` sealed immediately; `check_retained_baselines.py --require-clean` passes `m2a`–`m5` + `golden_traces`. |
| **7** | **Holdout (`60_400..=60_499`), Immediate Seal, Tooling Closeout & `S4` (`DR #72`):** *(After Chief Scientist `S3`)* Execute single-shot holdout once $\to$ `docs/evidence/m6/verify_m6_holdout_60400_60499.json` (form: §1), with `--binding-trace` and without `--witness-out`. The causal witness `docs/evidence/m6/reusable_axiom_m6_causal_witness.json` comes later from a development range, labelled "development seeds, not holdout evidence"; the `S4` request asks for that run. The holdout seal is audited on a branch before the run and merged once it ends; **7a (immediate post-holdout, pass or fail):** seal `60_400..=60_499` & retired `5_000..=5_199` (`allow_with_flag: false`), delete `explore-m6` (`src/harness/m6_explore.rs`, `Commands::ExploreM6`), wire `"m6"` into `scripts/check_retained_baselines.py`, `scripts/baseline_checks/*`, `scripts/test_check_retained_baselines.py`, `scripts/inspect_verify_json.py`, and `docs/retained_baselines.json`, complete §2.1 binding dispositions; **7b:** run `check_retained_baselines.py --require-clean --rebuild --json-out docs/evidence/m6/retained_baselines_closeout.json`, write `docs/evidence/m6/phase7_holdout_attainment.md`, update `milestone_invariants.md`, `research_record.md`, `milestone_6_plan.md`, `milestone_6_execution.md`, & Charter §7 (`M6a` closed, `M6b` open; DR #72), obtain `S4` (`DR #72`). | `implementer` (`high`) + `chief-scientist` (`S3`/`S4`) | `src/{lib,stats,stats_tests}.rs`, `src/harness/{mod,m6_explore}.rs`, `tests/{cli,m6_seed_guard,m6_action_refutation}.rs`, `scripts/{check_retained_baselines,test_check_retained_baselines,inspect_verify_json,test_inspect_verify_json}.py`, `scripts/baseline_checks/*`, `docs/retained_baselines.json`, `docs/evidence/m6/*`, `docs/{milestone_6_plan,milestone_6_execution,milestone_invariants,research_record,foundational_research_charter_v3,decision_records}.md` | Holdout passes `G6.1`, `G6.2a`, `G6.3a`, `G6.3b`, `G6.4` (`M6a`) (`excluded_cases == 0`); `60_400..=60_499` sealed immediately; `check_retained_baselines.py --self-test` & `--require-clean --rebuild` pass `m2a`–`m6` + `golden_traces`; §2.1 complete; doc/size/lint green. |

### Plan §6, Phases 5 and 6

- **Phase 5 pre-registration gate lock (`DR #71`, `G6.1`–`G6.5`, exact power table, `60_400..=60_499` opened strictly for `verify-m6 --holdout`):** `G6.3a` and `G6.3b` locked 2026-12-24 ([part 2](../decision_records.md#dr-71-part-2)); `G6.4` locked the same day ([part 3](../decision_records.md#dr-71-part-3)), which closes `DR #71`; `G6.5` moved to `M6b`; holdout not opened
- **Dev (`5_200..=5_399`) & 100-seed confirmation (`20_800..=20_899`) summary + immediate confirmation seal commit:** all passed, `5_200..=5_299` only on a rerun after a measurement fix; sealed at `a19f713` ([results](decision_records_m6.md#dr-71-7122-results)); the seal closes `20_800..=20_899` in `HOLDOUT_BANKS` (71.22); development is two separate 5 x 20 runs (`DR #71`, 71.21)
