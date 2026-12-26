# Authoring AI Instructions

This document is the contributor guide for changing Arkhe's AI instructions, roles, skills, agents, and
model assignments. The [instruction-authoring skill](../../.agents/skills/arkhe-instructions/SKILL.md)
points here; this guide is the source of truth.

## Source of truth

| Content | Canonical location | Rule |
| :--- | :--- | :--- |
| General repository policy | [`repo-common.md`](repo-common.md) | Keep it short, harness-neutral, and applicable to every agent, including solo sessions. Put role lifecycle, context/token hygiene, and tool mechanics in role or harness documents, not here. |
| Scientific and architectural invariants | [`scientific-integrity.md`](scientific-integrity.md) | Load only for scientific work; required roles are named in the document and their role contracts. |
| Role behavior and decision rights | [`roles/`](roles/README.md) | Describe responsibilities and actions using harness-independent primitives. Put detail for a single-harness role only in that role's document and identify the harness restriction. |
| Tool-specific mechanics | [`harness/`](harness/antigravity.md) | Map role primitives to concrete tools. Keep these details out of portable role contracts. Text a worker, verifier or scientist needs goes in `<harness>-member.md` (`<= 6 KB`), everything else in `<harness>.md`, and nothing in both. |
| Design rationale: the [token-efficiency cost model](design/token-efficiency-strategy.md) and the [swarm-audit architecture](design/swarm-audit-architecture.md) | [`design/`](design/swarm-audit-architecture.md) | Explains and derives; never on an agent's default read list. Roles and harness documents link to specific sections. Numbers live in the registry, not here. |
| Roles, tiers, effort, model IDs, and generated-shim metadata | [`agent_roles.json`](agent_roles.json) | This is the single source for role-to-tier and per-harness model mappings. Do not copy model IDs into portable instructions. |
| Cross-audit efficiency observations and stewardship decisions | [`efficiency_register.json`](efficiency_register.json) | Data store edited only through `scripts/efficiency_register.py` (`observe`, `list`, `decide`, `check`); never on an agent's default read list. |
| Milestone-specific invariants and historical lessons | [`../milestone_invariants.md`](../milestone_invariants.md), the Charter, and milestone plans | Keep temporary phase and milestone details out of repository-wide and reusable role guidance. |
| Vendor entry points | [`GEMINI.md`](../../GEMINI.md), [`CLAUDE.md`](../../CLAUDE.md) and [Copilot instructions](../../.github/copilot-instructions.md) | Keep these aligned and limited to pointers to shared instructions. |
| Installed skill and custom-agent entry files | `.agents/skills/*/SKILL.md`, `.github/agents/*.agent.md`, `.claude/agents/*.md` and `.claude/skills/*/SKILL.md` | Generated shims are disposable. Never edit them by hand. |

Use the harness-neutral role primitives (`spawn-fresh`, `post`, `scratch-dir`, and others in
[`roles/README.md`](roles/README.md)) in portable role documents. Name a concrete tool only in a harness
document or when a portable repository rule explicitly requires that repository command.

## Making changes

### Change an existing role or instruction

1. Decide whether the change is general policy, scientific policy, role behavior, harness mechanics,
   model configuration, or milestone-specific evidence using the table above.
2. Edit the canonical source. Update directly related role/harness references and tests together.
3. If an entry file, description, tool list, model preference, harness assignment, or other generated
   metadata changes, update [`agent_roles.json`](agent_roles.json) and regenerate the shims.
4. Do not add a vendor model ID or model-family name to `repo-common.md` or a role contract intended for
   multiple harnesses. Change the registry mapping instead. A concrete harness name may appear where
   necessary to identify its harness document or explain an explicit harness restriction.

### Add a role

1. Add a role contract at `docs/instructions/roles/<role>.md`. Use common primitives and link to
   `repo-common.md`; link to `scientific-integrity.md` only if the role performs scientific work.
   Refer to harness docs for tool-specific actions.
2. Add its role entry to `agent_roles.json`, including its title, document, tier (or `null`), default
   effort, model-check policy, and supported harnesses. Add `skill`, `copilot_agent`, `claude_agent`
   and/or `claude_skill` metadata only for entry points this role needs.
3. If it introduces a new tier or model assignment, add the per-harness model mapping in the registry.
   Never assume a model ID exists on a harness without checking that harness's available IDs.
4. Run `python3 scripts/sync_agent_shims.py`, inspect the generated entry points, and update any
   directly related harness instructions and tests.

### Add a harness

1. Add `docs/instructions/harness/<harness>.md` (and, once it outgrows about `6 KB`, a `member_doc` for the
   roles marked `swarm_member`) and map every applicable role primitive to that
   harness's actual tools. State clearly which primitives are unsupported and what the role should do
   instead.
2. Add the harness and its tier model IDs to `agent_roles.json`; assign roles only to harnesses that
   support their contract. Update the roles overview and generator tests as needed.
3. Regenerate the shims and verify the resulting frontmatter, links, harness guards, and model
   preferences against the target runtime's documented schema.

### Add or change a skill / custom agent

Prefer a canonical role document plus a thin generated entry point over duplicating instructions in
vendor formats. Put supported entry-point metadata in `agent_roles.json`, then run
`python3 scripts/sync_agent_shims.py`. A hand-written, non-role skill (such as the
instruction-authoring skill) must be clearly scoped and must not carry the generator's marker.

Harnesses with `shared_skills: true` consume `.agents/skills/`. [Claude Code](harness/claude.md)
uses separate `arkhe-claude-*` names because editors may discover both locations. Configure its
native `tools` per agent; `Agent` expands to the other registered Claude agents for main-session
dispatch. Use `inline` for the coordinator skill and `fork` for a manual skill that sends a brief to
its role's named agent. The generated Claude authoring skill mirrors the hand-written
[source](../../.agents/skills/arkhe-instructions/SKILL.md); update that source, not the mirror.
The registry's Claude `watchdog_hooks` become frontmatter hooks on every agent and on the inline
skill (with `--as`), and its `model_session_profiles` set the EOQ bounds. The hand-written
[project settings](../../.claude/settings.json) add the quota status line. Change watchdog behaviour in
`scripts/claude_watchdog.py`, not in generated frontmatter.

## Validation

Run the focused checks for instruction changes:

```sh
python3 scripts/sync_agent_shims.py
python3 scripts/sync_agent_shims.py --check
python3 scripts/check_agent_instruction_architecture.py
python3 scripts/check_doc_links.py
python3 -m unittest discover -s scripts -p 'test_*.py'
```

For Claude changes, also run `claude plugin validate --strict .claude/agents` and
`claude plugin validate --strict .claude/skills` with a current Claude Code CLI. These check
component files, not live delegation or frontmatter hooks; `python3 -m unittest
scripts/test_claude_watchdog.py` covers the hook contract. In Claude Code check the five agents in the `@` picker and
the seven skills in `/skills` against the [harness guide](harness/claude.md#entry-points).

Also run Markdown lint and size-budget checks for the edited files. The pre-commit hook checks staged
size budgets, generated-shim freshness, and the portable-instruction model-name rule. Resolve any
`*_FAIL` result; do not bypass the hook.
