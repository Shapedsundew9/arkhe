# Foundational Research Charter v3: Axiomatic Neurogenesis and Open-Ended Learning

> **Status:** Current authoritative research charter; supersedes Charter v2 and v1. Per-milestone status lives in [§7](#7-milestones) (`M0`–`M4a` complete, `M4a` `S4` approved under DR #52; `M4b` Phase 3 pre-registered under DR #53 and Phase 4 authorized, with `60100..=60199` gated on `S3`). Charter §2.8 statistical/baseline-gate policy applies to every milestone. Historical milestone-progress notes relocated under DR #51 live in [research_record.md §14](research_record.md#14-archived-charter-content-dr-51).
>
> **Provenance & Decision Record:** Version 3 incorporates the Stage M1a metabolic economy and credit redesign decisions (D1–D4), Pre-M2 readiness & scaling governance (DR #29–#39), the Stage M2b epistemic comparator-economics amendment (DR #40–#43), Stage M3 verified local excision & free-rider compression governance (DR #44–#46), the Charter §2.8 Statistical Policy & M3 v2 Remediation amendment (DR #47–#48), the Stage M4a split and pre-registration (DR #49–#50), the pre-M4b relocation of historical Charter content to the research record (DR #51), the M4a `S4` closeout approval, `R2` qualification, and M4b Phase 0b–2 progression ruling (DR #52), and the `M4b` Phase 3 pre-registration lock and Phase 4 authorization ruling (DR #53). [Appendix A](#appendix-a-decision-record) details the cumulative decision record across charter revisions.

---

## 0. Purpose in One Paragraph

We are building a learning system that **starts from a minimal set of exact arithmetic primitives** and, with no gradients, no pre-trained representations, and no outside grader beyond the facts its environment emits, **grows the structure needed to model a mathematical world**. While awake, it **gathers facts and grows circuits** that predict them. While asleep, it **deduces in isolation**: it composes what it already holds, prunes what contradicts itself, proves equivalences, and **compiles verified circuits into new, higher-order axioms**. The aim is a learner whose **vocabulary grows**, where every new word is a verified, compressed piece of the world's structure, and where every level of the hierarchy can be audited exactly.

---

## 1. Epistemological Premise

### 1.1 The bootstrapping problem

A continual learner seems to need a world model in order to evaluate and absorb new information, yet it has to build that model from scratch, with no fixed context window, no pre-baked representations, and no external teacher. This charter answers the question: *how can any intelligence decide what is reliable enough to build on?*

### 1.2 What "true" means in this system

> **Direction:** Truth here is **fallibilist**. A structure counts as true while it is **unrefuted**, meaning consistent with every fact observed and every other structure held. It stays true until a contradiction appears.
>
> **Why:** No intelligence has direct access to objective truth, however many senses or channels it has. A model consistent with all experience *works as* truth. The system's claims are therefore always provisional, and the charter never says a structure is "true" in an absolute sense.

Two principles follow, and both shape the architecture directly.

**The asymmetry principle.** *Disagreement is conclusive; agreement is provisional.* If two derivations of the same quantity disagree, at least one of them is definitely wrong. If they agree, both are only *not yet refuted*. In practice:

- disagreement **justifies pruning**, because the evidence is decisive;
- agreement **justifies retention only**. Promotion to a permanent axiom needs the stricter tests in §4.3.

**The informativeness principle.** *Agreement only counts as knowledge if it is informative.* A tautology ($x = x$) is true and says nothing. Silent pathways agreeing on silence, or a free-running oscillator agreeing with itself, add no knowledge. Agreement is therefore weighted by **how much it rules out**: its surprisal under a cheap null model (§3.1.4).

There is a limit to what internal checking can do: **the system can only detect errors that conflict with something it already holds.** An error consistent with everything encoded so far can only be exposed by *new facts*, from further observation or (later) action (§4.5). Sleep is internal falsification. Wake, and eventually action, is external falsification. Both are needed.

### 1.3 Redundant derivation as the source of internal error signals

In biology, reliability comes from **multi-sensory cross-referencing**: when independent pathways converge on the same prediction, confidence rises. In this system the equivalent is **redundancy of derivation**.

> **Direction:** What matters is **two or more independent derivations of the same quantity**, not two or more input channels. A single input channel is enough, provided the system holds more than one route from it to the same prediction. Separate channels give the *strongest* check, but they are not the *only* one.
>
> **Why:** A shallow derivation can look consistent and still contradict a deeper derivation over the same data. Suppose a period-6 stream is predicted by a lag-2 rule on one pathway and by a lag-6 rule on another. Run on its own predictions, the lag-2 pathway soon conflicts with the lag-6 pathway. Deeper computation exposes the contradiction. One caveat: derivations fed from a *shared* source can share a blind spot. By the asymmetry principle their *disagreements* are still conclusive, but their *agreements* count for less than agreement between independent channels.

The architecture must therefore **actively grow redundancy**: alternative derivations of predictions it already makes, plus *comparator sites* where those derivations meet (§3.1.5). A system that only grows to reduce boundary error will strip out exactly the redundancy that self-checking needs.

### 1.4 The aim is deductive, not a physics simulation

> **Direction:** The environment is a **mathematical generator**, not a simulated physical world. Its outputs are **ground facts**. The aim is to derive **verifiable theories** from those facts and from the foundational primitives.
>
> **Why:** The project is about how verified structure arises from axioms. Embodiment and physical realism are not research goals. They would add cost and noise without addressing the core question.

Deduction reaches theories by two routes, one for each phase of the system.

**Route 1: deduction within the closure of held axioms (sleep).** With no input, the system explores the consequences of what it already holds. It composes verified circuits, derives what follows, finds **equivalences** (theorems) and **contradictions** (refutations). This is the sense of the Newton illustration from v1. During the plague years of 1665–1666, Newton developed calculus largely in isolation, drawing consequences out of premises he already held. The illustration is about *deduction from held premises*. It does not claim his work lacked empirical motivation.

**Route 2: deduction from facts under a class axiom (wake).** Finite observations cannot, in general, establish a universal invariant; that is the problem of induction. They **can** if the system holds an **axiom about the class of possible generators**:

> **The class axiom.** *The world is generated by structures built from these primitives, within a size bound.*

Within such a class, finitely many facts determine the theory exactly:

- **Berlekamp–Massey:** if a stream is produced by a linear feedback shift register of length at most $n$, then $2n$ observed symbols determine the minimal register **exactly**.
- **Gold (identification in the limit):** for suitable classes, a learner converges to the exact generator and then never revises it.
- **Angluin ($L^*$):** finite automata can be learned exactly from **queries** and counterexamples. Queries are what the action phase provides (§4.5).

The class axiom is where fallibilism comes back in. If the class is wrong or the bound too small, a deduced theory can still be refuted by a new fact, and the system must respond by revising it (§1.2).

### 1.5 Core research question

> *Can a minimal set of exact arithmetic axioms, placed on a coordinate-free graph substrate with local metabolic constraints, enable a system to (a) grow structure that predicts a mathematical environment, (b) check itself through redundant derivations, (c) deduce and verify new theorems in isolation, and (d) compile those theorems into higher-order axioms, so that its vocabulary grows open-endedly and every level of the hierarchy can be verified exactly?*

### 1.6 What this charter does not claim

- **The meta level is hand-designed.** The *object level* (primitives, circuits) is minimal. The *meta level* (growth, pruning, sleep scheduling, consolidation criteria, energy constants) is engineered. The bootstrapping problem has been *moved* into the meta-rules, not solved. A sharper version of the research question is therefore: **how small can the hand-designed meta level be?** Closing the meta level is a long-term goal (§10).
- **There are no strange attractors in the simulation.** See §2.6.
- **Proposed mechanisms are hypotheses, not resolutions.** Every mechanism in this charter is tied to a testable hypothesis (§6) and a milestone with a kill criterion (§7).

---

## 2. The Substrate: Exact Modular Arithmetic of Variable Width

### 2.1 Why arithmetic, why exact, why nonlinear

> **Direction:** The substrate is **exact integer arithmetic modulo $2^k$**, where the **width $k$** (in bits) is a research parameter. It starts at $k = 1$ and is increased in controlled steps. Floating point is **not** used inside the substrate.
>
> **Why, in four parts:**
>
> 1. **Exactness is required for verification.** The asymmetry principle needs disagreement to be *unambiguous*. Theorems need equivalence to be *decidable*. Sleep compression must *preserve meaning*. Floats break all three: agreement becomes a tolerance setting, addition is not associative (so reorganising a sum can change its output), and equivalence becomes approximate.
> 2. **Nonlinearity is required for rich dynamics.** Addition and subtraction alone are linear. Over the reals, linear systems can only decay, grow, or oscillate neutrally. At least one nonlinear primitive is needed.
> 3. **Boolean logic was already arithmetic.** `XOR` is addition mod 2 and `AND` is multiplication mod 2. The v1 primitive set *is* arithmetic over GF(2). So the real decision was never "logic vs. arithmetic". It was **which modulus and which nonlinearity**. Making the width variable keeps v1 as the exact special case $k = 1$ and opens the way to graded, higher-resolution values.
> 4. **Finite is not the same as predictable.** Every finite deterministic system, floats included, is eventually periodic. That does not make it easy to predict: maximal-length shift registers and the Rule 30 centre column are finite and deterministic, yet effectively unpredictable without running them. And the network grows, so it is not a fixed finite system in any case.

### 2.2 Values and width

Every wire carries a value in $\mathbb{Z}_{2^k} = \{0, 1, \dots, 2^k - 1\}$, and arithmetic wraps modulo $2^k$. Powers of two are used (rather than general $m$) because they correspond directly to fixed-width machine integers, to SMT bit-vector theory, and to the truncation homomorphism in §2.4.

### 2.3 The foundational axioms (Level 0 primitives)

| Axiom | Definition | Role | At $k = 1$ (v1 equivalent) |
| :--- | :--- | :--- | :--- |
| `ADD` | $y = a + b \bmod 2^k$ | Combination, accumulation | `XOR` |
| `SUB` | $y = a - b \bmod 2^k$ | **Discrepancy / residual error**: zero exactly when $a = b$ | `XOR` |
| `MUL` | $y = a \cdot b \bmod 2^k$ | The ring's nonlinearity; **coincidence / gating** | `AND` |
| `EQZ` | $y = 1$ if $x = 0$, else $0$ | **Exact agreement test**; inversion; restores completeness | `NOT` |
| `DELAY` | $y(t) = x(t-1)$ | $z^{-1}$ unit memory; the only state-holding primitive | `DELAY` |
| `SPLIT` | $y_1 = y_2 = x$, priced via explicit `SPLIT` node and dual-wire MDL cost (`split_code_tax`) | Linear fan-out; signals cannot multiply for free | `SPLIT` |

At $k = 1$ the set reduces **exactly** to v1's five axioms, so all v1 intuitions and early milestones carry over unchanged.

**Two derived structures appear throughout this charter:**

- **Comparator** = `EQZ(SUB(a, b))`. It outputs 1 exactly when two derivations agree. At $k = 1$ this is `XNOR`.
  > **Why this matters:** v1 described `AND` as detecting agreement. `AND` detects **co-activation**: `AND(0,0) = 0`. Agreement is equality, and the comparator tests it exactly.
- **Discrepancy** = `SUB(a, b)`. It is non-zero exactly when two derivations disagree. For $k > 1$ its **circular magnitude** $\min(d, 2^k - d)$ measures *how far* apart they are, which gives the graded residual signal unavailable at $k = 1$.

**Completeness.** Over $\mathbb{Z}_{2^k}$ with $k > 1$, the polynomial functions (built from `ADD`, `SUB`, `MUL` alone) are a strict subset of all functions. `EQZ` restores completeness. The constant 1 can be derived as `EQZ(SUB(x, x))`, and any constant follows by repeated `ADD`. Every function $f : \mathbb{Z}_{2^k}^n \to \mathbb{Z}_{2^k}$ can then be written as

$$f(\mathbf{x}) = \sum_{\mathbf{a}} f(\mathbf{a}) \prod_i \text{EQZ}(x_i - a_i).$$

With `DELAY`, every finite-state generator over these values is therefore representable. That is what makes the class axiom of §1.4 meaningful.

### 2.4 Width as a research axis

> **Direction:** Width grows in two phases. **Phase W1:** a single uniform width $k$ per run, with $k \in \{1, 2, 4, 8, \dots\}$ treated as a controlled experimental variable. **Phase W2:** heterogeneous widths within one network, joined by explicit conversion primitives.
>
> **Why:** Uniform width keeps early experiments interpretable and makes $k = 1$ an exact reproduction of v1. Heterogeneous width is the long-term target, because different parts of a world model need different resolution. But it brings conversion semantics that should only be added once the uniform case is understood.

Phase W2 adds two conversion primitives:

- **`TRUNC`** ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$, for $k < k'$): $x \bmod 2^k$. This is a **ring homomorphism**. For circuits in the *ring fragment* (`ADD`, `SUB`, `MUL`, `DELAY`, `SPLIT`), any identity proven at width $k'$ also holds at width $k$ after truncation. Narrow theories are images of wide ones, which gives widening a principled meaning. (`EQZ` is not preserved by truncation. Identities that use it must be re-verified at each width.)
- **`EXT`** ($\mathbb{Z}_{2^k} \to \mathbb{Z}_{2^{k'}}$): zero-extension. It is *not* a homomorphism, and its use marks a point where a theory's meaning depends on the width.

### 2.5 Tick semantics (structural invariants)

These are hard invariants, enforced whenever structure changes:

1. **Synchronous update.** All `DELAY` registers update simultaneously at each tick. All other primitives are combinational within a tick.
2. **Every cycle contains at least one `DELAY`.** Combinational loops are forbidden, because they have no well-defined value. Sprouting that would create one is rejected. Evaluation is then a topological pass, costing $O(1)$ per node and $O(N)$ per tick.
3. **Wire delay is an explicit configuration parameter on a coordinate-free graph.** Circuits use direct point-to-point wiring (`substrate::Circuit`) allowing arbitrary edges between endpoints without planar relay blockage; combinational wires propagate without tick delay and only `DELAY` holds state. Per-hop wire delays (`TicksPerHop`, unit delay per graph edge) remain supported as a controlled ablation (§8). Planar grid routing (`LocalVonNeumann` / `LocalMoore`) is retired under Decision Record #30 (historical M1 baseline anchored at commit tag `m1-final-lattice`).
4. **Each output port has one driver.** Competing hypotheses meet at comparators and output adders. Only one structure drives each boundary prediction port at a time. Replacing or augmenting the driver with a stacked corrector is a structural event decided by the economy.
5. **Fan-out happens only through `SPLIT`.** Unconnected outputs are allowed (discarding is free). When an output signal feeds multiple destinations, explicit `SPLIT` primitives distribute it. Description length ($L(C)$) prices non-local wiring and branching, preventing bloat without planar congestion.

### 2.6 Dynamical vocabulary

> **Direction:** Validated structures are described as **limit cycles, attractor basins, transients, and entrainment**, not as strange attractors.
>
> **Why:** A network with $N$ state registers of width $k$, running autonomously, is a deterministic map on a finite set of $2^{kN}$ states. Every trajectory is eventually periodic. Strange attractors need a continuous state space, and floats do not supply one either: on a computer they are finite-precision approximations. When the network is *driven* by input (wake), the right concept is **entrainment** (generalised synchronisation) of a finite-state transducer to its input.

The measurable quantities are cycle length, transient length, **basin size** (the fraction of perturbed register states that return to the same cycle), and **recovery** (Hamming or circular-distance convergence after perturbation). For large $k$, chaos-like behaviour can be quantified as a **finite-resolution Lyapunov exponent** over the time before periodicity sets in. The intuition behind v1's "strange attractor" survives as a **continuum-limit question**: how does the system behave as $k \to \infty$? That is a question for analysis, not something the simulation must literally contain.

"Thinking" in this charter means **self-sustaining recurrent activity in which redundant derivations stay mutually consistent**. In the autonomous regime that is an attractor cycle. In the driven regime it is stable entrainment.

### 2.8 Statistical Policy, Holdout Governance, and Retained-Baseline Regression Gate

> **Amendment Note (M3 v2 Remediation, DR #47):** Codifies and supersedes the pre-M2 statistical gate specification (historically tracked as §2.8 in retired planning docs and [`src/stats.rs`](../src/stats.rs)).

1. **Option A — Regime Stratification & Per-Task Family-Wise Error Rate (`StratifiedGateAudit` in [`src/stats.rs`](../src/stats.rs)):**
   - **No cross-regime pooling:** `Clean` ($\varepsilon = 0.0$, `GateRegime::Clean`) and `Noisy` ($\varepsilon > 0.0$, `GateRegime::Noisy`) tasks are never pooled into a single pass criterion. In `verify-m2a`, all nine `G2A.4` tasks (`G2A.4a` and `G2A.4b`) execute at `G2A4_EPSILON = 0.05` and belong to `GateRegime::Noisy` (target `0.85`).
   - **Per-task FWER within each stratum:** For a stratum containing $M_{\text{stratum}}$ tasks at family-wise error rate $\alpha_{\text{FWER}} = 0.01 / M_{\text{stratum}}$, **every individual task** must pass:
     - Exact lower-tail binomial test (`binomial_lower_tail_p_value >= 0.01 / M_stratum`, or exact `total_successes == total_trials` whenever `target_rate >= 1.0`);
     - Across-bank homogeneity (`evaluate_bank_homogeneity_with_alpha` at $\alpha = 0.01 / M_{\text{stratum}}$, using Pearson $\chi^2$ when Cochran $E_{\min} \ge 5.0$ and deterministic `100,000`-replicate conditional permutation when $E_{\min} < 5.0$).
   - **Per-seed `Clean` conjunction & macro checks:** Every `Clean` stratum additionally evaluates per-seed conjunction across all clean tasks in that gate (`seed_conjunction_multi_bank`), alongside stratum-level 99% Clopper–Pearson + homogeneity checks. This prevents heterogeneous task pooling from masking concentrated zero-pass failures (such as `MV_AddEqz_k2_Comb` scoring `0/20` inside a `180/200` pooled slice).
2. **Option B — 100-Seed Confirmation & Holdout Protocol and Unconditional Holdout Closure:**
   - `0..20` (`20` seeds) is restricted to fast development smoke tests only. Starting from `M3 v2` and `M4a+`, confirmatory banks and single-shot holdouts both run **100 seeds (`5` banks $\times$ `20` seeds)**:
     - **Consumed & permanently closed unconditionally in CLI code (`allow_with_flag: false`, rejected even with `--holdout`):** `M1` (`10000..=10019`), `M2a` (`30000..=30019`, consumed at `aa6fb6d`), `M2b` (`40000..=40019`, consumed at `b211afa`), `M3 v1` (`50000..=50019`, consumed at `dd13839`, superseded after `G2B.2` review), **`M3 v2` (`50100..=50199`, consumed once at `2b62140` under `S3` `#32` / `S4` `#36`, `docs/evidence/m3_v2/`)**, and **`M4a` (`60000..=60099`, consumed once at `0f62e2f` under `S3` `#65`, `docs/evidence/m4a/`)**.
     - **`M3 v2` confirmation:** 100-seed confirmation `20100..=20199`.
     - **`M4a` confirmation:** 100-seed confirmation `20200..=20299` (passed at `0f62e2f`).
     - **`M4b+`:** Untouched 100-seed confirmation and holdout banks to be pre-registered prior to `M4b` confirmatory sweeps.
3. **Option D — Finite Per-Task Tail Metrics (`tail_metrics`):**
   - Every per-task audit records finite worst-case / quantile `tail_metrics` via `update_max_finite` / `update_min_finite` (so non-finite `INFINITY` never serializes as JSON `null`), covering metrics such as `max_epistemic_mdl_err`, `max_excise_dt`, `p95_excise_dt`, `max_post_exc_kt_excess`, `max_paired_kt_diff`, `max_comp_per_port_8000`, `max_n_primary_8000`, `p95_n_primary_8000`, `max_t_lock`, `max_abs_kt_diff`, `max_h_reactive_dev`, `max_paired_regret`, `min_kt_advantage`, `min_post_fault_kt_advantage`, and `max_disagreement_dev`.
4. **Mandatory Retained-Baseline Regression Gate:**
   - Before any `S3` holdout authorization or `S4` closeout request, `python3 scripts/check_retained_baselines.py --require-clean` must pass against `docs/retained_baselines.json` on a clean git tree (`git_dirty: false`, forbidding `--fast`, `--skip-golden`, and prose-only or pooled-only sign-offs).

---

## 3. A Two-Layer Architecture

> **Direction:** The system has **two distinct layers**, and the charter, the code, and the hypotheses keep them apart.
>
> - The **structural layer** is *engineering*. It contains graph surgery, metabolism, credit, growth, and pruning. It decides **where circuits come from**.
> - The **logical layer** is the *alchemy*. It contains composition, equivalence, theorems, and closure. It decides **what new truths follow from what is held**.
>
> **Why:** v1 tied its use of Algorithmic Chemistry to *network structure*. That invited the objection that gates never produce gates, so the system is not a chemistry. The intent was always that alchemy happens in the **logical space**: combining axioms produces new truths. Structural growth is the supporting machinery and makes no claim to be a chemistry.

### 3.1 The structural layer

#### 3.1.1 Coordinate-free graph connectivity

Circuits are coordinate-free directed multigraphs (`substrate::Circuit`). Wiring connects primitive and boundary ports directly without intermediate planar routing paths or coordinate placement.

> **Architectural Decision (M1b & Decision Record #30):** The early metaphor of a physical 2D planar lattice (`LocalVonNeumann` with single-cell `SPLIT` relays and `max_relay_hops`) treated empty cells as routing relays. During multi-neuron neurogenesis, routing wires through empty cells rapidly saturated border cells around input/output ports and produced severe spatial congestion and routing deadlock (measured in [research_record.md](research_record.md)). Under Decision Records #29 and #30, circuits use direct point-to-point wiring (`substrate::Circuit`), and 2D grid coordinates, perimeter anchors, and `LocalVonNeumann` / `LocalMoore` ablations are permanently retired (historical spatial baseline anchored at commit tag `m1-final-lattice`). Locality and fan-out are priced purely through MDL circuit description length ($L(C)$ wire code bits and `split_code_tax`), preventing bloat without planar gridlock.

#### 3.1.2 Metabolism

Each node holds an energy reserve $E_i(t)$. Rather than arbitrary per-tick maintenance rent (which diverges with horizon $T$), each placed node incurs a **one-time description debt** $\Delta L_i$ charged upon maturity through the maintenance channel, matching its share of the circuit's description length $L(C) = \sum_i \Delta L_i$. A node driving multiple wires (such as `SPLIT`) naturally owes more wire code bits ($L(\text{split}) > L(\text{other})$) without tuning arbitrary constants. A node whose reserve runs out is removed. Energy enters the system **only** through reward (§3.1.4).

> **Design note on post-maturity reserve bounding:** Online runs cap mature reserves using **Option B (horizon-derived ceiling, Decision Record #31)**: $E_{\max}(v) = \max\left(E_{\text{init}},\ W_{\text{obs}} \sum_{p} \text{share}(v,p)\,\log_2\frac{1-p_{\text{null}}(p)}{1-\hat{q}_p}\right)$ with unified observation horizon $W_{\text{obs}} = t_{\text{juv}} + 2 W_{\text{diag}}$ matching `obs_capacity` ([parameter_inventory.md](parameter_inventory.md)). This supersedes M1's fixed `25.0`-bit ceiling so obsolete structures drain at their calibrated confidence rate while preventing arbitrary early starvation, without asserting an unproved universal $O(W_{\text{obs}})$ starvation theorem (empirical regime-shift latencies are recorded in [research_record.md](research_record.md)).

#### 3.1.3 Credit assignment: retrograde, activity-gated flow

> **Direction:** Reward enters at the point where a prediction is checked (a boundary port in wake, a comparator in sleep). From there it flows **backward** along the edges that actually carried the rewarded signal, split according to each upstream contribution.
>
> **Why:** This is the main risk in the project. Interior nodes far from the boundary starve unless credit reaches them, and credit that leaks to non-contributors feeds free-riders. Rule-economy systems such as Holland's bucket brigade struggled with exactly this. The mechanism chosen is local and has a biological model: in neural development, neurons survive by receiving trophic factor sent *backward* from the targets they innervate.

How contribution is measured:

- **Sensitivity:** an input contributed on a rewarded tick if changing it would have changed the output. This is computed exhaustively across all $2^k - 1$ alternative values for widths $k \le 4$ (`EXACT_SENSITIVITY_MAX_BITS = 4`) and sampled (`sensitivity_sample_count`) for wider rings $k > 4$.
- **Eligibility traces & replacing cap:** credit reaches structures whose contribution came several ticks earlier through `DELAY`. Ancestry weights are clamped to $\le 1.0$ (replacing traces), preventing recurrent loops from accumulating unbounded feedback gain.
- **Activity recency decay:** input weights on identity values decay by $\gamma = 0.90$ on identity-emitting ticks, bounding single-fire detour leaks across arbitrary horizons while preserving sparse correctors.
- **Juvenile subsidy:** new sprouts get an energy endowment and a grace period, so they can show their worth before maintenance costs kill them.

#### 3.1.4 Reward: calibrated point-forecast surprisal, relative to a null model

> **Direction:** Prior to observing symbol $s$, a port's point prediction commits to a calibrated probability forecast $q = \max(\hat{q}, p_{\text{null}})$, where $\hat{q}$ is estimated prequentially under the null model's KT prior. A correct prediction earns $\log_2(q/p_{\text{null}})$, while an incorrect prediction incurs $\log_2((1-q)/(1-p_{\text{null}}))$. Reward is given for **exact** matches. Graded discrepancy (for $k > 1$) drives *growth* (§3.1.5) but is not paid out as reward.
>
> **Why:** This puts the informativeness principle (§1.2) into practice and eliminates the chance-predictor lottery. Centered surprisal had zero expected flux, but its positive variance created a random walk whose spread grew as $O(\sqrt{T})$. Under calibrated point forecasting, constant predictors score identically $0.0$ on every tick and seed, and non-predictive cumulative luck is strictly bounded by Ville's martingale inequality across arbitrary horizons. Weighting by surprisal pays nothing for silence or for a metronome, and pays most for correctly predicting rare events. Paying reward only for exact matches keeps the asymmetry principle sharp.

**Where reward comes from in each phase (Decision Records #16, #35, #40, #41):**

- **Wake:** (a) calibrated predictions at boundary ports, and (b) calibrated **epistemic corroboration** at registered independent internal comparators (`EQZ(SUB(primary, alt))`). In wake, each comparator scores its causally disjoint alternative derivation $\hat{y}_{\text{alt}}(t)$ prequentially against the observed ground-truth fact $s_p(t)$ under port $p$'s wake null model $P_{\text{null}}^{(p)}$, routing credit exclusively through the comparator subgraph (`alt` cone + `SUB` + `EQZ`, excluding already-funded `primary` nodes) with juvenile maturation scaled by the zero-parameter causal-dilution factor $(Z_{\text{alt}} + 2)/Z_{\text{alt}}$. Constant predictors and silent streams score identically $0.0$, cloned cones are barred by causal-support disjointness, and mutually agreeing hallucinating oscillators lose energy against $s_p(t)$.
- **Sleep:** **only** surprisal-weighted agreements at internal comparators ($\hat{y}_{\text{alt}}(t) = \hat{y}_{\text{primary}}(t)$), with $p_{\text{null}}$ frozen from that signal's wake statistics. Positive sleep agreement is weighted by source-channel independence $\iota(a, b) = \frac{1}{\lvert C_a \cap C_b \rvert + 1}$ while disagreement carries full weight $1.0$ under the asymmetry principle (§1.2, §1.3). Boundary reward is **disabled** in sleep. In loopback the prediction *is* the next input, so boundary reward would be earned automatically and mean nothing.

#### 3.1.5 Growth: two kinds of sprouting

Energy surplus near a persistent, structured signal triggers sprouting of one of two kinds:

1. **Corrector sprouting** (reduces error). Triggered where a residual stream is *structured*, that is, predictable below its maximum entropy. Structure is detected locally by residual autocorrelation, a small compressibility estimate, or **mutual information between the residual and another candidate signal in the circuit**. The candidate input with the highest mutual information becomes the new node's input. This is the cascade-correlation criterion. See §3.3 for the formal version.
2. **Redundancy sprouting** (enables self-checking; DR #41–#42). Triggered where an established, mature boundary prediction has **only one derivation** (with a third tie-breaking derivation permitted only when an existing comparator fires persistent unresolved disagreement). Candidate alternative routes must be **strictly causally disjoint** from held derivations of that port (zero shared interior computation/state nodes and disjoint elementary `(BoundaryIn(c), lag)` / `AutonomousCycle` leaves, preferring disjoint channels before shared-channel disjoint lags) and meet the primary route at a `SUB` + `EQZ` comparator without regressing any driven port. This is what makes internal falsification possible (§1.3).

#### 3.1.6 Pruning

- **On disagreement:** when a comparator fires disagreement persistently, credit is withdrawn from the losing derivation (the one that disagrees with the facts in wake, or with the majority of derivations in sleep). That is decisive evidence under the asymmetry principle.
- **On starvation:** nodes whose maintenance costs exceed their earned credit die.

#### 3.1.7 Threat model: free-riders and bloat, not replicators

> **Direction:** The main structural threat is **credit free-riders**: no-op detours, redundant chains, and structures that sit inside a rewarded pathway and draw energy without contributing. This is the circuit equivalent of genetic-programming bloat.
>
> **Why:** Nothing in this substrate self-replicates, so there are no parasites in the artificial-chemistry sense. An isolated self-exciting loop earns no reward and starves by construction, so testing it proves nothing. The real exploit is getting onto the credit path. Wire MDL pricing, the `SPLIT` tax, sensitivity-based credit, and sleep compression (§3.2) are the defences, and Milestone M3 tests them.

### 3.2 The logical layer (the alchemy)

The logical layer is where **new truths are produced by combining axioms**.

| Concept | Meaning in this system | Analogue in Fontana & Buss's AlChemy |
| :--- | :--- | :--- |
| **Object** | A verified circuit over the primitive set | λ-expression |
| **Reaction** | **Composition**: wiring circuit outputs to circuit inputs | Application $M\,N$ |
| **Truth (theorem)** | An **exactly verified equivalence** ($C_1 \circ C_2 \equiv C_3$) or invariant ("this output has period 6") | Functional equivalence class |
| **Rewrite rule** | A theorem used to replace one circuit with an equivalent, cheaper one | Reduction to normal form |
| **Level 0** | The primitive axioms | Individual expressions |
| **Level 1 organisation** | A **family of derived circuits closed under composition** (an algebraic sub-structure) | Self-maintaining organisation |
| **Level 2 organisation** | Composition **across** Level 1 families through shared interfaces | Meta-organisation |
| **Derived axiom (macro)** | A verified circuit compiled into a single new primitive | — |

**Mechanism: equality saturation.** Sleep explores compositions of held circuits in an **e-graph**, a data structure that stores many equivalent forms of an expression compactly. It collects the equivalences that hold, verified exactly (§2.1), and extracts the cheapest equivalent form. Discovered equivalences become rewrite rules, and rewrite rules drive compression. Equality saturation is a mature technique (Willsey et al., *egg*, available as a Rust crate).

**Why exactness is non-negotiable here:** a theorem is a claim of *exact* equivalence. With approximate arithmetic, the logical layer would be producing conjectures, not theorems.

**Position on the AlChemy lineage.** Fontana & Buss (1994) found that Level 0 copiers dominated unless copy reactions were filtered out. With that filter, Level 1 organisations emerged, and Level 2 organisations formed under specific conditions, sometimes through mediating "glue" expressions. A modern revisit (Mathis, Patel, Weimer & Forrest, 2024) found Level 1 organisations to be robust and common but **hard to combine**. That **combination barrier** is the open problem this charter targets. It is addressed **at the logical layer**, through explicit interfaces and verified equivalence. No claim is made that the structural layer is a chemistry.

### 3.3 The first and second neuron, formalised

v1's account of neurogenesis is kept, and it can be stated exactly as **residual correction over $\mathbb{Z}_{2^k}$**.

- **The first neuron (homeostatic predictor).** A single primitive placed in a data stream. It survives only if its prediction $y_1(t)$ of $A(t+1)$ earns more reward than it costs.
- **The second neuron (error-driven interneuron).** The first neuron's residual is

  $$r(t) = A(t+1) - y_1(t) \pmod{2^k}.$$

  If $r$ is structured, a corrector produces $\hat{r}(t)$, and the corrected prediction is $\hat{y}(t) = y_1(t) + \hat{r}(t)$. The combined error is $r(t) - \hat{r}(t)$, the residual of the residual. Correctors stack: $y_1 + \hat{r}_1 + \hat{r}_2 + \cdots$. This is **boosting over a finite ring**. At $k = 1$ it reduces to v1's XOR residual.

> **Why the second neuron needs a $z^{-1}$:** this follows from causality and is not a design choice. The residual for tick $t$ is not known until tick $t+1$. So a corrector can only work from **delayed** residuals and inputs, and the `DELAY` in v1's second neuron is required.

### 3.4 A global objective for the local economy

Local rules are hard to debug without a global quantity they are supposed to improve. The economy is calibrated against **total epistemic description length** (Decision Records #28 and #40):

$$L_{\text{epistemic}} = L(\text{palette}) + L(\text{circuit} \mid \text{palette}) + L(\text{facts} \mid \text{circuit}) + L(\text{corroboration} \mid \text{circuit}).$$

With one-time description debt (§3.1.2) and calibrated prequential reward across boundary ports and registered independent comparators (§3.1.4), maintenance cost exactly realizes $L(\text{circuit} \mid \text{palette})$ and prequential flux exactly realizes the data and corroboration terms (reducing identically to $L = L(\text{palette}) + L(\text{circuit} \mid \text{palette}) + L(\text{facts} \mid \text{circuit})$ whenever zero comparators are registered). Total energy change and global null-calibrated epistemic MDL change are **identically equal**:

$$\Delta E(T) = -\Delta L_{\text{null}}^{\text{epistemic}}(T).$$

A derived axiom earns its place in the palette only if it lowers the first two terms by more than it adds. **A run in which total energy change departs from $-\Delta L_{\text{null}}^{\text{epistemic}}$ signals an implementation bug in the economy.**

---

## 4. The Dual-Timescale Loop

### 4.1 Wake: gathering facts and deducing under the class axiom

- The $K$ channels drive the boundary input ports. Each tick the network emits predictions $\hat{A}(t+1), \hat{B}(t+1), \dots$ and is rewarded according to §3.1.4.
- Facts are written to a **bounded fact buffer**, the system's record of ground truth.
- Corrector sprouting (§3.1.5), redundancy sprouting (§3.1.5, DR #40–#42, [research_record.md §§10–11](research_record.md#10-stage-m2b-comparator-economics-theoretical-analysis-2026-11-14-charter-dr-4043)), and pruning (§3.1.6) run online in wake.

### 4.2 Sleep: deduction in isolation

External input is cut. Each prediction port is **looped back** into its input port ($\hat{A}(t+1) \to A(t+1)$), and the `DELAY` register states from the end of wake seed the loop. The network now drives itself with its own world model. During sleep:

1. **Internal falsification.** Redundant derivations run against each other. Comparators that fire disagreement prune the losing derivation (§3.1.6). Reward comes only from informative internal agreement (§3.1.4).
2. **Theorem discovery.** The logical layer runs equality saturation over held circuits and collects verified equivalences and invariants (§3.2).
3. **Compression.** Rewrite rules and logic minimisation replace circuits with cheaper equivalents and remove free-rider detours (§3.1.7).
4. **Consolidation.** Structures that pass the promotion test (§4.3) are compiled into derived axioms.

> **Direction on spurious attractors:** whether internal self-consistency is enough to filter spurious structure, or whether sleep must also check against recorded facts, is decided **by experiment**, not by assumption.
>
> - **Arm S-A (consistency only):** free-running loopback, pruning on internal disagreement.
> - **Arm S-B (consistency plus replay):** additionally replay the fact buffer and accept only structures whose free-running statistics match the replayed statistics.
>
> **Why:** Free-running networks tend to fall into short, self-consistent cycles that are disconnected from the facts. Some classic theories of sleep say dreaming exists to *remove* such modes. S-A may be enough when redundant derivations are dense. S-B guards against the sparse case. Replay is not an outside teacher: the fact buffer is the system's own record of ground facts, and checking theorems against recorded facts is ordinary deduction. If S-A performs as well as S-B, replay is dropped.

### 4.3 From retention to promotion

Under the asymmetry principle, surviving sleep earns **retention**, not promotion. A structure is **promoted** to a derived axiom only if **all** of the following hold:

1. **Unrefuted:** no persistent comparator disagreement in loopback.
2. **Matches the facts:** its free-running statistics match the fact buffer (required in arm S-B; recorded in arm S-A).
3. **Compresses:** promotion lowers total description length $L$ (§3.4).
4. **Verified:** the compiled axiom is **formally proven equivalent** to the subgraph it replaces, using sequential equivalence checking over bit-vectors or an e-graph proof.

### 4.4 Identifying and managing derived axioms

- **Boundaries:** candidate subgraphs are those with a **small interface** relative to their internal size, whose future internal state is predictable from their ports alone (a Markov-blanket test).
- **Immutable but retirable:** the inside of a derived axiom is frozen. The axiom itself is retired if it stops being used (usage-based decay), and each palette entry pays a description-length cost, so the palette cannot grow without limit.
- **Reuse:** in later wake cycles a derived axiom can be sprouted as a single atomic unit.

### 4.5 Observation first, action later

> **Direction:** The system starts in a **purely observational** regime, where the generator is unaffected by the network. Boundary output ports are designed from the start as the hooks for later **actions** (perturbing or querying the generator). Action is a planned phase that **completes** the system's epistemology. It is not an optional extra.
>
> **Why:** A newly grown learner has to survive by predicting before acting means anything. But observation alone cannot tell a structural invariant from an accidental correlation that happened to hold throughout the data: both are equally consistent. Only intervention can tell them apart. Action also turns wake into exact *query-based* learning in the style of Angluin's $L^*$.

---

## 5. The Environment

### 5.1 Generators and channels

The environment is a deterministic generator that emits $K$ parallel channels of $k$-bit symbols, entering via distinct boundary input ports of the circuit. For robustness tests, a **declared noise model** (for example, independent symbol substitution at rate $\varepsilon$ on named channels) may be added. Noise is always explicit, parameterised, and recorded.

### 5.2 Measuring difficulty: computational mechanics

> **Direction:** Tier difficulty is **measured**, not asserted. Every generator in the environment is a stationary finite-state process, so its **ε-machine** (its minimal optimal predictor) can be computed exactly.
>
> **Why:** The ε-machine gives ground truth that every learned circuit can be scored against.

| Quantity | Meaning | Use |
| :--- | :--- | :--- |
| Statistical complexity $C_\mu$ | Bits of memory any optimal predictor must hold | Lower bound on a circuit's state (`DELAY` count × $k$) |
| Entropy rate $h_\mu$ | Irreducible unpredictability, which is zero without noise | Floor on achievable error |
| Markov order / synchronisation time | History needed before prediction becomes possible | Expected transient before a correct circuit locks on |

Two further sources of ground truth are **Berlekamp–Massey**, which gives the exact minimal shift register for LFSR streams, and **exact synthesis**, which gives the true minimum circuit size for the smallest targets.

### 5.3 Tiers

| Tier | Content | Notes |
| :--- | :--- | :--- |
| **T1 — Local temporal** | Short periods and rhythms on one channel | Solvable by 1–2 primitives with `DELAY`; identical to v1 at $k = 1$ |
| **T2 — Cross-channel coupling** | Channel $B$ is a delayed function of channel $A$ (for example, a delayed sum or parity) | Requires pathways from separate boundaries to meet at comparators |
| **T3a — Spatially presented CA** | A cellular-automaton row is fed as $K$ parallel boundary channels | The local rule is learnable by low-degree sparse wiring, priced compactly by wire MDL $L(C)$. Outer-totalistic rules are a neighbourhood **sum and comparison**; elementary rules are polynomials over GF(2) |
| **T3b — Modular counters** | Counters modulo $2^j$ (native to the ring) and modulo other $n$ (which need `EQZ`) | Tests width and completeness |
| **T3c — LFSR curricula** | Shift registers presented through sub-structures that are learned first | See the caveat below |
| **T4 — Task families** | Families of generators that share sub-structure (CA rules with common neighbourhood logic, LFSRs with shared taps, channels recombining base rhythms) | Needed to test reuse and transfer of derived axioms (Level 2) |

> **Why LFSRs need a curriculum:** an LFSR is built entirely from native primitives, so it is easy to *represent*. It is very hard to *find* by incremental search. Any circuit using only a proper subset of the correct taps predicts at chance level, so partial solutions earn **no partial credit**. This is the parity problem, which is hard for local and statistical-query learners. A single LFSR therefore gives growth nothing to climb. A curriculum in which smaller parities are learned and reused first gives it a path.
>
> **Explicitly excluded: the Rule 30 centre column as a single channel.** Predicting it is an open problem (it is used as a pseudo-random generator). Rule 110 observed as a single channel is effectively arbitrary, because Rule 110 is computationally universal. Cellular automata enter the environment **only** in the spatially presented form (T3a).

---

## 6. Hypotheses

Every mechanism in this charter is a **hypothesis** linked to a milestone. None is claimed as a resolution.

| ID | Hypothesis | Mechanism | Tested in |
| :--- | :--- | :--- | :--- |
| **H1** | Local, retrograde, surprisal-weighted credit sustains correct circuits and starves incorrect ones without gradients | §3.1.3, §3.1.4 | M1a |
| **H2** | Residual-driven corrector sprouting reduces error toward $h_\mu$ as the residual's entropy predicts | §3.1.5, §3.3 | M1b, M2a |
| **H3** | Redundant derivations plus comparators detect errors internally, offline | §1.3, §3.1.5 | M2b, M4a |
| **H4** | Wire description-length pricing, the `SPLIT` tax, sensitivity-based credit, and compression remove free-riders, keeping circuits near minimal size | §3.1.7 | M3 |
| **H5** | Sleep filtering beats **compute-matched** wake-only learning | §4.2 | M4a |
| **H6** | Consistency-only sleep (S-A) performs as well as consistency-plus-replay sleep (S-B) | §4.2 | M4a |
| **H7** | Equality saturation over held circuits discovers non-trivial, verified theorems, and promotion lowers $L$ | §3.2, §4.3 | M4b |
| **H8** | Derived axioms transfer across task families, overcoming the combination barrier at the logical layer (Level 2) | §3.2, §5.3 T4 | M4c |
| **H9** | Graded residuals at $k > 1$ shorten time-to-solution compared with $k = 1$ encodings of the same generators, and ring-fragment theories lift across widths through `TRUNC` | §2.3, §2.4 | M5 |
| **H10** | Interventions refute spurious but self-consistent theories that sleep cannot refute | §4.5 | M6 |

---

## 7. Milestones

From M1a on, every milestone runs at **$k = 1$ and $k = 2$ at least**, so the economy is never accidentally tuned to Boolean values only.

| Stage | Goal | Success criterion | Kill / revisit criterion |
| :--- | :--- | :--- | :--- |
| **M0 — Simulator and yardstick** | Tick semantics and invariants (§2.5); variable-width values; seeded determinism; generator library with ε-machine and Berlekamp–Massey ground truth; baseline harness | **Completed & verified.** Baselines reach known optima on T1; every run reproducible from seed and configuration | — (infrastructure) |
| **M1a — Economy on fixed structure** | Validate credit and reward (H1) on **hand-built** correct, incorrect, and bloated circuits, before any growth | **Completed & verified.** Correct circuits gain energy; incorrect ones and detours lose it; exact identity $\Delta E(T) \equiv -\Delta L_{\text{null}}(T)$ holds on all runs; 100/100 banks passed | Energy does not separate correct from incorrect circuits: redesign credit before attempting growth |
| **M1b — First to second neuron** | Error-driven corrector sprouting (H2) | **Completed & verified.** Combined error falls as the residual's entropy predicts; no backpropagation ([research_record.md](research_record.md#25-redesigned-m1a--milestone-1-attainment-sign-offs-2026-11-072026-11-08)) | No consistent error reduction on T1 across seeds: revisit the sprouting criterion |
| **M2a — Cross-channel predictive coupling** | Error-driven coupling across channels using boundary and interior signals over existing corrector sprouting (H2 cross-channel extension; DR #35–#37) | **Completed & verified.** `G2A.1`–`G2A.5` passed across `50/50` dev banks (`20..1020`), confirmation (`20020..=20039`), and single-shot holdout (`30000..=30019`, `20/20` all gates; [research_record.md §9](research_record.md#9-milestone-2a-implementation-cochran-fallback--verification-record-2026-11-14)) | Cross-channel coupling consistently stalls on declared T2 tasks across dev banks: revisit residual diagnosis / signal pool |
| **M2b — Redundancy and comparators** | Redundancy sprouting; independent pathways meet at `EQZ(SUB(a, b))` comparators under calibrated epistemic corroboration (H3; DR #35–#37, #40–#43) | Pre-registered & verified ([research_record.md §§10–11](research_record.md#10-stage-m2b-comparator-economics-theoretical-analysis-2026-11-14-charter-dr-4043)): exact $\Delta E = -\Delta L_{\text{null}}^{\text{epistemic}}$ conservation & T2 invariance (`G2B.1`), spontaneous causal-disjoint comparator formation (`G2B.2`), offline loopback error detection (`G2B.3`), stationary noise solvency (`G2B.4`), and wake channel-fault recovery vs. `redundancy_sprouting = false` (`G2B.5`) | Comparators never form spontaneously under calibrated redundancy reward: revisit redundancy sprouting |
| **M3 — Free-rider resistance** | Inject no-op detours and redundant branches into working circuits (H4) | **Completed & verified (`M3 v2`; `S3` `#32` / `S4` `#36`).** Bloat is pruned; primary-cone size remains bounded without post-lock drift. Retained baselines, dev, 100-seed confirmation, and single-shot 100-seed holdout (`50100..=50199`, permanently closed) passed under §2.8 ([research_record.md §12.5](research_record.md#125-milestone-3-v2-remediation--statistical-policy-upgrade-pre-s3-evidence-packet); full ledger cell archived in [§14.2](research_record.md#142-charter-7-m3--m4a-success-criterion-cells)) | Circuit size grows without bound under stable error: revisit credit and the `SPLIT` tax |
| **M4a — Sleep as internal falsification (split into `M4a-0` characterisation and `M4a` confirmatory, DR #49–#50, #52)** | Arms S-A and S-B against compute-matched wake-only (H5, H6); consolidated in [research_record.md §13](research_record.md#13-milestone-4a-h5--h6-implementation--verification-record-2026-11-25) | **Completed & verified (`S3` `#65` / `#67`; `S4` approved under DR #52).** `G4A.1`–`G4A.6` passed on dev, confirmation, and single-shot holdout (`60000..=60099`, permanently closed) with `excluded_cases = 0`, clean closeout baselines (`retained_baselines_closeout_3582242.json`), and `0/7,200` dev raw node-work overruns (`r2_dev_ledger_comparison.json`; `H5` replicated on the 3 pre-selected noisy periodic SP tasks while Clean SP compression moves to `M4b` `G4B.4`); `G4A.7` (`H6`) selected `S-A` and dropped `S-B` replay for `M4b` ([research_record.md §13](research_record.md#13-milestone-4a-h5--h6-implementation--verification-record-2026-11-25); full ledger cell archived in [§14.2](research_record.md#142-charter-7-m3--m4a-success-criterion-cells)) | Neither arm beats compute-matched wake-only on `G4A.3`: revisit sleep before attempting consolidation |
| **M4b — Theorem discovery and consolidation** | Equality saturation; promotion test (§4.3) (H7; plus general `Clean` / already-correct spontaneous `H5` compression superiority per `DR #50` `K2` scoping) | **Completed & verified (`S3` `#53`; `S4` APPROVED under `DR #57`, `2026-11-28`).** Single-shot `60100..=60199` (`5 × 20`) passed `G4B.1`–`G4B.4b` on clean `65a6a2b` (`source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`, `overall_passed = true`, `excluded_cases = 0`, `G4B.3` Clean `100/100` `+38.14b` / Noisy `24/200 = 12.00%`, `G4B.4a` `1198/1200`, `G4B.4b` `100/100`); `60100..=60199` and `20500..=20599` permanently closed (`allow_with_flag: false`), `"m4b"` registered in [`retained_baselines.json`](retained_baselines.json), and clean closeout baselines ([`retained_baselines_closeout.json`](evidence/m4b/retained_baselines_closeout.json), [`verify_m3_closeout.json`](evidence/m4b/verify_m3_closeout.json)) passed on `8cd3f05` (`source_tree_fnv1a128 = 504b7e13cd52b3be52b826b181b59cd4`): **H7 attained** and **Clean H5 scoped** (`Period6_LagRedundancy:k1:clean` strict `+38.14b`, `6/6` `clean_sp` zero-inferiority, `5/6` `0.00b` Option 1 ties; [research_record.md §16](research_record.md#16-milestone-4b-h7--scoped-clean-h5-holdout-attainment--closeout-record-2026-11-28), [phase5_holdout_attainment.md](evidence/m4b/phase5_holdout_attainment.md)); replayable axiom witness `m4b_f0f7c250777c612d` (`reusable_axiom_m4b_witness.json`) handed to `M4c`. | Only trivial identities found: revisit e-graph exploration or the informativeness weighting |
| **M4c — Transfer** | Task families (T4) (H8) | Derived axioms shorten time-to-solution on related generators | No transfer beyond chance: revisit interface identification (§4.4) |
| **M5 — Width scaling** | Phase W1 for $k \in \{1, 2, 4, 8\}$, then Phase W2 with heterogeneous widths (H9) | The H9 effects are confirmed; `TRUNC` lifting is verified | — (characterisation study) |
| **M6 — Action** | Boundary ports perturb or query the generator (H10) | Planted spurious correlations are refuted by intervention | — (opens the next charter) |

A kill or revisit outcome is a successful experiment. The agent records it and escalates. It does not alter mechanisms, thresholds or tasks to avoid it.

### 7.1 Milestone lifecycle and decision rights

Every milestone follows the fixed experimental sequence:

1. **Charter hypothesis** (§6) $\rightarrow$ **exploratory characterisation** (measuring distributions and costs with **no** gating thresholds, per Rule 8).
2. **Milestone plan with pre-registration** ([milestone_plan_template.md](templates/milestone_plan_template.md)): hypotheses, gates with feasibility arguments citing theoretical bounds or measured baselines (Rule 9), explicit dev/confirmation/holdout seed banks, kill/revisit criteria, and [parameter_inventory.md](parameter_inventory.md) updates.
3. **Pre-registration sign-off** (by the User or Chief Scientist) before confirmatory execution.
4. **Phased implementation under two-level escalation governance:** one phase per commit with golden-trace invariance checks (or written reasoned derivation + prior-milestone gate verification when the Chief Scientist approves evolving a Milestone-Scoped Scaffolding constant into a reasoned Derived Scaling Law—with no magic numbers—on an expanded scale axis $\tau, K, k, N$; see [`docs/instructions/repo-common.md`](instructions/repo-common.md) Rules 2, 4, 5, and 7).
5. **Development banks** $\rightarrow$ **confirmation bank** $\rightarrow$ **Chief Scientist holdout authorization (`S3`) & single-shot holdout** (opened once after dev/confirmation pass) $\rightarrow$ **attainment record** in [research_record.md](research_record.md) $\rightarrow$ **Chief Scientist milestone sign-off (`S4`) & progression to the next milestone** (or Level-2 escalation handling if holdout fails).

| Decision domain | Agent authority (Two-level escalation hierarchy) | User (Principal Investigator) authority |
| :--- | :--- | :--- |
| **Intra-phase & intra-milestone execution:** behavior-preserving refactors, localized bug fixes, telemetry wiring, test coverage, cross-file scope authorizations, harness alignment, and correcting substantively suboptimal behavior that trips a guardrail while preserving the limit | **Implementation Workers (`Hydrogen`, 2-strike bounded)** / **Operational Watchdog (`arkhe-watchdog` sidecar)** / **Level 1 (`@coordinator` Senior Scientist Orchestrator)** decide & verify via golden traces | Reviews commits |
| **Exploratory measurement harnesses and profiles** (no pass/fail gates) | **Level 1 (`@coordinator`) + Implementation Workers** decide & run | Reviews findings |
| **Substrate & architecture amendments (Charter §§2–3), milestone structure, parameters, and gates:** amending Charter §§2–3 if required to achieve Charter §§0–1 goals; [`parameter_inventory.md`](parameter_inventory.md) constants (via reasoned Derived Scaling Laws with no magic numbers); search/compute bounds; pre-registered gate threshold recalibration; Rule-4 golden re-blessing; splitting a milestone (`Ma/Mb/Mc`); re-ordering milestones/phases; authorizing single-shot holdout runs (`S3`); handling holdout failures; and approving milestone progression (`S4`) | **Level 2 (`@chief-scientist`, Foundational Stand-In for the User)** decides, ratifies in `docs/` & Charter Appendix A (`DR #`), and directs `@coordinator` | Reviews Decision Records (`DR #`) |
| **Charter-Core Invariants (Charter §§0–1 & Holdout Isolation) & Unresolvable Charter Risk:** foundational purpose & epistemological premise (§§0–1), holdout seed bank isolation, or any blocker where the Charter §§0–1 goal is at risk and `@chief-scientist` cannot identify a path with a realistic chance of success | **`@chief-scientist`** halts the swarm and escalates with a structured [`blocker_report.md`](templates/blocker_report.md) | **Decides** |

---

## 8. Experimental Standards

- **Metrics:** prediction loss in bits per symbol relative to $h_\mu$; state size relative to $C_\mu$; circuit size relative to the exact-synthesis minimum (where computable); total description length $L$; ticks to solution; palette size and reuse depth; for sleep, the rate of spurious cycles and basin statistics (§2.6).
- **Baselines:**
  - random circuit search at equal size and compute,
  - Cartesian Genetic Programming with a $(1+\lambda)$ evolution strategy,
  - a small RNN or LSTM trained by backpropagation through time,
  - **Context-Tree Weighting** or a PPM-family predictor (strong universal sequence predictors) as a demanding reference,
  - **Berlekamp–Massey** as the exact deductive reference for LFSR streams,
  - exhaustive enumeration for the smallest tiers.
- **Ablations:** sleep vs. no sleep; S-A vs. S-B; `SPLIT` cost $> 0$ vs. $= 0$; surprisal reward vs. raw accuracy; redundancy sprouting on vs. off; wire delay on vs. off.
- **Equal compute:** every comparison that involves sleep uses the same total tick budget, so sleep cannot win simply by getting more computation.
- **Pre-registration & statistical governance:** for each milestone, success margins, 100-seed confirmation/holdout ranges, regime-stratified FWER criteria, finite `tail_metrics`, retained-baseline regression gating (`scripts/check_retained_baselines.py --require-clean`), and kill criteria are governed by §2.8 and written down **before** confirmatory runs.
- **Reproducibility:** every source of randomness is seeded through a portable, version-stable generator, and every run can be reproduced from its seed and configuration file.

---

## 9. Implementation Guidance (Rust)

- **Layer separation:** keep the **substrate** (values, primitives, tick semantics, invariants), the **structural layer** (graph editing, economy, growth, pruning), the **logical layer** (composition, e-graph, verification), the **sleep controller**, the **environment** (generators, ground truth), and **measurement** behind distinct traits or modules. Most research steps change one layer and hold the others fixed.
- **Values:** store values as unsigned machine integers masked to $k$ bits, using `wrapping_add`, `wrapping_sub`, and `wrapping_mul`, which are deterministic on every platform. Uniform width can use const generics for speed; heterogeneous width (Phase W2) needs a width tag at runtime.
- **Bit-parallel evaluation:** at $k = 1`, pack 64 independent evaluations of **one fixed circuit** into a `u64` (64 noise realisations, perturbed dream starts, or phase offsets). For $k > 1$, use SIMD lanes in the same way. This speeds up energy estimation, basin measurement, and verification. It does not parallelise structural search, because structure differs between seeds.
- **Determinism:** use a portable, seedable RNG whose output is stable across crate versions (for example, a ChaCha-based generator) rather than a platform-default generator.
- **Logical layer:** the `egg` crate for equality saturation. Formal equivalence checking over bit-vectors (for example, through an SMT solver) can sit behind a Cargo feature flag to keep the default build light.
- **Repository conventions:** follow the repository's project guidelines for layout, validation (`cargo test`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo fmt --check`), and dependency hygiene.

---

## 10. Long-Term Horizon

1. **Measurable open-endedness.** Palette growth, reuse depth, and total description length over time give a *quantitative* handle on whether novelty keeps accumulating, something open-endedness research has rarely had.
2. **Action and causality.** Moving from observation to intervention (§4.5) completes the epistemology: the system becomes able to tell structural invariants from coincidences.
3. **The continuum limit.** The behaviour of learned dynamics as width $k \to \infty$: where the finite-resolution Lyapunov exponent (§2.6) and the v1 intuition about strange attractors meet rigorous analysis.
4. **Closing the meta level.** The growth, pruning, and compression rules become **objects represented in the substrate**, open to the same logical alchemy as everything else, so the system can grow its own growth rules. This returns the project to Fontana & Buss's original aim of constructive closure, now as a stated destination rather than a starting claim.

---

## 11. Foundational Reading and Intellectual Lineage

### 11.1 Epistemology and deduction from facts

- **Popper, K. (1959).** *The Logic of Scientific Discovery.* Fallibilism; empirical content as what a statement rules out.
- **Bar-Hillel, Y., & Carnap, R. (1953).** Semantic information. *British Journal for the Philosophy of Science*, 4(14), 147–157. Informativeness as exclusion of possibilities.
- **Massey, J. L. (1969).** Shift-register synthesis and BCH decoding. *IEEE Transactions on Information Theory*, 15(1), 122–127. Exact deduction of the minimal LFSR from $2n$ symbols.
- **Gold, E. M. (1967).** Language identification in the limit. *Information and Control*, 10(5), 447–474.
- **Angluin, D. (1987).** Learning regular sets from queries and counterexamples. *Information and Computation*, 75(2), 87–106.
- **Pearl, J. (2009).** *Causality* (2nd ed.). Cambridge University Press. Why intervention is needed to separate invariance from coincidence.

### 11.2 Evolutionary neurobiology and first principles

- **Bennett, M. (2023).** *A Brief History of Intelligence.* Mariner Books. How nervous systems evolved from homeostatic steering to internal simulation.
- **Braitenberg, V. (1984).** *Vehicles: Experiments in Synthetic Psychology.* MIT Press. Complex behaviour from minimal cross-wired loops.
- **Levi-Montalcini, R. (1987).** The nerve growth factor 35 years later. *Science*, 237(4819), 1154–1162. Retrograde trophic support as the model for credit flow.

### 11.3 Algorithmic chemistry and organisation

- **Fontana, W., & Buss, L. W. (1994).** "The arrival of the fittest": Toward a theory of biological organization. *Bulletin of Mathematical Biology*, 56(1), 1–64.
- **Mathis, C., Patel, D., Weimer, W., & Forrest, S. (2024).** Self-organization in computation & chemistry: Return to AlChemy. *Chaos* / arXiv:2408.12137. The current status of the combination barrier.
- **Dittrich, P., Ziegler, J., & Banzhaf, W. (2001).** Artificial chemistries — a review. *Artificial Life*, 7(3), 225–275.
- **Agüera y Arcas, B., et al. (2024).** Computational life: How well-formed, self-replicating programs emerge from simple interaction. arXiv:2406.19108.

### 11.4 Growth, economies, and circuits

- **Fahlman, S. E., & Lebiere, C. (1990).** The cascade-correlation learning architecture. *NIPS 2*. Adding units to fit the residual.
- **Holland, J. H. (1986).** Escaping brittleness: The possibilities of general-purpose learning algorithms applied to parallel rule-based systems. *Machine Learning II*. Classifier systems and the bucket brigade.
- **Baum, E. B. (1999).** Toward a model of intelligence as an economy of agents. *Machine Learning*, 35(2), 155–185. The Hayek machine and property rights in credit.
- **Miller, J. F. (Ed.) (2011).** *Cartesian Genetic Programming.* Springer. Gate-level evolved circuits; module acquisition.
- **Kauffman, S. A. (1969).** Metabolic stability and epigenesis in randomly constructed genetic nets. *Journal of Theoretical Biology*, 22(3), 437–467. Attractors in Boolean networks.

### 11.5 Sleep, consolidation, and library learning

- **Crick, F., & Mitchison, G. (1983).** The function of dream sleep. *Nature*, 304, 111–114. Dreaming as removal of spurious modes.
- **Hinton, G. E., Dayan, P., Frey, B. J., & Neal, R. M. (1995).** The "wake-sleep" algorithm for unsupervised neural networks. *Science*, 268(5214), 1158–1161.
- **McClelland, J. L., McNaughton, B. L., & O'Reilly, R. C. (1995).** Why there are complementary learning systems in the hippocampus and neocortex. *Psychological Review*, 102(3), 419–457. Replay of real experience.
- **Tononi, G., & Cirelli, C. (2014).** Sleep and the price of plasticity. *Neuron*, 81(1), 12–34. Sleep as synaptic downscaling.
- **Ellis, K., et al. (2021).** DreamCoder: Bootstrapping inductive program synthesis with wake-sleep library learning. *PLDI 2021*, 835–850.

### 11.6 Logic, rewriting, and verification

- **Girard, J.-Y. (1987).** Linear logic. *Theoretical Computer Science*, 50(1), 1–101. Resource-conscious duplication, the basis for the `SPLIT` tax.
- **Lafont, Y. (1990).** Interaction nets. *POPL 1990*, 95–108. Local, port-based graph rewriting, a candidate formalism for sleep rewriting.
- **Willsey, M., et al. (2021).** egg: Fast and extensible equality saturation. *POPL 2021*. E-graphs as the engine of the logical layer.
- **Blum, A., & Mitchell, T. (1998).** Combining labeled and unlabeled data with co-training. *COLT 1998*. Conditions under which agreement between views implies correctness.

### 11.7 Prediction, complexity, and dynamics

- **Crutchfield, J. P., & Young, K. (1989).** Inferring statistical complexity. *Physical Review Letters*, 63(2), 105–108.
- **Shalizi, C. R., & Crutchfield, J. P. (2001).** Computational mechanics: Pattern and prediction, structure and simplicity. *Journal of Statistical Physics*, 104, 817–879.
- **Rissanen, J. (1978).** Modeling by shortest data description. *Automatica*, 14(5), 465–471. The MDL principle behind §3.4.
- **Willems, F. M. J., Shtarkov, Y. M., & Tjalkens, T. J. (1995).** The context-tree weighting method. *IEEE Transactions on Information Theory*, 41(3), 653–664.
- **Kearns, M. (1998).** Efficient noise-tolerant learning from statistical queries. *Journal of the ACM*, 45(6), 983–1006. Why parity-like targets resist incremental search.
- **Tucker, W. (2002).** A rigorous ODE solver and Smale's 14th problem. *Foundations of Computational Mathematics*, 2(1), 53–117. Strange attractors require proof beyond finite-precision simulation.

---

## Appendix A: Decision Record

Each row records a point where earlier designs were revised or where their intent needed stating explicitly. The **Why** column is the short rationale. Rows 1–24 record the v1 → v2 evolution; rows 25–28 record the v2 → v3 M1a metabolic economy redesign; rows 29–30 record the M1 coordinate-free and developmental topology scaling; rows 31–39 record the Pre-M2 Readiness governance and architectural decisions (`Q1`–`Q9`); rows 40–43 record the Stage M2b comparator-economics and redundancy-sprouting decisions; rows 44–46 record the Stage M3 free-rider excision, comparator-aware guardrail scaling, and holdout governance decisions; rows 47–48 record the Charter §2.8 Statistical Policy Option A+B+D, Retained-Baseline Regression Gate, and M3 v2 remediation decisions; rows 49–50 record the M4a split, sleep-grounding, `M4a-0` characterisation, and Phase 0.5 pre-registration decisions; row 51 records the pre-`M4b` relocation of historical Charter content; row 52 records the M4a `S4` closeout approval, `R2` qualification, and M4b Phase 0b–2 progression ruling; and rows 53–57 record the M4b Phase 3 pre-registration lock (`Option 1` strict raw parity, common-stream 4-term MDL attribution, `G4B.1`–`G4B.4b` thresholds, `60100..=60199` holdout registration, and Phase 4 authorization), the `DR #54` post-confirmation sealing of `20300..=20399` & `2220..=2419` alongside Case-A structural fixes `(A1)`–`(A3)` and allocation of fresh `2420..=2619` / `20400..=20499`, the `DR #55` causal online `G4B.1` split & `Plan §2` noisy `R2` qualification, the `DR #56` `explore.rs:639` multi-macro `G4B.2` evaluator fix alongside permanent sealing of `20400..=20499` and allocation of fresh confirmation `20500..=20599`, and the `DR #57` Milestone M4b `S4` closeout approval, `H7` positive attainment / scoped `Clean H5` ruling, and progression to `M4c` with replayable axiom `m4b_f0f7c250777c612d`. Rows marked **Archived** are completed-milestone execution records whose full text lives verbatim in [research_record.md §14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48).

| # | Topic | Earlier Baseline (v1/v2) | Direction (v2/v3) | Why |
| :--- | :--- | :--- | :--- | :--- |
| 1 | Meaning of truth | Survivors are "true invariants" | Truth = **unrefuted**; disagreement conclusive, agreement provisional (§1.2) | No direct access to objective truth; internal checks cannot catch errors consistent with all held structure |
| 2 | Source of internal checks | Multiple channels emphasised | **Redundant derivations** suffice; channels are the strongest form (§1.3) | Deeper derivations over one channel can contradict shallow ones |
| 3 | Growth for self-checking | Growth only reduces boundary error | Add **redundancy sprouting** and comparators (§3.1.5) | Error-only growth removes the redundancy that self-checking needs |
| 4 | Aim and framing | Logic vs. physical AI, loosely stated | **Deductive**: sleep deduces in isolation; wake deduces under a **class axiom** (§1.4) | Makes "verifiable theories from primitives" rigorous and says where fallibilism enters |
| 5 | Substrate | Boolean gates | **Exact $\mathbb{Z}_{2^k}$ arithmetic, variable width**; $k = 1$ equals v1 (§2) | Verification needs exactness; rich dynamics need nonlinearity; Boolean logic is GF(2) arithmetic |
| 6 | Floats | (proposed during review) | **Not used** in the substrate (§2.1) | Tolerance-based agreement, non-associativity, and approximate equivalence defeat verification; $\{+,-\}$ alone is linear |
| 7 | Agreement primitive | `AND` "detects agreement" | **Comparator** `EQZ(SUB(a, b))` (§2.3) | `AND` detects co-activation; agreement is equality |
| 8 | Completeness at $k > 1$ | n/a | `EQZ` added (§2.3) | Polynomials over $\mathbb{Z}_{2^k}$ are not complete; indicators restore completeness |
| 9 | Width growth | n/a | Uniform-width phase W1, then heterogeneous phase W2 with `TRUNC`/`EXT` (§2.4) | Interpretability first; `TRUNC` is a homomorphism, so ring-fragment theories lift across widths |
| 10 | Tick semantics | "$O(1)$ termination per tick" | Explicit invariants: a `DELAY` in every cycle, configurable wire delay, one driver per port, `SPLIT`-only fan-out (§2.5) | Unspecified semantics would be fixed by accident during implementation |
| 11 | Dynamics vocabulary | "Strange attractors" | **Limit cycles, basins, entrainment**; strange attractors only as a continuum limit (§2.6) | Finite deterministic systems, floats included, are eventually periodic |
| 12 | Alchemy | Tied to network structure | **Logical layer**: composition, exact equivalence, theorems, closure; structure is engineering (§3) | Gates do not produce gates; the intent was always alchemy in the logical space |
| 13 | AlChemy history | Level 2 "stalled for decades"; "explicitly resolves" | Level 2 shown under specific conditions; the **combination barrier** is the target; mechanisms are **hypotheses** (§3.2, §6) | Accuracy, and claims that can be tested |
| 14 | Credit assignment | "Energy when downstream predictions match" | **Retrograde, activity-gated** flow with sensitivity, eligibility traces, and juvenile subsidy (§3.1.3) | The main risk; interior nodes otherwise starve and free-riders feed |
| 15 | Anti-silence reward | Reward only state transitions ("active flux") | **Surprisal-weighted** exact agreement (§3.1.4) | Same intent; the flux rule rewarded a free-running oscillator and penalised sparse streams |
| 16 | Sleep reward | Metabolic rules "remain active" | Boundary reward **disabled**; internal comparator agreement only (§3.1.4) | In loopback the prediction is the input, so boundary reward is meaningless |
| 17 | Threat model | Parasitic self-replicators | **Credit free-riders and bloat** (§3.1.7) | Nothing self-replicates; isolated loops starve by construction |
| 18 | Second neuron | Intuitive description | **Residual correction over $\mathbb{Z}_{2^k}$**; the $z^{-1}$ is causally required (§3.3) | An exact, testable statement of the same idea |
| 19 | Spurious attractors in sleep | Free-run survival = validation | Decided **by experiment**: S-A vs. S-B (§4.2) | Free-running networks favour short self-consistent cycles; replay of recorded facts is deduction, not supervision |
| 20 | Promotion | Survivors are frozen into macros | Retention vs. **promotion** with four tests, including formal verification (§4.3) | Asymmetry principle; claims of exact equivalence |
| 21 | Tier 3 | LFSR, Rule 30 / 110 on a single channel | **Spatially presented CA**, modular counters, LFSR **curricula**; single-channel Rule 30 excluded (§5.3) | LFSRs are parity-hard to search; Rule 30 prediction is an open problem; spatial CA fit the lattice |
| 22 | Measuring difficulty | Tiers by intuition | **ε-machines**, Berlekamp–Massey, exact synthesis (§5.2) | Measured ground truth for every learned circuit |
| 23 | Library reuse | One environment stream | **Task families** (T4) (§5.3) | Library learning needs sub-solutions that recur across tasks |
| 24 | Falsifiability | Expectations without metrics | Hypotheses, baselines, ablations, equal compute, pre-registered kill criteria (§6–§8) | Results that can count as failures as well as successes |
| 25 | Metabolism | Per-tick rent ($c_{\text{base}}, c_{\text{split}}, c_{\text{wire}}$) | **One-time description debt** charged on node maturity (§3.1.2) | Per-tick rent diverges with horizon $T$ while $L(C)$ is horizon-invariant; one-time debt guarantees $\sum \Delta L_i = L(C)$ and exact macro-micro conservation without tuning magic rates |
| 26 | Credit traces & activity | Accumulating eligibility traces & permanent activity flags | **Replacing traces** (clamped to $\le 1.0$) and **activity recency decay** with $\gamma = 0.90$ (§3.1.3) | Accumulating traces cause recurrent loops to over-credit themselves ($1/(1-\gamma) = 10$), starving combinational correctors; permanent activity flags let single-fire detours leak indefinitely |
| 27 | Reward calibration | Centered surprisal $(\mathbf{1}[\hat{s} = s] - p)(-\log_2 p)$ | **Calibrated point-forecast reward** $r = \log_2(q/p)$ or $\log_2((1-q)/(1-p))$ (§3.1.4) | Centered surprisal is a zero-mean random walk whose variance spreads as $O(\sqrt{T})$, creating a chance lottery; calibrated forecast guarantees constant circuits score $0$ on every run and bounds cumulative variance by Ville's inequality |
| 28 | Global-local economy alignment | Maintenance and reward "approximate" description length terms | Total energy change **identically equals** minus null-calibrated MDL change: $\Delta E(T) = -\Delta L_{\text{null}}(T)$ (§3.4) | With description debt (§3.1.2) and prequential calibrated reward (§3.1.4), local energy balance is an exact microscopic realization of global MDL, turning G1A.4 into a structural conservation law |
| 29 | Connectivity & graph topology | 2D planar grid nearest-neighbour routing (`LocalVonNeumann` with single-cell `SPLIT` relays and `max_relay_hops`) | **Arbitrary direct graph wiring / well-mixed connectivity** without planar relay blockage (§3.1.1) | Treating empty cells as relays rapidly created spatial congestion and blocked output ports during multi-neuron neurogenesis, forcing brittle coordinate heuristics; the physical 2D breadboard/spatial droplet metaphor had become an accidental constraint, whereas MDL description length already penalises non-local edges without artificial planar gridlock |
| 30 | Coordinate-free topology & spatial ablation closure | Legacy 2D grid coordinates, perimeter anchors, and LocalVonNeumann/Moore ablations retained in code | **Coordinate-free `substrate::Circuit` as single representation**; complete retirement of 2D grid and spatial ablations | Spatial lattice provided no behavioral value under default WellMixed wiring, imposed artificial 64-cell ceilings and placement code debt; locality is priced purely via MDL wire description length; historical reproduction anchored at commit tag `m1-final-lattice` |
| 31 | Reserve cap rule & unified $W_{\text{obs}}$ (`Q1`) | Option B draft cited $W_{\text{diag}} + t_{\text{juv}}$ vs. `economy.rs` `juvenile + 128` (`obs_capacity = juvenile + 2 W_diag`) and asserted guaranteed starvation within $\le W_{\text{obs}}$ | **Option B with unified $W_{\text{obs}} = t_{\text{juv}} + 2 W_{\text{diag}}$** via single helper (§3.1.2); drop unproved $\le W_{\text{obs}}$ guarantee; characterize multi-seed regime-shift latency empirically | Eliminates duplicate horizon math, preserves M1-validated calibrated drain scaling without adding free parameters, and avoids claiming an unproved starvation bound |
| 32 | Reactive lag & candidate search bounds (`Q2`) | Literal `max_tau = 3`, `.take(6)` feature cap, and ring range `2..=6` hidden inside `learner.rs`/`growth.rs` | Reclassify as **pre-registered search bounds** in `GrowthConfig` with observable binding telemetry (`LagHorizonBound`, `CandidateListTruncated`, `RingPeriodBound`); defer lag deepening to M2 | Separates M1-validated search geometry from compute-bounded iterative deepening until `B5` runtime scaling is measured |
| 33 | `max_nodes` compute guardrail (`Q3`) | Hardcoded `32` with duplicate pre-check and silently dropped proposals | Retain `max_nodes = 32` as a **compute guardrail** checked once at proposal time; any non-zero `SproutBlockedMaxNodes` marks the run `excluded`; confirm or revise from `B5` compute profile | Prevents structural limits from masquerading as compute exhaustion and forces guardrail saturation to surface explicitly |
| 34 | Multi-channel lock-time criterion (`Q4`) | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | Exploratory per-channel lock-time measurement before any gate, then an M2a pre-registered gate (executed in M2a) | Feasibility baseline before a pass threshold |
| 35 | M2 comparator economics & milestone split (`Q5`) | Single M2 targeting both T2 coupling and spontaneous H3 comparators despite §3.4 offering zero wake comparator reward | **Split M2 into M2a** (T2 cross-channel coupling via existing corrector mechanism & `BoundaryIn(c)` features) **and M2b** (redundancy & comparators after Charter §3.1.4/§3.4 comparator-reward amendment) | Prevents M2a from hitting the predicted wake comparator-reward block or inserting an ungrounded subsidy without user-approved economics |
| 36 | Meaning of M2 success criteria (`Q6`) | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | M2a and M2b success criteria specified separately with metrics, margins, and feasibility arguments (executed; see §7) | Falsifiability before confirmatory data |
| 37 | Solving T2 without comparators (`Q7`) | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | M2a may solve T2 by corrector sprouting alone; `H3` comparator formation deferred to M2b/M4a | Isolates `H2` coupling from `H3` redundancy economics |
| 38 | Seed governance (`Q8`) | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | Disjoint per-milestone dev, confirmation, and single-shot holdout banks; M1 holdout untouched (all ranges now governed by §2.8) | Prevents holdout contamination across milestones |
| 39 | Pooled multi-bank gate statistics (`Q9`) | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | Pooled 99% one-sided Clopper–Pearson + 1% $\chi^2$ homogeneity with exact permutation fallback; now applied per stratum and task under DR #47 (§2.8) | Removes compound-filter bias; detects clustered seed failures |
| 40 | Comparator wake/sleep economics & epistemic MDL conservation | Wake comparator reward `0.0` ("sleep only") with fixed `juvenile_ticks = 128` | **Fact-anchored wake corroboration + frozen-null sleep agreement** (§3.1.4, §3.4): each registered comparator owns a `PointForecastScorer` under port $p$'s wake null model $P_{\text{null}}^{(p)}$, routing wake credit exclusively to `alt + SUB + EQZ`, scaling maturation by $(Z_{\text{alt}} + 2)/Z_{\text{alt}}$, and preserving exact $\Delta E(T) \equiv -\Delta L_{\text{null}}^{\text{epistemic}}(T)$ | Unamended wake rules gave redundant pathways `0` bits and `0` boundary sensitivity (causing 100% `D1b.1`/maturity starvation), while scoring `alt == primary` blindly in wake would sustain agreeing hallucinations and penalise clean backups when `primary` corrupts |
| 41 | Derivation independence & anti-bloat trigger | Unformalized "alternative route" & shared-source caveat (§1.3, §3.1.5) | **Strict causal-support disjointness** (zero shared interior nodes and disjoint `(BoundaryIn(c), lag)` / `AutonomousCycle` leaves; cross-channel disjoint preferred over shared-channel disjoint lags), triggering when `active_derivations == 1` (+3rd tie-breaker only on persistent disagreement) and weighting positive sleep agreement by $\iota(a, b) = \frac{1}{\lvert C_a \cap C_b \rvert + 1}$ (`1.0` on disagreement) | Blocks cloned cones, `M3` no-op detours, and unbounded duplicate copies on clean streams while enabling both cross-channel (`K >= 2`) and single-channel shallow-vs-deep (`K = 1`) falsification with zero magic numbers |
| 42 | Default `redundancy_sprouting` & backward invariance | Redundancy sprouting unimplemented / staged | Default `GrowthConfig::redundancy_sprouting = true` (with `false` as the §8 ablation), running strictly after Stage 2 corrector search with hard port non-regression (`∀ q: e_cand[q] <= e_curr[q]`) and Rule 4 golden-trace governance | Activates §4.1 self-checking in the canonical learner while guaranteeing `verify-m1` and `verify-m2a` (`T2` invariance) never regress |
| 43 | `M2b` seed governance & `M3` reservation | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | M2b dev/confirmation/holdout banks pre-registered; `50000..=50019` reserved for M3 (all consumed and closed) | Cross-milestone bank disjointness |
| 44 | Wake free-rider excision & exogenous conservation (`M3-E1`–`M3-E3`) | Single-node `D1b.1` zero-sensitivity prune + narrow `Delay{init:0}` `!ever_nonzero()` bypass | **Target-anchored causal reachability + `W_diag` ring-identity operator bypass (`M3-E1`)** and **verified local pass-through excision (`M3-E2`, $v \equiv x \in \text{UpstreamCone}(v)$ with $L(C') < L(C)$)**, paired with `exogenous_injection_bits` accounting (`M3-E3`) (§3.1.2, §3.1.3, §3.1.7) | Unamended `D1b.1` was blind to sensitivity-complete involutions (`D6`), cancelling pairs (`D5`), established zero-share arms (`D1`–`D4`, `D7b`), and disconnected stateful loops (`D0`, `D7a`), and suffered destructive primary-cone collapse on `D2`–`D4`/`D7b`; `M3-E1` + `M3-E2` excises 100% of transparent detours without magic numbers while preserving exact $\Delta E(T) \equiv -\Delta L_{\text{null}}^{\text{epistemic}}(T) + E_{\text{exog}}$ (`G3.1` `252,000/252,000`, `G3.5a` `77,000/77,000`) |
| 45 | Stage-3 comparator-aware `effective_max_nodes` & `stage2_exhausted` preservation | Single-derivation `M2a` floor $2\tau_{\text{deep}} + 8 = 32$ per channel (`96` at $K=3$) and unconditional `stage2_exhausted = false` resets on comparator transitions | **Option 4B Derived Scaling Law** $\text{floor}(K > 1) = (2\tau_{\text{deep}} + 8) + \mathbf{1}\{\text{redundancy\_sprouting}\}(\tau_{\text{deep}} + \text{COMPARATOR\_PRIMITIVE\_COUNT} + 2)$ (`48 K` when `redundancy_sprouting`, `32 K` when disabled, `32` at $K \le 1$) and **null-beating `stage2_exhausted` preservation** across `M3-E1`/`M3-E2` bypasses, Stage-3 sprouts, and comparator handoffs/excisions | Accounts for the authorized Stage-3 causal-disjoint backup derivation + comparator cone (`16` nodes/channel at $\tau_{\text{deep}} = 12$) while preventing already-solved noisy ports from re-running `(6..=12]` lag deepening after transparent excisions or comparator transitions, achieving `SproutBlockedMaxNodes == 0` across M3 v1 dev/confirmation/holdout (`0..20`, `20..1020`, `20060..=20079`, `50000..=50019`) while preserving `golden_traces` (`1/1` bit-identical); note M3 v1 later proved to regress `verify-m2b` `G2B.2` (`MV_AddEqz_k2_Comb`) due to Phase 1 priming omission (remediated in DR #48) |
| 46 | `M3` trajectory-unit multi-bank statistics & `M4a` holdout reservation | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | `G3.2`/`G3.3` aggregated at the independent settled-trajectory unit; `60000..=60099` reserved for M4a (consumed and closed) | Independent-Bernoulli validity; holdout isolation |
| 47 | Statistical Policy Option A+B+D, Unconditional Holdout Closure, and Retained-Baseline Gate (§2.8) | Single-bank empirical pooling across heterogeneous Clean/Noisy tasks (`180/200` passing despite `MV_AddEqz_k2_Comb = 0/20`), 20-seed confirmation/holdout banks, and `--holdout`-accessible consumed ranges | Adopt **Option A** (`StratifiedGateAudit`: separate `Clean` $\varepsilon = 0$ vs. `Noisy` $\varepsilon > 0$ strata, per-task FWER binomial & homogeneity at `0.01 / M_stratum`, per-seed `Clean` conjunction; `G2A.4` 9 tasks classified `Noisy` at `G2A4_EPSILON = 0.05`), **Option B** (`100`-seed `5×20` confirmation/holdout for M3 v2 `20100..=20199`/`50100..=50199` and M4a+ `20200..=20299`/`60000..=60099`, plus permanent `allow_with_flag: false` CLI closure of consumed `10000..=10019`, `30000..=30019`, `40000..=40019`, `50000..=50019`), **Option D** (finite `tail_metrics` via `update_max_finite`/`update_min_finite`), and mandatory `scripts/check_retained_baselines.py --require-clean` against `docs/retained_baselines.json` before `S3`/`S4` | Prevents concentrated single-task failures and cross-regime masking from passing pooled gates, enforces machine-checked retained-baseline verification rather than prose sign-offs, and guarantees consumed holdout ranges cannot be re-executed even with `--holdout` |
| 48 | M3 v2 Remediation (`G2B.2` acyclic-register priming, `G3.4` comparator refutation/accounting, & `R1`–`R5` + `R1 Residual` `S3`/`S4` closure) | Archived ([§14.3](research_record.md#143-appendix-a-decision-rows-34-3639-43-46-and-48)) | M3 v2 remediation: acyclic-register priming (`R1`/`R1 Residual`), `disagree_diag` comparator refutation, `G3.4` tap-`Split` accounting, and `R2`–`R5` verification hardening; completed M3 v2 `S4` | Restored `G2B.2` without falsifying cyclic state; completed M3 under §2.8 |
| 49 | `M4a` split, equal-compute definition, and sleep grounding (§4.2, §7, §8) | Single `M4a` milestone; sleep = M2b `run_offline_loopback` with every input port looped back (including null-level exogenous drivers), primary-as-reference two-route sleep credit, no fact buffer, no definition of equal compute or of spurious cycles | **Split into `M4a-0`** (infrastructure, oracle instrumentation, opportunity analysis, ungated characterisation) **and `M4a`** (pre-registered confirmatory). Ratifies for `M4a-0`: substrate-tick equal compute with the environment paused in sleep plus a one-sided node-evaluation audit; live-register sleep entry with remapped wake-snapshot restore; **grounded-loop rule** (comparators touching channels with $\hat{q}_c \le p_{\text{null},c}$ are suspended in `S-A` and replay-driven in `S-B`); `S-B` = loopback + fact-buffer replay with fact adjudication of two-route disagreements and a zero-bit KT two-sample statistics-match test at order $d_{\text{cone}}$; derived schedule $W_{\text{wake}} = W_{\text{sleep}} = W_{\text{obs}}$, fact buffer $W_{\text{obs}}/2$, onset only with a scoreable comparator; oracle-labelled spurious cycles; `H5` gated on spontaneous tasks only ([research_record.md §13.1](research_record.md#131-m4a-0-findings-dr-49-rulings-and-structural-invariants-i1i7)) | Current sleep can only filter `alt` cones, hallucinated exogenous inputs could produce false conclusive disagreements, and Rule 8/9 require a mechanistic opportunity bound before any `H5` threshold; all quantities reuse derived horizons or zero-bit MDL decisions (no magic numbers) |
| 50 | `M4a-0` characterisation findings, Popperian loopback refutation, prediction-consistent sleep entry, transitive grounding, dual-currency `R2` envelope, and `K2` opportunity scoping (§4.2, §6, §7, §8) | Unconditional raw-register sleep entry (`I3` without prediction-consistency check), direct-leaf-only `R4` grounding (`S-B` ungrounded loopback active, noisy binomial tiebreaks in `R5(a)`), wake-calibrated $p_{\text{null}} = 2^{-k}$ positive sleep agreement on partially disagreeing deterministic loopback orbits ($5/6 > 1/4$ at $k=2$), juvenile countdown and `smoothed_drain_rate` mutating during sleep, unbudgeted sleep candidate/surgery node evaluations (`ratio > 1.0`), and unstratified `H5` cumulative MDL metric across unequal wake fact counts | Implemented across M4a-0 commits `d053aea`, `7687172`, `abeb8fe`, `2bb81c0`, `089ed72` and pre-registered from `20..220` characterisation ([research_record.md §§13.2–13.3](research_record.md#132-m4a-0-exploratory-characterisation-20220-089ed72-dr-50)): **(1)** canonical `H5` metric is post-episode equal-dataset evaluation MDL `eval_l_epistemic_bits = L(C) + W_obs * eval_KT` (frozen $W_{\text{obs}} = 256$ continuation window); **(2)** `K2` opportunity analysis proves falsification-only sleep has zero onset-incorrect opportunity (`p_onset_incorrect = 0`) on `Clean` spontaneous tasks (`8/8`), scoping `M4a` `G4A.3` to positive-opportunity noisy spontaneous tasks (`Period6_LagRedundancy:k2:noisy`, `MV_Periodic:k1/k2:noisy`) and `G4A.5` (`PL1`/`PL2`) while re-scoping general spontaneous `H5` compression superiority on already-correct circuits to `M4b` (`H5 + H7` e-graph consolidation); **(3)** `R3` prediction-consistent sleep-entry window ($d_{\text{cone}} + 1$ reactive or $d_{\text{closed\_loop}} + 1$ on cross-channel / lone 2-route comparators) with metered same-epoch warmup and `I3` wake snapshot restore; **(4)** `R4` transitive closed-loop channel closure `(full_closure & !grounded_mask) == 0`, two-sided cross-port KT consistency homogeneity guard, and `S-B` loopback suspension of ungrounded comparators; **(5)** `R5(a)` fact-support solvency (`buffer_net_bits_primary <= 0 && buffer_net_bits_alt > 0` for primary excision; `alt` exoneration suspension when `alt` beats a fact-supported primary; reference-branch immunity from sleep disagreement drain) + `R5(c)` Popperian deterministic loopback refutation (escrowing positive sleep agreement flux per comparator in `S-A` and `S-B` and voiding it whenever `segment_loopback_disagreements > 0`, plus retroactive `Step 3` replay disagreement debits in `S-B` and persistent `sleep_port_consensus`); **(6)** `I6` corollaries: `pause_juvenile_countdown` and frozen `smoothed_drain_rate` during `run_sleep_segment`; **(7)** `R2` zero-flux sleep sensitivity skip and paired wake-envelope cap `max_episode_node_evals` across growth and surgery (`max_node_eval_ratio_sleep_over_wake <= 1.0`) | Eliminates unequal-fact-count distortion, unbudgeted sleep node evaluations (`max_node_eval_ratio = 1.0000` across `7,200` paired `20..220` runs), hallucinated exogenous/ungrounded feedback, and unrefuted partial deterministic agreements (`5/6 > 2^{-2}`), grounds `G4A.1`–`G4A.7` in measured `20..220` Rule-9 feasibility bounds (`0` `SproutBlockedMaxNodes`, `I1`–`I7 = 0`, `0` port locks lost), and cleanly separates falsification-only `M4a` from `M4b` consolidation |
| 51 | Pre-`M4b` Charter de-cluttering (no normative change) | Charter header carried a per-milestone progress narrative, §7 `M3`/`M4a` success cells carried full attainment ledgers, and Appendix A carried completed-milestone execution detail | **Relocated verbatim** to [research_record.md §14](research_record.md#14-archived-charter-content-dr-51): header milestone-progress bullets, full §7 `M3`/`M4a` success-criterion cells, and DR rows #34, #36–#39, #43, #46, and #48 (stub rows keep number, topic, and direction summary). No change to §§0–6, §§8–10, gates, parameters, or holdout governance; pre-relocation text retrievable via `git show 92c1e87:docs/foundational_research_charter_v3.md` | Reduces distraction for agents executing `M4b` while preserving every historical record; PI-approved `2026-11-27` |
| 52 | `M4a` `S4` closeout approval, `R2` qualification, & `M4b` Phase 0b–2 authorization (§2.8, §4.2, §7) | `M4a` `S4` pending closeout provenance archival (`retained_baselines_closeout_3582242.json`) and independent-review `R2` raw vs. historical `passive_live_only` denominator audit (`sleep_over_wake_node_eval_ratio`); `M4b` exploratory phases gated on Phase 0 reconciliation | **(1) `M4a` `S4` APPROVED:** clean closeout retained baselines ([`retained_baselines_closeout_3582242.json`](evidence/m4a/retained_baselines_closeout_3582242.json), SHA-256 `deb49acab0feaece1f4f627e5e2736bc64755e160ddbd67d69ebe015d69365c0`, `3582242`, `passed=true`, `git_dirty=false`, `excluded_cases=0`, `sprout_blocked_max_nodes=0`) and sealed holdout `60000..=60099` ([`verify_m4a_holdout_60000.json`](evidence/m4a/verify_m4a_holdout_60000.json)) pass §2.8; `60000..=60099` remains permanently closed (`allow_with_flag: false`) and historical `M4a` gates/banks untouched. **(2) `R2` & scope qualifications:** development audit `520..720` ([`r2_dev_ledger_comparison.json`](evidence/m4a/r2_dev_ledger_comparison.json)) shows `0/7,200` literal raw overruns in `S-A` and `S-B` (`max_raw_ratio = 1.000000`, `masked_overrun_count = 0`; `passive_live_only` `645` `S-A` / `1,075` `S-B`; seed-0 `ChannelFault:k2:clean` `0.985995` raw vs. `0.985131` historical); historical `G4A.1` stands with the explicit caveat that `passive_live_only` cannot algebraically certify raw parity on uninspected sealed banks, and **`M4b` `G4B.1` must enforce strict raw `sleep_total_node_evals <= wake_total_node_evals`** (plus metered search/proof work) alongside reporting both ratios and component counts in `tail_metrics`; `H5` replicated on the 3 pre-selected noisy periodic `SP` tasks while general Clean `SP` compression moves to `M4b` `G4B.4` (separate from `H7` `G4B.3` and `ChannelFault` stress), and `H6` ratifies operational `S-A` for `M4b` (`S-B` retained only for `verify-m4a` regression). **(3) Progression:** authorizes `M4b` Phase 0b (`M4a` asset retirement) and exploratory Phases 1–2 (Phase 3 pre-registration lock, `20300..=20399` confirmation, and `S3` `60100..=60199` remain gated on Chief Scientist approval, with direct `verify-m3` added to pre-`S3`/`S4` checks) | Reconciles `M4a` closeout and the independent review without rewriting historical gates or reopening `60000..=60099`, closes the `R2` denominator gap prospectively for `M4b`, and preserves `S3`/`S4` isolation for `M4b`; Chief Scientist ruling `2026-11-27` |
| 53 | `M4b` Phase 3 pre-registration lock: strict `1:1` metered raw parity (`Option 1`), common-stream 4-term MDL attribution, & `G4B.1`–`G4B.4` thresholds (§2.8, §3.4, §4.3, §7, §8) | Draft `M4b` plan left `G4B.1` logical-work conversion vs. `B_common` subsidy open, lacked finite-sample `N = 100` `G4B.3` numeric rates, and left Clean `H5` (`DR #50` `K2`) vs. incremental `H7` (`L_B - L_C`) unscoped | Implemented across `M4b` Phases 1–3 and pre-registered from `20..=219` paired `A/B/C` characterisation (`9,600` arm runs, [phase3_exploratory_characterisation.md](evidence/m4b/phase3_exploratory_characterisation.md)): **(1)** ratify **Option 1** strict literal raw wake-envelope parity (`arm_c_raw_total_work <= arm_a_wake_total_node_evals`, `raw_ratio_B/C <= 1.0`) under `ConsolidationWorkRates::canonical_v1` (`1:1` conservative operation metering, `0` uncharged logical work; `MV_Lfsr:k1:clean` `0.72%` wake headroom recorded transparently via `consolidation_budget_exhausted` without inflating compute); **(2)** freeze synchronised disjoint common evaluation stream (`M4B_COMMON_EVAL_STREAM_V1`, `W_warmup = 64`, `W_eval = 256`, `[128, 256, 512]` sensitivity) scoring exact 4-term `L_A - L_C` and `L_B - L_C`, separating `ChannelFault` into `fault_stress`; **(3)** lock `G4B.1` (`1.0` exact accounting/isolation), `G4B.2` (`1.0` exact replacement soundness + `10/10` Phase-1, `comb_distrib_k2`, `6/6` `adv_a..f`, `3/3` `CT` controls), `G4B.3` (`arkhe_level0_v1` non-trivial `B > 0` + wake-used: `Clean` `Period6:k1:clean` `P_target = 0.90`; `Noisy` `M = 2` `MV_Periodic:k2:noisy` + `Period6:k1:noisy` `P_target = 0.010` + `MV_Periodic:k2 >= 1` + `0` false positives on Class-(a)/Gate-(i) controls), and `G4B.4` (`G4B.4a` `1.0` exact non-inferiority across all `6` `clean_sp` tasks and `0.90` incremental `L_B - L_C >= -1e-9 && regret_cb <= 1e-9` across all `6` `noisy_sp` tasks; `G4B.4b` `0.90` strict `L_A - L_C > 0` on `Period6:k1:clean`, recording honestly that `5/6` `clean_sp` cells tie at `0.00b` under Option 1); **(4)** reserve `60100..=60199` (`allow_with_flag: true` pending `S3`) and authorize Phase 4 (`2220..=2419` dev, `20300..=20399` confirmation, retained baselines + direct `verify-m3`) | Preserves literal equal-compute discipline (`3,200/3,200` `raw_ratio <= 1.0`) with zero magic numbers, separates consolidation gains (`L_B - L_C`, `0.0000` max noisy regret) from `S-A` pruning variance, guarantees `> 99.5%` statistical power at `N = 100` (`5 × 20`) while enforcing §2.8 per-task FWER/homogeneity, and states Clean `H5` scope boundaries before confirmatory data |
| 54 | `M4b` Phase 4 confirmation failure (`20300..=20399`) permanent bank closure & Option A Case-A anytime/Occam/Gate-(i) fixes (§2.8, §4.3, Rule 7, Rule 11) | Phase 4a (`d921621`) passed `2220..=2419` locked dev (`29/400` noisy H7, `CP99=0.0455`), but fresh `20300..=20399` confirmation failed `G4B.3` Noisy (`4/200`, `CP99=0.004139 < 0.010`: `MV_Periodic:k2:noisy` `3/100`, `Period6:k1:noisy` `1/100`; `9` proved `-> 3` installed, `48/68` exhausted on `Period6:k1:noisy`) due to pre-filterable Gate-(i) cone waste, large-first e-graph exhaustion, mid-loop `return Vec::new()` certificate discard, and sub-viable early-segment headroom thrashing | **(1) Seed Governance (§2.8, Rule 11):** archive [`verify_m4b_dev_2220_2419.json`](evidence/m4b/verify_m4b_dev_2220_2419.json), [`verify_m4b_conf_20300_20399.json`](evidence/m4b/verify_m4b_conf_20300_20399.json), and [`blocker_conf_20300_20399.md`](evidence/m4b/blocker_conf_20300_20399.md); permanently seal `20_300..=20_399` (`HOLDOUT_BANKS` `allow_with_flag: false`, zero per-seed inspection); retire `2_220..=2_419` into `M4B_EXPLORATORY_BLOCKED_BANKS`; allocate fresh disjoint locked dev `2_420..=2_619` (`10×20`) and confirmation `20_400..=20_499` (`5×20`), keeping `60_100..=60_199` untouched (`S3` unauthorized). **(2) Unchanged Gates & Parity:** keep ALL `DR #53` thresholds (`G4B.1`–`G4B.4b`), `Option 1` `1:1` metering (`raw_ratio_C <= 1.0`), `consolidation_enabled = false` default, and zero magic numbers unchanged. **(3) Case-A Structural Fixes (`(A1)`–`(A3)` + backoff):** `(A1)` pre-compute comparator route eligibility (`V+E` charged) before cone seeding/composition, skipping suspended/voided comparator routes while preserving `promotions_rejected_gate1_loopback` and post-proposal Gate (i) defense-in-depth (`egraph.rs`, `promotion.rs`, `comp_elig_sig` cache invalidation in `learner.rs`); `(A2)` single-pass Occam tier ordering by `(m+p, node_count, delay_count, canonical_key)` ascending; `(A3)` anytime graceful exhaustion (`break` preserving `verified_pair_certs`, downstream replay/Gate reserve guard `downstream_reserve_evals`, non-empty proposal evaluation, lazy `pre_replay`, plus exact `ExhaustedConsolidationBackoff` headroom wait across segments). **(4) Pre-Confirmation Guard:** require `2420..=2619` `overall_passed && excluded_cases == 0 && G4B.3 Noisy >= 40/400` (`>= 10.0%`) before touching `20400..=20499` | Preserves holdout isolation and `Option 1` equal-compute rigor without tuning thresholds to consumed confirmation data, fixes the Case-A exploration/anytime bottlenecks mechanistically via derived costs, and restores `99.96%` `N = 100` power before fresh confirmation; Chief Scientist ruling `2026-11-28` |
| 55 | `M4b` `G4B.1` causal online split & `Plan §2` noisy `R2` qualification (`2420..=2619`, `SP:Period6_LagRedundancy:k1:noisy:seed=2577`) | `G4B.1` required `1.0` exact hindsight `raw_B <= raw_A && raw_C <= raw_A` across both `Clean` and `Noisy`; on `2420..=2619` (`239e7af`), `G4B.2`–`G4B.4b` passed (`G4B.3` Noisy `41/400 = 10.25%`) while `G4B.1` failed `1/3200` (`SP:Period6_LagRedundancy:k1:noisy:seed=2577`) where **both `Arm B` (`M4a` `S-A`) and `Arm C` hit identical `raw_total = 322,996`** vs `Arm A` `319,944` (`+3,052` = `+0.9539%`, `0` consolidation evals above `B`) because `I6` paused juvenile countdown during `Step 2` sleep (`tick=1792..2048`) while `Arm A` starved `11->7` nodes `173` ticks earlier on unseen wake noise | **(1) Keep `src/structural/` & `M4a` `S-A` unchanged (reject Option B):** preventing `raw_B > raw_A` in `learner.rs` is causally impossible without future-peeking into `Arm A`'s unseen trajectory (`221,725 + 6,208*34 = 432,797 > 319,944` already at onset `tick=1792`), and [`milestone_4b_plan.md §2`](milestone_4b_plan.md#2-exploratory-characterisation-summary) explicitly qualifies noisy `R2` when raw work exceeds wake. **(2) Decompose `G4B.1` in `src/verify_m4b/verify.rs`:** **(a) Universal Exact Construction & Zero-Subsidy Consolidation Containment (`1.0`, `0` exceptions across all `16` `Clean`+`Noisy` tasks & `3/3` `CT` controls):** `max_tick_diff == 0`, `i2_ok && i6_ok && i7_ok`, `max_cons <= 1e-11`, `reserve_mismatch_floored == 0 && !guardrail_bound`, and **`ep.c.raw_total_node_evals <= ep.a.raw_total_node_evals.max(ep.b.raw_total_node_evals)`** (`g4b1_consolidation_excess_over_max_ab_max <= 0.0`); **(b) Stratified Hindsight Wake-Envelope Parity (`raw_B <= raw_A && raw_C <= raw_A && raw_eval_diff_c <= 0`):** `Clean` (`M=8`) `G4B1_CLEAN_TARGET_RATE = 1.0` (`exact_mode = true` + `raw_ratio_b_max/c_max <= 1.0`, `raw_eval_diff_c_max <= 0.0`), `Noisy` (`M=8`) `G4B1_NOISY_TARGET_RATE = 0.98` (`enforce_pooled_cp = banks > 1`, `g4b1_consolidation_excess_over_max_ab_max <= 0.0 && g4b1_raw_ratio_c_p95 <= 1.0`, publishing `g4b1_raw_ratio_b_max`, `g4b1_raw_ratio_c_max`, `g4b1_raw_eval_diff_c_max`, `g4b1_raw_overrun_episodes` in Option D `tail_metrics`). **(3) Execution:** keep `20400..=20499` & `60100..=60199` untouched until clean commit lands, then run `2420..=2619`, `20400..=20499`, `check_retained_baselines.py --require-clean`, and `verify-m3` | Enforces exact zero-subsidy consolidation containment (`raw_C <= max(raw_A, raw_B)`) and `Clean` `1.0` wake parity without breaking causal online isolation or `M4a` `S-A` invariants, and operationalizes the `Plan §2` noisy `R2` qualification cleanly prior to `20400..=20499` and `60100..=60199`; Chief Scientist ruling `2026-11-28` |
| 56 | `M4b` `explore.rs:639` multi-macro `G4B.2` evaluator fix, `20400..=20499` permanent sealing, & fresh `20500..=20599` allocation (§2.8, Rule 7, Rule 11) | Clean `Phase 4e` (`5103353`, `git_dirty=false`) passed `2420..=2619` (`overall_passed=true`, `G4B.3` Noisy `41/400`), and on confirmation `20400..=20499` passed `G4B.1` (`1600/1600`), `G4B.3` (`100/100` Clean, `30/200 = 15.0%` Noisy), `G4B.4a` (`1198/1200`), and `G4B.4b` (`100/100`), but `G4B.2` failed `1/1600` (`SP:MV_Periodic:k1:noisy:seed=20412`: `arch=2/2`, `cert_fail=0`, `atom_mis=0`, `state_map=1`) because `explore.rs:639` compared `arch.per_call_private_regs.len()` (all `MacroNode::Call` slots across prior + current promotions) against `arch.held_origins.len()` (current promotion only) | **(1) Harness-Only Fix (`src/verify_m4b/explore.rs:639`, zero `src/structural/` edits):** replace `arch.per_call_private_regs.len() != arch.held_origins.len()` with `archive_state_map_counts_ok(arch)` verifying `per_call_private_regs.len() == total MacroNode::Call nodes` AND `count(Call with macro_id == arch.palette_macro_id) == arch.held_origins.len()`, plus a 2-macro unit test. **(2) Strict §2.8 Bank Hygiene (Option A):** archive [`verify_m4b_conf_20400_20499.json`](evidence/m4b/verify_m4b_conf_20400_20499.json) transparently; permanently seal `20_400..=20_499` (`HOLDOUT_BANKS` `allow_with_flag: false` & `M4B_EXPLORATORY_BLOCKED_BANKS`); allocate fresh disjoint `20_500..=20_599` (`5×20`, blocked in `M4B_EXPLORATORY_BLOCKED_BANKS`), keeping `60_100..=60_199` untouched (`S3` unauthorized). **(3) Execution:** commit clean `Phase 4g` (`git_dirty=false`), re-run `2420..=2619`, then `20500..=20599`, `check_retained_baselines.py --require-clean`, and `verify-m3` before `S3` | Eliminates a pure multi-macro evaluator bug (`recheck_promotion_archive` in `proof.rs:258` already passed `2/2` with `cert_fail=0`) while preserving strict Charter §2.8 consumed-bank isolation; Chief Scientist ruling `2026-11-28` |
| 57 | `M4b` `S4` closeout approval, `H7` positive & scoped `Clean H5` verdicts, & progression to `M4c` (§2.8, §4.3, §6–§7, Rule 6/7) | `M4b` `S3` single-shot holdout `60100..=60199` authorized (`#53`) on clean `65a6a2b`, with `S4` closeout, permanent closure of `60100..=60199` & `20500..=20599`, `m4b` retained-baseline wiring, and `M4c` axiom handoff pending `Phase 5` verification | **`M4b` `S4` APPROVED & progression to `M4c` authorized (`2026-11-28`, `#59`):** **(1) Holdout Attainment (`65a6a2b`, `e8350a02dae8714d79bf89646ec3bcc8`, `git_dirty=false`):** single-shot `60100..=60199` ([`verify_m4b_holdout_60100_60199.json`](evidence/m4b/verify_m4b_holdout_60100_60199.json), SHA-256 `6c986ba9...`) passes all 5 `StratifiedGateAudit` gates (`overall_passed=true`, `excluded_cases=0`, `sprout_blocked_max_nodes=0`, `48/48` finite `tail_metrics`, `G4B.1` `1600/1600`, `G4B.2` `1600/1600`, `G4B.3` Clean `100/100` `+38.14b` / Noisy `24/200=12.00%` `CP99=0.0721`, `G4B.4a` `1198/1200`, `G4B.4b` `100/100`). **(2) Permanent Closure & Clean Post-Seal Baselines (`8cd3f05` / `2022f8b`, `504b7e13cd52b3be52b826b181b59cd4`, `git_dirty=false`):** all 10 consumed ranges in `HOLDOUT_BANKS` (`allow_with_flag: false`, including `60100..=60199` & `20500..=20599`) enforced unconditionally; `retained_baselines_closeout.json` (`sha256:5f5c39be...`, `golden_traces` + `m2a`/`m2b`/`m4a`/`m4b` standard) and `verify_m3_closeout.json` (`sha256:84e36bca...`, `6/6` gates) pass cleanly. **(3) Ratified Verdicts & `M4c` Handoff:** `H7` attained positively (`0` unsound installs); `Clean H5` attained within its scoped boundary (`Period6:k1:clean` `+38.1362b`, `6/6` `clean_sp` zero-inferiority, `5/6` `0.00b` Option 1 ties; `DR #55` noisy `R2` qualification retained); replayable witness [`reusable_axiom_m4b_witness.json`](evidence/m4b/reusable_axiom_m4b_witness.json) (`sha256:32e57b91...`, `m4b_f0f7c250777c612d`) handed to `M4c` (`T4` / `H8`) | Independent `verifier-p5` (`#57`) and Chief Scientist (`#59`) confirm all §2.8, Plan §§4/7/8, and Rule 6/7 criteria without masking or scope inflation; opens `M4c` (`H8`) on a locked, replay-certified `Level-1` witness; Chief Scientist ruling `2026-11-28` |
