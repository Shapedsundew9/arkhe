# Agent Roles

Harness-neutral role definitions for Arkhe agents. Every agent reads, in order:

1. [`repo-common.md`](../repo-common.md) — rules that bind **all** agents and humans;
2. its role document below;
3. the harness document for the harness it is running in:
   [Antigravity CLI](../harness/antigravity.md) or [VS Code GitHub Copilot](../harness/copilot.md).

Roles, capability tiers, and per-harness model IDs are defined once in
[`agent_roles.json`](../agent_roles.json). The vendor entry files (`.agents/skills/*/SKILL.md`,
`.github/agents/*.agent.md`) are **generated** thin shims — edit the role documents or the registry, then
run `python3 scripts/sync_agent_shims.py` (the pre-commit hook runs `--check --staged`). For changes to
the instruction system itself, follow the [authoring guide](../README.md).

## Roles

| Role | Decision level | Harnesses | Document |
| :--- | :--- | :--- | :--- |
| Implementation Worker | Executes one phase brief; 2-strike bounded | all | [implementation-worker.md](implementation-worker.md) |
| Verifier | Independent per-phase audit; no decisions | all | [verifier.md](verifier.md) |
| Coordinator (Senior Scientist) | **Level 1** — intra-phase & intra-milestone execution | all | [coordinator.md](coordinator.md) |
| Chief Scientist | **Level 2** — Charter §§2–3, parameters, gates, holdouts, milestone structure | all | [chief-scientist.md](chief-scientist.md) |
| Operational Watchdog | Sidecar; no scientific decisions | Antigravity only | [watchdog.md](watchdog.md) |
| Swarm Auditor | Post-run efficiency audit (user-invoked workflow) | Antigravity only | [swarm-audit.md](swarm-audit.md) |

The User (Principal Investigator) sits above Level 2 and decides only Charter-Core Invariant questions
and unresolvable Charter risk ([repo-common.md](../repo-common.md) Rule 7).

## Model selection

Each role names a capability **tier** (`frontier-reasoning`, `implementer`, `sidecar`) and a default
**effort** (`high`; some roles allow an `xhigh` opt-in). Each harness maps tiers to its own model IDs.
Never hard-code a model ID in a role document, script, or brief: resolve it with
`python3 scripts/agent_roles.py model <role> [--harness <h>] [--effort <e>]`. Effort tiering:

- **Implementation Worker / Verifier:** `high` by default (harness wiring, already-specified `DR #`
  implementations, documentation, closeout and holdout sealing, mechanical refactors, verification).
  `xhigh` is reserved for novel, mathematically/algorithmically complex core-engine phases (e.g. a
  first-pass structural learner, e-graph, or theorem compilation) or after a `high` worker escalates a
  subtle algorithmic failure.
- **Coordinator:** `high` for routine orchestration; `xhigh` only when the User selects it.
- **Chief Scientist:** always the frontier tier at `high`, always a fresh agent.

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
| `run-finite-job` | Run a build/test/sweep so the harness wakes you once when it exits; no polling. |
| `long-lived-service` | Run an indefinite service (only these may be daemonized). |
| `wall-clock-timer` | One-shot timer for a wall-clock/external wait with no local child process. |
| `quota-status` | Read the shared model-quota pool, where the harness has one. |
| `codegraph-explore` | CodeGraph symbol lookup with a 3–4 file cap. |
| `scratch-dir` | Uncommitted location for long briefs, rulings, and tables referenced from posts. |
| `parallel-track` | Run file-disjoint work concurrently and merge it back. |
| `watchdog` | Mechanical anti-grind / integrity / quota monitoring, where available. |
