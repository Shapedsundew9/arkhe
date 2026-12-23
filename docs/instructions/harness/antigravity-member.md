# Harness: Antigravity CLI, for every agent

Use this after your [role contract](../roles/README.md). It is the only harness document a worker,
verifier or scientist needs; don't open [antigravity.md](antigravity.md), which covers spawning, quota
and audits.

**Workers and verifiers, first command:** `python3 /workspaces/arkhe/scripts/swarm_preflight.py --stage worker --name <name>`.

## Primitives

| [Primitive](../roles/README.md#harness-primitives) | Antigravity mechanism |
| :--- | :--- |
| `post(recipient, tag, body)` | Board post. Recipients go **exclusively on line 1** (`@coordinator [escalation]`); never write `@<member>` in body prose, quotes, or backticks unless you intend to wake that agent now — use plain role names (`verifier`, `Chief Scientist`, `monitor`). Posts are **`<= 3 KB`** (the watchdog flags `> 4 KB`); offload longer specs to `scratch-dir` or `docs/`. |
| `sleep-until-addressed` | End the turn with `swarm_wait{since: <highest_seq_seen>, mentions_only: true}`. Senior Scientist, Chief Scientist, and verifiers **always** set `mentions_only: true`. |
| `read-message(seqs)` | `read_board{seqs: [...]}` for the exact cited posts; never `read_board{limit: N, since: 0}` dumps. |
| `run-finite-job` | `run_command` in the foreground (`IsDaemon: false`) with a generous `NotificationTimeoutSeconds` hang guard (about `2×` expected runtime, or `3600` when unknown) so the harness wakes you **once** on exit; chain deterministic post-processing into the same command (`batch.sh && python3 analyze.py`) so completion delivers a compact summary. Short checks use `WaitMsBeforeAsync: 10000` so they never background. Never `nohup … &`, trailing `&`, or `schedule` polling for finite jobs: prompt caches expire after ~5 minutes, so periodic wakeups re-ingest full history uncached, and `&` jobs can die with the shell. If a still-running reminder fires while logs show healthy progress, end the turn and wait. |
| `codegraph-explore` | Every `workspace: "share"` worktree automatically receives a live, auto-syncing local `.codegraph/codegraph.db` seeded from `/workspaces/arkhe` by `.githooks/post-checkout` and `swarm_preflight.py --stage worker` (never pass `-p /workspaces/arkhe` from a worktree, and do not skip CodeGraph). **Targeted lookups (fits inline, zero truncation):** CLI `codegraph node <symbol>`, `codegraph node -f <file> --symbols-only`, or `codegraph callers <symbol>` / `codegraph impact <symbol>`. **Multi-file flow / discovery (13–24 KB, which middle-truncates in `run_command`):** call Lazy MCP `call_mcp_tool{ServerName: "codegraph", ToolName: "codegraph_explore", Arguments: {"query": "<1-3 symbols>", "maxFiles": 3, "projectPath": "<worktree-root>"}}` and **`read_file` the saved `output.txt` if it spills to a file** (reads the full output cleanly without middle-truncation). Never run raw `codegraph explore` via `run_command` and ignore a middle-truncated preview. |
| `scratch-dir` | `<artifact-dir>/scratch/` (e.g. `brief_<phase>.md`, `dr_<num>.md`). It is on a persistent volume, so it is also the durable hand-over directory; cite absolute paths. |

Wide-line Markdown files truncate at `46,080` bytes in `read_file`; locate headings with `rg -n` and read
`<= 40`-line slices.

## Session size and long commands

`python3 scripts/agent_roles.py bounds <model>` prints your target and ceiling context.

- **Finite-Horizon Finish Rule:** never restart a worker below $S_{\min}$ or with `<= 10` turns left
  to commit unless it hits a hard ceiling, compaction (`CHECKPOINT`), or quota pause. Conversely,
  when `>= 20` turns remain and context is at/above $S^*$, hand off at the next clean commit.
- **Long-Command Context Gate (`W9_LONG_CMD` / `W9_CACHE_MISS`):** Antigravity Gemini-4's implicit
  cache hit rate drops from `99.8%` (`< 1m`) to `80%` (`5–8m`) and `56%` (`10–15m`). Keep `< 2m`
  tests in-session, allow `2–5m` runs only at `<= 150K`, and **never** launch `>= 5m` sweeps or
  empirically slow (`>= 180s`) commands above `80K` context — stack them onto a clean checkpoint and
  run them on **Turn 1** of a fresh worker/verifier (`~15K`) before reading `src/` or diffs.
- Step down `gemini-4-neon-medium` → `gemini-helium-high` on `--lifecycle w9` continuations
  (or `gemini-helium-medium` when `verification-only: true`) unless `senior-scientist` explicitly
  requests `gemini-4-neon-medium` (`--opt-in`) for remaining core-algorithm work.

## Quota

**Worker self-pause.** On a `[quota]` system message `<= 22%` or a `[quota-pause]` post, do not start a new
edit/test cycle or sweep: finish the current atomic call, keep WIP uncommitted in the tree (never commit
broken code), post `@coordinator [quota-checkpoint]` with a 2-line WIP summary + exact next step, and
sleep with `mentions_only: true`.
