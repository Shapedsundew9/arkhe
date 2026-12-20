# Completion Plan: Swarm-Audit Migration (A4–A5) and Efficiency Steward (E1–E3)

> **Handoff plan, 2026-12-20.** Self-contained for a fresh agent. Delete this file in the final
> commit of phase P4. Branch: `swarm-audit-architecture` (A0–A3 and E0 committed).

## Context (read first, in this order)

1. [repo-common.md](instructions/repo-common.md) and the [authoring guide](instructions/README.md).
2. [efficiency-stewardship.md](instructions/design/efficiency-stewardship.md): the design, with the
   User's decisions in §11. Your target state.
3. [efficiency-steward.md](instructions/roles/efficiency-steward.md): the draft role contract.
4. [swarm-audit-architecture.md](instructions/design/swarm-audit-architecture.md) §§6, 9, 10, 12.
5. Code: `scripts/swarm_audit/` (`cli.py`, `rules.py`, `catalog.json`, `ledger.py`, `adapters/`).
   Use CodeGraph (`codegraph explore`) before reading files.

**User decisions (final):** steward runs on the invoking model (`tier: null`); register at
`docs/instructions/efficiency_register.json`; every steward change set needs user approval except
`input` recalibrations meeting the `>= 3`-isolated-run rule; the steward sits above the repo's roles,
answers to the User, and has no scientific authority.

## Why this order

One agent, sequential phases, no parallel edits to the same files.

- The **register comes first** (P1) because A4's calibration output and A5's
  `UNMECHANIZED_RECURRENCE` both need a durable cross-audit home. Built before them, neither invents
  its own store.
- **Registration and doc narrowing come last** (P4) so the new skill never ships naming tools that
  don't exist yet, and so the architecture document, strategy §6 and the harness documents are
  edited once.
- **The first steward run (P5) is the User's**, in a fresh session with the new skill. It is not an
  implementation task.

## P1 — Efficiency register and CLI (design E1)

New files only: `docs/instructions/efficiency_register.json`, `scripts/efficiency_register.py`,
`scripts/test_efficiency_register.py`. Keep each script `<= 1,400` lines.

- **Schema** as in design §7: `{"schema": 1, "entries": [...]}`. Entry key `(code, role|null)`.
  Fields: `id` (`ER-NNNN`), `code`, `role`, `kind`, `observations` (keep the five most recent, plus
  `count`, `first_seen`, `audits`, `seen_on`), `measurable_on`, `status`, `decision`, `reopen_if`.
- **Verbs:**
  - `observe --report <json>`: add one observation per finding. Idempotent per `(run, code, role)`.
    Creates an `open` entry when none exists. An observation dated after the decision on a
    `mechanized` entry, or an `accepted` entry with commits, reopens it and marks a loop failure.
  - `list [--status ...] [--code ...] [--json]`: bounded table output for the steward's warmup.
  - `decide <id> --status --rationale (<= 300 chars) --layers --harnesses [--commits] [--reopen-if] --by user|steward`:
    rejects `rejected`/`deferred` without `--reopen-if`, and rejects `--by steward` unless
    `kind == input` with `--runs >= 3`.
  - `check`: schema and invariant validation. Exits non-zero with a `*_FAIL` line.
- **`measurable_on`**: compare the catalog code's `requires` with each adapter's `CAPABILITIES`. Do
  not hard-code harness lists.
- **`swarm_audit.py --observe`**: after a report, call the register's `observe` with the report's
  findings. Add it to `cli.py` and its test in `test_swarm_audit_cli.py`.
- **Tests:** idempotency, reopen-on-recurrence, `decide` guards, `check` failures, `measurable_on`
  derivation, round-trip on one retained ledger fixture.
- **Commit:** `feat(steward): efficiency register and CLI (E1)`.

## P2 — Calibration (architecture A4, adjusted)

As architecture §9 specifies (`--calibrate`: $X$, $k_w$, $\Delta$, $O$, $F$, $g$, runtime tail and
quota rate per `(harness, role, model_family, cache_ttl)`, medians/IQR/n, `>= 3` isolated runs per
cell). **Change from the original A4:** it does not edit the registry or ask the User directly. It emits
the proposal table and a registry diff, and records each cell as an `input` observation in the register
(`kind: input`, with the run count). Applying it is the steward's job in P5.

- **Commit:** `feat(swarm-audit): --calibrate emits input observations (A4)`.

## P3 — Replay and coherence checks (architecture A5, adjusted)

- **Claude Code hook replay**, as architecture §10 describes: feed historical `ToolEvent`s through the
  `PreToolUse`/`PostToolUse` logic in `scripts/claude_watchdog.py` and diff the decisions.
- **`UNMECHANIZED_RECURRENCE`**: compute it from the register (an entry with `>= 2` audits whose
  catalog `live_detector` is `post-hoc only`), not from a separate store. Add it to `catalog.json`.
- **`scripts/check_strategy_tables.py`**: fail when the strategy §5 tables disagree with
  `agent_roles.py bounds`. The steward's coherence step relies on it. Wire it into the unit-test
  discovery, and into the pre-commit hook if cheap.
- **Commit:** `feat(swarm-audit): hook replay, recurrence from register, strategy-table check (A5)`.

## P4 — Register the role and narrow the audit (design E2)

- **`agent_roles.json`**: add the role `efficiency-steward`: `tier: null`, `model_check: "none"`,
  `harnesses: ["antigravity", "claude"]`, `skill.name: arkhe-efficiency-steward`, and
  `claude_skill` (`arkhe-claude-efficiency-steward`, `context: inline`, user-invoked; set
  `model_invocable: false` if the generator supports it). Then run `python3 scripts/sync_agent_shims.py`.
- **[swarm-audit.md](instructions/roles/swarm-audit.md)**:
  - Stage 3 adds `swarm_audit.py --observe`.
  - Stage 4 shrinks to the design §6 fast path (adapter or format fixes, false-positive fixes with
    replay proof, rendering). Its remediation plan becomes candidate remedies for the steward.
  - The structural refactoring plan stays with the audit.
  - Update the role's registry `description` to match.
- **[Roles README](instructions/roles/README.md)**: add a "System level" note above the role table
  for the steward. It answers to the User and is outside the Level 1/2 chain.
- **[Authoring guide](instructions/README.md)**:
  - Add a source-of-truth row for the register.
  - Update the Claude validation text's agent and skill counts ("five skills" becomes six).
- **Architecture document**:
  - §2: add a Decision row (owner: steward).
  - §6.6: the calibration proposal goes to the steward.
  - §11: add the register row.
  - §12: mark A4/A5 done and link design §9.
  - §13: close decision 1 (the ledger location stays as proposed).
- **Strategy §6**: add a row naming the steward as the owner of changes to that document.
- **Harness documents**: add a short **Efficiency steward** entry-point paragraph to
  [antigravity.md](instructions/harness/antigravity.md) and [claude.md](instructions/harness/claude.md)
  (skill names, "fresh session, never the audit session").
- **Design note and role**: set the design status to *Accepted*, and remove the role's *Draft* banner.
- **Delete this file.**
- **Validation (all must pass, never `--no-verify`):**
  `python3 scripts/sync_agent_shims.py --check`, `python3 scripts/check_agent_instruction_architecture.py`,
  `python3 scripts/check_doc_links.py`, `python3 -m unittest discover -s scripts -p 'test_*.py'`,
  `npx markdownlint-cli2` on the changed `.md` files, `python3 scripts/check_size_budgets.py --staged`, and
  `claude plugin validate --strict .claude/skills` if the Claude CLI is available.
- **Commit:** `docs(instructions): register efficiency steward, narrow swarm audit (E2)`.

## P5 — First steward run (design E3, User-invoked)

Not part of the implementation agent's work. The User starts a fresh session with the steward skill.
It:

1. seeds the register from history: run `swarm_audit.py --all --observe` over the retained ledgers
   (or `--backfill-ledgers` first), and add the commits tagged `(audit …)`;
2. reviews the `71d8078e` remedies (`7fdfc9d`, `4c923d8`) for Antigravity parity;
3. decides P2's Claude Code calibration cells, which land without approval only where `>= 3` runs
   exist.

## Stop conditions for the implementing agent

- Any `*_FAIL` from repository tooling: report it verbatim to the User and stop.
- A design question this plan doesn't answer (for example, the generator lacks `model_invocable`): pick
  the option closest to the design note, record it in the commit body, and continue. Escalate only if it
  contradicts a User decision above.
- Context above your harness's EOQ target ($S^*$, `python3 scripts/agent_roles.py bounds`) between
  phases: commit, and hand off with a `<= 2 KB` note naming the next phase.
