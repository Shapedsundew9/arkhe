# Milestone M6: Action & Interventional Falsification (`H10`) — Scientific Pre-Registration

**Date:** 2026-12-18  
**Status:** `Draft awaiting user sign-off`  
**Companion Execution Plan:** [Milestone M6 Verification Governance, Parameter Inventory & Phased Execution Plan](milestone_6_execution.md) (global seed ledger, parameter inventory & Rule-5 binding dispositions, Phase 0 hygiene/guards, Phase 1–7 deliverables & executable allowlists, harness-neutral playbook)  
**Charter Links:** [Charter v3](foundational_research_charter_v3.md), [Parameter Inventory](parameter_inventory.md), [Research Record](research_record.md), [Decision Records](decision_records.md), [Milestone Invariants](milestone_invariants.md), [Repo Guidelines](instructions/repo-common.md)  
**Handoff Baseline:** Clean post-M5 + pre-M6 refactoring (`R0`–`R4`) baseline [`retained_baselines_pre_m6_refactor.json`](evidence/m5/retained_baselines_pre_m6_refactor.json) (`8cb70f6`, `source_tree_fnv1a128 = 85a37c99d374590179445ef7c9cd54ac`, `38/38` gates across `m2a`–`m5` + `golden_traces`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`), M5 `S4` closeout [`DR #68`](decision_records.md), and M5 witness [`reusable_axiom_m5_trunc_witness.json`](evidence/m5/reusable_axiom_m5_trunc_witness.json).

---

## 1. Charter Hypotheses, Codebase Delta & Decision Rights

### 1.1 Hypotheses Tested (`H10`) & Explicit Non-Goals

- **Primary hypothesis ([Charter §6 H10](foundational_research_charter_v3.md#6-hypotheses), [§1.2](foundational_research_charter_v3.md#12-what-true-means-in-this-system), [§1.4](foundational_research_charter_v3.md#14-the-aim-is-deductive-not-a-physics-simulation), [§4.5](foundational_research_charter_v3.md#45-observation-first-action-later), [§7 M6](foundational_research_charter_v3.md#7-milestones)):**
  > *Interventions refute spurious but self-consistent theories that sleep cannot refute.*
  1. **Interventional refutation of confounded correlations (`G6.3a` — `C1` `SpuriousFork` & `C2` `SpuriousComparatorPair`):** In deterministic $\mathbb{Z}_{2^k}$ environments ($k \in \{1, 2\}$ confirmatory; $k = 4$ exploratory) where a latent driver $U$ induces an accidental cross-channel equality $B(t+1) = g(A(t))$ that holds on `100%` of passive ticks and is equal or lower in MDL than the true causal mechanism ($C \to B$ or autonomous $U \to B$), **both** passive wake-only (`P-W`) and passive wake+sleep (`P-S`, Arms `S-A` and `S-B`) remain trapped in the spurious theory. Under equal compute and *observation first, action later* ([§4.5](foundational_research_charter_v3.md#45-observation-first-action-later)), an active interventional learner (`I`) using `BoundaryOut` action hooks executes intrinsic counterfactual probes $\text{do}(A(t) := a^*)$, elicits external falsification, refutes the spurious pathway, retains the interventional counterexample across subsequent wake sprouting and sleep consolidation, and achieves strictly superior out-of-distribution **causal generalization** over `P-W` and `P-S` across both `Clean` ($\varepsilon = 0$) and `Noisy` ($\varepsilon > 0$) strata.
  2. **Targeted distinguishing queries vs. uninformed perturbation (`G6.3b`):** Holding the substrate, refutation mechanics, counterexample buffer, and action budget identical, comparing epistemically guided queries (`I`, driven by Arkhe's existing exact counterfactual sensitivity and comparator divergence) against uninformed random interventions (`I-Rand`) isolates the efficiency gain of **directed falsification** from blind noise injection.
  3. **True structural invariant specificity (`G6.4` — `C3` `TrueCausalChain`):** On matched positive-control environments where $A \to B$ is a **genuine structural causal law** ($\text{do}(A := a^*)$ propagates to $B(t+1) = g(a^*)$), active interventional probing produces **zero** wrongful refutations in `Clean` runs, bounded false-refutation rates under declared observation noise (`Noisy`), zero lock loss, and non-inferior passive + interventional KT regret—proving that intervention separates *structural invariants* from *accidental coincidences* ([§4.5](foundational_research_charter_v3.md#45-observation-first-action-later), [§10.2](foundational_research_charter_v3.md#10-long-term-horizon)).
  4. **Active $L^*$-style query counterexamples on dormant-branch transducers (`G6.5` — `C4` `ActiveQueryTransducer`):** On input-driven Mealy transducers where passive observation ($q_t \equiv 0$) stays inside a restricted sub-orbit consistent with a spurious shortcut, exercising explicit query ports on `BoundaryOut` ($q_t \in \mathbb{Z}_{2^k} \setminus \{0\}$) uncovers counterexamples inaccessible to passive wake or sleep, enabling exact recovery of the full query-conditioned transition law ([§1.4](foundational_research_charter_v3.md#14-the-aim-is-deductive-not-a-physics-simulation), [§4.5](foundational_research_charter_v3.md#45-observation-first-action-later)).
- **Explicit non-goals:**
  - **Closing the meta-level** (representing growth/pruning/query rules inside the circuit substrate — [Charter §10.4](foundational_research_charter_v3.md#10-long-term-horizon), Charter v4 scope);
  - **Continuum-limit $k \to \infty$ analysis** ([§10.3](foundational_research_charter_v3.md#10-long-term-horizon));
  - **RL reward maximization / external goal shaping:** Interventions earn **zero** extrinsic action reward and **zero** self-fulfilling prediction reward on self-intervened channels; they serve purely as epistemic falsification probes under [§1.2](foundational_research_charter_v3.md#12-what-true-means-in-this-system) and [§3.1.4](foundational_research_charter_v3.md#314-reward-calibrated-point-forecast-surprisal-relative-to-a-null-model);
  - **Reopening closed `M1`–`M5` banks** or weakening any retained `m2a`–`m5` invariant ([Milestone Invariants](milestone_invariants.md)).

### 1.2 Verified Codebase Delta Entering M6

1. **Purely observational environment & boundary contract (`UMQ-M6-1`):** [`FiniteStateGenerator`](../src/env/generator.rs) (`next_clean_frame(&mut self, out: &mut [u64])`) and [`NoisyEnvironment`](../src/env/noise.rs) have no action/perturbation input. [`Circuit`](../src/substrate/circuit.rs) treats every `BoundaryOut(p)` uniformly as a scored prediction port looped back into `BoundaryIn(p)` during sleep. Per [Milestone Invariants](milestone_invariants.md), interventional query outputs on `BoundaryOut` must be cleanly separated from passive prediction ports while remaining bit-identical (`action_output_count == 0`) on all M0–M5 runs.
2. **Self-intervention reward & conservation seam (`UMQ-M6-2`):** [`EconomyState`](../src/structural/economy.rs) (`observe_predictions`) and [`EpistemicTraceCollector`](../src/structural/sleep.rs) currently score every output port on every wake tick. Forcing $\text{do}(c := a^*)$ on an observable channel $c$ would allow self-fulfilling prediction reward on port $c$ unless port $c$ is deterministically masked out of prediction scoring and null-model updates on the intervened tick while preserving exact $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$ conservation across all remaining ports.
3. **Untagged passive buffers & one-tick reserve inertia (`UMQ-M6-3`):** [`FactBuffer`](../src/structural/sleep.rs) and `ObservationWindow` store raw observed frames with no record of whether a tick was passive or interventional, so a rare interventional counterexample is both indistinguishable from passive frames and quickly evicted once passive ticks resume. Furthermore, mature reserves bounded by $E_{\max}(v)$ absorb a single mismatch tick without starving a spurious cone, whereas a 1-error hardcoded kill switch would break under observation noise ($\varepsilon > 0$). M6 requires a tagged, bounded `CounterexampleBuffer` plus a noise-robust, parameter-free sequential prequential KT refutation protocol that integrates with existing [`ComparatorWakeWindow`](../src/structural/learner/mod.rs) disagreement pruning, wake replay (`replay.rs`), and promotion Gate 2 (`src/structural/promotion/`).
4. **Carried-over M5 Rule-5 `(b)` obligation (`UMQ-M6-0`, `DR #67`/`#68`):** `ring_period_bound` (`max_ring_period = 6` in [`src/structural/growth/ring.rs`](../src/structural/growth/ring.rs)) carries an open Rule-5 disposition **(b)** assigned to `M6+` (owner: Chief/Senior Scientist). Phase 1 Chief Scientist ruling `DR #69` must formally resolve this obligation (either evolving `max_ring_period` via a reasoned Derived Scaling Law or explicitly recording its Charter v4 scope with rationale).
5. **Minor pre-M6 doc hygiene (`Phase 0a`):** `R0`–`R4` of `pre_m6_refactoring_plan.md` (git history) are already complete and certified (`4420884`), and the completed plan plus closed M5 plans were removed in pre-M6 cleanup along with repairing the 3 stale archive links to `src/verify_m4b/explore.rs` (renamed to `types.rs` in `R3`) caught by [`scripts/check_doc_links.py`](../scripts/check_doc_links.py).

### 1.3 Decision Rights & Escalation Levels

Per [Charter §7.1](foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights), [`repo-common.md`](instructions/repo-common.md) Rules 2, 4, 5, 7, [Roles Index](instructions/roles/README.md), and [`agent_roles.json`](instructions/agent_roles.json) (resolve models per active harness via `python3 scripts/agent_roles.py model <role> [--harness <h>] [--effort <e>]`):

- **Implementation Workers (`implementer`; `high` default, `xhigh` opt-in for Phases 1 & 3)** & **Verifiers (`verifier`; `medium`):** bound by the [Worker Contract](instructions/roles/implementation-worker.md#worker-contract) (2-strike bound, stop on `SproutBlockedMaxNodes`, report bindings with attribution, never weaken assertions or mask counters).
- **Coordinator (Mechanical Dispatcher, `sidecar`, `medium`):** Purely mechanical agent lifecycle, `--ff-only` merges, phase ledger/hygiene, and quota timers; zero scientific decisions ([coordinator.md](instructions/roles/coordinator.md)).
- **Level 1 ([Senior Scientist](instructions/roles/senior-scientist.md), `senior-reasoning`, `medium` / opt-in `high`):** Respawnable technical lead: authors phase briefs with CodeGraph anchors, resolves intra-phase bugs, file scope, harness alignment, and L1-A/B/C escalations directly with workers, and prepares concise Level-2 packets.
- **Level 2 ([Chief Scientist](instructions/roles/chief-scientist.md), `frontier-reasoning`, `S2`/`S3`/`S4` profiles):** Charter §§2–3 amendments, [`parameter_inventory.md`](parameter_inventory.md) Derived Scaling Laws (`UMQ-M6-0`..`UMQ-M6-3`), Rule-4 golden re-blessing, Phase 5 gate/power lock (`DR #71`), milestone splitting (`M6a`/`M6b`) if warranted, Rule-5 binding dispositions, `S3` holdout authorization, holdout-failure adjudication, and `S4` closeout (`DR #72`).
- **User (Principal Investigator):** Approves this pre-registration plan; intervenes only if Charter-Core Invariants ([§§0–1](foundational_research_charter_v3.md#0-purpose-in-one-paragraph), holdout isolation) or the overarching Charter goal are at risk.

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
2. **Self-Intervention Reward Masking & Exact Conservation:**
   - Whenever `ActionFrame::ChannelOverride { channel: c, value: v }` executes at tick $t$, port $c$'s prediction scorer and `NullModel` are **masked** for tick $t$ (zero flux, zero null update, zero self-fulfilling reward), while `BoundaryIn(c)` receives the realized value $v$ and every non-intervened port $p \neq c$ is scored normally against the environment's true post-intervention response $s_p(t+1)$.
   - Action output ports `BoundaryOut(K_obs..)` are never assigned a `PointForecastScorer` and never loop back into observation inputs during sleep.
   - `EpistemicTraceCollector` logs `EpistemicAuditEvent::InterventionalTick` with the exact masked-port bitmask so $|\Delta E(T) + \Delta L_{\text{null}}^{\text{epistemic}}(T)| \le 10^{-11}$ holds identically on every tick.
3. **Observation-First Trigger & Three Intrinsic Query Generators (Zero Magic Numbers):**
   - **Observation first (§4.5):** An observation port $p$ becomes eligible for interventional probing only after its primary predictor is **grounded / observationally locked** (reusing existing `channel_is_grounded` / `port_primary_cone_is_mature`) or holds an observationally-agreeing redundant comparator.
   - **Query Type 1 — Comparator Distinguishing Query (`C2`):** Given an active comparator `(primary, alt)` on port $p$ with disjoint causal supports, evaluate the circuit's two arms across candidate overrides $a^* \in \mathbb{Z}_{2^k}$ on an actionable channel $c$ in their symmetric support difference and pick an $a^*$ where $\hat{y}_{\text{primary}}(a^*) \neq \hat{y}_{\text{alt}}(a^*)$.
   - **Query Type 2 — Counterfactual Sensitivity Falsification Probe (`C1`/`C3`):** Given a grounded single primary cone on port $p$ that uses actionable `BoundaryIn(c)`, reuse Arkhe's exact counterfactual sensitivity (`src/structural/sensitivity.rs`) to choose $a^* \in \mathbb{Z}_{2^k} \setminus \{x_c(t)\}$ such that $\hat{y}_p(\text{do}(c := a^*)) \neq \hat{y}_p(x_c(t))$.
   - **Query Type 3 — Active Support / $L^*$ Coverage Query (`C4`):** On `QuerySymbols` transducers, select the least-observed query symbol $q^* \in \mathbb{Z}_{2^k}$ (measured directly from observed query counts, breaking ties deterministically via the seeded RNG) to escape the passive $q_t = 0$ orbit and expose unvisited transitions.
4. **Noise-Robust Sequential Prequential KT Refutation & Persistent Counterexamples:**
   - **No 1-error hair-trigger:** Each interventional probe hypothesis maintains a sequential prequential KT evidence log comparing its observed interventional match rate against both the unperturbed null model and its own passive match rate (using the exact M5 `PrequentialKt` log-likelihood machinery — zero arbitrary thresholds!):
     - **Refuted** when cumulative interventional prequential evidence decisively rejects the hypothesis (at $\varepsilon = 0$, a small deterministic sequence of consistent mismatches suffices; at $\varepsilon > 0$, sequential evidence rejects spurious `~95%` mismatch while never rejecting true `~5%` noise).
     - **Corroborated** when cumulative interventional evidence confirms the hypothesis predicts post-intervention responses accurately, terminating further probing for the current `(structure_epoch, channel)` so true causal invariants (`C3`) are never needlessly disturbed.
   - **Refutation action & counterexample persistence:**
     - On `C2` (comparator pair), interventional disagreement directly feeds [`ComparatorWakeWindow`](../src/structural/learner/mod.rs) so existing M2b disagreement pruning excises/swaps out the losing spurious arm cleanly.
     - On `C1` (single spurious cone) or `C4` (spurious passive-orbit rule), confirmed refutation commits the interventional counterexample transitions `(action_frame, input_frame, truth)` into a bounded `CounterexampleBuffer` (capacity derived from $W_{\text{diag}}(k)$), prunes/resets the refuted spurious cone on port $p$, and enforces `CounterexampleBuffer` consistency inside wake replay (`replay.rs`), candidate sprouting (`sprout.rs`), sleep `S-B` replay (`sleep_ops.rs`), and promotion Gate 2 (`src/structural/promotion/`), preventing any refuted spurious shortcut from ever being re-sprouted or promoted.

### 2.2 Required M6 Exploratory Measurements (Phases 2 & 4, Before Phase 5 Lock)

Executed via the dedicated runnable exploratory CLI `arkhe explore-m6` ([Execution Plan §4](milestone_6_execution.md#4-phase-by-phase-deliverables-runnable-tooling--executable-allowlists)) on owner-scoped disjoint seeds `5_000..=5_199` (JSON in `/tmp/`; strictly non-gating per Rule 8) to supply Rule-9 feasibility bounds and Phase 5 exact power calculations:

1. **Passive-cannot-refute baseline verification (`5_000..=5_099`, Phase 2):** Run passive Arms `P-W` (wake-only) and `P-S` (both `S-A` `ConsistencyOnly` and `S-B` `ConsistencyReplay`) across `C1` (`SpuriousFork`), `C2` (`SpuriousComparatorPair`), `C3` (`TrueCausalChain`), and `C4` (`ActiveQueryTransducer`) at $k \in \{1, 2, 4\}$ (`Clean` & `Noisy`). Verify that `P-W` and `P-S` lock cleanly on the passive stream yet achieve `~0%` refutation and high out-of-distribution causal loss on `C1`/`C2`/`C4`, proving the benchmark isolates genuine interventional epistemology (`adv_act_5`).
2. **Active interventional & targeted-vs-random census (`5_000..=5_199`, Phase 4):** Run paired equal-compute Arms `P-W`, `P-S` (`S-B` + `S-A`), `I` (`EpistemicGuided`), and `I-Rand` (`RandomExploratory`) across:
   - **`5_000..=5_099` (`C1`, `C2`, `C3`):** Confounded forks (both latent-common-cause autonomous recovery and true-delayed-parent $C \to B$ recovery), comparator ambiguities, and matched true-causal controls across $k \in \{1, 2, 4\}$, `Clean` ($q = 0$) and matched-per-bit `Noisy` ($q \in \{0.01, 0.025\}$).
   - **`5_100..=5_199` (`C4` + Promotion Safety):** Dormant-branch Mealy transducers ($L^*$ queries) across $k \in \{1, 2, 4\}$ (`Clean` & `Noisy`), plus wake–sleep axiom promotion audits verifying `0` promoted spurious axioms once refuted (`adv_act_6`).
   - Record runtime (`t_20 <= 30 min`), conservation error (`<= 1e-11`), compute-parity ratios, per-cell refutation rates, causal generalization KT deltas, false-refutation rates on `C3`, and `--binding-trace` attribution.

*(Exploratory summary tables from Phases 2 & 4 will be appended here before Phase 5 `DR #71` gate lock.)*

---

## 3. Interventional Comparison Contract (Streams, Compute & Causal Evaluation)

Every comparative claim in `G6.3`–`G6.5` (and exploratory sweeps in `explore-m6`) obeys one unambiguous, machine-checked contract:

### 3.1 Identical Underlying Generator & Pre-Action Observation Stream

- **Shared generator initialization & domain-separated noise:** For every `(task, k, noise, seed)` tuple comparing Arms `P-W`, `P-S`, `I`, and `I-Rand`, instantiate all arms from the identical initial generator state and domain-separated per-tick/per-channel `SeedBank` noise stream.
- **Pre-action digest identity:** Hash the clean and observed frames up to the first non-passive tick of Arm `I` and assert `common_pre_action_digest_identical == true` (`G6.1`), proving Arm `I` receives zero information advantage prior to acting.
- **Observation-first compliance:** Assert `first_action_tick > 0` and that every triggered action port met its groundedness/comparator precondition before firing (`observation_first_violations == 0`).

### 3.2 Equal-Compute Accounting & Query Cost Metering

- **Strict tick parity (`max_tick_diff == 0`):** Every compared arm executes the exact same total substrate tick budget $T$ (`wake_ticks + sleep_ticks`, where interventional ticks count inside `wake_ticks` — Arm `I` receives **zero** bonus ticks for acting!).
- **Strict expanded Level-0 node-eval parity (`1:1` metering):** Every counterfactual circuit evaluation performed by Arm `I`'s query planner (to find distinguishing $a^*$ values or evaluate `CounterexampleBuffer` replays) is metered into `ComputeLedger` (`action_query_node_evals` + `replay_node_evals`), and enforced under `raw_node_evals(I) <= max(raw_node_evals(P-W), raw_node_evals(P-S))` (with an explicit `1:1` parity ratio tail metric `g61_raw_ratio_i_max <= 1.0`, matching M4b/M4c/M5 discipline).
- **Action-budget efficiency telemetry:** Always report `interventional_ticks_used`, `interventional_fraction = interventional_ticks_used / T`, `ticks_to_refutation: Option<u64>` (right-censored per M5 §3.2 — never silently imputed as $T$!), and `counterexamples_retained` alongside predictive performance.

### 3.3 Out-of-Distribution Causal Generalization & Refutation Scoring

To prevent any circular or tautological grading, every arm's **final frozen circuit** (with growth, pruning, sleep, and actions disabled) is evaluated on **two disjoint deterministic held-out test roll-outs** of length $T_{\text{eval}}$:

1. **Passive Evaluation Roll-Out ($L_{\text{eval}}^{\text{passive}}$):** Unperturbed generator stream (`ActionFrame::Passive`). Measures passive observational KT loss (bits/symbol) and regret vs. the clean Bayes oracle—ensuring active intervention never degrades passive prediction.
2. **Interventional / Query Evaluation Roll-Out ($L_{\text{eval}}^{\text{causal}}$):**
   - On `C1`/`C2`/`C3`: Deterministic schedule of exogenous Pearl interventions $\text{do}(A(t) := a^*_t)$ drawn from an independent evaluation seed, scoring prediction loss strictly on the **non-intervened target channel(s) $B$**!
     - Any spurious $A \to B$ theory fails systematically on $\text{do}(A := a^*_t)$ (`C1`/`C2`).
     - Any true causal $A \to B$ theory predicts $B(t+1) = g(a^*_t)$ accurately (`C3`).
   - On `C4`: Deterministic schedule of non-zero query inputs $q_t \in \mathbb{Z}_{2^k}$ visiting the full query alphabet and hidden branches, scoring prediction loss on all observation channels!
3. **Exact Structural Refutation Indicator (`spurious_refuted: bool`):** Independently verified by exact counterfactual sensitivity on the final frozen circuit: on `C1`/`C2`, the target port $B$'s final cone has **zero** causal sensitivity to the spurious proxy `BoundaryIn(A)` while achieving post-lock passive & causal KT accuracy matching the true mechanism! On `C3`, the target port $B$'s final cone **retains** non-zero causal sensitivity to the true parent `BoundaryIn(A)` (`true_invariant_preserved: bool`).

---

## 4. Pre-Registered Gate Architecture, Statistical Policy & Option D Tails

### 4.1 Provisional Gate Matrix & Feasibility (`DR #71` Locks Final Margins in Phase 5)

Stratify `Clean` ($\varepsilon = 0$, `GateRegime::Clean`) and `Noisy` ($\varepsilon > 0$, `GateRegime::Noisy`) strictly; never pool across strata ([Charter §2.8](foundational_research_charter_v3.md#28-statistical-policy-holdout-governance-and-retained-baseline-regression-gate)). Per Rules 8–9, exact-mode invariants (`G6.1`–`G6.2`) are locked immediately by theoretical exactness; comparative thresholds and power-verified task subsets (`G6.3`–`G6.5`) are finalized in Phase 5 (`DR #71`) strictly from `5_000..=5_199` exploratory baselines:

| Gate ID | Stratum | Definition & Statistical Test (`N = 100`, `5 × 20`) | Provisional Target (Locked Phase 5 `DR #71`) | Rule-9 Feasibility Basis |
| :--- | :---: | :--- | :--- | :--- |
| **`G6.1`** | `Clean` & `Noisy` | **Invariants, Conservation & Compute Parity:** `excluded_cases == 0`, `sprout_blocked_max_nodes == 0`, `consolidation_budget_exhausted == 0`, `max_tick_diff == 0`, `max_conservation_err <= 1e-11`, `raw_ratio_i <= 1.0`, `self_intervened_reward_abs == 0.0`, `action_port_scored == 0`, `common_pre_action_digest_identical`, `observation_first_violations == 0`. | **`exact_mode = true, P_target = 1.0`** (locked now) | Exact analytical conservation ($\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$) and deterministic metering proven in `m2b`–`m5`. |
| **`G6.2`** | `Clean` & `Noisy` | **Epistemological & Soundness Controls (`adv_act_1..adv_act_6`):** Self-intervention masking, action-port isolation, passive bit-identity, `P-S` sleep-cannot-refute confirmation on Clean `C1`/`C2`/`C4`, and `0` refuted-spurious promotions/re-sprouts (`CounterexampleBuffer` enforcement). | **`exact_mode = true, P_target = 1.0`** (locked now) | Exact deterministic structural checks & `FactBuffer`/`CounterexampleBuffer` replay gate. |
| **`G6.3a`** | `Clean` & `Noisy` | **Spurious Correlation Refutation (`H10` Core — `C1` `SpuriousFork`, `C2` `SpuriousComparatorPair`, $k \in \{1, 2\}$ + exploratory $k = 4$):** `StratifiedGateAudit` + `PairedEffectTest` superiority (`I` vs `P-W` and `I` vs `P-S`) on `L_eval_causal` (`delta_0 = 0.0`, HL LCB `> 0.0`) + spurious-refutation rate + passive KT non-inferiority. | **Provisional:** `Clean >= 0.95`, `Noisy >= 0.80`; `PairedEffectTest` Holm-Bonferroni `alpha_FWER = 0.01`; exact power `> 99%` locked in Phase 5 | On `C1`/`C2`, passive arms have theoretical `0%` refutation (spurious proxy is exact & MDL-optimal passively); targeted `do(A := a*)` yields `100%` (`Clean`) / `1 - epsilon` (`Noisy`) single-tick falsification signal. |
| **`G6.3b`** | `Clean` & `Noisy` | **Directed vs. Random Intervention Ablation (`I` vs `I-Rand`):** `PairedEffectTest` comparing `ticks_to_refutation` (right-censored) and `interventional_ticks_used` / `L_eval_causal` between sensitivity/comparator-guided queries (`I`) and random interventions (`I-Rand`) on representative `C1`/`C2` tasks. | **Provisional (locked Phase 5):** Superiority on `ticks_to_refutation` / query efficiency on cells with `> 99%` power; honest characterization if tied on small $k = 1$ binary spaces | Sensitivity/comparator guidance hits a distinguishing $a^*$ on tick 1 (`p = 1.0`) vs. $O(1/(K \cdot 2^k))$ for random channel/symbol picks (strongest at $k \ge 2$ & $K \ge 3$). |
| **`G6.4`** | `Clean` & `Noisy` | **True Structural Invariant Specificity (`C3` `TrueCausalChain`, $k \in \{1, 2\}$ + exploratory $k = 4$):** `StratifiedGateAudit` (`true_invariant_preserved == true`, `wrongful_refutations == 0` Clean) + `PairedEffectTest` KT non-inferiority (`I` vs `P-S`) on both `L_eval_passive` and `L_eval_causal`. | **Provisional:** `Clean >= 0.95` (`0` wrongful refutations), `Noisy >= 0.85`; KT non-inferiority Holm `alpha_FWER = 0.01` locked Phase 5 | Under true causal $A \to B$, `do(A := a*)` matches `B(t+1) = g(a*)` with probability `1.0` (`Clean`) / `1 - epsilon` (`Noisy`); sequential prequential KT corroborates early without pruning. |
| **`G6.5`** | `Clean` & `Noisy` | **Active $L^*$ Query Learning (`C4` `ActiveQueryTransducer`, $k \in \{1, 2\}$ + exploratory $k = 4$):** `StratifiedGateAudit` + `PairedEffectTest` superiority (`I` vs `P-W` and `I` vs `P-S`) on out-of-sample query-sequence loss `L_eval_causal` (`HL LCB > 0.0`) + passive KT non-inferiority. | **Provisional:** `Clean >= 0.95`, `Noisy >= 0.80`; `PairedEffectTest` Holm `alpha_FWER = 0.01`; exact power `> 99%` locked Phase 5 | Passive arms stay on $q_t \equiv 0$ and suffer irreducible $\Omega(1)$ loss on unvisited $q_t \neq 0$ branches; active coverage queries visit all $2^k$ query symbols within $O(2^k)$ ticks. |

### 4.2 Statistical Decision Policy

Reuses Arkhe's verified statistical machinery with zero ad-hoc overrides:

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
| **`G6.2:<task>`** | `sprout_blocked_max_nodes`, `g62_adv_controls_failed`, `g62_passive_sleep_false_refutations`, `g62_refuted_spurious_resprouts`, `g62_refuted_spurious_promotions` |
| **`G6.3a:<task>`** | `sprout_blocked_max_nodes`, `g63a_refutation_rate_i`, `g63a_refutation_rate_ps`, `g63a_causal_kt_advantage_vs_ps_hl_lcb`, `g63a_causal_kt_advantage_vs_pw_hl_lcb`, `g63a_passive_regret_vs_oracle_p95`, `g63a_ticks_to_refutation_p95`, `g63a_interventional_fraction_max` |
| **`G6.3b:<task>`** | `sprout_blocked_max_nodes`, `g63b_refutation_rate_guided`, `g63b_refutation_rate_random`, `g63b_speedup_refutation_hl_lcb`, `g63b_action_ticks_saved_median`, `g63b_paired_p_value` |
| **`G6.4:<task>`** | `sprout_blocked_max_nodes`, `g64_invariant_preserved_rate`, `g64_wrongful_refutations_total`, `g64_passive_regret_diff_p95`, `g64_causal_regret_diff_p95`, `g64_early_corroboration_ticks_p95` |
| **`G6.5:<task>`** | `sprout_blocked_max_nodes`, `g65_query_kt_advantage_vs_ps_hl_lcb`, `g65_query_kt_advantage_vs_pw_hl_lcb`, `g65_passive_regret_vs_oracle_p95`, `g65_distinct_queries_issued_min`, `g65_counterexamples_discovered_min` |

---

## 5. Kill & Revisit Criteria

> [!IMPORTANT]
> Per [Charter §7](foundational_research_charter_v3.md#7-milestones) and Rule 11, Milestone M6 is the capstone epistemological test of Charter v3 (`H10`, opening the next charter). Negative, boundary, or trade-off findings are valid scientific results: record triggers in [`blocker_report.md`](templates/blocker_report.md) and escalate to Level-2 Chief Scientist rather than weakening tasks, adding extrinsic action rewards, subsidizing Arm `I`'s compute, or tuning magic thresholds.

1. **Passive baseline fails to be genuinely confounded (`adv_act_5` revisit):** If passive Arms `P-W` or `P-S` already solve `C1`/`C2`/`C4` without interventions in Phase 2, the task construction fails to isolate `H10`—stop before Phase 3 and tighten the mathematical confounding symmetry (never artificially hobble `P-S`!).
2. **Spurious-refutation failure (`H10` Core revisit):** If Arm `I` fails to beat passive `P-S` on Clean `C1`/`C2` spurious refutation and causal generalization under equal compute in Phase 4, stop before Phase 5, diagnose whether the bottleneck is query selection, sequential KT refutation latency, or post-refutation causal re-sprouting, and escalate (`DR #`).
3. **Specificity collapse (`G6.4` kill/revisit):** If interventional probing causes `> 0` wrongful refutations on Clean `C3` true causal chains—or if noisy `C3` false-refutation rates cannot be bounded without breaking noisy `C1`/`C2` refutation—escalate immediately to Chief Scientist to re-derive the sequential prequential KT refutation law (never introduce an arbitrary tuned threshold).
4. **Guided-vs-random parity (`G6.3b` honest boundary):** If `G6.3a` succeeds while `G6.3b` shows sensitivity/comparator-guided queries do not beat random interventions (e.g., on tiny $K=2, k=1$ domains), report that distinction honestly as a characterization finding rather than inflating claims of query optimality.
5. **Soundness/conservation hard stop:** Any non-zero self-intervened reward flux, action-port scoring leak, conservation drift `> 1e-11`, refuted spurious axiom passing promotion Gate 2, compute parity violation (`raw_ratio_i > 1.0`), or `SproutBlockedMaxNodes > 0` blocks acceptance unconditionally.
6. **Scope/complexity split trigger:** If combining Pearl `do()` channel-override interventions (`C1`–`C3`) with Angluin $L^*$ query transducers (`C4`) proves too wide for a single clean milestone or threatens `t_20 > 30 min`, escalate to Chief Scientist for an authorized **`M6a` (Channel-Override Causal Refutation: `C1`–`C3`) / `M6b` (Active $L^*$ Query Transducers: `C4`)** split ([Charter §7.1](foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights)).

---

## 6. User Sign-Off & Attainment Record

- **Pre-registration sign-off:** `Pending User / PI approval`
- **Phase 0a/0b doc hygiene & global M6 seed guards (`5_000..=5_199`, `5_200..=5_399`, `20_800..=20_899`, blocked `60_400..=60_499`):** `<Pending Phase 0>`
- **Phase 1 Chief Scientist `DR #69` (interventional economy + `ring_period_bound` disposition) & substrate/conservation commit:** `<Pending Phase 1>`
- **Phase 2–4 exploratory census (`5_000..=5_199`, passive-cannot-refute + active `I` vs `I-Rand`):** `<Pending Phases 2–4>`
- **Phase 5 pre-registration gate lock (`DR #71`, `G6.1`–`G6.5`, exact power table, `60_400..=60_499` opened strictly for `verify-m6 --holdout`):** `<Pending Phase 5>`
- **Retained-baseline gate (`python3 scripts/check_retained_baselines.py --require-clean`):** `<Pending Phase 6 / Phase 7>`
- **Dev (`5_200..=5_399`) & 100-seed confirmation (`20_800..=20_899`) summary + immediate confirmation seal commit:** `<Pending Phase 6>`
- **100-seed single-shot holdout (`60_400..=60_499`) outcome + immediate holdout seal commit:** `<Pending Phase 7>`
- **Binding dispositions ([Execution Plan §2.1](milestone_6_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4)) complete:** `<Pending Phase 7>`
- **Consumed seed closure commits (`allow_with_flag: false` for `20_800..=20_899`, `5_000..=5_199`, `60_400..=60_499`):** `<Pending Phases 6–7>`
- **Source digest (`source_tree_fnv1a128`):** `<Pending Phase 7>`
- **Independent review status (`S4` & Charter v4 handoff):** `Open`
