# Foundational Research Charter v4: Axiomatic Neurogenesis, Agency, and Open-Ended Learning

**Status:** Authoritative research charter for Phase II (**Agency, Abstraction & Scale: M7–M12**); supersedes [Charter v3](archive/foundational_research_charter_v3.md) (Phase I: **Foundational Epistemology: M0–M6**, archived upon M6 S4 closeout). Per-milestone status lives in [§6](#6-milestones-m7m12-and-governance). Charter [§2.6](#26-statistical-policy-holdout-governance-and-retained-baseline-regression-gate) statistical, seed-isolation, and retained-baseline regression policies apply to every milestone.

**Provenance & Decision Record:** Version 4 carries forward all surviving invariants, conservation laws, and governance rulings from Charter v3 (D1–D4, DR #29–#72), consolidates the operational role hierarchy refined during M5–M6 (Mechanical Coordinator, Level 1 Senior Scientist, Level 2 Chief Scientist, User PI), and introduces the architectural, experimental, and benchmark standards required to transition Arkhe from a verified causal world-modeler into a goal-directed, relationally abstracting, scalable reasoner. [Appendix A](#appendix-a-decision-record) points to the active and archived decision records.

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
3. **Counterfactual Planning (deduction over future trajectories):** Given a sparse goal predicate, the learner uses its causally verified world model (M6) and autonomous loopback simulator (M4a) to roll out bounded action sequences *in imagination*. When reality contradicts a planned rollout, the mismatch automatically feeds M6's tagged `CounterexampleBuffer` to repair the world model.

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
* **Strict Gate on New Semantic Primitives:** Adding new Level-0 primitives expands both the structural search branching factor and the e-graph rewrite theory. New semantic primitives are **forbidden by default** unless justified by a pre-registered ablation. Charter v4 authorizes exactly one candidate primitive ablation in **M7**: **ordering / high-bit extraction** (`SHR1` or `LT`), tested against the existing primitive set on piecewise and modular-wrap benchmarks under 1:1 compute parity.

### 2.2 Execution Lowering vs. Semantic Primitives

Charter v4 draws a strict boundary between **semantic primitives** (the logical vocabulary exposed to structural search and e-graph verification) and **execution lowering** (how verified circuits are executed on host hardware):

* **Compiled / Fused Execution:** Verified, immutable library macros and static circuit regions may be lowered to fused Rust closures, compact bytecode, or SIMD/bit-parallel kernels to accelerate wall-clock simulation by $10\text{--}100\times$.
* **Invariance Guarantee:** Execution lowering must be bit-identical to reference Level-0 evaluation and must **never** alter logical work metering (`ComputeLedger`), MDL description lengths, or golden traces.

### 2.3 Metabolic Economy, Conservation, and Scaling Optimizations

Arkhe's exact metabolic conservation identity established in M1a–M6 remains an inviolable Charter invariant:

$$\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$$

within numerical tolerance ($10^{-11}$ bits). To scale to larger circuits and libraries without relaxing conservation or inviting free-rider parasitism, Charter v4 forbids lowering accounting fidelity on "stable" axioms. Instead, it mandates **granularity-preserving optimizations**:

1. **Macro-Atomic Credit Routing (M7):** Once a macro is formally verified and immutable, each call site is treated as a single atomic node in retrograde credit, eligibility, and sensitivity calculations rather than expanding its internal Level-0 graph every tick. The call site still pays its exact MDL cost and can still starve if the environment shifts, while internal nodes incur zero per-tick accounting overhead.
2. **Event-Driven Diagnostics (M7):** Full candidate search and exact sensitivity passes are suspended on prediction ports whose prequential residual is locked at the noise floor, waking strictly upon a prequential KT surprise spike.

### 2.4 Boundary Contract: Observation, Intervention, and Goal Predicates

Building on M6's typed boundary separation (`action_output_count`), `Circuit` and `InteractiveGenerator` maintain three strictly separated boundary interfaces:

1. **Prediction Ports (`BoundaryOut(0..K_obs)`):** Scored via calibrated prequential KT log-likelihood ratio against the null model.
2. **Action / Query Ports (`BoundaryOut(K_obs..K_obs + K_act)`):** Un-scored outputs driving Pearl $\text{do}(X_c := v)$ channel overrides, Angluin $L^*$ query symbols, or discrete environment actions. Earn **zero** self-fulfilling prediction reward.
3. **Goal / Target Predicate Interface (M8+):** A sparse, binary or discrete goal predicate $G(s_t) \in \{0, 1\}$ (or explicit target-state specification) emitted by the environment. $G$ guides counterfactual rollout search and policy compilation, but is never injected as a dense shaping reward into the world-model metabolic economy.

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

---

## 3. A Two-Layer Architecture (Extended for Agency & Abstraction)

Arkhe maintains its strict separation between the **structural layer** (engineering: *where circuits come from*) and the **logical layer** (deductive alchemy: *what new truths, abstractions, and policies follow from what is held*):

* **The Structural Layer (`src/structural/`):** Coordinate-free directed multigraphs (`substrate::Circuit`), exact metabolic credit and macro-atomic routing, additive residual sprouting, **predicate-gated conditional sprouting** (M7), bounded counterfactual rollout search (M8), **addressable dynamic working memory** (M11), and **MDL-priced palette retrieval indexing** (M11).
* **The Logical Layer (`src/logical/`):** E-graph equality saturation, formal `EquivalenceCertificate` verification, `ProvenIsomorphic` $\alpha$-equivalence, `ClassARepeat` lifting into **relational / slot-polymorphic templates** (M10), and **System 2 $\to$ System 1 policy compilation** (M9).

---

## 4. Core Mechanisms for Charter v4

### 4.1 Conditional / Piecewise Circuit Growth (M7)

Additive residual boosting ($\hat{y} = y_1 + \hat{r}_1 + \dots$) excels on algebraic laws and cellular automata but stalls on piecewise discrete worlds (*"if obstacle ahead, position stays fixed; else position += 1"*), where global mutual information dilutes conditional structure. **Predicate-gated sprouting** splits a structured residual stream on a learned `EQZ`/comparison guard, growing guarded branches that sleep subsequently simplifies via e-graphs.

### 4.2 World-Model Planning and Policy Compilation (M8–M9)

* **System 2 (Deliberative Planning, M8):** Given a causally verified world model and a goal predicate $G$, the learner executes bounded counterfactual rollouts using M4a's autonomous loopback simulator to select goal-achieving action sequences. Reality mismatches during execution automatically feed M6's counterexample buffer to repair the world model.
* **System 1 (Policy Compilation, M9):** During sleep, recurring goal-directed action mappings discovered by System 2 rollouts are consolidated into verified reactive or stateful **policy macros**. Wake execution invokes compiled policies directly when context guards match, falling back to System 2 planning only on novel or surprising states—slashing wake compute while preserving causal adaptability.

### 4.3 Relational and Slot-Polymorphic Abstraction (M10)

Channel-indexed propositional wiring forces a learner to re-learn identical local rules (e.g., "three in a row" or neighbor interactions) separately for every board square or entity slot. Generalizing M4c's `ClassARepeat` into **parameterized, slot-polymorphic macros** allows a single verified axiom to be instantiated over arbitrary interchangeable channel/entity indices while paying one template MDL cost—unlocking zero-shot size transfer.

### 4.4 Dynamic Working Memory and Palette-Indexed Search (M11)

Fixed `DELAY` wires cannot scale to arbitrary-horizon partial observability or algorithmic data structures (stacks, maps, key tracking). M11 introduces exact, MDL-priced addressable read/write state alongside a learned **residual-to-macro retrieval index** so structural search scales sub-linearly as the verified library grows past 100+ axioms.

### 4.5 Partial Meta-Level Closure (M12)

To move toward Charter v3 §10's long-term horizon without premature instability, M12 represents bounded meta-level policies—such as curiosity-vs-goal rollout allocation and candidate-macro scoring—as evolvable, MDL-audited substrate modules competing directly against hand-engineered M11 meta-rules on unseen task families.

---

## 5. Hypotheses (H11–H16)

Hypotheses H1–H10 (Foundational Epistemology) are archived with [Charter v3](archive/foundational_research_charter_v3.md). Charter v4 tests six new falsifiable hypotheses:

* **H11 (Conditional Growth & Macro-Atomic Scaling — M7):** Predicate-gated conditional sprouting beats purely additive residual boosting on piecewise discrete state machines under 1:1 compute parity, while macro-atomic credit routing and event-driven diagnostics preserve $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$ within $10^{-11}$ bits and remove fixed `max_nodes` / `max_ring_period` scaling bottlenecks.
* **H12 (World-Model Agency — M8):** Bounded counterfactual rollout planning over a causally verified M6 world model achieves strictly superior sample efficiency and non-stationary transition adaptability compared to equal-compute model-free tabular and CGP baselines on discrete goal-directed environments.
* **H13 (System 2 $\to$ System 1 Policy Compilation — M9):** Consolidating recurring deliberative rollout decisions into verified reactive/stateful policy macros during sleep strictly reduces wake compute ticks while preserving win/goal rates and retaining adaptability under adversarial opponent switches.
* **H14 (Relational & Slot-Polymorphic Transfer — M10):** Lifting repeated local structures into parameterized slot-polymorphic macros beats propositional scratch circuits on out-of-distribution board/grid size transfer ($S \to 2S$) after paying full template description length.
* **H15 (Dynamic Working Memory & Sub-Linear Library Retrieval — M11):** Addressable read/write memory enables exact solution of partially observable and stack/queue algorithmic tasks intractable for fixed `DELAY` circuits, and residual-to-macro retrieval indexing scales sub-linearly with library size ($|\mathcal{L}| \ge 100$) across lifelong non-resetting curricula without catastrophic forgetting.
* **H16 (Partial Meta-Level Closure — M12):** Substrate-represented, MDL-audited meta-policies (search/planning allocation) match or exceed hand-engineered M11 meta-rules on unseen procedural task families while sustaining positive palette growth and reuse depth.

---

## 6. Milestones (M7–M12) and Governance

### 6.1 Phase I Summary (Archived in Charter v3)

| Stage | Hypothesis | Focus | Status |
| :--- | :--- | :--- | :--- |
| **M0–M3** | H1–H4 | Exact $\mathbb{Z}_{2^k}$ simulator, debt economy, residual neurogenesis, comparators, free-rider excision | **Completed** |
| **M4a–M4c** | H5–H8 | Consistency sleep (S-A), e-graph theorem consolidation, cross-family transfer & Level-2 composition | **Completed** |
| **M5** | H9 | Variable/heterogeneous bit-width scaling ($k \in \{1,2,4,8\}$), `TRUNC` homomorphic lifting | **Completed** |
| **M6** | H10 | Active Pearl $\text{do}()$ intervention & Angluin $L^*$ query falsification | **Phase I Capstone** |

### 6.2 Phase II Active Roadmap (Charter v4: M7–M12)

| Milestone | Hypothesis | Core Capability | Benchmark Progression | Primary Kill / Revisit Criterion |
| :--- | :--- | :--- | :--- | :--- |
| **M7** | H11 | Macro-atomic credit, event-driven diagnostics, compiled/SIMD execution lowering, **predicate-gated conditional sprouting**, `SHR1`/`LT` ablation, removal of fixed `max_ring_period = 6` / `max_nodes = 32` caps | Piecewise modular automata, `T3b_CounterModN`, bit-serial arithmetic, 1D/2D rule-based state machines (up to $K = 16, N = 128$) | Conditional sprouting fails to beat additive boosting under 1:1 compute parity, or macro-atomic credit drifts $> 10^{-11}$ from exact conservation |
| **M8** | H12 | Sparse goal predicate; bounded counterfactual rollout planning via M4a loopback + M6 causal world model; reality-mismatch counterexample repair | Deterministic & stochastic discrete gridworlds (Gymnasium ToyText: CliffWalking, FrozenLake, Taxi; tiny Sokoban / MiniGrid-Empty & DoorKey) | World-model planning fails to beat model-free tabular/CGP baselines on sample efficiency or stalls under mid-episode transition shifts |
| **M9** | H13 | Sleep-time **System 2 $\to$ System 1 policy compilation** into verified reactive/stateful policy macros with context guards | Multi-room MiniGrid families; simple perfect-information turn games (**Nim**, **Hexapawn**, **Tic-Tac-Toe** vs. optimal, noisy, and switching opponents) | Compiled policies fail to reduce wake compute while preserving win rate, or overfit fixed opponents and collapse under opponent switches |
| **M10** | H14 | **Relational & slot-polymorphic macros** (generalizing `ClassARepeat` over interchangeable channel/entity slots with single template MDL cost) | Zero-shot size transfer ($3 \times 3 \to 5 \times 5$ board/grid games, 4-bit $\to$ 16-bit algorithms); 1D-ARC and simplified 2D-ARC grid transforms | Parameterized macros fail to beat propositional scratch circuits on OOD sizes after paying template description bits |
| **M11** | H15 | **Addressable dynamic working memory** (beyond fixed `DELAY`) and **residual-to-macro retrieval indexing** for large libraries ($|\mathcal{L}| \ge 100$) | Partially observable mazes (key/map memory), stack/queue algorithmic tasks (bracket matching, sorting), 30-task lifelong non-resetting curricula | Retrieval scales worse than sub-linearly with library size, or continual curriculum stalls on reuse depth / suffers catastrophic forgetting |
| **M12** | H16 | **Partial meta-level closure**: represent planning/search allocation heuristics as evolvable, MDL-audited substrate modules | Open-ended multi-agent self-play (Connect-4-mini, Capture-the-Flag grid) & unbounded procedural task generators | Self-modified meta-policies fail to match or exceed hand-engineered M11 meta-rules on unseen task families |

### 6.3 Milestone Lifecycle, Exploratory Velocity, and Decision Rights

Every milestone follows the fixed experimental sequence:

1. **Charter hypothesis (§5) $\rightarrow$ lightweight exploratory characterisation:** Because Phase II invents new cognitive organs (conditional sprouting, planning, relational lifting), exploratory characterization must remain lightweight, ungated, and disposable (no pass/fail gates, per Rule 8) until a mechanism earns formal pre-registration.
2. **Pre-registration (`docs/templates/milestone_plan_template.md`):** Hypotheses, feasibility-backed gates (Rule 9), global owner-scoped dev/confirmation/holdout seed banks, kill/revisit criteria, and `parameter_inventory.md` updates.
3. **Pre-registration sign-off** (User PI or Level 2 Chief Scientist) before confirmatory execution.
4. **Phased implementation under two-level escalation governance:** One phase per commit with golden-trace invariance checks (or Chief Scientist-approved Derived Scaling Law evolution per `docs/instructions/repo-common.md` Rules 2, 4, 5, and 7).
5. **Dev banks $\rightarrow$ confirmation bank (sealed immediately post-run) $\rightarrow$ retained-baseline gate $\rightarrow$ S3 holdout authorization & single-shot holdout (sealed immediately post-run) $\rightarrow$ attainment record in `docs/research_record.md` $\rightarrow$ S4 closeout.**

A kill or revisit outcome is a **successful scientific experiment**. Agents record it in `docs/templates/blocker_report.md` and escalate; they never alter mechanisms, thresholds, or tasks to evade it.

| Decision Domain | Agent Authority | User (Principal Investigator) Authority |
| :--- | :--- | :--- |
| **Mechanical orchestration:** agent lifecycle, `--ff-only` merges, phase ledger/hygiene, quota timers | **Mechanical Coordinator** (zero scientific decisions) | Reviews repo state |
| **Intra-phase execution:** behavior-preserving refactors, localized bug fixes, telemetry wiring, test coverage, file-scope authorizations, exploratory harnesses | **Implementation Workers (2-strike bounded) / Verifiers / Level 1 Senior Scientist** | Reviews commits & exploratory findings |
| **Architecture, parameters, and milestone gates:** Charter §§2–4 amendments, `parameter_inventory.md` Derived Scaling Laws, search/compute bounds, Rule-4 golden re-blessing, Rule-5 binding dispositions, milestone splits (Ma/Mb), S3 holdout authorization, holdout-failure adjudication, and S4 closeout | **Level 2 Chief Scientist** (records ruling as DR # in `docs/decision_records.md`) | Reviews Decision Records (DR #) |
| **Charter-Core Invariants (§§0–1, conservation $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$, holdout isolation) & unresolvable Charter risk** | **Level 2 Chief Scientist** halts execution and escalates via `blocker_report.md` | **Decides** |

---

## 7. Experimental Standards

* **Metrics:** Prediction loss in bits per symbol relative to $h_\mu$; total external MDL $L$; ticks to lock; wake compute ticks saved by policy compilation; sample efficiency (environment episodes/ticks to goal); zero-shot OOD size-transfer accuracy; palette size, maximum reuse depth, and net compression slope across lifelong curricula.
* **Baselines:**
  * *World modeling:* Random circuit search, $(1+\lambda)$ CGP, Context-Tree Weighting (CTW), Berlekamp–Massey, and small online RNNs.
  * *Agency & Games (M8+):* Tabular Q-learning / Dyna-Q, model-free CGP policy evolution, bounded-depth minimax / MCTS (with oracle vs. learned models), and adaptive/switching opponents.
* **Ablations:** Conditional vs. additive sprouting; `SHR1`/`LT` vs. core primitives; System 2 planning only vs. System 2 + System 1 compilation; relational templates vs. propositional copies; indexed retrieval vs. linear library scan; substrate meta-policies vs. hand-engineered meta-rules.
* **Equal compute:** Every comparative evaluation (sleep vs. wake, compiled policy vs. planning, Arkhe vs. baselines) enforces strict 1:1 logical compute parity via `ComputeLedger`.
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
