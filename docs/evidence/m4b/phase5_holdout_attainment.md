# Milestone M4b Phase 5 Single-Shot Holdout Attainment & Closeout Evidence

**Date:** 2026-11-28  
**Pre-Holdout Clean Commit (`S3` #53):** `65a6a2b` (`65a6a2b1e4cf9600bb0c6790f7f2a56749127c28`, `git_dirty: false`, `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`; binary embedded `git_commit_sha = d80ff197880a02997b25d8ee233b6d1425ca4d10` as `65a6a2b` only added docs/evidence)  
**Policy & Decision Lineage:** [Charter §2.8, §7 & Appendix A (`DR #53`–`#56`)](../../foundational_research_charter_v3.md#appendix-a-decision-record), [M4b Pre-Registration Plan](../../archive/milestone_4b_plan.md), [Research Record §16](../../archive/research_record_m0_m4b.md#16-milestone-4b-h7--scoped-clean-h5-holdout-attainment--closeout-record-2026-11-28)\
**Holdout Closure Status:** Single-shot `60100..=60199` (`5 × 20`) executed once on clean `65a6a2b` and **permanently closed** (`allow_with_flag: false` in [`HOLDOUT_BANKS`](../../../src/stats.rs), alongside consumed confirmation `20500..=20599` and all prior `M1`–`M4b` banks); **`S4` closeout and progression to `M4c` APPROVED (`DR #57`, `#59`, `2026-11-28`).**

## 1. Evidence & Digest Ledger

| Artifact | Command / Origin | Outcome | `git_dirty` | `source_tree_fnv1a128` | SHA-256 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [`verify_m4b_holdout_60100_60199.json`](verify_m4b_holdout_60100_60199.json) | `target/release/arkhe verify-m4b --banks 5 --seed-offset 60100 --seeds 20 --holdout` on clean `65a6a2b` | `overall_passed = true`, `excluded_cases = 0`, `230.52s` | `false` | `e8350a02dae8714d79bf89646ec3bcc8` | `6c986ba91c65778b29fcc2eb5653a3287264af126240515ecaa47f30fb7a19f7` |
| [`reusable_axiom_m4b_witness.json`](reusable_axiom_m4b_witness.json) | Canonical `SP:Period6_LagRedundancy:k1:clean` seed-0 `PromotionArchive` (`m4b_f0f7c250777c612d`), independently verified in [`tests/m4b_pilot.rs`](../../../tests/m4b_pilot.rs) | `recheck_promotion_archive` `passed = true`, `B = +38.1362b`, `0` replay mismatches | `false` | — | `32e57b91da1ebcd8fe5142658fb20abdd837c9a320259573ff626c0f939b1ce5` |
| [`retained_baselines_closeout.json`](retained_baselines_closeout.json) | `python3 scripts/check_retained_baselines.py --require-clean` on clean `8cd3f05` (`Phase 5a`) | `passed = true`, `golden_traces = pass`, `m2a`/`m2b`/`m4a`/`m4b` standard pass | `false` | `504b7e13cd52b3be52b826b181b59cd4` | `5f5c39be42015e3f2f751b67402520746cc356b91f1faf1db3ecd4563007a803` |
| `verify_m3_closeout.json` *(retired in R5 once `m3` was covered by `retained_baselines_pre_m4c_refactor.json`)* | `target/release/arkhe verify-m3 --banks 5 --seed-offset 20 --seeds 20` on clean `8cd3f05` (`Phase 5a`) | `all_passed = true`, `excluded_cases = 0`, `6/6` gates pass | `false` | `504b7e13cd52b3be52b826b181b59cd4` | `84e36bca2ed24043bc61995af1d2ac592ffb10950e3dd39a05391214b8dcf1b2` |

## 2. Single-Shot Holdout `60100..=60199` (`5 × 20` Banks)

- **Provenance & Controls:** `git_dirty = false`, `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`, `cargo_lock_fnv1a128 = 8d29cd24b1fbdbb743cf5c0b3933b22d`, `axiom_set_version = arkhe_level0_v1`, `enforce_pooled_cp = true`, `controls.all_passed = true` (`10/10` Phase 1 controls, `comb_distrib_k2` `+147.78b`, `6/6` `adv_a..f` zero-mutation rejections, `3/3` `CT1..CT3` paired controls).
- **Cliff & Guardrail Counters:** `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `reserve_mismatch_floored = 0`, `reserve_clipped_count = 98,447,266`, `candidate_undecidable = 56,483`, `candidate_list_truncated = 25,140`, `lag_horizon_bound = 31`, `ring_period_bound = 0`, `lag_deepening_steps = 18,496`, `sprout_budget_exhausted = 53,040`, `wall_clock_seconds = 230.52s` (`16` threads).

### Holdout Gate & Stratum Summary

| Gate | Passed | Cases | Excluded | Clean Stratum (Pooled / CP99 / `p_hom` / Conj) | Noisy Stratum (Pooled / CP99 / `p_hom`) |
| :--- | :--- | :--- | ---: | :--- | :--- |
| `G4B.1` | `true` | `1600/1600` | `0` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000`, conj `100/100` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000` |
| `G4B.2` | `true` | `1600/1600` | `0` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000`, conj `100/100` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000` |
| `G4B.3` | `true` | `124/300` | `0` | `100/100` (`100.00%`), CP99 `0.954993`, `p_hom=1.0000`, conj `100/100` | `24/200` (`12.00%`), CP99 `0.072089`, `p_hom=0.0772` |
| `G4B.4a` | `true` | `1198/1200` | `0` | `600/600` (`100.00%`), CP99 `0.992354`, `p_hom=1.0000`, conj `100/100` | `598/600` (`99.67%`), CP99 `0.986065`, `p_hom=1.0000` |
| `G4B.4b` | `true` | `100/100` | `0` | `100/100` (`100.00%`), CP99 `0.954993`, `p_hom=1.0000`, conj `100/100` | n/a |

### Holdout Per-Task FWER & Option D `tail_metrics`

| Gate | Stratum | Task | Pass/Trials | CP99 LB | `p_binom` | `p_hom` | Passed | Key Finite Option D `tail_metrics` |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | :--- | :--- |
| `G4B.1` | `clean` | `SP:ChannelFault:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.999999`, `rC_max=0.999999`, `rC_p95=0.999949`, `diffC_max=-13`, `I4_max=2.05e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=256` |
| `G4B.1` | `clean` | `SP:ChannelFault:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.821215`, `rC_max=0.821215`, `rC_p95=0.780194`, `diffC_max=-3723079`, `I4_max=3.27e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=464` |
| `G4B.1` | `clean` | `SP:MV_Lfsr:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.992503`, `rC_max=0.998893`, `rC_p95=0.998893`, `diffC_max=-11449`, `I4_max=3.73e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `clean` | `SP:MV_Lfsr:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.998249`, `rC_max=0.999257`, `rC_p95=0.999257`, `diffC_max=-12937`, `I4_max=1.31e-13`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `clean` | `SP:MV_Periodic:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=6.37e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `clean` | `SP:MV_Periodic:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.456364`, `rC_max=0.456691`, `rC_p95=0.456691`, `diffC_max=-219576290`, `I4_max=7.28e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3648` |
| `G4B.1` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.601690`, `rC_max=0.581470`, `rC_p95=0.581470`, `diffC_max=-1036877`, `I4_max=5.46e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3648` |
| `G4B.1` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=2.27e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:ChannelFault:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=6.71e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=512` |
| `G4B.1` | `noisy` | `SP:ChannelFault:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.30e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=4.41e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=2902.4` |
| `G4B.1` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=8.00e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:MV_Periodic:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=4.96e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `noisy` | `SP:MV_Periodic:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.73e-13`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.18e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.77e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=512` |
| `G4B.2` | `clean` | `SP:ChannelFault:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=100` |
| `G4B.2` | `clean` | `SP:ChannelFault:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=200` |
| `G4B.2` | `clean` | `SP:MV_Lfsr:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Lfsr:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Periodic:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Periodic:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=400`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=100`, `inst_tot=100`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `noisy` | `SP:ChannelFault:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=33` |
| `G4B.2` | `noisy` | `SP:ChannelFault:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=187` |
| `G4B.2` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `noisy` | `SP:MV_Periodic:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=1`, `inst_tot=1`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=244` |
| `G4B.2` | `noisy` | `SP:MV_Periodic:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=18`, `inst_tot=18`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=431` |
| `G4B.2` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=6`, `inst_tot=6`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=49` |
| `G4B.2` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=191` |
| `G4B.3` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `onset=100`, `prop=100`, `prov=100`, `inst=100`, `used=100`, `min_B=38.14b`, `uncond_mean=38.14b`, `peak_eg=149`, `p95_proof=2605` |
| `G4B.3` | `noisy` | `SP:MV_Periodic:k2:noisy` | `18/100` | `0.1000` | `1.0000` | `0.0273` | `true` | `onset=99`, `prop=18`, `prov=18`, `inst=18`, `used=18`, `min_B=212.65b`, `med_B=217.61b`, `max_B=229.72b`, `uncond_mean=39.09b`, `peak_eg=305`, `p95_proof=6600` |
| `G4B.3` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `6/100` | `0.0181` | `0.9999` | `0.8726` | `true` | `onset=71`, `prop=8`, `prov=8`, `inst=6`, `used=6`, `min_B=38.14b`, `uncond_mean=2.29b`, `peak_eg=157`, `p95_proof=2605` |
| `G4B.4a` | `clean` | `SP:MV_Lfsr:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Lfsr:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Periodic:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Periodic:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=38.14`, `med_AC=38.14`, `mean_AC=38.14`, `min_BC=38.14`, `p05_BC=38.14`, `mean_BC=38.14`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=7.37`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Periodic:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=-21.81`, `med_AC=306.08`, `mean_AC=386.95`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.38`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Periodic:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=-2099.00`, `med_AC=512.43`, `mean_AC=187.09`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=36.89`, `regCA_max=2.0257`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `98/100` | `0.9186` | `0.9997` | `1.0000` | `true` | `min_AC=-198.18`, `med_AC=-76.77`, `mean_AC=-45.54`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=2.85`, `regCA_max=0.7742`, `regCB_max=0.6659` |
| `G4B.4a` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=89.08`, `mean_AC=89.28`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=2.0724`, `regCB_max=0.0000` |
| `G4B.4b` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `already_ok_A=100`, `min_AC=38.14b`, `med_AC=38.14b`, `mean_AC=38.14b`, `regCA_p95=0.0000`, `h128/256/512=38.14/38.14/38.14b` |

### `G4B.3` All-Task Publication & `G4B.4a` `fault_stress` Isolation

| Task | Stratum | Gated | Spec0 | Onset | Proposed | Proved | Installed | Wake-Used | Qual H7 (`rate`) |
| :--- | :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | :--- |
| `SP:MV_Periodic:k1:clean` | `clean_sp` | `No` | `false` | `100` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Lfsr:k1:clean` | `clean_sp` | `No` | `false` | `100` | `0` | `100` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:Period6_LagRedundancy:k1:clean` | `clean_sp` | `Clean` | `false` | `100` | `100` | `100` | `100` | `100` | `100/100` (`100.00%`) |
| `SP:ChannelFault:k1:clean` | `fault_stress_clean` | `No` | `true` | `100` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Periodic:k1:noisy` | `noisy_sp` | `No` | `false` | `100` | `1` | `1` | `1` | `1` | `1/100` (`1.00%`) |
| `SP:MV_Lfsr:k1:noisy` | `noisy_sp` | `No` | `false` | `35` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:Period6_LagRedundancy:k1:noisy` | `noisy_sp` | `Noisy` | `false` | `71` | `8` | `8` | `6` | `6` | `6/100` (`6.00%`) |
| `SP:ChannelFault:k1:noisy` | `fault_stress_noisy` | `No` | `true` | `24` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Periodic:k2:clean` | `clean_sp` | `No` | `false` | `100` | `0` | `100` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Lfsr:k2:clean` | `clean_sp` | `No` | `true` | `100` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:Period6_LagRedundancy:k2:clean` | `clean_sp` | `No` | `true` | `0` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:ChannelFault:k2:clean` | `fault_stress_clean` | `No` | `true` | `100` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Periodic:k2:noisy` | `noisy_sp` | `Noisy` | `false` | `99` | `18` | `18` | `18` | `18` | `18/100` (`18.00%`) |
| `SP:MV_Lfsr:k2:noisy` | `noisy_sp` | `No` | `false` | `0` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:Period6_LagRedundancy:k2:noisy` | `noisy_sp` | `No` | `false` | `95` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:ChannelFault:k2:noisy` | `fault_stress_noisy` | `No` | `true` | `0` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |

| `fault_stress` Task | Digest Identical | `max\|L_B - L_C\|` | `mean(L_A - L_C)` | Promotions | Passed |
| :--- | :--- | ---: | ---: | ---: | :--- |
| `SP:ChannelFault:k1:clean` | `true` | `0.00e+00` | `12.98b` | `0` | `true` |
| `SP:ChannelFault:k1:noisy` | `true` | `0.00e+00` | `-30.07b` | `0` | `true` |
| `SP:ChannelFault:k2:clean` | `true` | `0.00e+00` | `-1489.74b` | `0` | `true` |
| `SP:ChannelFault:k2:noisy` | `true` | `0.00e+00` | `0.00b` | `0` | `true` |

### `G4B.4b` Explicit Clean H5 Scope Boundary (`clean_sp`)

| `clean_sp` Task | `already_correct_a` | `strict_positive` | `mean(L_A - L_C)` | `reg_ca_max` | `consol_budget_exh` | `h(128, 256, 512)` | Classification |
| :--- | ---: | ---: | ---: | ---: | ---: | :--- | :--- |
| `SP:MV_Periodic:k1:clean` | `100/100` | `0` | `0.0000b` | `0.0000` | `100` | `0.0000 / 0.0000 / 0.0000` | `non_inferior_zero_delta_tie` |
| `SP:MV_Lfsr:k1:clean` | `100/100` | `0` | `0.0000b` | `0.0000` | `100` | `0.0000 / 0.0000 / 0.0000` | `non_inferior_zero_delta_tie` |
| `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `100` | `38.1362b` | `0.0000` | `0` | `38.1362 / 38.1362 / 38.1362` | `active_clean_h5_superior` |
| `SP:MV_Periodic:k2:clean` | `100/100` | `0` | `0.0000b` | `0.0000` | `0` | `0.0000 / 0.0000 / 0.0000` | `non_inferior_zero_delta_tie` |
| `SP:MV_Lfsr:k2:clean` | `100/100` | `0` | `0.0000b` | `0.0000` | `100` | `0.0000 / 0.0000 / 0.0000` | `non_inferior_zero_delta_tie` |
| `SP:Period6_LagRedundancy:k2:clean` | `100/100` | `0` | `0.0000b` | `0.0000` | `0` | `0.0000 / 0.0000 / 0.0000` | `non_inferior_zero_delta_tie` |

## 3. Separate Scientific Verdicts (`H7` & `Clean H5`) & M4c Axiom Handoff

1. **`H7` Verdict — ATTAINED (Positive):** Across the untouched single-shot holdout `60100..=60199`, Arm C spontaneously discovers, proves without explorer trust (`recheck_promotion_archive`), promotes under §4.3 Gates (i)–(iv), and executes atomically in wake non-trivial `arkhe_level0_v1` theorems with strictly positive 4-term MDL savings: `100/100` (`100.00%`, `B = +38.14b`, `CP99 = 0.9550`) on `SP:Period6_LagRedundancy:k1:clean`, `24/200` (`12.00%`, `CP99 = 0.072089 >= 0.010`, `p_hom = 0.0772`) on gated `Noisy` (`18/100` `SP:MV_Periodic:k2:noisy` at `B in [+212.65b, +229.72b]`, `6/100` `SP:Period6_LagRedundancy:k1:noisy` at `B = +38.14b`, plus `1/100` un-gated `SP:MV_Periodic:k1:noisy` at `+37.64b`), `0` false positives on Class-(a)/Gate-(i) controls (`MV_Lfsr:k2:clean`, `Period6_LagRedundancy:k2:clean`, `4/4` `fault_stress`), and `0` soundness defects (`cert_fail = 0`, `arch_mis = 0`, `atom_mis = 0`, `lock_lost_c = 0`, `dup_sup = 0`, `state_map = 0`).
2. **`Clean H5` Verdict — SCOPED ATTAINMENT (Explicit Boundary per `Plan §§1, 7, 8` & `DR #53`):** Under Option 1 strict `1:1` raw wake-envelope parity (`G4B.1` `1600/1600`), `SP:Period6_LagRedundancy:k1:clean` achieves unanimous strict whole-system compression superiority (`100/100` `already_correct_a`, `L_A - L_C = +38.1362 bits` [`+102.50b` circuit `- 64.36b` palette, `0.00b` data/corroboration], `reg_ca_max = 0.0000`, invariant across `128/256/512`), while all `6/6` `clean_sp` tasks satisfy exact zero-inferiority (`600/600` `G4B.4a`, `conj = 100/100`, `0.0000` regret) and `5/6` `clean_sp` tasks tie at `L_A - L_C = 0.00b` (including `100` wake-headroom-limited exhaustion episodes on `MV_Periodic:k1:clean`, `MV_Lfsr:k1:clean`, and `MV_Lfsr:k2:clean`). Universal `Clean` compression across all `6` `clean_sp` cells is **not** claimed; incremental `Noisy` attribution `L_B - L_C >= -1e-9` passes `598/600` (`99.67%`, `CP99 = 0.986065 >= 0.90`) with `Plan §2` / `DR #55` noisy `R2` qualification preserved.
3. **Replayable Reusable Axiom Bundle for `M4c` (`reusable_axiom_m4b_witness.json`):** Archived `PromotionArchive` witness (`m4b_f0f7c250777c612d`, `1 -> 2` `4`-node sequential retiming `MacroDef`, `SemanticSignatureJoin` under `arkhe_level0_v1`, `promotion_tick = 768`, `held_origins = 2`, `certificates = 2`, `per_call_private_regs = 2`, `Gate (i)` `0` disagreements / `256` loopback ticks, `B = +38.13623563342264` bits with exact `0.00b` data/corroboration drift). Verified independently in [`tests/m4b_pilot.rs`](../../../tests/m4b_pilot.rs) (`archived_reusable_axiom_m4b_witness_replays_and_verifies_independently`).

## 4. Permanent Holdout Closure & Clean Post-Seal Closeout Baselines

- **Permanent Unconditional Closure (`Phase 5a`, `8cd3f05`, `source_tree_fnv1a128 = 504b7e13cd52b3be52b826b181b59cd4`):** [`HOLDOUT_BANKS`](../../../src/stats.rs), [`VERIFY_M4B_HOLDOUT_BANKS`](../../../src/verify_m4b/verify.rs), [`src/lib.rs`](../../../src/lib.rs), and [`tests/cli.rs`](../../../tests/cli.rs) permanently close **`60_100..=60_199`** (`M4b`) and consumed confirmation **`20_500..=20_599`** (`M4b_Conf_v3`) with `allow_with_flag: false`, and register `"m4b"` (`verify-m4b`, `5 × 20` on `2420..=2519` standard tier) in [`docs/retained_baselines.json`](../../retained_baselines.json) and [`scripts/check_retained_baselines.py`](../../../scripts/check_retained_baselines.py).
- **Clean Post-Seal Closeout Baselines (`Phase 5b`, `8cd3f05`, `git_dirty = false`, `source_tree_fnv1a128 = 504b7e13cd52b3be52b826b181b59cd4` unchanged from `Phase 5a`):**
  - [`retained_baselines_closeout.json`](retained_baselines_closeout.json) (`SHA-256 5f5c39be42015e3f2f751b67402520746cc356b91f1faf1db3ecd4563007a803`): `passed = true`, `tier = standard`, `require_clean = true`, `golden_traces` (`1/1`), `m2a` (`5/5` gates), `m2b` (`5/5` gates), `m4a` (`6/6` gates), and **`m4b`** (`5/5` gates, `--banks 5 --seed-offset 2420 --seeds 20`) all pass with `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`.
  - `verify_m3_closeout.json` (`SHA-256 84e36bca2ed24043bc61995af1d2ac592ffb10950e3dd39a05391214b8dcf1b2`, retired in R5 once `m3` was covered by `retained_baselines_pre_m4c_refactor.json`): `all_passed = true`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `reserve_mismatch_floored = 0`, `G3.1` (`14400/14400` Clean, `10800/10800` Noisy), `G3.2` (`2200/2200` Clean, `1072/1100` Noisy), `G3.3` (`2200/2200` Clean, `1100/1100` Noisy), `G3.4` (`2600/2600` Clean, `1096/1100` Noisy), `G3.5a` (`7700/7700` Clean), `G3.5b` (`2600/2600` Clean, `1100/1100` Noisy).
