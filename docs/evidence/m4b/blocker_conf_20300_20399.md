# Blocker Report: `verify-m4b` Confirmation (`20300..=20399`) Failed `G4B.3 Noisy` Pooled CP99 (`4/200 < 7/200`)

**Date:** 2026-11-28  
**Milestone / Stage:** M4b Phase 4 — Fresh 100-Seed Confirmation (`20300..=20399`, commit `d921621`, `git_dirty: false`)  
**Triggering Rule:** `docs/instructions/repo-common.md` Rules 5, 7, 8 & `docs/milestone_4b_plan.md` §5

## 1. What was attempted

After clean `Phase 4a` (`d921621`) passed smoke `0..=19` (`45.11s`, `overall_passed=true`) and locked development `2220..=2419` (`10 x 20`, `466.76s`, `overall_passed=true`, `excluded_cases=0`), executed fresh 100-seed confirmation:
`target/release/arkhe verify-m4b --banks 5 --seed-offset 20300 --seeds 20 --output /tmp/m4b_phase4/verify_m4b_conf_20300_20399.json`
Holdout `60100..=60199` was NOT touched (`S3` not authorized).

## 2. What was observed

`verify-m4b` exited with `overall_passed = false`, `excluded_cases = 0`, `controls.all_passed = true`:

- `G4B.1`: PASSED (`1600/1600`, `excl=0`, `3/3 CT`)
- `G4B.2`: PASSED (`1600/1600`, `excl=0`, all external controls `10/10` + `comb_distrib_k2` + `6/6 adv` + `3/3 CT`)
- `G4B.3 Clean` (`M=1`, `SP:Period6_LagRedundancy:k1:clean`): PASSED (`100/100`, `CP99 = 0.9550 >= 0.90`)
- `G4B.3 Noisy` (`M=2`, `target = 0.010`): **FAILED pooled 99% Clopper-Pearson**:
  - `SP:MV_Periodic:k2:noisy`: `3/100` (`3.00%`, `p_binom = 0.9816 >= 0.005`, `p_hom = 0.5035`, per-task `passed = true`; `onset=100`, `prop=7`, `prov=9`, `inst=3`, `exh=26`, `rejP=7`, `unkP=10`, `rejG1=328`)
  - `SP:Period6_LagRedundancy:k1:noisy`: `1/100` (`1.00%`, `p_binom = 0.7358 >= 0.005`, `p_hom = 1.0000`, per-task `passed = true`; `onset=68`, `prop=4`, `prov=4`, `inst=1`, `exh=48/68`, `cons_mean=1763`, `rejG1=49`)
  - Pooled `Noisy`: `4/200` (`2.00%`), `CP99 = 0.004139 < 0.010` (`target = 0.010` requires `>= 7/200`; `chi2 = 6.12, p_hom = 0.2214`).
  - Also `SP:MV_Periodic:k1:noisy`: `1/100`; specificity controls: `0` promotions on `MV_Lfsr:k2:clean`, `Period6:k2:clean`, and all 4 `ChannelFault` tasks.
- `G4B.4a`: PASSED (`1200/1200`: `600/600` Clean + `600/600` Noisy, `p05(B-C) = 0.0` everywhere, `fault_stress` `max|B-C|=0.0`)
- `G4B.4b`: PASSED (`100/100`, `+38.14b`).

Comparison across sweeps:

- `0..=19`: `G4B.3 Noisy` = `3/40` (`7.50%`)
- `20..=219`: `G4B.3 Noisy` = `31/400` (`7.75%` = `20/200` + `11/200`)
- `2220..=2419`: `G4B.3 Noisy` = `29/400` (`7.25%` = `13/200` + `16/200`, `p_hom = 0.938`)
- `20300..=20399`: `G4B.3 Noisy` = `4/200` (`2.00%`, `P(Bin(200, 0.075) <= 4) = 0.00062`).

## 3. Expected vs Observed

`DR #53` pre-registered `G4B.3 Noisy` with `noisy_target_rate = 0.010` and `enforce_pooled_cp = true` (`>= 7/200` required at `N=100`). Note `Plan §1` frames H7 as an existence witness ("One witness establishes existence, not a discovery rate across tasks") and `Plan §5` mandates escalating a failed confirmation to the Chief Scientist rather than tuning thresholds on consumed confirmation data (`20300..=20399` is now consumed).

## 4. Hypotheses

1. **Extreme low-rate tail + tight Option 1 noisy consolidation headroom:** Under `DR #53` Option 1 (`wake_mean ~ 605k` on `Period6:k1:noisy`), `S-A` live+replay+sensitivity consumes ~`99.7%` (`cons_mean = 1,763` on `20300..=20399` vs `3,648` on `2220..=2419`), causing `48/68` (`70.6%`) onset runs to hit `consolidation_budget_exhausted` before completing extraction/promotion; meanwhile `MV_Periodic:k2:noisy` hits `26` budget exhaustions and `10` `proof_unknown` events (`3` installed out of `9` proved).
2. **No implementation/RNG bug found:** `SeedBank` hashes master seeds cleanly via `ChaCha8Rng`; `verify-m4b` shares `explore-m4b`'s exact `run_paired_episode` and evaluated `4/200` identically to `DR #53`.

## 5. Options

1. **(a) Mechanistic noisy-H7 efficiency/budget-ordering fix + fresh confirmation (`20400..=20499`):** Profile `2220..=2419` (dev only!) to see why `Period6:k1:noisy` exhausts its `~3K` budget on `~70%` of seeds and why `MV_Periodic:k2:noisy` hits `proof_unknown`, optimize explorer cone ordering/work efficiency (preserving Option 1 strict `1:1` parity and zero magic numbers), then run fresh dev + confirmation `20400..=20499`.
2. **(b) Chief Scientist Level-2 gate recalibration on fresh confirmation:** Revisit `G4B.3 Noisy` `0.010` pooled CP99 at `N=100` (e.g., evaluate noisy H7 existence witness criterion per `Plan §1` rather than pooled `CP99 >= 0.010` which needs `>= 7/200`, or run `200`-seed confirmation `20400..=20599` — noting `60100..=60199` holdout is `5x20 = 100` seeds, so Option (b) alone leaves holdout risk unless holdout rule matches).
3. **(c) Diagnostic profile on `2220..=2419` before deciding (a) vs (b).**

## 6. Escalation Target

Level 1 Coordinator triage -> Level 2 Chief Scientist adjudication (`Plan §5`, `Rule 7`), as `20300..=20399` confirmation is consumed and failed `G4B.3 Noisy`. Holdout `60100..=60199` remains untouched.
