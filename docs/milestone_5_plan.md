# Milestone M5: Variable & Heterogeneous Width Scaling (`H9`) — Scientific Pre-Registration

**Date:** 2026-12-06  
**Status:** `Approved by User (2026-12-06); ready for Phase 0a`  
**Companion Execution Plan:** [Milestone M5 Verification Governance, Parameter Inventory & Phased Execution Plan](milestone_5_execution.md) (global seed ledger, parameter inventory & binding dispositions, Phase 0 cleanup/guards, Phase 1–7 deliverables & executable allowlists, harness-neutral playbook)  
**Charter Links:** [Charter v3](foundational_research_charter_v3.md), [Parameter Inventory](parameter_inventory.md), [Research Record](research_record.md), [Decision Records](decision_records.md), [Milestone Invariants](milestone_invariants.md), [Repo Guidelines](instructions/repo-common.md)  
**Handoff Baseline:** Clean post-M4c baseline [`retained_baselines_pre_m5_refactor.json`](evidence/m4c/retained_baselines_pre_m5_refactor.json) (`3d12b2f`, `32/32` gates across `m2a`–`m4c` + `golden_traces`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`), witness [`reusable_axiom_m4c_level2_witness.json`](evidence/m4c/reusable_axiom_m4c_level2_witness.json), and Chief Scientist [`DR #64`](decision_records.md) (`docs/evidence/pre_m5/wp4_disposition_memo.md`, archived in Phase 0a).

---

## 1. Charter Hypotheses, Codebase Delta & Decision Rights

### 1.1 Hypotheses Tested (`H9`) & Explicit Non-Goals

- **Primary hypothesis ([Charter §6 H9](foundational_research_charter_v3.md#6-hypotheses), [§2.3–§2.4](foundational_research_charter_v3.md#24-width-as-a-research-axis), [§7 M5](foundational_research_charter_v3.md#7-milestones)):**
  1. **Phase W1 — Uniform width scaling ($k \in \{1, 2, 4, 8\}$), native-vs-bit-sliced efficiency & graded-residual isolation:**
     - **Principal comparison (`G5.3a`):** Native $\mathbb{Z}_{2^k}$ ($k \in \{2, 4, 8\}$) circuits shorten reconstructed-word time-to-lock ($t_{\text{lock}}$) and improve comparable external MDL versus bit-sliced $k = 1$ encodings of the **exact same underlying noisy/clean observations** under deconfounded `Clean` ($q = 0$) and matched-joint-observation `Noisy` strata, driven by a width- and noise-consistent prequential diagnostic law (zero magic numbers; [`DR #64`](decision_records.md)).
     - **Same-width residual-information ablation (`G5.3b`):** Because native `ADD`/`SUB`/`MUL` versus Boolean carry circuits already confers a primitive-expressiveness advantage, a representative same-width ablation holds the width-$k$ substrate, primitive vocabulary, candidate generator, and compute accounting identical while coarsening the learner's diagnostic/selection residual to binary match/mismatch ($\mathbf{1}[\hat{y} \ne y]$). Comparing `(native k, graded residual)` against `(native k, binary residual)` isolates graded-residual guidance from primitive expressiveness.
  2. **Ring-fragment `TRUNC` theorem lifting ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$, $k < k'$):** Axioms certified in $\mathcal{R} = \{\text{ADD}, \text{SUB}, \text{MUL}, \text{DELAY}, \text{SPLIT}\}$ at $k' \in \{4, 8\}$ lift via $x \mapsto x \bmod 2^k$ (with state initialization masked via `init & dst.mask()`) into `EquivalenceCertificate`-verified axioms at $k \in \{1, 2, 4\}$ with `0` re-saturation steps, `0` atomic drift, and positive wake speedup—while unconditionally rejecting any body or transitive callee containing `EQZ` or `EXT`.
  3. **Phase W2 — Heterogeneous-width circuits (`TRUNC` & `EXT`):** Extending `substrate::Circuit` with runtime per-port/node width tags and `TRUNC` ($k' \to k$) / `EXT` ($k \to k'$) preserves exact per-arm $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$ conservation, strict edge typing, and uniform backward reduction (`golden_traces` bit-identical), while lowering **comparable external MDL** ($L_{\text{total}}^{\text{ext}} = L_{\text{struct}} + L_{\text{data}}^{\text{ext}}$, explicitly charging width assignments and conversions) on mixed-width generators versus homogeneous wide-only circuits.
- **Explicit non-goals:** Interventional actions (`M6` / `H10`, [§4.5](foundational_research_charter_v3.md#45-observation-first-action-later)); substrate meta-level ([§10](foundational_research_charter_v3.md#10-long-term-horizon)); reopening closed `M1`–`M4c` banks; any Arm-C compute subsidy (`> 1× raw_A`, rejected in [`DR #64`](decision_records.md)); or equating widths via marginal $q$ alone without coupled observations and full $(q, \varepsilon_{\text{sym}}, H_{\text{ch}}, H_{\text{react,port}})$ reporting.

### 1.2 Verified Codebase Delta Entering M5

1. **Pre-M5 distraction clutter, global seed gaps & `UMQ-1` bug (`DR #64`):** Completed pre-M5 docs (`135 KB`), manifest, `PreM5Diagnostic` CLI/harness, and `~263 MB` of `/tmp/` dumps distract M5+ agents ([Execution Plan §3](milestone_5_execution.md#3-phase-0-repository-distraction-cleanup--hardened-m5-starting-point)). In [`src/stats_tests.rs`](../src/stats_tests.rs), `census-m4b` still accepts seed `60_300`, so M5 reservations must be protected globally from Phase 0b. In [`consolidation_ops.rs`](../src/structural/learner/consolidation_ops.rs) (`99–108, 382–391`), `last_completed_consolidation_key` omits changing fact-buffer content identity and active Level-2 call state (`11` `G4C.4` regressions; fixed Phase 0b via monotonic `FactBuffer::content_version()`).
2. **Fixed M1 scaffolding (`UMQ-2`, `UMQ-3`):** [`diagnostics/mod.rs`](../src/structural/growth/diagnostics/mod.rs) fixes `W_diag = 64`, Miller–Madow bias, `mi_threshold_bits = 0.05`, and `min_match_gain = 4`, undersampling at $k \in \{4, 8\}$ ($|A|^2 \in \{256, 65{,}536\}$) and causing `30k–43k` `candidate_undecidable` on $k = 1$ Noisy.
3. **`k = 8` sensitivity & certification (`UMQ-4`):** [`sensitivity.rs`](../src/structural/sensitivity.rs) switches to `sensitivity_sample_count = 8` above `EXACT_SENSITIVITY_MAX_BITS = 4`; [`certify.rs`](../src/structural/surgery/certify.rs) skips exhaustive truth tables for $k > 4$. Both require conservation, variance, and algebraic-exactness audit at $k = 8$.
4. **No `TRUNC` lifting or W2 primitives (`UMQ-5`):** [`Circuit`](../src/substrate/circuit.rs) stores one uniform `width: Width`; [`Primitive`](../src/substrate/primitive.rs) has 6 variants (with exhaustive matches across `substrate/`, `baselines/random_search.rs`, `structural/{sensitivity,egraph,surgery,growth,proof_checker}`, and `metrics/`); [`NullModel`](../src/metrics/null_model.rs) and [`mdl`](../src/metrics/mdl/mod.rs) lack per-port width typing and a cross-width comparable external data coder.

### 1.3 Decision Rights & Escalation Levels

Per [Charter §7.1](foundational_research_charter_v3.md#71-milestone-lifecycle-and-decision-rights), [`repo-common.md`](instructions/repo-common.md) Rules 2, 4, 5, 7, [roles](instructions/roles/README.md), and [`agent_roles.json`](instructions/agent_roles.json) (resolve models per active harness via `python3 scripts/agent_roles.py model <role> --harness <h> [--effort xhigh]`):

- **Implementation Workers (`implementer`; `high` default, `xhigh` Phases 1, 4a, 4b)** & **Verifiers (`verifier`; `medium`)**: bound by the [Worker Contract](instructions/roles/implementation-worker.md#worker-contract) (2-strike bound, stop on `SproutBlockedMaxNodes`, report bindings with attribution, never weaken assertions or mask counters).
- **Level 1 ([Coordinator](instructions/roles/coordinator.md), `frontier-reasoning`):** Intra-phase execution, localized bugs, harness alignment, verification gating, and active-harness lifecycle hygiene.
- **Level 2 ([Chief Scientist](instructions/roles/chief-scientist.md), `frontier-reasoning`):** Charter §§2–3 amendments, [`parameter_inventory.md`](parameter_inventory.md) Derived Scaling Laws (`UMQ-2`/`UMQ-3`), Rule-4 re-blessing, Phase 5 gate/power lock & Rule-9 recalibration, milestone splits (`M5a`/`M5b`), binding dispositions ([Execution Plan §2.1](milestone_5_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4)), `S3` holdout authorization, holdout-failure adjudication, and `S4` closeout.
- **User (Principal Investigator):** Approves this plan; intervenes only if Charter-Core Invariants (§§0–1, holdout isolation) or the overarching Charter goal are at risk.

---

## 2. Exploratory Characterisation Summary & Required M5 Measurements

### 2.1 Measured Pre-M5 Findings (`WP0`–`WP4`, `DR #64`, Non-Gating)

Exploratory runs on `Budget` (`3_400..=3_499`, `N = 100`) and `Noise` (`3_500..=3_519`, `N = 20`) established four non-gating facts (Rule 8 — never adopt as confirmatory gates):

1. **No Arm-C target-cap subsidy (`WP2`):** Doubling target B/C caps (`F1 -> F2`) produced `0` verdict flips, `0` significant McNemar shifts ($p \ge 0.1185$), `0/133` `F2` rescues, and `0` `F0` rescues, while rescuing `6` `F3` lock-tail cases and breaking `G4C.1` containment (`532/800`). `DR #63(b)` is re-scoped to **shared equal-compute width/noise prequential diagnostic & horizon scaling** (`UMQ-2`).
2. **Case-A latch bug (`UMQ-1`):** `consolidation_budget_exhausted` `3 -> 0` triggered `11` `G4C.4` `1 -> 0` regressions via stale `last_completed_consolidation_key`.
3. **Stage-partitioned noisy bottlenecks (`UMQ-3`):** `F0` source Gate-1/groundedness (`k = 1` `393/400` empty palettes; `spatial_ca_kernel:k2` `40/100`, `332` Gate-1 rejections, `0` budget exhaustion), `F2` wake macro disagreement pruning (`RhythmRecombination:k2` `71/100` `F2`), and `F3` high-noise lock tail (`SharedTapLfsr:k2` `20/20` through $q = 0.0333$, `16/20` at $q = 0.05$).
4. **`k = 1` Noisy revisit (Rule 11):** `k = 1` drops `20/20 -> 0/20` at $q = 0.0251$ ($H_{\text{react,port}}/k = 37.2\%$) while `k = 2` transfers at $40.3\%\text{–}52.5\%$. Per the `DR #64` handoff memo, M5 must run a **before-and-after** diagnostic-law comparison on fresh exploratory streams to separate fixed `W_diag = 64` scaffolding effects from genuine width effects.

### 2.2 Required M5 Exploratory Measurements (Phases 2 & 4b, Before Phase 5 Lock)

Executed via the dedicated runnable exploratory CLI `arkhe explore-m5` ([Execution Plan §4](milestone_5_execution.md#4-phase-by-phase-deliverables-runnable-tooling--executable-allowlists)) on owner-scoped disjoint seeds `4_000..=4_199` (JSON in `/tmp/`) to supply Rule-9 feasibility bounds and Phase 5 power calculations:

1. **Before/after diagnostic-law low-noise comparison (`4_000..=4_099`, Phase 2):** Run the low-noise sub-sweep ($q \in \{0, 0.002, 0.005, 0.01, 0.02\}$ across $k \in \{1, 2, 4, 8\}$ and key `M4c`-like stateful/memoryless motifs) on **identical** fresh exploratory streams under both `DiagnosticLaw::LegacyFixedScaffolding` (pre-`UMQ-2`) and `DiagnosticLaw::PrequentialKt` (post-`UMQ-2`). This directly fulfills the `DR #64` handoff requirement and distinguishes scaffolding gains from intrinsic width effects. (`LegacyFixedScaffolding` is an exploratory comparator only—never available in confirmatory `verify-m5` and deleted in Phase 7a.)
2. **Deconfounded `W1` factorial + same-width residual ablation (`4_000..=4_099`, Phase 2):** Under the §3 Comparison Contract, run:
   - **Principal native-vs-bit-sliced factorial:** `Clean` ($q = 0$) and coupled-observation `Noisy` across $k \in \{2, 4, 8\}$ native generators vs deterministically bit-sliced $k = 1$ counterparts of the exact same noisy/clean word streams, plus matched $1 - H_{\text{react,port}}/k$ and exploratory independent-bit-flip sensitivity check.
   - **Representative same-width residual-information ablation:** On a compact, representative subset (e.g., `T1`/`T2` affine/coupled and `T3a`/`T3b` ring/counter tasks at $k \in \{4, 8\}$, `Clean` and `Noisy`), compare `(native k, graded residual)` against `(native k, binary match/mismatch residual)` with identical primitives, candidate vocabulary, and compute accounting.
3. **`k = 8` sensitivity & runtime audit (`UMQ-4`, Phase 2):** Algebraic/exhaustive vs sampled (`8`) sensitivity on conservation, variance, determinism, and `t_20 <= 30 min`.
4. **`TRUNC` lifting & `W2` census (`4_100..=4_199`, Phases 3 & 4b):** Ring-fragment yield at $k' \in \{4, 8\}$, `TRUNC` transfer speedup at $k \in \{1, 2, 4\}$, and `W2` mixed-width ($k_{\text{lo}} \in \{1, 2\} + k_{\text{hi}} \in \{4, 8\}$) comparable external MDL breakdown (`L_struct`, `L_data`, `L_total`) vs homogeneous $k_{\text{hi}}$-only circuits, with `SourceAccountingAudit` and `--binding-trace`.

#### Phase 2 Measured Exploratory Summary (`4_000..=4_099`, `5 × 20`, Post-`DR #66e`, Non-Gating)

Smoke `0..=19` (`t_20 = 768.47s <= 30m`, `blocked_max_nodes = 0`, `budget_exhausted = 0`, `digest_ok = true`, `max_tick_diff = 0`, `max_cons_err = 1.78e-13`) and `4_000..=4_099` (`wall = 3788.56s`, `t_20 = 757.71s`, `digest_ok = true`, `max_tick_diff = 0`, `max_cons_err = 2.33e-13 <= 1e-11`, `budget_exhausted = 0`) ran in `/tmp/` (`explore-m5 --mode all`):

| Sub-Sweep (`4_000..=4_099`, `N = 100`) | Cells | Paired `t_lock` W/T/L (`both_never`) | Paired External MDL W/T/L | Key Measured Findings |
| :--- | :---: | :---: | :---: | :--- |
| **(a) Before/After (`PrequentialKt` vs `Legacy`)** | `60` | `2069 / 3909 / 22` (`0`) | — | `BA:M4cMemoryless:k4` (`0.00..0.01 -> 1.00`, `t=128..265`), `BA:M4cMemoryless:k8` (`0.00 -> 1.00`, `t=128..270`), `BA:M4cCounter:k8` (`0.00 -> 1.00`, `t=128..270`); `k=1,2` `1.00` across `q <= 0.02`. |
| **(b) `W1` Factorial (`G5.3a`, Native vs Bit-Sliced)** | `63` | Clean `1400 / 200 / 500`; Noisy `2268 / 1013 / 919` | Clean `1700 / 0 / 400`; Noisy `3514 / 0 / 686` | Native `1.00` Clean & `0.99–1.00` coupled-Noisy on `T1_Affine`, `T2_DelayedAffine`, `T2_CrossLinear`, `T3b_CounterPow2`, `T3a_SpatialCA` across `k=2,4,8` (bit-sliced `0.00` on all `k=8` and `T3a_SpatialCA`). Indep-bit flip drops `k=8` native (`0.49` on `T1`/`T2`/`T3bPow2`, `0.33` on `T3a`). |
| **(c) `G5.3b` Ablation (`Graded` vs `Binary`)** | `20` | `1402 / 566 / 32` | `1555 / 180 / 265` | `k=4`: Graded locks faster (`T1` `128 vs 353`, `T2` `128 vs 140`, `T3a` `130 vs 411`) & higher coupled-Noisy lock (`1.00 vs 0.64–0.76`). `k=8`: Graded `1.00` on `T1`, `T2_Del`, `T2_MV`, `T3a` vs Binary `0.00` (`0.04` on `T2_MV` noisy). |
| **(d) `k = 8` Audit (`UMQ-4`)** | `4` | — | — | `exact_det = true`, `sampled_det = true`, `max_cons_err = 5.09e-14`, probe `EQZ` err `0.00e0` (exact) vs `1.21e-01` (sampled `8`), `exact_us = 34621` vs `sampled_us = 5088`. |

- **Honest `T3b_CounterModN` / `T3c_LFSR` Boundaries & Rule-5 Bindings Flagged for Phase 5 `DR #67`:**
  - `T3b_CounterModN` (`k=4` `mod 10`, `k=8` `mod 13`) locked `0/100` native (`ring_bound` at `max_ring_period = 6` + missing conditional wrap `x+1 - N*Eqz(x-(N-1))`; bit-sliced `k=1` locked `1.00` Clean / `0.89` coupled-Noisy at `k=4`, `0.00` at `k=8`).
  - `T3c_LFSR` (`taps=[1,3]`) locked `1.00` at `k=2`, `0.00` Clean / `0.21` coupled-Noisy at `k=4`, `0.00` at `k=8` (lacks 2-tap weighted `x(t-1)+3*x(t-2)` motif; `cand_trunc = 527086`, `lag_bound = 7000`, `ring_bound = 2391` aggregate).
  - **Compute guardrail (`SproutBlockedMaxNodes`):** `0` on `0..=19` smoke; `5 / 29,000` runs on `4_000..=4_099`, all on `W1:T3c_LFSR:k4` noisy `native_k` (`4061, 4070, 4085` coupled_noisy `solved=false`; `4059, 4086` indep_bit_noisy `solved=true` post-lock sprout hitting `max_nodes = 32`), queued for Phase 5 `DR #67` disposition so `verify-m5` maintains `excluded_cases == 0`.

#### Phase 4b Measured Exploratory Summary (`4_100..=4_199`, `5 × 20`, Non-Gating)

Executed via `arkhe explore-m5` on `4_100..=4_199` (`N = 100` across `5` banks; `0..=19` W2 smoke `t_20 = 731.42s <= 30m`) with `0` `typing_errors`, `0` `proof_errors`, `0` `blocked_max_nodes`, `max_tick_diff = 0`, and `common_stream_digest_all_identical = true`:

| Exploratory Sub-Sweep (`4_100..=4_199`) | Timing / Audit | Paired Lock / Transfer Summary | Key Measured Decomposition |
| :--- | :--- | :--- | :--- |
| **`trunc-transfer` (`20` cells, `2000` cases)** | `wall = 948.95s`, `t_20 = 189.79s`, `cons_err = 2.73e-15`, `audit = Clear` | `c_vs_a` `214/1714/72` (`both_never = 1698`); `arm_c = 0.115` vs `A/B = 0.149`; `arm_b_retired = 2000/2000` | `1404/1404` `TRUNC` lifts verified (`0` non-ring, `0` resat, `0` cert/atomic err, `0` `C > max(A,B)` parity violations). `RhythmRecombination` `k4->k1`/`k8->k1` Clean lock `1.00` (`100/0/0` C wins); Noisy `k4->k1` `0.15 vs 0.49`, `k8->k1` `0.12 vs 0.49`; `SharedTapLfsr` `k=8` `0/100` lifts; `source_accounting` `Failed` on target `eval/episode` caps (`157860`). |
| **`w2-heterogeneous` (`24` cells, `2400` pairs)** | Smoke `t_20 = 731.42s`; census `wall = 3647.05s`, `t_20 = 729.41s`, `cons_err = 1.78e-13`, `audit = Clear` | `t_lock` Het vs Hom `383/1780/237` (`2`); MDL W/T/L `793/0/1607` (`Clean` `300/0/900`, `Noisy` `493/0/707`); **`10/24`** net-savings cells | Mean deltas (`Het - Hom`): `L_struct = +219.33`, **`L_data_ext` (`KT` regret) `= -178.31`**, `L_total_ext = +41.02` bits (`T = 2000`). `trunc_coupling` saves in **7/8** cells (`-230.4` to `-490.4` net bits; `2.3x–3.9x` fewer bit-ops at `k_hi=8`), and `k_hi=8` noisy `ext_coupling`/`mixed_bank` save `-149.5` to `-234.1` net bits. |

- **Honest §5.3 Decomposition Flag:** Under `ExternalStreamMdlScorer`, per-node + per-port Elias-gamma width tags and `TRUNC`/`EXT` node costs add `+107..+201` bits (`+219.33` mean `delta_L_struct`) vs `0.0` un-tagged `hom_k_hi`, offsetting the `-178.31`-bit mean `L_data_ext` savings on clean `ext_coupling` (`delta_L_data = 0`) and clean `mixed_bank` (`T = 2000`); see §5.3 for Phase 5 `G5.5` scoping.

---

## 3. Cross-Width Comparison Contract (Streams, Compute & Comparable MDL)

Every comparative claim in `G5.3`–`G5.5` (and exploratory sweeps in `explore-m5`) obeys one unambiguous, machine-checked contract:

### 3.1 Identical Underlying Observations (Coupled Stream Generation)

- **Generate once at word level, then deterministically bit-slice:** For every `(generator, k, noise, seed)` pair comparing native width-$k$ against bit-sliced $k = 1$, generate the clean word stream $w_t \in \mathbb{Z}_{2^k}^C$ and the noisy observed word stream $\tilde{w}_t \in \mathbb{Z}_{2^k}^C$ **once** using the declared word-level channel noise model, then obtain the bit-sliced $k = 1$ clean and observed frames by deterministic bit extraction $(\text{bit}_0(\tilde{w}_t), \dots, \text{bit}_{k-1}(\tilde{w}_t))$.
- **Why matching marginal per-bit $q$ alone is invalid:** [`src/env/noise.rs`](../src/env/noise.rs) implements uniform symbol substitution (`IndependentSubstitution`). Matching per-bit marginal flip probability $q$ via $\varepsilon_{\text{sym}}(q, k) = q(2^k - 1)/2^{k-1}$ does **not** preserve joint multi-bit corruption: for example, at $k = 2, q = 0.02$, uniform symbol substitution flips both bits simultaneously with probability $\varepsilon_{\text{sym}}/3 = 0.01$, whereas independent per-bit flips yield $q^2 = 0.0004$ ($25\times$ difference). Generating the noisy word stream once and bit-slicing it guarantees **bit-for-bit identical joint observations** across arms.
- **Verification & full noise telemetry:** Hash the reconstructed clean and observed word streams on both arms and assert `common_stream_digest_identical == true` (`G5.1`). Always report $(q, \varepsilon_{\text{sym}}, H_{\text{ch}}, H_{\text{react,port}})$ per cell, and run an exploratory sensitivity check under independent per-bit flips in Phase 2 so any dependence on symbol-burst vs independent-bit noise is measured transparently.

### 3.2 Measurement Units, Lock Criteria & Compute Denominator

- **Sample-efficiency unit:** Environment frames (discrete generator ticks $t \in \{0, \dots, T_{\max}-1\}$). One word frame at width $k$ equals one simultaneous $k$-bit-channel frame for bit-sliced $k = 1$.
- **Reconstructed-word lock criterion ($t_{\text{lock}}$):** Lock is always evaluated on the **reconstructed word** $\hat{w}_t \in \mathbb{Z}_{2^k}^C$ against the clean ground-truth word $w_t$ using the identical grounded lock-window rule across arms. For bit-sliced $k = 1$, a tick matches iff **all $k$ bit-channels** match simultaneously so $\text{pack}(\hat{b}_{t,0..k}) = w_t$. Per-bit lock is never compared against whole-word lock.
- **Right-censored treatment of never-locked runs:** Represent lock time as `Option<u64>` (`locked: bool`, censor ceiling $T_{\max}$). Never drop failed locks from paired comparisons and never silently impute $t_{\text{lock}} = T_{\max}$ as if locked. Always report:
  1. Lock rate $\hat{p}_{\text{lock}}$ separately per arm, and
  2. Paired order statistics / win-tie-loss outcomes where any locked run strictly beats a never-locked run and dual never-locks count as conservative ties (§4.2).
- **Cross-width compute denominator & strict claim separation:**
  - **Primary equal-compute denominator:** Substrate primitive node-evaluations (`substrate_ticks` / expanded Level-0 ops, plus explicit `raw_C <= max(raw_A, raw_B)` parity on transfer arms).
  - **Secondary bit-work accounting (diagnostic telemetry):** Report bit-width-weighted operations $\text{bit\_ops} = \sum_v k_v \cdot \text{evals}_v$ alongside `substrate_ticks` for every cross-width comparison.
  - **Separate scientific claims:** Report **sample efficiency** (environment frames $t_{\text{lock}}$, lock rate, and cumulative external data bits over $T$ frames) **separately** from **computational efficiency** (`substrate_ticks` to lock and `bit_ops` to lock). A claim about sample efficiency must never be conflated with—or disguised as—a claim about computational cost.

### 3.3 Comparable External MDL Scoring & W2 Null-Model Comparability

- **Why per-arm `NullModel` conservation does not establish cross-arm MDL comparability:** In [`src/metrics/null_model.rs`](../src/metrics/null_model.rs), the Krichevsky–Trofimov null probability is
  $$P_{\text{null}}(s \mid k) = \frac{N_s + 1/2}{t + 2^{k-1}}.$$
  Changing port width $k$ changes the null reference model itself. Consequently, exact internal conservation $\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$ within each arm is a **necessary internal accounting invariant (`G5.1`)**, but does **not** by itself prove that $L_{\text{epistemic}}$ is comparable across arms that use different port widths or bit-slicing. In particular, an uncalibrated "wasted bits/tick" shortcut is **not** a sufficient feasibility argument for learned W2 MDL improvement.
- **Comparable external scoring convention (required for `G5.3` and `G5.5`):**
  1. **Identical observed data & single external data coder:** Score all compared arms on the **exact same observed generator output stream** under one declared, arm-invariant external prequential coding convention (mapping each arm's reconstructed predictions onto the generator's canonical observed symbol support per channel—e.g., $\mathbb{Z}_{2^{k_{\text{lo}}}}$ on narrow channels and $\mathbb{Z}_{2^{k_{\text{hi}}}}$ on wide channels for mixed-width W2 tasks, or reconstructed $\mathbb{Z}_{2^k}$ words for W1—with an identical external residual/KT code).
  2. **Explicit structural charging:** Charge **every** learned or declared structural choice in $L_{\text{struct}}$: palette definitions, primitive opcodes, register initializations, wiring, **per-node/port width assignments**, and **`TRUNC`/`EXT` conversion nodes and their parameters**.
  3. **Decomposed reporting:** Always emit and audit three distinct quantities per arm alongside per-arm conservation:
     - $L_{\text{struct}}$ — structural code length (including width tags and `TRUNC`/`EXT` overhead),
     - $L_{\text{data}}^{\text{ext}}$ — comparable external prequential data-code length on the identical observed stream, and
     - $L_{\text{total}}^{\text{ext}} = L_{\text{struct}} + L_{\text{data}}^{\text{ext}}$.
  4. **Feasibility discipline for W2 (`G5.5`):** W2 wins on mixed-width tasks iff reducing register/primitive/alphabet complexity on narrow sub-circuits saves more in $L_{\text{struct}}$ and/or faster-converging $L_{\text{data}}^{\text{ext}}$ than the explicit description cost of width tags and `TRUNC`/`EXT` conversions—measured empirically on `4_100..=4_199` in Phase 4b before locking Phase 5 margins.

---

## 4. Pre-Registered Gates, Statistical Decision Policy & Option D Tails

### 4.1 Gate Thresholds & Feasibility Matrix

Stratify `Clean` ($q = 0$, `GateRegime::Clean`) and `Noisy` ($q > 0$, `GateRegime::Noisy`) strictly; never pool across regimes, widths, or families to mask a `0%` cell. Exact superiority/non-inferiority margins, `P_target` rates, Option D bounds, and exact power calculations for `G5.3`–`G5.5` are **locked in Phase 5 (`DR #67`)** from `4_000..=4_199` Rule-9 baselines.

| Gate ID | Stratum | Definition (metric, generator, width `k`, noise, baseline) | Decision Criteria (locked Phase 5 for `G5.3`–`G5.5`) | Feasibility Argument (Rule 9) |
| :--- | :---: | :--- | :--- | :--- |
| **`G5.1` Accounting, Typing, Compute & Sensitivity** | `Clean` & `Noisy` (W1 + W2) | Hard invariants: `excluded_cases == 0` (`sprout_blocked_max_nodes == 0`), `max_tick_diff == 0`, per-arm $\lvert \Delta E + \Delta L_{\text{null}}^{\text{epistemic}} \rvert \le 10^{-11}$, `raw_C <= max(raw_A, raw_B)` (`transfer_excess_over_max_ab == 0`), `0` W2 width-typing errors, `common_stream_digest_identical`, deterministic $k = 8$ sensitivity conservation. | `Clean`: **`1.0`** (`exact_mode`); `Noisy`: hard invariants **`1.0`**, hindsight parity **`0.98`** (`DR #55`) | Exact Charter §3.4 identity, `M4b`/`M4c` `100%` holdout precedent (`DR #57`, `DR #63`), Phase 1/4a unit proofs. |
| **`G5.2` Ring-Fragment `TRUNC` Soundness & `EQZ`/`EXT` Rejection** | `Clean` & `Noisy` + adversarial suites | Ring-fragment axioms (`{ADD, SUB, MUL, DELAY, SPLIT}`) lifted $k' \in \{4, 8\} \to k \in \{1, 2, 4\}$ ($k < k'$) with `init & dst.mask()` pass fresh `check_equivalence_certificate` at $k$ (`0` re-saturation steps, `0` atomic mismatches); **100% rejection** on `adv_trunc_1..adv_trunc_6` (`EQZ`, `EXT`, Level-2 transitive `EQZ`, unmasked `DELAY` init, width/cert tamper) and `adv_w2_1..adv_w2_4`. | `Clean` & `Noisy`: **`1.0`** (`exact_mode`, `0` soundness/cert/atomic errors) | Exact ring homomorphism $\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$ (Charter §2.4); `EQZ`/`EXT` syntactically decidable on expanded DAG. |
| **`G5.3a` W1 Native vs Bit-Sliced Speedup & MDL (`H9` Part 1a)** | `Clean` ($q=0$) & coupled `Noisy`; per `(family, k, q)` | Native $k \in \{2, 4, 8\}$ vs deterministically bit-sliced $k = 1$ on **identical** noisy/clean word streams (`T1`/`T2` affine/coupled, `T3b` counters $\bmod 2^j$ & $\bmod n$, `T3a`/`T4` ring CA/LFSR) + equal-compute baselines (`RandomSearch`, `CGP`, `CrossChannelCtw`, `ReedsSloane`, `Rnn`). Reports sample efficiency (`t_lock`, lock rate), compute efficiency (`substrate_ticks`, `bit_ops`), external `L_struct`/`L_data`/`L_total`, KT non-inferiority, and $(q, \varepsilon_{\text{sym}}, H_{\text{ch}}, H_{\text{react,port}})$. | **Locked Phase 5 (`DR #67`)**: existing `StratifiedGateAudit` + §4.2 `PairedEffectTest` (superiority on `t_lock` / external MDL, non-inferiority on KT) + machine-enforced Option D bounds. | Measured Phase 2 (`4_000..=4_099`) post-`UMQ-2` with before/after diagnostic comparison; bit-sliced $k = 1$ requires $O(k)$ carry chains vs $O(1)$ native ring ops. |
| **`G5.3b` Same-Width Graded-Residual Ablation (`H9` Part 1b)** | `Clean` & coupled `Noisy`; representative $k \in \{4, 8\}$ | **Same** width-$k$ substrate, primitive vocabulary, candidate generator, and compute accounting: `(graded residual)` vs `(binary match/mismatch residual)` on identical streams across representative `T1`/`T2` and `T3a`/`T3b` tasks. Isolates graded-residual guidance from native primitive expressiveness. | **Locked Phase 5 (`DR #67`)**: §4.2 `PairedEffectTest` (superiority or honest null/inconclusive characterization per Rule 11) + machine-enforced Option D bounds. | Measured Phase 2 (`4_000..=4_099`) on identical streams; tests whether non-binary residual information accelerates search beyond native primitives alone. |
| **`G5.4` Cross-Width `TRUNC` Transfer (`H9` Part 2)** | `Clean` & coupled `Noisy`; `SourceAccountingAudit` | Ring-fragment axioms from $k' \in \{4, 8\}$ lifted via `TRUNC` to $k \in \{1, 2, 4\}$ shorten `t_lock` vs equal-compute scratch (`Arm A`) and unrelated lifted-palette (`Arm B`) controls under `1:1` expanded Level-0 parity (`raw_C <= max(raw_A, raw_B)`), with unused-macro retirement. | **Locked Phase 5 (`DR #67`)**: `StratifiedGateAudit` + `SourceAccountingAudit` + source-clustered §4.2 `PairedEffectTest` (`C vs A`, `C vs B`, KT non-inferiority). | Measured Phases 3/4b (`4_100..=4_199`) + `M4c` `G4C.3` `100%` Clean precedent (`DR #63`). |
| **`G5.5` W2 Heterogeneous External MDL & Conservation** | `Clean` & coupled `Noisy` | Mixed-width generators ($k_{\text{lo}} \in \{1, 2\} + k_{\text{hi}} \in \{4, 8\}$): heterogeneous `TRUNC`/`EXT` vs homogeneous $k_{\text{hi}}$-only at equal compute on **identical observed streams**; verifies `0` typing/proof errors, per-arm conservation, KT non-inferiority, and lower comparable external $L_{\text{total}}^{\text{ext}}$ (reporting $L_{\text{struct}}$ and $L_{\text{data}}^{\text{ext}}$ separately). | **Locked Phase 5 (`DR #67`)**: `StratifiedGateAudit` + §4.2 `PairedEffectTest` (superiority on $L_{\text{total}}^{\text{ext}}$, non-inferiority on KT) + machine-enforced Option D bounds. | Measured Phase 4b (`4_100..=4_199`) under §3.3 comparable external coding with width-tag & `TRUNC`/`EXT` costs charged explicitly. |

### 4.2 Statistical Decision Policy (Preserving Existing Audits + Paired Superiority / Non-Inferiority)

1. **Preserve required Charter §2.8 audits:** Retain `StratifiedGateAudit` (separate `Clean`/`Noisy` strata, pooled 99% Clopper–Pearson lower bound, 1% bank homogeneity, per-task FWER lower-tail check, `Clean` per-seed conjunction) and `SourceAccountingAudit` across `verify-m5`.
2. **Why the existing per-task binomial check is NOT a superiority test:** In [`src/stats.rs`](../src/stats.rs) (`593–599`), a non-exact task passes `passes_fwer_binomial` whenever
   $$P(X \le x \mid n, P_{\text{target}}) \ge \frac{0.01}{M_{\text{stratum}}}.$$
   That tests whether the observed count is *not catastrophically below* $P_{\text{target}}$, not whether the arm achieves or exceeds $P_{\text{target}}$ (e.g., at $n = 100, P_{\text{target}} = 0.5, M = 20$, observing $x = 40$ gives $p = 0.02844 \ge 0.0005$ and passes). Pooled Clopper–Pearson checks remain active, but establishing an `H9` comparative effect requires an explicit paired superiority / non-inferiority test.
3. **Paired superiority & non-inferiority decision test (`PairedEffectTest` in `src/stats.rs`):** Every comparative claim in `G5.3a`, `G5.3b`, `G5.4`, and `G5.5` is additionally evaluated by a deterministic paired decision test with four mandatory components:
   - **Effect & null hypothesis:**
     - **Superiority (`t_lock` reduction or external MDL saving $\Delta L^{\text{ext}} = L_{\text{ctrl}}^{\text{ext}} - L_{\text{treat}}^{\text{ext}}$):** For each independent paired unit $i \in \{1, \dots, N_{\text{unit}}\}$, classify outcome against pre-registered superiority margin $\delta_0 \ge 0$ (`Win`, `Tie`, `Loss`). Test the sharp null $H_0: p_{\text{win}} \le 0.5$ (conservative sign test counting ties in the denominator, i.e., exact upper-tail binomial $P(\mathrm{Bin}(N_{\text{unit}}, 0.5) \ge W) \le \alpha_{\text{adj}}$, paired with exact paired Hodges–Lehmann / Wilcoxon lower confidence bound $> \delta_0$ on continuous finite pairs).
     - **Non-inferiority (KT regret $\Delta R_{\text{KT}} = R_{\text{treat}} - R_{\text{ctrl}} \le \delta_{\text{NI}}$):** Test $H_0: \text{true failure rate } \Pr(\Delta R_{\text{KT}} > \delta_{\text{NI}}) \ge \pi_{\max}$ via exact one-sided binomial / Clopper–Pearson upper bound at $\alpha_{\text{adj}}$, plus machine-enforced empirical `p95` and `max` regret bounds.
   - **Task & source clustering and multiplicity:**
     - The unit of independent replication is the **seed** ($N = 100$) for `G5.3a`, `G5.3b`, and `G5.5`, and the **independent source-axiom cluster** ($N_s$ via `SourceAccountingAudit`, aggregating target outcomes per source seed first) for `G5.4` so shared source axioms never inflate $N$.
     - Apply **Holm–Bonferroni** FWER control at $\alpha_{\text{FWER}} = 0.01$ across all primary `PairedEffectTest` hypotheses within each regime stratum (`Clean` and `Noisy` separately).
   - **Explicit treatment of ties and failed locks:**
     - Ordered pair rule for `t_lock` superiority: `(treat locked, ctrl never-locked) -> Win`; `(treat never-locked, ctrl locked) -> Loss`; `(both never-locked) -> Tie`; `(both locked)` $\to$ `Win` iff $t_{\text{ctrl}} - t_{\text{treat}} > \delta_0$, `Loss` iff $t_{\text{treat}} - t_{\text{ctrl}} > \delta_0$, else `Tie`.
     - **Ties are never discarded** from the superiority denominator $N_{\text{unit}}$ (conservative against claiming superiority when many pairs tie or fail to lock). Lock-rate difference $\Delta \hat{p}_{\text{lock}}$ and exact binomial CI are always reported alongside.
   - **Machine-enforced effect bounds:** In `verify-m5` and `docs/retained_baselines.json`, locked superiority decisions, non-inferiority decisions, and Option D tail bounds are **machine-enforced pass/fail predicates**—never mere finite-telemetry logging.
4. **Exact Phase 5 power calculation & honest inconclusive outcomes:** Do **not** assume a blanket `> 99.9% power at N = 100`. In Phase 5 (`DR #67`), compute and record the **exact achieved power** for each `PairedEffectTest` given the actual test statistic, Holm–Bonferroni $\alpha_{\text{adj}}$, independent cluster count ($N$ or $N_s$), and Rule-9 exploratory effect size from `4_000..=4_199`. If an effect (for example, `G5.3b` graded-vs-binary residual on a specific family or high-noise cell) is small enough that $N = 100$ has low power, record an **inconclusive / underpowered** disposition honestly with its exact confidence interval rather than shrinking the scientific claim or inflating targets to manufacture `> 99.9%` power.

### 4.3 Option D Per-Task Tail Metrics (`tail_metrics`) & Enforced Bounds

All tails emit finite values via `update_max_finite` / `update_min_finite` ([`src/stats.rs`](../src/stats.rs), zero `NaN`/`Infinity`/`null`). Numerical ceilings/floors for `G5.3`–`G5.5` are locked and **machine-enforced** in Phase 5 (`DR #67`):

| Gate / Task Label | Tail Metric Keys | Enforced Bound / Diagnostic Expectation |
| :--- | :--- | :--- |
| **`G5.1:<task>`** | `sprout_blocked_max_nodes`, `g51_max_tick_diff`, `g51_max_conservation_err`, `g51_raw_ratio_c_max`, `g51_raw_ratio_c_p95`, `g51_excess_over_max_ab_max`, `g51_max_width_type_violations`, `g51_k8_sensitivity_max_drift`, `g51_stream_digest_mismatches` | `0` guardrails, `0` tick diff, `<= 1e-11` conservation err, `0` excess over `max(A, B)`, `0` typing violations, `0` stream-digest mismatches, `p95 <= 1.0`. |
| **`G5.2:<task>`** | `g52_max_cert_failures`, `g52_max_atomic_mismatches`, `g52_max_resat_steps`, `g52_eqz_ext_rejections_missed`, `g52_lifted_axioms_verified` | `0` cert/atomic/resat/missed-rejection errors (`100%` adversarial rejection). |
| **`G5.3a:<family>:<k>:<regime>`** | `g53a_lock_rate_native`, `g53a_lock_rate_k1_sliced`, `g53a_wins_ties_losses_rate`, `g53a_speedup_frames_hl_lcb`, `g53a_bitops_ratio_median`, `g53a_delta_l_struct_median`, `g53a_delta_l_data_ext_median`, `g53a_delta_l_total_ext_hl_lcb`, `g53a_regret_vs_oracle_p95`, `g53a_h_ch_bits`, `g53a_h_react_port_bits` | Machine-enforced paired superiority (`t_lock` / external MDL) & KT non-inferiority bounds locked Phase 5; sample vs compute efficiency and `L_struct` vs `L_data` reported separately. |
| **`G5.3b:<family>:<k>:<regime>`** | `g53b_lock_rate_graded`, `g53b_lock_rate_binary_res`, `g53b_wins_ties_losses_rate`, `g53b_speedup_frames_hl_lcb`, `g53b_delta_l_total_ext_median`, `g53b_regret_diff_p95`, `g53b_paired_p_value` | Machine-enforced paired test bound (or pre-registered characterization/inconclusive zone) locked Phase 5 from Phase 2 same-width ablation. |
| **`G5.4:<task>`** | `g54_source_ring_promoted_episodes`, `g54_trunc_lifted_calls_episodes`, `g54_beat_ab_clusters`, `g54_speedup_ac_hl_lcb`, `g54_speedup_bc_hl_lcb`, `g54_regret_ca_p95`, `g54_unrelated_retired_episodes` | Source-clustered `PairedEffectTest` superiority (`C vs A`, `C vs B`) + `SourceAccountingAudit` + KT non-inferiority locked Phase 5. |
| **`G5.5:<task>`** | `g55_delta_l_struct_het_vs_hom_median`, `g55_delta_l_data_ext_het_vs_hom_median`, `g55_delta_l_total_ext_hl_lcb`, `g55_kt_regret_het_vs_hom_p95`, `g55_kt_regret_het_vs_hom_max`, `g55_width_tag_and_conv_bits_max`, `g55_trunc_ext_nodes_max` | Machine-enforced positive external MDL saving (`L_total_hom - L_total_het > delta_0`), decomposed into `L_struct` and `L_data_ext`, plus `<= 1e-9` Clean KT regret (Noisy locked Phase 5). |

---

## 5. Kill & Revisit Criteria

> [!IMPORTANT]
> Per [Charter §7](foundational_research_charter_v3.md#7-milestones) and Rule 11, M5 is a characterisation study: negative, boundary, or inconclusive outcomes are valid findings. Record triggers in [`blocker_report.md`](templates/blocker_report.md) and escalate to Chief Scientist—never weaken tasks, subsidize one arm, lower soundness checks, pick easy targets to fake power, or tune magic numbers.

1. **No native or graded-residual speedup (`H9` Part 1 revisit):**
   - If native $k \in \{2, 4, 8\}$ fails to beat bit-sliced $k = 1$ on `Clean` targets post-`UMQ-2` (`G5.3a`), stop before Phase 5, diagnose motif algebra vs search breadth at larger $2^k$, and escalate (`DR #`).
   - If `G5.3a` succeeds via native primitives while `G5.3b` shows no graded-residual gain over binary residuals at the same width, report that distinction honestly (primitive expressiveness vs graded-residual guidance) rather than claiming graded residuals caused the speedup.
2. **`k = 1` Noisy boundary (`DR #64` Rule 11):** Compare before-and-after $q_c(k)$ on fresh `4_000..=4_099` streams. If $0 < q < 0.0251$ still collapses `k = 1` post-`UMQ-2`, report the measured critical boundary $q_c(k)$ honestly as an `H9` binary-vs-graded finding.
3. **W2 external-MDL non-advantage (`G5.5` revisit):** If charging width tags and `TRUNC`/`EXT` overhead under the §3.3 comparable external coder eliminates W2 savings over homogeneous $k_{\text{hi}}$-only circuits, report the exact `L_struct` vs `L_data_ext` decomposition honestly and escalate before Phase 5.
4. **Soundness/conservation hard stop:** Any `TRUNC` lift accepted over `EQZ`/`EXT`, cert failure, atomic mismatch, W2 typing violation, stream-digest mismatch, conservation drift `> 1e-11`, or `SproutBlockedMaxNodes > 0` blocks acceptance.
5. **`k = 8` tractability or `W2` split trigger:** If $k = 8$ sampled sensitivity fails conservation/variance or `t_20 > 30 min`, or W2 scope threatens single-milestone risk, escalate to Chief Scientist for algebraic exact sensitivity or an `M5a` (W1 + `TRUNC`) / `M5b` (W2) split.

---

## 6. User Sign-Off & Attainment Record

- **Pre-registration sign-off:** `Approved by User / PI on 2026-12-06 (amended plan + companion execution plan)`
- **Phase 0a/0b cleanup, global M5 seed guards, `UMQ-1` & `DR #65` commits:** `<To be filled>`
- **Phase 1 `UMQ-2`/`UMQ-3` Derived Scaling Law (`DR #66`) & Phase 2–4 census (`4_000..=4_199`, incl. before/after & `G5.3b` ablation):** `<To be filled>`
- **Phase 5 pre-registration lock (`DR #67`, `G5.1`–`G5.5`, exact power table, `60_300..=60_399` opened strictly for `verify-m5 --holdout`):** `<To be filled>`
- **Retained-baseline gate (`python3 scripts/check_retained_baselines.py --require-clean`):** `<To be filled>`
- **Dev (`4_200..=4_399`) & 100-seed confirmation (`20_700..=20_799`) summary + immediate confirmation seal commit:** `<To be filled>`
- **100-seed single-shot holdout (`60_300..=60_399`) outcome + immediate holdout seal commit:** `<To be filled>`
- **Binding dispositions ([Execution Plan §2.1](milestone_5_execution.md#21-binding-dispositions-rule-5-dr-58-required-before-s4)) complete:** `<Chief Scientist DR # / commit hash>`
- **Consumed seed closure commits (`allow_with_flag: false` for `3_400..=3_519`, `20_700..=20_799`, `60_300..=60_399`):** `<To be filled>`
- **Source digest (`source_tree_fnv1a128`):** `<To be filled>`
- **Independent review status:** `Open`
