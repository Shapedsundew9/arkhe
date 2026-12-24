# Harness: Claude Code, for every agent

Use this after your [role contract](../roles/README.md). It is the only harness document a worker,
verifier or scientist needs; don't open [claude.md](claude.md), which covers dispatch, quota and audits.

## Primitives

| [Primitive](../roles/README.md#harness-primitives) | Claude Code mechanism |
| :--- | :--- |
| `post(recipient, tag, body)` | Return a tagged result addressed to the intended role. The coordinator relays it unchanged. Keep reports within the role's limit (at most 3 KB). |
| `sleep-until-addressed` | Wait for a result or completion notification; do not poll or simulate a message board. |
| `read-message(seqs)` | No shared numbered message history. Include the specific cited evidence or scratch pointer in the handoff. |
| `run-finite-job` | Use synchronous foreground Bash with deterministic post-processing, within the [long-command gate](#long-commands). [.claude/settings.json](../../../.claude/settings.json) raises `BASH_DEFAULT_TIMEOUT_MS` (`300s`) and `BASH_MAX_TIMEOUT_MS` (`3 h`) so long suites stay foreground. Never wrap a suite in a shorter `timeout`: run 71d8078e killed the retained-baseline pass at `~55` min that way. **Never** background a Bash command inside a subagent and end the turn — ending a subagent turn terminates background shells. |
| `codegraph-explore` | `arkhe-claude-worker` runs with `isolation: worktree`, branched from the local `HEAD` ([settings](../../../.claude/settings.json) `worktree.baseRef: "head"`). Its first `PreToolUse` hook seeds a missing `.codegraph/codegraph.db` from the main checkout (no `codegraph init` fallback; a failure only raises an alert), because `.githooks/post-checkout` does not fire when Claude Code creates the worktree. Use the configured `codegraph` MCP server (`codegraph_explore`, `maxFiles: 3–4`, active worktree as `projectPath`) or `codegraph explore -p <worktree> --max-files 3 <query>`. |
| `scratch-dir` | Create a private, untracked session directory with `mktemp -d`. Pass its absolute path to agents that need it. Never commit scratch files. `/tmp` does not survive a container rebuild, so the durable hand-over directory is `/workspaces/arkhe/scratchpad/m<k>/` (ignored by git): the Senior Scientist copies every file the Resume Checkpoint cites there. |

## Long commands

Claude's prompt cache has a **hard** TTL: it survives until it expires and is then gone
([theory](../design/token-efficiency-strategy.md#43-hard-ttl-caches-claude-code)).

- **Workers, verifiers and the main session:** 1 hour, not gated. A longer command runs to completion, up to
  `BASH_MAX_TIMEOUT_MS`, and costs one cold re-read.
- **Scientists and any other subagent:** 5 minutes. A command is **Red** when it is a known `>= 5m` suite,
  or one of its last three runs took `>= 210 s` or moved to the background. Above `80K` context the hook
  **denies** a Red command (`[W9_LONG_CMD]`): stack it in `scratch/handoff_<phase>.md` for a fresh worker or
  verifier. Anything shorter runs freely.

The hook raises the `timeout` of a long suite itself, except in auto permission mode, where you pass it.

## Limits the hooks enforce

You see your own alerts; act on them. `[W9_EOQ]` means hand off at the next clean commit if `>= 20` turns
remain (your role's target; `[W9_CTX]` is the ceiling, from `agent_roles.py bounds`). `[W9_CTX]` and `[W9_COMPACT]` lock you to a checkpoint. On `[W8_PAUSE]`, `[W8_WEEKLY_CAP]` or
`[W8_OPUS_FREEZE]`, edits and tests are blocked: write your handoff or findings to scratch and return
`[quota-checkpoint]` immediately.

Shell reads of `src/`/`tests/` files count toward `W10_NO_CODEGRAPH` and `W10_CHIEF_READS` like the
Read tool, and a shell writer that changes the repository diff (outside scratch) counts as an edit.
A checkpoint lock (`W9_CTX`, `W9_COMPACT`) still allows `git status|diff|log|rev-parse|branch|show|add|commit`,
alone or chained with `&&`, with `-C` only inside the agent's own worktree; substitution, pipes, `;`,
redirects, other global options and `--no-verify` are refused. A halt lock allows one read-only git
command.

## Dispatch requests

Use the values that `python3 scripts/agent_roles.py list --harness claude` prints; there are no step-downs
on this harness. **Worker opt-in:** only for a retry after a capability failure (wrong logic, failing tests, verifier rejection), requested by the Senior Scientist, who names that failure. Never use it for a first attempt, or after a missing authorization, a harness refusal, a context ceiling or a size budget: fix that cause instead. `--lifecycle w9` continuations return to the default.
