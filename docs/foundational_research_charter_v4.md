# Foundational Research Charter v4: Axiomatic Neurogenesis, Agency, and Open-Ended Learning

**Status:** Authoritative research charter for Phase II (**Agency, Abstraction & Scale: M7–M12**); supersedes [Charter v3](foundational_research_charter_v3.md) (Phase I: **Foundational Epistemology: M0–M6**, archived once M6a and M6b are both closed). Per-milestone status lives in [§6](#6-milestones-m7m12-and-governance). Charter [§2.6](#26-statistical-policy-holdout-governance-and-retained-baseline-regression-gate) statistical, seed-isolation, and retained-baseline regression policies apply to every milestone.

**Provenance & Decision Record:** Version 4 carries forward all surviving invariants, conservation laws, and governance rulings from Charter v3 (D1–D4, DR #29–#72), consolidates the operational role hierarchy refined during M5–M6 (Mechanical Coordinator, Level 1 Senior Scientist, Level 2 Chief Scientist, User PI), and introduces the architectural, experimental, and benchmark standards required to transition Arkhe from a verified causal world-modeler into a goal-directed, relationally abstracting, scalable reasoner. [Appendix A](#appendix-a-decision-record) points to the active and archived decision records.

**Baseline v4.0 (2026-12-19, ratified by the User PI):** This baseline incorporates the Senior-Scientist review amendments: goal predicates made evaluable in imagination (§1.3, §2.4); fail-early feasibility census, oracle-substitution decomposition, Phase II pathfinder, and persistent-library canary added to the lifecycle (§2.6, §6.3); benchmark admissibility rule and capability-consistent benchmark re-sequencing (§6.2); stochastic-transition scoping and policy provenance invalidation (§4.2); sharpened H12 baselines and cross-paradigm compute policy (§5, §7); M7a/M7b split pre-declared (§6.2); Phase II risk register (§6.4).

---

## 0. Purpose in One Paragraph

We are building a learning system that **starts from a minimal set of exact arithmetic primitives** and, with no gradients, no floating-point weights, no pre-trained representations, and no dense external reward shaping, **grows, verifies, and reuses the discrete structure needed to model and act in mathematical and rule-governed worlds**. While awake, it **gathers facts, grows conditional and compositional circuits** that predict them, and **plans actions** by rolling out its verified causal world model toward sparse goals. While asleep, it **deduces in isolation**: it prunes internal contradictions, proves algebraic and relational equivalences, **compiles verified subcircuits into higher-order axioms**, and **distills recurring deliberative plans into fast reactive policies**. The aim is an auditable, open-ended intelligence whose **verified vocabulary and competence grow** across increasingly complex domains without sacrificing exact information-theoretic conservation.

---

## 1. Epistemological Premise

### 1.1 From Epistemic Grounding to Agency

Phase I (M0–M6) answered the bootstrapping question for *observation and causal identification*: how a learner with no gradients and no external teacher can decide which internal structures are reliable enough to build on. Phase II (M7–M12) extends that foundation to *agency, abstraction, and scale*: how a fallibilist world-modeler uses its verified causal laws to steer discrete environments toward goals, generalize structure across variable object counts and grid sizes, and scale its library without collapsing under combinatorial search.

### 1.2 What "True" Means in This System

**Direction:** Truth remains strictly **fallibilist**. A structure counts as true while it is **unrefuted**—consistent with every observed fact, every interventional counterexample, and every other structure held. It stays true until a contradiction appears.

Two foundational principles continue to govern the architecture:

1. **The asymmetry principle.** *Disagreement is conclusive; agreement is provisional.* If two derivations of the same quantity disagree, at least one is definitely wrong. If they agree, both are only *not yet refuted*.
2. **The separation of epistemic truth from teleological value.** World-model prediction and causal verification (epistemic) are strictly separated from goal pursuit and action selection (teleological). Goals direct *where* the learner acts and *what* policies it compiles, but **never** subsidize, distort, or override the bit-calibrated MDL conservation law governing world-model belief. A world model that predicts falsely cannot be saved by a high-reward policy.

### 1.3 Three Modes of Deduction

1. **Wake (deduction from facts under a class axiom):** Finitely many observations and active interventions lock onto minimal finite-state generators within the constructible circuit class. Violations trigger fallibilist revision.
2. **Sleep (deduction in isolation within held axioms):** With external inputs disconnected, the learner tests internal consistency via closed-loop loopback, discovers exact algebraic and relational equivalences via equality saturation, compiles verified subgraphs into reusable axioms, and consolidates recurring deliberative decisions into reactive policy macros.
3. **Counterfactual Planning (deduction over future trajectories):** Given a sparse goal predicate, the learner uses its causally verified world model (M6) and autonomous loopback simulator (M4a) to roll out bounded action sequences *in imagination*. When reality contradicts a planned rollout, the mismatch automatically feeds M6's tagged `CounterexampleBuffer` to repair the world model. Planning in imagination requires the goal to be **evaluable on imagined states**: either $G$ is an explicit, learner-readable specification, or the world model itself predicts $G$ as an ordinary scored observation (§2.4). A goal the learner can only observe in reality cannot steer a rollout.

### 1.4 Explicit Non-Claims

* **The meta-level remains hand-engineered until M12.** Only the *object level* (exact arithmetic primitives, grown circuits, compiled axioms, and compiled policies) is minimal and self-constructed. Growth, pruning, planning search, and consolidation rules remain explicitly engineered in Rust (`src/structural/`) through M11. Partial closure of the meta-level is explicitly scoped to M12 (§6.2) and remains a falsifiable hypothesis rather than a starting claim.
* **There are no continuous "strange attractors" in the simulation.** Every deterministic finite-register circuit over $\mathbb{Z}_{2^k}$ is a map on a finite state space; every autonomous trajectory is eventually periodic. Dynamical behaviour is measured via exact finite-state quantities: cycle length, transient length, basin fraction, entrainment, and—for continuum-limit analysis ($k \to \infty$)—finite-resolution Lyapunov exponents.
* **No continuous-control RL shortcuts.** Arkhe targets exact discrete, symbolic, algorithmic, and rule-governed worlds. Continuous-state floating-point control benchmarks (e.g., quantized CartPole/MuJoCo) are explicitly out of scope for Charter v4.
* **Every mechanism is a falsifiable hypothesis.** Every new capability in M7–M12 is tied to a testable hypothesis (§5) and a milestone with explicit kill/revisit criteria (§6.2).

---

## 2. The Exact Substrate, Economy, and Statistical Governance

### 2.1 Modular Rings $\mathbb{Z}_{2^k}$ and Primitives

Every wire carries an unsigned $k$-bit integer in the ring $\mathbb{Z}_{2^k}$ ($1 \le k \le 64$).

* **Core Level-0 Primitives (M0–M5):** `ADD`, `SUB`, `MUL`, `EQZ`, `DELAY`, `SPLIT`, plus heterogeneous width-conversion operators `TRUNC` ($k' \to k$) and `EXT` ($k \to k'$) introduced in M5. At $k = 1$, the core set reduces identically to Boolean logic.
* **Derived Structures:**
  * **Comparator:** $\text{EQZ}(\text{SUB}(a, b))$, outputting $1$ iff $a \equiv b \pmod{2^k}$.
  * **Discrepancy:** $\text{SUB}(a, b)$, whose circular magnitude $\min(d, 2^k - d)$ provides graded residual guidance for $k > 1$.
* **Strict Gate on New Semantic Primitives:** Adding new Level-0 primitives expands both the structural search branching factor and the e-graph rewrite theory. New semantic primitives are **forbidden by default** unless justified by a pre-registered ablation. Charter v4 authorizes exactly one candidate primitive ablation in **M7b**: **ordering / high-bit extraction** (`SHR1` or `LT`), tested against the existing primitive set on piecewise and modular-wrap benchmarks under 1:1 compute parity.

### 2.2 Execution Lowering vs. Semantic Primitives

Charter v4 draws a strict boundary between **semantic primitives** (the logical vocabulary exposed to structural search and e-graph verification) and **execution lowering** (how verified circuits are executed on host hardware):

* **Compiled / Fused Execution:** Verified, immutable library macros and static circuit regions may be lowered to fused Rust closures, compact bytecode, or SIMD/bit-parallel kernels to accelerate wall-clock simulation by $10\text{--}100\times$.
* **Invariance Guarantee:** Execution lowering must be bit-identical to reference Level-0 evaluation and must **never** alter logical work metering (`ComputeLedger`), MDL description lengths, or golden traces.

### 2.3 Metabolic Economy, Conservation, and Scaling Optimizations

Arkhe's exact metabolic conservation identity established in M1a–M6 remains an inviolable Charter invariant:

$$\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$$

within numerical tolerance ($10^{-11}$ bits). To scale to larger circuits and libraries without relaxing conservation or inviting free-rider parasitism, Charter v4 forbids lowering accounting fidelity on "stable" axioms. Instead, it mandates **granularity-preserving optimizations**:

1. **Macro-Atomic Credit Routing (M7a):** Once a macro is formally verified and immutable, each call site is treated as a single atomic node in retrograde credit, eligibility, and sensitivity calculations rather than expanding its internal Level-0 graph every tick. The call site still pays its exact MDL cost and can still starve if the environment shifts, while internal nodes incur zero per-tick accounting overhead.
2. **Event-Driven Diagnostics (M7a):** Full candidate search and exact sensitivity passes are suspended on prediction ports whose prequential residual is locked at the noise floor, waking strictly upon a prequential KT surprise spike.

### 2.4 Boundary Contract: Observation, Intervention, and Goal Predicates

Building on M6's typed boundary separation (`action_output_count`), `Circuit` and `InteractiveGenerator` maintain three strictly separated boundary interfaces:

1. **Prediction Ports (`BoundaryOut(0..K_obs)`):** Scored via calibrated prequential KT log-likelihood ratio against the null model.
2. **Action / Query Ports (`BoundaryOut(K_obs..K_obs + K_act)`):** Un-scored outputs driving Pearl $\text{do}(X_c := v)$ channel overrides, Angluin $L^*$ query symbols, or discrete environment actions. Earn **zero** self-fulfilling prediction reward.
3. **Goal / Target Predicate Interface (M8+):** A sparse, binary or discrete goal predicate $G(s_t) \in \{0, 1\}$ (or explicit target-state specification) emitted by the environment. $G$ guides counterfactual rollout search and policy compilation, but is never injected as a dense shaping reward into the world-model metabolic economy. Two pre-declared regimes keep the epistemic/teleological separation (§1.2) exact:
   * **Specified goal (M8a):** $G$ is supplied as a target-state specification the planner evaluates directly on predicted states. Tests planning in isolation from goal learning.
   * **Observed goal (M8b):** $G(s_t)$ is presented on an ordinary **prediction port** and scored by prequential KT like any other observation. *Predicting* $G$ is epistemic and earns or pays bits under the normal conservation law; only *selecting actions* to make predicted $G = 1$ is teleological. $G$ never receives a bonus beyond its calibrated prediction reward, so a world model cannot be subsidised for being goal-relevant.

### 2.5 Zero Magic Numbers & Derived Scaling Laws

Every numerical constant in the learner and verification suites must be catalogued in `docs/parameter_inventory.md` under one of six classes (*Derived*, *Milestone-Scoped Scaffolding*, *Pre-registered*, *Search bound*, *Compute guardrail*, or *Numerical guard*). When scaling an axis ($\tau, K, k, N$, planning horizon $H$, or library size $|\mathcal{L}|$), tuning constants empirically is forbidden: scaffolding scalars must be replaced by mathematically derived **Derived Scaling Laws** with zero free parameters. Every limit must emit an observable telemetry counter; compute guardrails (`max_nodes`) binding in an accepted run unconditionally exclude the case (`excluded_cases == 0` required).

### 2.6 Statistical Policy, Holdout Governance, and Retained-Baseline Regression Gate

Charter v3 §2.8 is carried forward in full and extended for Phase II benchmarks:

1. **Regime Stratification & Per-Task FWER (`StratifiedGateAudit` in `src/stats.rs`):**
   * **No cross-regime pooling:** Clean ($\varepsilon = 0.0$) and Noisy ($\varepsilon > 0.0$) strata are never pooled.
   * **Per-task FWER:** For a stratum with $M_{\text{stratum}}$ tasks at $\alpha_{\text{FWER}} = 0.01 / M_{\text{stratum}}$, **every individual task** must pass its exact binomial lower-tail test and across-bank homogeneity test. Clean strata additionally require per-seed conjunction where applicable.
2. **Finite Per-Task Tail Metrics (Option D):** Every per-task audit records finite worst-case and quantile `tail_metrics` via `update_max_finite` / `update_min_finite` (never serializing `INFINITY` as JSON `null`).
3. **Global Owner-Scoped Seed Ledger & Unconditional Sealing:** All exploratory, dev, confirmation, and single-shot holdout seed ranges are registered globally in `src/stats.rs` from Phase 0b of each milestone. Consumed confirmation and holdout banks are sealed unconditionally (`allow_with_flag: false`) immediately after execution—pass or fail—and may never be reopened.
4. **Mandatory Retained-Baseline Regression Gate:** Before any S3 holdout authorization or S4 closeout request, `python3 scripts/check_retained_baselines.py --require-clean` must pass on a clean git tree (`git_dirty: false`, forbidding `--fast`, `--skip-golden`, and prose-only or pooled-only sign-offs).
5. **Phase II Verification Axes:** In addition to M0–M6 stationary/interventional streams, Charter v4 suites add:
   * **Out-of-distribution (OOD) scaling holdouts:** Train on board/grid size $S$, evaluate zero-shot on $2S$ to verify algorithmic generalization rather than memorized lookup circuits.
   * **Lifelong non-resetting curriculum runs:** Measure palette size, maximum reuse depth, and net compression slope across sequential task curricula (20–50 tasks) without resetting the library.
   * **Adaptive and self-play opponent harnesses (M9+):** Evaluate game-playing policies against both optimal, noisy, and dynamically switching opponents so brittle fixed-opponent exploits cannot pass.
   * **Oracle-substitution decomposition (M8+):** Every agency milestone runs, alongside the full learner, arms in which one upstream organ is replaced by its oracle: the ground-truth simulator in place of the learned world model, and an exhaustive or optimal planner in place of bounded rollouts (and, from M9, oracle policies in place of compiled ones). A failed hypothesis is then attributed to a specific organ (*model not learned*, *planner insufficient*, *compilation lossy*) rather than to the stack as a whole. Oracle arms are diagnostic; they never count toward attainment.
   * **Persistent-library canary (M7+):** From M7 onward, one non-resetting library is carried across every milestone's exploratory tasks, seeded from the M4c/M5 handoff witnesses. Palette size, reuse depth, net compression slope, and regressions on earlier tasks are logged at every milestone. It is non-gating (Rule 8), but it shows interference, library bloat, and retrieval cost years before M11 tests them formally.

---

## 3. A Two-Layer Architecture (Extended for Agency & Abstraction)

Arkhe maintains its strict separation between the **structural layer** (engineering: *where circuits come from*) and the **logical layer** (deductive alchemy: *what new truths, abstractions, and policies follow from what is held*):

* **The Structural Layer (`src/structural/`):** Coordinate-free directed multigraphs (`substrate::Circuit`), exact metabolic credit and macro-atomic routing, additive residual sprouting, **predicate-gated conditional sprouting** (M7), bounded counterfactual rollout search (M8), **addressable dynamic working memory** (M11), and **MDL-priced palette retrieval indexing** (M11).
* **The Logical Layer (conceptual; currently `src/structural/egraph/`, `src/structural/promotion/`, `src/structural/proof_checker/`):** E-graph equality saturation, formal `EquivalenceCertificate` verification, `ProvenIsomorphic` $\alpha$-equivalence, `ClassARepeat` lifting into **relational / slot-polymorphic templates** (M10), and **System 2 $\to$ System 1 policy compilation** (M9).

---

## 4. Core Mechanisms for Charter v4

### 4.1 Conditional / Piecewise Circuit Growth (M7)

Additive residual boosting ($\hat{y} = y_1 + \hat{r}_1 + \dots$) excels on algebraic laws and cellular automata but stalls on piecewise discrete worlds (*"if obstacle ahead, position stays fixed; else position += 1"*), where global mutual information dilutes conditional structure. **Predicate-gated sprouting** splits a structured residual stream on a learned `EQZ`/comparison guard, growing guarded branches that sleep subsequently simplifies via e-graphs.

### 4.2 World-Model Planning and Policy Compilation (M8–M9)

* **System 2 (Deliberative Planning, M8):** Given a causally verified world model and a goal predicate $G$, the learner executes bounded counterfactual rollouts using M4a's autonomous loopback simulator to select goal-achieving action sequences. Reality mismatches during execution automatically feed M6's counterexample buffer to repair the world model.
* **System 1 (Policy Compilation, M9):** During sleep, recurring goal-directed action mappings discovered by System 2 rollouts are consolidated into verified reactive or stateful **policy macros**. Wake execution invokes compiled policies directly when context guards match, falling back to System 2 planning only on novel or surprising states—slashing wake compute while preserving causal adaptability.
* **Policy provenance and invalidation (M9):** Every compiled policy macro records the world-model structures (and their structure epochs) its source rollouts depended on. Refuting or excising any of those structures (§1.3, M6 `CounterexampleBuffer`) demotes the dependent policies to System 2 until they are recompiled. A policy is never more trusted than the model it was derived from.
* **Exploration under sparse goals (M8):** Before $G = 1$ has been observed or reached, the agent needs a principled data-gathering drive. M8 reuses M6's epistemic query generators (comparator-distinguishing, sensitivity falsification, least-observed coverage) as the exploration policy. No separate novelty bonus is introduced, and how compute is split between exploring and pursuing the goal remains an explicitly hand-engineered meta-rule until M12.
* **Stochastic transitions (scoped):** Arkhe circuits are deterministic point forecasters scored under an observation-noise channel. Genuinely stochastic transitions, such as slippery FrozenLake, are a different object: the correct model is a conditional distribution, not a noisy function, and planning over it needs expected-value or chance-node search. M8 confirmatory gates therefore use **deterministic transition dynamics** (Clean and observation-Noisy strata). Stochastic dynamics enter only after a pre-registered representational design is ratified by a DR, and that design must preserve exact conservation. Candidates are explicit exogenous chance channels, or conditional KT count forecasts over a guarded context.

### 4.3 Relational and Slot-Polymorphic Abstraction (M10)

Channel-indexed propositional wiring forces a learner to re-learn identical local rules (e.g., "three in a row" or neighbor interactions) separately for every board square or entity slot. Generalizing M4c's `ClassARepeat` into **parameterized, slot-polymorphic macros** allows a single verified axiom to be instantiated over arbitrary interchangeable channel/entity indices while paying one template MDL cost—unlocking zero-shot size transfer.

### 4.4 Dynamic Working Memory and Palette-Indexed Search (M11)

Fixed `DELAY` wires cannot scale to arbitrary-horizon partial observability or algorithmic data structures (stacks, maps, key tracking). M11 introduces exact, MDL-priced addressable read/write state alongside a learned **residual-to-macro retrieval index** so structural search scales sub-linearly as the verified library grows past 100+ axioms.

### 4.5 Partial Meta-Level Closure (M12)

To move toward Charter v3 §10's long-term horizon without premature instability, M12 represents bounded meta-level policies—such as curiosity-vs-goal rollout allocation and candidate-macro scoring—as evolvable, MDL-audited substrate modules competing directly against hand-engineered M11 meta-rules on unseen task families.

---

## 5. Hypotheses (H11–H16)

Hypotheses H1–H10 (Foundational Epistemology) are defined in [Charter v3](foundational_research_charter_v3.md), which is archived once M6a and M6b are both closed. Charter v4 tests six new falsifiable hypotheses:

* **H11 (Conditional Growth & Macro-Atomic Scaling — M7):** Predicate-gated conditional sprouting beats purely additive residual boosting on piecewise discrete state machines under 1:1 compute parity, while macro-atomic credit routing and event-driven diagnostics preserve $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$ within $10^{-11}$ bits and remove fixed `max_nodes` / `max_ring_period` scaling bottlenecks.
* **H12 (World-Model Agency — M8):** Bounded counterfactual rollout planning over a causally verified M6 world model achieves strictly superior sample efficiency and non-stationary transition adaptability compared to model-free tabular and CGP baselines **and to tabular model-based baselines** (count-based MDP model with value iteration / R-MAX, Dyna-Q) on discrete goal-directed environments. Beating model-free learners in small deterministic worlds is close to guaranteed for any model-based method, so the informative claim is the one against tabular model-based agents. It is measured on **(i)** goal success from states and transitions not yet visited, where a compact generalising law should succeed and a lookup model cannot, and **(ii)** episodes to recover after a localised mid-episode rule change, where a refuted law is repaired once rather than state by state.
* **H13 (System 2 $\to$ System 1 Policy Compilation — M9):** Consolidating recurring deliberative rollout decisions into verified reactive/stateful policy macros during sleep strictly reduces wake compute ticks while preserving win/goal rates and retaining adaptability under adversarial opponent switches.
* **H14 (Relational & Slot-Polymorphic Transfer — M10):** Lifting repeated local structures into parameterized slot-polymorphic macros beats propositional scratch circuits on out-of-distribution board/grid size transfer ($S \to 2S$) after paying full template description length.
* **H15 (Dynamic Working Memory & Sub-Linear Library Retrieval — M11):** Addressable read/write memory enables exact solution of partially observable and stack/queue algorithmic tasks intractable for fixed `DELAY` circuits, and residual-to-macro retrieval indexing scales sub-linearly with library size ($|\mathcal{L}| \ge 100$) across lifelong non-resetting curricula without catastrophic forgetting.
* **H16 (Partial Meta-Level Closure — M12):** Substrate-represented, MDL-audited meta-policies (search/planning allocation) match or exceed hand-engineered M11 meta-rules on unseen procedural task families while sustaining positive palette growth and reuse depth.

---

## 6. Milestones (M7–M12) and Governance

### 6.1 Phase I Summary (Defined in Charter v3)

| Stage | Hypothesis | Focus | Status |
| :--- | :--- | :--- | :--- |
| **M0–M3** | H1–H4 | Exact $\mathbb{Z}_{2^k}$ simulator, debt economy, residual neurogenesis, comparators, free-rider excision | **Completed** |
| **M4a–M4c** | H5–H8 | Consistency sleep (S-A), e-graph theorem consolidation, cross-family transfer & Level-2 composition | **Completed** |
| **M5** | H9 | Variable/heterogeneous bit-width scaling ($k \in \{1,2,4,8\}$), `TRUNC` homomorphic lifting | **Completed** |
| **M6** | H10 | Active Pearl $\text{do}()$ intervention & Angluin $L^*$ query falsification | **M6a closed, M6b open** ([DR #73](decision_records.md#dr-73)) |

### 6.2 Phase II Active Roadmap (Charter v4: M7–M12)

| Milestone | Hypothesis | Core Capability | Benchmark Progression | Primary Kill / Revisit Criterion |
| :--- | :--- | :--- | :--- | :--- |
| **M7a** | H11 (infrastructure) | Compiled/SIMD execution lowering, macro-atomic credit routing, event-driven diagnostics, a **scaling characterisation** (empirical ticks-to-lock, ledger compute, and wall-clock curves against $K$, $N$, period, and $k$), and a Derived Scaling Law replacing the `max_ring_period = 6` / `max_nodes = 32` caps | Retained M0–M6 suites (bit-identical or conservation-identical where claimed), plus scaling sweeps over existing task families | Lowering is not bit-identical, macro-atomic credit drifts $> 10^{-11}$ from exact conservation, or the scaling curves show super-polynomial growth that no derived law removes (escalate before M7b) |
| **M6b** | H10 (item 4) | Active $L^*$-style queries (`C4`, `G6.5`), carried over from M6. Starts with a new feasibility census on the post-M7a learner; needs its own plan and fresh banks | `C4` `ActiveQueryTransducer` | Set in its own plan. An `S4` or a recorded kill is required before M8 pre-registration ([DR #73](decision_records.md#dr-73)) |
| **M7b** | H11 (science) | **Predicate-gated conditional sprouting**; `SHR1`/`LT` ablation | Piecewise modular automata, `T3b_CounterModN`, bit-serial arithmetic, 1D/2D rule-based state machines (up to $K = 16, N = 128$), encoded-position gridworld transition laws (the M8 world models, learned passively) | Conditional sprouting fails to beat additive boosting under 1:1 compute parity |
| **M8** | H12 | Sparse goal predicate (specified → observed, §2.4); bounded counterfactual rollout planning via M4a loopback + M6 causal world model; reality-mismatch counterexample repair; M6 epistemic queries as exploration (§4.2) | **Deterministic**, fully observed, encoded-state discrete worlds: Gymnasium ToyText CliffWalking, deterministic FrozenLake, Taxi, and procedurally generated small mazes with held-out layouts. Stochastic FrozenLake is exploratory only (§4.2) | World-model planning fails to beat tabular model-based baselines on unvisited-state generalisation or rule-shift recovery, with the oracle-model arm (§2.6) attributing the failure |
| **M9** | H13 | Sleep-time **System 2 $\to$ System 1 policy compilation** into verified reactive/stateful policy macros with context guards and provenance invalidation (§4.2) | Arithmetic perfect-information games that fit the $\mathbb{Z}_{2^k}$ substrate without relational lifting: subtraction games ($n \bmod (m+1)$), multi-heap **Nim**, **Hexapawn**, each against optimal, noisy, and switching opponents; recurring-route M8 mazes | Compiled policies fail to reduce wake compute while preserving win rate, or overfit fixed opponents and collapse under opponent switches |
| **M10** | H14 | **Relational & slot-polymorphic macros** (generalizing `ClassARepeat` over interchangeable channel/entity slots with single template MDL cost) | Zero-shot size transfer: **Tic-Tac-Toe** $3 \times 3 \to$ $k$-in-a-row on $5 \times 5$, tiny Sokoban, cell-indexed gridworlds, 4-bit $\to$ 16-bit algorithms; 1D-ARC and simplified 2D-ARC grid transforms | Parameterized macros fail to beat propositional scratch circuits on OOD sizes after paying template description bits |
| **M11** | H15 | **Addressable dynamic working memory** (beyond fixed `DELAY`) and **residual-to-macro retrieval indexing** for large libraries ($|\mathcal{L}| \ge 100$) | Partially observable mazes and egocentric MiniGrid (DoorKey, multi-room; key/map memory), stack/queue algorithmic tasks (bracket matching, sorting), 30-task lifelong non-resetting curricula seeded by the §2.6 persistent-library canary | Retrieval scales worse than sub-linearly with library size, or continual curriculum stalls on reuse depth / suffers catastrophic forgetting |
| **M12** | H16 | **Partial meta-level closure**: represent planning/search allocation heuristics as evolvable, MDL-audited substrate modules | Open-ended multi-agent self-play (Connect-4-mini, Capture-the-Flag grid) & unbounded procedural task generators | Self-modified meta-policies fail to match or exceed hand-engineered M11 meta-rules on unseen task families |

**Benchmark admissibility rule.** A benchmark may be confirmatory in milestone $M_n$ only if its world model is representable with capabilities attained by $M_{n-1}$ plus the single organ under test in $M_n$. Representability is shown by a hand-built reference circuit within the current derived `max_nodes` law, recorded in the pre-registration. A benchmark that also needs a later organ is admitted only in the exploratory phase, or with that organ replaced by its oracle (§2.6). This keeps a failure attributable to the hypothesis under test, not to a missing prerequisite. Tic-Tac-Toe line detection, for example, needs relational lifting (M10), and egocentric MiniGrid needs working memory (M11).

**Phase II pathfinder.** Alongside the milestone sequence, one disposable, non-gating **end-to-end vertical slice** is maintained: a single canonical environment (a small deterministic maze with a key and a door) driven through the whole M7–M12 stack, with every organ not yet built replaced by its oracle or a stub. Each milestone swaps one oracle for the real organ and records which organ is now the binding constraint on the pathfinder's success and compute. Integration problems (interfaces, goal evaluation, exploration, library growth) surface at the cheapest possible point, and the roadmap order is re-validated against evidence each milestone rather than fixed in advance.

### 6.3 Milestone Lifecycle, Exploratory Velocity, and Decision Rights

Every milestone follows the fixed experimental sequence:

1. **Charter hypothesis (§5) $\rightarrow$ lightweight exploratory characterisation:** Because Phase II invents new cognitive organs (conditional sprouting, planning, relational lifting), exploratory characterization must remain lightweight, ungated, and disposable (no pass/fail gates, per Rule 8) until a mechanism earns formal pre-registration.
   * **Mandatory fail-early feasibility census** (generalising M6 Phase 1, `F1`–`F4`): before any learner, economy, or substrate change, a census built only from environments, oracles, and existing learners must show that **(a)** the task isolates the hypothesis (the baseline actually fails where predicted), **(b)** measurable headroom exists between baseline and oracle, and **(c)** the target is recoverable by *some* arm (a positive control). A census showing no headroom or no isolation is recorded as a cheap kill or re-scope, decided by a Level 2 DR, before implementation effort is spent.
2. **Pre-registration (`docs/templates/milestone_plan_template.md`):** Hypotheses, feasibility-backed gates (Rule 9), global owner-scoped dev/confirmation/holdout seed banks, kill/revisit criteria, and `parameter_inventory.md` updates.
3. **Pre-registration sign-off** (User PI or Level 2 Chief Scientist) before confirmatory execution.
4. **Phased implementation under two-level escalation governance:** One phase per commit with golden-trace invariance checks (or Chief Scientist-approved Derived Scaling Law evolution per [`scientific-integrity.md`](instructions/scientific-integrity.md) Rules 2, 4, 5, and 7).
5. **Dev banks $\rightarrow$ confirmation bank (sealed immediately post-run) $\rightarrow$ retained-baseline gate $\rightarrow$ S3 holdout authorization & single-shot holdout (sealed immediately post-run) $\rightarrow$ attainment record in `docs/research_record.md` $\rightarrow$ S4 closeout.**

A kill or revisit outcome is a **successful scientific experiment**. Agents record it in `docs/templates/blocker_report.md` and escalate; they never alter mechanisms, thresholds, or tasks to evade it.

| Decision Domain | Agent Authority | User (Principal Investigator) Authority |
| :--- | :--- | :--- |
| **Mechanical orchestration:** agent lifecycle, `--ff-only` merges, phase ledger/hygiene, quota timers | **Mechanical Coordinator** (zero scientific decisions) | Reviews repo state |
| **Intra-phase execution:** behavior-preserving refactors, localized bug fixes, telemetry wiring, test coverage, file-scope authorizations, exploratory harnesses | **Implementation Workers (2-strike bounded) / Verifiers / Level 1 Senior Scientist** | Reviews commits & exploratory findings |
| **Architecture, parameters, and milestone gates:** Charter §§2–4 amendments, `parameter_inventory.md` Derived Scaling Laws, search/compute bounds, Rule-4 golden re-blessing, Rule-5 binding dispositions, milestone splits (Ma/Mb), S3 holdout authorization, holdout-failure adjudication, and S4 closeout | **Level 2 Chief Scientist** (records ruling as DR # in `docs/decision_records.md`) | Reviews Decision Records (DR #) |
| **Charter-Core Invariants (§§0–1, conservation $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$, holdout isolation) & unresolvable Charter risk** | **Level 2 Chief Scientist** halts execution and escalates via `blocker_report.md` | **Decides** |

### 6.4 Phase II Risk Register

Known frontiers carried into Phase II, each with an owning milestone. Each pre-registration states which entries it touches; each S4 closeout updates their status.

| ID | Risk | Evidence | Owner / Mitigation |
| :--- | :--- | :--- | :--- |
| **R1** | **Observation-noise robustness.** Agency stacks on world models that are fragile under noise | WP3: `k = 1` collapses `20/20 → 0/20` at $q = 0.0251$ despite ~83% channel capacity (open Rule-11 revisit); M4c k=2 Noisy related cells remain the frontier | M7b exploratory noise sweep on conditional sprouting. Until R1 is resolved, Phase II attainment claims are scoped to the strata that pass, never pooled (§2.6) |
| **R2** | **Search and scale caps** (`max_nodes = 32`, `max_ring_period = 6`) make the M8+ world models unrepresentable | `ring_period_bound` Rule-5 (b) carried from M5 into M6 | M7a scaling characterisation and Derived Scaling Law; the benchmark admissibility rule (§6.2) |
| **R3** | **Stochastic transitions** cannot be represented by deterministic point forecasters | §4.2 | Deterministic-only M8 gates; a DR-ratified representational design before any stochastic confirmatory claim |
| **R4** | **Goal evaluation in imagination** | §1.3, §2.4 | M8a specified goal → M8b observed goal |
| **R5** | **Cross-paradigm compute parity**: `ComputeLedger` does not meter external baselines | §7 | Environment-interaction sample efficiency is primary against external baselines, and ledger parity is enforced among Arkhe arms |
| **R6** | **Library growth and interference** before M11's retrieval index exists | — | Persistent-library canary (§2.6) from M7 |
| **R7** | **Governance throughput.** Full confirmation and holdout per milestone multiplied by a higher Phase II kill rate | M0–M6 cadence | Fail-early feasibility census (§6.3) and pre-declared Ma/Mb splits, so expensive banks are spent only on mechanisms that have shown headroom |

---

## 7. Experimental Standards

* **Metrics:** Prediction loss in bits per symbol relative to $h_\mu$; total external MDL $L$; ticks to lock; wake compute ticks saved by policy compilation; sample efficiency (environment episodes/ticks to goal); zero-shot OOD size-transfer accuracy; palette size, maximum reuse depth, and net compression slope across lifelong curricula.
* **Baselines:**
  * *World modeling:* Random circuit search, $(1+\lambda)$ CGP, Context-Tree Weighting (CTW), Berlekamp–Massey, and small online RNNs.
  * *Agency & Games (M8+):* Tabular Q-learning / Dyna-Q, **tabular model-based planners** (count-based MDP model + value iteration, R-MAX), model-free CGP policy evolution, bounded-depth minimax / MCTS (with oracle vs. learned models), and adaptive/switching opponents. The **same Arkhe planner on the ground-truth simulator** is a mandatory upper-bound arm (§2.6 oracle substitution).
  * *Abstraction & libraries (M10+):* A library-learning program-synthesis baseline in the wake–sleep / refactoring-compression lineage, run over an equivalent primitive DSL, so H14/H15 are measured against the closest existing approach and not only against Arkhe's own propositional ablation.
* **Ablations:** Conditional vs. additive sprouting; `SHR1`/`LT` vs. core primitives; System 2 planning only vs. System 2 + System 1 compilation; relational templates vs. propositional copies; indexed retrieval vs. linear library scan; substrate meta-policies vs. hand-engineered meta-rules.
* **Equal compute:** Every comparative evaluation *among Arkhe arms* (sleep vs. wake, compiled policy vs. planning, conditional vs. additive) enforces strict 1:1 logical compute parity via `ComputeLedger`. External baselines (tabular RL, MCTS, program synthesis) are not metered by `ComputeLedger`. Against them the **primary axis is environment interactions** (samples, episodes), with a pre-registered operation-count proxy and wall-clock reported as secondary axes. No claim may rest on a cross-paradigm compute equivalence that has not been pre-registered.
* **Reproducibility:** Portable, version-stable domain-separated `ChaCha8Rng` streams; every JSON report embeds Git commit SHA, `git_dirty: false`, and 128-bit FNV-1a hashes of `src/` and `Cargo.lock`.

---

## 8. Long-Term Horizon (Beyond Charter v4)

1. **Full Meta-Level Closure:** Extending M12's partial closure so all growth, pruning, verification, and planning rules are represented, verified, and evolved within the substrate itself.
2. **General Algorithmic & ARC-AGI-Class Synthesis:** Scaling relational abstraction (M10) and dynamic memory (M11) to open-ended visual-symbolic reasoning benchmarks requiring few-shot program induction.
3. **Open-Ended Multi-Agent Ecosystems:** Unbounded co-evolution of verified world models and compiled policies in rich multi-agent discrete worlds.
4. **The Continuum Limit ($k \to \infty$):** Rigorous mathematical characterization of finite-resolution Lyapunov exponents and dynamical phase transitions as bit-width scales.

---

## 9. Foundational Reading and Intellectual Lineage

The project's reading list and intellectual lineage are preserved in [the Charter intellectual lineage archive](archive/charter_intellectual_lineage.md).

---

## Appendix A: Decision Record

New decision records must be appended to [docs/decision_records.md](decision_records.md). Historical Charter v1–v3 records are preserved in:

* `#1–#50`: [docs/archive/decision_records_m0_m4a.md](archive/decision_records_m0_m4a.md)
* `#51–#56`: [docs/archive/decision_records_m4b.md](archive/decision_records_m4b.md)
* `#57–#62`: [docs/archive/decision_records_m4c.md](archive/decision_records_m4c.md)
* `#63+`: [docs/decision_records.md](decision_records.md) (including M5, M6, and Charter v4 rulings)
