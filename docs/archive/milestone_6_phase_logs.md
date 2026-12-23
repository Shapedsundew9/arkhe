# Milestone M6: Logs of Closed Phases (0a, 1a)

Moved verbatim from the [M6 execution document](../milestone_6_execution.md) §3.1 and §4.1 on 2026-12-23 to keep that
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
