# Arkhe Foundational Research Record

The [Charter](foundational_research_charter_v3.md) defines current scientific policy.
The [M0–M4b research archive](archive/research_record_m0_m4b.md) preserves milestone
execution, findings, derivations, and historical receipts; the
[parameter inventory](parameter_inventory.md) records active bounds and guards.

## 1. Scope and Historical Lineage

Completed milestone narratives, verification results, rejected alternatives, and
decision provenance are preserved in the [research archive](archive/research_record_m0_m4b.md).
Archived holdout digests are receipts for their original commits, not a freeze on
behavior-preserving refactoring.

## 2. Retained Invariants and Verification

- Preserve the golden traces and all retained milestone verification suites.
- Treat every limit as observable. Compute guardrails (`max_nodes`) must not bind in an accepted
  run: a binding excludes the case. Every other binding (derived compute allocations, search
  bounds, scaffolding constants) is a discovery that needs a recorded Chief Scientist disposition
  before `S4` ([DR #58](archive/decision_records_m4c.md#dr-58)).
- **Guardrail-telemetry drift (found 2026-11-29; resolved by `DR #59`):** Rule 5 has required escalation of search-bound
  and guardrail bindings since `5a7c27d` (2026-11-13), but `M2a`–`M4b` published their binding
  totals and closed without triage. Gate attainment stands, because these bindings only turn cases
  into failures. `R-G4` attribution and paired relaxation studies completed under [DR #58](archive/decision_records_m4c.md#dr-58),
  and [DR #59](archive/decision_records_m4c.md#dr-59) recorded disposition **(a)** for all bound counters (`R-G5` not triggered).
- Clean post-refactor + `DR #59` 5-suite baseline receipt (`13620dc`, `27/27` gates passed, `excluded_cases = 0`): [`retained_baselines_pre_m4c_refactor.json`](evidence/m4b/retained_baselines_pre_m4c_refactor.json).
- Pre-M5 refactor re-certification on `3d12b2f`: [`retained_baselines_pre_m5_refactor.json`](evidence/m4c/retained_baselines_pre_m5_refactor.json) confirms all six retained suites passed (`32/32` gates), `git_dirty = false`, `excluded_cases = 0`, and `sprout_blocked_max_nodes = 0`.
- Keep clean and noisy strata separate, preserve per-task FWER and finite tail metrics,
  and never reopen consumed single-shot holdouts.
- The [canonical holdout registry](../src/stats.rs) unconditionally closes all consumed
  holdout and confirmation ranges, including `20_300..=20_699`, `60_100..=60_199`, and `60_200..=60_299`.
- Retained baseline and closeout provenance is recorded in
  [M3 v2](evidence/m3_v2/), [M4a](evidence/m4a/), [M4b](evidence/m4b/), and [M4c](evidence/m4c/).

## 3. Discovered Mathematical, Substrate, and Search Traps

### 3.1 M0 Computational-Mechanics, Window, and Evolutionary Traps (`doc/milestone_0_lessons_learned.md`)

1. **`k = 1` KT anti-correlation symmetry (Trap 1):** `KT(matches, mismatches)` is symmetric in matches/mismatches, and at $k = 1$, $m \log_2(2^1 - 1) = 0$. Consequently `facts_code_bits` scored a 100%-wrong inverter identically to a 0%-error predictor until monotonised above expected uniform errors $\lfloor T(1 - 2^{-k})\rfloor$.
2. **Sliding-window phase slip (Trap 2):** Single-tick eviction from trailing history shifted tick parity every step; a temporary `PHASE_ALIGNED_TRIM_STEP = 24` workaround still broke prime periods (`5`, `7`, `257`). Solved permanently via `ObservationWindow` (`start_tick`, `prior_frame`) plus cycle-modular register alignment (`align_autonomous_state_to_tick`).
3. **"Noisy echo" local minimum & MDL sample crossover (Trap 3):** On `T1_Alternating` ($\varepsilon=0.05, k=2$), reactive `BoundaryIn -> Delay(0)` suffers double-error echo misses (`~9.7%` error, `+0.24` b/sym excess), trapping `~15%` of CGP seeds (`mean_excess = 0.0367 > 0.02`). The optimal 3-node autonomous `Osc2(0, 3) + Split` costs `+~26` model bits while saving `~5.3` data bits per avoided error (`~4.7%` fewer errors), placing the **MDL sample crossover at $N \approx 130\text{–}180$ ticks**. Solved with two-stage CGP pacing (`<= 60` fast / `/6` throttled), zero-cost `drift_inactive`, and `mutate_recruit_gene`, reducing paired regret to `< 0.002` b/sym.
4. **Early-window starvation & state tie-breaking (Trap 4):** Evaluating `Exhaustive` below `t = 28..60` let empty `0`-node circuits (`2.0` bits) beat valid circuits (`27–50` bits) and burned `TickBudget`. Additionally, `1`-node reactive circuits (`BoundaryIn -> Eqz` = `1` effective register, `11.6` bits vs `BoundaryIn -> Delay` = `2` effective registers, `12.6` bits) tie-broke wrong without `(circuit_code_bits, effective_state_registers)` sorting.
5. **Channel-draw binomial variance & CTW universal redundancy (Trap 5):** At $T=4000, k=2, \varepsilon=0.05$, even the clean-state Bayes oracle fluctuates around $h_\mu$ with $\sigma \approx 0.0201\text{ b/sym}$ (`~16%` of optimal runs exceed `+0.02` by luck). Deterministic noisy cycles are infinite-order HMMs where CTW incurs $O(|\mathcal{S}| \log T / kT)$ WST redundancy (`~0.044` b/sym at $T=4000$, dropping to `~0.025` b/sym at $T=20000$, `context_depth = 9`).
6. **Boundary lag & state-vs-node divergence on $\mathbb{Z}_4$:** `BoundaryIn` carries `1` register of causal environment lag (`x(t-1)`). On `T1_PeriodicMotif([0, 1, 3])` over $\mathbb{Z}_4$ ($C_\mu = \log_2 3 \approx 1.585$ bits, 1-register bound), any 1-lag map violates mod-2 parity (`1 ≡ 3`, `3 ≢ 0 mod 2`) and requires **11 nodes** (`0 Delay + 1 BoundaryIn`), whereas a pure shift chain needs **2 nodes** (`2 Delay + 1 BoundaryIn = 3` effective registers). Period-257 `[0;256]++[1]` proved prefix lengths $\le 256$ cannot certify global optimality.
7. **Zero-initialized `TicksPerHop` pipeline illusion:** Initial `0` register fill makes `Eqz(0)` emit `1` on tick `0` before delayed boundary `0` arrives; latency tests must inject non-zero graded symbols (e.g., `[3, 2, 0, ...]`) through `Split`.
8. **Rust & ring subtleties:** Edition `2024` reserves `gen`; `rand_core 0.10` renamed `RngCore -> Rng`; `1u64 << 64` overflows (`Width::mask` and `wrapping_neg` fix circular distance); $\mathbb{Z}_{2^k}$ Reeds–Sloane requires $k$ valuation-indexed witness slots with $O(\log k)$ Newton–Hensel lifting for odd-unit inverses; `Primitive::Eqz` makes `f(x) = (x+1) + Eqz(x+2) mod 4` a global period-3 attractor (`basin_fraction = 1.0`).

### 3.2 Closed-Form Combinational Shortcuts Discovered in M1b (`milestone_1b_plan.md` §4.4)

- **`T1_AffineLag1(1, 1, 0)` at $k = 2$:** Solved without a `Delay` constant loop via `EQZ(x) + x + EQZ(EQZ(x))`.
- **`T3b_CounterModN(3)` at $k = 2$:** Synthesized in **4 combinational nodes** via `EQZ(x) + 2x mod 4` (replacing the hand-built 8-node `Counter3Opt` constant-loop circuit).

### 3.3 M1b Runtime, Halting, and Scaling Traps (`milestone_1b_review.md` §§2–3, commit `9544e98`)

1. **Epoch-1 bypass causing infinite noisy non-zero constant thrashing (`Finding 2`):** Exempting `1`-op Epoch-1 `Identity(in:0)` (`Split`, maturity debt `~13.75` bits vs. $E_{\text{init}} = 4.0$) from `delta_flux > 0` and juvenile survival caused opposing outcomes under $\varepsilon = 0.05$ (`seeds 0..19`, `horizon = 2000`, `warmup = 400`):

   | Task ($\varepsilon = 0.05$) | $k$ | Seeds with `paired_residual_regret <= 0.025` | Mean regret (b/sym) | Mean sprouts / starvation prunes |
   | :--- | :---: | :---: | :---: | :---: |
   | `T1_Constant(0)` | 1 | `20 / 20` | `0.0031` | `0.0` / `0.0` |
   | `T1_Constant(0)` | 2 | `20 / 20` | `0.0031` | `0.0` / `0.0` |
   | `T1_Constant(1)` | 1 | `0 / 20` | `0.6813` | `11.0` / `10.0` |
   | `T1_Constant(3)` | 2 | `0 / 20` | `1.2501` | `11.0` / `10.0` |

   `T1_Constant(0)` passed only by empty-circuit coincidence (`0`-output matches `0`), whereas `Constant(1)` and `Constant(3)` oscillated every cycle (`4.0 < 13.75` starvation at `t = 128`). Fixed by constant-mode parity + unified survival gating before the 100-bank run.
2. **`TicksPerHop` unprimed pipeline register panic (`Finding 1`):** Inserting a new output shift chain leaves `register_eligibility` initialized to zeros (`wire_ancestry == 0`) while an unprimed `0` output differs from `s_{t-1}`, triggering `MissingAncestry { port: 0 }`; fixed by treating unprimed post-edit pipeline registers identically to unconnected ports until upstream signal arrival.
3. **Empty-circuit ring lockout (`Finding 3`):** Guarding ring proposal with `!uses_boundary_inputs()` rejected `0`-node graphs, stalling sparse `T1_PeriodicMotif([0, 0, 0, 0, 0, 1])` at `0.8331 = 5/6`; fixed per-port by requiring `!has_port_driver || port_uses_boundary_in`.
4. **Width & alphabet traps (`M4/M5` preview):** Plug-in Miller–Madow scaled with theoretical $2^k$ rather than observed empirical support, subtracting `2.874` bits at $k = 8, W_{\text{diag}} = 64$ even for binary features; `1u64 << width.bits()` overflowed at $k = 64$. Both immediate bugs were fixed (`empirical support` + `width.mask()`), while fixed-$W_{\text{diag}}$ undersampling at larger joint alphabets remains deferred to M5 ([parameter_inventory.md §2.1](parameter_inventory.md#21-parameter-scaling-derivations--deferred-rules)).
5. **Pre-M2 readiness qualification (`DR #35`):** Although `milestone_1b_review.md` §5.2 wrote *"Unconditionally ready"* after the `2026-11-08` fixes, the same paragraph noted that M2's cross-channel comparators (`EQZ(SUB(a, b))`) and redundancy pathways remain unfunded under Charter §3.4 / §3.1.4 and conflict with `D1b.1` zero-sensitivity pruning. Under [Charter DR #35](foundational_research_charter_v3.md#appendix-a-decision-record), Milestone 2 was split into **`M2a` (cross-channel predictive coupling)** and **`M2b` (redundancy & comparators)** so `M2a` proceeds cleanly under existing corrector economics while `M2b` awaits a dedicated Charter comparator-reward amendment (Section 6.2 below).

---

## 4. Rejected Alternatives Registry (Do Not Re-Try)

| Proposal | Source Era | Reason Rejected / Empirical Falsification |
| :--- | :--- | :--- |
| **Floating-point `{+, -}` or `{+, -, mul}` substrate** | Charter critique / counter-critique | `{+, -}` is linear (no chaos); `f64` is still $\le 2^{64}$ finite states; non-associativity & $\lvert x-y \rvert < \varepsilon$ thresholds break exact `egg` e-graph equivalence. |
| **Active-flux reward (`Δx != 0`)** | Charter v1 | Maximally rewards 2-node `NOT <-> DELAY` metronomes and starves sparse event predictors. |
| **`AND` as inter-pathway comparator** | Charter v1 | `AND(0, 0) = 0` detects only `1`-coactivation, not agreement (`EQZ(SUB(a, b))` / `XNOR` needed). |
| **Uncentered gross surprisal reward** | Early M1a spec | On 50/50 streams constant `0` earns `0.250 b/tick/node`, out-earning exact 5-node `sparse6` predictor (`0.130 b/tick/node`). |
| **Centered surprisal reward** | Pre-redesign M1a (`m1a_gate_findings.md`, `review.md`) | Zero-mean random walk ($\sigma \approx 0.68$ b/tick on $k=2$ `alt`); luck excursions scale as $O(\sqrt{T})$ (up to `+64.9` bits at `1024`, `+101.8` at `4096`), forcing horizon-fitted rent. |
| **Per-tick maintenance rent (`c_base=0.020, c_split=0.035, c_wire=0.004, tau_mdl=400`, halved, `×0.8`, or `∝ L(C)`)** | Pre-redesign M1a (`m1a-revisited-review.md`) | Irreconcilable $O(T)$ drain vs. $O(1)$ $L(C)$ across horizons: halving passed `24/100` banks; `×0.8` was a magic number passing `98/100` at $T=1024$, `~72%` at $T=2048$, `0%` at $T=4096$; `∝ L(C)` peaked at `~59%`. |
| **Tick-by-tick `facts_code_bits` difference as reward** | `ideas.md` §3 (`m1a-redesign-plan.md`) | Anti-inversion floor is whole-run only; per-tick diffs lose the non-negative Ville martingale property and charge `log2(2^k - 1)` uniformly regardless of symbol skew. |
| **Accumulating eligibility traces** | Pre-redesign M1a | Recurrent self-loops accumulate $1/(1-\gamma) = 10.0$ weight (`93.75%` of credit in `addc1`), starving combinational `Add` correctors. |
| **Permanent `ever_active` / `ever_nonzero` flags** | `m1a-revisited-proposal.md` Fix #2 | `onefire` detour leaks `220–800` bits (`9/9` pairs survive under `ever_active`; `28–263` bits and `7/9` pairs survive under `ever_nonzero`). |
| **Counterfactual / Shapley clamp-to-identity credit** | `ideas.md` §2 (`m1a-redesign-plan.md`) | Produces negative marginal shares incompatible with `apply_tick`, conflates predicting `0` with branch absence, and requires costly multi-tick `Delay` re-simulation. |
| **Sliding window activity cutoff `W` (`16, 64, 128`)** | `m1a-revisited-review.md` | Introduces a free timescale parameter; replaced cleanly by existing $\gamma = 0.90$ exponential decay (`D4`). |
| **Leaky-integrator reserve EMA (`τ`)** | `ideas.md` pathway 1 | Reintroduces a free horizon constant `τ` (another reserve cap under a different name). |
| **Fixed-quantum history trim (`24`)** | Early M0 `CGP` | Corrupts phase alignment for prime periods (`5`, `7`, `257`); replaced by `ObservationWindow`. |
| **2D planar lattice (`LocalVonNeumann`) as default topology** | Late M1 (`coordinate_free_scaling_plan.md`) | Single-cell `Split` relays deadlocked boundary anchors during multi-neuron growth; coordinate-free graph `Circuit` + `L(C)` / `split_code_tax` replaced spatial coordinates while keeping `LocalVonNeumann`/`LocalMoore` only as legacy ablation/M1 verification history. |
| **Unamended M2b wake pruning (`ExcisionMode::BaselineD1b1`)** | M3 Phase 2 paired ablation (`explore-m3` `0..20` & `G3.5(a)`) | Single-node `D1b.1` zero-sensitivity pruning + `!ever_nonzero()` `Delay{0}` bypass fails on `85.9%` (`1,700/1,980`) of `Established` detours (`D1`–`D6`, `D7b`) and suffers `1,300/1,980` destructive primary-cone collapses across `Juvenile` `D2`–`D7b`; furthermore, switching M3's default mode back to `BaselineD1b1` did not restore the Phase 1 `9b5b950` `G2B.2` (`MV_AddEqz_k2_Comb`) regression (the retired M3 review), isolating the bug to delayed-motif priming rather than `M3-E1`/`M3-E2`. |

---

## 5. M4c Reusable Axiom Handoff

M4b attained `H7` and scoped Clean `H5` ([M4b closeout record](archive/research_record_m0_m4b.md#16-milestone-4b-h7--scoped-clean-h5-holdout-attainment--closeout-record-2026-11-28); [completed M4b plan](archive/milestone_4b_plan.md)). Its replayable witness [`m4b_f0f7c250777c612d`](evidence/m4b/reusable_axiom_m4b_witness.json) (re-verified by `archived_reusable_axiom_m4b_witness_replays_and_verifies_independently` in [m4b_pilot.rs](../tests/m4b_pilot.rs)) served as the handoff to M4c.

## 6. M4c Cross-Task Transfer & Level-2 Composition (`H8`) Attainment

On clean `eefae81`, the single-shot holdout `60_200..=60_299` passed all five pre-registered
gates (`G4C.1`–`G4C.5`, [`DR #62`](archive/decision_records_m4c.md#dr-62)) with `excluded_cases = 0`,
`sprout_blocked_max_nodes = 0`, and finite Option D tails, reproducing the locked dev
(`3_200..=3_399`) and untouched confirmation (`20_600..=20_699`) runs. The User, as Principal
Investigator, authorized `S3` while the Chief Scientist was out of quota. The digest ledger,
gate tables, and binding attribution are in
[phase5_holdout_attainment.md](evidence/m4c/phase5_holdout_attainment.md).

- **Clean stratum:** transfer and Level-2 composition succeed in `100%` of cases on every gate.
- **Noisy stratum:** `G4C.3` `160/400` (CP99 `0.3430`), `G4C.4` `32/100` (CP99 `0.2156`), and
  `G4C.5` `992/1000` (CP99 `0.9827`). The pre-registered pooled bounds pass, but the k=2 Noisy
  related cells (`RhythmRecombination`, `SpatialCA`, `Level2Composite`) remain the frontier.
- **Binding dispositions (`DR #63` & [`DR #64`](decision_records.md)):** the eval/episode caps on
  those k=2 Noisy cells take disposition **(b)**, re-scoped under `DR #64` to the M5 width- and
  noise-consistent prequential diagnostic and shared equal-compute horizon scaling law (rejecting
  Arm-B/C target-envelope subsidies `> 1× raw_A`); M4c `S4` closeout and `H8` attainment stand
  unchanged. All other bound counters take **(a)** ([plan §6.1](archive/milestone_4c_plan.md#61-binding-dispositions-dr-58-rule-5--required-complete-before-s4)).
- **Handoff witness:** [`reusable_axiom_m4c_level2_witness.json`](evidence/m4c/reusable_axiom_m4c_level2_witness.json)
  (`T4:Level2Composite:k2:clean`, seed `60200`, `reuse_depth = 3`, two source families) is
  re-verified by `archived_m4c_level2_witness_replays_and_verifies_independently` in
  [m4c_pilot.rs](../tests/m4c_pilot.rs).

## 7. Pre-M5 Noisy-Robustness Diagnostics & M5/H9 Handoff (`WP0`–`WP4`, `DR #64`)

Completed pre-M5 exploratory work (`WP0`–`WP4`, [archived plan](archive/pre_m5_noisy_robustness_plan.md); [WP4 disposition memo](archive/wp4_disposition_memo.md); [`DR #64`](decision_records.md)) evaluated `DR #63(b)` without reopening closed banks (`0` `sprout_blocked_max_nodes`):

- **WP2 paired target-envelope doubling (`3_400..=3_499`, `N = 100`):** doubling target `B/C` caps (`F1 → F2`) produced `0` gate flips, `0` significant McNemar shifts (`p >= 0.1185`), `0/133` `F2` (`All Rej`) rescues, and `0` `F0` rescues, while rescuing `6` `F3` post-binding lock tail cases and breaking `G4C.1` equal-compute containment (`532/800`). It also uncovered a Case-A learner bug (`UMQ-1`, `11` `G4C.4` `1 → 0` regressions when `consolidation_budget_exhausted` dropped `3 → 0` via `last_completed_consolidation_key` in `consolidation_ops.rs` omitting fact-buffer/Level-2 call state).
- **WP3 matched-per-bit noise sweep (`3_500..=3_519`, `N = 20` across `5` $q$ points):** `k = 1` passed `20/20` at $q = 0$ and collapsed to `0/20` at $q = 0.0251$ despite retaining `83.08%` channel capacity ($1 - H_{\text{ch}}/k$) and `62.82%` per-port proxy margin ($1 - H_{\text{react,port}}/k$), recorded as an active Rule-11 mechanism-revisit finding rather than a capacity impossibility.
- **Rule-5 triage & M5 pre-registration:** `lag_horizon_bound`, `surgery_cap_exhausted`, `candidate_list_truncated`, `reserve_clipped_count`, and `consolidation_budget_exhausted` take **(a)** (with mandatory Phase 0b `UMQ-1` fix); `DR #63(b)` remains **(b)** as `UMQ-2`–`UMQ-5` in `milestone_5_plan.md` and `milestone_5_execution.md` (git tag `MILESTONE_5_COMPLETE`).

## 8. M5 Variable & Heterogeneous Width Scaling (`H9`) Attainment (`DR #66`–`#68`)

On clean `2b8d9eb`, the untouched single-shot holdout `60_300..=60_399` (`5 × 20`) passed all six pre-registered gates (`G5.1`–`G5.5`, [`DR #67`](decision_records.md)) and `PairedEffectSuiteAudit` (`Clean sup=38/38, ni=24/24`; `Noisy sup=32/32, ni=20/20`) with `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `consolidation_budget_exhausted = 0`, and `112` finite Option D tail maps (`1,661` keys), reproducing dev (`4_200..=4_399`) and confirmation (`20_700..=20_799`). See [phase7_holdout_attainment.md](evidence/m5/phase7_holdout_attainment.md) and [`verify_m5_holdout_60300_60399.json`](evidence/m5/verify_m5_holdout_60300_60399.json).

- **W1 scaling (`G5.3a` `2400/2400`) & graded-residual isolation (`G5.3b` `1400/1400`):** Width-consistent prequential KT ($\Delta L_{\text{preq}} > 0$, $W_{\text{diag}}(k) = 64 \max(1, \lceil k/2 \rceil)$, and $O(W)$ 2-adic Newton-Hensel affine channel for $k \ge 3$) beat bit-sliced $k = 1$ across `Clean` and `Noisy` strata, while graded $\mathbb{Z}_{2^k}$ residuals outperformed same-width binary match/mismatch residuals; $k = 8$ exact algebraic sensitivity matched brute force with `0.0` drift.
- **Ring-fragment `TRUNC` lifting (`G5.2` `200/200`, `G5.4` `200/200`):** Soundness controls rejected all `EQZ`/`EXT` lifts (`0` missed), `0` re-saturation steps occurred, and [`reusable_axiom_m5_trunc_witness.json`](evidence/m5/reusable_axiom_m5_trunc_witness.json) (`TRUNC:RhythmRecombination:k4->k1:clean`, seed `60300`, `speedup_ac = 36` ticks) is re-verified in [m5_trunc_lifting.rs](../tests/m5_trunc_lifting.rs).
- **Heterogeneous W2 (`G5.5` `400/400`):** Mixed-width `TRUNC`/`EXT` circuits lowered comparable external MDL (`Clean 300/300`, `Noisy 100/100`) under strict edge typing and `<= 1.13e-13` conservation.
- **Binding dispositions & seed closure:** `DR #63(b)` and `DR #64` are formally discharged; `eval_cap_exhausted`, `candidate_list_truncated`, and `lag_horizon_bound` take **(a)**, while `ring_period_bound` takes **(b)** (`M6+`) in `milestone_5_execution.md` §2.1 (git tag `MILESTONE_5_COMPLETE`). Consumed `20_700..=20_799`, `60_300..=60_399`, and retired `4_000..=4_199` are permanently closed (`allow_with_flag: false`).

## 9. `M6a` Interventional Falsification (`H10`) on `C1`-`C3`

**`M6a` closed, `M6b` (`C4`, active queries) open.** `S4` approved for `M6a` only, in effect once a verifier confirms R1-R6 ([`DR #73`](decision_records.md#dr-73); limits: [`DR #72`](decision_records.md#dr-72)). Figures and the limits that go with every result: [attainment summary](evidence/m6/phase7_holdout_attainment.md).

- **Holdout `60_400..=60_499`, one run:** `G6.1`, `G6.2a`, `G6.3a`, `G6.3b` and `G6.4` passed. In Clean `C2`, intervention refuted the spurious law in 100 of 100 seeds at `k1` and `k2`; the passive twin kept it. Arm `I` gave
  one repeated outcome there, so this is not 100 independent cases.
- **Not shown:** `H10` under noise, active queries, fewer interventions than random, or 99% power.
- **Open for M7:** `ring_period_bound` (b), planner cost under the equal-compute cap, the `lag_horizon_bound` trigger, and the replay price of an unpaid promotion.
