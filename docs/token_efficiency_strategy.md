# Arkhe Token & Session Efficiency Strategy

This design document provides the mathematical foundation and empirical calibration behind Arkhe's
agent session sizing, cache-timeout isolation, and per-model cost budgets across
[`agent_roles.json`](instructions/agent_roles.json), [`antigravity.md`](instructions/harness/antigravity.md),
[`copilot.md`](instructions/harness/copilot.md), and [`scripts/swarm_watchdog.py`](../scripts/swarm_watchdog.py).

## 1. Optimization Objective

Across an $N$-turn agent session, we minimize **total weighted token expenditure (`wtok`) per unit of
productive scientific/engineering work** toward Charter §§0–1 — never uncached reads in isolation:

$$\text{wtok} = w_{\text{write}} \cdot U + w_c \cdot C_{\text{read}} + w_o \cdot O$$

where:

- $U$: uncached input tokens (and cache-write tokens on explicit-cache APIs)
- $C_{\text{read}}$: prompt-cache-read input tokens, with cache price ratio $C = 1 / w_c$
- $O$: output tokens (including hidden reasoning/thinking tokens)
- **Arkhe Antigravity Gemini-4 calibrated weights** ([`scripts/watchdog/config.py`](../scripts/watchdog/config.py)):
  $w_{\text{write}} = 1.0$, $w_c = 0.05$ ($C = 20$), $w_o = 3.0$ ($60\times$ cached input).
- **Calibrated 5-hour quota pool burn rates** ([`agent_roles.json`](instructions/agent_roles.json)):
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
     $2.0\times$ (1-hr TTL), raising $W^*$ by $\sqrt{w_{\text{write}}}$ (`+12%` to `+41%`), though
     its higher cache-read weight ($w_c = 0.10 \Rightarrow C = 10$) pulls $W^*$ down by $1/\sqrt{2}$.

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

**Parallel suite execution & effort step-down:** [`scripts/check_retained_baselines.py`](../scripts/check_retained_baselines.py)
runs independent retained verification suites concurrently (`--jobs`, defaulting to
`min(suites, cpu_count)`) so baseline rebuilds finish well inside cache windows without serial
stalls. Reserve `xhigh` effort strictly for short core-algorithm design sub-phases and step down to
`high` (or `medium` when `verification-only: true`) on `--lifecycle w9` continuations.

## 5. Per-Model & Effort Cost Table and Recommended Session Sizes

### 5.1 Arkhe Antigravity Gemini-4 Profiles

*Calibrated weights: $C = 20$ (`w_c = 0.05`), $w_{\text{write}} = 1.0$, $w_o = 3.0$. Auto-compaction
(`CHECKPOINT`) triggers empirically at `488K–513K` (median `508K`).*

| Model & Effort | Role | Rate (`pts/Mwtok`) | Emp. Avg Out | Emp. Med $\Delta$ | Target Warmup $X$ | Fixed $F$ (`wtok`) | EOQ $N^*$ | **Min $S_{\min}$** | **Target $S^*$** | **Hard Max $S_{\max}$** | Est. Session Quota |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `gemini-4-hydrogen-medium` | Coordinator / Monitor | `4.9` | `444` | `1.5K` | `15–25K` | `33K` | ~30 | `45K` | `70K` | `100K` *(mon `40K`)* | `~0.9 pts` |
| `gemini-4-hydrogen-medium` | Verifier (Test-First) | `4.9` | `444` | `2.0K` | `45K` | `57K` | ~34 | `80K` | `115K` | `150K` | `~1.5 pts` |
| `gemini-4-hydrogen-high` | Impl Worker (default) | `4.9` | `1,294` | `2.8K` | `60K` | `86K` | ~35 | `110K` | `160K` | `240K` *(hard `300K`)* | `~2.5 pts` |
| `gemini-4-hydrogen-xhigh` | Impl Worker (opt-in) | `4.9` | `1,876` | `3.4K` | `75K` | `112K` | ~36 | `140K` | `200K` | `260K` *(hard `300K`)* | `~3.4 pts` |
| `gemini-4-neon-medium` | Senior Scientist (L1) | `9.7` | `794` | `2.0K` | `60K` | `87K` | ~42 | `100K` | `145K` | `150K` *(hard `180K`)* | `~4.7 pts` |
| `gemini-4-neon-high` | Chief Scientist (`S2`) | `9.7` | `2,482` | `2.5K` | `60K` | `101K` | ~40 | `110K` | `160K` | `200K` *(wrap `150K`)* | `~7.0 pts` |
| `gemini-4-neon-xhigh` | Chief Scientist (`S3`/`S4`) | `9.7` | `1,800` | `2.5K` | `75K` | `123K` | ~44 | `130K` | `185K` | `220K` *(wrap `150K`)* | `~7.7 pts` |
| `gemini-4-carbon-high` | Chief Scientist (opt-in) | `51.3` | `2,316` | `4.0K` | `80K` | `133K` | ~36 | `150K` | `200K` | `220K` *(wrap `150K`)* | `~41.5 pts` |

*Quota-pause override:* Entering a 5-hour quota cooldown sets $p(\text{miss}) \to 1.0$, so workers at
`>= 200K` (and all `monitor`, `senior-scientist`, and `chief-scientist` instances) are retired before
cooldown rather than woken cold.

### 5.2 Cross-Provider API Pricing Regimes (Lean Worker: $X = 60\text{K}, \Delta = 3\text{K}, O = 1.3\text{K}$)

| Pricing Regime | $C$ (`1/w_c`) | Cache Write $w_{\text{write}}$ | Out Weight $w_o$ | Cache TTL | Price Cliff | EOQ $N^*$ | **Min $S_{\min}$** | **Target $S^*$** | **Hard Max $S_{\max}$** |
| :--- | ---: | ---: | ---: | :--- | :--- | ---: | ---: | ---: | ---: |
| **Gemini API** (2.5/3/4) | `10×` | `1.00×` | `6×` | Soft ~5m | `200K` (`2×`) | ~27 | `100K` | `140K` | `185K` |
| **Claude API (5m TTL)** | `10×` | `1.25×` | `5×` | **Hard 5m** | `200K` (`2×`) | ~29 | `105K` | `145K` | `190K` |
| **Claude API (1h TTL)** | `10×` | `2.00×` | `5×` | **Hard 60m** | `200K` (`2×`) | ~33 | `110K` | `160K` | `195K` |
| **OpenAI API** (GPT-5/6) | `10×` | `1.00×` | `8×` | Soft ~5–10m | `256K+` | ~29 | `105K` | `145K` | `190K` |

### 5.3 Arkhe Claude Code Profiles

*Weights from the [registry](instructions/agent_roles.json): $C = 10$, $w_{\text{write}} = 1.25$
(5-minute TTL) or $2.0$ (1-hour TTL), $w_o = 5$, $k_w = 4$, $O_{\text{handoff}} = 2\text{K}$. A
subscription main session writes a 1-hour cache; subagents write 5-minute caches. Output and
$\Delta$ reuse the §5.1 empirical values for the matching role.*

| Profile | Roles | Cache TTL | Warmup $X$ | $\Delta$ | Out | Fixed $F$ (`wtok`) | EOQ $N^*$ | **Min $S_{\min}$** | **Target $S^*$** | **Hard Max $S_{\max}$** |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Haiku | Coordinator (main session) | 1h | `40K` | `1.5K` | `444` | `107K` | ~38 | `70K` | `95K` | `100K` *(coordinator cap)* |
| Sonnet | Worker, Verifier | 5m | `80K` | `2.8K` | `1,294` | `152K` | ~33 | `125K` | `170K` | `190K` *(200K cliff cap)* |
| Opus | Senior & Chief Scientist | 5m | `80K` | `2.0K` | `794` | `142K` | ~38 | `120K` | `155K` | `190K` *(200K cliff cap)* |

Because Claude subagents have a **hard 300 s (5-minute)** prompt-cache TTL (0% retention after 5 m),
`harnesses.claude.five_min_cache_gate` tightens observed long-command bounds to Red `>= 150 s` (gate
`80K`) and Amber `>= 90 s` (gate `120K`). Under a subscription, quota burn starts from conservative
registry priors (`quota_pts_per_mwtok` / `projected_session_pts`) and is automatically replaced by
empirical `claude_watchdog.py calibrate` medians once three isolated runs exist per model/role.

## 6. Operational Enforcement Map

| Control | Source of Truth | Enforcement |
| :--- | :--- | :--- |
| Model cost weights & EOQ session bounds | [`docs/instructions/agent_roles.json`](instructions/agent_roles.json) | `scripts/agent_roles.py bounds <model>` & `W8`/`W9` |
| Test-First long-command gate (`> 80K` red / `> 150K` amber) | [`implementation-worker.md`](instructions/roles/implementation-worker.md), [`verifier.md`](instructions/roles/verifier.md), [`antigravity.md`](instructions/harness/antigravity.md) | `swarm_watchdog.py` `[W9_LONG_CMD]` & `[W9_CACHE_MISS]` (runtime tracking `>= 180s`) |
| Finite-Horizon finish rule & clean-boundary handoffs | [`coordinator.md`](instructions/roles/coordinator.md), [`antigravity.md`](instructions/harness/antigravity.md) | Coordinator lifecycle dispatch + `scratch/handoff_<phase>.md` |
| Pre-edit warmup discipline ($X \le 60\text{–}90\text{K}$) | [`senior-scientist.md`](instructions/roles/senior-scientist.md) (`file:line` anchors), [`implementation-worker.md`](instructions/roles/implementation-worker.md) | `swarm_watchdog.py` `W10_PROGRESS_WARN` / `W10_PROGRESS` |
| Claude Code long-command gate, EOQ handoff and quota (`W8`) | [`claude.md`](instructions/harness/claude.md) | `scripts/claude_watchdog.py` hooks: `PreToolUse` deny or `timeout: 600000`, `[W9_EOQ]`, status-line quota verdicts |
| Forensic audit of misses, warmup $X$, and session sizing | [`swarm-audit.md`](instructions/roles/swarm-audit.md) | `.agents/skills/arkhe-swarm-audit/scripts/analyze_swarm.py` |
