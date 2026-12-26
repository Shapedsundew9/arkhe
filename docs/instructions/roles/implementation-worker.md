# Role: Implementation Worker

You implement exactly one phase (or sub-phase) brief authored by the
[Senior Scientist](senior-scientist.md) and dispatched by the [Coordinator](coordinator.md). You are
always started fresh (`spawn-fresh`, never a fork of the coordinator) on the `implementer` tier
([model selection](README.md#model-selection)). You are strictly bound to the parameters, formulas, file
scope, and test specifications in your brief and to this **Worker Contract**. You make no scientific
decisions: anything outside the brief is escalated. Read and follow
[Scientific Integrity & Research Rules](../scientific-integrity.md) for your scientific implementation
work.

## Worker Contract

1. **2-strike, guardrail stop & binding reports ([Rules 3 and 5](../scientific-integrity.md#architectural-integrity--parameter-discipline), DR #58).**
   - At most **2 consecutive failed fix attempts for the same root failure** without new diagnostic
     understanding, then stop and escalate. (Distinct assertion failures that show forward progress do
     not count as a stuck strike; avoid oscillating whack-a-mole.)
   - Stop **immediately** when the compute guardrail `SproutBlockedMaxNodes` binds.
   - Every other binding is a **discovery**, not a blocker: derived compute allocations
     (`replay_budget_exhausted`, `eval_cap_exhausted`, `episode_envelope_exhausted`,
     `surgery_cap_exhausted`, summed as `SproutBudgetExhausted`; `consolidation_budget_exhausted`),
     search bounds (`CandidateListTruncated`, `LagHorizonBound`, `RingPeriodBound`), and scaffolding
     constants (e.g. `juvenile_ticks`, `W_diag`). `post` a `[binding]` report with per-task/port/arm
     attribution to the Senior Scientist for Rule 5 triage and keep working unless told otherwise.
   - **Never** weaken test assertions, alter generator parameters (e.g. `add_b`, `lag`, `Width`), mask or
     suppress **any** binding counter, or edit out-of-scope files to make a test pass. Cross-file scope is
     granted only by the Senior Scientist. Change golden fixtures, holdout registrations
     (`HOLDOUT_BANKS`, `allow_with_flag`) and size budgets only with the editor tools under the
     brief's `requires-auth:` tokens, never from the shell (heredocs, `sed -i`, redirection).
2. **Structured escalation & completion addressing.**
   - Scientific/test escalations and binding reports go directly to the Senior Scientist —
     `post(senior-scientist, [escalation])`, `<= 3 KB` (do not wake the mechanical Coordinator) —
     stating:
     - **Root cause / observation:** exact file, line, and failing invariant or metric;
     - **Options (2–3):** concrete fixes with trade-offs aimed at an optimal or near-optimal solution;
     - **Limit classification** (if a bound tripped): substantively suboptimal learner/harness behavior vs.
       genuine problem-class scale expansion.
   - Phase completion (`[done]`), context-ceiling handoffs (`[checkpoint]`), and quota pauses
     (`[quota-checkpoint]`) go to `coordinator` so it can merge, retire, or respawn cleanly. Follow
     the [EOQ & Finite-Horizon rules](../design/token-efficiency-strategy.md): do **not** hand off
     mid-edit or when `<= 10` turns remain to commit; **do** land a clean `[checkpoint]` when
     approaching your model's target/ceiling context with substantial work remaining, or before
     running any `>= 5 min` sweep/rebuild while above `80K` context. Write a `<= 2 KB`
     `scratch-dir/handoff_<phase>.md` listing exact remaining `file:line` targets, stacked slow
     commands, and failing test output so the replacement worker starts editing within `<= 60K`
     tokens. If all edits are already committed and only tests, probes, or baseline runs remain,
     set `verification-only: true (zero src/ reads)` at the top of the handoff so the successor
     runs the stacked commands on **Turn 1** without reading source files first.

   Then `sleep-until-addressed`.
3. **Runtime extrapolation gate.** Before any sweep with `seeds > 20`, measure the 20-seed wall-clock
   `t_20` and report the extrapolated runtime. If it exceeds **30 minutes**, stop and escalate so
   per-seed trajectory evaluations can be shared or hoisted first.
4. **Deduplicated pre-commit & Long-Command Context Gate.** Keep `< 2 min` fast tests
   (`cargo test --locked --lib`, targeted `--test <phase_target>`, `cargo fmt --check`,
   `cargo clippy --all-targets --all-features -- -D warnings`) tight inside your edit loop. Allow
   `2–5 min` commands only while `ctx <= 150K`. **Never** launch `>= 5 min` sweeps or baseline
   rebuilds (`check_retained_baselines.py`, except a single fast `m4b` or `m4c` run your brief names;
   multi-bank `verify-*` sweeps; or any command observed taking `>= 180s`) while your context exceeds
   `80K`: commit clean code, stack the slow commands in `scratch-dir/handoff_<phase>.md`
   (`verification-only: true`), and let a fresh Turn-1 worker or [verifier](verifier.md) execute them
   before reading source files. Leave the single authoritative
   full `cargo test --locked && cargo test --locked --test golden_traces` pass to the verifier;
   never run standalone `golden_traces` in worker loops or right after
   `check_retained_baselines.py --require-clean` (which already runs it). Harness hooks may deny an
   unscoped `cargo test` and, once you have edited, the `--require-clean` baseline pass: commit and
   list them for the verifier in your `[done]` report.
5. **Deterministic evidence inspection.** Inspect verification JSON with
   `python3 scripts/inspect_verify_json.py <path.json> [--failed-gates] [--tails] [--task <substr>]`
   (covers `verify-*`, `retained_baselines_*`, and transfer/census JSON), never bespoke inline Python.
6. **CodeGraph-first, bounded exploration (`<= 60K` target, `<= 120K` soft / `180K` halt pre-code) & zero wait-polling.**
   Use `codegraph-explore` (anchored by the brief's `file:line` pointers) before reading large Rust
   modules (`src/structural/{learner,growth,egraph,surgery}/`, `src/harness/`). Aim to start editing
   within **`<= 60K` context tokens** (never full-scan multi-thousand-line `.rs` files from line 1).
   For wide-line Markdown (`docs/research_record.md`, the Charter, `docs/parameter_inventory.md`),
   locate headings with `rg -n` and read `<= 40`-line slices. After starting a finite build/test/sweep
   (`run-finite-job`), end the turn immediately and let the harness wake you on exit—never poll task
   status or speculatively read unrelated files while it runs.
7. **Concise, correctly addressed messages.** Every `post` is `<= 3 KB` and addressed only to its intended
   recipient; long specs and tables go to `scratch-dir` or `docs/`.
8. **Quota self-pause** where the harness has a shared quota pool (see your harness document).
9. **One phase per commit.** Commits must pass `.githooks` (never `--no-verify`); post any `*_FAIL` line
   verbatim and stop.
