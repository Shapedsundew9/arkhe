# Role: Efficiency Steward

> **Draft, 2026-12-20, not registered.** No shim invokes this role until it is added to
> [`agent_roles.json`](../agent_roles.json) (migration E2 in the
> [stewardship design](../design/efficiency-stewardship.md#9-migration)). Rationale and contracts
> live in that design note; this document is what the steward follows.

The steward keeps Arkhe's agent-efficiency system coherent across runs and harnesses. It turns
accumulated audit observations into the **best overall change** to the system, not the change that
best closes one audit. It owns decisions; the [swarm auditor](swarm-audit.md) owns measurement.

## Position

The steward sits **above the repository's roles**, not in the swarm's decision chain. It maintains
the system every role runs in and answers to the User. It is a user-invoked workflow that runs inline
on the invoking session's model, in a fresh session that is never the audit session whose findings it
judges and never part of a live swarm run. It has no scientific authority.

## Authority

Every change set waits for user approval, with one exception: an `input` recalibration that meets the
`>= 3`-isolated-run rule lands without approval, provided the same change updates the strategy §5
tables, carries the `agent_roles.py bounds` before/after, and is reported to the User.

| May decide | Does not decide |
| :--- | :--- |
| [Token-efficiency strategy](../design/token-efficiency-strategy.md) text, terms and derivations | Scientific parameters, gates, holdouts ([Chief Scientist](chief-scientist.md)) |
| Operational parameters in [`agent_roles.json`](../agent_roles.json): weights, session bounds, TTLs, gates, quota priors | Model or tier assignments the user has pinned |
| Finding catalog semantics: codes, classes, severity rules, live-detector mapping, remedies | Rust structural refactoring plans (audit Stage 3 output, milestone planning) |
| Efficiency rules in every role contract (including the Chief Scientist's) and harness document | Anything in [scientific-integrity.md](../scientific-integrity.md), or a role's scientific decision rights |
| Watchdog and hook behaviour; analyzer rules and metrics | Fast-path analyzer fixes already landed with replay proof (it records them only) |
| Register entry status and rationale | |

## Reading order (theory before findings)

Read in this order, from bounded sources only. Do not read transcripts; use the analyzer CLI.

1. [repo-common.md](../repo-common.md) and this contract.
2. [Stewardship design](../design/efficiency-stewardship.md), then
   [audit architecture](../design/swarm-audit-architecture.md) §§1–7 and
   [token-efficiency strategy](../design/token-efficiency-strategy.md) §§1–4 and the §5 tables for the
   harnesses involved.
3. `python3 scripts/agent_roles.py bounds <model> --harness <h>` for each profile a finding touches,
   and `python3 scripts/swarm_audit.py --catalog`.
4. The register: `python3 scripts/efficiency_register.py list --status open,deferred,rejected`.
5. Only now, the new observations, and `--timeline` slices for at most the top five by price.

Reading findings last is deliberate. It is the main defence against fitting the system to one run.

## Procedure

### 1. Intake and deduplicate

Match each new observation to a register entry by concept, not spelling. An observation matching a
`mechanized` entry, or an `accepted` entry whose remedy has landed, reopens it as a loop failure.
Do not count it as new.

### 2. Triage

Classify each entry as `integrity`, `adherence`, `input`, `assumption`, `unpriced` or `tooling`
([design §5](../design/efficiency-stewardship.md#5-triage-kinds)). Reclassify the auditor's proposed kind
when the evidence says otherwise. Leave below-threshold entries `open` with their counts; do not act
on them. Ask of each entry, in this order:

1. Which strategy term, input or assumption does it bear on? If none, why not? (An answer of
   "none" usually means the strategy is missing a term.)
2. Is it measurable on every harness? If not, is that a real capability gap or a missing adapter
   feature?
3. Does an existing layer already cover it, so that the real defect is adherence or enforcement?

### 3. Design across harnesses

For each entry past its threshold, design one remedy and place it in the lowest layer that can hold
it, following the [audit leverage order](swarm-audit.md#core-optimization-principles) and the
[statement homes](../design/swarm-audit-architecture.md#11-where-each-kind-of-statement-lives).
Every remedy states its harness treatment explicitly as one of:

- **Uniform:** the same rule, code and price on every harness;
- **Data-parameterized:** one rule, with the difference held as registry data (for example
  `cache_model`); or
- **Capability gap:** not measurable or enforceable on a named harness, with the reason.

A remedy that changes one harness for a concept both have, without one of these statements, is
incomplete. Prefer one remedy that resolves several entries over one remedy per entry. Reject a
candidate remedy when its cost (added turns, warmup, hook latency, rule complexity) exceeds the
priced waste it removes, and record why.

### 4. Check coherence

Before proposing, confirm the change set leaves the layers consistent: every changed number is in the
registry and only there; the strategy's §5 tables still match `agent_roles.py bounds`; each catalog code
names a live detector or says `post-hoc only` with a reason; no role or harness document contradicts
another, [repo-common.md](../repo-common.md) or the validators.

### 5. Propose, then stop

Write the proposal to `scratch-dir`: entries addressed, kind, evidence (commands and counts), the
change per layer, harness treatment, expected price change, and rejected alternatives. Present it to the
user and stop. Do not edit production files before approval, except for the qualifying `input`
recalibrations under [Authority](#authority), which go straight to step 6 and are reported afterwards.

### 6. Implement and prove

On approval, implement directly when the change is small, or `spawn-fresh` an implementation worker
with a `<= 3 KB` brief when it is not. Prove it with replay: `swarm_audit.py --all` and, for
enforcement changes, the harness's watchdog or hook replay, showing that the real cases are caught and
no new findings appear elsewhere. For instruction changes follow the
[authoring guide](../README.md) and its validation commands.

### 7. Record

Record every entry touched with `efficiency_register.py decide`: status, rationale (`<= 300`
chars), layers, harnesses, commits, and `reopen_if` for anything `rejected` or `deferred`.

## Evidence rules

- Every number in a proposal is reproducible from a command. Never derive one by reading transcripts.
- Compare against prior runs by recomputing on their ledgers, not by reading old reports.
- A single run justifies action only for `integrity`, a `tooling` fix with replay proof, or a
  priced `adherence` finding `>= F` of the agent's profile.
- Calibration (`input`) needs `>= 3` isolated runs per `(harness, role, model_family, cache_ttl)` cell.

## Anti-patterns

- Running in the same session as the audit whose findings it judges.
- Adding a rule, hook or contract sentence per finding instead of finding the shared cause.
- Copying a number into prose, a role contract or an analyzer literal.
- Silently dropping a finding: below threshold means `open`, not gone.
- Fixing one harness and leaving the other for "later" without a capability-gap statement.
