# Harness: Claude Code

Use this mapping after reading [repository policy](../repo-common.md) and your
[role contract](../roles/README.md). The [registry](../agent_roles.json) supplies the model aliases,
effort, tools and names. The `arkhe-claude-` prefix distinguishes these entries from Copilot's when
an editor discovers both formats. Use these entries in Claude Code only.

## Entry points

Start or resume a milestone from the repository root with
`claude --agent arkhe-claude-coordinator --effort high --settings .claude/coordinator-settings.json`
and a one-line prompt such as
`Run M6 from its resume checkpoint; stop when weekly quota is below 75%.` This applies the
coordinator model, hooks (with `--as arkhe-claude-coordinator`) and tool list to the main session
without mid-session model switching (which invalidates the prompt cache). Pass `--effort`
explicitly: a user-level `modelSettings.<model>.effortLevel` overrides the agent's frontmatter
`effort` for the main session, so the flag keeps the run on the repository's setting whatever the
user's global settings say. The settings file only shrinks the auto-compact window, so the coordinator
[compacts and continues](#coordinator-compaction-and-hand-off) instead of stopping. Never `@`-attach a milestone document: the whole file stays in the coordinator's context for
the entire run, and the `UserPromptSubmit` hook blocks such a prompt. Only this role dispatches
agents; its `Agent(...)` allowlist applies when it runs as the main agent, not as a nested subagent.

| Skill | Invocation |
| :--- | :--- |
| `/arkhe-claude-orchestrator <brief>` | Coordinate inline in the main conversation for ad-hoc runs. Requests the coordinator model and effort for this turn only (switching models from Opus/Sonnet busts the main session's prompt cache) and registers the [watchdog hooks](#watchdog-hooks); it does not install the agent's tool restrictions. Subagents start in the background, so their completions arrive as new turns on the main session's model: use `claude --agent arkhe-claude-coordinator` for milestone runs. |
| `/arkhe-claude-senior-scientist <brief>` | Send a self-contained Level 1 task to a fresh Senior Scientist. |
| `/arkhe-claude-chief-scientist <brief>` | Send the decision request, stage and evidence pointers to a fresh Chief Scientist. |
| `/arkhe-claude-instructions` | Follow the [authoring guide](../README.md). Also available automatically for instruction work. |
| `/arkhe-claude-swarm-audit [session]` | Audit a finished coordinator run ([swarm audit](#swarm-audit)). Also available automatically when asked to review a run. |
| `/arkhe-claude-efficiency-steward` | User-invoked system-level steward ([efficiency steward](#efficiency-steward)); manual only, fresh session. |

The three role commands require manual invocation. The scientist skills use Claude's
[named skill subagents](https://code.claude.com/docs/en/skills#run-skills-in-a-subagent):
`context: fork` here starts the named agent **without** the chat history. Do not use an Agent-tool
conversation fork for a fresh role. Invoke `arkhe-claude-worker` and `arkhe-claude-verifier` by
delegation with a brief, not as slash commands. Subagents carry `maxTurns` circuit breakers in their
frontmatter (`80` worker, `40` verifier/Senior Scientist, `15` Chief Scientist), and
`arkhe-claude-worker` runs with `isolation: worktree` so halted or paused WIP never dirties `main`.
The worker and verifier request a 1-hour prompt cache (`experimental: cacheTtl: 1h`, from the
registry's `claude_agent.cache_ttl`); other subagents keep Claude Code's 5-minute subagent default.
Custom subagents start in the background by default; the coordinator waits for their completion
notifications.

## Startup and dispatch checks

1. For a milestone, run the coordinator's `git status --short`,
   `python3 scripts/swarm_preflight.py --stage startup`, and
   `codegraph index && python3 scripts/claude_watchdog.py stamp-index` on clean `main`. Stop on
   failure. Orient only from `python3 scripts/claude_watchdog.py resume`, which prints the latest
   milestone execution document's **Resume Checkpoint** section (`<= 3 KB`; `RESUME_SIZE` asks the
   Senior Scientist to trim it). `RESUME_STALE` lists dispatches and agent worktrees newer than the
   checkpoint, and `RESUME_MISSING` lists cited files a new session can't find: on either, the first
   dispatch is a Senior Scientist to reconcile the checkpoint. Hooks deny the coordinator any read of `docs/milestone_*`, `src/`
   or `tests/` (`W10_COORD_READ`), so the coordinator reaches its first dispatch near the `40K`
   warmup target.
2. Run `python3 scripts/agent_roles.py list --harness claude`. Model and effort come from the
   [role definitions](../agent_roles.json) alone; there is no Claude-wide effort setting. `preflight`
   (step 3) resolves them and prints the exact `model=` and `effort=` for the dispatch:

   | Role | Default | `--opt-in` |
   | :--- | :--- | :--- |
   | Coordinator | `haiku` `high` | none |
   | Senior Scientist | `opus` `medium` | `opus` `high` |
   | Chief Scientist, `--stage s2` or none | `opus` `high` | `opus` `xhigh` |
   | Chief Scientist, `--stage s3\|s4` | `opus` `xhigh` | none |
   | Implementation Worker | `sonnet` `medium` | `opus` `medium` |
   | Verifier | `sonnet` `medium` | `sonnet` `high` |

   The agent definition carries the default. Pass the printed `model` and `effort` to the `Agent`
   call whenever they differ from it. The hook denies a call whose effective model or effort differs
   from the role's last preflight, or from the default if there is none (`W1_DISPATCH`). Role-contract
   effort values and step-downs don't apply here: use what `preflight` prints.

   **Worker opt-in:** only for a retry after a capability failure (wrong logic, failing tests, verifier
   rejection), requested by the Senior Scientist, who names that failure. Never use it for a first
   attempt, or after a missing authorization, a harness refusal, a context ceiling or a size budget:
   fix that cause instead. `--lifecycle w9` continuations return to the default. For `verification-only: true`
   continuations, dispatch `arkhe-claude-verifier` instead of a full worker. Check `/tasks` for actual
   selection when available; `W1_MODEL` also audits the provider-reported model in the transcript.
   Stop and report unavailable roles or model mismatches.
3. Before every dispatch, run
   `python3 scripts/claude_watchdog.py preflight --role <role> [--stage s2|s3|s4] [--opt-in] [--subphase <id>] [--lifecycle initial|fix|w9|quota] [--brief <path>]`
   (checks clean `main` ignoring `.claude/worktrees/`, CodeGraph `indexed_head`, `W12` size budgets,
   `W8` quota gate for the model being dispatched, a pending post-merge verifier, and the 3-attempt subphase spawn budget; override
   only with `--budget-override "DR #<n>"`). On `OK` and `FAIL` it also prints the pending watchdog
   alerts (consuming them, act on each `ACTION=`) and the `STATUS` quota line, so run no separate
   `report` or `quota` call before dispatch. An `indexed_head` behind `main` passes when every path
   changed since the stamp is Markdown; an unresolvable stamp fails. Stop on any `PREFLIGHT_FAIL`. `--brief` is required for `implementation-worker`: the brief must
   carry a `requires-auth:` line (`none`, or `closeout`, `golden_traces`, `size-budget`), every
   token it names must already be authorized (`PREFLIGHT_FAIL claude auth`), and no brief may name
   another agent's `.claude/worktrees/` path (`PREFLIGHT_FAIL claude handover`). After a merge that
   touches `src/` or `tests/`, worker and Senior Scientist preflights fail with
   `verifier_pending` until `preflight --role verifier` runs. `preflight --role senior-scientist` and
   `resume` print `DOC_HEADROOM` when a current milestone document has under 5% of its size budget left.
4. Check the brief's scope, evidence pointers, attempt budget, fresh workspace and expected base
   commit before dispatch. Antigravity's `--stage spawn` and `--stage worker` preflights depend on
   Antigravity swarm state; use `claude_watchdog.py preflight` on Claude Code instead. Do not
   fabricate a swarm ID or report that Antigravity checks passed. If the brief requires unsupported
   automation, stop and report the blocker.

## Primitive mapping

| [Primitive](../roles/README.md#harness-primitives) | Claude Code mechanism |
| :--- | :--- |
| `spawn-fresh(role)` | Use `Agent` with the registered `arkhe-claude-*` name and a self-contained brief. Pass a scratch-file pointer for longer material: the hook denies a dispatch prompt over 3 KB (`W1_BRIEF_SIZE`). Isolated agents cannot run git in another agent's worktree, so hand over WIP as a scratch patch (`git -C <worktree> diff > <scratch>/wip_<phase>.patch`, taken by the coordinator) or a committed WIP branch, never by worktree path. Never resume a previous agent for a fresh phase, verifier, or W9 checkpoint. For a fast intra-phase L1 escalation (context below `S*` and the worker's cache still warm: `< 50 min` since its last call on its 1-hour cache, `< 4 min` on a 5-minute cache), you may resume the worker; otherwise hand off cleanly via `scratch/handoff_<phase>.md` to avoid a cold full-context rewrite (`2.0×` on a 1-hour cache, `1.25×` on a 5-minute one). |
| `retire(agent)` | Let the agent return. Stop unneeded background work via `/tasks`; do not resume a retired role. |
| `post(recipient, tag, body)` | Return a tagged result addressed to the intended role. The coordinator relays it unchanged to that agent, without adjudicating scientific issues. Keep reports within the role's limit (at most 3 KB). |
| `sleep-until-addressed` | Wait for a result or completion notification; do not poll or simulate a message board. |
| `read-message(seqs)` | No shared numbered message history. Include the specific cited evidence or scratch pointer in the handoff. |
| `run-finite-job` | Use synchronous foreground Bash with deterministic post-processing, within the [long-command gate](#long-commands-and-session-size). [.claude/settings.json](../../../.claude/settings.json) raises `BASH_DEFAULT_TIMEOUT_MS` (`300s`) and `BASH_MAX_TIMEOUT_MS` (`3 h`) so long suites stay foreground. Never wrap a suite in a shorter `timeout`: run 71d8078e killed the retained-baseline pass at `~55` min that way. **Never** background a Bash command inside a subagent and end the turn — ending a subagent turn terminates background shells. |
| `long-lived-service` | Use a background Bash task only in the main session for a needed service. Record ownership and stop it when finished. |
| `wall-clock-timer` | No automatic swarm wakeups. Checkpoint and hand back to the user for an external wait. The one timer is the [coordinator keep-warm](#coordinator-keep-warm). |
| `quota-status` | `python3 scripts/claude_watchdog.py quota --role <role>` reads the status-line record plus live `wtok` burn estimates. See [Quota governance](#quota-governance-w8). There is no W8 resume timer. |
| `codegraph-explore` | `arkhe-claude-worker` runs with `isolation: worktree`, branched from the local `HEAD` ([settings](../../../.claude/settings.json) `worktree.baseRef: "head"`). Its first `PreToolUse` hook seeds a missing `.codegraph/codegraph.db` from the main checkout (no `codegraph init` fallback; a failure only raises an alert), because `.githooks/post-checkout` does not fire when Claude Code creates the worktree. Use the configured `codegraph` MCP server (`codegraph_explore`, `maxFiles: 3–4`, active worktree as `projectPath`) or `codegraph explore -p <worktree> --max-files 3 <query>`. |
| `scratch-dir` | Create a private, untracked session directory with `mktemp -d`. Pass its absolute path to agents that need it. Never commit scratch files. `/tmp` does not survive a container rebuild, so the durable hand-over directory is `/workspaces/arkhe/scratchpad/m<k>/` (ignored by git): the Senior Scientist copies every file the Resume Checkpoint cites there. |
| `parallel-track` | Serialize by default; `arkhe-claude-worker` uses `isolation: worktree` automatically even when serialized. Only run multiple workers concurrently for file-disjoint scopes with `parallel=yes` (`>= 35%` quota). Inspect the returned branch and commit, merge only with `git merge --ff-only`, and run `codegraph index && python3 scripts/claude_watchdog.py stamp-index` after merging `src/`/`tests/` changes. Stop on divergence. |
| `watchdog` | Generated [hooks](#watchdog-hooks) run `scripts/claude_watchdog.py` without model tokens. The coordinator runs `preflight` before dispatch and `report` after each result. There is no sidecar; audit runs afterwards with the [swarm audit](#swarm-audit). |

## Coordinator self-checks

Run `python3 scripts/claude_watchdog.py report` after each result and act on its `ACTION=` suffixes.
Hooks enforce `W1_MODEL`, `W2` anti-grind, `W3`/`W4` protected edits, `W7` report provenance, `W8`
quota/Opus freeze, `W9`/`W10` context/progress limits, and `W11`/`W12` preflight/budgets
deterministically — the coordinator does **not** read `src/` diffs or audit scientific claims. Relay
technical escalations verbatim to the Senior Scientist and Level 2 requests to the Chief Scientist.
If the Chief Scientist explicitly authorizes a Rule-4 golden re-blessing, holdout closeout/seal, or
size-budget update, run `python3 scripts/claude_watchdog.py authorize <golden_traces|closeout|size-budget>`
before dispatching the worker (and `authorize --clear` after the phase merges). A worker
`[escalation]` whose only blocker is such a missing authorization goes straight to the Chief
Scientist; everything else goes to the Senior Scientist first. After a phase commit merges to
`main`, dispatch a fresh `arkhe-claude-verifier` for the authoritative checks (full suite,
`golden_traces`, and `check_retained_baselines.py --require-clean --rebuild` when the phase's
acceptance names it). Commit the Senior Scientist's milestone-document edits with
`git add <paths> && git commit -m "docs(m<k>): <phase> checkpoint"`; on a `*_FAIL` line, forward it
to the Senior Scientist rather than editing the document yourself. The
verifier has Bash for tests, **not** permission to edit code; excluding editor tools is not a
filesystem sandbox. On completion report the result and stop remaining background work.

## Quota governance (W8)

Claude Code exposes subscription usage only to the status line. The project
[settings](../../../.claude/settings.json) run `claude_watchdog.py statusline`. It records the
5-hour and 7-day `rate_limits` (Pro and Max plans, after the first response) and shows the verdict.
`statusline` refreshes `state["quota"]` and clears `wtok_since_quota` **only when `rate_limits`
actually changes** (ignoring identical UI redraws), and immediately re-runs `calibrate`. Hooks record
a `rate_limit` API failure (`StopFailure`). `quota --role <role>` exits 0 only for `QUOTA_OK` and
applies the [Antigravity thresholds](antigravity.md). The Opus rows
apply to whatever is dispatched on Opus, including an opted-in worker:

| Verdict | Condition | Coordinator action |
| :--- | :--- | :--- |
| `QUOTA_OK` | Effective remaining (5h and 7d, after subtracting live `wtok` burn) above the role minimum: `> 25%` (`>= 30%` or `22% + proj` for Opus roles: Senior & Chief Scientist). | Dispatch. Run parallel tracks only with `parallel=yes` (`>= 35%`). |
| `QUOTA_SPAWN_FREEZE` | Below the role minimum. | Do not start that role. Let running agents finish. |
| `QUOTA_PAUSE` | 5-hour `<= 22%`, 7-day `<= 22%` with reset `<= 6h`, or a 429 on the 5-hour window. | Dispatch nothing. Report `resume_at` (reset + 180 s) to the User. |
| `QUOTA_WEEKLY_CAP` | 7-day `<= 22%` (or a 429 while 7-day is exhausted) with reset `> 6h`. | Checkpoint, stop all agents and notify the User. |
| `QUOTA_UNKNOWN` | No reading: non-interactive session, API billing or no response yet. | Run serially. Stop at the first rate limit. |

A 429 without a known reset pauses until `quota --clear-rate-limit`. Readings refresh only when the
main session receives a response, so while a subagent runs the watchdog subtracts live weighted token
burn from both `five_hour` (`burn`) and `seven_day` (`burn / 3.4`) using conservative registry priors
(`quota_pts_per_mwtok` / `projected_session_pts`) until `calibrate` accumulates 3 isolated runs per
model version and effort (and role). Runs of different versions or efforts are never averaged. Each `SubagentStop` appends the agent's weighted tokens to `ledger.jsonl`. On a pause,
working agents receive `[W8_PAUSE]` or `[W8_WEEKLY_CAP]`, and any running Opus agent at `<= 30%`
effective remaining receives `[W8_OPUS_FREEZE]`: `PreToolUse` then blocks further code edits and
tests so the agent writes its handoff/findings to scratch and returns `[quota-checkpoint]`
immediately.

## Coordinator keep-warm

The coordinator's prompt cache lives one hour. Run 71d8078e waited `1h12m` on one worker and
rewrote its `96.7K` context on return: `184K` wtok, `22 %` of its total. After the first dispatch,
start `python3 scripts/claude_watchdog.py keepwarm` as a **background** Bash task in the main
session. It sleeps while the coordinator is active or no agent is running, and exits with one line
once the coordinator has been idle for `50` minutes (`TTL − 10` min) while an agent is still running.
Idle time runs from the coordinator's last model response. Once it reaches the one-hour TTL the cache
is gone, so the timer neither fires nor expires then; it keeps polling, because any exit wakes the
coordinator into a full rewrite. Leave it running when you stop: it ends with the session.
Late tool results of an agent that already stopped do not mark it running again; a resumed agent
(its next `PreToolUse`) does.
Its completion is a task notification, so the coordinator takes one turn that reads the cached
prefix (`0.1×`) instead of a full `2×` rewrite later:

| Line | Coordinator action |
| :--- | :--- |
| `KEEPWARM_FIRE` | Start `keepwarm` again in the background. Do nothing else. |
| `KEEPWARM_EXPIRED` | Re-arm only if agents are still running (the timer lives `12` h, longer once the cache is cold). |
| `KEEPWARM_SUPERSEDED`, `KEEPWARM_ORPHANED` | Nothing: a newer timer owns `keepwarm.pid`, or the session is gone. |

## Coordinator compaction and hand-off

The [coordinator contract](../roles/coordinator.md) keeps one root session per run. On Claude Code,
Haiku bills a whole request at `5×` above `100K` input, so the coordinator is capped at `95K`
(`W9_PRICE_STEP`). The Senior Scientist keeps the milestone's **Resume Checkpoint** section current
at every phase boundary (`<= 3 KB`: phase status, next dispatch, open rulings). The watchdog state
(attempt budgets, authorizations, a pending verifier) persists in `$ARKHE_CLAUDE_WATCHDOG_DIR`
across sessions.

**Compaction (the normal case).** [.claude/coordinator-settings.json](../../../.claude/coordinator-settings.json)
sets the auto-compact window to the registry's `coordinator_compact_window` (`110K`), which compacts at
about `80K`, before `[W9_EOQ]`. The run continues in the same session with running agents, keep-warm and
the status line intact. A compaction drops the contract, so the hook then denies `Agent`, `git commit` and
`git merge` (`[W9_COMPACT]`) until you have read [coordinator.md](../roles/coordinator.md) again. The
window also reaches subagents; the `PreCompact` hook blocks their compaction below their own ceilings.

**Hand-off (the fallback).** `[W9_EOQ]` fires at `85K`, `10K` below the price step, when the session was
started without that file: the coordinator has the Senior Scientist refresh the Resume Checkpoint, lets
running work finish and dispatches nothing else. Once no agent is running, it stops with a one-line
restart prompt naming the milestone. The user relaunches with the [entry command](#entry-points) and that
prompt, and the new session warms up from `claude_watchdog.py resume` at about `40K`.

One dispatch cycle adds about `6K`, so a context holds `8`–`10` dispatches (runs 20b43fec and 56fd7404).

## Long commands and session size

Follow the [long-command context gate](../design/token-efficiency-strategy.md#43-hard-ttl-caches-claude-code).
Claude's prompt cache has a **hard** TTL: entries survive until it expires and are gone after it,
with no soft decay as on Gemini. The TTL depends on who sends the request:

| Requests | TTL | Long-command gate |
| :--- | :--- | :--- |
| Main session on a subscription (coordinator) | 1 hour | Not gated. |
| `arkhe-claude-worker`, `arkhe-claude-verifier` (`cacheTtl: 1h`) | 1 hour | Not gated. Commands under an hour keep the cache; longer ones run to completion up to `BASH_MAX_TIMEOUT_MS` (`3 h`) and cost one cold re-read on return. |
| Scientists and any other subagent | 5 minutes | One **Red** tier, no Amber. |

The hook identifies an agent's TTL from its first cache write (falling back to the registry's
`cache_ttl`). For 5-minute agents, the `PreToolUse` hook classifies each Bash command by its text
(stripping `cd` prefixes, redirections, volatile `--out`/`-o` paths and output filters). A command
is **Red** when it is a known `>= 5m` suite, or when the slowest of its last three runs took
`>= 210 s` (`harnesses.claude.five_min_cache_gate`) or moved to the background. One slow run is
enough because one run past the cliff evicts the whole cache. A command below that line can't
evict the cache, so it runs freely at any context size.

Above `80K` context on a 5-minute cache, the hook **denies** a Red command for a worker that has
edited, a scientist or the coordinator. Commit clean code and stack the command in
`scratch/handoff_<phase>.md` for a fresh worker or verifier. A verifier, or a worker before its
first edit, is on Turn 1: the command runs and the coordinator is warned.
[.claude/settings.json](../../../.claude/settings.json) sets `BASH_DEFAULT_TIMEOUT_MS=300000` and
`BASH_MAX_TIMEOUT_MS=10800000` (`3 h`; the full retained-baseline pass outgrew `1 h`). For commands the classifier marks Red (or Amber, on a 1-hour cache),
the hook raises `timeout` to `BASH_MAX_TIMEOUT_MS` for Red and to `600000` for Amber (except in auto
permission mode) so long suites finish synchronously in the foreground without auto-backgrounding.

`python3 scripts/agent_roles.py bounds <model> --harness claude [--ttl 5m|1h]` gives the
[EOQ bounds](../design/token-efficiency-strategy.md#53-arkhe-claude-code-profiles) for each Claude model
profile. The watchdog applies the bounds for each agent's own TTL. `haiku`, `sonnet` and `opus` all
have 1M-token windows. Haiku's list price steps up `5×` for a whole request above `100K` input, so
the coordinator is capped at `95K` and `[W9_PRICE_STEP]` fires there. Sonnet showed no step up to
`257K`, and the pricing page (read 2026-12-22) lists flat pricing across 1M except for Haiku, so Sonnet
and Opus sizes come from EOQ alone (ceilings: Sonnet `270K`, or `305K` on a 1-hour cache; Opus `235K`, or
`265K`).
[.claude/settings.json](../../../.claude/settings.json) pins `CLAUDE_CODE_AUTO_COMPACT_WINDOW` to the
registry's `auto_compact_window` (`400K`). Compaction has been observed to trigger at `0.77` of the window
(`auto_compact_trigger_ratio`, one run), about `308K`, above every hard ceiling, so it only acts as a
safety net. The setting applies to every Claude Code session in this repository except a coordinator started
with its own settings file. `[W9_COMPACT_WINDOW]` flags a main session that compacts lower, or a coordinator
without the smaller window. `[W9_EOQ]` fires at the target `S*` for workers and the Senior
Scientist (hand off at the next clean commit if `>= 20` turns remain) and for the coordinator
([hand-off](#coordinator-compaction-and-hand-off)). The W9
role ceilings are capped at the profile's maximum.

## Watchdog hooks

`scripts/sync_agent_shims.py` writes the registry's `watchdog_hooks` into every `arkhe-claude-*`
agent (with `--as arkhe-claude-coordinator` on both the coordinator agent and inline skill). The
hook spends no model tokens. It never blocks a tool because of its own failure; errors go to
`errors.log` in `$ARKHE_CLAUDE_WATCHDOG_DIR` (default `/tmp/arkhe_claude_watchdog`; the dev container keeps it in the persistent `~/.claude` volume).

| Codes | Event | Effect |
| :--- | :--- | :--- |
| `W1_MODEL` | Transcript ingest | Flags provider/alias model-tier mismatch to the coordinator. |
| `W1_DISPATCH` | `PreToolUse` (`Agent`) | Denies a dispatch whose model or effort differs from the role's preflight or default. |
| `W1_SIZE`, `W7_BASELINE`, `W7_PROSE`, `W7_EXCLUDED` | `SubagentStop` | Report above 3 KB, missing `--require-clean` S3/S4 provenance, or nonzero `excluded_cases`. |
| `W2_GRIND`, `W2_THRASH`, `W2_COMPILE` | Bash result (`PostToolUse` / `PostToolUseFailure`) | Delivers halt via `additionalContext` and sets persistent halt state so `PreToolUse` denies further edits/tests. |
| `W3_GOLDEN`, `W3_HOLDOUT`, `W4_GUARDRAIL`, `W12_BUDGET` | `PreToolUse` (`Edit\|Write\|MultiEdit`) | Pre-emptively denies unauthorized golden/holdout/size-budget edits or guardrail counter removals. |
| `W3_BASH_EDIT` | `PreToolUse` / `PostToolUse` (`Bash`) | Denies an in-place shell edit (`sed -i`, `perl -i`, Python `open(…, 'w')`) whose text names a guarded file or holdout pattern; after any shell writer, halts the agent if a changed diff hunk touches one without authorization. |
| `W10_COORD_READ`, `W1_BRIEF_SIZE` | `PreToolUse` (`Read\|Edit\|Write\|Bash\|Agent`), `UserPromptSubmit` | Coordinator only: denies milestone-document, `src/` and `tests/` access and `@docs/milestone_*` prompts, and dispatch prompts over 3 KB. |
| `W10_WORKER_GATE` | `PreToolUse` (`Bash`) | Implementation workers: denies an unscoped `cargo test` and, after an edit, `check_retained_baselines.py --require-clean`; the verifier runs both. |
| `W9_LONG_CMD` | `PreToolUse` (`Bash`) | On a 5-minute cache, denies over-gate Red commands; otherwise injects a foreground timeout up to `BASH_MAX_TIMEOUT_MS`. |
| `W9_CTX`, `W9_EOQ`, `W9_CHIEF_WRAP`, `W9_PRICE_STEP`, `W10_PROGRESS*` | Tool result | Context, price-step and progress limits; hard `W9_CTX` / `W10_PROGRESS` persist checkpoint/halt locks in `PreToolUse`. |
| `W9_COMPACT_WINDOW` | Status line | The main session's observed auto-compact window is below the registry's `auto_compact_window`, or a coordinator's is far above `coordinator_compact_window`. |
| `W10_NO_CODEGRAPH`, `W10_REREAD`, `W10_CHIEF_READS`, `W10_CHIEF_CALLS` | Tool result | Retrieval discipline. |
| `W9_CACHE_MISS` | Tool result | Reported to the coordinator only. |
| `W9_COMPACT` | `PreCompact`, then `PreToolUse` for the coordinator | Adds Arkhe preservation instructions. After its own compaction the coordinator can't dispatch, commit or merge until it re-reads its contract. A non-coordinator below its own ceiling has automatic compaction blocked and keeps working; at the ceiling, or with unknown context, it is locked into checkpoint-only mode. |
| `W8_429`, `W8_PAUSE`, `W8_WEEKLY_CAP`, `W8_OPUS_FREEZE` | `StopFailure`, tool result | See quota governance; locks subagents into halt mode so they return immediately. |

Shell reads of `src/`/`tests/` files count toward `W10_NO_CODEGRAPH` and `W10_CHIEF_READS` like the
Read tool, and a shell writer that changes the repository diff (outside scratch) counts as an edit.
A checkpoint lock (`W9_CTX`, `W9_COMPACT`) still allows `git status|diff|log|rev-parse|branch|show|add|commit`,
alone or chained with `&&`, with `-C` only inside the agent's own worktree; substitution, pipes, `;`,
redirects, other global options and `--no-verify` are refused. A halt lock allows one read-only git
command.

Agents see their own alerts. `report` prints pending alerts with `ACTION=` suffixes and a `STATUS`
line, then clears them; act on each ACTION under the [coordinator contract](../roles/coordinator.md).
Hooks and the status line need workspace trust. Frontmatter hooks do not run in a `claude -p`
session unless the agents are passed with `--agents`. The status line runs only interactively.
Agent and session hooks can both fire for one event; the watchdog processes it once.

## Swarm audit

`/arkhe-claude-swarm-audit` applies the [swarm audit contract](../roles/swarm-audit.md) to a
coordinator run (architecture: [swarm-audit-architecture.md](../design/swarm-audit-architecture.md)).
It runs inline on the invoking session's model with no watchdog hooks, so the
audit never registers as a live agent; run it in a fresh session, not inside the run being audited.
The shared [`scripts/swarm_audit.py`](../../../scripts/swarm_audit.py) CLI with the Claude Code adapter
(`scripts/swarm_audit/adapters/claude.py`) is the Stage 1 analyzer:

```bash
python3 scripts/swarm_audit.py --harness claude --list           # sessions; Coordinator = agent or orchestrator skill
python3 scripts/swarm_audit.py --harness claude --run <id-prefix> --repo /workspaces/arkhe   # full report
python3 scripts/swarm_audit.py --harness claude --run <id-prefix> --timeline <agent-id-prefix|coordinator>
python3 scripts/swarm_audit.py --harness claude --all            # Stage 4 replay across every run
python3 scripts/swarm_audit.py --backfill-ledgers                # write ledgers for every retained run
```

It reads `~/.claude/projects/<repo-path>/<session>.jsonl` (honouring `CLAUDE_CONFIG_DIR`), each
subagent's `subagents/agent-<id>.jsonl` and `.meta.json` (linked to its dispatch by `toolUseId`), and
the watchdog's `quota_history.jsonl`. Tokens are counted once per API message (the transcript
splits one response over several rows) and weighted with the registry's `token_weights`; quota points
use the registry priors. Every report also writes the run's compact ledger to
`$ARKHE_AUDIT_LEDGER_DIR` (default `~/.arkhe/swarm-ledgers/claude/<session>.json.gz`), which outlives
Claude Code's transcript retention. [Project settings](../../../.claude/settings.json) keep
transcripts for `120` days (`cleanupPeriodDays`). `--json` emits the whole report; unit tests are
`python3 scripts/test_swarm_audit_claude.py`. The Stage 3 `<artifact-dir>` is the auditing session's
scratchpad: give the user the file's full path, and keep only the refactoring plan in `docs/`.

Findings come from the shared [finding catalog](../../../scripts/swarm_audit/catalog.json): each code's
class, severity rule, live detector and remedy are defined there once (`python3 scripts/swarm_audit.py
--catalog` prints it as a table). Both harnesses emit the same record, ranked by severity and then priced
waste. Claude Code detects a cache miss as a rewrite after a gap longer than the cache TTL (a hard
cache), and `CACHE_MISS` replaces the former `COLD_CACHE`.

Status-line quota readings refresh only when the main session receives a response, so a run spent
waiting on subagents is quota-blind; the report gives the longest blind gap and compares the
observed change with the registry priors.

## Efficiency steward

`/arkhe-claude-efficiency-steward` applies the [efficiency steward contract](../roles/efficiency-steward.md)
(design: [efficiency-stewardship.md](../design/efficiency-stewardship.md)) inline on the invoking
model with no watchdog hooks and `model_invocable: false` (manual slash invocation only). Always
invoke it in a **fresh session, never the audit session**, and never inside a live coordinator run.
It reads theory and `python3 scripts/efficiency_register.py list --status open,deferred,rejected`
before examining new observations, and stops for user approval before production edits except
`>= 3`-run `input` recalibrations.
