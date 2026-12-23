# Milestone M6: Logs of Closed Phases (0a, 1a, 2)

Moved verbatim from the [M6 execution document](../milestone_6_execution.md) §3.1, §4.1 and §4.2 on 2026-12-23 to keep that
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
