# Milestone M4b Phase 4 Pre-S3 Verification Evidence (`DR #55` / `DR #56`)

**Date:** 2026-11-28  
**Locked Clean Commit:** `d80ff19` (`d80ff197880a02997b25d8ee233b6d1425ca4d10`, `git_dirty: false`, `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`)  
**Policy & Decision Lineage:** [Charter §2.8 & Appendix A (`DR #53`–`#56`)](../../foundational_research_charter_v3.md#appendix-a-decision-record), [M4b Pre-Registration Plan](../../milestone_4b_plan.md), [Research Record §15](../../research_record.md#15-milestone-4b-phase-4-confirmation-blocker--dr-54-remediation-2026-11-28)  
**Holdout Status:** `60100..=60199` (`5 × 20`) remains **100% untouched** (`S3` not yet requested/authorized); `20300..=20399` (`DR #54`) and `20400..=20499` (`DR #56`) remain permanently closed (`allow_with_flag: false`).

## 1. Clean-Provenance Artifact Ledger

| Artifact | Command | Outcome | `git_dirty` | `source_tree_fnv1a128` | SHA-256 |
| :--- | :--- | :--- | :--- | :--- | :--- |
| [`verify_m4b_dev_2420_2619.json`](verify_m4b_dev_2420_2619.json) | `target/release/arkhe verify-m4b --banks 10 --seed-offset 2420 --seeds 20` | `overall_passed = true`, `excluded_cases = 0`, `458.05s` | `false` | `e8350a02dae8714d79bf89646ec3bcc8` | `dd39fc76ebc8b9d3f48666b76d3bd2e6d28adeda6f90104a2229326a31a3bd3a` |
| [`verify_m4b_conf_20500_20599.json`](verify_m4b_conf_20500_20599.json) | `target/release/arkhe verify-m4b --banks 5 --seed-offset 20500 --seeds 20` | `overall_passed = true`, `excluded_cases = 0`, `227.62s` | `false` | `e8350a02dae8714d79bf89646ec3bcc8` | `4573b4ddbb034b14c3e809f49a307143b6b14688e0d466e7bb36937d11c6c102` |
| [`retained_baselines_pre_s3.json`](retained_baselines_pre_s3.json) | `python3 scripts/check_retained_baselines.py --require-clean` | `passed = true`, `golden_traces = pass`, `m2a`/`m2b`/`m4a` standard pass | `false` | `e8350a02dae8714d79bf89646ec3bcc8` | `2904c386a001c4a56406c10a7fa12f6231c1163b14723984681ea498186c81ef` |
| [`verify_m3_pre_s3.json`](verify_m3_pre_s3.json) | `target/release/arkhe verify-m3 --banks 5 --seed-offset 20 --seeds 20` | `all_passed = true`, `excluded_cases = 0`, `6/6` gates pass | `false` | `e8350a02dae8714d79bf89646ec3bcc8` | `5afac5bc844c2d8f8db7f061316e63d37c7f83489af525923cd90977a2221ab1` |

## 2. Locked Development `2420..=2619` (`10 × 20` Banks)

- **Provenance & Controls:** `git_commit = d80ff19`, `git_dirty = false`, `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`, `axiom_set_version = arkhe_level0_v1`, `enforce_pooled_cp = true`, `controls.all_passed = true` (`10/10` Phase 1, `comb_distrib_k2` `+147.78b`, `6/6` `adv_a..f` zero-mutation rejections, `3/3` `CT1..CT3`).
- **Cliff & Guardrail Counters:** `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `reserve_mismatch_floored = 0`, `sprout_budget_exhausted = 102918`, `lag_deepening_steps = 37211`, `wall_clock_seconds = 458.05s`.

### Dev (`2420..=2619`) Gate & Stratum Summary

| Gate | Passed | Cases | Excluded | Clean Stratum (Pooled / CP99 / p_hom / Conj) | Noisy Stratum (Pooled / CP99 / p_hom) |
| :--- | :--- | :--- | ---: | :--- | :--- |
| `G4B.1` | `true` | `3199/3200` | `0` | `1600/1600` (`100.00%`), CP99 `0.997126`, `p_hom=1.0000`, conj `200/200` | `1599/1600` (`99.94%`), CP99 `0.995858`, `p_hom=1.0000` |
| `G4B.2` | `true` | `3200/3200` | `0` | `1600/1600` (`100.00%`), CP99 `0.997126`, `p_hom=1.0000`, conj `200/200` | `1600/1600` (`100.00%`), CP99 `0.997126`, `p_hom=1.0000` |
| `G4B.3` | `true` | `241/600` | `0` | `200/200` (`100.00%`), CP99 `0.977237`, `p_hom=1.0000`, conj `200/200` | `41/400` (`10.25%`), CP99 `0.070079`, `p_hom=0.6410` |
| `G4B.4a` | `true` | `2398/2400` | `0` | `1200/1200` (`100.00%`), CP99 `0.996170`, `p_hom=1.0000`, conj `200/200` | `1198/1200` (`99.83%`), CP99 `0.993014`, `p_hom=1.0000` |
| `G4B.4b` | `true` | `200/200` | `0` | `200/200` (`100.00%`), CP99 `0.977237`, `p_hom=1.0000`, conj `200/200` | n/a |

### Dev (`2420..=2619`) Per-Task FWER & Option D `tail_metrics`

| Gate | Stratum | Task | Pass/Trials | CP99 LB | `p_binom` | `p_hom` | Passed | Key Finite Option D `tail_metrics` |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | :--- | :--- |
| `G4B.1` | `clean` | `SP:ChannelFault:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=0.999947`, `diffC_max=-2`, `I4_max=1.32e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=256` |
| `G4B.1` | `clean` | `SP:ChannelFault:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.818736`, `rC_max=0.818736`, `rC_p95=0.784841`, `diffC_max=-3750852`, `I4_max=4.37e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=464` |
| `G4B.1` | `clean` | `SP:MV_Lfsr:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.992503`, `rC_max=0.998893`, `rC_p95=0.998893`, `diffC_max=-11449`, `I4_max=3.73e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `clean` | `SP:MV_Lfsr:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.998249`, `rC_max=0.999257`, `rC_p95=0.999257`, `diffC_max=-12937`, `I4_max=1.31e-13`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `clean` | `SP:MV_Periodic:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=6.37e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `clean` | `SP:MV_Periodic:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.456364`, `rC_max=0.456691`, `rC_p95=0.456691`, `diffC_max=-219576290`, `I4_max=7.28e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3648` |
| `G4B.1` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.601690`, `rC_max=0.581470`, `rC_p95=0.581470`, `diffC_max=-1036877`, `I4_max=5.46e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3648` |
| `G4B.1` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=2.27e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:ChannelFault:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=8.41e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=512` |
| `G4B.1` | `noisy` | `SP:ChannelFault:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=2.14e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=4.55e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3328` |
| `G4B.1` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.08e-13`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:MV_Periodic:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=5.05e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `noisy` | `SP:MV_Periodic:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.09e-13`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `199/200` | `0.9673` | `0.9824` | `1.0000` | `true` | `excess_max=0`, `overruns=1`, `rB_max=1.009539`, `rC_max=1.009539`, `rC_p95=1.000000`, `diffC_max=3052`, `I4_max=1.21e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=2.02e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=512` |
| `G4B.2` | `clean` | `SP:ChannelFault:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=197` |
| `G4B.2` | `clean` | `SP:ChannelFault:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=400` |
| `G4B.2` | `clean` | `SP:MV_Lfsr:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Lfsr:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Periodic:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Periodic:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=800`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=200`, `inst_tot=200`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `noisy` | `SP:ChannelFault:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=69` |
| `G4B.2` | `noisy` | `SP:ChannelFault:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=2`, `inst_tot=3`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=50`, `unk_proof=0`, `rej_g1=453` |
| `G4B.2` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `noisy` | `SP:MV_Periodic:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=3`, `inst_tot=4`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=4`, `unk_proof=0`, `rej_g1=463` |
| `G4B.2` | `noisy` | `SP:MV_Periodic:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=32`, `inst_tot=32`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=12`, `unk_proof=0`, `rej_g1=753` |
| `G4B.2` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=9`, `inst_tot=9`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=72` |
| `G4B.2` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=395` |
| `G4B.3` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `onset=200`, `prop=200`, `prov=200`, `inst=200`, `used=200`, `min_B=38.14b`, `uncond_mean=38.14b`, `peak_eg=149`, `p95_proof=2605` |
| `G4B.3` | `noisy` | `SP:MV_Periodic:k2:noisy` | `32/200` | `0.1045` | `1.0000` | `0.6616` | `true` | `onset=198`, `prop=33`, `prov=38`, `inst=32`, `used=32`, `min_B=212.65b`, `uncond_mean=34.95b`, `peak_eg=305`, `p95_proof=6600` |
| `G4B.3` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `9/200` | `0.0177` | `1.0000` | `0.6730` | `true` | `onset=136`, `prop=15`, `prov=15`, `inst=9`, `used=9`, `min_B=38.14b`, `uncond_mean=1.72b`, `peak_eg=152`, `p95_proof=2586` |
| `G4B.4a` | `clean` | `SP:MV_Lfsr:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Lfsr:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Periodic:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Periodic:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=38.14`, `med_AC=38.14`, `mean_AC=38.14`, `min_BC=38.14`, `p05_BC=38.14`, `mean_BC=38.14`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=-613.30`, `med_AC=0.00`, `mean_AC=0.56`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=4.54`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Periodic:k1:noisy` | `199/200` | `0.9673` | `1.0000` | `1.0000` | `true` | `min_AC=-534.93`, `med_AC=305.41`, `mean_AC=366.80`, `min_BC=-219.38`, `p05_BC=0.00`, `mean_BC=-0.75`, `regCA_max=0.7716`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Periodic:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=-2111.53`, `med_AC=494.71`, `mean_AC=78.45`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=28.35`, `regCA_max=2.0218`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `199/200` | `0.9673` | `1.0000` | `1.0000` | `true` | `min_AC=-424.24`, `med_AC=0.00`, `mean_AC=-46.95`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=1.37`, `regCA_max=0.7785`, `regCB_max=0.4111` |
| `G4B.4a` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=92.20`, `mean_AC=93.62`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=2.1716`, `regCB_max=0.0000` |
| `G4B.4b` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `200/200` | `0.9772` | `1.0000` | `1.0000` | `true` | `already_ok_A=200`, `min_AC=38.14b`, `med_AC=38.14b`, `mean_AC=38.14b`, `regCA_p95=0.0000`, `h128/256/512=38.14/38.14/38.14b` |

### Dev (`2420..=2619`) `G4B.3` All-Task Publication & `G4B.4a` `fault_stress` Isolation

| Task | Stratum | Gated | Spec0 | Onset | Proposed | Proved | Installed | Wake-Used | Qual H7 (`rate`) |
| :--- | :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `SP:MV_Periodic:k1:clean` | `clean_sp` | `No` | `false` | `200` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:MV_Lfsr:k1:clean` | `clean_sp` | `No` | `false` | `200` | `0` | `200` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:Period6_LagRedundancy:k1:clean` | `clean_sp` | `Clean` | `false` | `200` | `200` | `200` | `200` | `200` | `200/200` (`100.00%`) |
| `SP:ChannelFault:k1:clean` | `fault_stress_clean` | `No` | `true` | `200` | `0` | `3` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:MV_Periodic:k1:noisy` | `noisy_sp` | `No` | `false` | `198` | `3` | `3` | `3` | `3` | `3/200` (`1.50%`) |
| `SP:MV_Lfsr:k1:noisy` | `noisy_sp` | `No` | `false` | `64` | `3` | `3` | `2` | `2` | `2/200` (`1.00%`) |
| `SP:Period6_LagRedundancy:k1:noisy` | `noisy_sp` | `Noisy` | `false` | `136` | `15` | `15` | `9` | `9` | `9/200` (`4.50%`) |
| `SP:ChannelFault:k1:noisy` | `fault_stress_noisy` | `No` | `true` | `46` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:MV_Periodic:k2:clean` | `clean_sp` | `No` | `false` | `200` | `0` | `200` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:MV_Lfsr:k2:clean` | `clean_sp` | `No` | `true` | `200` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:Period6_LagRedundancy:k2:clean` | `clean_sp` | `No` | `true` | `0` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:ChannelFault:k2:clean` | `fault_stress_clean` | `No` | `true` | `200` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:MV_Periodic:k2:noisy` | `noisy_sp` | `Noisy` | `false` | `198` | `33` | `38` | `32` | `32` | `32/200` (`16.00%`) |
| `SP:MV_Lfsr:k2:noisy` | `noisy_sp` | `No` | `false` | `0` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:Period6_LagRedundancy:k2:noisy` | `noisy_sp` | `No` | `false` | `197` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |
| `SP:ChannelFault:k2:noisy` | `fault_stress_noisy` | `No` | `true` | `0` | `0` | `0` | `0` | `0` | `0/200` (`0.00%`) |

| `fault_stress` Task | Digest Identical | `max\|L_B - L_C\|` | `mean(L_A - L_C)` | Promotions | Passed |
| :--- | :--- | ---: | ---: | ---: | :--- |
| `SP:ChannelFault:k1:clean` | `true` | `0.00e+00` | `12.60b` | `0` | `true` |
| `SP:ChannelFault:k1:noisy` | `true` | `0.00e+00` | `-14.25b` | `0` | `true` |
| `SP:ChannelFault:k2:clean` | `true` | `0.00e+00` | `-1506.39b` | `0` | `true` |
| `SP:ChannelFault:k2:noisy` | `true` | `0.00e+00` | `0.00b` | `0` | `true` |

## 3. Untouched Confirmation v3 `20500..=20599` (`5 × 20` Banks)

- **Provenance & Controls:** `git_commit = d80ff19`, `git_dirty = false`, `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`, `axiom_set_version = arkhe_level0_v1`, `enforce_pooled_cp = true`, `controls.all_passed = true` (`10/10` Phase 1, `comb_distrib_k2` `+147.78b`, `6/6` `adv_a..f` zero-mutation rejections, `3/3` `CT1..CT3`).
- **Cliff & Guardrail Counters:** `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `reserve_mismatch_floored = 0`, `sprout_budget_exhausted = 54640`, `lag_deepening_steps = 19251`, `wall_clock_seconds = 227.62s`.

### Confirmation (`20500..=20599`) Gate & Stratum Summary

| Gate | Passed | Cases | Excluded | Clean Stratum (Pooled / CP99 / p_hom / Conj) | Noisy Stratum (Pooled / CP99 / p_hom) |
| :--- | :--- | :--- | ---: | :--- | :--- |
| `G4B.1` | `true` | `1600/1600` | `0` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000`, conj `100/100` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000` |
| `G4B.2` | `true` | `1600/1600` | `0` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000`, conj `100/100` | `800/800` (`100.00%`), CP99 `0.994260`, `p_hom=1.0000` |
| `G4B.3` | `true` | `112/300` | `0` | `100/100` (`100.00%`), CP99 `0.954993`, `p_hom=1.0000`, conj `100/100` | `12/200` (`6.00%`), CP99 `0.027529`, `p_hom=0.2370` |
| `G4B.4a` | `true` | `1200/1200` | `0` | `600/600` (`100.00%`), CP99 `0.992354`, `p_hom=1.0000`, conj `100/100` | `600/600` (`100.00%`), CP99 `0.992354`, `p_hom=1.0000` |
| `G4B.4b` | `true` | `100/100` | `0` | `100/100` (`100.00%`), CP99 `0.954993`, `p_hom=1.0000`, conj `100/100` | n/a |

### Confirmation (`20500..=20599`) Per-Task FWER & Option D `tail_metrics`

| Gate | Stratum | Task | Pass/Trials | CP99 LB | `p_binom` | `p_hom` | Passed | Key Finite Option D `tail_metrics` |
| :--- | :--- | :--- | ---: | ---: | ---: | ---: | :--- | :--- |
| `G4B.1` | `clean` | `SP:ChannelFault:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.999949`, `rC_max=0.999949`, `rC_p95=0.999947`, `diffC_max=-540`, `I4_max=1.57e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=256` |
| `G4B.1` | `clean` | `SP:ChannelFault:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.818915`, `rC_max=0.818915`, `rC_p95=0.787094`, `diffC_max=-3792971`, `I4_max=3.09e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=464` |
| `G4B.1` | `clean` | `SP:MV_Lfsr:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.992503`, `rC_max=0.998893`, `rC_p95=0.998893`, `diffC_max=-11449`, `I4_max=3.73e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `clean` | `SP:MV_Lfsr:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.998249`, `rC_max=0.999257`, `rC_p95=0.999257`, `diffC_max=-12937`, `I4_max=1.31e-13`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `clean` | `SP:MV_Periodic:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=6.37e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `clean` | `SP:MV_Periodic:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.456364`, `rC_max=0.456691`, `rC_p95=0.456691`, `diffC_max=-219576290`, `I4_max=7.28e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3648` |
| `G4B.1` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=0.601690`, `rC_max=0.581470`, `rC_p95=0.581470`, `diffC_max=-1036877`, `I4_max=5.46e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3648` |
| `G4B.1` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=2.27e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:ChannelFault:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.11e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=512` |
| `G4B.1` | `noisy` | `SP:ChannelFault:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=2.09e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=2.46e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=2829` |
| `G4B.1` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=8.64e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=0` |
| `G4B.1` | `noisy` | `SP:MV_Periodic:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=4.37e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `noisy` | `SP:MV_Periodic:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=9.64e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3840` |
| `G4B.1` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=9.78e-15`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=3584` |
| `G4B.1` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `excess_max=0`, `overruns=0`, `rB_max=1.000000`, `rC_max=1.000000`, `rC_p95=1.000000`, `diffC_max=0`, `I4_max=1.93e-14`, `dt=0`, `i2/i6/i7=0/0/0`, `forgone_p95=512` |
| `G4B.2` | `clean` | `SP:ChannelFault:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=98` |
| `G4B.2` | `clean` | `SP:ChannelFault:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=200` |
| `G4B.2` | `clean` | `SP:MV_Lfsr:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Lfsr:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Periodic:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:MV_Periodic:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=400`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=100`, `inst_tot=100`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=0` |
| `G4B.2` | `noisy` | `SP:ChannelFault:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=30` |
| `G4B.2` | `noisy` | `SP:ChannelFault:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=2` |
| `G4B.2` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=1`, `inst_tot=2`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=24`, `unk_proof=0`, `rej_g1=178` |
| `G4B.2` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=1`, `rej_g1=29` |
| `G4B.2` | `noisy` | `SP:MV_Periodic:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=1`, `unk_proof=0`, `rej_g1=246` |
| `G4B.2` | `noisy` | `SP:MV_Periodic:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=12`, `inst_tot=12`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=393` |
| `G4B.2` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=48` |
| `G4B.2` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `inst_ep=0`, `inst_tot=0`, `cert_fail=0`, `arch_mis=0`, `atom_mis=0`, `lock_lost_c=0`, `dup_sup=0`, `state_map=0`, `rej_proof=0`, `unk_proof=0`, `rej_g1=196` |
| `G4B.3` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `onset=100`, `prop=100`, `prov=100`, `inst=100`, `used=100`, `min_B=38.14b`, `uncond_mean=38.14b`, `peak_eg=149`, `p95_proof=2605` |
| `G4B.3` | `noisy` | `SP:MV_Periodic:k2:noisy` | `12/100` | `0.0559` | `1.0000` | `0.2104` | `true` | `onset=98`, `prop=14`, `prov=14`, `inst=12`, `used=12`, `min_B=212.65b`, `uncond_mean=26.09b`, `peak_eg=305`, `p95_proof=6600` |
| `G4B.3` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `0/100` | `0.0000` | `0.3660` | `1.0000` | `true` | `onset=64`, `prop=3`, `prov=3`, `inst=0`, `used=0`, `min_B=n/a`, `uncond_mean=0.00b`, `peak_eg=149`, `p95_proof=0` |
| `G4B.4a` | `clean` | `SP:MV_Lfsr:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Lfsr:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Periodic:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:MV_Periodic:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=38.14`, `med_AC=38.14`, `mean_AC=38.14`, `min_BC=38.14`, `p05_BC=38.14`, `mean_BC=38.14`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `clean` | `SP:Period6_LagRedundancy:k2:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Lfsr:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=-98.68`, `med_AC=0.00`, `mean_AC=-1.69`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=2.60`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Lfsr:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=0.00`, `mean_AC=0.00`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Periodic:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=539.33`, `mean_AC=433.57`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=2.63`, `regCA_max=0.0000`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:MV_Periodic:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=-2121.44`, `med_AC=417.61`, `mean_AC=76.51`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=21.65`, `regCA_max=1.9881`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:Period6_LagRedundancy:k1:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=-193.70`, `med_AC=0.00`, `mean_AC=-23.45`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=0.7566`, `regCB_max=0.0000` |
| `G4B.4a` | `noisy` | `SP:Period6_LagRedundancy:k2:noisy` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `min_AC=0.00`, `med_AC=95.93`, `mean_AC=92.74`, `min_BC=0.00`, `p05_BC=0.00`, `mean_BC=0.00`, `regCA_max=2.0724`, `regCB_max=0.0000` |
| `G4B.4b` | `clean` | `SP:Period6_LagRedundancy:k1:clean` | `100/100` | `0.9550` | `1.0000` | `1.0000` | `true` | `already_ok_A=100`, `min_AC=38.14b`, `med_AC=38.14b`, `mean_AC=38.14b`, `regCA_p95=0.0000`, `h128/256/512=38.14/38.14/38.14b` |

### Confirmation (`20500..=20599`) `G4B.3` All-Task Publication & `G4B.4a` `fault_stress` Isolation

| Task | Stratum | Gated | Spec0 | Onset | Proposed | Proved | Installed | Wake-Used | Qual H7 (`rate`) |
| :--- | :--- | :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: |
| `SP:MV_Periodic:k1:clean` | `clean_sp` | `No` | `false` | `100` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Lfsr:k1:clean` | `clean_sp` | `No` | `false` | `100` | `0` | `100` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:Period6_LagRedundancy:k1:clean` | `clean_sp` | `Clean` | `false` | `100` | `100` | `100` | `100` | `100` | `100/100` (`100.00%`) |
| `SP:ChannelFault:k1:clean` | `fault_stress_clean` | `No` | `true` | `100` | `0` | `2` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Periodic:k1:noisy` | `noisy_sp` | `No` | `false` | `100` | `0` | `1` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Lfsr:k1:noisy` | `noisy_sp` | `No` | `false` | `31` | `1` | `2` | `1` | `1` | `1/100` (`1.00%`) |
| `SP:Period6_LagRedundancy:k1:noisy` | `noisy_sp` | `Noisy` | `false` | `64` | `3` | `3` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:ChannelFault:k1:noisy` | `fault_stress_noisy` | `No` | `true` | `21` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Periodic:k2:clean` | `clean_sp` | `No` | `false` | `100` | `0` | `100` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Lfsr:k2:clean` | `clean_sp` | `No` | `true` | `100` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:Period6_LagRedundancy:k2:clean` | `clean_sp` | `No` | `true` | `0` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:ChannelFault:k2:clean` | `fault_stress_clean` | `No` | `true` | `100` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:MV_Periodic:k2:noisy` | `noisy_sp` | `Noisy` | `false` | `98` | `14` | `14` | `12` | `12` | `12/100` (`12.00%`) |
| `SP:MV_Lfsr:k2:noisy` | `noisy_sp` | `No` | `false` | `4` | `1` | `1` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:Period6_LagRedundancy:k2:noisy` | `noisy_sp` | `No` | `false` | `98` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |
| `SP:ChannelFault:k2:noisy` | `fault_stress_noisy` | `No` | `true` | `2` | `0` | `0` | `0` | `0` | `0/100` (`0.00%`) |

| `fault_stress` Task | Digest Identical | `max\|L_B - L_C\|` | `mean(L_A - L_C)` | Promotions | Passed |
| :--- | :--- | ---: | ---: | ---: | :--- |
| `SP:ChannelFault:k1:clean` | `true` | `0.00e+00` | `8.56b` | `0` | `true` |
| `SP:ChannelFault:k1:noisy` | `true` | `0.00e+00` | `-6.88b` | `0` | `true` |
| `SP:ChannelFault:k2:clean` | `true` | `0.00e+00` | `-1524.08b` | `0` | `true` |
| `SP:ChannelFault:k2:noisy` | `true` | `0.00e+00` | `-9.98b` | `0` | `true` |

## 4. Retained Baselines (`--require-clean`) & Direct `verify-m3` Pre-`S3` Audit

### Retained Baselines ([`retained_baselines_pre_s3.json`](retained_baselines_pre_s3.json))

- **Overall:** `passed = true`, `tier = standard`, `require_clean = true`, `git_dirty = false`, `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`.
- **Golden Traces:** `cargo test --locked --test golden_traces` -> `passed = true` (bit-identical).

| Suite | Passed | Excluded Cases | Gates Passed |
| :--- | :--- | ---: | :--- |
| `m2a` | `true` | `0` | `G2A.1`, `G2A.2`, `G2A.3`, `G2A.4`, `G2A.5` |
| `m2b` | `true` | `0` | `G2B.1`, `G2B.2`, `G2B.3`, `G2B.4`, `G2B.5` |
| `m4a` | `true` | `0` | `G4A.1`, `G4A.2`, `G4A.3`, `G4A.4`, `G4A.5`, `G4A.6` |

### Direct `verify-m3` ([`verify_m3_pre_s3.json`](verify_m3_pre_s3.json))

- **Configuration & Provenance:** `seed_offset = 20`, `seeds_per_bank = 20`, `banks = 5`, `all_passed = true`, `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `reserve_mismatch_floored = 0`, `g31_max_epistemic_mdl_err = 0.000e+00`, `git_dirty = false`, `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8`.

| M3 Gate | Passed | Excluded | Clean / Noisy Stratified Summary |
| :--- | :--- | ---: | :--- |
| `G3.1` | `true` | `0` | clean: `14400/14400` (CP99 `0.9997`); noisy: `10800/10800` (CP99 `0.9996`) |
| `G3.2` | `true` | `0` | clean: `2200/2200` (CP99 `0.9979`); noisy: `1072/1100` (CP99 `0.9612`) |
| `G3.3` | `true` | `0` | clean: `2200/2200` (CP99 `0.9979`); noisy: `1100/1100` (CP99 `0.9958`) |
| `G3.4` | `true` | `0` | clean: `2600/2600` (CP99 `0.9982`); noisy: `1096/1100` (CP99 `0.9895`) |
| `G3.5a` | `true` | `0` | clean: `7700/7700` (CP99 `0.9994`) |
| `G3.5b` | `true` | `0` | clean: `2600/2600` (CP99 `0.9982`); noisy: `1100/1100` (CP99 `0.9958`) |

## 5. Pre-`S3` Readiness Verdict

- All five `DR #53`/`DR #55` gates (`G4B.1`–`G4B.4b`) pass cleanly on both `2420..=2619` (`10 × 20`, `G4B.3 Noisy = 41/400 = 10.25%`) and untouched `20500..=20599` (`5 × 20`, `G4B.3 Noisy = 12/200 = 6.00%`, `CP99 = 0.027529 >= 0.010`), with `excluded_cases = 0`, `sprout_blocked_max_nodes = 0`, `cert_fail = 0`, and `consolidation_excess_over_max_ab = 0`.
- Clean-provenance `retained_baselines_pre_s3.json` and direct `verify_m3_pre_s3.json` both pass on the identical `source_tree_fnv1a128 = e8350a02dae8714d79bf89646ec3bcc8` (`git_dirty: false`).
- Single-shot holdout `60100..=60199` remains **untouched** pending post-audit verification and `S3` authorization.
