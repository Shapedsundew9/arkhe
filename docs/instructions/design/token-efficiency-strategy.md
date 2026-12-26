# Arkhe Token & Session Efficiency Strategy

This design document provides the mathematical foundation and empirical calibration behind Arkhe's
agent session sizing, cache-timeout isolation, and per-model cost budgets across
[`agent_roles.json`](../agent_roles.json), [`antigravity.md`](../harness/antigravity.md),
[`claude.md`](../harness/claude.md), [`copilot.md`](../harness/copilot.md),
[`scripts/swarm_watchdog.py`](../../../scripts/swarm_watchdog.py), and
[`scripts/claude_watchdog.py`](../../../scripts/claude_watchdog.py). The principles are the same on every
harness; the inputs differ, and the [swarm audit](swarm-audit-architecture.md) is how they are measured and
recalibrated. Claude Code's cache has a hard, per-agent TTL instead of Gemini's soft
decay, so §4.3 and §5.3 restate the gate and the session sizes for it.

## 1. Optimization Objective

Across an $N$-turn agent session, we minimize **total weighted token expenditure (`wtok`) per unit of
productive scientific/engineering work** toward Charter §§0–1 — never uncached reads in isolation:

$$\text{wtok} = w_{\text{write}} \cdot U + w_c \cdot C_{\text{read}} + w_o \cdot O$$

where:

- $U$: uncached input tokens (and cache-write tokens on explicit-cache APIs)
- $C_{\text{read}}$: prompt-cache-read input tokens, with cache price ratio $C = 1 / w_c$
- $O$: output tokens (including hidden reasoning/thinking tokens)
- **Arkhe Antigravity Gemini-4 calibrated weights** ([`scripts/watchdog/config.py`](../../../scripts/watchdog/config.py)):
  $w_{\text{write}} = 1.0$, $w_c = 0.05$ ($C = 20$), $w_o = 3.0$ ($60\times$ cached input).
- **Claude Code weights** (list-price ratios): $w_{\text{write}} = 1.25$ (5-minute cache) or $2.0$
  (1-hour cache), $w_o = 5.0$, and a per-model cache-read weight: $w_c = 0.05$ ($C = 20$) for Sonnet and
  Opus, $w_c = 0.10$ ($C = 10$) for Haiku and any unlisted model (profile `token_weights` over the harness
  default). Every call or agent is priced with its own model's weights. These are list prices: how the
  subscription quota weighs cache reads is not established.
- **Calibrated 5-hour quota pool burn rates** ([`agent_roles.json`](../agent_roles.json)):
  `hydrogen = 4.9`, `neon = 9.7` (`~2.0×`), `carbon = 51.3` (`~10.5×`) quota percentage points per
  `1M` weighted tokens (`Mwtok`).

## 2. Optimal Worker Session Size: The Session EOQ Law

A common first intuition is: *"If an uncached token costs $C$ times a cached token and warmup reads
total $X$ tokens, a worker should not restart until context reaches $C X$."* That intuition solves
the **single-remaining-turn** ($R = 1$) break-even, but overshoots the multi-turn optimum by
`2.5–3.5×` because cached history compounds **quadratically** across turns.

### 2.1 Multi-Turn Closed Form (Economic Order Quantity)

Model a session that:

1. Cold-starts over $k_w$ warmup turns to reach warmup context $X$ (base prompt + tool schemas
   $B \approx 13.5\text{K}$ plus initial brief/code reads), emitting $O_w$ output tokens per warmup
   turn (plus outgoing handoff $O_{\text{handoff}}$). Its **fixed restart cost** in `wtok` is:
   $$F = w_{\text{write}} X + \frac{1}{2}\frac{k_w X}{C} + w_o\big(k_w O_w + O_{\text{handoff}}\big)$$
   Empirically on Arkhe Gemini-4, $F \approx 1.3\text{--}1.6\,X$.
2. Executes $N$ **productive turns** (edits, targeted checks, synthesis), each adding $\Delta$ new
   tokens to context and emitting $O$ output tokens, growing context from $X$ to $S = X + N\Delta$.

Assuming no mid-session cache timeout, the **weighted cost per productive turn** is:

$$J(N) = \underbrace{\frac{F}{N}}_{\text{amortized restart}} + \underbrace{\left(\frac{X}{C} + w_{\text{write}}\Delta + w_o O\right)}_{\text{constant w.r.t. } N} + \underbrace{\frac{\Delta}{2C}\,N}_{\text{quadratic cache drag}}$$

Minimizing $\frac{dJ}{dN} = -\frac{F}{N^2} + \frac{\Delta}{2C} = 0$ yields the **Session EOQ Law**:

$$N^* = \sqrt{\frac{2 C F}{\Delta}}, \qquad W^* = N^*\Delta = \sqrt{2 C F \Delta}, \qquad S^* = X + \sqrt{2 C F \Delta}$$

**Price cliff and hand-over reserve.** Where a long-context price step at $S_{\text{cliff}}$ binds
($X + 1.5\,W^* > S_{\text{cliff}}$), the target also keeps a reserve $R_h$ below it, so the alert at $S^*$
leaves room to hand over before the step:
$$S^* = \min\big(X + W^*, \, S_{\text{cliff}} - R_h\big), \qquad S_{\max} = S_{\text{cliff}}$$
$R_h$ is the profile's `handoff_reserve_ctx` (Haiku: `10K`); without a binding cliff, $S^* = X + W^*$.

Key consequences:

- **Square-root scaling, not linear $C X$:** For a lean `gemini-4-hydrogen-high` worker ($C = 20$,
  $X = 60\text{K} \Rightarrow F \approx 86\text{K}$, $\Delta = 2.8\text{K}$):
  - Naive $C X$ gives $1,200\text{K}$ (`2.6×` worse cost/turn and hits compaction twice).
  - Exact EOQ gives $N^* \approx 35$ turns, $W^* \approx 98\text{K}$, **$S^* \approx 158\text{K}$**.
- **Flat-bottom U-curve:** Because EOQ is flat near its minimum, any restart in
  $[S_{\min}, S_{\max}] = [X + 0.5\,W^*, \, \min(X + 1.5\,W^*, S_{\text{cliff}})]$ stays within
  `~5–8%` of exact minimum cost. Workers should therefore **always align restarts to clean commit
  or sub-phase boundaries** inside this band rather than interrupting mid-edit.
- **Warmup $X$ is the highest-leverage variable:** Across 88 historical Arkhe worker sessions,
  median warmup before the first edit was `121K` (mean `148K`, peaking at `399K` in M5). Cutting
  warmup from `120K → 60K` via brief-anchored CodeGraph slices lowers optimal cost per productive
  turn from **`20.4K` → `14.6K` wtok/turn (`-28%`)** — a larger gain than tuning ceilings alone.

### 2.2 Finite-Horizon Finish Rule (When $R$ Turns Remain)

When a worker is already at context $S$ with an estimated $R$ productive turns remaining to complete
its phase, compare **staying** vs **restarting** into a fresh handoff warmup $X_h$. The quadratic
$\frac{\Delta}{2C} R^2$ and per-turn work terms cancel identically, so restarting is cheaper **iff**:

$$R \cdot \frac{S - X_h}{C} > F \iff S > X_h + \frac{C F}{R}$$

- If $R = 1$, this recovers $S > X_h + C F$ (the $C X$ rule).
- **Operational rule:** Never restart a worker with `<= 10` turns left to commit unless it hits a
  hard ceiling, compaction, or quota pause (e.g., at $C = 20, F = 86\text{K}, R = 5$, restart only
  pays off above `~400K`). Conversely, when `>= 20` turns remain (a new sub-phase or complex
  multi-file block) and $S \ge S^*$, land a clean checkpoint commit and hand off.

## 3. How Writes Affect the Calculation

Three distinct write mechanisms enter the optimization:

1. **Output & thinking token writes ($O_t$, weight $w_o = 3\text{--}8\times$ uncached = $50\text{--}120\times$ cached):**
   - Empirically across Arkhe workers, weighted cost splits **`31.9%` uncached, `46.7%` cached,
     `21.4%` output** (rising to `27–41%` on `carbon-high` and `neon-high`).
   - Higher effort increases warmup & handoff output (`hydrogen-medium`: `444` avg out/call;
     `high`: `1,294`; `xhigh`: `1,876`; `carbon-high`: `2,316`), raising $F$ and shifting $S_{\min}$
     and $S^*$ upward — making frequent micro-restarts on `xhigh`/`carbon` especially costly.
   - Conversely, long context inflates thinking output: empirically, `hydrogen-high` mean output
     rises from `506` (`< 50K`) to `1,587–1,684` (`100–400K`), and `hydrogen-xhigh` from `697` to
     `2,107`. Because $w_o / w_c = 60$, just `17` extra thinking tokens per `1K` of context doubles
     the effective cached-token drag, tightening $S_{\max}$.
2. **Code/file writes (`edit_file`, `write_file`):**
   - Edits do not break append-only prefix caching, but they inflate $\Delta$ and leave stale file
     snapshots in history alongside newer edits/re-reads. Clean commit handoffs garbage-collect
     stale versions and dead debug loops so $X_h \ll S_{\text{old}}$.
3. **Explicit prompt-cache writes ($w_{\text{write}} > 1$):**
   - Implicit caching (Gemini, OpenAI) charges $w_{\text{write}} = 1.0\times$.
   - Explicit caching (Anthropic Claude) charges $w_{\text{write}} = 1.25\times$ (5-min TTL) or
     $2.0\times$ (1-hr TTL). The write term dominates $F$, so $W^*$ grows by up to
     $\sqrt{w_{\text{write}}}$ (`+12%` to `+41%`). Sonnet and Opus share Gemini's $C = 20$; Haiku's
     higher cache-read weight ($w_c = 0.10 \Rightarrow C = 10$) pulls its $W^*$ down by $1/\sqrt{2}$.
   - On Claude Code the TTL is chosen per agent, which makes it a cost decision in its own right
     (§4.3): a 1-hour cache costs $0.75$ more for every token written, and in return no command
     shorter than an hour can evict it.

## 4. Cache-Timeout Economics & the Test-First Long-Command Protocol

### 4.1 Empirical Cache Retention (8 Arkhe Gemini-4 Swarms, $N = 6,708$ gaps)

Antigravity Gemini-4's implicit prefix cache behaves as a **soft LRU/TTL hazard** rather than a hard
300-second cliff (unlike Anthropic's strict 5-minute TTL):

| Inter-Call Gap | Samples | Cache Hit ($\ge 50\%$ retained) | Full Miss ($< 10\%$) | Mean Uncached In |
| :--- | ---: | ---: | ---: | ---: |
| `0–1 min` | 6,135 | `99.8%` | `0.2%` | `5.3K` |
| `1–2 min` | 182 | `98.4%` | `1.6%` | `9.0K` |
| `2–4 min` | 113 | `95.6%` | `4.4%` | `9.4K` |
| `4–5 min` | 47 | `89.4%` | `10.6%` | `9.1K` |
| `5–8 min` | 75 | `80.0%` | `20.0%` | `24.0K` |
| `8–10 min` | 34 | `70.6%` | `29.4%` | `33.1K` |
| `10–15 min` | 34 | `55.9%` | `44.1%` | `59.2K` |
| `> 30 min` | 65 | `40.0%` | `60.0%` | `73.8K` |

Across those 88 worker sessions, **33 active mid-session cache misses** (excluding 5-hour quota
pauses) burned **`5.98M` uncached tokens (`13.5%` of all worker uncached input)** — including single
misses of `455K`, `448K`, `383K`, `358K`, `304K`, and `297K` uncached tokens.

### 4.2 Expected Timeout Penalty & 3-Tier Command Gating

Running a command of wall-clock duration $T$ at context $S$ carries expected timeout penalty
$p(T) \cdot w_{\text{write}} \cdot S$:

- At the end of a fat worker session ($S = 350\text{K}$, $T = 12\text{m} \Rightarrow p \approx 0.44$):
  expected waste `~154K` uncached (worst case `350K` = `7M` cached tokens).
- On **Turn 1 of a fresh session** ($S = B \approx 15\text{K}$, **before** reading source files):
  worst-case miss is `~15K` (**`23×` lower**). If the suite passes, the session ends at `< 25K`
  without reading `src/`. If it fails, the worker reads only the exact failing symbols.

All Arkhe roles therefore enforce a **3-tier Long-Command Context Gate**:

| Tier | Expected Runtime | Context Rule | Required Pattern |
| :--- | :--- | :--- | :--- |
| **Green (Fast)** | `< 2 min` | Any context | Run in-session after edits (`cargo check`, `cargo test --lib`, targeted unit tests) to keep edit blast radius small. |
| **Amber** | `2–5 min` | `<= 150K` context | Allowed in-session while `ctx <= 150K`; above `150K`, stack to clean checkpoint handoff or verifier. |
| **Red (Slow)** | `>= 5 min` *(or observed `>= 180s`)* | **`<= 80K` context** | **Never run in a fat session.** Commit clean code, write `<= 2 KB` handoff with stacked long commands (`verification-only: true` when no edits remain), and run on **Turn 1 of a fresh worker or verifier BEFORE reading files/diffs** — or pre-run deterministically before spawning a fix worker. |

**Batching guardrail:** Only stack **slow** suites (`>= 3–5 min`) to commit boundaries. Always keep
`< 60s` unit/library tests tight inside the edit loop so multi-edit interactions never inflate
debugging turns.

This 3-tier gate assumes the soft retention curve of §4.1. A hard TTL needs a different gate (§4.3).

**Parallel suite execution & effort step-down:** [`scripts/check_retained_baselines.py`](../../../scripts/check_retained_baselines.py)
runs independent retained verification suites concurrently (`--jobs`, defaulting to
`min(suites, cpu_count)`) so baseline rebuilds finish well inside cache windows without serial
stalls. Reserve `xhigh` effort strictly for short core-algorithm design sub-phases and step down to
`high` (or `medium` when `verification-only: true`) on `--lifecycle w9` continuations.

### 4.3 Hard-TTL Caches (Claude Code)

Claude's prompt cache has a hard TTL $T_c$: an entry survives until $T_c$ after its last hit and is
gone after that. Claude Code uses $T_c = 1\text{h}$ for a subscription main session, $5\text{m}$
for subagents by default, and lets each agent choose with `experimental: cacheTtl` (Claude Code
`2.1.248+`; verified on `2.1.353`: a probe subagent wrote `ephemeral_1h` tokens, a default one
`ephemeral_5m`).

**Miss condition.** The request that issues a tool call hits the cache and restarts its clock. The
next request follows after that response's generation time $g$ plus the tool runtime $T$, so it
misses iff $g + T > T_c$. The probability of a miss is close to `0` below that line and close to `1`
above it. There is no `2–4 min` band with a small miss rate to price, as there is on Gemini.

**5-minute gate.** With $g \le 60\text{s}$ for a worker-sized response and a `30 s` margin, the
runtime line is $T_{\text{red}} = 300 - 60 - 30 = 210\text{s}$
(`harnesses.claude.five_min_cache_gate.slow_cmd_runtime_secs`). Consequences:

- **One tier, judged on the tail.** A command whose slowest recent run (of three) is
  `>= 210 s`, or a known `>= 5m` suite, is Red. A single slow run decides, because one run past the
  cliff rewrites the whole context. Anything faster can't miss and runs at any context size, so
  the soft-cache Amber tier is dropped.
- **Red context gate `80K`.** A Red command in session misses with probability $\approx 1$ and costs
  $w_{\text{write}} S$, i.e. `100K wtok` at `80K`. Stacked onto the next planned handoff, it runs at
  `~15K` on Turn 1 for almost nothing, so above `80K` the hook denies it.

**Choosing the TTL.** Without misses, a session writes each context token once, about $S_{\text{end}}$
tokens. A 1-hour cache therefore costs $(2.0 - 1.25)\,S_{\text{end}}$ extra. For a Sonnet worker
($S^* \approx 230\text{K}$), that is `~170K wtok` per session. One 5-minute miss at a mid-session
`135K` costs $1.25 \times 135\text{K} \approx 170\text{K}$, and one Red handoff forced by the gate
costs $F_{5m} \approx 144\text{K}$. The 1-hour cache pays for itself at about `1.1` such events per
session:

| Agents | TTL | Reason |
| :--- | :--- | :--- |
| Coordinator (main session) | 1 h | Subscription default; it waits on subagents for minutes at a time. |
| Worker, verifier | 1 h | Run multi-minute `cargo test` / verify / retained-baseline suites every session. |
| Senior and Chief Scientist | 5 m | Short bursts of reading and writing; long commands are rare (Chief `<= 15` calls). |

A 1-hour agent is never gated. Commands under an hour keep its cache, and its timeouts are still
sized from the soft-cache tiers. `BASH_MAX_TIMEOUT_MS` is `3 h` so a longer suite (the full
retained-baseline pass) still finishes in the foreground; the cache expires during it, which on
Turn 1 costs one re-read of `~15K` tokens.

### 4.4 Wall-Clock Time

`wtok` leaves out one cost: unused weekly quota lapses at the reset. While a run waits on a seed bank it spends almost nothing, so
wall-clock time is lost research capacity whenever quota would otherwise be left over. In run 11d07532 the strict retained-baseline
check ran `9` times at about `100` min each, serially, and passed every time; it was `~60%` of the run's `25.8 h`. Each pass also outlasted
the 1-hour cache of both the verifier and the coordinator.

A long check therefore runs where its verdict decides something: the strict tier once per source state at a phase close, `S3` and `S4`,
and the `--fast` tier (20 of 100 seeds, measured at `22` min) where a merge can reach the retained suites
([gate rule](../roles/senior-scientist.md#1-phase-brief-authoring--60k-target-per-phase-start)). On 2026-12-25, `9.5 h` of suites ran after
the last learner change, on merges that mostly could not affect them. **Accepted risk (User, 2026-12-24 and 2026-12-25):** a regression
that these checks miss, or a wrong judgement that a change cannot reach a suite, surfaces at the next strict pass and is bisected over
the merges since the last one. The Charter's `S3`/`S4` gate is unchanged. The checker records `wall_secs` per suite, so the next audit can price each one.

## 5. Per-Model & Effort Cost Table and Recommended Session Sizes

### 5.1 Arkhe Antigravity Gemini-4 Profiles

*Calibrated weights: $C = 20$ (`w_c = 0.05`), $w_{\text{write}} = 1.0$, $w_o = 3.0$. Auto-compaction
(`CHECKPOINT`) triggers empirically at `488K–513K` (median `508K`).*

| Model & Effort | Role | Rate (`pts/Mwtok`) | Emp. Avg Out | Emp. Med $\Delta$ | Target Warmup $X$ | Fixed $F$ (`wtok`) | EOQ $N^*$ | **Min $S_{\min}$** | **Target $S^*$** | **Hard Max $S_{\max}$** | Est. Session Quota |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `gemini-helium-medium` | Coordinator / Monitor | `4.9` | `444` | `1.5K` | `40K` | `55K` | ~38 | `75K` | `85K` | `95K` *(mon `40K`)* | `~1.1 pts` |
| `gemini-helium-medium` | Verifier (Test-First) | `4.9` | `444` | `2.0K` | `80K` | `99K` | ~45 | `155K` | `230K` | `305K` *(`W9_CTX` `150K`)* | `~4.6 pts` |
| `gemini-helium-high` | Impl Worker (default) | `4.9` | `1,294` | `2.8K` | `80K` | `110K` | ~40 | `155K` | `230K` | `305K` *(`W9_CTX` `300K`)* | `~4.3 pts` |
| `gemini-4-neon-medium` | Senior Scientist (L1) / Impl Worker (opt-in) | `9.7` | `794` | `2.0K` | `80K` | `104K` | ~46 | `130K` | `185K` | `235K` | `~6.6 pts` |
| `gemini-4-neon-high` | Chief Scientist (`S2`) | `9.7` | `2,482` | `2.5K` | `80K` | `124K` | ~45 | `130K` | `185K` | `235K` *(wrap `150K`, hard `220K`)* | `~8.0 pts` |
| `gemini-4-neon-xhigh` | Chief Scientist (`S3`/`S4`) | `9.7` | `1,800` | `2.5K` | `80K` | `116K` | ~43 | `130K` | `185K` | `235K` *(wrap `150K`, hard `220K`)* | `~7.0 pts` |
| `gemini-4-carbon-high` | Chief Scientist (opt-in) | `51.3` | `2,316` | `4.0K` | `80K` | `122K` | ~35 | `130K` | `185K` | `235K` *(wrap `150K`, hard `220K`)* | `~29.9 pts` |

**Sizes copied from Claude Code (User decision, 2026-12-24).** The earlier Antigravity sizes assumed a `45–75K` warmup that no
harness reaches (Claude workers measured `124K` and Senior Scientists `150K` before their first edit), so they were too low.
$X$, $S_{\min}$, $S^*$ and $S_{\max}$ are the §5.3 values of the matching role, copied once; the two harnesses keep separate
registry values. $F$, $N^*$ and the session quota use Gemini's own weights at the new $X$, and Gemini's own law then gives
$S^* = 171\text{K}$ (Senior), `188–220K` (Chief), `191K` (worker) and `98K` (coordinator): the copies lie within `16%` of it, except the
worker's `230K` (`+20%`) and the verifier's (`169K`, `+36%`), whose watchdog limit stays `150K`. The coordinator copy lowers a former `250K`
alert; Haiku's price step does not exist on Gemini, so recalibrate that row first when Antigravity ledgers are available.

*Model ID note:* `gemini-helium-medium` and `gemini-helium-high` replaced the historical
`gemini-4-hydrogen-medium` / `gemini-4-hydrogen-high` aliases (kept in `agent_roles.json`
`quota_pts_per_mwtok` for historical ledger replay). The former `gemini-4-hydrogen-xhigh` row is
retired; opt-in implementer escalation now uses `gemini-4-neon-medium`. The `gemini-helium-medium`
Verifier row is a role variant of the Coordinator / Monitor profile: same model and `rate`, with its own sizes in the
registry's `role_overrides`.

*Quota-pause override:* Entering a 5-hour quota cooldown sets $p(\text{miss}) \to 1.0$, so workers at
`>= 200K` (and all `monitor`, `senior-scientist`, and `chief-scientist` instances) are retired before
cooldown rather than woken cold.

### 5.2 Cross-Provider API Pricing Regimes (Lean Worker: $X = 60\text{K}, \Delta = 3\text{K}, O = 1.3\text{K}$)

| Pricing Regime | $C$ (`1/w_c`) | Cache Write $w_{\text{write}}$ | Out Weight $w_o$ | Cache TTL | Price Cliff | EOQ $N^*$ | **Min $S_{\min}$** | **Target $S^*$** | **Hard Max $S_{\max}$** |
| :--- | ---: | ---: | ---: | :--- | :--- | ---: | ---: | ---: | ---: |
| **Gemini API** (2.5/3/4) | `10×` | `1.00×` | `6×` | Soft ~5m | `200K` (`2×`) | ~27 | `100K` | `140K` | `185K` |
| **Claude API, Sonnet/Opus (5m TTL)** | `20×` | `1.25×` | `5×` | **Hard 5m** | None (flat to `1M`) | ~39 | `120K` | `180K` | `240K` |
| **Claude API, Sonnet/Opus (1h TTL)** | `20×` | `2.00×` | `5×` | **Hard 60m** | None (flat to `1M`) | ~46 | `130K` | `200K` | `270K` |
| **OpenAI API** (GPT-5/6) | `10×` | `1.00×` | `8×` | Soft ~5–10m | `256K+` | ~29 | `105K` | `145K` | `190K` |

*Claude prices come from §5.3. Haiku 5.5 ($C = 10$) has a `5×` step at `100K`, so the lean-worker sizes
above would not suit it.*

### 5.3 Arkhe Claude Code Profiles

*Weights from the [registry](../agent_roles.json): $C = 20$ (Sonnet, Opus) or $10$ (Haiku),
$w_{\text{write}} = 1.25$ (5-minute TTL) or $2.0$ (1-hour TTL), $w_o = 5$, $k_w = 4$, $O_{\text{handoff}} = 2\text{K}$.
Output and $\Delta$ reuse the §5.1 empirical values for the matching role until Claude ledgers
replace them. The Haiku $X$, $\Delta$ and output are calibrated from 12 isolated runs (`swarm_audit.py --calibrate`, 2026-12-26).*

**Measured on 2026-12-19** (Claude Code `2.1.353`, `--output-format json` `modelUsage`, whose
`costUSD` is computed client-side at list price):

| Fact | Value | Consequence |
| :--- | :--- | :--- |
| Context window (`haiku`, `sonnet`, `opus` aliases → 5.5 models) | `1,000,000` | No 200K window boundary. |
| Haiku 5.5 input price by total request input | `$0.10/M` to `98.8K`; `$0.50/M` from `100.4K` (also at `193K`, `217K`, `680K`) | A `5×` step for the **whole** request: cap Haiku at `95K`. |
| Sonnet 5.5 input price | Flat `$2.00/M` from `95K` to `257K` | No step in its EOQ range; size by EOQ alone. |
| Opus 5.5 | Not probed above `22K` | Superseded by the pricing page: no step. |
| Cache-read price (platform.claude.com pricing page, read 2026-12-22) | `0.05×` input for Sonnet and Opus 5.5/5.6; `0.10×` for Haiku 5.5 | $C = 20$ for Sonnet and Opus, $10$ for Haiku. Subscription-quota weighting of cache reads is not established. |
| Long-context price (same page) | Flat across the 1M window, except Haiku 5.5 | Only Haiku has a price cliff; Opus above `200K` has no step. |
| Auto-compaction trigger (one run) | `215,941` tokens with a `280,000` window (`0.77`) | `auto_compact_trigger_ratio`; window × ratio must reach every hard ceiling. |
| Default auto-compact window (Opus 5.5 main session) | `≈398K` (status line: `215K` at `54%`) | Above every ceiling by default. The default is set server-side and could change, so `CLAUDE_CODE_AUTO_COMPACT_WINDOW` is pinned to `400K`. |

| Profile | Roles | Cache TTL | Warmup $X$ | $\Delta$ | Out | Fixed $F$ (`wtok`) | EOQ $N^*$ | **Min $S_{\min}$** | **Target $S^*$** | **Hard Max $S_{\max}$** |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Haiku | Coordinator (main session) | 1h | `46K` | `1.3K` | `603` | `123K` | ~44 | `75K` | `85K` *(reserve)* | `95K` *(price step)* |
| Sonnet | Worker, Verifier | 1h | `80K` | `2.8K` | `1,294` | `204K` | ~54 | `155K` | `230K` | `305K` |
| Sonnet | Fallback on a 5m cache | 5m | `80K` | `2.8K` | `1,294` | `144K` | ~45 | `145K` | `205K` | `270K` |
| Opus | Senior & Chief Scientist | 5m | `80K` | `2.0K` | `794` | `134K` | ~52 | `130K` | `185K` | `235K` |
| Opus | Fallback on a 1h cache | 1h | `80K` | `2.0K` | `794` | `194K` | ~62 | `140K` | `205K` | `265K` |

`python3 scripts/agent_roles.py bounds <model> --harness claude --ttl 5m|1h` reproduces these rows,
and the watchdog applies the row for each agent's observed TTL. The pinned `400K` auto-compact
window triggers near `308K` (× `0.77`), just above the highest hard ceiling (`305K`), so compaction is a
safety net rather than the session limit (the coordinator's own window is described below). If it triggers earlier, the `PreCompact` hook blocks an automatic
compaction of a subagent still below its own ceiling, and halts it to checkpoint only at the ceiling or when
its context is unknown. Manual compaction is never blocked. Because the variable is global, the
Haiku coordinator needs its own setting; without it, it stops on `[W9_EOQ]` at `85K`.

**Compaction as the coordinator's restart.** For the coordinator, compaction is a cheaper restart than a new
session. The compaction request costs about `31K wtok` (`2` probe sessions, 2026-12-23) and the first call after
it `36K` (run 56fd7404), so about `67K`, plus about `10K` to re-read the contract. The last three runs
spent `130–184K` on a new session's warmup before their first dispatch, and a new session also waits for
the user. The coordinator therefore runs with its own window, `coordinator_compact_window = 110K`
($S^*$ / `0.77`), started through `--settings .claude/coordinator-settings.json`. Observed triggers at that window
fell near `80K` ($n = 3$, `2.1.357`), so it acts before `[W9_EOQ]` at $S^*$ and the price step at `95K`. The agent
frontmatter key `autoCompactWindow` had no effect on a main session in the same probes. Subagents inherit the
smaller window; with `PreCompact` blocking, one ran on to `204K` uncompacted. This doesn't apply to agents
with a productive edit loop: they hand off at a clean commit.

Long commands follow §4.3: worker and verifier caches last an hour and are not gated. 5-minute
agents get one Red tier (`>= 210 s` on the slowest recent run, or a known `>= 5m` suite), denied
above `80K` context. Under a subscription, quota burn starts from conservative registry priors
(`quota_pts_per_mwtok` / `projected_session_pts`). Empirical `claude_watchdog.py calibrate` medians
replace them automatically once three isolated runs exist per model/role. The priors predate the `0.05`
Sonnet/Opus cache-read weight, so estimated burn for those models is now lower until calibration. Whether the subscription
quota charges 1-hour writes at the `2×` list ratio is unverified; calibration measures it. One weekly point is worth
`7.8` five-hour points (`weekly_window_ratio`; median of 19 windows on 2026-12-26, range `6.5`–`9.3`). Antigravity keeps its own
`3.4`, which was not re-measured.

## 6. Operational Enforcement Map

| Control | Source of Truth | Enforcement |
| :--- | :--- | :--- |
| Model cost weights & EOQ session bounds | [`docs/instructions/agent_roles.json`](../agent_roles.json) | `scripts/agent_roles.py bounds <model>` & `W8`/`W9` |
| Test-First long-command gate (`> 80K` red / `> 150K` amber) | [`implementation-worker.md`](../roles/implementation-worker.md), [`verifier.md`](../roles/verifier.md), [`antigravity-member.md`](../harness/antigravity-member.md) | `swarm_watchdog.py` `[W9_LONG_CMD]` & `[W9_CACHE_MISS]` (runtime tracking `>= 180s`) |
| Finite-Horizon finish rule & clean-boundary handoffs | [`coordinator.md`](../roles/coordinator.md), [`antigravity-member.md`](../harness/antigravity-member.md) | Coordinator lifecycle dispatch + `scratch/handoff_<phase>.md` |
| Pre-edit warmup discipline ($X \le 60\text{–}90\text{K}$) | [`senior-scientist.md`](../roles/senior-scientist.md) (`file:line` anchors), [`implementation-worker.md`](../roles/implementation-worker.md) | `swarm_watchdog.py` `W10_PROGRESS_WARN` / `W10_PROGRESS` |
| Claude Code cache TTL, hard-TTL long-command gate, EOQ handoff, price step and quota (`W8`) | [`claude.md`](../harness/claude.md), [`claude-member.md`](../harness/claude-member.md), `claude_agent.cache_ttl` and `auto_compact_window` in the registry | Generated `cacheTtl` frontmatter; `scripts/claude_watchdog.py` hooks: `PreToolUse` deny (5-minute caches) or a foreground `timeout`, `[W9_EOQ]`, `[W9_PRICE_STEP]`, the `PreCompact` block below the ceiling, `[W9_COMPACT_WINDOW]` and status-line quota verdicts |
| Forensic audit of misses, warmup $X$, session sizing, and calibration of this document's inputs | [`swarm-audit.md`](../roles/swarm-audit.md); architecture in [`swarm-audit-architecture.md`](swarm-audit-architecture.md) | `scripts/swarm_audit.py` (both harnesses; adapters in `scripts/swarm_audit/adapters/`) |
| Ownership of changes to this document, cross-run triage, and calibration application | [`efficiency-steward.md`](../roles/efficiency-steward.md); design in [`efficiency-stewardship.md`](efficiency-stewardship.md) | `scripts/efficiency_register.py` + `scripts/check_strategy_tables.py` |
