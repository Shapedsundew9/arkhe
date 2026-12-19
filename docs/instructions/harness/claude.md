# Harness: Claude Code

Use this mapping after reading [repository policy](../repo-common.md) and your
[role contract](../roles/README.md). The [registry](../agent_roles.json) supplies the model aliases,
effort, tools and names. The `arkhe-claude-` prefix distinguishes these entries from Copilot's when
an editor discovers both formats. Use these entries in Claude Code only.

## Entry points

Start a milestone from the repository root with `claude --agent arkhe-claude-coordinator`. This
applies the coordinator model and tool list to the main session. Only this role dispatches agents;
its `Agent(...)` allowlist applies when it runs as the main agent, not as a nested subagent.

| Skill | Invocation |
| :--- | :--- |
| `/arkhe-claude-orchestrator <brief>` | Coordinate inline in the main conversation. The skill requests the coordinator model and effort for this turn only and registers the [watchdog hooks](#watchdog-hooks); it does not install the agent's tool restrictions. |
| `/arkhe-claude-senior-scientist <brief>` | Send a self-contained Level 1 task to a fresh Senior Scientist. |
| `/arkhe-claude-chief-scientist <brief>` | Send the decision request, stage and evidence pointers to a fresh Chief Scientist. |
| `/arkhe-claude-instructions` | Follow the [authoring guide](../README.md). Also available automatically for instruction work. |

The three role commands require manual invocation. The scientist skills use Claude's
[named skill subagents](https://code.claude.com/docs/en/skills#run-skills-in-a-subagent):
`context: fork` here starts the named agent **without** the chat history. Do not use an Agent-tool
conversation fork for a fresh role. Invoke `arkhe-claude-worker` and `arkhe-claude-verifier` by
delegation with a brief, not as slash commands.

## Startup and dispatch checks

1. For a milestone, run the coordinator's `git status --short` and
   `python3 scripts/swarm_preflight.py --stage startup` checks on clean `main`. Stop on failure.
   This checks worktree support and CodeGraph, not Claude delegation.
2. Run `python3 scripts/agent_roles.py list --harness claude`. Before dispatch, resolve the role
   with `python3 scripts/agent_roles.py model <role> --harness claude` (add
   `--stage s2|s3|s4` and, when authorized, `--opt-in` for the Chief Scientist). Match the agent,
   model and effort to the registry. Check `/tasks` for actual selection when available; aliases
   resolve through the active provider. Stop and report unavailable roles or model mismatches.
3. Run `python3 scripts/claude_watchdog.py report --role <role>` and act on its alerts and
   [quota verdict](#quota-governance-w8) before dispatch.
4. Check the brief's scope, evidence pointers, attempt budget, fresh workspace and expected base
   commit before dispatch. The Antigravity `spawn` and `worker` preflights depend on its swarm state
   and model checks; they are **not** Claude checks. Do not fabricate a swarm ID or report that those
   checks passed. If the brief requires unsupported automation, stop and report the blocker.

## Primitive mapping

| [Primitive](../roles/README.md#harness-primitives) | Claude Code mechanism |
| :--- | :--- |
| `spawn-fresh(role)` | Use `Agent` with the registered `arkhe-claude-*` name and a self-contained brief. Pass a scratch-file pointer for longer material. Do not resume a previous agent for a fresh phase. |
| `retire(agent)` | Let the agent return. Stop unneeded background work via `/tasks`; do not resume a retired role. |
| `post(recipient, tag, body)` | Return a tagged result addressed to the intended role. The coordinator relays it unchanged to that agent, without adjudicating scientific issues. Keep reports within the role's limit (at most 3 KB). |
| `sleep-until-addressed` | Wait for a result or completion notification; do not poll or simulate a message board. |
| `read-message(seqs)` | No shared numbered message history. Include the specific cited evidence or scratch pointer in the handoff. |
| `run-finite-job` | Use Bash for a bounded command with its deterministic post-processing, within the [long-command gate](#long-commands-and-session-size). Wait for completion or its background notification; do not poll. |
| `long-lived-service` | Use a background Bash task only for a needed service. Record ownership and stop it when finished. |
| `wall-clock-timer` | No automatic swarm wakeups. Checkpoint and hand back to the user for an external wait. |
| `quota-status` | `python3 scripts/claude_watchdog.py quota --role <role>` reads the status-line record. See [Quota governance](#quota-governance-w8). There is no W8 resume timer. |
| `codegraph-explore` | Use the configured `codegraph` MCP server (`codegraph_explore`, `maxFiles: 3–4`, active worktree as `projectPath`) or `codegraph explore -p <worktree> --max-files 3 <query>`. |
| `scratch-dir` | Create a private, untracked session directory with `mktemp -d`. Pass its absolute path to agents that need it. Never commit scratch files. |
| `parallel-track` | Serialize by default. Only parallelize file-disjoint scopes with isolated worktrees and an explicitly checked base. Inspect the returned branch and commit; merge only with `git merge --ff-only`. Stop on divergence. |
| `watchdog` | Generated [hooks](#watchdog-hooks) run `scripts/claude_watchdog.py` without model tokens. The coordinator reads alerts with `report`. There is no sidecar or swarm audit. |

## Coordinator self-checks

Run `python3 scripts/claude_watchdog.py report` after each result. Check strike counts and binding reports, scope and protected diffs, sweep
extrapolations, and the required clean-baseline evidence for S3/S4. Relay technical escalations to
the Senior Scientist and Level 2 requests to the Chief Scientist. Checkpoint before losing context.
After a phase commit, dispatch a fresh verifier for the authoritative checks. The verifier has
Bash for tests, **not** permission to edit code; excluding editor tools is not a filesystem sandbox.
On completion report the result and stop remaining background work.

## Quota governance (W8)

Claude Code exposes subscription usage only to the status line. The project
[settings](../../../.claude/settings.json) run `claude_watchdog.py statusline`. It records the
5-hour and 7-day `rate_limits` (Pro and Max plans, after the first response) and shows the verdict.
Hooks record a `rate_limit` API failure. `quota --role <role>` exits 0 only for `QUOTA_OK` and
applies the [Antigravity thresholds](antigravity.md):

| Verdict | Condition | Coordinator action |
| :--- | :--- | :--- |
| `QUOTA_OK` | Effective remaining above the role minimum: `> 25%`, Chief Scientist `>= 30%`. | Dispatch. Run parallel tracks only with `parallel=yes` (`>= 35%`). |
| `QUOTA_SPAWN_FREEZE` | Below the role minimum. | Do not start that role. Let running agents finish. |
| `QUOTA_PAUSE` | 5-hour `<= 22%`, 7-day `<= 22%` with reset `<= 6h`, or a 429. | Dispatch nothing. Report `resume_at` (reset + 180 s) to the User. |
| `QUOTA_WEEKLY_CAP` | 7-day `<= 22%` with reset `> 6h`. | Checkpoint, stop all agents and notify the User. |
| `QUOTA_UNKNOWN` | No reading: non-interactive session, API billing or no response yet. | Run serially. Stop at the first rate limit. |

A 429 without a known reset pauses until `quota --clear-rate-limit`. Readings refresh only when the
main session receives a response, so they are stale while a subagent runs. Each `SubagentStop`
appends the agent's weighted tokens to `ledger.jsonl`. `calibrate` derives per-role median points
and per-model points/Mwtok from isolated runs between two readings, once three samples exist. After
calibration the verdict subtracts the estimated burn since the last reading. A role's minimum rises to
`22%` plus its projection when that exceeds the default. On a pause, working agents receive `[W8_PAUSE]` once: finish the
atomic step, keep WIP uncommitted and return `[quota-checkpoint]`.

## Long commands and session size

Follow the [3-tier Long-Command Context Gate](../../token_efficiency_strategy.md#42-expected-timeout-penalty--3-tier-command-gating).
Subagents use a 5-minute prompt cache. A subscription main session writes a 1-hour cache, so the gate
binds subagents. The `PreToolUse` hook classifies each Bash command by its text, ignoring `cd`
prefixes and output filters:

- **Red:** a known `>= 5m` suite, or two of the last three runs `>= 180 s` or moved to the background.
- **Amber:** two of the last three runs `>= 120 s`.

On a 5-minute cache above `80K` (Red) or `150K` (Amber) context, the hook **denies** the command for
a worker that has edited, a scientist or the coordinator. Commit clean code and stack the command in
`scratch/handoff_<phase>.md` for a fresh worker or verifier. A verifier, or a worker before its first
edit, is on Turn 1: the command runs and the coordinator is warned. Allowed Red and Amber commands
get `timeout: 600000` (except in auto permission mode). If one still moves to the background, wait
for its notification.

`python3 scripts/agent_roles.py bounds <model> --harness claude` gives the
[EOQ bounds](../../token_efficiency_strategy.md#21-multi-turn-closed-form-economic-order-quantity)
for each Claude model profile. `[W9_EOQ]` fires at the target `S*` for workers, the Senior Scientist
and the coordinator: hand off at the next clean commit if `>= 20` turns remain. The W9 role ceilings
are capped at the profile's maximum.

## Watchdog hooks

`scripts/sync_agent_shims.py` writes the registry's `watchdog_hooks` into every `arkhe-claude-*`
agent and the inline coordinator skill. The hook spends no model tokens. It never blocks a tool
because of its own failure; errors go to `errors.log` in `$ARKHE_CLAUDE_WATCHDOG_DIR` (default
`/tmp/arkhe_claude_watchdog`).

| Codes | Event | Effect |
| :--- | :--- | :--- |
| `W2_GRIND`, `W2_THRASH`, `W2_COMPILE` | Bash result | Blocks the worker with the halt reason. |
| `W9_LONG_CMD` | Bash call | Denies or allows under the gate. |
| `W9_CTX`, `W9_EOQ`, `W9_CHIEF_WRAP`, `W10_PROGRESS*` | Tool result | Context and progress limits shared with Antigravity. |
| `W10_NO_CODEGRAPH`, `W10_REREAD`, `W10_CHIEF_READS`, `W10_CHIEF_CALLS` | Tool result | Retrieval discipline. |
| `W9_CACHE_MISS` | Tool result | Coordinator only. |
| `W9_COMPACT` | `PreCompact` | Adds Arkhe preservation instructions to the summary. |
| `W1_SIZE` | `SubagentStop` | Report above 3 KB. |
| `W8_429`, `W8_PAUSE`, `W8_WEEKLY_CAP` | `StopFailure`, tool result | See quota governance. |

Agents see their own alerts. `report` prints pending alerts with `ACTION=` suffixes and a `STATUS`
line, then clears them; act on each ACTION under the [coordinator contract](../roles/coordinator.md).
Hooks and the status line need workspace trust. Frontmatter hooks do not run in a `claude -p`
session unless the agents are passed with `--agents`. The status line runs only interactively.
Agent and session hooks can both fire for one event; the watchdog processes it once.
