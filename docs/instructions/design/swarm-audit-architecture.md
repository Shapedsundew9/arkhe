# Swarm Audit Architecture: Layering, Contracts and the Efficiency Feedback Loop

> **Status:** Proposed, 2026-12-20. This is design rationale, not an instruction set. No agent reads it
> by default. The [swarm-audit role contract](../roles/swarm-audit.md) and the harness documents'
> **Swarm audit** sections are what an auditor follows. This document explains how they and the
> analyzers fit together, and it sets the rules for changing them.

## 1. Why this document exists

The [token-efficiency strategy](token-efficiency-strategy.md) is a cost model: weighted tokens, the
Session EOQ law, the finite-horizon finish rule and the cache gates. Its numbers are
**predictions**. They come from inputs ($X$, $\Delta$, $O$, $k_w$, cache behaviour, quota burn)
measured on one harness at one time. Some of those inputs are borrowed: §5.3 sizes the Claude Code
profiles with Gemini's $\Delta$ and output "until Claude ledgers replace them".

Agents don't apply the strategy through the swarm audit. They apply it through the registry, the
role contracts and the live watchdogs. The audit is the **feedback path**. It has three jobs:

1. **Adherence.** Did agents and enforcement do what the contracts say?
2. **Model validity.** Do the strategy's inputs and assumptions still hold? Where they don't,
   produce the numbers that replace them.
3. **Discovery.** Find waste the model doesn't price yet. Then mechanize it into a live detector or
   a registry parameter, and don't leave it as prose.

Neither the role contract nor the harness documents state this loop. So each harness's analyzer
has grown toward whatever its last audit found, and the two have drifted apart (§3). This document
defines the loop, the layers that carry it, and the contracts between those layers, so that a
second harness's audit matches the first and doesn't become a re-implementation.

## 2. The control loop

| Layer | Artifact | Owns | Changes when |
| :--- | :--- | :--- | :--- |
| **Theory** | [token-efficiency-strategy.md](token-efficiency-strategy.md) | Cost model, sizing laws, gate derivations | A finding shows a mechanism the model doesn't price |
| **Parameters** | [agent_roles.json](../agent_roles.json) | Token weights, EOQ inputs, TTLs, gates, quota priors | Calibration produces better inputs |
| **Contracts** | [role documents](../roles/README.md) | Behaviour in harness-neutral primitives | A finding shows a behaviour rule is missing or wrong |
| **Enforcement** | `swarm_watchdog.py` (sidecar), `claude_watchdog.py` (hooks) | Live `W*` detection, denial and steering | A recurring finding can be caught while the run is live |
| **Measurement** | swarm-audit analyzers + this design | Post-hoc evidence, pricing, calibration records | A finding needs a number the analyzer can't yet produce |
| **Decision** | [Efficiency Steward](../roles/efficiency-steward.md) + [efficiency register](../efficiency_register.json) | Cross-run triage, harness parity, parameter/contract/enforcement change decisions | Audit observations cross evidence thresholds, or on user request |

A healthy cycle runs: run → analyzer → finding priced in `wtok` → remedy lands in the lowest layer
that can hold it (the leverage order in the role contract) → replay shows the remedy catches the
real case with no false positives → the next run is cheaper. A finding that reappears in a later
audit with no change in any layer is a failure of the loop, and it doesn't count as a new finding.

## 3. Current state: two analyzers, one contract

The role contract is harness-neutral. The analyzers are not, and they disagree in ways a reader
of either report can't see:

| Concern | Antigravity (`analyze_swarm.py`) | Claude Code (`claude_swarm_audit.py`) |
| :--- | :--- | :--- |
| Location | **Resolved (A2):** both adapters live in `scripts/swarm_audit/adapters/`; nothing remains under `.agents/skills/` | **Resolved (A2)** |
| Token weights | **Resolved (A1):** registry `token_weights` through `swarm_audit.common.wtok` | **Resolved (A1):** the same `wtok` |
| Model family | **Resolved (A1):** `agent_roles.model_family`; an unknown model is `unknown` | **Resolved (A1):** the same function |
| Context ceilings | **Resolved (A1):** `agent_roles.session_bounds` `max_ctx` per model | `agent_roles.session_bounds` per model and TTL |
| Finding record | **Resolved (A3):** the §6.2 record under `findings` | **Resolved (A3):** the same record |
| Ranking | **Resolved (A3):** severity, then priced waste | **Resolved (A3):** the same |
| Cache miss | **Resolved (A3):** `CACHE_MISS`, a soft-cache decay at the live watchdog's thresholds, priced | **Resolved (A3):** `CACHE_MISS`, a rewrite after a gap past the TTL, priced the same way |
| `MODEL_DRIFT` | **Resolved (A3):** `P1` (`contract`) | **Resolved (A3):** `P1` |
| Shared helpers | **Resolved (A1):** one copy in `scripts/swarm_audit/common.py` | **Resolved (A1)** |
| Stage 4 replay | `replay_watchdog_history.py` replays the **live watchdog** | `--all` replays **analyzer findings** only; nothing replays hook decisions |
| Calibration output | Quota fit, weekly budget | Warmup $X$ and peak only; no $\Delta$, $O$, $k_w$ or response time $g$ |
| History retention | Brain directory | `cleanupPeriodDays: 120` in project settings (A0); Claude Code's default is 30 |

Only [repo_structure.py](../../../scripts/repo_structure.py) and the registry accessors are
genuinely shared. The live `W*` codes form a common namespace across both watchdogs. The audit's
own codes (`TIMEOUT_KILL`, `COLD_CACHE`, `NO_VERIFIER`, …) do not, and nothing ties an audit
finding to the live detector that should have caught it.

## 4. Principles

These are the contract philosophy. Any change to the audit is checked against them.

1. **One method, thin adapters.** The *what* and *why* (stages, dimensions, deliverables, gates)
   is portable and lives once in the role contract. The *how to read this harness's evidence*
   lives in one adapter per harness. Everything between them (metrics, rules, pricing, rendering,
   replay, calibration) is shared code. A metric that two harnesses compute separately is a bug
   waiting to diverge.
2. **The registry is the only source of numbers.** Weights, EOQ bounds, TTLs, gates, ceilings and
   quota priors come from `agent_roles.json` through `agent_roles.py`. An analyzer literal that
   duplicates a registry value is a defect. Physical differences between harnesses, such as a
   soft-decay cache versus a hard TTL, are registry data (`cache_model`). They are not branches in
   the rule code.
3. **Every finding has a price.** Each rule computes `waste_wtok` and/or `waste_secs` with the
   strategy's own formulas: a cache miss costs $(w_{\text{write}} - w_c) \times$ rewritten; an
   over-ceiling session costs its excess cached drag; a failed attempt costs its whole `wtok`, except
   that a `[checkpoint]` carries its work over and costs at most one restart $F$.
   Severity follows from the finding's class and its price (§6.3), and reports rank by price. A
   finding that can't be priced must say why, because that usually means the strategy is missing
   a term.
4. **Live and post-hoc parity.** Every catalog code names its live detector (a `W*` code), or
   says `post-hoc only` and gives a reason. When a code recurs across two audits with no live
   detector, and occurs in the audited run, the analyzer raises it as `UNMECHANIZED_RECURRENCE`, unless the catalog marks the code
   `self_signal` (the event is already its own live signal). This makes "mechanize the mechanical"
   something a check can verify.
5. **Capability gaps are explicit.** An adapter declares what its harness can evidence (§7). A rule
   declares what it needs. When a capability is missing, the report says `not measurable on <harness>`
   and doesn't print a zero. A silent zero is a defect, because it reads as a pass.
6. **Measure, then reason.** The auditing model reads analyzer output and bounded timelines only.
   When it needs a number the analyzer doesn't produce, extending the analyzer is part of the
   deliverable. It never derives the number by reading transcripts. Numbers in an audit artifact
   are reproducible from a command.
7. **Recompute, don't remember.** Deltas against a prior audit come from re-running the current
   analyzer on the prior run's preserved ledger (§6.1). Old reports aren't compared directly,
   because thresholds and pricing will have changed since. Analyzers are deterministic, so the
   same input gives the same output.
8. **The audit obeys the strategy.** The auditor is an agent session too. It runs fresh, inline,
   on bounded inputs (§8). Its Stage 1 output is sized to fit a lean warmup.

## 5. Layering

```text
            roles/swarm-audit.md            portable method: stages, dimensions, deliverables
                     │  (LLM workflow; reads only L4 output)
 ┌───────────────────┴────────────────────────────────────────────────────────────┐
 │ L4 Outputs     report.md · --json · --timeline · --all replay · calibration rec │
 │ L3 Rules       finding catalog (data) + rule functions → priced Findings        │
 │ L2 Metrics     wtok, X, Δ, O, g, EOQ checks, cache-miss model, idle split, …    │
 │ L1 Ledger      normalized, versioned Run Ledger (harness-neutral)               │
 ├──────────────────────────┬──────────────────────────┬──────────────────────────┤
 │ L0 Antigravity adapter   │ L0 Claude Code adapter   │ L0 <next harness>        │
 │ members/board/messages,  │ session + subagent jsonl,│                          │
 │ transcripts, CHECKPOINT  │ meta, hook attachments,  │                          │
 │                          │ quota_history.jsonl      │                          │
 └──────────────────────────┴──────────────────────────┴──────────────────────────┘
   side input to L2/L3: repo_structure.py (repo scan) · agent_roles.py (all numbers)
```

| Layer | Knows about harness? | Knows about registry? | Knows about Arkhe roles? |
| :--- | :--- | :--- | :--- |
| L0 adapter | Yes, and nothing else does | Only to map agent names to roles | Names only |
| L1 ledger | No (schema carries `harness` as data) | No | Role keys only |
| L2 metrics | No | Yes: weights, bounds, cache model | No |
| L3 rules | Only through capability flags | Yes: thresholds | Yes: contract rules (coordinator never reads `src/`, verifier after merge, …) |
| L4 outputs | No | Version hash only | No |

**Target layout:** `scripts/swarm_audit/` as one package, with `ledger.py`, `adapters/antigravity.py`,
`adapters/claude.py`, `metrics.py`, `rules.py`, `catalog.json`, `render.py`, `calibrate.py` and a
single CLI `scripts/swarm_audit.py`. The Antigravity quota parsing (`quota_telemetry.py`) moves
into its adapter. Nothing stays under `.agents/skills/`. That tree belongs to generated shims, and
Claude Code can't see it. Each module stays inside the `1,400`-line budget.

## 6. Contracts

### 6.1 Run Ledger (adapter → everything else)

A versioned, JSON-serializable record. It is the only thing L2+ consume.

| Entity | Fields (minimum) |
| :--- | :--- |
| `Run` | `schema`, `harness`, `run_id`, `start`, `end`, `coordinator_agent`, `cache_model`, `source_paths` |
| `Agent` | `agent_id`, `role` (registry key or `null`), `model_family`, `efforts`, `cache_ttl`, `start`, `end`, `parent`, `dispatch_bytes`, `report_tag`, `report_bytes`, `commit`, `subphase`, `attempt`, `carried_over` (another agent built on its commits) |
| `Call` | `agent_id`, `ts`, `model`, `effort`, `in`, `cw`, `cw1h`, `cr`, `out` (one per API message, deduplicated) |
| `ToolEvent` | `agent_id`, `ts`, `end`, `tool`, `kind` (`read`/`edit`/`shell`/`codegraph`/`dispatch`/`other`), `cmd`, `exit`, `error`, `bytes_out`, `writes_guarded` |
| `Signal` | `agent_id`, `ts`, `type` (`alert`/`hook_denial`/`gate_fail`/`refusal`/`compaction`/`quota_warning`/`rate_limit`/`quota_pause`), `code`, `text` (bounded) |
| `Message` | `ts`, `from`, `to`, `tag`, `bytes`, `midbody_mentions` (board posts, dispatch prompts, hand-backs) |
| `QuotaSample` | `ts`, `pool`, `pct_remaining`, `resets_at`, `source` |

The ledger is the unit of **retention**. After an audit, the adapter writes the compact ledger
(`~1%` of transcript size) to a durable local directory outside the repo
(`$ARKHE_AUDIT_LEDGER_DIR`, default `~/.arkhe/swarm-ledgers/<harness>/<run_id>.json.gz`). Replay
and recompute work from ledgers, so a harness that deletes its transcripts (Claude Code, after
`cleanupPeriodDays`, `120` here) doesn't erase the history that Stage 4 depends on. Ledgers hold token counts, commands and bounded text, never full
tool output.

### 6.2 Finding record (rules → outputs)

```json
{"code": "CACHE_MISS", "sev": "P1", "class": "runtime-trap", "dimension": 4,
 "agent_id": "a3f…", "role": "verifier", "harness": "claude",
 "evidence": {"ts": "…", "ref": "call 41 | board #212 | tool_use toolu_…"},
 "text": "≤ 200 chars", "waste_wtok": 168000, "waste_secs": 0,
 "live_detector": "W9_CACHE_MISS", "remedy": "catalog remedy key"}
```

`evidence.ref` is how the auditing model cites a finding, and how `--timeline` jumps to it.

### 6.3 Finding catalog (one data file)

`catalog.json` defines every audit code once:

| Field | Meaning |
| :--- | :--- |
| `code` | Stable name. Harness-specific spellings of one concept merge: `COLD_CACHE` + `W9_CACHE_MISS` → `CACHE_MISS`. |
| `class` | One of the role contract's five root-cause classes. |
| `dimension` | Which of the eight audit dimensions it evidences. |
| `severity_rule` | `integrity` → `P0`; `contract` → `P1`; `cost` → `P1` if `waste_wtok >= F` of the agent's profile (`fixed_cost_wtok` from `agent_roles.py bounds`), else `P2`; `hygiene` → `P2`. |
| `requires` | Capability flags (§7). |
| `live_detector` | A `W*` code, or `post-hoc only: <reason>`. |
| `self_signal` | Optional. `true` when the event is its own live signal, so its recurrence is not reported as unmechanized. |
| `remedy` | One line. Harness documents render or link these and don't restate them. |

`COMPACTION` skips planned restarts: a person's `/compact`, and a coordinator's compaction below its ceiling on a
harness whose registry sets `coordinator_compact_window`.

`BASH_EDIT_BYPASS` counts a shell write to a file in the watchdog's `GUARDED_FILES`, or to a guarded
path by a command that names such a file or a holdout pattern. Other source edits from the shell are
not bypasses.

`P0` is reserved for a lost verdict or a compromised integrity guard. Examples: a guarded file
rewritten around the hooks (`BASH_EDIT_BYPASS`), a merge with no verifier after it (`NO_VERIFIER`),
and a gate killed by its own timeout (`TIMEOUT_KILL` past the hang guard). On this rule,
`MODEL_DRIFT` is a `contract` breach (`P1`) on both harnesses. Its cost appears as a quota-points
delta, not as a severity bump.

Pricing against $F$ works because one restart is the natural unit of waste in the strategy. A
finding that costs more than a fresh session would have cost is worth a remedy. One that costs
less is hygiene.

A register entry that is `mechanized`, or `accepted` with commits, reopens when its code recurs in a run
that started after the newest of those commits. Without a run start time, or with no resolvable
commit list, the run must be dated after the decision. Observing a run again adds nothing but
repeats this check, unless the entry was decided since that run was first observed (`started`,
`observed_at` and `decided_at` are optional register fields).

### 6.4 Adapter capability declaration

Each adapter exports `CAPABILITIES: set[str]` and `CACHE_MODEL` (taken from the registry). Rules
whose `requires` is not a subset are reported as `not measurable`.

### 6.5 CLI (identical verbs on every harness)

```bash
python3 scripts/swarm_audit.py [--harness auto|antigravity|claude] --list
python3 scripts/swarm_audit.py --run <id-prefix|latest> --repo /workspaces/arkhe     # Stage 1 report
python3 scripts/swarm_audit.py --run <id> --timeline <agent|coordinator|board>      # bounded step view
python3 scripts/swarm_audit.py --run <id> --json                                    # full ledger + findings
python3 scripts/swarm_audit.py --all [--since <date>]                                # replay: findings per run
python3 scripts/swarm_audit.py --calibrate [--since <date>]                          # §9 calibration records
```

Harness-only extras, such as Antigravity's `--weekly-since`, live behind the same CLI and are
listed in that harness's document.

### 6.6 Audit outputs

- **Forensic artifact:** this stays uncommitted, in the auditing session's scratch directory. Its
  header records `analyzer_version`, `ledger_schema` and `registry_hash`, so a reader knows which
  pricing produced it.
- **Refactoring plan:** `docs/pre_<next>_refactoring_plan.md`, committed, as the role contract
  specifies.
- **Calibration proposal:** a registry diff together with the `--calibrate` table that justifies
  it (§9). `--calibrate` records each cell as a `kind: "input"` observation in the efficiency
  register and never edits the registry directly; applying it is the
  [Efficiency Steward](../roles/efficiency-steward.md)'s job (landing without user approval only for
  `>= 3` isolated runs per cell).

## 7. Harness capability matrix

| Capability | Antigravity | Claude Code | Dimensions it feeds |
| :--- | :--- | :--- | :--- |
| Per-call token split incl. cache writes by TTL | N/A (implicit cache: uncached, cached, output) | Yes | 4 |
| Compaction events and pre-tokens | Yes (`CHECKPOINT`) | Yes (`compact_boundary`) | 4 |
| Message bus (board, `@mentions`, no-op wakeups) | Yes | No (dispatch prompts and hand-backs only) | 3 |
| Sidecar watchdog cost | Yes (`@monitor`) | N/A (hooks; latency not logged) | 2 |
| Hook denials and steering text | N/A | Yes | 2, 8 |
| Shell writes to guarded paths | Not detected | Yes (`BASH_EDIT_BYPASS`) | 6, 8 |
| Live quota readings | Yes (`[quota]`, `models` samples, `429`) | Status line only; blind while waiting on subagents | 1 |
| Per-agent cache TTL | N/A (soft decay) | Yes (first cache write) | 4 |
| Response generation time $g$ | Derivable | Derivable | 4 (hard-TTL gate) |
| Transcripts kept long term | Yes | `120` days (`cleanupPeriodDays`); longer only through retained ledgers | Stage 4 |

The matrix explains why the two reports can't look identical. The design aims for identical
semantics where a capability exists, and an explicit gap where it doesn't.

## 8. The LLM workflow over the layers

The role contract's stages map onto layers as follows. The token budget for each stage follows
the strategy.

| Stage | Reads | Writes | Budget |
| :--- | :--- | :--- | :--- |
| 1 Telemetry | L4 report (`<= 20 KB` target), `--list` | nothing | Auditor warmup $X \le 60\text{K}$: repo-common, role contract, harness section, report |
| 2 Deep-dive | `--timeline` slices for the top findings only; cited role/harness sections | notes in scratch | `<= 5` timeline calls; no raw transcript reads |
| 3 Deliverables | catalog remedies, `agent_roles.py bounds`, prior run via recompute | forensic artifact, plan | Stops for user approval before production edits |
| 4 Implement and replay | `--all` before/after, unit fixtures | code, registry, docs | Replay diff is the evidence; no claims without it |

The auditor runs inline in a fresh session on the invoking model, with no watchdog hooks. It is
never part of the run being audited. On Antigravity it is the `/arkhe-swarm-audit` workflow; on
Claude Code, `/arkhe-claude-swarm-audit`. Both are thin generated shims onto the same contract.

## 9. Calibration: closing the strategy loop

`--calibrate` aggregates ledgers per `(harness, role, model_family, cache_ttl)` and emits the
strategy's inputs as medians with IQR and the sample count. Claude cells also split by model version
and effort, which are never mixed, and their observation codes carry both:

| Input | Ledger derivation |
| :--- | :--- |
| Warmup $X$ | Context at first edit (workers) or first dispatch (coordinator) |
| $k_w$ | Calls before that point |
| $\Delta$ | Median per-call context growth over productive turns, with compactions and cache rewrites excluded |
| $O$ | Median output per productive call, and the warmup and hand-off output |
| $F$ | Recomputed from the above with the strategy's §2.1 formula |
| $g$ | Response generation time (call `ts` to first tool start); this feeds the hard-TTL gate margin |
| Tool runtime tail | Slowest-of-three per normalized command; this feeds the Red-tier list |
| Quota rate | Points per `Mwtok` against quota samples (supersedes the separate fits) |

A proposal is emitted only with `>= 3` isolated runs per cell, matching the watchdog's `calibrate`
rule, and on Claude only from a cell of the current model version at a model and effort the role
registers. The output is a registry diff plus the `agent_roles.py bounds` before and after. After it
lands, the strategy's §5 tables must match `agent_roles.py bounds`. A follow-up check
(`check_strategy_tables.py`) should fail when they drift, so the theory document can't go stale
silently.

## 10. Replay and verification

- **Analyzer replay:** `--all` on every retained ledger, for both harnesses, before and after a
  rule change. The diff of finding counts by code is the evidence that the change caught the
  audited case and created no new false positives.
- **Watchdog replay:** `replay_watchdog_history.py` already replays the Antigravity sidecar.
  Claude Code needs an equivalent that feeds historical `ToolEvent`s through the `PreToolUse` and
  `PostToolUse` hook logic and diffs the decisions. Without it, a hook change has unit tests but
  no historical proof.
- **Fixtures:** each adapter keeps small, redacted, synthetic transcript fixtures that cover every
  catalog code it can raise. Shared L2/L3 tests run on ledger fixtures, so they don't depend on
  any harness.
- **Parity test:** a synthetic scenario (a worker cache miss after a long command, a merge without
  a verifier, a full suite run in a worker) is built as a ledger for each harness. Both must
  produce the same codes and the same prices, within the cache-model difference.

## 11. Where each kind of statement lives

| Statement | Home | Not in |
| :--- | :--- | :--- |
| Why the audit exists; layering; contracts | This document | Role contract |
| Stages, dimensions, deliverables, approval gate | [roles/swarm-audit.md](../roles/swarm-audit.md) | Harness documents |
| Commands, evidence sources, runtime traps, capability gaps | Harness document **Swarm audit** section | Role contract |
| Finding semantics, severity, remedy, live detector | `catalog.json` | Prose tables in harness documents |
| Every number | [agent_roles.json](../agent_roles.json) | Analyzer literals, role contracts |
| Cost model and derivations | [token-efficiency-strategy.md](token-efficiency-strategy.md) | Role contract (link only) |
| Cross-audit observations, decisions, rationale | [efficiency_register.json](../efficiency_register.json) | Uncommitted audit artifacts, `docs/evidence/`, `decision_records.md` |

## 12. Migration

Commit-bounded phases. Each one ends with both analyzers' tests green and an `--all` replay whose
finding diff is explained.

| Phase | Change | Exit evidence |
| :--- | :--- | :--- |
| **A0** *(done)* | Retention first: [.claude/settings.json](../../../.claude/settings.json) sets `cleanupPeriodDays: 120`, so Claude Code transcripts outlive the 30-day default until A2's ledgers take over. | Setting present. |
| **A1** *(done)* | Extract the shared helpers (full-suite detector, cargo flags, coordinator-read rule) and `wtok` from the registry into `scripts/swarm_audit/`. Antigravity drops its literal weights and local `model_family`. | Replay diff is empty except for documented weight fixes. |
| **A2** *(done)* | Ledger schema and both adapters. The existing analyzers become `adapter → ledger → existing rules`. | Byte-identical reports on fixtures. |
| **A3** *(done)* | `catalog.json`, unified codes and the severity rule, plus priced findings on Antigravity. Harness documents link to catalog remedies. | Parity test passes; the replay diff lists every renamed or re-severitied code. |
| **A4** *(done)* | `--calibrate` for $X$, $k_w$, $\Delta$, $O$, $F$, $g$, runtime tail, and quota rate; emits proposal diff and records `kind: "input"` observations in the register for the steward ([stewardship design §9](efficiency-stewardship.md#9-migration)). | `scripts/swarm_audit/calibrate.py`, tests, and `--calibrate` output over retained ledgers. |
| **A5** *(done)* | Claude Code hook replay (`--hook-replay`), `UNMECHANIZED_RECURRENCE` computed from the register, and `scripts/check_strategy_tables.py` wired into tests and pre-commit. | Hook replay diff on retained Claude ledger, rule test, strategy-table check green. |

A0 bought `120` days of transcript history. A2's retained ledgers are what make history
permanent, so A2 should land before the oldest audited run reaches that age. The first audit after A3 should be the first one
whose two harness reports can be read side by side.

## 13. Open decisions

1. ~~**Ledger location.**~~ Decided 2026-12-20: keep ledgers in a local directory outside the
   repo (`$ARKHE_AUDIT_LEDGER_DIR`, default `~/.arkhe/swarm-ledgers/<harness>/<run_id>.json.gz`) so
   operational telemetry does not mix with scientific evidence in `docs/evidence/`.
2. **Severity rule.** Is "cost above one restart's $F$" the right threshold for `P1`? It is
   derived rather than arbitrary, but on Claude Code it makes worker findings need `~150–210K
   wtok` to reach `P1`.
3. ~~**Claude transcript retention.**~~ Decided 2026-12-20: `cleanupPeriodDays: 120` in
   [.claude/settings.json](../../../.claude/settings.json) (A0).
