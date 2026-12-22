# Milestone M6: Action & Interventional Falsification (`H10`) — Scientific Pre-Registration

**Date:** 2026-12-18  
**Status:** `Draft awaiting user sign-off`  
**Companion Execution Plan:** [Milestone M6 Verification Governance, Parameter Inventory & Phased Execution Plan](milestone_6_execution.md) (global seed ledger, parameter inventory & Rule-5 binding dispositions, Phase 0 hygiene/guards, Phase 1–7 deliverables & executable allowlists, harness-neutral playbook)  
**Charter Links:** [Charter v3](foundational_research_charter_v3.md), [Parameter Inventory](parameter_inventory.md), [Research Record](research_record.md), [Decision Records](decision_records.md), [Milestone Invariants](milestone_invariants.md)\
**Handoff Baseline:** Clean post-M5 + pre-M6 refactoring (`R0`–`R4`) baseline [`retained_baselines_pre_m6_refactor.json`](evidence/m5/retained_baselines_pre_m6_refactor.json) (`8cb70f6`, `source_tree_fnv1a128 = 85a37c99d374590179445ef7c9cd54ac`, `38/38` gates across `m2a`–`m5` + `golden_traces`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`), M5 `S4` closeout [`DR #68`](decision_records.md), and M5 witness [`reusable_axiom_m5_trunc_witness.json`](evidence/m5/reusable_axiom_m5_trunc_witness.json).

---

## 1. Charter Hypotheses, Codebase Delta & Decision Rights

### 1.1 Hypotheses Tested (`H10`) & Explicit Non-Goals

- **Primary hypothesis ([Charter §6 H10](foundational_research_charter_v3.md#6-hypotheses), [§1.2](foundational_research_charter_v3.md#12-what-true-means-in-this-system), [§1.4](foundational_research_charter_v3.md#14-the-aim-is-deductive-not-a-physics-simulation), [§4.5](foundational_research_charter_v3.md#45-observation-first-action-later), [§7 M6](foundational_research_charter_v3.md#7-milestones)):**
  > *Interventions refute spurious but self-consistent theories that sleep cannot refute.*
  1. **Interventional refutation of confounded correlations (`G6.3a` — `C1` `SpuriousFork` & `C2` `SpuriousComparatorPair`):** In deterministic $\mathbb{Z}_{2^k}$ environments ($k \in \{1, 2\}$ confirmatory; $k = 4$ exploratory) where a latent driver $U$ induces an accidental cross-channel equality $B(t+1) = g(A(t))$ that holds on `100%` of passive ticks and is strictly cheaper in MDL than the true causal mechanism ($C \to B$ or autonomous $U \to B$), **both** passive wake-only (`P-W`) and passive wake+sleep (`P-S`, Arms `S-A` and `S-B`) remain trapped in the spurious theory. Under equal compute and *observation first, action later* ([§4.5](foundational_research_charter_v3.md#45-observation-first-action-later)), an active learner (`I`) probes $\text{do}(A(t) := a^*)$ via `BoundaryOut`, refutes the spurious pathway, retains the counterexample through later wake and sleep, and achieves strictly superior **causal generalization** over `P-W` and `P-S` across both `Clean` ($\varepsilon = 0$) and `Noisy` ($\varepsilon > 0$) strata.
  2. **Targeted distinguishing queries vs. uninformed perturbation (`G6.3b`):** Holding the substrate, refutation mechanics, counterexample buffer, and action budget identical, comparing epistemically guided queries (`I`, driven by Arkhe's existing exact counterfactual sensitivity and comparator divergence) against uninformed random interventions (`I-Rand`) isolates the efficiency gain of **directed falsification** from blind noise injection.
  3. **True structural invariant specificity (`G6.4` — `C3` `TrueCausalChain`):** On matched positive-control environments where $A \to B$ is a **genuine structural causal law** ($\text{do}(A := a^*)$ propagates to $B(t+1) = g(a^*)$), probing produces **zero** wrongful `Clean` refutations, Ville-bounded `Noisy` false-refutation rates, zero lock loss, and non-inferior KT regret, showing that intervention separates *structural invariants* from *accidental coincidences* ([§4.5](foundational_research_charter_v3.md#45-observation-first-action-later), [§10.2](foundational_research_charter_v3.md#10-long-term-horizon)).
  4. **Active $L^*$-style query counterexamples on dormant-branch transducers (`G6.5` — `C4` `ActiveQueryTransducer`):** On Mealy transducers where passive observation ($q_t \equiv 0$) stays in a sub-orbit consistent with a spurious shortcut, query ports ($q_t \neq 0$) uncover counterexamples inaccessible to passive wake or sleep, enabling exact recovery of the full query-conditioned transition law ([§1.4](foundational_research_charter_v3.md#14-the-aim-is-deductive-not-a-physics-simulation), [§4.5](foundational_research_charter_v3.md#45-observation-first-action-later)).
- **Explicit non-goals:**
  - **Closing the meta-level** (representing growth/pruning/query rules inside the circuit substrate — [Charter §10.4](foundational_research_charter_v3.md#10-long-term-horizon), Charter v4 scope);
  - **Continuum-limit $k \to \infty$ analysis** ([§10.3](foundational_research_charter_v3.md#10-long-term-horizon));
  - **RL reward maximization / external goal shaping:** Interventions earn **zero** extrinsic action reward and **zero** self-fulfilling prediction reward on self-intervened channels; they are purely epistemic falsification probes under [§1.2](foundational_research_charter_v3.md#12-what-true-means-in-this-system) and [§3.1.4](foundational_research_charter_v3.md#314-reward-calibrated-point-forecast-surprisal-relative-to-a-null-model);
  - **Reopening closed `M1`–`M5` banks** or weakening any retained `m2a`–`m5` invariant ([Milestone Invariants](milestone_invariants.md)).

### 1.2 Verified Codebase Delta Entering M6

Items 1–5 are listed by title; their full text is in the
[archived codebase delta](archive/milestone_6_codebase_delta.md).

1. **Purely observational environment & boundary contract (`UMQ-M6-1`):**
2. **Self-intervention reward & conservation seam (`UMQ-M6-2`):**
3. **Untagged passive buffers & one-tick reserve inertia (`UMQ-M6-3`):**
4. **Carried-over M5 Rule-5 `(b)` obligation (`UMQ-M6-0`, `DR #67`/`#68`):**
5. **Pre-M6 doc hygiene (`Phase 0a`) — complete:**
6. **Integration constraints verified in code (2026-12-18 review; binding on `DR #69`):**
   - **Wake comparator pruning cannot act on sparse probes.** `try_wake_comparator_bankruptcy_refutation` ([`growth_bridge_comparators.rs`](../src/structural/learner/growth_bridge_comparators.rs)) needs `>= min_match_gain` (`4`) disagreements inside `W_diag` (`64`), a starved arm, *and* a full-window losing-arm flux `<= 0`. A few interventional mismatches among ~60 rewarded passive ticks leave the spurious arm's flux positive, so routing `C2` through `ComparatorWakeWindow` alone would never prune. Refutation is therefore decided by the §2.1(4) sequential law for **all** cases; the existing excision routines are only its actuators.
   - **Promotion Gate 2 does not check facts under the default sleep arm.** The S-B KT fact match applies only when `sb_kt_match_required_any` ([`promotion/evaluation.rs`](../src/structural/promotion/evaluation.rs)), yet `S-A` is the default since `G4A.7`, and a refuted spurious structure matches *passive* fact statistics by construction. Counterexample consistency must be a **schedule-independent hard gate**.
   - **"Grounded" is weak.** `channel_is_grounded` ([`learner/mod.rs`](../src/structural/learner/mod.rs)) only requires calibrated `q_hat > p_null`, so it can fire long before lock; §2.1(3) uses the stricter lock.

### 1.3 Decision Rights & Escalation Levels

Standard hierarchy per [Charter §7.1](foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights) and [scientific rules](instructions/scientific-integrity.md) Rule 7 (roles and models: [Roles Index](instructions/roles/README.md), [`agent_roles.json`](instructions/agent_roles.json)); implementers run `xhigh` for Phases 2–3. M6-specific Level-2 rulings: `DR #69` (Phase 2 interventional design lock + `ring_period_bound`), `DR #70` (Phase 1 feasibility checkpoint + `M6a`/`M6b` split decision), `DR #71` (Phase 5 gate/power lock), and `DR #72` (`S4`). The User approves this pre-registration and decides only on Charter-Core Invariants.

---

## 2. Interventional Architecture, Epistemology & Exploratory Plan

### 2.1 Minimal Parameter-Free Interventional Design (`§4.5`, `DR #69` Target)

To satisfy [Charter §1.2–§1.4](foundational_research_charter_v3.md#12-what-true-means-in-this-system), [§3.1.4](foundational_research_charter_v3.md#314-reward-calibrated-point-forecast-surprisal-relative-to-a-null-model), [§4.5](foundational_research_charter_v3.md#45-observation-first-action-later), and [Milestone Invariants](milestone_invariants.md) (*keep meta-rules minimal and parameter-free for eventual substrate representation*):

1. **Typed Boundary Separation & Dual Intervention Semantics:**
   - Extend `Circuit` with explicit `action_output_count: u16` (default `0`, so `BoundaryOut(0..K_obs)` are prediction ports and `BoundaryOut(K_obs..K_obs + K_act)` are un-scored action/query ports; `K_act == 0` reduces bit-identically to M0–M5).
   - Define `InteractiveGenerator: FiniteStateGenerator` with explicit `ActionFrame`:
     - **`ActionFrame::Passive`:** Advances identically to `next_clean_frame` (bit-identical observational baseline).
     - **`ActionFrame::ChannelOverride { channel: u16, value: u64 }` (Pearl $\text{do}(X_c := v)$):** Overrides channel $c$'s output (and any downstream causal dependence on $c$ inside the generator) to $v \in \mathbb{Z}_{2^k}$ for tick $t$, without perturbing upstream latent drivers $U$ or independent causal parents $C$.
     - **`ActionFrame::QuerySymbols(Vec<u64>)` (Angluin $L^*$ / Mealy input):** Drives the generator's explicit query inputs $q_t \in \mathbb{Z}_{2^k}^{K_{\text{act}}}$ (where passive observation corresponds to $q_t = \mathbf{0}$).
   - **Who chooses actions:** in M6, action values are chosen by the hand-designed meta-level query planner (§2.1(3); [Charter §1.6](foundational_research_charter_v3.md#16-what-this-charter-does-not-claim)) and written to the action ports. Circuits do not learn action policies (that would be closing the meta level, a non-goal).
   - **Efference copy:** every arm, passive arms included, receives the realised action/query vector as unscored `BoundaryIn` inputs (identically `0` when passive). Without these inputs the `C4` query-conditioned law could not be represented at all, and `G6.5` would compare architectures rather than evidence.
   - **Noise semantics:** an intervened channel's realised value is exact (the learner set it). Observation noise applies only to non-intervened channels, using the same domain-separated `SeedBank` stream as the passive arms.
2. **Self-Intervention Reward Masking & Exact Conservation:**
   - Whenever `ActionFrame::ChannelOverride { channel: c, value: v }` executes at tick $t$, port $c$'s prediction scorer and `NullModel` are **masked** for tick $t$ (zero flux, zero null update, zero self-fulfilling reward), while `BoundaryIn(c)` receives the realized value $v$ and every non-intervened port $p \neq c$ is scored normally against the environment's true post-intervention response $s_p(t+1)$.
   - Action output ports `BoundaryOut(K_obs..)` are never assigned a `PointForecastScorer` and never loop back into observation inputs during sleep.
   - `EpistemicTraceCollector` logs `EpistemicAuditEvent::InterventionalTick` with the exact masked-port bitmask so $|\Delta E(T) + \Delta L_{\text{null}}^{\text{epistemic}}(T)| \le 10^{-11}$ holds identically on every tick.
3. **Observation-First Trigger & Three Intrinsic Query Generators (Zero Magic Numbers):**
   - **Observation first (§4.5):** An observation port $p$ becomes eligible for interventional probing only after its primary predictor is **locked**: an error-free streak of `W_diag(k)` scored wake ticks (the M4c lock definition, `run_wake_until_lock` in `verify_m4c/controls.rs`, lifted into `src/harness/`), *not* merely `channel_is_grounded` (§1.2(6)). An agreeing mature comparator on $p$ is an alternative trigger.
   - **Query Type 1 — Comparator Distinguishing Query (`C2`):** Given an active comparator `(primary, alt)` on port $p$ with disjoint causal supports, evaluate the circuit's two arms across candidate overrides $a^* \in \mathbb{Z}_{2^k}$ on an actionable channel $c$ in their symmetric support difference and pick an $a^*$ where $\hat{y}_{\text{primary}}(a^*) \neq \hat{y}_{\text{alt}}(a^*)$.
   - **Query Type 2 — Counterfactual Sensitivity Falsification Probe (`C1`/`C3`):** Given a locked (§2.1(3)) single primary cone on port $p$ that uses actionable `BoundaryIn(c)`, reuse Arkhe's exact counterfactual sensitivity (`src/structural/sensitivity.rs`) to choose $a^* \in \mathbb{Z}_{2^k} \setminus \{x_c(t)\}$ such that $\hat{y}_p(\text{do}(c := a^*)) \neq \hat{y}_p(x_c(t))$.
   - **Query Type 3 — Active Support / $L^*$ Coverage Query (`C4`):** On `QuerySymbols` transducers, select the least-observed query symbol $q^* \in \mathbb{Z}_{2^k}$ (from observed query counts; ties broken by the seeded RNG) to escape the passive $q_t = 0$ orbit and expose unvisited transitions.
4. **Noise-Robust Sequential Refutation with a Derived Error Bound & Persistent Counterexamples:**
   - **No 1-error hair-trigger, no "log-BF > 0" trigger.** A sequential test that refutes the first time cumulative evidence favours the alternative has no error control under optional stopping. At $\varepsilon > 0$ it would wrongly refute true `C3` laws, contradicting `G6.4`. `DR #69` must therefore lock a **test martingale** with a Ville-inequality guarantee. Over probe ticks $i$, define the evidence $\Lambda_n = \sum_{i \le n} [\log_2 p_{\text{alt}}(y_i) - \log_2 p_H(y_i)]$, where $p_H$ is the hypothesis' calibrated forecast (`q_hat` on its predicted symbol, the remaining mass uniform) and $p_{\text{alt}}$ is the sequential KT mixture over the target symbol under $\text{do}(\cdot)$ (existing `PrequentialKt` machinery).
     - **Refuted** when $\Lambda_n \ge L(H)$, the description length in bits of the cone being refuted (the MDL two-part-code break-even point, so the threshold is a derived quantity rather than a tuned one). By Ville's inequality, $P(\text{false refutation}) \le 2^{-L(H)}$ uniformly over stopping times, provided $p_H$ is calibrated under $H$ (overconfident `q_hat` breaks the supermartingale property, so `DR #69` must use a KT-smoothed, conservatively calibrated `q_hat`). This is the Rule-9 feasibility basis for the `G6.4` bound, and its Clean refutation latency (smallest $n$ with $\Lambda_n \ge L(H)$) is finite, because each mismatching probe adds $\log_2(p_{\text{alt}}/p_H) > 0$ bits whenever calibrated `q_hat < 1`.
     - **Corroborated** under the symmetric bound with the roles of $p_H$ and $p_{\text{alt}}$ swapped. Probing then stops for the current `(structure_epoch, port)`; any structural change re-opens it (agreement stays provisional, §1.2).
     - Any alternative law proposed in `DR #69` must state an equivalent error bound. "Zero thresholds" is not a valid claim for a sequential decision rule.
   - **Refutation action & counterexample persistence:**
     - The sequential law decides refutation for `C1`, `C2`, and `C4` alike. Its actuators are existing routines: `excise_port_comparator` removes the losing arm (identified by boundary truth on the non-intervened target, never by the disagreement alone), and cone prune/reset handles single cones. `ComparatorWakeWindow` thresholds are not on the refutation path (§1.2(6)).
     - Each confirmed refutation commits its interventional counterexamples to a bounded `CounterexampleBuffer`. Each entry stores the full `W_obs(k)` input context around the probe, so lagged variants of the refuted dependence (e.g. using $A(t-1)$ instead of $A(t)$) are also falsified. Retention keeps **at least one minimal witness per refuted hypothesis** and never FIFO-evicts a sole witness. The capacity law is derived in `DR #69`, and `counterexample_buffer_evictions` is a Rule-5 binding.
     - Buffer consistency is enforced in wake replay (`replay.rs`), candidate sprouting (`sprout.rs`), and as a **schedule-independent** hard promotion gate (`S-A` and `S-B`). Interventional frames are tagged and excluded from passive `FactBuffer` statistics and S-B statistic matching, so they never bias the passive distribution.

### 2.2 Required M6 Exploratory Measurements (Phases 1 & 4, Before Phase 5 Lock)

Executed via the exploratory CLI `arkhe explore-m6` ([Execution Plan §4](milestone_6_execution.md#4-phase-by-phase-deliverables-runnable-tooling--executable-allowlists)) on owner-scoped seeds `5_000..=5_199` (JSON in `/tmp/`; non-gating per Rule 8).

1. **Phase 1 fail-early feasibility census (`5_000..=5_099`; built before any learner, economy, or substrate change).** H10 can fail for reasons detectable with **no action machinery**, so Phase 1 needs only the `InteractiveGenerator` and task families. It runs `P-W`, `P-S` (`S-A`, `S-B`), and an **exogenous-intervention control `X`**: the unmodified passive learner fed the generator under harness-applied open-loop $\text{do}(A)$ schedules (no reward masking needed). The schedules come from a fixed, derived set: `X-U` (seeded uniform $\text{do}(A)$ on every tick, the randomised-trial design), `X-O` (oracle-targeted: $\text{do}(A)$ only on ticks where the planted spurious and true laws predict different $B$, which is known by construction), and for `C4` `X-dB` (a de Bruijn query sequence of least order $n$ with $2^{k(n-1)} > \max(6, 12)$: $n = 5, 3, 2$ at $k = 1, 2, 4$; `DR #70.1`). **Dominance:** because the environment and seeds are deterministic, every realised `I` action tape is itself an open-loop schedule, so the *class* of exogenous schedules contains every `I` trajectory. No *single* schedule dominates context-sensitive actions, though: `X-U` dilutes the discriminating probes and perturbs the passive statistics that re-learning needs. Each `(task, k, regime)` cell reports:
   - **`F1` — confounding holds (`adv_act_5`):** the rate at which the passive arms have locked the spurious dependence at the §2.1(3) lock tick, i.e. the earliest tick at which `I` could act (`spurious_locked_pre_action`). A low rate means the task does not isolate H10.
   - **`F2` — causal headroom:** $L_{\text{eval}}^{\text{causal}}$ of the frozen passive circuit minus that of the clean causal oracle, in bits per symbol. If this is about `0`, no interventional advantage is measurable.
   - **`F3` — recoverability (positive control, not a ceiling):** whether any schedule in the `X` set learns the true mechanism (zero sensitivity to `BoundaryIn(A)` over all delay taps, with causal loss near the oracle) within budget $T$. A pass is *sufficient* evidence that the learner can re-learn the true law from interventional data. A failure across the whole set is strong but *inconclusive* evidence of a re-learning bottleneck, and it is ruled under §5.1(c), not treated as an automatic kill.
   - **`F4` — dependence-variant count:** the number of distinct passively-equivalent $A$-dependent cones `X` passes through (lag and `g` variants), descriptive only; it may not size the `CounterexampleBuffer` (`DR #70.7`).
   `DR #70` reviews `F1`–`F4` per task family *before* Phase 2 opens.
2. **Phase 4 active census (`5_000..=5_199`):** paired equal-compute Arms `P-W`, `P-S` (`S-A`, `S-B`), `X`, `I`, and `I-Rand` on `C1`–`C3` (`5_000..=5_099`) and on `C4` plus promotion safety (`5_100..=5_199`; `0` promoted or re-sprouted refuted structures, `adv_act_6`), at $k \in \{1, 2, 4\}$, `Clean` and matched-per-bit `Noisy` ($q \in \{0.01, 0.025\}$). It records `t_20`, conservation error, compute parity, per-cell refutation rates, refutation latency vs. the §2.1(4) bound, causal KT deltas, `C3` false-refutation rates vs. $2^{-L(H)}$, the gap between `I` and the best `X` schedule (`X*`), and `--binding-trace` attribution.

*(Phase 1: [F1-F4 census](evidence/m6/phase1_feasibility_census.md). Phase 4: here.)*

---

## 3. Interventional Comparison Contract (Streams, Compute & Causal Evaluation)

Every comparative claim in `G6.3`–`G6.5` (and exploratory sweeps in `explore-m6`) obeys one unambiguous, machine-checked contract:

### 3.1 Identical Underlying Generator & Pre-Action Observation Stream

- **Arm definitions (single-factor contrast):** `P-W` = wake-only; `P-S(S-A)` = wake + `ConsistencyOnly` sleep (the operational default since `G4A.7`); `P-S(S-B)` = wake + `ConsistencyReplay`; `I` = **`P-S(S-A)` + `ActionMode::EpistemicGuided`**; `I-Rand` = `P-S(S-A)` + `RandomExploratory` with `I`'s per-seed action budget; `X` = §2.2 exogenous schedule control (non-gating). `I` vs. `P-S(S-A)` is the **primary** H10 contrast, because it differs in exactly one factor. Contrasts against `P-W` and `P-S(S-B)` are secondary.
- **Task-construction requirements (`C1`/`C2`):** on the passive stream the spurious theory must be **strictly** cheaper, $L(\text{spurious}) < L(\text{true})$. A tie makes `F1` a coin flip per seed. The true mechanism (autonomous $U \to B$ via $B$'s own history, or a delayed observable parent $C \to B$) must lie in a motif class the learner already solves passively in `m2a`–`m5` (checked by `F3`).
- **Shared generator initialization & domain-separated noise:** For every `(task, k, noise, seed)` tuple comparing Arms `P-W`, `P-S`, `I`, and `I-Rand`, instantiate all arms from the identical initial generator state and domain-separated per-tick/per-channel `SeedBank` noise stream.
- **Pre-action digest identity:** Hash the clean and observed frames **and the full learner state (circuit + economy)** up to the first non-passive tick of Arm `I`, and assert byte identity with its twin `P-S(S-A)` (`common_pre_action_digest_identical`, `G6.1`). This proves that `I` has zero information advantage before acting and that the paired contrast is valid per seed.
- **Observation-first compliance:** Assert `first_action_tick > 0` and that every triggered action port met its groundedness/comparator precondition before firing (`observation_first_violations == 0`).

### 3.2 Equal-Compute Accounting & Query Cost Metering

- **Strict tick parity (`max_tick_diff == 0`):** Every compared arm executes the exact same total substrate tick budget $T$ (`wake_ticks + sleep_ticks`, where interventional ticks count inside `wake_ticks` — Arm `I` receives **zero** bonus ticks for acting!).
- **Strict expanded Level-0 node-eval parity (`1:1` metering):** Every counterfactual circuit evaluation performed by Arm `I`'s query planner (to find distinguishing $a^*$ values or evaluate `CounterexampleBuffer` replays) is metered into `ComputeLedger` (`action_query_node_evals` + `replay_node_evals`), and enforced under `raw_node_evals(I) <= raw_node_evals(P-S(S-A))` (its twin; `g61_raw_ratio_i_max <= 1.0`, matching M4b/M4c/M5 discipline).
- **Action-budget efficiency telemetry:** Always report `interventional_ticks_used`, `interventional_fraction = interventional_ticks_used / T`, `ticks_to_refutation: Option<u64>` (right-censored per M5 §3.2 — never silently imputed as $T$!), and `counterexamples_retained` alongside predictive performance.

### 3.3 Out-of-Distribution Causal Generalization & Refutation Scoring

To prevent any circular or tautological grading, every arm's **final frozen circuit** (with growth, pruning, sleep, and actions disabled) is evaluated on **two disjoint deterministic held-out test roll-outs** of length $T_{\text{eval}}$:

1. **Passive Evaluation Roll-Out ($L_{\text{eval}}^{\text{passive}}$):** Unperturbed generator stream (`ActionFrame::Passive`). Measures passive observational KT loss (bits/symbol) and regret vs. the clean Bayes oracle—ensuring active intervention never degrades passive prediction.
2. **Interventional / Query Evaluation Roll-Out ($L_{\text{eval}}^{\text{causal}}$):**
   - On `C1`/`C2`/`C3`: Deterministic schedule of exogenous Pearl interventions $\text{do}(A(t) := a^*_t)$ drawn from an independent evaluation seed, scoring prediction loss strictly on the **non-intervened target channel(s) $B$**!
     - Any spurious $A \to B$ theory fails systematically on $\text{do}(A := a^*_t)$ (`C1`/`C2`).
     - Any true causal $A \to B$ theory predicts $B(t+1) = g(a^*_t)$ accurately (`C3`).
   - On `C4`: Deterministic schedule of non-zero query inputs $q_t \in \mathbb{Z}_{2^k}$ visiting the full query alphabet and hidden branches, scoring loss on all non-action observation channels (`O`).
3. **Exact Structural Refutation Indicator:** Verified by exact counterfactual sensitivity on the final frozen circuit, **over every delay tap** of the proxy. `spurious_refuted` on `C1`/`C2` requires both (a) `spurious_locked_pre_action` (the twin held the spurious dependence at `first_action_tick`) and (b) zero final sensitivity of $B$'s cone to `BoundaryIn(A)` with causal KT near the true mechanism. A passive arm that never adopted the spurious theory scores `spurious_absent`, not a refutation. On `C3`, `true_invariant_preserved` requires non-zero final sensitivity to the true parent.
   **Eligibility (`DR #70.14`):** the `spurious_refuted` rate is taken over eligible seeds, i.e. those whose twin `P-S(S-A)` holds the spurious lock at the tick where `I` first becomes eligible to act. Eligibility is read from the twin, never from `I`, and is valid only under `G6.1` digest identity. Other seeds are `spurious_absent`: neither success nor failure, always reported as `n_eligible / N`. The Clean per-seed conjunction runs over a seed's eligible tasks. The paired tests on `L_eval_causal` keep all `N` seeds. `DR #71` computes power at the eligible `n`.

---

## 4. Pre-Registered Gate Architecture, Statistical Policy & Option D Tails

### 4.1 Provisional Gate Matrix & Feasibility (`DR #71` Locks Final Margins in Phase 5)

Stratify `Clean` ($\varepsilon = 0$, `GateRegime::Clean`) and `Noisy` ($\varepsilon > 0$, `GateRegime::Noisy`) strictly; never pool across strata ([Charter §2.8](foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)). Per Rules 8–9, exact-mode invariants (`G6.1`–`G6.2`) are locked immediately by theoretical exactness; comparative thresholds and power-verified task subsets (`G6.3`–`G6.5`) are finalized in Phase 5 (`DR #71`) strictly from `5_000..=5_199` exploratory baselines:

| Gate ID | Stratum | Definition & Statistical Test (`N = 100`, `5 × 20`) | Provisional Target (Locked Phase 5 `DR #71`) | Rule-9 Feasibility Basis |
| :--- | :---: | :--- | :--- | :--- |
| **`G6.1`** | `Clean` & `Noisy` | **Invariants, Conservation & Compute Parity:** `excluded_cases == 0`, `sprout_blocked_max_nodes == 0`, `consolidation_budget_exhausted == 0`, `max_tick_diff == 0`, `max_conservation_err <= 1e-11`, `raw_ratio_i <= 1.0`, `self_intervened_reward_abs == 0.0`, `action_port_scored == 0`, `common_pre_action_digest_identical`, `observation_first_violations == 0`. | **`exact_mode = true, P_target = 1.0`** (locked now) | Exact analytical conservation ($\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$) and deterministic metering proven in `m2b`–`m5`. |
| **`G6.2`** | `Clean` & `Noisy` | **Epistemological & Soundness Controls (`adv_act_1..adv_act_6`):** Self-intervention masking, action-port isolation, passive bit-identity, and `0` refuted-spurious promotions/re-sprouts (`CounterexampleBuffer` enforcement in both sleep arms). *(The passive "sleep cannot refute" rate is **not** exact-mode: it is stochastic per seed, is validated by `F1` in Phase 1, and is reported as `g63a_refutation_rate_ps`.)* | **`exact_mode = true, P_target = 1.0`** (locked now) | Exact deterministic structural checks & `FactBuffer`/`CounterexampleBuffer` replay gate. |
| **`G6.3a`** | `Clean` & `Noisy` | **Spurious Correlation Refutation (`H10` Core — `C1` `SpuriousFork`, `C2` `SpuriousComparatorPair`, $k \in \{1, 2\}$ + exploratory $k = 4$):** `StratifiedGateAudit` on `spurious_refuted` (§3.3) + `PairedEffectTest` superiority of `I` vs. twin `P-S(S-A)` (primary) and vs. `P-W`/`P-S(S-B)` (secondary, same Holm family) on `L_eval_causal` (`delta_0 = 0.0`, HL LCB `> 0.0`) + passive KT non-inferiority. | **Provisional:** `Clean >= 0.95`, `Noisy >= 0.80`, rate over eligible seeds (§3.3(3)); `C2` `k = 1` Noisy lacks Rule-9 support at 0.80 today (`DR #70.14`); `PairedEffectTest` Holm-Bonferroni `alpha_FWER = 0.01`; exact power `> 99%` locked in Phase 5 | Passive arms can only show `spurious_absent`, never refutation (the passive data cannot separate the two theories). Each targeted Clean probe gives a mismatch with probability `1` (`1 - epsilon` Noisy), and refutation completes once $\Lambda_n \ge L(H)$ (§2.1(4)). Re-learning feasibility is checked by `F3`. |
| **`G6.3b`** | `Clean` & `Noisy` | **Directed vs. Random Intervention Ablation (`I` vs `I-Rand`):** `PairedEffectTest` comparing `ticks_to_refutation` (right-censored) and `interventional_ticks_used` / `L_eval_causal` between sensitivity/comparator-guided queries (`I`) and random interventions (`I-Rand`) on representative `C1`/`C2` tasks. | **Provisional (locked Phase 5):** Superiority on `ticks_to_refutation` / query efficiency on cells with `> 99%` power; honest characterization if tied on small $k = 1$ binary spaces | Sensitivity/comparator guidance hits a distinguishing $a^*$ on tick 1 (`p = 1.0`) vs. $O(1/(K \cdot 2^k))$ for random channel/symbol picks (strongest at $k \ge 2$ & $K \ge 3$). |
| **`G6.4`** | `Clean` & `Noisy` | **True Structural Invariant Specificity (`C3` `TrueCausalChain`, $k \in \{1, 2\}$ + exploratory $k = 4$):** `StratifiedGateAudit` (`true_invariant_preserved == true`, `wrongful_refutations == 0` Clean) + `PairedEffectTest` KT non-inferiority (`I` vs `P-S`) on both `L_eval_passive` and `L_eval_causal`. | **Provisional:** `Clean >= 0.95` (`0` wrongful refutations), `Noisy >= 0.85`; KT non-inferiority Holm `alpha_FWER = 0.01` locked Phase 5 | Under true causal $A \to B$, `do(A := a*)` matches `B(t+1) = g(a*)` with probability `1.0` (`Clean`) / `1 - epsilon` (`Noisy`). The Ville bound gives $P(\text{wrongful refutation}) \le 2^{-L(H)}$ per hypothesis (§2.1(4)), and symmetric corroboration stops probing early. |
| **`G6.5`** | `Clean` & `Noisy` | **Active $L^*$ Query Learning (`C4` `ActiveQueryTransducer`, $k \in \{1, 2\}$ + exploratory $k = 4$):** `StratifiedGateAudit` on **exact query-conditioned law recovery** (frozen-circuit `L_eval_causal` regret vs. the clean oracle within the KT bound; primary, absolute) + query count vs. the $L^*$ bound (characterisation) + passive KT non-inferiority. Superiority over passive arms is a sanity check only: they never observe $q_t \neq 0$, so their loss on those branches follows from information theory and is not evidence for H10. | **Provisional:** none until `DR #71`; characterisation until Phase 4 supplies a Rule-9 basis (`DR #70.12`); Holm `alpha_FWER = 0.01`; exact power `> 99%` locked Phase 5 | Coverage queries visit all $2^k$ query symbols within $O(2^k)$ ticks. Recovery requires the efference-copy inputs (§2.1(1)) and the learner's passive Mealy-motif repertoire (`F3`). |

### 4.2 Statistical Decision Policy

Reuses Arkhe's verified statistical machinery unmodified:

1. **Charter §2.8 `StratifiedGateAudit` ([`src/stats.rs`](../src/stats.rs)):** Separate `Clean` and `Noisy` strata, pooled 99% Clopper–Pearson lower confidence bound, 1% across-bank homogeneity (Pearson $\chi^2$ or `100,000`-replicate deterministic permutation), per-task FWER binomial lower-tail & homogeneity at $\alpha = 0.01 / M_{\text{stratum}}$, and per-seed `Clean` task conjunction.
2. **Paired Superiority & Non-Inferiority (`PairedEffectTest` in [`src/stats_paired.rs`](../src/stats_paired.rs)):**
   - **Superiority (`delta_0 = 0.0`):** Exact sign test retaining ties in $N$ + exact $O(N^3/4)$ Wilcoxon DP Hodges–Lehmann LCB `> 0.0`, Holm–Bonferroni per stratum at $\alpha_{\text{FWER}} = 0.01$. Right-censored `ticks_to_refutation` maps `None` conservatively to `horizon` for Walsh averages (`(refuted, None) -> Win`, `(None, None) -> Tie`).
   - **Non-inferiority (passive KT & `G6.4` specificity):** Exact Clopper–Pearson upper bound at Holm $\alpha_{\text{adj}}$ (`Clean`: `delta_NI = 1e-9, pi_max = 0.10`; `Noisy`: `delta_NI = 0.05, pi_max = 0.15`, refined in Phase 5) + machine-enforced `p95`/`max` bounds.
3. **Exact Phase 5 Power Rule:** Every primary gated comparative cell locked in Phase 5 (`DR #71`) must exhibit `> 99%` exact statistical power on `5_000..=5_199` baselines; any genuine boundary cell (e.g., high-noise $k = 1$ or $k = 4$ multi-branch $L^*$) is retained honestly as a non-gating Rule-11 characterization cell with finite telemetry rather than dropped or tuned.

### 4.3 Option D Per-Task Tail Metrics (`tail_metrics`)

All tails emit finite `f64` via `update_max_finite` / `update_min_finite` ([`src/stats.rs`](../src/stats.rs)) and are machine-enforced in `verify-m6` (exact numeric bounds locked in Phase 5 `DR #71`):

| Gate / Task Label | Required Finite Tail Metric Keys (`tail_metrics`) |
| :--- | :--- |
| **`G6.1:<task>`** | `sprout_blocked_max_nodes`, `consolidation_budget_exhausted`, `g61_max_tick_diff`, `g61_max_conservation_err`, `g61_raw_ratio_i_max`, `g61_raw_ratio_i_p95`, `g61_self_intervened_reward_abs_max`, `g61_action_port_scored_max`, `g61_pre_action_digest_mismatches`, `g61_observation_first_violations` |
| **`G6.2:<task>`** | `sprout_blocked_max_nodes`, `g62_adv_controls_failed`, `g62_passive_sleep_false_refutations`, `g62_refuted_spurious_resprouts`, `g62_refuted_spurious_promotions`, `g62_counterexample_buffer_evictions` |
| **`G6.3a:<task>`** | `sprout_blocked_max_nodes`, `g63a_spurious_locked_pre_action_rate`, `g63a_refutation_rate_i`, `g63a_refutation_rate_ps`, `g63a_refutation_gap_vs_xstar`, `g63a_causal_kt_advantage_vs_ps_hl_lcb`, `g63a_causal_kt_advantage_vs_pw_hl_lcb`, `g63a_passive_regret_vs_oracle_p95`, `g63a_ticks_to_refutation_p95`, `g63a_interventional_fraction_max` |
| **`G6.3b:<task>`** | `sprout_blocked_max_nodes`, `g63b_refutation_rate_guided`, `g63b_refutation_rate_random`, `g63b_speedup_refutation_hl_lcb`, `g63b_action_ticks_saved_median`, `g63b_paired_p_value` |
| **`G6.4:<task>`** | `sprout_blocked_max_nodes`, `g64_invariant_preserved_rate`, `g64_wrongful_refutations_total`, `g64_passive_regret_diff_p95`, `g64_causal_regret_diff_p95`, `g64_early_corroboration_ticks_p95`, `g64_min_refuted_hypothesis_bits` |
| **`G6.5:<task>`** | `sprout_blocked_max_nodes`, `g65_law_recovery_rate`, `g65_query_kt_advantage_vs_ps_hl_lcb`, `g65_query_kt_advantage_vs_pw_hl_lcb`, `g65_passive_regret_vs_oracle_p95`, `g65_distinct_queries_issued_min`, `g65_counterexamples_discovered_min` |

---

## 5. Kill & Revisit Criteria

> [!IMPORTANT]
> Per [Charter §7](foundational_research_charter_v3.md#7-milestones) and Rule 11, Milestone M6 is the capstone epistemological test of Charter v3 (`H10`, opening the next charter). Negative, boundary, or trade-off findings are valid scientific results: record triggers in [`blocker_report.md`](templates/blocker_report.md) and escalate to Level-2 Chief Scientist rather than weakening tasks, adding extrinsic action rewards, subsidizing Arm `I`'s compute, or tuning magic thresholds.

1. **Phase 1 feasibility kill/revisit (`DR #70`, before any substrate investment):** per task family, (a) `F1` low: passive arms do not lock the spurious theory, so the task is not confounded (`adv_act_5`). Tighten the MDL asymmetry (§3.1); never hobble `P-S`. (b) `F2 ≈ 0`: there is no causal headroom; redesign the task. (c) `F3` fails on every `X` schedule: because no single schedule dominates (§2.2), this is not a kill. `DR #70` either revises the true mechanism toward a passively solved motif class, or opens Phase 2 for that family as *exploratory*. In the exploratory case, Phase 4 decides: if `I` passes where every `X` failed, that is a valid targeting finding; if `I` fails too, record the bottleneck as post-refutation re-learning, not interventional epistemology, and escalate. Never compensate by subsidising `I`.
2. **Spurious-refutation failure (`H10` Core revisit):** If Arm `I` fails to beat twin `P-S(S-A)` on Clean `C1`/`C2` in Phase 4, stop before Phase 5. Diagnose using `I` vs. `X*`: if `X*` succeeds where `I` fails, query selection or refutation latency is at fault; if both fail with poor causal loss, post-refutation re-learning is at fault. Then escalate.
3. **Specificity collapse (`G6.4` kill/revisit):** If probing causes `> 0` wrongful Clean `C3` refutations, or Noisy `C3` false refutations cannot be bounded without breaking Noisy `C1`/`C2` refutation, escalate to the Chief Scientist to re-derive the refutation law under §2.1(4) (Clean wrongful refutations above the $2^{-L(H)}$ Ville bound indicate a calibration or implementation defect, not a threshold to tune).
4. **Guided-vs-random parity (`G6.3b` honest boundary):** If `G6.3a` passes but guided queries do not beat random ones (e.g. tiny $K=2, k=1$ domains), report it as a characterization finding; do not claim query optimality.
5. **Soundness/conservation hard stop:** Any non-zero self-intervened reward flux, action-port scoring leak, conservation drift `> 1e-11`, refuted spurious axiom passing promotion Gate 2, compute parity violation (`raw_ratio_i > 1.0`), or `SproutBlockedMaxNodes > 0` blocks acceptance unconditionally.
6. **Scope split checkpoint (`DR #70`, end of Phase 1):** The Charter M6 success criterion ("planted spurious correlations are refuted by intervention") is carried by `C1`–`C3`. `C4` ($L^*$ queries) adds efference-copy Mealy machinery. If `C4` fails `F1`/`F2` (or `F3` under §5.1(c)), or its projected `t_20 > 30 min`, while `C1`–`C3` pass, the Chief Scientist authorises **`M6a` (`C1`–`C3`, `G6.1`–`G6.4`) / `M6b` (`C4`, `G6.5`)** at this checkpoint rather than discovering the problem in Phase 4 ([Charter §7.1](foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights)). **Ruled:** `C1`-`C3` go; `C4` exploratory; no split now; split rule in `DR #70.12`.

---

## 6. User Sign-Off & Attainment Record

- **Pre-registration sign-off:** `Pending User / PI approval`
- **Phase 0a/0b doc hygiene & global M6 seed guards (`5_000..=5_199`, `5_200..=5_399`, `20_800..=20_899`, blocked `60_400..=60_499`):** 0a done; 0b merged `4738392`, verifier pending.
- **Phase 1 fail-early feasibility census (`F1`–`F4`, `5_000..=5_099`) & `DR #70` (go / revisit / `M6a`–`M6b` split):** `C1`-`C3` go; `C4` exploratory; no split now; split rule in `DR #70.12`.
- **Phase 2 Chief Scientist `DR #69` (refutation law, masking, counterexample capacity + `ring_period_bound` disposition) & substrate/conservation commit:** `<Pending Phase 2>`
- **Phase 4 active census (`5_000..=5_199`, `I` vs `I-Rand` vs `X`):** `<Pending Phases 3–4>`
- **Phase 5 pre-registration gate lock (`DR #71`, `G6.1`–`G6.5`, exact power table, `60_400..=60_499` opened strictly for `verify-m6 --holdout`):** `<Pending Phase 5>`
- **Retained-baseline gate (`python3 scripts/check_retained_baselines.py --require-clean`):** `<Pending Phase 6 / Phase 7>`
- **Dev (`5_200..=5_399`) & 100-seed confirmation (`20_800..=20_899`) summary + immediate confirmation seal commit:** `<Pending Phase 6>`
- **100-seed single-shot holdout (`60_400..=60_499`) outcome + immediate holdout seal commit:** `<Pending Phase 7>`
- **Binding dispositions ([Execution Plan §2.1](milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4)) complete:** `<Pending Phase 7>`
- **Consumed seed closure commits (`allow_with_flag: false` for `20_800..=20_899`, `5_000..=5_199`, `60_400..=60_499`):** `<Pending Phases 6–7>`
- **Source digest (`source_tree_fnv1a128`):** `<Pending Phase 7>`
- **Independent review status (`S4` & Charter v4 handoff):** `Open`
