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
| `/arkhe-claude-orchestrator <brief>` | Coordinate inline in the main conversation. The skill requests the coordinator model and effort for this turn only; it does not install the agent's tool restrictions. |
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
3. Check the brief's scope, evidence pointers, attempt budget, fresh workspace and expected base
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
| `run-finite-job` | Use Bash for a bounded command with its deterministic post-processing. Wait for completion or its background notification; do not poll. |
| `long-lived-service` | Use a background Bash task only for a needed service. Record ownership and stop it when finished. |
| `wall-clock-timer` | No automatic swarm wakeups. Checkpoint and hand back to the user for an external wait. |
| `quota-status` | No Antigravity quota telemetry or W8 timer. On a rate limit preserve work, record a checkpoint if possible and tell the user where to resume. |
| `codegraph-explore` | Use the configured `codegraph` MCP server (`codegraph_explore`, `maxFiles: 3–4`, active worktree as `projectPath`) or `codegraph explore -p <worktree> --max-files 3 <query>`. |
| `scratch-dir` | Create a private, untracked session directory with `mktemp -d`. Pass its absolute path to agents that need it. Never commit scratch files. |
| `parallel-track` | Serialize by default. Only parallelize file-disjoint scopes with isolated worktrees and an explicitly checked base. Inspect the returned branch and commit; merge only with `git merge --ff-only`. Stop on divergence. |
| `watchdog` | No sidecar or swarm audit. The coordinator enforces the checks below. |

## Coordinator self-checks

On each result check strike counts and binding reports, scope and protected diffs, sweep
extrapolations, and the required clean-baseline evidence for S3/S4. Relay technical escalations to
the Senior Scientist and Level 2 requests to the Chief Scientist. Checkpoint before losing context.
After a phase commit, dispatch a fresh verifier for the authoritative checks. The verifier has
Bash for tests, **not** permission to edit code; excluding editor tools is not a filesystem sandbox.
On completion report the result and stop remaining background work.
