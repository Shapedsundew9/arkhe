# Harness: Antigravity CLI (Gemini swarm)

This document maps the harness-neutral primitives used in [`roles/`](../roles/README.md#harness-primitives)
onto Antigravity CLI swarm mechanics. Read it **after** your role document when your session runs in
Antigravity. Model IDs come from [`agent_roles.json`](../agent_roles.json); on this harness the effort
is a model-ID suffix (`<tier-model>-<effort>`), so resolve them with
`python3 scripts/agent_roles.py model <role> [--effort xhigh]` instead of typing them from memory.

## Primitive mapping

| Primitive | Antigravity mechanism |
| :--- | :--- |
| `spawn-fresh(role)` | `swarm` spawn of a new member with `model = role-model(role)`. **Never** `fork: "coordinator"`. Before every spawn require `PREFLIGHT_OK` from `python3 scripts/swarm_preflight.py --stage spawn --name <name> --subphase <id> --model <model> --brief <path>` (pass `--workspace inherit` for non-verifier `inherit` roles; `verifier*`/`*-verifier` default to `inherit`); every worker and verifier's mandatory first command is `python3 /workspaces/arkhe/scripts/swarm_preflight.py --stage worker --name <name>`. |
| `retire(agent)` | `swarm{action: "kill", name: "<member>"}`. |
| `post(recipient, tag, body)` | Board post. Recipients go **exclusively on line 1** (`@coordinator [escalation]`); never write `@<member>` in body prose, quotes, or backticks unless you intend to wake that agent now — use plain role names (`verifier`, `Chief Scientist`, `monitor`). Posts are **`<= 3 KB`** (the watchdog flags `> 4 KB`); offload longer specs to `scratch-dir` or `docs/`. |
| `sleep-until-addressed` | End the turn with `swarm_wait{since: <highest_seq_seen>, mentions_only: true}`. Chief Scientist and verifiers **always** set `mentions_only: true`. |
| `read-message(seqs)` | `read_board{seqs: [...]}` for the exact cited posts; never `read_board{limit: N, since: 0}` dumps. |
| `run-finite-job` | `run_command` in the foreground (`IsDaemon: false`) with a generous `NotificationTimeoutSeconds` hang guard (about `2×` expected runtime, or `3600` when unknown) so the harness wakes you **once** on exit. Short checks use `WaitMsBeforeAsync: 10000` so they never background. Never `nohup … &`, trailing `&`, or `schedule` polling for finite jobs: prompt caches expire after ~5 minutes, so periodic wakeups re-ingest full history uncached, and `&` jobs can die with the shell. If a still-running reminder fires while logs show healthy progress, end the turn and wait. |
| `long-lived-service` | `IsDaemon: true` — strictly for indefinite services. |
| `wall-clock-timer` | `schedule{DurationSeconds, TimerCondition: "never", Prompt}` — strictly for wall-clock/external waits with **no** blocking local child process (e.g. quota auto-resume). |
| `quota-status` | `swarm{action: "models"}` → `quota_remaining`, `quota_resets` (ISO-8601 UTC). All `gemini-4-*` models share **one 5-hour quota pool**. |
| `codegraph-explore` | Lazy MCP `call_mcp_tool{ServerName: "codegraph", ToolName: "codegraph_explore", Arguments: {"query": "<1-3 symbols>", "maxFiles": 4}}` when available, else CLI `codegraph explore -p /workspaces/arkhe --max-files 3 "<1-3 symbols>"`. `.codegraph/` is gitignored and absent in `workspace: "share"` worktrees, so **always** pass `-p /workspaces/arkhe`; never default 12-file dumps, which `run_command` middle-truncates. |
| `scratch-dir` | `<artifact-dir>/scratch/` (e.g. `brief_<phase>.md`, `dr_<num>.md`). |
| `parallel-track` | `workspace: "share"` git worktree branch, merged with `python3 scripts/swarm_merge.py <branch>`; spawn a `shepherd` worker only on `MERGE_FAIL not_ff`. |
| `watchdog` | The [`watchdog`](../roles/watchdog.md) sidecar (`@monitor`) plus [`scripts/swarm_watchdog.py`](../../../scripts/swarm_watchdog.py). |

Wide-line Markdown files truncate at `46,080` bytes in `read_file`; locate headings with `rg -n` and read
`<= 40`-line slices.

## Swarm startup (coordinator)

Run these steps **in order** before the first `swarm_preflight.py --stage spawn` call:

1. **Clean-tree check:** `git status --short` as in the [coordinator role](../roles/coordinator.md#1-pre-flight).
2. **Refresh CodeGraph and stamp `indexed_head`:** `codegraph index /workspaces/arkhe && python3 scripts/swarm_merge.py --reindex-only --swarm-id <id>` (`codegraph index` alone does not write `/tmp/arkhe_swarm_<id>/indexed_head`).
3. **Initialize quota state:** query `swarm{action: "models"}` and record live quota with `python3 scripts/swarm_watchdog.py --swarm-id <id> --record-quota <pct> --record-reset <iso>` so `last_quota.pct` is populated before preflight.
4. **Spawn `@monitor`:** run `swarm_preflight.py --stage spawn --name monitor --subphase monitor --model <watchdog-model> --brief <path> --swarm-id <id>` (always use `--subphase monitor`, never an implementation subphase), then spawn `@monitor` fresh on `role-model(watchdog)` loading the `arkhe-watchdog` skill so zero-token `scripts/swarm_watchdog.py --watch` polling is active from Turn 1.
5. **Chief Scientist on demand:** spawn the Chief Scientist only at the first Level-2 escalation or `S3` gate.

## Quota governance (`W8`)

Burning the shared pool to `0%` crashes workers, coordinator, and monitor on `429` with no timer armed,
causing hours of dead stall. The coordinator follows this state machine strictly:

1. **`<= 22%` remaining — spawn & Chief-Scientist freeze.** Never spawn a new worker or verifier and never
   wake the Chief Scientist for a heavy `DR #` review (a frontier-tier review plus coordinator turn can
   burn `15–20%` in 10 minutes). If the active worker can finish its atomic step in `<= 2–3` minutes above
   `18%`, let it commit; otherwise go to step 2.
2. **`<= 18%` remaining (or `[quota-pause]` from monitor) — coordinated pause.**
   - Call `swarm{action: "models"}` for authoritative `quota_remaining` / `quota_resets`.
   - Post a line-1-only `@<worker> [quota-pause]` to any `working` worker: finish the current atomic step,
     post `[quota-checkpoint]`, sleep with `mentions_only: true`.
   - **Pre-pause cold-cache cleanup** (a bloated conversation woken after 5 hours pays `100K–514K`
     uncached tokens in one call): kill any worker whose phase commit is already on `main` (or with
     `>= 200K` context on a clean checkpoint) — a later defect gets a fresh fixer at `~14K`; always kill
     `monitor` (stateless; state persists in `/tmp/arkhe_watchdog_state_<id>.json`) and respawn it fresh at
     `~12K` on resume; kill the Chief Scientist if it has `>= 180K` context so the next Level-2 escalation
     spawns fresh from committed `DR #` records.
   - `wait_secs = max(60, int(reset_epoch - now_epoch) + 180)` (+3-minute clock-skew margin).
   - Arm one timer with **`TimerCondition: "never"`** (so trailing `[quota-checkpoint]` posts cannot cancel
     it): `schedule{DurationSeconds: <wait_secs>, TimerCondition: "never", Prompt: "[quota-resume] 5h quota
     window refreshed (<resets_utc>). Check swarm{action:'models'} to confirm >=90%, then respawn fresh
     monitor and resume parked worker(s)."}`, then park with `swarm_wait{since: <LAST>, mentions_only: true}`.
3. **`[quota-resume]` at `reset + 180s` — unattended auto-resume.** Call `swarm{action: "models"}`. Below
   `90%`, arm a `300s` retry timer (`TimerCondition: "never"`) and sleep. At `>= 90%`, spawn a fresh
   `monitor` (`--clear-pause --record-quota <pct> --record-reset <iso>`) and wake only parked workers with
   line-1 mentions (never a sleeping Chief Scientist or verifier without pending work).
4. **Emergency `429`.** If a worker crashes on `429` while quota remains, parse `Resets in XhYmZs`, wake no
   one, and arm `schedule{DurationSeconds: parsed_secs + 180, TimerCondition: "never", Prompt:
   "[quota-resume] ..."}`.

**Worker self-pause.** On a `[quota]` system message `<= 18%` or a `[quota-pause]` post, do not start a new
edit/test cycle or sweep: finish the current atomic call, keep WIP uncommitted in the tree (never commit
broken code), post `@coordinator [quota-checkpoint]` with a 2-line WIP summary + exact next step, and
sleep with `mentions_only: true`.

**Parallelism gate.** Run file-disjoint `workspace: "share"` tracks in parallel **only when
`quota_remaining >= 30%`**.

## Lifecycle & context ceilings

| Member | Ceiling | Action |
| :--- | :--- | :--- |
| Worker | compaction `#1` or `>= 300K` (`>= 200K` entering a quota pause) | Land a sub-phase checkpoint commit (`Phase Xa-1`), kill, spawn fresh (`Phase Xa-2`, `~15K`). |
| Verifier | `<= 120K` target, `150K` ceiling | Spawn only after the phase commit is on `main`; kill right after `[done]`. |
| Monitor | `>= 40K` (`[W9_MONITOR_RESET]` / `[monitor-reset]`) and every quota pause | Kill and respawn fresh; it resumes from its `/tmp` state file. |
| Chief Scientist | `>= 180K` across a quota pause | Kill before cooldown; respawn fresh reading `docs/decision_records.md`, milestone plans, and the cited `read_board{seqs}`. |

- Update `plan.json` (`swarm_pane`) only at phase milestones, not every sub-checkpoint.
- At phase transitions and before quota pauses run `python3 scripts/phase_ledger.py set ...`; after
  verification and before the next phase `python3 scripts/phase_hygiene.py --phase <id> --swarm-id <id>`
  must pass or every `HYGIENE_ACTION` must be resolved.
- If the runtime cannot preserve a dispatcher across coordinator resets, resume from
  `phase_ledger.py show` and the board tail; do not invent a dispatcher role.
- Respect the preflight 3-attempt subphase budget unless an explicit `DR #` override is recorded. On any
  `PREFLIGHT_FAIL`, post the line verbatim and stop; never spawn/retry around it.
- **Closeout:** post `[done] Milestone <M> completed ...` on line 1 (no leading `@<worker>`) and kill
  **all** remaining members including `monitor` and `chief-scientist`.

## Watchdog checks enforced on this harness

`W1` model leaks (via the registry), mid-body `@mention` wakes, `> 4 KB` posts; `W2` 2-strike grind;
`W3` test/golden/holdout edits; `W4` guardrail masking; `W5` deadlock; `W6` runaway sweeps; `W7`
missing machine-checked evidence on `S3`/`S4` requests; `W8` quota pause with adaptive heartbeat (`30m`
above `40%`, `10m` at `25–40%`, `5m` at `<= 25%`) plus weighted-token burst detection; `W9` context bloat;
`W10` pre-first-edit context and repeated reads; `W11` preflight; `W12` budget. See the
[watchdog role](../roles/watchdog.md) for the alert → action table.
