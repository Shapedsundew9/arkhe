# Harness: VS Code GitHub Copilot

This document maps the harness-neutral primitives used in [`roles/`](../roles/README.md#harness-primitives)
onto VS Code GitHub Copilot (agent mode, Copilot CLI/SDK sessions). Read it **after** your role document
when your session runs in Copilot.

Copilot custom agents for each Copilot-capable role are generated into `.github/agents/arkhe-*.agent.md`
from [`agent_roles.json`](../agent_roles.json); their `model:` field is a *preferred* model (the user may
override it, and an unavailable model falls back to the session model). Their `reasoning-effort:` field
is generated from the role's default effort. Copilot also loads the
`.agents/skills/arkhe-*` skills; `arkhe-watchdog` and `arkhe-swarm-audit` read Antigravity swarm state
and do not apply here.

## Primitive mapping

| Primitive | Copilot mechanism |
| :--- | :--- |
| `spawn-fresh(role)` | Invoke the role's custom agent (`arkhe-senior-scientist`, `arkhe-worker`, `arkhe-verifier`, `arkhe-chief-scientist`) as a subagent (VS Code `agent`/`runSubagent` tool; Copilot CLI/SDK `task` tool). Subagent contexts are always fresh; pass a self-contained brief (`<= 3 KB`, pointing at a `scratch-dir` file for longer specs). Do not override the agent's model unless the user asks. |
| `retire(agent)` | Subagents end when they return. Stop any background or multi-turn agent once its result is consumed. |
| `post(recipient, tag, body)` | A subagent's final response **is** its post to the caller: return early with the tagged report (`[escalation]`, `[done]`, `[binding]`) instead of continuing. The coordinator reaches the Chief Scientist by invoking it with a `<= 3 KB` brief; the ruling is its response. Escalations to the User go through the coordinator's reply (or `ask_user` when available). |
| `sleep-until-addressed` | Not applicable — subagents run to completion. A coordinator waiting on a background subagent ends its turn and waits for the completion notification; never poll. |
| `read-message(seqs)` | Not applicable — briefs must carry the cited evidence (file:line, JSON path, command output excerpt). |
| `run-finite-job` | Terminal tool in sync mode with a generous initial wait (or async mode with completion notification). Never `sleep`/poll loops, `nohup … &`, or trailing `&`. Chain deterministic post-processing into the same command. |
| `long-lived-service` | Async **detached** terminal mode — strictly for indefinite services. |
| `wall-clock-timer` | None. |
| `quota-status` | None. Copilot has no shared 5-hour quota pool, so quota-pause rules (`W8`, `[quota-pause]`, `[quota-checkpoint]`, auto-resume timers) do not apply. If a rate limit stops work, finish the current atomic step, leave WIP uncommitted and clean, and report to the User. |
| `codegraph-explore` | The `codegraph` MCP server tool `codegraph_explore` (`maxFiles: 3–4`, `projectPath` set to the active workspace when using a worktree), or compact CLI `codegraph node <symbol>`, `codegraph node -f <file> --symbols-only`, and `codegraph callers <symbol>`. Linked git worktrees auto-seed a local `.codegraph/codegraph.db` via `.githooks/post-checkout` and `scripts/seed_worktree_codegraph.py`. |
| `scratch-dir` | The session workspace `files/` folder when the harness provides one, otherwise `/tmp/arkhe_scratch/`. Never commit scratch. |
| `parallel-track` | Background subagents on **strictly file-disjoint** scopes in the same working tree; otherwise serialize. Each track commits only its own files. |
| `watchdog` | None. The coordinator self-enforces the checks below. |

## Coordinator self-enforcement (no watchdog)

Without the Antigravity sidecar, the coordinator checks on every subagent return:

- **2-strike / guardrail stop:** the worker's report states its strike count and any binding counters;
  route escalations to `arkhe-senior-scientist` per [senior-scientist triage](../roles/senior-scientist.md#2-escalation-triage).
- **Integrity (`W3`/`W4`):** `git diff --stat <base>..HEAD` shows no edits to test assertions, golden
  fixtures, holdout guards (`allow_with_flag`), or binding-counter plumbing outside the brief's scope.
- **Runaway sweeps (`W6`):** any sweep with `seeds > 20` reported its `t_20` extrapolation first.
- **Evidence (`W7`):** `S3`/`S4` requests carry `check_retained_baselines.py --require-clean` JSON.
- **Context (`W9`):** if a subagent reports compaction or context exhaustion, land a checkpoint commit and
  invoke a fresh subagent for the remainder.

## Lifecycle notes

- One phase per worker invocation; the verifier is invoked only after the phase commit exists and
  runs the authoritative suite on Turn 1 before inspecting diffs (Test-First protocol).
- Follow [`token-efficiency-strategy.md`](../design/token-efficiency-strategy.md) EOQ bounds: aim to
  hand off cleanly in the `140–185K` band (staying strictly below the `200K` API long-context price
  cliff), never restart with `<= 10` turns left, and never launch `>= 5 min` sweeps above `80K`
  context (stack slow suites to a clean checkpoint for a fresh Turn-1 subagent).
- Keep briefs and reports `<= 3 KB` — every byte returned lands in the coordinator's context.
- When the milestone is complete, report `[done] Milestone <M> completed ...` to the User and stop any
  remaining background agents.
