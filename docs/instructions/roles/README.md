# Agent Roles

Harness-neutral role definitions for Arkhe agents. Every role-based agent reads, in order:

1. [`repo-common.md`](../repo-common.md) — general rules that bind **all** agents and humans;
2. its role document below;
3. the harness document for the harness it is running in:
   [Antigravity CLI](../harness/antigravity.md), [VS Code GitHub Copilot](../harness/copilot.md)
   or [Claude Code](../harness/claude.md). On Antigravity and Claude Code, workers, verifiers and
   scientists read only the short member document
   ([Antigravity](../harness/antigravity-member.md), [Claude Code](../harness/claude-member.md)); the
   other roles read it first, then the full one. The generated entry files link the right ones.

Scientific rules are not part of the default read list. The implementation worker, verifier, Senior
Scientist, and Chief Scientist read [scientific-integrity.md](../scientific-integrity.md) as required
by their contracts; the swarm auditor uses it only when auditing scientific work. The Coordinator and
Watchdog do not read it as part of their mechanical roles. Solo agents read it only when their task
changes or evaluates the scientific model, parameters, experiments, gates, or evidence.

Roles, capability tiers, and per-harness model IDs are defined once in
[`agent_roles.json`](../agent_roles.json). The vendor entry files (`.agents/skills/*/SKILL.md`,
`.github/agents/*.agent.md`, `.claude/agents/*.md`, `.claude/skills/*/SKILL.md`) for the roles are
**generated** thin shims — edit the role documents or the registry, then
run `python3 scripts/sync_agent_shims.py` (the pre-commit hook runs `--check --staged`). For changes to
the instruction system itself, follow the [authoring guide](../README.md).

## Roles

**System level (outside the Level 1/2 chain):** the [Efficiency Steward](efficiency-steward.md)
(Antigravity, Claude Code; user-invoked) sits **above** the repository's swarm roles and answers to
the User directly. It maintains the efficiency rules, operational registry bounds, finding catalog,
and watchdogs that every role below runs inside, and holds no scientific authority.

| Role | Decision level | Harnesses | Document |
| :--- | :--- | :--- | :--- |
| Implementation Worker | Executes one phase brief; 2-strike bounded | all | [implementation-worker.md](implementation-worker.md) |
| Verifier | Independent per-phase audit; no decisions | all | [verifier.md](verifier.md) |
| Coordinator (Mechanical Dispatcher) | Operational — spawn/kill, merges, preflight, quota; no science | all | [coordinator.md](coordinator.md) |
| Senior Scientist | **Level 1** — respawnable technical lead; phase briefs & intra-milestone triage | all | [senior-scientist.md](senior-scientist.md) |
| Chief Scientist | **Level 2** — Charter §§2–3, parameters, gates, holdouts, milestone structure | all | [chief-scientist.md](chief-scientist.md) |
| Operational Watchdog | Sidecar; no scientific decisions | Antigravity only | [watchdog.md](watchdog.md) |
| Swarm Auditor | Post-run efficiency audit (user-invoked workflow) | Antigravity, Claude Code | [swarm-audit.md](swarm-audit.md) |
| Process Pragmatism Reviewer | Whether the process was worth running (user-invoked, read-only) | Claude Code only | [process-review.md](process-review.md) |

The User (Principal Investigator) sits above Level 2 and decides only Charter-Core Invariant questions
and unresolvable Charter risk ([scientific-integrity.md](../scientific-integrity.md#architectural-integrity--parameter-discipline), Rule 7).

## Model selection

Each role names a capability **tier** (`frontier-reasoning`, `senior-reasoning`, `implementer`,
`sidecar`) and a default **effort** (`high`, `medium`, or `low`; some roles allow an opt-in). Each
harness maps tiers to its own model IDs. Never hard-code a model ID in a role document, script, or
brief: resolve it with `python3 scripts/agent_roles.py model <role> [--harness <h>] [--effort <e>]`.
A role definition may set a different effort for one harness. That harness's document gives the
resulting values, may restrict an opt-in further, and takes precedence over the defaults below:

- **Coordinator (Mechanical Dispatcher):** `sidecar` tier at `medium` — purely mechanical
  spawning, merges, ledger, and quota timers with minimal context growth over 15–20 hour runs.
- **Senior Scientist (Level 1):** `senior-reasoning` tier at `medium` by default (opt-in `high` for
  complex algorithmic phases), respawned fresh per phase, at its harness context ceiling, and before quota pauses.
- **Implementation Worker / Verifier:** `implementer` tier — workers at `high` by default (opt-in `xhigh`
  reserved for novel, mathematically/algorithmically complex core-engine phases or after a `high` worker
  escalates a subtle algorithmic failure); verifiers at `medium` (opt-in `high`).
- **Chief Scientist (Level 2):** started fresh on demand from the `frontier-reasoning` stage profiles
  (`agent_roles.py model chief-scientist --stage s2|s3|s4 [--opt-in]`): `S2` routine Level-2 rulings use
  the lower-cost `S2` default (with an `S2` opt-in), while `S3`/`S4` holdout/closeout gates use the
  `S3`/`S4` default (with an `S3`/`S4` opt-in). Soft wrap at `150K` context (`[finish-ruling]`), hard cap
  `220K`, and always retired before quota pauses.

## Harness primitives

Role documents describe actions with these primitives; each harness document says how to perform them
(or that they do not apply).

| Primitive | Meaning |
| :--- | :--- |
| `spawn-fresh(role)` | Start a new agent with the role's registry model and a self-contained brief. Never fork the caller's context. |
| `retire(agent)` | Terminate an agent whose work is done. |
| `post(recipient, tag, body)` | Send a `<= 3 KB` tagged message (`[escalation]`, `[done]`, `[binding]`, `[quota-checkpoint]`) to exactly the intended recipient. |
| `sleep-until-addressed` | Wait only for messages addressed to you; never wake on unrelated traffic. |
| `read-message(seqs)` | Read only the exact cited messages, never whole histories. |
| `run-finite-job` | Run a build/test/sweep and its deterministic post-processing as one blocking command with a generous hang guard. Wait for one compact result; never poll. |
| `long-lived-service` | Run an indefinite service (only these may be daemonized). |
| `wall-clock-timer` | One-shot timer for a wall-clock/external wait with no local child process. |
| `quota-status` | Read the shared model-quota pool, where the harness has one. |
| `codegraph-explore` | CodeGraph symbol lookup with a 3–4 file cap. Batch independent read-only probes and use bounded excerpts rather than whole files, diffs, or logs. |
| `scratch-dir` | Uncommitted location for long briefs, rulings, and tables referenced from posts. Files that a later session needs go in its durable hand-over directory. |
| `parallel-track` | Run file-disjoint work concurrently and merge it back. |
| `watchdog` | Mechanical anti-grind / integrity / quota monitoring, where available. |
