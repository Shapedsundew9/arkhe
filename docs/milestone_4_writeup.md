# Milestone 4 Write-Up: From Offline Falsification to Verified Vocabulary Growth (`M4a`–`M4c`)

**Status:** Retrospective completion narrative compiled from locked Milestone 4 plans, decision records (`DR #49`–`#64`), archived research records, and sealed single-shot holdout receipts.  
**Span:** `M4a` (`2026-11-25`–`2026-11-27`) $\to$ `M4b` (`2026-11-27`–`2026-11-28`) $\to$ Rule-5 Triage (`2026-11-29`) $\to$ `M4c` (`2026-12-04`–`2026-12-05`) $\to$ Pre-`M5` Noisy-Robustness Bridge (`2026-12-06`).  
**Charter Hypotheses Tested:** **`H5`**, **`H6`** (`M4a`), **`H7`** + scoped `Clean` **`H5`** (`M4b`), and **`H8`** (`M4c`) ([Charter §§4, 6–7](foundational_research_charter_v3.md#6-hypotheses)).  
**Primary Receipts:** [M4a holdout](evidence/m4a/verify_m4a_holdout_60000.json), [M4b attainment](evidence/m4b/phase5_holdout_attainment.md), [M4c attainment](evidence/m4c/phase5_holdout_attainment.md), [M0–M4b Archive](archive/research_record_m0_m4b.md), [Research Record](research_record.md), [WP4 Memo](archive/wp4_disposition_memo.md).

---

## 1. Executive Summary

Milestone 4 was the inflection point of Arkhe. Milestones `M0`–`M3` built a gradient-free, exact modular-arithmetic learner over $\mathbb{Z}_{2^k}$ that could grow multi-channel predictors from zero nodes, fund causally disjoint backup derivations with comparators, and excise free-rider bloat while conserving energy against global null-calibrated Minimum Description Length ($\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}} + E_{\text{exog}}$). Yet after `M3 v2`, the system still only **grew and pruned Level-0 primitives**. It had no scheduled sleep loop, no theorem discovery or formal equivalence checker, no macro palette, and no cross-task reuse.

Milestone 4 crossed that boundary across three sub-milestones—**`M4a`** (sleep as internal falsification), **`M4b`** (theorem discovery and consolidation), and **`M4c`** (cross-task axiom transfer and Level-2 composition)—passing all three untouched single-shot 100-seed holdouts (`60000..=60099`, `60100..=60199`, `60200..=60299`, all now permanently closed).

Crucially, **almost nothing unfolded exactly as originally assumed**. Empirical discoveries repeatedly forced either the scope of a goal or the mechanistic path to it to change—without relaxing holdout isolation, introducing magic numbers, or weakening soundness:

| Stage | Goal | Key Discovery | Goal / Path Adaptation | Sealed Holdout (`5 × 20`) |
| :--- | :--- | :--- | :--- | :--- |
| **`M4a`** (`H5`, `H6`) | Test whether sleep beats equal-compute wake-only (`H5`) and whether `S-A` matches `S-B` replay (`H6`). | `8/8` `Clean` spontaneous tasks had `0` wrong comparators at onset; ungrounded loops hallucinated errors; partial orbits gamed $p_{\text{null}}$; **`S-A` beat `S-B`** (`+14.61b`). | Split `M4a-0` + `M4a` (`DR #49`); added transitive grounding (`R4`), Popperian refutation (`R5(c)`), equal-dataset eval MDL; scoped `M4a` `H5` to `3` noisy cells, **moved `Clean` `H5` to `M4b`** (`DR #50`), dropped `S-B` (`DR #52`). | **PASS** (`60000..=60099`, `0f62e2f`): `G4A.1`–`G4A.6` pass (`0` port locks lost), `G4A.3` `264/300`, `G4A.5` `785/800`, `S-A` `+14.61b` over `S-B`. |
| **`M4b`** (`H7`, `Clean H5`) | Discover non-trivial equivalences in sleep, prove them independently, and compile MDL-reducing macros (`H7`) + `Clean H5`. | Spontaneous sequential retiming theorems save `+38.14` to `+229.72b` (`0` soundness defects), but `5/6` `Clean` cells tie at `0.00b` under `1:1` parity; Conf v1 failed (`4/200` noisy) from explorer waste; noisy `S-A` proved hindsight wake parity is causally impossible online. | Enforced Option 1 `1:1` raw parity + common stream (`DR #53`); sealed conf v1/v2 (`20300..=20499`), rebuilt explorer anytime/Occam/Gate-(i)-prefiltered (`DR #54`), split `G4B.1` (`DR #55`), instituted mandatory Rule-5 triage (`DR #58`–`#59`). | **PASS** (`60100..=60199`, `65a6a2b`): `0` soundness defects; `H7` Clean `100/100` (`+38.14b`), Noisy `24/200` (`18/100` `MV_Periodic:k2` `+212.7..+229.7b`); scoped `Clean H5` `100/100`. |
| **`M4c`** (`H8`) | Transfer spontaneous axioms across unseen `T4` families, beat scratch & chance controls, compose **Level-2** axioms, and retire unused ones. | `M4b`'s anti-copy rule yielded `0/20` on Clean multi-channel sources; flattening Level-2 to Level-0 hit an $O(2^{k(d+m)})$ BFS wall (`~11.5M` evals); Clean hit **`100%`**, while Noisy `k = 1` collapsed (`0%`) and `k = 2` non-linear cells lagged (`5%–32%`). | Separated `H8` `ClassARepeat` multi-copy factoring + Grounded-Cone Guard + comparator-free sleep (`DR #60`); added $O(\|V\|+\|E\|)$ `ProvenIsomorphic` $\alpha$-equivalence certs (`DR #61`); assigned disposition `(b)` to Noisy `k = 2` caps (`DR #63`). | **PASS** (`60200..=60299`, `eefae81`): `Clean` **`100%`** on every gate (`Level2:k2` locks at `tick 66` vs `>8,000`, `depth = 3`); `Noisy` `G4C.3` `160/400`, `G4C.4` `32/100`, `G4C.5` `992/1000`. |
| **Pre-`M5` Bridge** (`WP0`–`WP4`) | Test if target eval caps caused `M4c`'s Noisy `k = 2` failures (`DR #63(b)`) and if `k = 1` hit a capacity wall. | **Both hypotheses falsified:** doubling target caps rescued `0/133` rejected macros (`0` gate flips) and exposed a sleep memoization latch bug (`UMQ-1`); `k = 1` collapsed at $q = 0.0251$ despite `83.1%` capacity. | Rejected Arm-C compute subsidies; re-scoped `DR #63(b)` to M5's prequential KT diagnostic law (`UMQ-2`); logged `k = 1` collapse as a Rule-11 revisit (`DR #64`, resolved in `M5`). | Exploratory diagnostics (`3400..=3499`, `3500..=3519`, `0` closed-bank accesses). |

---

## 2. Where Milestone 4 Began

Entering Milestone 4 after `M3 v2` (`2b62140`), Arkhe had validated its structural layer (`H1`–`H4`): coordinate-free $\mathbb{Z}_{2^k}$ circuits (`substrate::Circuit`), exact energy–MDL conservation under replacing ancestry traces (`D1`–`D4`) and epistemic comparator corroboration (`DR #40`–`#42`), deep-lag multi-channel neurogenesis (`M2a`), redundant `EQZ(SUB(a, b))` comparators (`M2b`), verified local free-rider excision (`M3`), and Charter §2.8 stratified FWER verification with permanent holdout sealing (`DR #47`).

The entire **dual-timescale deductive loop** ([Charter §§3.2, 4.2–4.4](foundational_research_charter_v3.md#42-sleep-deduction-in-isolation)) remained unbuilt:

1. Sleep existed only as a bare `run_offline_loopback` helper—with no scheduler, fact buffer, wake-state snapshot/restore, compute parity accounting, or ungrounded-loop protection.
2. There was no logical layer: no e-graph equality saturation, no independent sequential equivalence checker, no uniquely decodable palette MDL (`L(palette)`), and no atomic `MacroNode::Call` execution.
3. There was no persistent `AxiomLibrary`, no Markov-blanket interface filter, no usage-based retirement, and no `T3a`/`T4` multi-family transfer benchmarks.

---

## 3. Act I — `M4a`: Sleep as Internal Falsification (`H5` & `H6`)

### 3.1 Original Goal & Early Split (`DR #49`)

Charter §4.2 posed two questions for `M4a`:

- **`H5`:** Does alternating wake with offline loopback sleep beat **compute-matched** wake-only learning?
- **`H6`:** Does consistency-only sleep (**`S-A`**, free-running loopback pruning on internal disagreement) perform as well as consistency-plus-replay (**`S-B`**, which also replays a bounded wake fact buffer to filter self-consistent hallucinations)?

Pre-implementation audit (`F1`–`F7`, [Archive §13.1](archive/research_record_m0_m4b.md#131-m4a-0-findings-dr-49-rulings-and-structural-invariants-i1i7)) exposed missing operational definitions: "equal compute" had no currency, "spurious cycles" had no oracle label, and looping back every boundary port would feed unpredicted exogenous channels back into themselves. **`DR #49`** therefore split `M4a` into **`M4a-0`** (infrastructure, oracle instrumentation, opportunity analysis, ungated characterization on `20..220`) and **`M4a`** (confirmatory), ratifying invariants `I1`–`I7`: exact substrate-tick matching (environment paused in sleep) plus a one-sided node-eval audit, live-register entry with remapped wake-snapshot restore (`I3`), derived schedule $W_{\text{wake}} = W_{\text{sleep}} = W_{\text{obs}} = 256$ with fact buffer $W_{\text{obs}}/2 = 128$, onset gated on a mature grounded scoreable comparator (`I2`), and zero boundary reward / frozen null models in sleep (`I6`).

### 3.2 What `M4a-0` Discovered

Characterization across `36` tasks (`SP` spontaneous, `PL` planted spurious cycles, `CT` preservation controls; `Clean` $\varepsilon = 0$ and `Noisy` $\varepsilon = 0.05$; $k \in \{1, 2\}$; `21,600` arm runs on `20..220`) produced five discoveries (`DR #50`):

1. **Ungrounded loopback hallucinations (`R4`):** Direct-leaf grounding was not enough—a comparator's transitive closed-loop closure could still pull in an ungrounded exogenous channel and manufacture false disagreements. *Fix:* transitive closed-loop grounding `(full_closure & !grounded_mask) == 0` plus a two-sided cross-port KT homogeneity guard, suspending ungrounded comparators in both `S-A` and `S-B` loopback (`I7`: `0` flux, `0` excision).
2. **The partial-agreement deterministic trap (`R5(c)`):** Under wake-calibrated $p_{\text{null}} = 2^{-k}$, a wrong deterministic backup agreeing `5/6 > 1/4` of a loopback orbit at $k = 2$ earned positive sleep flux instead of dying. *Fix:* **Popperian loopback refutation**—escrow positive sleep agreement flux per comparator and void it whenever deterministic loopback emits $\ge 1$ disagreement (enforcing Charter §1.2 fallibilist asymmetry).
3. **Sleep state & compute leakage (`R2`, `R3`, `I6`):** Raw-register entry without warmup caused transient false disagreements; ticking `juvenile_ticks` and `smoothed_drain_rate` in sleep distorted wake survival; and unbudgeted sleep search pushed `node_eval_ratio > 1.0`. *Fix:* prediction-consistent entry over $d + 1$ same-epoch frames, paused juvenile/drain dynamics in sleep, and a paired wake-envelope node-eval cap (`max_node_eval_ratio = 1.0000` across `7,200` dev pairs).
4. **The `K2` opportunity discovery (Goal Scope Change):** Cumulative MDL mechanically penalized sleep for up to `3,840` forgone wake observations (`0.0` opportunity on `16/16` `SP` tasks); `DR #50` switched `H5` to equal-dataset frozen continuation MDL (`eval_l_epistemic_bits = L(C) + W_obs * eval_KT`). More fundamentally, **on all `8/8` `Clean` spontaneous tasks, wake already removed every incorrect comparator before sleep onset (`p_onset_incorrect = 0.0`)**—falsification-only sleep had nothing false left to prune on noise-free streams.
5. **`S-A` beat `S-B` (`H6`):** Consistency-only `S-A` didn't merely tie replay-augmented `S-B`—it outperformed `S-B` by `+27.65b` (dev), `+21.03b` (conf), and `+14.61b` (holdout), driven by noisy rare-context planted cycles (`PL2:k2:noisy`: `S-A 85/100` vs. `S-B 66/100` on holdout), where spending half of sleep on fact replay starved loopback exploration.

### 3.3 Goal Revision, Holdout Outcome & Independent Review (`DR #50`, `#52`)

`DR #50` explicitly revised scope before confirmation: **`M4a` `G4A.3` (`H5`)** gated on the `3/16` positive-opportunity noisy periodic `SP` cells (`Period6_LagRedundancy:k2:noisy`, `MV_Periodic:k1:noisy`, `MV_Periodic:k2:noisy`) where noise slowed wake refutation (`+54` to `+142b` advantage), while **general `Clean` `H5` compression**—shortening already-correct circuits—moved to **`M4b`** (`H5 + H7`). (`ChannelFault:k2:clean` lost `-564.89b` on holdout under post-fault substitution stress and stayed labelled separately.)

On clean `0f62e2f`, single-shot holdout `60000..=60099` ([`verify_m4a_holdout_60000.json`](evidence/m4a/verify_m4a_holdout_60000.json)) passed every gate (`G4A.1`/`G4A.2` `3600/3600`, `G4A.3` `S-A 264/300`, `G4A.4` `2799/2800`, `G4A.5` `785/800`, `G4A.6` `3599/3600` with **`0` port locks lost across 100% of seeds**, `excluded_cases = 0`, `G4A.7` `S-A` `+14.61b` over `S-B`). `S-A` became canonical for `M4b+`, and `60000..=60099` was permanently closed (`3582242`).

An independent pre-`M4b` review (`DR #52`, [Archive §13.5](archive/research_record_m0_m4b.md#135-independent-m4a-review-findings--phase-0-dispositions-dr-52)) tightened `M4b`'s protocol in four ways: (1) although a `520..720` audit proved `0/7,200` raw overruns behind `G4A.1`'s historical `passive_live_only` denominator, `M4b` mandated literal raw `sleep_total_node_evals <= wake_total_node_evals`; (2) `M4b` replaced equal-length terminal continuations with **one synchronized common evaluation stream (`M4B_COMMON_EVAL_STREAM_V1`)**; (3) `M4b` added causal event timestamps and a consolidation-off `Arm B` control; and (4) `verify-m3` was added directly to pre-`S3`/`S4` checks.

---

## 4. Act II — `M4b`: Theorem Discovery & Consolidation (`H7` & Scoped `Clean H5`)

### 4.1 Original Goal & Census-First Funnel (`DR #53`)

`M4b` tested **`H7`**: starting strictly from Level-0 primitives (`arkhe_level0_v1`), can `S-A` sleep discover via equality saturation that two structurally distinct held computations are equivalent, **independently prove** that equivalence without trusting the explorer, promote it under all four Charter §4.3 gates (unrefuted, fact-recorded, strictly positive 4-term MDL savings `B = L_before - L_after > 0`, formally certified), and execute the compiled macro atomically in wake? Separately, `M4b` tested **`Clean H5`**: does consolidation (`Arm C`) finish shorter than compute-matched wake-only (`Arm A`) on already-correct Clean circuits?

`M4b` ran a disciplined funnel ([archived M4b plan](archive/milestone_4b_plan.md)):

1. **Phase 1 Census (`census-m4b`, `20..=219`):** Verified spontaneous non-trivial sequential `H7` opportunities existed (`600/1200` `clean_sp`, `208/1200` `noisy_sp`) before building full search.
2. **Phase 2 Proof & Pilot (`pilot-m4b`):** Built the frozen rewrite set (`arkhe_level0_v1`), isolated sequential reset+live checker (`check_equivalence_certificate` / `recheck_promotion_archive`), transactional surgery with private per-call registers, and `6/6` zero-mutation adversarial probes (rejecting `x - y = y - x` at $k = 2$, 1-tick phase shifts, corrupted certs, shared-state aliasing, and exhausted proofs). Smoke achieved `29` spontaneous promotions and `95,580` atomic wake ticks with `0` mismatches.
3. **Phase 3 Lock (`explore-m4b`, `DR #53`):** Ratified **Option 1**—strict `1:1` metering (`ConsolidationWorkRates::canonical_v1`) debiting every e-graph, proof, and surgery op from `Arm A`'s raw wake allowance (`0` subsidy)—plus synchronized 4-term common-stream MDL and separate `fault_stress` isolation.

### 4.2 Discoveries & Mid-Flight Pivots (`DR #53`–`#56`)

#### Discovery 1: Clean `H5` Is Real—but Scoped Under `1:1` Parity (`DR #53`)

Under Option 1 strict raw parity, **`SP:Period6_LagRedundancy:k1:clean`** achieved `100%` unanimous theorem discovery and compression (`200/200` dev, `100/100` holdout): it spontaneously discovered a 4-node sequential retiming equivalence (`m4b_f0f7c250777c612d`), replacing two distinct held circuits with two atomic `MacroNode::Call` sites carrying private registers for an exact, horizon-invariant **`+38.1362 bits`** net 4-term MDL gain (`+102.50b` circuit minus `64.36b` palette, `0.00b` data/corroboration drift).

The other **`5/6` `clean_sp` cells tied at `0.00b`** (`100%` non-inferiority, `0.0000` regret)—often because Epoch-1 Clean solves left `< 1%` wake headroom (`consolidation_budget_exhausted`). Rather than inflating compute, `DR #53` split `G4B.4` into `G4B.4a` (non-inferiority across all `6` `clean_sp` + `6` `noisy_sp` tasks) and `G4B.4b` (active `Clean H5` superiority on `Period6:k1:clean`), publishing the `1/6` active vs. `5/6` tie boundary upfront.

#### Discovery 2: Confirmation v1 Failure & Case-A Explorer Overhaul (`DR #54`)

Clean `d921621` passed dev `2220..=2419` (`29/400` noisy `H7`), **but fresh confirmation `20300..=20399` failed `G4B.3` Noisy (`4/200`, `CP99 = 0.0041 < 0.010`)**, with `48/68` episodes exhausting budget on `Period6:k1:noisy` and `9` proved theorems dropping to `3` installs on `MV_Periodic:k2:noisy`.

Instead of loosening thresholds or retrying consumed seeds, **`DR #54` permanently sealed `20300..=20399`**, retired `2220..=2419`, kept all `DR #53` gates and `1:1` parity frozen, and fixed four mechanical explorer bugs:

- **`(A1)` Gate-(i) comparator reachability prefilter:** meter and skip suspended comparator routes before cone seeding.
- **`(A2)` Single-pass Occam ordering:** search cones ascending by `(m+p, node_count, delay_count, canonical_key)` instead of exhausting budget on large cones first.
- **`(A3)` Anytime graceful exhaustion:** `break` instead of discarding verified certs via `return Vec::new()`, reserve downstream proof/replay evals, and defer `pre_replay` lazily.
- **Headroom backoff (`ExhaustedConsolidationBackoff`):** stop thrashing on tiny early-segment headroom until derived slack accrues.

That pure algorithmic fix tripled noisy `H7` yield (`49/400 = 12.25%` recheck, `41/400 = 10.25%` fresh dev `2420..=2619`, `30/200 = 15.0%` conf v2, `24/200 = 12.0%` holdout) with zero magic numbers or extra compute.

#### Discovery 3: Causal Impossibility of Hindsight Wake Parity on Noisy Sleep (`DR #55`)

On fresh dev `2420..=2619` (`239e7af`), `G4B.2`–`G4B.4b` passed, but **`G4B.1` failed `1/3,200`** (`SP:Period6_LagRedundancy:k1:noisy:seed=2577`): both `Arm B` (`S-A`, consolidation OFF) and `Arm C` hit identical `raw_total = 322,996` vs. `Arm A`'s `319,944` (`+0.95%`, `0` consolidation evals above `B`) because `I6` paused juvenile countdown during sleep (`tick=1792..2048`) while `Arm A` starved `11 -> 7` nodes `173` ticks earlier on unseen wake noise. Preventing `raw_B > raw_A` online is **causally impossible** without future-peeking into `Arm A`. **`DR #55`** kept `src/structural/` unchanged and split `G4B.1` into: (1) universal `1.0` exact construction + zero-subsidy consolidation containment (`raw_C <= max(raw_A, raw_B)`), and (2) stratified hindsight wake parity (`1.0` `Clean`, `0.98` `Noisy`, `p95 <= 1.0`).

#### Discovery 4: Multi-Macro Harness Bug & Strict Bank Hygiene (`DR #56`)

Confirmation v2 (`20400..=20499`, `5103353`) passed `G4B.1`, `G4B.3` (`100/100` Clean, `30/200 = 15.0%` Noisy), `G4B.4a`, and `G4B.4b`, but failed `1/1600` on `G4B.2` (`SP:MV_Periodic:k1:noisy:seed=20412`) when a seed spontaneously promoted **two** macros and `explore.rs:639` compared total `MacroNode::Call` slots across all promotions against only the latest promotion's `held_origins.len()` (`recheck_promotion_archive` passed `2/2`, `cert_fail = 0`). Even for a pure harness bug, `DR #56` permanently sealed `20400..=20499`, fixed `archive_state_map_counts_ok`, and ran fresh confirmation v3 (`20500..=20599`, `overall_passed = true`) before `S3`.

### 4.3 Holdout Attainment (`DR #57`) & the Rule-5 Governance Awakening (`DR #58`–`#59`)

On clean `65a6a2b`, single-shot holdout `60100..=60199` ([`phase5_holdout_attainment.md`](evidence/m4b/phase5_holdout_attainment.md)) passed all `5/5` gates (`excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, **`0` soundness defects across `1,600` episodes**): **`H7` attained** (`100/100` Clean `+38.14b`; `24/200` Noisy including `18/100` `MV_Periodic:k2:noisy` saving **`+212.65` to `+229.72b`**; `0` control false positives), **scoped `Clean H5` attained** (`100/100` `Period6:k1:clean` `+38.14b`, `600/600` zero-inferiority), and replayable Level-1 witness [`reusable_axiom_m4b_witness.json`](evidence/m4b/reusable_axiom_m4b_witness.json) (`m4b_f0f7c250777c612d`, verified in [`tests/m4b_pilot.rs`](../tests/m4b_pilot.rs)) handed to `M4c`.

Right after closeout (`2026-11-29`), an audit exposed **guardrail-telemetry drift**: `M2a`–`M4b` had closed with nonzero search-bound and budget-exhaustion counters without formal Rule-5 triage, and `sprout_budget_exhausted` conflated four distinct limits. **`DR #58`** established Arkhe's binding-triage policy—*"bindings are discoveries, not silent passes"*—splitting `sprout_budget_exhausted` into its four source counters (`replay`, `eval`, `episode`, `surgery`) and blocking `S4` until every bound counter has a recorded disposition **`(a)`** (retained with rationale) or **`(b)`** (needs a Derived Scaling Law with named owner and milestone). **`DR #59`** ran paired relaxation studies (`R-G4`) across `M2a`–`M4b` (`0` gate flips, `0` significant McNemar shifts; widening `candidate_feature_cap` to `12`/`24` actually regressed `M3` noisy `G3.2` `0.98 -> 0.88`), giving disposition `(a)` to all prior bindings and certifying a clean 5-suite baseline (`retained_baselines_pre_m4c_refactor.json`, `27/27` gates) for `M4c`.

---

## 5. Act III — `M4c`: Cross-Task Transfer & Level-2 Composition (`H8`)

### 5.1 Original Goal & Architecture Entering `M4c`

`M4c` tested **`H8`** ([Charter §§3.2, 4.4, 5.3 `T4`, 6](foundational_research_charter_v3.md#6-hypotheses)):

1. **Transfer beyond chance:** Spontaneously compiled source axioms transfer (zero state leak: fresh circuit, economy, registers, and scorers) to unseen `T4` targets—`T4_RhythmRecombination`, `T4_SharedTapLfsr`, `T4_SpatialCA` (introducing `T3a_SpatialCA`), and `T4_Level2Composite`—shortening time-to-lock versus both equal-compute Level-0 scratch (**`Arm A`**) and an unrelated-palette chance control (**`Arm B`**) at $k \in \{1, 2\}$, `Clean` and `Noisy`.
2. **Overcoming the Level-2 combination barrier:** Level-1 axioms from two *disjoint* source families compose in wake on a composite target and compile during sleep into formally verified **Level-2** axioms (`reuse_depth >= 2`, audited to Level-0 primitives).
3. **Bounded palette & retirement:** Every macro pays full $L(\text{palette})$, charges full expanded Level-0 primitive evals at `1:1` in wake, and retires after idle horizon $W_{\text{obs}} = 256$ on `T4_UnrelatedControl`, reclaiming exact `L(palette)` bits.

Five engine additions were built ([archived M4c plan §1.2](archive/milestone_4c_plan.md#12-verified-codebase-delta-entering-m4c)): decoupling a persistent `AxiomLibrary` from `EditableCircuit` (which previously dissolved palettes on sprouting), Markov-blanket port-canonicalized interface extraction, acyclic Level-2 `MacroDef` + MDL encoding, usage retirement, and atomic `CandidateMotif::MacroCall` wake sprouting.

### 5.2 Discoveries That Reshaped the Path (`DR #60`–`#62`)

#### Discovery 1: Why Clean Multi-Channel Sources Yielded `0/20` Axioms (`DR #60`)

The Phase 1 census (`50d9b82`) hit an immediate paradox: Clean multi-channel `T4` sources (`T3a_SpatialCA`, `MV_Lfsr`, `rhythm_kernel:k2`, `shared_tap_lfsr`) yielded **`0/20`** Level-1 axioms while Noisy sources yielded `11–17/20`.

The cause was a **collision between Clean minimality and `M4b`'s single-episode rules**:

1. Clean learners found the *exact same minimal kernel* across cells (`67` identical cones on `spatial_ca:k2:clean`), which `M4b`'s `require_nontrivial_h7 = true` rejected as `ClassARepeat`! Noisy sources only promoted because noise-induced syntactic bloat created two distinct forms of the same kernel.
2. Clamping source training to a zero-slack Clean wake twin starved Epoch-1 Clean sleep consolidation.
3. Gating sleep on Stage-3 comparators (`active_agreeing_comps > 0`) blocked consolidation on grounded multi-channel sources without redundant comparators.

**Path Change (`DR #60`):** Behind `palette_transfer_enabled == true` (keeping `golden_traces` and `M2a`–`M4b` bit-identical), `DR #60` distinguished **`H7`** (single-episode algebraic equivalence) from **`H8`** (cross-task library compilation): admitted verified **`ClassARepeat` multi-copy factoring** under 5 strict invariants ($\ge 2$ vertex-disjoint host instances, Markov-blanket + port-canonicalized interface $m + p \le 4$, strict 4-term MDL savings $B > 0$, independent `EquivalenceCertificate`, and the §3.1.7 **Grounded-Cone Guard** requiring every packed instance to feed a mature grounded non-voided output); authorized **comparator-free grounded sleep** when $\ge 2$ grounded channels exist (or $\ge 1$ with $\ge 2$ active macro calls for Level-2, requiring `comparators.is_empty() && total_disagreements == 0`); and dropped the synthetic wake-twin clamp on **source** episodes while metering 100% of source work at `1:1` into cumulative/breakeven accounting, preserving **strict Option 1 equal-compute containment on all targets**.

#### Discovery 2: The Exponential Proof-Checking Wall on Level-2 Composition (`DR #61`)

Once Phase 2b wired atomic wake macro sprouting, `Arm C` solved `Level2SeqCaTapSum` cleanly (`2` families, `6` macro calls, beating `A` and `B`)—**but could not promote its Level-2 axiom inside `Option 1` sleep headroom**. Flattening a Level-2 macro (`d = 6` `Delay`s across $M_1 + M_2$) to Level-0 and running exhaustive product-state BFS took $O((2^k)^d \cdot 2^{km})$ work (`~1.44M` evals/cert, `~11.5M` across 3 instances at $k = 2$, and $2^{64}$ at $k = 8$ in `M5`!), far above `Arm C`'s `51K` (`k2:clean`) or `15.5K` (`k1:clean`) causal headroom.

**Path Change (`DR #61`):** Exhaustive BFS is required for *semantically distinct* sequential rewrites (`H7`), whereas folding isomorphic instances of already-certified `AxiomLibrary` DAGs is **syntactic congruence + $\alpha$-renaming** ([Charter §§3.2, 4.3](foundational_research_charter_v3.md#32-the-logical-layer-the-alchemy)), whose exact functional bisimulation $R_\pi$ holds for all $k \ge 1$ in **$O(|V| + |E|)$** steps. `DR #61` authorized `ProofOutcome::ProvenIsomorphic`—an independently re-verified, tamper-proof graph-and-register bijection certificate (tested by 5 tamper probes, charged at `1:1`, with all non-isomorphic rewrites falling through to full BFS)—plus a derived linear hierarchical reserve and Level-2 explorer priority.

#### Discovery 3: Clean Dominance vs. the `k = 1` & Noisy `k = 2` Frontier (`DR #62`)

The `N = 200` Phase 3 sweep (`3_000..=3_199`, `4,000` episodes, `7022187`) established a sharp contrast: **`200/200` (`100%`)** `BeatAB` on `7/8` Clean related tasks (including `200/200` Level-2 compositions on `Level2Composite:k2:clean` with `depth = 3` and `7,934`-tick speedup, `200/200` two-family composition on envelope-bounded `Level2Composite:k1:clean`, and `100%` retirement on `UnrelatedControl`), positive transfer across all `4/4` Noisy `k = 2` families (`98.5%`, `33.5%`, `23.5%`, `7.0%`), and **`0/200` on Noisy `k = 1` related**—initially attributed in `DR #62` to $H_2(0.05) = 28.6\%$ binary entropy and scoped out of `G4C.3` before confirmation while publishing all `20` tasks. One `1,664`-eval `G4C.1` leak (`1/4,000`) was fixed by adding `max_remaining_r3_warmup_evals` to `can_afford_extra_node_evals` alongside `excluded_pure_shift_cones` telemetry.

### 5.3 Holdout Attainment & Rule-5 Triage (`DR #63`)

On clean `eefae81` (User/PI acting as Level-2 authority under Rule 7 while the Chief Scientist was out of quota), dev (`3200..=3399`), confirmation (`20600..=20699`), and single-shot holdout **`60200..=60299`** ([`phase5_holdout_attainment.md`](evidence/m4c/phase5_holdout_attainment.md)) passed every gate (`G4C.1`–`G4C.5`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `93` finite tail maps):

| Gate | Holdout `Clean` (`60200..=60299`) | Holdout `Noisy` (`60200..=60299`) |
| :--- | :--- | :--- |
| **`G4C.1`** (Accounting & Parity) | `1000/1000` (`100%`, CP99 `0.9954`) | `1000/1000` (`100%`, CP99 `0.9954`) |
| **`G4C.2`** (Soundness, DAG & Tamper Checks) | `1000/1000` (`0` cert/atomic/DAG/alias errors) | `1000/1000` (`0` cert/atomic/DAG/alias errors) |
| **`G4C.3`** (`H8` Cross-Task Transfer) | **`700/700` (`100%`)** *(+ `100/100` `Level2:k1`)* | **`160/400`** (`CP99 = 0.3430`): `SharedTapLfsr` `99/100`, `Level2` `32/100`, `SpatialCA` `24/100`, `Rhythm` `5/100` |
| **`G4C.4`** (`H8` Level-2 Composition) | **`100/100` (`100%`, CP99 `0.9550`)** | **`32/100`** (`CP99 = 0.2156 >= 0.10`) |
| **`G4C.5`** (Common-Stream MDL & Retirement) | **`1000/1000` (`100%`, CP99 `0.9954`)** | **`992/1000`** (`CP99 = 0.9827 >= 0.90`) |

The archived witness ([`reusable_axiom_m4c_level2_witness.json`](evidence/m4c/reusable_axiom_m4c_level2_witness.json), holdout seed `60200`, verified in [`tests/m4c_pilot.rs`](../tests/m4c_pilot.rs)) concretized `H8`: on `T4:Level2Composite:k2:clean`, Arms `A` and `B` failed to lock within `8,000` ticks, while Arm `C` composed spontaneous Level-1 axioms from `spatial_ca_kernel` and `shared_tap_lfsr`, **locked at `tick 66` (`7,934`-tick speedup)**, and compiled a verified Level-2 axiom (`reuse_depth = 3`, `+5.59b` net savings).

Ranges `20600..=20699` and `60200..=60299` were permanently sealed (`59b85e3`), post-seal retained baselines passed (`6/6` suites), and Rule-5 attribution showed `eval_cap_exhausted` bound on `98.1%` of failing rows (`98.3%` failing vs. `99.7%` passing in Noisy `k = 2` `G4C.3`). **`DR #63`** assigned provisional **disposition `(b)`** to `eval_cap_exhausted` / `episode_envelope_exhausted` on `k = 2` Noisy related cells as an obligation owed to `M5`.

---

## 6. Epilogue — The Post-`M4c` Diagnostic Bridge (`WP0`–`WP4`, `DR #64`)

Before launching `M5`, the project tested `DR #63(b)` directly on disjoint exploratory banks (`WP2` Budget `3_400..=3_499`, `N = 100`; `WP3` matched-per-bit Noise `3_500..=3_519`, `N = 20`) without touching any closed `M4c` seeds ([WP4 Memo](archive/wp4_disposition_memo.md), [`DR #64`](decision_records.md)). That audit overturned **two** initial `M4c` assumptions:

1. **Target compute caps were NOT the primary Noisy bottleneck:** Doubling Arm B/C target caps (`F1 -> F2`) produced **`0` gate flips**, **`0` significant McNemar shifts** ($p \ge 0.1185$), **`0/133` rescues** on rejected macro cases (`F2`: `bex` dropped `163/38/99 -> 0/0/0` yet `0` locked), and **`0` rescues** on empty-palette source failures (`F0`), rescuing only `6` late-lock `F3` tail cases while breaking equal-compute containment (`532/800`) and burning `1.97×` work on already-solved `SharedTapLfsr:k2`. Arm-C compute subsidies (`> 1× raw_A`) were **rejected**; `DR #63(b)` was re-scoped to replacing M1's fixed diagnostic scaffolding (`W_diag = 64`, Miller–Madow bias, `mi_threshold_bits`, `min_match_gain`) with a width- and noise-consistent **prequential KT diagnostic law** applied equally across all arms (`UMQ-2`).
2. **Hidden learner memoization latch bug (`UMQ-1`):** Doubling budget triggered **`11` `G4C.4` `1 -> 0` regressions** on `Level2Composite:k2:noisy` when `consolidation_budget_exhausted` dropped `3 -> 0`: an early non-exhausted zero-commit pass latched `last_completed_consolidation_key` in `consolidation_ops.rs` without hashing fact-buffer or active `MacroNode::Call` state, suppressing later Level-2 promotion. Catching this turned a subtle non-monotonicity into a clean `M5` Phase-0 fix (`DR #65`).
3. **`k = 1` Noisy `0%` collapse was NOT capacity exhaustion (Rule 11):** Matching per-bit flip rate $q = \varepsilon_{\text{sym}} \cdot 2^{k-1}/(2^k - 1)$ in `WP3` showed `k = 1` plunged from **`20/20` at $q = 0$ to `0/20` at $q = 0.0251$** despite retaining `83.08%` channel capacity (`62.82%` port margin), whereas `k = 2` transferred at higher normalized entropy (`40.3%–52.5%`). Stage attribution pinpointed three distinct mechanisms: `k = 1` failed in upstream source promotion (`393/400` empty palettes, `30k–43k` `candidate_undecidable`), `SpatialCA:k2` & `Level2Composite:k2` tracked `spatial_ca_kernel:k2` Gate-1 groundedness (`52/52` two-family composition when both sources promoted vs. `0/48` when `CA` failed), and `RhythmRecombination:k2` cliffed at target macro acceptance (`F2`). `DR #64` recorded `k = 1` collapse as a Rule-11 mechanism-revisit finding—feeding directly into `M5` (`H9`), where `DR #66`–`#68` subsequently replaced the fixed diagnostic scaffolding and discharged `DR #63(b)` / `DR #64` ([Research Record §8](research_record.md#8-m5-variable--heterogeneous-width-scaling-h9-attainment-dr-6668)).

---

## 7. Lasting Architectural & Governance Shifts From Milestone 4

- **Sleep epistemology (`DR #49`–`#50`, `#52`):** Transitive closed-loop grounding (`R4`), Popperian zero-tolerance loopback escrow (`R5(c)`), prediction-consistent entry (`R3`), paused sleep juvenile/drain dynamics (`I6`), and `S-A` consistency-only sleep ratified over `S-B` replay.
- **Equal-compute & evaluation rigor (`DR #52`, `#53`, `#55`):** Literal `1:1` raw work metering (`ConsolidationWorkRates::canonical_v1`), synchronized common evaluation streams, causal online decomposition (`raw_C <= max(raw_A, raw_B)` universally + stratified hindsight parity), and explicit separation of `fault_stress`.
- **Scalable formal verification (`DR #54`, `#60`, `#61`):** Anytime Occam Gate-(i)-prefiltered e-graph exploration, verified `ClassARepeat` multi-copy library factoring with Grounded-Cone Guards for `H8` transfer, and tamper-proof $O(|V| + |E|)$ `ProvenIsomorphic` $\alpha$-equivalence certificates unlocking Level-2 composition without exponential BFS.
- **Seed & binding governance (`DR #54`, `#56`, `#58`–`#59`, `#64`):** Permanent sealing of failed confirmations (`20300..=20499`) alongside all consumed holdouts (`60000..=60299`) in [`src/stats.rs`](../src/stats.rs), mandatory Rule-5 `(a)`/`(b)` binding dispositions before `S4`, and empirical testing of `(b)` hypotheses (`WP2`/`WP3`) before designing scaling laws.

---

## 8. Durable Milestone 4 Artifacts & Provenance Ledger

| Stage | Sealed Holdout Receipt | Witness / Closeout Baseline | Archived Plan & Decisions |
| :--- | :--- | :--- | :--- |
| **`M4a`** (`H5`, `H6`) | [`verify_m4a_holdout_60000.json`](evidence/m4a/verify_m4a_holdout_60000.json) (`0f62e2f`, `60000..=60099`) | [`retained_baselines_closeout_3582242.json`](evidence/m4a/retained_baselines_closeout_3582242.json) | [Archive §13](archive/research_record_m0_m4b.md#13-milestone-4a-h5--h6-implementation--verification-record-2026-11-25), [`DR #49`–`#50`](archive/decision_records_m0_m4a.md), [`DR #52`](archive/decision_records_m4b.md) |
| **`M4b`** (`H7`, `Clean H5`) | [`verify_m4b_holdout_60100_60199.json`](evidence/m4b/verify_m4b_holdout_60100_60199.json) (`65a6a2b`, `60100..=60199`) | [`reusable_axiom_m4b_witness.json`](evidence/m4b/reusable_axiom_m4b_witness.json), [`retained_baselines_closeout.json`](evidence/m4b/retained_baselines_closeout.json), [`retained_baselines_pre_m4c_refactor.json`](evidence/m4b/retained_baselines_pre_m4c_refactor.json) | [`milestone_4b_plan.md`](archive/milestone_4b_plan.md), [Archive §§15–16](archive/research_record_m0_m4b.md#15-milestone-4b-phase-4-confirmation-blocker--dr-54-remediation-2026-11-28), [`DR #53`–`#56`](archive/decision_records_m4b.md), [`DR #57`–`#59`](archive/decision_records_m4c.md) |
| **`M4c`** (`H8`) | [`verify_m4c_holdout_60200_60299.json`](evidence/m4c/verify_m4c_holdout_60200_60299.json) (`eefae81`, `60200..=60299`) | [`reusable_axiom_m4c_level2_witness.json`](evidence/m4c/reusable_axiom_m4c_level2_witness.json), [`retained_baselines_closeout.json`](evidence/m4c/retained_baselines_closeout.json) | [`milestone_4c_plan.md`](archive/milestone_4c_plan.md), [Research Record §§5–6](research_record.md#5-m4c-reusable-axiom-handoff), [`DR #60`–`#62`](archive/decision_records_m4c.md), [`DR #63`](decision_records.md) |
| **Pre-`M5` Bridge** (`WP0`–`WP4`) | Exploratory `3400..=3499` & `3500..=3519` (`0` closed-bank access) | [`wp4_disposition_memo.md`](archive/wp4_disposition_memo.md) | [`pre_m5_noisy_robustness_plan.md`](archive/pre_m5_noisy_robustness_plan.md), [Research Record §7](research_record.md#7-pre-m5-noisy-robustness-diagnostics--m5h9-handoff-wp0wp4-dr-64), [`DR #64`](decision_records.md) |
