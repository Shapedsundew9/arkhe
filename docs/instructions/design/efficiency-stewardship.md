# Efficiency Stewardship: Separating Observation from Change

> **Status:** Proposed, 2026-12-20; user decisions recorded in §11. This is design rationale, not an
> instruction set. It proposes a new role, the [Efficiency Steward](../roles/efficiency-steward.md)
> (draft, not yet registered), and a narrower [swarm audit](../roles/swarm-audit.md). Nothing here takes
> effect until migration E2 (§9) lands.

## 1. Problem

The [swarm-audit architecture](swarm-audit-architecture.md) defines a control loop: run → analyzer →
priced finding → remedy in the lowest layer that can hold it → replay → cheaper run. The loop is
sound. What it lacks is an owner, a memory and a gate:

- **No owner.** The design documents are "never on an agent's default read list". No role is
  responsible for keeping the [token-efficiency strategy](token-efficiency-strategy.md), the
  registry, the catalog, the contracts and the enforcement consistent with each other across
  harnesses.
- **No memory.** The forensic artifact stays uncommitted in the auditor's scratch directory
  (architecture §6.6). Ledgers let numbers be recomputed, but nothing records what was *decided*
  about a finding, or why a remedy was rejected. Each audit rediscovers, and each agent re-decides.
- **No gate.** The auditor's Stage 4 implements its own remedies. The session that changes the system
  is the one whose context holds one run's evidence and little else: not the other harness, not
  prior audits, not the strategy's derivations. Its incentive is to close *this* audit's findings.

The history shows the result. Audit `71d8078e` produced about ten Claude Code hooks and contract
rules (`7fdfc9d`, `4c923d8`) with no Antigravity counterpart considered; `64d7efe` then had to
"correct harness normalisation introduced issues". Architecture §3 records the divergence that
accumulated before A1–A3 (`MODEL_DRIFT` `P0` vs `P1`, two cache-miss definitions).

## 2. Decision

Split the loop along **observe vs. decide**, not along *audit vs. strategy*.

| Role | Job | Changes |
| :--- | :--- | :--- |
| [Swarm Auditor](../roles/swarm-audit.md) | Measure one run; report priced findings and candidate remedies | Nothing outside the analyzer's fast path (§6) |
| [Efficiency Steward](../roles/efficiency-steward.md) | Decide, across runs and harnesses, what the system should become | Theory, parameters, catalog semantics, contracts, enforcement |

**Above the roles, not among them.** The steward is not part of the swarm's decision chain
(Coordinator → Senior Scientist → Chief Scientist). It maintains the system those roles run in: their
efficiency rules, the registry they are sized from, and the watchdogs that enforce them. It answers to
the User directly. It has no scientific authority: Charter, scientific parameters, gates and holdouts
stay with the Chief Scientist and the User.

**One steward, not two.** The token-efficiency strategy and the audit architecture are two layers of
one loop (theory and parameters vs. measurement). Separate maintainers would create a new seam: the
strategy gains a term and nobody teaches the analyzer to price it, or a rule is added that no part of
the strategy explains. Analyzer *code* changes (adapters, metrics, the remaining architecture
migration) are still ordinary engineering; the steward plans them and may delegate them.

## 3. The loop with a steward

```mermaid
flowchart LR
    Run["Swarm run (any harness)"] --> Audit["Swarm audit: measure one run"]
    Audit -->|"observations"| Register["Efficiency register (durable)"]
    Audit -->|"fast path only"| Analyzer["Analyzer / adapter fix + replay"]
    Register --> Steward["Efficiency steward: decide across runs and harnesses"]
    Steward -->|"approved change set"| Layers["Strategy / registry / catalog / contracts / enforcement"]
    Steward -->|"decision + rationale"| Register
    Layers --> Run
```

The auditor writes **observations**; only the steward (with user approval) writes **decisions**.

## 4. The findings packet (auditor → register)

Each Stage 3 audit appends one observation per finding to the register. An observation is the
catalog finding record (architecture §6.2) plus what the steward needs to judge it in context:

| Field | Meaning |
| :--- | :--- |
| `run`, `harness`, `date`, `analyzer_version`, `registry_hash` | Provenance; which pricing produced it |
| `code`, `sev`, `waste_wtok`, `waste_secs`, `evidence.ref` | From the finding record |
| `measurable_on` | Harnesses whose adapter can raise this code (from catalog `requires` and §7 capabilities) |
| `kind` | The auditor's *proposed* triage kind (§5); the steward may reclassify |
| `candidate_remedy` | Optional, `<= 300` chars, marked as a suggestion; names the layer it would touch |

Observations hold no prose analysis beyond that. The forensic artifact remains the human-readable
report and stays in scratch.

## 5. Triage kinds

Every finding is classified by what it says about the system, using the audit's three jobs
(architecture §1):

| Kind | Meaning | Typical layer | Evidence before change |
| :--- | :--- | :--- | :--- |
| `integrity` | A verdict was lost or a guard bypassed | Enforcement, contracts | One occurrence (`P0`) |
| `adherence` | Contract or enforcement existed and wasn't followed or didn't fire | Enforcement (mechanize), then contracts | Recurs in `>= 2` audits, or priced `>= F` once |
| `input` | A strategy input ($X$, $\Delta$, $O$, $k_w$, $g$, quota rate, runtime tail) is mis-measured | Registry | `>= 3` isolated runs per cell (architecture §9) |
| `assumption` | Evidence contradicts a modelling assumption (cache shape, price step, effort cost) | Strategy, then registry | `>= 3` runs, or one direct falsifying measurement with a reproducible command |
| `unpriced` | Waste the strategy has no term for | Strategy term + catalog code + analyzer rule | Recurs in `>= 2` audits |
| `tooling` | An analyzer or watchdog misread real data (false positive/negative) | Analyzer, watchdog | One occurrence with replay proof (fast path, §6) |

The thresholds are the repository's existing ones: `P0` from the catalog severity rule, `>= F` from
the cost severity rule, `>= 2` audits from `UNMECHANIZED_RECURRENCE`, `>= 3` runs from calibration.
A finding below its threshold stays `open`; it is not dropped. A finding that cannot be expressed as
one of these kinds signals a gap in the strategy and is itself recorded as `unpriced`.

## 6. Fast path vs. steward path

The steward must not become a bottleneck for plain bugs. The auditor (or any agent) may change, with
replay evidence and without a steward run:

- an L0 adapter and its fixtures, when a harness's transcript format changed;
- a rule that produced a false positive or negative on real data, when `--all` replay shows the fix
  and no new findings elsewhere;
- analyzer rendering and CLI ergonomics.

Everything else goes through the steward: registry numbers, strategy text, catalog semantics
(codes, classes, severity rules, live-detector mapping), role contracts, harness documents' efficiency
rules, watchdog or hook behaviour, and any change that treats one harness differently for a concept
both harnesses have. Fast-path fixes are still recorded in the register as `tooling` / `mechanized`.

## 7. The efficiency register

Home: `docs/instructions/efficiency_register.json`, beside the role registry whose parameters it
justifies. Like `agent_roles.json` it is data, never on an agent's default read list; agents reach it
through its CLI. It stays out of `docs/evidence/` and out of `decision_records.md` so operational
telemetry does not mix with scientific evidence (the same reasoning as architecture §13.1).

```json
{"schema": 1, "entries": [{
  "id": "ER-0007", "code": "CACHE_MISS", "kind": "adherence",
  "observations": [{"run": "claude:71d8078e", "date": "2026-12-18", "sev": "P1", "waste_wtok": 168000}],
  "measurable_on": ["antigravity", "claude"], "seen_on": ["claude"],
  "status": "accepted",
  "decision": {"date": "2026-12-21", "by": "user", "rationale": "≤ 300 chars",
               "layers": ["enforcement"], "harnesses": ["antigravity", "claude"], "commits": ["…"]},
  "reopen_if": "recurs after the remedy's commit"}]}
```

`status` is one of `open`, `accepted`, `rejected`, `deferred`, `mechanized`, `superseded`. A
`rejected` or `deferred` entry must say `reopen_if`. An observation matching an entry that is
`mechanized` or `accepted` with a landed commit reopens it automatically: that is the loop failure
architecture §2 names. Entries are edited only through a small CLI (`scripts/efficiency_register.py`:
`observe`, `list`, `decide`, `check`), never by hand, so the auditor cannot accidentally write a
decision and the steward cannot lose provenance.

## 8. Cadence and context

- **Triggers:** after each milestone's audit; when the register holds an `open` entry past its
  evidence threshold; immediately for any `integrity` observation; or on user request.
- **Fresh session, never the auditor's.** Running the steward in the audit session rebuilds the
  problem this note solves.
- **Model.** The steward runs inline on the invoking session's model (`tier: null`, like the
  auditor), so it is usable on any harness without a dispatch.
- **Approval.** Every change set waits for user approval, with one exception: an `input`
  recalibration that meets the `>= 3`-isolated-run rule, with its `agent_roles.py bounds` before/after
  and the strategy §5 tables updated in the same change, lands without approval and is reported.
- **Theory first.** The steward reads the strategy, architecture, registry bounds, catalog and
  register *before* the new observations, so it judges findings against the system rather than
  fitting the system to findings.
- **The steward obeys the strategy** (architecture principle 8): a lean warmup from bounded
  sources, CLI output instead of transcripts, and delegation of large implementation work.

## 9. Migration

| Phase | Change | Exit evidence |
| :--- | :--- | :--- |
| **E0** | This note and the draft [role contract](../roles/efficiency-steward.md) reviewed | User approval |
| **E1** | `docs/instructions/efficiency_register.json` + `scripts/efficiency_register.py` with unit tests; `swarm_audit.py --observe` emits a run's observations | Tests green; round-trip on a retained ledger |
| **E2** | Register the role in `agent_roles.json` (`tier: null`, Antigravity and Claude Code) and regenerate shims; narrow [swarm-audit.md](../roles/swarm-audit.md) Stage 3–4 (§10); list the steward above the role table, and add it to architecture §2 and §11 and strategy §6 | `sync_agent_shims.py --check`, architecture check, doc links |
| **E3** | First steward run: seed the register from history (commits tagged `(audit …)`, `--all` replay of retained ledgers) and review past single-harness remedies for parity | Register populated; parity decisions recorded |

## 10. Changes this implies elsewhere (after approval)

- **[swarm-audit.md](../roles/swarm-audit.md):** Stage 3 adds "append observations to the register".
  Stage 4 is limited to the §6 fast path; remediation plans become candidate remedies for the
  steward. The pre-next-milestone *structural* refactoring plan (Rust modules, dead code, docs) stays
  with the audit: it is milestone planning, not efficiency-system design.
- **[swarm-audit-architecture.md](swarm-audit-architecture.md):** §2 gains a **Decision** row owned
  by the steward; §6.6 points the calibration proposal at the steward; §11 adds the register.
- **[token-efficiency-strategy.md](token-efficiency-strategy.md):** §6 names the steward as the owner
  of changes to this document.
- **[Roles README](../roles/README.md):** the steward is listed as a system-level role above the
  swarm table, answering to the User, not as a row in the Level 1/Level 2 chain.
- **Registry and harness entry points:** one new role on Antigravity and Claude Code, `tier: null`.

## 11. Decisions (User, 2026-12-20)

1. **Model:** the invoking session's model (`tier: null`).
2. **Register location:** `docs/instructions/efficiency_register.json`.
3. **Approval:** user approval per change set, except `input` recalibrations meeting the
   `>= 3`-isolated-run rule, which land without approval and are reported (§8).
4. **Position:** the steward sits above the repository's roles and answers to the User. It owns
   operational parameters and every role's efficiency rules; scientific parameters, gates and
   holdouts stay with the Chief Scientist and the User (§2).
