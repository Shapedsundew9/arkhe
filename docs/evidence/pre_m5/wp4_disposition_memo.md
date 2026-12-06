# Pre-M5 WP4 Disposition Memo: Chief Scientist Mechanism Adjudication & M5/H9 Handoff

**Date:** 2026-12-06
**Author / Authority:** Level-2 Chief Scientist (`DR #64`)
**Base Commit:** `1e8bc07` (`wp2` verified at `87c5d54`; `wp3` verified at `1e8bc07`)
**Status:** Exploratory synthesis, Rule-5 binding adjudication (`DR #64`), and M5/H9 pre-registration specification — **not** an M5 confirmatory gate lock or `S3` holdout authorization
**Plan & Inputs:** [`docs/pre_m5_noisy_robustness_plan.md`](../../pre_m5_noisy_robustness_plan.md), [`wp2_budget_summary.md`](wp2_budget_summary.md), [`wp3_noise_summary.md`](wp3_noise_summary.md), [`phase5_holdout_attainment.md`](../m4c/phase5_holdout_attainment.md), [`decision_records.md`](../../decision_records.md) (`DR #63`–`#64`), [`milestone_invariants.md`](../../milestone_invariants.md)

## 0. Governance & Epistemic Boundary

1. **Closed-bank isolation preserved:** M4c's consumed confirmation (`20_600..=20_699`) and single-shot holdout (`60_200..=60_299`) banks, together with all closed M1–M4b banks, remain permanently sealed (`allow_with_flag: false` in `src/stats.rs`) and were never accessed during WP0–WP4. M4c `S4` closeout and `H8` attainment under [`DR #63`](../../decision_records.md) stand final and unmodified.
2. **Exploratory non-gating status (Rule 8):** All runs on the centrally guarded `Budget` (`3_400..=3_499`, `N = 100`) and `Noise` (`3_500..=3_519`, `N = 20`) diagnostic reservations under frozen manifest `PRE_M5_WP0B_DIAGNOSTIC_V1` (`fnv1a128 = 6e0b896cd4116c5fb243d7463788944d`) are exploratory characterizations. Neither reservation is a confirmation or holdout bank, and no empirical rate from WP2 or WP3 may be adopted as a confirmatory gate threshold or tuned toward in M5.
3. **Facts vs. hypotheses:** Every section below separates **Measured Facts** (deterministic telemetry, exact paired counts, Clopper–Pearson intervals, McNemar $p$-values, and verified source-code lines) from **Mechanistic Hypotheses** (structural explanations requiring mathematical derivation or falsifiable M5 Phase-0/W1 experiments before locking any law or gate).
4. **No Rust or parameter-inventory mutation in WP4:** Charter §§2–3, [`parameter_inventory.md`](../../parameter_inventory.md), and `src/` are unchanged in this closeout commit.

---

## 1. Consolidated Provenance & Invariant Ledger

| Work Package | Commit / Artifact | Design & Scope | Universal Invariants & Audit Status |
| :--- | :--- | :--- | :--- |
| **WP0a / WP0b** | `0196567`, `f988a34`, `7fd9b63`, `b2e55b7`, `8d7ddfa`, `c580c999`, `6b01e01`, `836e09f` | Disjoint `3_400..=3_499` & `3_500..=3_519` guards; `TickBudget` no-op proof (`m4c_unbounded_tick_budget`); paired target-envelope core; noise-keyed `SourceCacheKey`; per-port driver metadata; `PRE_M5_WP0B_DIAGNOSTIC_V1` | `cargo test --locked` (`379 passed, 2 ignored`), `golden_traces` bit-identical; `0` closed seeds executed |
| **WP1a / WP1b** | `6ea0689`, `a5f1412`, `4b867ef`, `2d68199`, `b69d070` | Stage-attributed source/target/per-port telemetry & forward `SourceAccountingAudit` | Retained M4c gate outputs unchanged (`source_accounting_does_not_change_retained_gate_outputs`); `golden_traces` bit-identical |
| **WP2 (Budget)** | Run on clean `ffdda37` (`258.54 s`); summary at `87c5d54` ([`wp2_budget_summary.md`](wp2_budget_summary.md)); `/tmp/pre_m5_budget_ffdda37.json` (`736dca1f…`) | `8` Noisy related cells × `100` seeds (`3_400..=3_499`), Arms `A/B/C`, target caps `F1` (`B₁ = a, C₁ = max(a,b)`) vs `F2` (`B₂ = 2a, C₂ = 2max(a,b)`) | `F1 == baseline` (`800/800`); `sprout_blocked_max_nodes = 0`, `cap_mismatch = 0`, `cap_overrun = 0`, `case_errors = 0`; `G4C.1`/`G4C.2` invariants clean (`max_conservation_err <= 2.956e-14`); `audit = Failed`, `stop = false`, `analysis_allowed = true` |
| **WP3 (Noise)** | Released & run on clean `531e06d` (`114.68 s`); summary at `1e8bc07` ([`wp3_noise_summary.md`](wp3_noise_summary.md)); `/tmp/pre_m5_noise_531e06d.json` (`eafcbb43…`) | `8` Noisy related cells × `20` seeds (`3_500..=3_519`), Arms `A/B/C`, matched per-bit $q \in \{0, 0.0251, 0.0267, 0.0333, 0.05\}$ via $\varepsilon_{\text{sym}} = q(2^k-1)/2^{k-1}$ | All `5` $q$ points (`800` cases, `600` unique source runs): `sprout_blocked_max_nodes = 0`, `case_errors = 0`, `max_tick_diff = 0`, `max_conservation_err <= 2.001e-14`; `audit = Failed`, `stop = false`, `analysis_allowed = true` |

---

## 2. Answers to the Four §1 Questions

### 2.1 Question 1 — Target Envelope Doubling (`F1 → F2`), Stage Attribution, and Extra Work

> *Does doubling the frozen target eval envelopes change paired outcomes or the `G4C.3`/`G4C.4` diagnostic verdict for the affected Noisy cells? Which arm and pipeline stage changes, and how much extra work is used?*

#### Measured Facts (`3_400..=3_499`, `N = 100` paired seeds)

1. **Zero diagnostic verdict flips and zero statistically significant McNemar shifts:**
   - **Registered `k = 2` `G4C.3` (`M = 4`, $\alpha = 0.0025$):** `RhythmRecombination` `8/100 → 8/100` ($p = 1.0$), `SharedTapLfsr` `98/100 → 100/100` ($n_{01} = 2, p = 0.50$), `SpatialCA` `20/100 → 20/100` ($p = 1.0$), `Level2Composite` `35/100 → 39/100` ($n_{01} = 4, \Delta = +0.040\ [+0.0013, +0.0791], p = 0.125$). Pooled `k = 2` `G4C.3` moved `161/400` (`CP99 = 0.3454`) → `167/400` (`CP99 = 0.3600`), remaining diagnostic **PASS** (`>= 0.25`) at both factors.
   - **Characterization `k = 1` `G4C.3` (`4` cells):** `0/100 → 0/100` ($p = 1.0$) on every family (`0/100 → 0/100` `G4C.4` on `Level2Composite:k1:noisy`).
   - **Registered `k = 2` `G4C.4` (`Level2Composite:k2:noisy`, $M = 1, \alpha = 0.01$):** moved `35/100` (`CP99 = 0.2420`) → `28/100` (`CP99 = 0.1812`), with `(n11, n10, n01, n00) = (24, 11, 4, 61)`, $\Delta = -0.070\ [-0.1443, +0.0048]$, exact two-sided McNemar $p = 0.1185$ — remaining diagnostic **PASS** (`P_target = 0.10`) with net `-7` regressions.
   - **`G4C.5`:** `100/100 → 100/100` on `7/8` cells and `97/100 → 100/100` ($n_{01} = 3, p = 0.25$; `regret_ca_p95 = 0.00000 <= 0.05` at both factors) on `Level2Composite:k2:noisy`.
2. **Arm and pipeline-stage attribution of all changes:**
   - **Arm A:** frozen reference (`0` budget exhaustions).
   - **Arm B:** `sprout_budget_exhausted` dropped `151 → 12` (`k = 1`) and `1,154 → 0` (`k = 2`), producing **zero** lock changes (`0/100` on `7/8` cells; `6/100 → 6/100`, $n_{10} = n_{01} = 0$, on `SpatialCA:k2:noisy`).
   - **Arm C `F0` (empty palette) & `F2` (macro attempted, `0` accepted wake macro calls):** unchanged (`0` conversions to `PASS`). Specifically, across `RhythmRecombination:k2` (`71` `F2` seeds), `SpatialCA:k2` (`20` `F2` seeds), and `Level2Composite:k2` (`42` `F2` seeds), target `sprout_budget_exhausted` fell from `163 / 38 / 99` at `F1` to **`0 / 0 / 0`** at `F2`, yet **`0` of `133` `F2` cases** bound a macro or locked.
   - **Arm C `F3` (`Bound/Unlock` — post-binding lock completion):** accounted for **all `6` `G4C.3` `0 → 1` flips** (`SharedTapLfsr:k2` seeds `3411, 3486` with wake calls `2 → 3`, `t_lock = 513, 641`; `Level2Composite:k2` seeds `3404, 3425, 3429, 3474` with calls `4 → 6..7`, locking their remaining unlocked port `3` or `5` at `t_lock = 194..513` and flipping `G4C.4` `0 → 1`). By contrast, `RhythmRecombination:k2`'s `20` `F3` seeds had `0` flips (`274 → 2` Arm-C budget exhaustions).
   - **Arm C sleep consolidation (`consolidation_ops.rs` latch regression):** all **`11` `G4C.4` `1 → 0` regressions** on `Level2Composite:k2:noisy` (`3411, 3412, 3419, 3423, 3442, 3443, 3445, 3447, 3472, 3481, 3482`) passed `G4C.3` and locked ports `3, 4, 5` at **identical `t_lock` (`64–192`)** under both `F1` and `F2`. Under `F1`, all `11` hit `consolidation_budget_exhausted = 3` (`721,258–734,722` consolidation evals) and later committed a Level-2 axiom (`+2.31` bits); under `F2`, all `11` had `consolidation_budget_exhausted = 0` and stopped at `527` consolidation evals because [`src/structural/learner/consolidation_ops.rs`](../../../src/structural/learner/consolidation_ops.rs) (lines `99–108` and `382–391`) latched `last_completed_consolidation_key = (structure_epoch, comp_count, active_palette_len, promotions_committed, comp_elig_sig)` after an early zero-commit pass that did not exhaust its budget, suppressing later sleep consolidation despite evolving fact buffers / Level-2 call eligibility.
3. **Extra work consumed (`F2` vs `F1`):**
   - Relaxing `B/C` caps to `2×` broke equal-compute containment as expected (`zero_subsidy_contained`: `800/800 → 532/800`; `hindsight_wake_parity_ok`: `800/800 → 380/800`).
   - At `k = 1`, extra work was minimal (`Mean B/A = 1.000–1.027`, `Mean C/A = 0.999–1.010`; `0–4` Arm-C cases/cell `> max(A,B)`).
   - At `k = 2`, Arm B used `1.028×–1.125×` `raw_A₁` (`96–99/100` cases `> max(A₁,B₁)`). Arm C consumed little extra work where candidates were pruned (`SpatialCA:k2` `Mean C/A = 1.024×`, `34/100` cases; `RhythmRecombination:k2` `1.125×`, `93/100` cases), substantial extra work on `Level2Composite:k2` (`16.79M → 24.63M`, `Mean C/A = 1.465×`, `100/100` cases, max excess `20.72M`), and nearly the full `2×` cap on already-solved `SharedTapLfsr:k2` (`6.92M → 14.07M`, `Mean C/A = 1.970×`, `100/100` cases) via post-lock Stage-2/3 evaluations.

#### Mechanistic Conclusion vs. Hypothesis

- **Established conclusion:** Target equal-compute eval/episode caps (`eval_cap_exhausted` / `episode_envelope_exhausted`) are **not** the primary cause of M4c's Noisy transfer failures (`0` `F0` and `0` `F2` rescues across `800` cases), and granting Arm C a `> 1×` compute subsidy wastes `1.47×–1.97×` compute on solved/partially solved families while violating `G4B.1`/`G4C.1` causal equal-compute parity.
- **Hypothesis (for the `6/400` `F3` tail):** When a multi-port or multi-call target (`SharedTapLfsr:k2`, `Level2Composite:k2`) binds valid macros late in the horizon, fixed `8,000`-tick / `W_diag = 64` sample budgets leave borderline residual ports short of lock confirmation; scaling the **shared** episode/diagnostic horizon equally across Arms `A, B, C` should resolve `F3` tail truncation without breaking `raw_C <= max(raw_A, raw_B)`.

---

### 2.2 Question 2 — Funnel Stage & Failure-Mode Concentration

> *Are failures concentrated in source promotion, target macro binding, post-binding lock, or noise-sensitive acceptance/refutation?*

#### Measured Facts

Failures do **not** stem from a single uniform stage; they partition deterministically by `(width, family)` across three stages, all governed by **noise-sensitive acceptance/refutation and grounding predicates** rather than compute exhaustion:

| Cell(s) | Primary Bottleneck Stage | Secondary Stage | Key Measured Evidence (`WP2` `N=100` at $\varepsilon_{\text{sym}}=0.05$; `WP3` `N=20` across $q$) |
| :--- | :--- | :--- | :--- |
| **All four `k = 1` Noisy cells** | **Upstream source promotion (`F0`)** | Target rejection (`F2`) & lock (`F3`) on rare promoted seeds | WP2: `393/400` empty initial palettes (`rhythm_kernel` `5/100`, `shared_tap_lfsr` `1/100`, `spatial_ca_kernel` `0/100`, `modular_eqz_delay` `0/100`; `30.5k–43.0k` source `candidate_undecidable`). WP3 (`q >= 0.0251`): `src_prom` drops from `20/20` (`q=0`) to `0–5/20`; only `4` `Rhythm:k1` episodes bind a macro and `0/4` pass post-binding lock. |
| **`SpatialCA:k2` & `Level2Composite:k2`** | **Upstream shared-source Gate-1 promotion (`F0`: `spatial_ca_kernel:k2`)** | Target `F2` rejection (`SpatialCA`) or `F3` single-port unlock (`Level2`) | WP2: `spatial_ca_kernel:k2` promotes `40/100` (`332` Gate-1 loopback/groundedness rejections, `0` Gate-2/3/4 rejections, `0` source budget exhaustions) vs `100/100` on `shared_tap_lfsr:k2`. `Level2Composite:k2` achieves `40/40` `two_family_composed` and `35/40` (`F1`) / `39/40` (`F2`) `G4C.3` when `CA` promotes vs **`0/60`** when `CA` fails (`42` `F2` + `18` `LFSR`-only `F3`). WP3: `two_family_composed` is **`52/52` (`100%`)** on `CA=1, LF=1` vs **`0/48` (`0%`)** on `CA=0, LF=1`, and `SpatialCA:k2` locks on **`100%`** (`20/20` WP2; `45/45` WP3) of macro-bound seeds. |
| **`RhythmRecombination:k2`** | **Target macro candidate rejection (`F2`)** | Post-binding lock failure (`F3`) | WP2: `rhythm_kernel:k2` promotes `99/100` (`200` commits), yet `71/100` target seeds reject every macro attempt (`F2`: `100%` `after_observed_disagreement`, `86.9%` `prediction_error` [`45,365/52,233`], `8.7%` `mdl_not_improved`, `4.1%` `debt_amortization`, plus `2,350` Markov-blanket cone rejections) and `20/100` bind a macro but fail to lock (`F3`, `0` rescued at `F2`). WP3: `20/20` `src_prom` through $q = 0.0333$, but `calls >= 1` cliffs to `4, 3, 3, 3 / 20` and `G4C.3` to `1, 0, 1, 1 / 20`. |
| **`SharedTapLfsr:k2`** | **High-noise post-binding lock tail (`F3` at $q = 0.05$)** | None through $q = 0.0333$ | WP2 (`\varepsilon_{\text{sym}} = 0.05`, i.e. $q = 0.0333$): `98/100` `G4C.3` (`2` `F3` seeds rescued at `F2`). WP3: `20/20` `src_prom`, `20/20` macro binding, and `20/20` `G4C.3` through $q = 0.0333$, dipping to `16/20` (`4` `pbl = false`) only at $q = 0.05$ ($\varepsilon_{\text{sym}} = 0.075$). |

#### Mechanistic Hypotheses (Scoped for M5 Investigation)

- **Hypothesis `H-Mech-1` (Source Gate-1 & groundedness rejection under channel substitution noise):** On `spatial_ca_kernel` (`k = 1, 2`) and `k = 1` sources, exogenous substitution noise ($\varepsilon_{\text{sym}} > 0$) simultaneously narrows calibrated forecast grounding margins $\hat{q}_c - p_{\text{null},c}$ (`channel_is_grounded`, [`consolidation_ops.rs:1070–1099`](../../../src/structural/learner/consolidation_ops.rs)) and introduces nonzero empirical `segment_loopback_disagreements` on clean deterministic subgraphs during comparator-free sleep Gate-1 (`DR #60` Q2), rejecting true generator motifs despite zero compute exhaustion.
- **Hypothesis `H-Mech-2` (Target `F2` disagreement-driven macro pruning on `RhythmRecombination:k2`):** On stateful rhythm-recombination targets driven by $m = 2$ noisy channels, evaluating a transferred deterministic macro against corrupted boundary observations over fixed `W_diag = 64` / juvenile windows triggers `after_observed_disagreement` `prediction_error` and `mdl_not_improved` pruning whenever finite-window noise fluctuations exceed single-step gain margins, compounded by phase/state synchronization latency on stateful `DELAY` macro bodies.

---

### 2.3 Question 3 — Transition Shape Under Matched-Per-Bit Noise (`WP3`)

> *Does transfer decline sharply with noise, or degrade gradually, when noise is matched per bit across widths?*

#### Measured Facts (`3_500..=3_519`, `N = 20` seeds × `5` $q$ points)

1. **Verified channel identity:** Under `NoiseModel::IndependentSubstitution` ([`src/env/noise.rs`](../../../src/env/noise.rs), [`src/env/epsilon_machine.rs`](../../../src/env/epsilon_machine.rs), [`src/harness/pre_m5_diagnostics.rs`](../../../src/harness/pre_m5_diagnostics.rs)), uniform nonzero modulo-$2^k$ perturbation flips each bit with exact probability $q = \varepsilon_{\text{sym}} \cdot 2^{k-1}/(2^k - 1)$, so matching $q$ requires $\varepsilon_{\text{sym}}(q, 1) = q$ and $\varepsilon_{\text{sym}}(q, 2) = 1.5\,q$.
2. **`q = 0` clean baseline is `100%` (`20/20`) everywhere:** All `6` `(source_id, k)` groups promote `20/20`, all `8` target cells bind macros `20/20`, all `7` full-lock cells pass `G4C.3` `20/20`, `Level2Composite:k2` passes `G4C.4` `20/20`, and `Level2Composite:k1` passes scoped two-family/MDL transfer `20/20`.
3. **Transition shape is family- and width-specific — neither universally abrupt nor universally gradual, and non-monotone in $q$, $H_{\text{ch}}$, $H_{\text{react,port}}$, and normalized $H_{\text{react,port}} / k$:**
   - **Abrupt cliff below $q = 0.0251$ on all four `k = 1` families (`20/20 → 0/20` `G4C.3`):** Occurs at $H_{\text{ch}} = 0.1692$ bits and $H_{\text{react,port}} = 0.3718$ bits ($37.2\%$ of the `1`-bit port capacity), even though `k = 2` sustains robust transfer at $q = 0.0333$ under higher $\varepsilon_{\text{sym}} = 0.04995$, higher $H_{\text{ch}} = 0.3654$ bits, higher $H_{\text{react,port}} = 0.8065$ bits, and higher normalized $H_{\text{react,port}}/k = 40.3\%$ (`52.5%` at $q = 0.05$).
   - **Abrupt target-stage cliff below $q = 0.0251$ on `RhythmRecombination:k2` (`20/20 → 1, 0, 1, 1 / 20` `G4C.3`):** Source promotion stays on a `20/20` plateau through $q = 0.0333$ (`16/20` at $0.05$), while target macro binding drops sharply from `20/20` to `4, 3, 3, 3 / 20`.
   - **Gradual source-driven decline on `SpatialCA:k2` (`20 → 11 → 9 → 5 → 0 / 20`) and `Level2Composite:k2` (`20 → 12 → 9 → 7 → 0 / 20` `G4C.4`):** Tracks upstream `spatial_ca_kernel:k2` Gate-1 promotion (`20 → 14 → 10 → 8 → 0 / 20`) across $H_{\text{react,port}} \in [0.6621, 1.0505]$ bits, with `100%` post-binding lock on `SpatialCA:k2` and `92.3%` (`48/52`) `G4C.4` conversion inside the `CA=1, LF=1` cluster.
   - **High plateau with gentle tail attrition on `SharedTapLfsr:k2` (`20, 20, 20, 20, 16 / 20`):** Full `20/20` source promotion and `20/20` macro binding at every $q$, losing only `4/20` post-binding locks at $q = 0.05$ ($H_{\text{react,port}} = 1.0505$ bits).

#### Hypotheses, Falsifiable Follow-Ups, and Sample-Complexity Law to Derive

- **Sharp-boundary mechanism (`k = 1` all families & `RhythmRecombination:k2` target binding in $0 < q < 0.0251$):** Fixed diagnostic scaffolding (`W_diag = 64`, Miller–Madow bias $(|A|-1)/(2N \ln 2)$, fixed `mi_threshold_bits`, `min_match_gain`) and exact zero-disagreement segment checks exhibit a threshold cliff once expected noisy driver/output corruptions per window $W_{\text{diag}} \cdot [1 - (1 - \varepsilon_{\text{sym}})^{m+1}]$ reach $\mathcal{O}(1)$ ($\approx 4.7$ ticks at $k=1, q=0.0251, m=2$; $\approx 7.0$ ticks at $k=2, q=0.0251, m=2$) and collapse finite-window net code savings below fixed thresholds (compounded at $k=1$ by ungraded binary residuals $(y - \hat{y}) \bmod 2 \in \{0,1\}$).
  - **Falsifiable M5 follow-up:** Run a low-noise diagnostic sub-sweep ($q \in \{0, 0.002, 0.005, 0.01, 0.02\}$ on a fresh M5 exploratory seed range) before and after replacing fixed `W_diag = 64` / Miller–Madow / `mi_threshold_bits` / `min_match_gain` with the width-consistent prequential code-length test (`UMQ-2`, `UMQ-4`). If the cliff is an artifact of fixed-window/threshold scaffolding, $q_c(k=1)$ and `RhythmRecombination:k2` target binding will shift upward predictably with the prequential sample-complexity law; if `RhythmRecombination:k2` still cliffs while memoryless `SpatialCA:k2` does not, the cliff isolates stateful `DELAY`-macro phase-entrainment under noisy drivers (`UMQ-3`).
- **Gradual-degradation sample-complexity relationship to derive (`SpatialCA:k2`, `Level2Composite:k2`, `SharedTapLfsr:k2`):** Derive the minimum window/episode sample size $N^*(k, m, \varepsilon_{\text{sym}}, \delta)$ required to separate a true $m$-driver width-$k$ circuit from the port null model with family-wise error $\le \delta$ as an inverse function of the per-tick prequential KL divergence margin $\Delta \ell(k, m, \varepsilon_{\text{sym}}) = D_{\text{KL}}(P_{\text{true}}(\cdot \mid x_{1..m}) \,\|\, P_{\text{null}}) - \text{redundancy}(W, 2^k)$, accounting for driver fan-in $m$, alphabet size $2^k$, and substitution entropy $H_{\text{ch}}(\varepsilon_{\text{sym}}, k)$.

---

### 2.4 Question 4 — Evidence & Derivations Required Before Locking M5 Laws and H9

> *What evidence and theoretical derivation are needed before M5 can lock a Noisy allocation law and an H9 comparison that separates width from noise?*

1. **Derivation 1 — Width- and noise-consistent prequential diagnostic & shared equal-compute horizon law (no Arm-C subsidy):**
   - Replace fixed `W_diag = 64`, Miller–Madow plug-in bias, `mi_threshold_bits`, and `min_match_gain` ([`milestone_invariants.md`](../../milestone_invariants.md) M5 Horizon) with a single parameter-free prequential KT/Dirichlet code-length test over $\mathbb{Z}_{2^k}$ anchored to the global–local MDL identity $\Delta E(T) \equiv -\Delta L_{\text{null}}^{\text{epistemic}}(T)$.
   - Any derived scaling of diagnostic windows or episode horizons as a function of $(k, m, H_{\text{react,port}}, \Delta L_{\text{model}})$ must apply **identically to all paired arms (`A, B, C`)**, preserving strict `1:1` causal online equal-compute containment (`raw_C <= max(raw_A, raw_B)`, `G4B.1`/`G4C.1`).
2. **Derivation 2 — Noise-aware empirical corroboration preserving Charter §§0–1 fallibilist asymmetry:**
   - **Charter-Core guardrail:** Disagreement against an exact deterministic deduction (`S-A` sleep consistency, `EquivalenceCertificate`, ring-fragment `TRUNC` homomorphism) remains **strictly conclusive (`0` disagreements tolerated)**. Empirical noise rules must **never** excuse disagreements by an arbitrary error-rate threshold or weaken Popperian refutation by fiat.
   - Instead, on noisy wake channels, a deterministic circuit cone emitting $\hat{y}_t \in \mathbb{Z}_{2^k}$ is coupled to the learner's calibrated categorical error channel $Q(\cdot \mid \hat{y}_t)$ (`ForecastScorer`). Both wake macro acceptance (`F2`) and comparator-free source grounding/Gate-1 (`F0`) must be derived strictly as **exact prequential code-length dominance** ($\Delta L_{\text{epistemic}} < 0$ after full structural and palette description length $L(C) + L(\text{palette})$) against the port null model, paired with Charter §3.1.7 solvency/free-rider guards.
3. **Empirical evidence required before locking M5 confirmatory gates (Rule 9):**
   - Fix the Case-A `consolidation_ops.rs` latch defect (`UMQ-1`) and verify `golden_traces` / `check_retained_baselines.py --require-clean`.
   - Execute non-gating M5 Phase-W1 exploratory baselines on a fresh disjoint seed reservation across $k \in \{1, 2, 4, 8\}$ for both `Clean` ($q = 0$) and matched-per-bit `Noisy` strata, explicitly auditing $k = 8$ sampled sensitivity (`EXACT_SENSITIVITY_MAX_BITS = 4`, Charter §3.1) and per-family feasibility before pre-registering any M5 threshold or opening an M5 holdout bank.

---

## 3. Rule-5 Adjudication of `DR #63(b)` and WP2/WP3 Binding Triage (`DR #64`)

### 3.1 Chief Scientist Ruling on `DR #63(b)`

1. **`M4c` `S4` (`DR #63`) stands untouched:** No M4c gate, witness, or sealed bank is reopened or reinterpreted.
2. **`DR #63(b)` is RETAINED as an active M5 disposition-(b) obligation and REFINED in scope (`DR #64`):**
   - `DR #63(b)` provisionally assigned disposition **(b)** to `eval_cap_exhausted` / `episode_envelope_exhausted` on M4c's `k = 2` Noisy related cells because no paired relaxation had tested whether target compute caps were the primary Noisy limiter.
   - WP2 (`3_400..=3_499`) has now tested that hypothesis directly: doubling frozen target `B/C` caps produced **0** diagnostic gate flips, **0** statistically significant McNemar shifts ($p \ge 0.1185$), and **0** rescues in `F0` or `F2` (`133` `k = 2` `F2` cases stayed `0%` pass when `bex` dropped `163/38/99 → 0/0/0`), while rescuing `6` `F3` post-binding lock tail cases and violating `G4C.1` equal-compute containment (`532/800`).
   - Why not flip `DR #63(b)` to disposition **(a)**? Under [`docs/pre_m5_noisy_robustness_plan.md`](../../pre_m5_noisy_robustness_plan.md) §3 WP2, non-significant paired change on this non-literal envelope perturbation does not establish equivalence or justify blank disposition **(a)**, and `6` `F3` cases genuinely locked once given post-binding horizon headroom.
   - **Refined obligation (`DR #64`):** An Arm-B/C target-envelope multiplier (`> 1× raw_A`) is **rejected**. The M5 disposition-(b) obligation owed by **Chief Scientist + `structural-growth`** is re-scoped to deriving the **M5 Width- & Noise-Consistent Prequential Diagnostic & Shared Equal-Compute Horizon Scaling Law** across $k \in \{1, 2, 4, 8\}$ (scaling shared window/episode sample complexity identically across paired arms so `raw_C <= max(raw_A, raw_B)` holds strictly), paired with the scoped `F0`/`F2` noisy promotion/acceptance investigation (`UMQ-2`, `UMQ-3`).

### 3.2 Complete Triage of WP2 & WP3 `SourceAccountingAudit` Counters

| Counter | WP2 (`3_400..=3_499`) & WP3 (`3_500..=3_519`) Attribution | Ruling | Rationale & Action |
| :--- | :--- | :---: | :--- |
| `sprout_blocked_max_nodes` | `0` across all `1,400` unique source runs and `4,800` target arm-runs (`excluded_cases = 0`, `stop = false`). | **Clean** | Compute guardrail never bound. |
| `replay_budget_exhausted`, `ring_period_bound` | `0` across all WP2 and WP3 source and target runs. | **Clean** | Never bound. |
| `lag_horizon_bound` | `1` source observation (`rhythm_kernel:k1` in WP2 and at $q = 0.0333$ in WP3); `0` target bindings. | **(a)** | Isolated non-discriminating search bound (`DR #63` precedent). |
| `surgery_cap_exhausted` | `0` on sources; on targets confined to `SharedTapLfsr:k2` (`47` F1 / `47` F2 WP2; `20,30,6,2` WP3; `98–100%` `G4C.3`) + `1` F1 `Level2:k2`. | **(a)** | Equal-compute surgery sub-cap on passing family; unchanged at `F2` (`47 → 47`) while `G4C.3` hit `100/100`. |
| `candidate_list_truncated` | Binds on `100%` (`800/800`) of WP2 cases and all `5` WP3 $q$ points including `20/20`-passing $q = 0$ controls (`DR #32` `candidate_feature_cap = 6`). | **(a)** | Symmetrically shared search bound across all arms and regimes (`DR #59`, `DR #63`). |
| `reserve_clipped_count` *(+ observations `candidate_undecidable`, `lag_deepening_steps`)* | `reserve_clipped_count` binds across `q = 0` (`20/20` pass) and `q > 0` runs (`DR #61` downstream evaluation reserve). `candidate_undecidable` (`30k–43k` on `k=1` sources vs `2.8k–11.4k` on `k=2`) & `lag_deepening_steps` are non-cap observations. | **(a)** *(+ M5 input)* | `reserve_clipped_count` is a sound `G4C.1` solvency guard, not a pathology; elevated `k = 1` `candidate_undecidable` feeds `UMQ-2` prequential diagnostic replacement. |
| `consolidation_budget_exhausted` | `0` on all sources; on `Level2Composite:k2` targets, dropping `3 → 0` under `F2` triggered `11` `G4C.4` `1 → 0` regressions via [`consolidation_ops.rs:99–108, 382–391`](../../../src/structural/learner/consolidation_ops.rs). | **(a)** *(Case-A fix)* | Equal-compute consolidation cap is sound, but latching `last_completed_consolidation_key` without fact-buffer / Level-2 candidate state is a **Case-A learner bug** (`UMQ-1`, fix in M5 Phase 0/1). |
| `eval_cap_exhausted`, `episode_envelope_exhausted` (`k = 2` Noisy related) | `0` on sources; target relaxation (`F1 → F2`) yielded `0` `F0`/`F2` rescues, `0` significant McNemar shifts, and `6` `F3` post-binding lock rescues while breaking equal-compute containment. | **(b)** *(refined, `DR #64`)* | Rejects `> 1×` target-arm subsidy; re-scopes M5 obligation to shared equal-compute width/noise prequential diagnostic & horizon scaling (`UMQ-2`). |

---

## 4. `k = 1` Noisy Zero-Transfer Revisit Finding (Rule 11)

1. **Measured revisit finding:** In WP3, `k = 1` transferred **`20/20` (`100%`)** on all four families at $q = 0$ (`NoiseModel::None`), then collapsed abruptly to **`0/20` (`0%`) `G4C.3`** on all four families at the lowest nonzero per-bit flip rate $q = 0.0251$ ($\varepsilon_{\text{sym}} = 0.0251$, $H_{\text{ch}} = 0.1692$ bits, $H_{\text{react,port}} = 0.3718$ bits), remaining `0/20` through $q = 0.05$ (`0/100` in WP2 at both `F1` and `F2`).
2. **Why `DR #62`'s information-theoretic note is NOT a settled impossibility:** [`DR #62`](../../archive/decision_records_m4c.md#dr-62) noted $H_2(0.05) = 0.2864$ bits (`28.6%` binary entropy) when scoping `k = 1` Noisy out of `G4C.3`. WP3 refutes treating channel capacity exhaustion as a sufficient explanation:
   - At $q = 0.0251$, `k = 1` retains **`83.08%`** single-channel capacity ($1 - H_{\text{ch}}/k = 0.8308$) and **`62.82%`** uncorrupted per-port proxy margin ($1 - H_{\text{react,port}}/k = 0.6282$).
   - Meanwhile, `k = 2` at $q = 0.0333$ and $q = 0.05$ faces **both** higher absolute reactive entropy ($H_{\text{react,port}} = 0.8065$ and $1.0505$ bits vs $0.3718$ bits) **and** higher width-normalized fractional reactive entropy ($H_{\text{react,port}}/k = 40.33\%$ and $52.53\%$ vs $37.18\%$), yet `SharedTapLfsr:k2` achieves `20/20` and `16/20` `G4C.3` (and `SpatialCA:k2` / `Level2Composite:k2` achieve `5/20` and `7/20` at $q = 0.0333$).
3. **Scientific disposition for M5 (`H9`):** Record `k = 1` Noisy zero-transfer as an **active empirical mechanism-revisit finding**, not an information-theoretic impossibility. Two distinct, testable effects are entangled at $k = 1$ and must be separated in M5:
   - *(a) Genuine `H9` representation disadvantage of Boolean width $k = 1$:* modulo-2 residuals collapse error magnitude/sign into $\{0, 1\}$, erasing graded directional signal available at $k \ge 2$;
   - *(b) Scaffolding & Gate-1 sensitivity at $k = 1$:* fixed `W_diag = 64` / `mi_threshold_bits` / `min_match_gain` (`30k–43k` `candidate_undecidable`) and zero-disagreement Gate-1 loopback checks prematurely starve `k = 1` source promotion (`F0`).

---

## 5. Concrete M5 / H9 Pre-Registration Specification & Named Owners

### 5.1 Deconfounded Width × Noise Factorial Design ($k \in \{1, 2, 4, 8\}$)

The M5 milestone plan must never compare widths using only a shared $\varepsilon_{\text{sym}}$ (where $q = \varepsilon_{\text{sym}} \cdot 2^{k-1}/(2^k - 1)$ halves from $0.0500$ at $k = 1$ to $0.0251$ at $k = 8$ while $H_{\text{ch}}$ increases) and must never claim matched $q$ makes widths information-theoretically equivalent:

1. **`Clean` Stratum ($q = 0$, `NoiseModel::None`):** Primary unconfounded `H9` test comparing time-to-lock, sample efficiency, and MDL compression across uniform widths $k \in \{1, 2, 4, 8\}$ on width-consistent encodings of the **same** generator families (`Phase W1`), followed by heterogeneous-width circuits joined by `TRUNC`/`EXT` (`Phase W2`).
2. **`Noisy` Stratum (Matched Per-Bit $q$):** Primary noisy width comparison matching per-bit flip rate $q$ across $k \in \{1, 2, 4, 8\}$ via $\varepsilon_{\text{sym}}(q, k) = q \cdot (2^k - 1) / 2^{k-1}$, publishing for every `(task, k, q)` cell all four channel quantities: $(q, \varepsilon_{\text{sym}}, H_{\text{ch}}(\varepsilon_{\text{sym}}, k), H_{\text{react,port}})$ derived from exact combiner/port dependencies. Include a small exploratory check at matched normalized port margin $1 - H_{\text{react,port}}/k$ so graded-residual `H9` gains are cleanly separated from channel-entropy scaling.

### 5.2 Per-Family Reporting, Source Clustering & Seed Governance

1. **Zero cross-family or cross-width masking (Charter §2.8, Rule 6):** Stratify `Clean` and `Noisy` separately via `StratifiedGateAudit`; publish every `(family, k)` cell individually with per-task FWER binomial lower-tail & homogeneity at $\alpha = 0.01 / M_{\text{stratum}}$ and Option D finite `tail_metrics`. Never rely on a high-performing linear family (`SharedTapLfsr`) to carry a pooled gate over a `0%` nonlinear/stateful family.
2. **Forward `SourceAccountingAudit`:** Retain `SourceAccountingAudit` (`a5f1412`) on any transfer or library-reuse task in M5, clustering shared-source promotions (`CA=1` vs `CA=0` style conditioning) rather than treating source-coupled target tasks as independent replicates.
3. **Disjoint M5 seed banks:** Register fresh, collision-checked M5 exploratory, confirmation (`100` seeds, `5 × 20`), and single-shot holdout (`100` seeds, `5 × 20`) ranges in `src/stats.rs` (`HOLDOUT_BANKS`) during M5 Phase 0. Keep WP2 (`3_400..=3_499`) and WP3 (`3_500..=3_519`) permanently isolated to `PreM5DiagnosticOwner`. **No M5 holdout is authorized by this memo.**

### 5.3 Width-Specific Feasibility & $k = 8$ Sensitivity Audit (Rule 9)

Before locking any M5 confirmatory gate threshold or $P_{\text{target}}$:

1. Measure empirical distributions, runtime (`t_20` projection $\le 30$ min), and binding counters across all four widths $k \in \{1, 2, 4, 8\}$ on disjoint M5 exploratory seeds.
2. Explicitly audit the **$k = 8 > \text{EXACT\_SENSITIVITY\_MAX\_BITS}\ (= 4)$** boundary (Charter §3.1): widths $k \in \{1, 2, 4\}$ use exhaustive $2^k - 1 \in \{1, 3, 15\}$ alternative-value sensitivity, whereas $k = 8$ ($255$ alternatives) triggers sampled sensitivity (`sensitivity_sample_count`). Verify credit conservation, variance, and determinism at $k = 8$, or evaluate whether exact $255$-point or algebraically factored sensitivity is tractable within runtime guardrails.

### 5.4 Separate Ring-Fragment `TRUNC` Theorem-Lifting Test (Charter §2.4, §6 `H9`)

Pre-register a dedicated M5 verification gate for `TRUNC` ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}, k < k'$) independent of wake-sprouting speedups:

1. **Positive ring-fragment lifting:** Axioms composed strictly of `{ADD, SUB, MUL, DELAY, SPLIT}` discovered and formally certified at wider rings $k' \in \{4, 8\}$ project via the canonical ring homomorphism $x \mapsto x \bmod 2^k$ into valid, `EquivalenceCertificate`-verified axioms at narrower widths $k \in \{1, 2, 4\}$ ($k < k'$) with zero re-saturation search and zero atomic-vs-expanded tick drift.
2. **Mandatory soundness boundary (`milestone_invariants.md`):** `TRUNC` theorem lifting is **unconditionally rejected** whenever a macro body, cone, or rewrite witness contains non-homomorphic `EQZ` or `EXT` (verified by deterministic adversarial tamper fixtures analogous to `G4C.2` `adv_1..adv_6`).

### 5.5 Core Structural Prescription for `UMQ-1` (`consolidation_ops.rs` Latch Fix)

To eliminate the Case-A `G4C.4` non-monotonicity (`35 → 28`) before M5 experiments begin, `last_completed_consolidation_key` in [`src/structural/learner/consolidation_ops.rs`](../../../src/structural/learner/consolidation_ops.rs) must include a deterministic digest of the sleep segment's promotion-relevant input state (fact-buffer epoch/length and active macro call-site topology signature) so completion is cached **only** when neither the circuit, palette, groundedness, nor corroborating fact/call state has changed:

```rust
let fact_and_call_sig = self.sleep_consolidation_input_signature(); // hashes fact-buffer epoch/len + active MacroNode::Call multiset
let consolidation_key = (
    self.editable.structure_epoch(),
    comp_count,
    self.editable.active_palette().map_or(0, |p| p.palette.len()),
    self.consolidation_telemetry.promotions_committed,
    comp_elig_sig ^ fact_and_call_sig,
);
```

*(Verify bit-identical `golden_traces` where `palette_transfer_enabled == false`, re-certify `check_retained_baselines.py --require-clean`, and add a focused regression test reproducing early-segment zero-commit followed by later-segment Level-2 promotion without requiring budget exhaustion.)*

### 5.6 Unresolved Mechanism Questions & Named Owners

| ID | Unresolved Mechanism Question | Named Owner (Authority + Execution) | Required Deliverable & Target Gate |
| :--- | :--- | :--- | :--- |
| **`UMQ-1`** | Case-A `last_completed_consolidation_key` latch omitting fact-buffer / Level-2 call-site progression (`11` `G4C.4` `1 → 0` regressions in WP2). | **Level-1 Coordinator** + `structural-learner` (`src/structural/learner/consolidation_ops.rs`) worker | Key signature fix (§5.5) + unit regression test + clean `check_retained_baselines.py --require-clean` in **M5 Phase 0** (before any M5 seed sweep). |
| **`UMQ-2`** | Replacing fixed `W_diag = 64`, Miller–Madow bias, `mi_threshold_bits`, and `min_match_gain` with a width- & noise-consistent prequential code-length test and shared equal-compute horizon scaling law (`DR #63(b)` refined by `DR #64`). | **Level-2 Chief Scientist** (derivation & `parameter_inventory.md` sign-off) + `structural-growth` (`src/structural/growth/`, `src/metrics/`) worker | Written Derived Scaling Law (zero magic numbers), Rule-4 golden/baseline proof, and resolution of `k=1` `candidate_undecidable` & `k=2` `F3` lock-tail behavior in **M5 Phase W1**. |
| **`UMQ-3`** | Noise-sensitive source Gate-1 groundedness/loopback rejections (`F0`: `spatial_ca_kernel` & `k=1`) and target `after_observed_disagreement` `prediction_error` macro pruning (`F2`: `RhythmRecombination:k2`) under Charter §§0–1 fallibilist asymmetry. | **Level-2 Chief Scientist** (Charter §§0–1 / §4.3 / §4.4 adjudication) + `egraph-promotion` & `wake-macro-sprout` (`src/structural/promotion/`, `src/structural/growth/`) worker | Scoped mechanism derivation + Charter §3.1.7 adversarial solvency tests (`adv_*`) in **M5 pre-registration track** prior to locking M5 `Noisy` gates. |
| **`UMQ-4`** | Locating the $0 < q < 0.0251$ transition on `k = 1` & `RhythmRecombination:k2`, deconfounding width vs noise across $k \in \{1, 2, 4, 8\}$, and auditing $k = 8$ sampled sensitivity (`EXACT_SENSITIVITY_MAX_BITS = 4`). | **Level-1 Coordinator** + `verify-m5-harness` (`src/harness/`, `src/verify_m5/`) worker; **Level-2 Chief Scientist** gate lock | Exploratory `Phase W1` feasibility tables (`Clean` + matched-$q$ `Noisy`) on disjoint M5 dev seeds before **M5 Phase-3 gate pre-registration**. |
| **`UMQ-5`** | Formal & runtime `TRUNC` ($\mathbb{Z}_{2^{k'}} \to \mathbb{Z}_{2^k}$) homomorphic theorem lifting across `{ADD, SUB, MUL, DELAY, SPLIT}` and strict `EQZ`/`EXT` exclusion in uniform (`W1`) and heterogeneous (`W2`) circuits. | **Level-1 Coordinator** + `proof-checker-substrate` (`src/substrate/`, `src/structural/proof_checker/`, `src/structural/egraph/`) worker; **Level-2 Chief Scientist** review | `TRUNC`/`EXT` substrate/proof-checker implementation + positive lifting & negative `EQZ`/`EXT` tamper suite in **M5 Phases W1–W2**. |
