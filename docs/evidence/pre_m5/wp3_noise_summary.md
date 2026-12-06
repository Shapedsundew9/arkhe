# Pre-M5 WP3 Summary: Per-Bit-Matched Exploratory Noise Characterization (Noise Bank `3_500..=3_519`)

**Date:** 2026-12-06  
**Status:** Exploratory characterization (`DR #63(b)` unchanged; no new gates; no pooling across families or widths)  
**Plan:** [`docs/pre_m5_noisy_robustness_plan.md`](../../pre_m5_noisy_robustness_plan.md)

## 0. Provenance, Verified Channel Mapping & Run Receipt

| Field | Value |
| :--- | :--- |
| **Release / source commit** | `531e06d072a8d859529ed658c3f92b5c109a193e` (`531e06d`, `git_dirty: false`) |
| **Exact command** | `target/release/arkhe pre-m5-diagnostic --allocation noise --seed-offset 3500 --seeds 20 --output /tmp/pre_m5_noise_531e06d.json` *(16 threads, default `available_parallelism`)* |
| **Frozen manifest** | `PRE_M5_WP0B_DIAGNOSTIC_V1` (`docs/manifests/pre_m5_diagnostic_manifest.json`, `fnv1a128 = 6e0b896cd4116c5fb243d7463788944d`, `4,620` B) |
| **Seed allocation** | `Noise` (`3_500..=3_519`, `20` identical seeds × `8` Noisy related cells = `160` cases/point, `800` total across 5 `q` points) |
| **Raw output (uncommitted)** | `/tmp/pre_m5_noise_531e06d.json` (`47,493,501` B), SHA-256 `eafcbb431e54a52b25c49661cc84284f3b198a3cef8ab971d583a38dd81b2d97` |
| **Wall-clock elapsed** | `114.68 s` overall (`q=0: 41.51 s`, `q=0.0251: 20.02 s`, `q=0.0267: 20.57 s`, `q=0.0333: 18.51 s`, `q=0.05: 14.06 s`) |
| **Inspection (`inspect_verify_json.py`)** | All 5 points: `audit=Failed`, `stop=False`, `analysis_allowed=True`, `errors=0`, `sprout_blocked_max_nodes=0` (`SRC` & `TGT`) |
| **Mapping check (`pre_m5_diagnostics`)** | `cargo test --locked --test pre_m5_diagnostics` (`18 passed; 0 failed`) |

**Audit-stop & universal invariants:** Under the 2026-12-06 User ruling (Option 1), zero `SproutBlockedMaxNodes` bindings (`0` across all `800` cases and all `600` unique `SourceCacheKey` entries across the 5 points) and complete audit coverage/telemetry (`coverage_complete = true`, `telemetry_complete = true`, `case_errors = 0`) yield `stop = false` and `analysis_allowed = true`, retaining `AuditStatus::Failed` non-guardrail bindings for Rule-5 triage. Across all `5 × 160 = 800` cases (`A/B/C`), `max_tick_diff = 0`, `max_conservation_err <= 2.001e-14` (`<= 1e-11`), `common_stream_nonneg_mdl = 800/800`, `cert_failures = 0`, `atomic_vs_expanded_mismatches = 0`, `dag_violations = 0`, `register_aliasing_violations = 0`, and `unretired_stale_macros = 0`.

**Verified channel substitution mapping:** In [`src/env/noise.rs`](../../../src/env/noise.rs) (`NoisyEnvironment::step_frame` + `sample_distinct_symbol`), `NoiseModel::IndependentSubstitution` replaces each channel's clean symbol independently with probability `ε_symbol` by sampling `delta` uniformly from `1..=(2^k - 1)` and adding modulo `2^k` via `Width::add` ([`src/substrate/value.rs`](../../../src/substrate/value.rs)). Because `(clean + delta) mod 2^k` ranges bijectively over `Z_{2^k}`, exactly `2^(k-1)` of the `2^k - 1` nonzero deltas flip any given bit. Thus each bit flips with probability `q = ε_symbol · 2^(k-1) / (2^k - 1)`, and inversely `ε_symbol = q · (2^k - 1) / 2^(k-1)` (`ε_symbol = q` at `k = 1`; `ε_symbol = 1.5 · q` at `k = 2`), matching `symbol_epsilon_for_per_bit_q` in [`src/harness/pre_m5_diagnostics.rs`](../../../src/harness/pre_m5_diagnostics.rs) and `PRE_M5_WP0B_DIAGNOSTIC_V1`. At `q = 0`, the runner sets `NoiseModel::None`. Channel entropy `H_ch = channel_substitution_entropy_bits(ε_symbol, k)` and per-port proxy `compound_reactive_entropy_bits_per_port_proxy = compound_reactive_entropy_bits(ε_symbol, m, k)` match [`src/env/epsilon_machine.rs`](../../../src/env/epsilon_machine.rs), with `m = 2` noisy driver channels on every registered target port (`Port 2` on single-family targets; `Ports 3, 4, 5` on `Level2Composite` with driver pairs `(0,1), (1,2), (2,0)`) and a 3-driver union (`m = 3`) reported separately for `Level2Composite`.

---

## 1. Exact `q ↔ ε_symbol`, Channel Entropy, and Reactive Entropy Table

| `q` (per-bit flip) | `k` | `ε_symbol` | Noise Model (`channels: all`) | `H_ch` (`channel_substitution_entropy_bits`) | `H_react,port` (`m=2`, bits/port proxy) | `Level2Composite` `H_react,union` (`m=3`, bits proxy) |
| :---: | :---: | :---: | :--- | :---: | :---: | :---: |
| `0.0` | `1` | `0.0` | `None` | `0.000000` | `0.000000` | `0.000000` |
| `0.0` | `2` | `0.0` | `None` | `0.000000` | `0.000000` | `0.000000` |
| `0.0251` | `1` | `0.02510` | `IndependentSubstitution` | `0.169189` | `0.371804` | `0.446700` |
| `0.0251` | `2` | `0.03765` | `IndependentSubstitution` | `0.291086` | `0.662131` | `0.804597` |
| `0.0267` | `1` | `0.02670` | `IndependentSubstitution` | `0.177562` | `0.387561` | `0.464369` |
| `0.0267` | `2` | `0.04005` | `IndependentSubstitution` | `0.305999` | `0.691860` | `0.838642` |
| `0.0333` | `1` | `0.03330` | `IndependentSubstitution` | `0.210680` | `0.447699` | `0.530723` |
| `0.0333` | `2` | `0.04995` | `IndependentSubstitution` | `0.365353` | `0.806518` | `0.968052` |
| `0.05` | `1` | `0.05000` | `IndependentSubstitution` | `0.286397` | `0.572331` | `0.662146` |
| `0.05` | `2` | `0.07500` | `IndependentSubstitution` | `0.503184` | `1.050524` | `1.232400` |

---

## 2. Source-Cache Promotion & Shared-Source Dependence (`3_500..=3_519`)

Each `q` point deduplicates `120` unique `(source_id, k, seed)` trajectories (`6` source groups × `20` seeds) plus target-side cache entries (`160` `SourceCacheKey` entries/point). Across all `600` `(source_id, k, q, seed)` source runs, **`sprout_blocked_max_nodes = 0`**, **`sprout_budget_exhausted = 0`**, **`consolidation_budget_exhausted = 0`**, and `G2/G3/G4` rejections are `0`. Uncertainties are exact 95% Clopper–Pearson intervals (`n = 20`).

| `source_id, k` | `q` (`ε_symbol`) | Promoted Seeds `[95% CP CI]` | Commits | Evals / Acc / Chk / Props | `no_prop` / `G1_loop` / `obs_dis` | `cand_trunc` | `undec` | `res_clip` | `lag_deep (lag_b)` | Mean Gain (bits) | Raw Evals |
| :--- | :---: | :---: | :---: | :---: | :---: | ---: | ---: | ---: | :---: | :---: | :---: |
| `rhythm_kernel, k=1` | `0.0` (`0`) | `20/20` `[0.832, 1.000]` | `60` | `220/60/2420/4640` | `0 / 2360 / 0` | `440` | `1,520` | `129,020` | `160 (0)` | `674.86` | `22.52M` |
| `rhythm_kernel, k=1` | `0.0251` (`0.0251`) | `5/20` `[0.087, 0.491]` | `5` | `39/5/12/33` | `7 / 22 / 0` | `536` | `4,593` | `571,024` | `628 (0)` | `69.91` | `9.15M` |
| `rhythm_kernel, k=1` | `0.0267` (`0.0267`) | `5/20` `[0.087, 0.491]` | `5` | `38/5/16/41` | `5 / 23 / 0` | `546` | `4,615` | `778,903` | `636 (0)` | `65.65` | `9.78M` |
| `rhythm_kernel, k=1` | `0.0333` (`0.0333`) | `2/20` `[0.012, 0.317]` | `2` | `9/2/9/9` | `0 / 7 / 0` | `527` | `5,342` | `677,510` | `724 (1)` | `32.40` | `8.60M` |
| `rhythm_kernel, k=1` | `0.05` (`0.05`) | `0/20` `[0.000, 0.168]` | `0` | `5/0/5/5` | `0 / 5 / 0` | `516` | `6,136` | `403,878` | `848 (0)` | `—` | `7.11M` |
| `shared_tap_lfsr, k=1` | `0.0` (`0`) | `20/20` `[0.832, 1.000]` | `60` | `120/60/280/1340` | `0 / 220 / 0` | `240` | `1,300` | `229,800` | `120 (0)` | `466.32` | `27.70M` |
| `shared_tap_lfsr, k=1` | `0.0251` (`0.0251`) | `3/20` `[0.032, 0.379]` | `3` | `33/3/140/221` | `12 / 138 / 0` | `486` | `5,784` | `258,400` | `766 (0)` | `105.31` | `7.01M` |
| `shared_tap_lfsr, k=1` | `0.0267` (`0.0267`) | `2/20` `[0.012, 0.317]` | `2` | `23/2/131/205` | `9 / 129 / 0` | `504` | `6,084` | `242,062` | `786 (0)` | `142.01` | `7.09M` |
| `shared_tap_lfsr, k=1` | `0.0333` (`0.0333`) | `2/20` `[0.012, 0.317]` | `2` | `20/2/101/175` | `10 / 99 / 0` | `542` | `6,767` | `179,441` | `852 (0)` | `142.01` | `7.08M` |
| `shared_tap_lfsr, k=1` | `0.05` (`0.05`) | `0/20` `[0.000, 0.168]` | `0` | `2/0/0/0` | `2 / 0 / 0` | `536` | `7,212` | `123,383` | `886 (0)` | `—` | `5.58M` |
| `spatial_ca_kernel, k=1` | `0.0` (`0`) | `20/20` `[0.832, 1.000]` | `20` | `60/20/100/240` | `0 / 80 / 0` | `580` | `10,080` | `920` | `1,120 (0)` | `31.45` | `8.05M` |
| `spatial_ca_kernel, k=1` | `0.0251` (`0.0251`) | `1/20` `[0.001, 0.249]` | `1` | `13/1/25/32` | `5 / 24 / 0` | `589` | `8,619` | `4,796` | `1,412 (0)` | `31.45` | `5.86M` |
| `spatial_ca_kernel, k=1` | `0.0267` (`0.0267`) | `0/20` `[0.000, 0.168]` | `0` | `6/0/8/8` | `4 / 8 / 0` | `582` | `8,494` | `4,724` | `1,426 (0)` | `—` | `5.65M` |
| `spatial_ca_kernel, k=1` | `0.0333` (`0.0333`) | `0/20` `[0.000, 0.168]` | `0` | `3/0/8/8` | `1 / 8 / 0` | `602` | `8,715` | `2,891` | `1,496 (0)` | `—` | `5.46M` |
| `spatial_ca_kernel, k=1` | `0.05` (`0.05`) | `0/20` `[0.000, 0.168]` | `0` | `1/0/0/0` | `1 / 0 / 0` | `619` | `8,458` | `2` | `1,546 (0)` | `—` | `5.01M` |
| `rhythm_kernel, k=2` | `0.0` (`0`) | `20/20` `[0.832, 1.000]` | `60` | `100/60/280/940` | `0 / 220 / 0` | `500` | `380` | `434,620` | `80 (0)` | `369.55` | `33.98M` |
| `rhythm_kernel, k=2` | `0.0251` (`0.03765`) | `20/20` `[0.832, 1.000]` | `42` | `159/42/86/781` | `35 / 55 / 6` | `688` | `511` | `681,198` | `356 (0)` | `171.30` | `29.45M` |
| `rhythm_kernel, k=2` | `0.0267` (`0.04005`) | `20/20` `[0.832, 1.000]` | `40` | `162/40/77/669` | `36 / 60 / 15` | `722` | `501` | `655,375` | `352 (0)` | `160.31` | `28.91M` |
| `rhythm_kernel, k=2` | `0.0333` (`0.04995`) | `20/20` `[0.832, 1.000]` | `39` | `217/39/56/780` | `71 / 27 / 4` | `707` | `549` | `645,574` | `362 (0)` | `146.04` | `28.71M` |
| `rhythm_kernel, k=2` | `0.05` (`0.075`) | `16/20` `[0.563, 0.943]` | `29` | `184/29/48/431` | `83 / 31 / 4` | `721` | `680` | `603,996` | `432 (0)` | `132.56` | `26.34M` |
| `shared_tap_lfsr, k=2` | `0.0` (`0`) | `20/20` `[0.832, 1.000]` | `40` | `60/40/40/160` | `0 / 0 / 0` | `620` | `1,100` | `39,580` | `360 (0)` | `42.63` | `12.15M` |
| `shared_tap_lfsr, k=2` | `0.0251` (`0.03765`) | `20/20` `[0.832, 1.000]` | `21` | `41/21/21/160` | `0 / 0 / 0` | `864` | `1,506` | `134,512` | `672 (0)` | `63.55` | `15.76M` |
| `shared_tap_lfsr, k=2` | `0.0267` (`0.04005`) | `20/20` `[0.832, 1.000]` | `20` | `44/20/32/176` | `0 / 12 / 0` | `824` | `1,569` | `132,663` | `700 (0)` | `65.10` | `16.63M` |
| `shared_tap_lfsr, k=2` | `0.0333` (`0.04995`) | `20/20` `[0.832, 1.000]` | `22` | `43/22/26/164` | `0 / 4 / 0` | `866` | `1,561` | `131,005` | `688 (0)` | `62.67` | `15.81M` |
| `shared_tap_lfsr, k=2` | `0.05` (`0.075`) | `20/20` `[0.832, 1.000]` | `20` | `58/20/40/228` | `0 / 21 / 0` | `863` | `1,724` | `127,710` | `742 (0)` | `65.10` | `16.32M` |
| `spatial_ca_kernel, k=2` | `0.0` (`0`) | `20/20` `[0.832, 1.000]` | `20` | `60/20/100/240` | `0 / 80 / 0` | `660` | `2,020` | `5,480` | `1,120 (0)` | `31.45` | `22.80M` |
| `spatial_ca_kernel, k=2` | `0.0251` (`0.03765`) | `14/20` `[0.457, 0.881]` | `14` | `50/14/102/200` | `0 / 88 / 0` | `732` | `2,303` | `11,853` | `1,340 (0)` | `31.45` | `22.67M` |
| `spatial_ca_kernel, k=2` | `0.0267` (`0.04005`) | `10/20` `[0.272, 0.728]` | `10` | `37/10/78/148` | `0 / 68 / 0` | `721` | `2,284` | `12,823` | `1,346 (0)` | `31.45` | `22.26M` |
| `spatial_ca_kernel, k=2` | `0.0333` (`0.04995`) | `8/20` `[0.191, 0.639]` | `8` | `37/8/92/148` | `0 / 84 / 0` | `762` | `2,172` | `12,042` | `1,400 (0)` | `31.45` | `22.00M` |
| `spatial_ca_kernel, k=2` | `0.05` (`0.075`) | `0/20` `[0.000, 0.168]` | `0` | `6/0/20/20` | `1 / 20 / 0` | `740` | `2,077` | `7,172` | `1,492 (0)` | `—` | `20.74M` |

**Shared-source clustering (`Level2Composite` vs `spatial_ca_kernel` & `shared_tap_lfsr`):** `SpatialCA`, `SharedTapLfsr`, and `Level2Composite` share the same per-seed source trajectories. At `k=1` for `q > 0`, `CA=1, LF=1` is `0/20` everywhere (`q=0.0251` has `1` `CA`-only and `3` `LFSR`-only seeds; `q=0.0267, 0.0333` have `2` `LFSR`-only seeds; `q=0.05` has `0`), yielding `0/20` macro calls and `0/20` two-family composition. At `k=2`, `shared_tap_lfsr` promotes `20/20` at every `q`, so `Level2Composite:k2` splits cleanly into `CA=1, LF=1` vs `CA=0, LF=1`:

| `q` (`k=2`) | Cluster `CA=1, LF=1` (`n`, `calls`, `2fam`, `G4C.3`, `G4C.4`) | Cluster `CA=0, LF=1` (`n`, `calls`, `2fam`, `G4C.3`, `G4C.4`) |
| :---: | :---: | :---: |
| `0.0` | `n=20`: `20` calls, `20` `2fam`, `20` `G4C.3`, `20` `G4C.4` | `n=0` |
| `0.0251` | `n=14`: `14` calls, `14` `2fam`, `12` `G4C.3`, `12` `G4C.4` | `n=6`: `2` calls, `0` `2fam`, `0` `G4C.3`, `0` `G4C.4` |
| `0.0267` | `n=10`: `10` calls, `10` `2fam`, `9` `G4C.3`, `9` `G4C.4` | `n=10`: `4` calls, `0` `2fam`, `0` `G4C.3`, `0` `G4C.4` |
| `0.0333` | `n=8`: `8` calls, `8` `2fam`, `7` `G4C.3`, `7` `G4C.4` | `n=12`: `7` calls, `0` `2fam`, `0` `G4C.3`, `0` `G4C.4` |
| `0.05` | `n=0` | `n=20`: `7` calls, `0` `2fam`, `0` `G4C.3`, `0` `G4C.4` |

Thus **`two_family_composed` occurs on `100%` (`52/52`) of `CA=1, LF=1` seeds and `0%` (`0/48`) of `CA=0, LF=1` seeds**, and `G4C.3` / `G4C.4` succeed on `48/52` (`92.3%`) of the `CA=1, LF=1` cluster (`4` `pbl=F` losses).

---

## 3. Per-Family × Per-Width Target Funnel Curves (`k=1` and `k=2`, Separate)

### 3.1 Width `k = 1` (characterization only; 20 seeds per point)

| Task (`k=1`) | `q` (`ε_sym`) | `src_prom` (`A/B/both`) | `init_pal >= 1` | Macro `att / acc / calls` (`calls>=1` `[95% CP]`) | `pbl (T/F/N)` | `lock (A/B/C)` | `beat_ab` | `G4C.3` `[95% CP]` | `2fam / l2_p / G4C.4` | `k1_L2` (`reg<0 / dL>0`) | `G4C.5` |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| `RhythmRecomb:k1` | `0.0` | `20/-/20` | `20` | `12260 / 40 / 40` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `0` (`20/0`) | `20` |
| `RhythmRecomb:k1` | `0.0251` | `5/-/5` | `5` | `2164 / 1 / 1` (`1/20` `[0.00,0.25]`) | `0/1/19` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/1`) | `20` |
| `RhythmRecomb:k1` | `0.0267` | `5/-/5` | `5` | `2107 / 1 / 1` (`1/20` `[0.00,0.25]`) | `0/1/19` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/1`) | `20` |
| `RhythmRecomb:k1` | `0.0333` | `2/-/2` | `2` | `648 / 2 / 2` (`2/20` `[0.01,0.32]`) | `0/2/18` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/2`) | `20` |
| `RhythmRecomb:k1` | `0.05` | `0/-/0` | `0` | `0 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SharedTapLfsr:k1` | `0.0` | `20/-/20` | `20` | `16300 / 40 / 40` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `0` (`20/20`) | `20` |
| `SharedTapLfsr:k1` | `0.0251` | `3/-/3` | `3` | `1378 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SharedTapLfsr:k1` | `0.0267` | `2/-/2` | `2` | `1067 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SharedTapLfsr:k1` | `0.0333` | `2/-/2` | `2` | `986 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SharedTapLfsr:k1` | `0.05` | `0/-/0` | `0` | `0 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SpatialCA:k1` | `0.0` | `20/-/20` | `20` | `6000 / 20 / 20` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `0` (`20/20`) | `20` |
| `SpatialCA:k1` | `0.0251` | `1/-/1` | `1` | `383 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SpatialCA:k1` | `0.0267` | `0/-/0` | `0` | `0 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SpatialCA:k1` | `0.0333` | `0/-/0` | `0` | `0 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `SpatialCA:k1` | `0.05` | `0/-/0` | `0` | `0 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `Level2Comp:k1` | `0.0` | `20/20/20` | `20` | `45940 / 40 / 80` (`20/20` `[0.83,1.00]`) | `0/20/0` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `20/0/0` | `20` (`20/20`) | `20` |
| `Level2Comp:k1` | `0.0251` | `1/3/0` | `4` | `4247 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `Level2Comp:k1` | `0.0267` | `0/2/0` | `2` | `2157 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `Level2Comp:k1` | `0.0333` | `0/2/0` | `2` | `1994 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |
| `Level2Comp:k1` | `0.05` | `0/0/0` | `0` | `0 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `0` (`0/0`) | `20` |

*(At `k=1`, `RhythmRecomb:k1` macro calls occur only on seed index `14` at `q=0.0251` & `0.0267`, and `{10, 15}` at `q=0.0333`; all fail `post_binding_lock_result`.)*

### 3.2 Width `k = 2` (20 seeds per point; exploratory — no confirmatory gate verdicts)

| Task (`k=2`) | `q` (`ε_sym`) | `src_prom` (`A/B/both`) | Macro `att / acc / calls` (`calls>=1` `[95% CP]`) | `pbl (T/F/N)` | `lock (A/B/C)` | `beat_ab` | `G4C.3` `[95% CP]` | `2fam / l2_p / G4C.4` | `G4C.5` | Passing `G4C.3` Seed Offsets (`seed - 3500`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| `RhythmRecomb:k2` | `0.0` (`0`) | `20/-/20` | `7640 / 80 / 100` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `20` | `0..19` |
| `RhythmRecomb:k2` | `0.0251` (`0.03765`) | `20/-/20` | `14334 / 7 / 7` (`4/20` `[0.06,0.44]`) | `1/3/16` | `0/0/1` | `1` | `1/20` `[0.001,0.249]` | `0/1/0` | `20` | `5` *(calls: `3,5,16,19`)* |
| `RhythmRecomb:k2` | `0.0267` (`0.04005`) | `20/-/20` | `14451 / 4 / 4` (`3/20` `[0.03,0.38]`) | `0/3/17` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `20` | `—` *(calls: `5,16,19`)* |
| `RhythmRecomb:k2` | `0.0333` (`0.04995`) | `20/-/20` | `14004 / 4 / 4` (`3/20` `[0.03,0.38]`) | `1/2/17` | `0/0/1` | `1` | `1/20` `[0.001,0.249]` | `0/0/0` | `20` | `17` *(calls: `5,17,19`)* |
| `RhythmRecomb:k2` | `0.05` (`0.075`) | `16/-/16` | `10537 / 4 / 4` (`3/20` `[0.03,0.38]`) | `1/2/17` | `0/0/1` | `1` | `1/20` `[0.001,0.249]` | `0/0/0` | `20` | `4` *(calls: `2,4,17`)* |
| `SharedTapLfsr:k2` | `0.0` (`0`) | `20/-/20` | `12120 / 40 / 40` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `20` | `0..19` |
| `SharedTapLfsr:k2` | `0.0251` (`0.03765`) | `20/-/20` | `5556 / 39 / 43` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `20` | `0..19` |
| `SharedTapLfsr:k2` | `0.0267` (`0.04005`) | `20/-/20` | `5193 / 40 / 47` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `20` | `0..19` |
| `SharedTapLfsr:k2` | `0.0333` (`0.04995`) | `20/-/20` | `5969 / 39 / 43` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `20` | `0..19` |
| `SharedTapLfsr:k2` | `0.05` (`0.075`) | `20/-/20` | `5692 / 35 / 39` (`20/20` `[0.83,1.00]`) | `16/4/0` | `0/0/16` | `16` | `16/20` `[0.563,0.943]` | `0/0/0` | `20` | `0..5,7..12,14,15,17,19` *(fail: `6,13,16,18`)* |
| `SpatialCA:k2` | `0.0` (`0`) | `20/-/20` | `9820 / 20 / 20` (`20/20` `[0.83,1.00]`) | `20/0/0` | `20/20/20` | `20` | `20/20` `[0.832,1.000]` | `0/0/0` | `20` | `0..19` |
| `SpatialCA:k2` | `0.0251` (`0.03765`) | `14/-/14` | `7761 / 11 / 11` (`11/20` `[0.32,0.77]`) | `11/0/9` | `1/1/12` | `11` | `11/20` `[0.315,0.769]` | `0/0/0` | `20` | `3,5,9..17` *(+1 scratch lock)* |
| `SpatialCA:k2` | `0.0267` (`0.04005`) | `10/-/10` | `5864 / 9 / 9` (`9/20` `[0.23,0.68]`) | `9/0/11` | `2/2/10` | `9` | `9/20` `[0.231,0.685]` | `0/0/0` | `20` | `3..6,9,12,13,15,17` *(+1 scratch lock)* |
| `SpatialCA:k2` | `0.0333` (`0.04995`) | `8/-/8` | `4227 / 5 / 5` (`5/20` `[0.09,0.49]`) | `5/0/15` | `1/1/6` | `5` | `5/20` `[0.087,0.491]` | `0/0/0` | `20` | `0,3,7,10,17` *(+1 scratch lock)* |
| `SpatialCA:k2` | `0.05` (`0.075`) | `0/-/0` | `0 / 0 / 0` (`0/20` `[0.00,0.17]`) | `0/0/20` | `1/0/1` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `20` | `—` *(+1 scratch lock)* |
| `Level2Comp:k2` | `0.0` (`0`) | `20/20/20` | `20880 / 60 / 120` (`20/20` `[0.83,1.00]`) | `20/0/0` | `0/0/20` | `20` | `20/20` `[0.832,1.000]` | `20/20/20` | `20` | `0..19` |
| `Level2Comp:k2` | `0.0251` (`0.03765`) | `14/20/14` | `17524 / 42 / 84` (`16/20` `[0.56,0.94]`) | `12/4/4` | `0/0/12` | `12` | `12/20` `[0.361,0.809]` | `14/12/12` | `20` | `3,5,8..12,14..17,19` |
| `Level2Comp:k2` | `0.0267` (`0.04005`) | `10/20/10` | `16178 / 33 / 66` (`14/20` `[0.46,0.88]`) | `9/5/6` | `0/0/9` | `9` | `9/20` `[0.231,0.685]` | `10/9/9` | `20` | `3..6,9,11,12,15,17` |
| `Level2Comp:k2` | `0.0333` (`0.04995`) | `8/20/8` | `16999 / 31 / 59` (`15/20` `[0.51,0.91]`) | `7/8/5` | `0/0/7` | `7` | `7/20` `[0.154,0.592]` | `8/7/7` | `19` | `1,3,7,8,10,12,17` |
| `Level2Comp:k2` | `0.05` (`0.075`) | `0/20/0` | `14118 / 7 / 13` (`7/20` `[0.15,0.59]`) | `0/7/13` | `0/0/0` | `0` | `0/20` `[0.000,0.168]` | `0/0/0` | `18` | `—` |

---

## 4. Per-Arm (`A`, `B`, `C`) Raw Work, Binding Counters & Port Rejections

Across all `800` cases and all three arms, `sprout_blocked_max_nodes = 0`, `replay_budget_exhausted = 0`, `lag_horizon_bound = 0`, `ring_period_bound = 0`, and `Arm A` has `0` `sprout_budget_exhausted` and `0` `consolidation_budget_exhausted`. At `q=0`, `Arm C` reaches early lock and accumulates large counts of bounded per-check `eval_cap_exhausted` over the remaining horizon (`stage2_obs = 992` on `RhythmRecomb:k2` seed 0 at `q=0` vs `17` at `q=0.0251`); under `q > 0`, Gate-1 disagreement rejections prune candidates before Stage-2/3 evaluation. Every Arm-C target-port rejection at `q > 0` (`100%`) occurred after observed disagreement (`dis == tot`), dominated by `prediction_error` (`73%–99%`).

| Task | `q` | Mean Raw `A / B / C` (M) | `Arm B` `bex (ev/ep/su)` | `Arm C` `bex (ev/ep/su)` | `cand_trunc` (`A/B/C`) | `consol_exh` (`B/C`) | Arm C Target Port Rej `tot` (`pe` / `debt` / `mdl`) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :--- |
| `RhythmRecomb:k1` | `0.0` | `3.16 / 3.16 / 3.15` | `120 (120/0/0)` | `7920 (7920/0/0)` | `420 / 540 / 320` | `0 / 20` | `10,940` (`8,620` / `1,800` / `520`) |
| `RhythmRecomb:k1` | `0.0251` | `2.78 / 2.78 / 2.78` | `20 (16/4/0)` | `31 (24/7/0)` | `375 / 397 / 410` | `0 / 0` | `22,016` (`17,103` / `4,473` / `438`) |
| `RhythmRecomb:k1` | `0.0267` | `2.71 / 2.71 / 2.71` | `14 (12/2/0)` | `31 (25/6/0)` | `365 / 381 / 401` | `0 / 0` | `21,446` (`16,744` / `4,269` / `432`) |
| `RhythmRecomb:k1` | `0.0333` | `2.68 / 2.68 / 2.68` | `6 (4/2/0)` | `18 (10/8/0)` | `368 / 368 / 375` | `0 / 0` | `21,500` (`16,817` / `4,293` / `386`) |
| `RhythmRecomb:k1` | `0.05` | `2.77 / 2.76 / 2.76` | `6 (4/2/0)` | `6 (4/2/0)` | `380 / 379 / 379` | `0 / 0` | `22,218` (`17,492` / `4,328` / `396`) |
| `SharedTapLfsr:k1` | `0.0` | `3.23 / 3.23 / 3.22` | `80 (40/40/0)` | `25800 (25520/280/0)` | `420 / 560 / 340` | `0 / 20` | `1,940` (`1,240` / `460` / `240`) |
| `SharedTapLfsr:k1` | `0.0251` | `2.72 / 2.72 / 2.72` | `27 (20/7/0)` | `24 (20/4/0)` | `364 / 403 / 380` | `0 / 0` | `21,394` (`15,899` / `4,997` / `496`) |
| `SharedTapLfsr:k1` | `0.0267` | `2.75 / 2.75 / 2.75` | `28 (19/9/0)` | `18 (14/4/0)` | `363 / 403 / 375` | `0 / 0` | `21,381` (`15,948` / `4,943` / `488`) |
| `SharedTapLfsr:k1` | `0.0333` | `2.81 / 2.81 / 2.81` | `21 (19/2/0)` | `20 (12/8/0)` | `375 / 386 / 385` | `0 / 0` | `20,669` (`15,286` / `4,888` / `494`) |
| `SharedTapLfsr:k1` | `0.05` | `3.02 / 3.02 / 3.02` | `6 (4/2/0)` | `6 (4/2/0)` | `387 / 386 / 386` | `0 / 0` | `21,440` (`16,049` / `4,902` / `489`) |
| `SpatialCA:k1` | `0.0` | `1.81 / 1.81 / 1.81` | `160 (80/80/0)` | `5040 (680/4360/0)` | `320 / 360 / 300` | `0 / 0` | `1,300` (`820` / `360` / `120`) |
| `SpatialCA:k1` | `0.0251` | `2.43 / 2.43 / 2.43` | `44 (38/6/0)` | `7 (4/3/0)` | `359 / 397 / 363` | `0 / 0` | `22,471` (`17,763` / `3,674` / `1,031`) |
| `SpatialCA:k1` | `0.0267` | `2.54 / 2.54 / 2.54` | `42 (36/6/0)` | `4 (2/2/0)` | `372 / 417 / 373` | `0 / 0` | `22,668` (`17,843` / `3,774` / `1,047`) |
| `SpatialCA:k1` | `0.0333` | `2.49 / 2.49 / 2.49` | `23 (18/5/0)` | `6 (4/2/0)` | `367 / 384 / 369` | `0 / 0` | `22,796` (`17,862` / `3,983` / `948`) |
| `SpatialCA:k1` | `0.05` | `2.65 / 2.65 / 2.65` | `8 (6/2/0)` | `8 (6/2/0)` | `387 / 388 / 388` | `0 / 0` | `22,641` (`17,793` / `4,054` / `792`) |
| `Level2Comp:k1` | `0.0` | `4.41 / 4.41 / 4.41` | `380 (120/260/0)` | `9380 (9380/0/0)` | `740 / 740 / 680` | `0 / 40` | `21,740` (`16,840` / `3,280` / `1,620`) |
| `Level2Comp:k1` | `0.0251` | `5.32 / 5.31 / 5.32` | `49 (20/29/0)` | `33 (19/14/0)` | `772 / 858 / 830` | `0 / 0` | `64,899` (`54,774` / `8,565` / `1,554`) |
| `Level2Comp:k1` | `0.0267` | `5.29 / 5.29 / 5.29` | `46 (21/25/0)` | `23 (16/7/0)` | `766 / 855 / 798` | `0 / 0` | `65,607` (`55,605` / `8,429` / `1,567`) |
| `Level2Comp:k1` | `0.0333` | `5.67 / 5.67 / 5.67` | `22 (16/6/0)` | `36 (24/12/0)` | `800 / 834 / 820` | `0 / 0` | `65,674` (`55,755` / `8,336` / `1,577`) |
| `Level2Comp:k1` | `0.05` | `5.55 / 5.55 / 5.55` | `5 (4/1/0)` | `5 (4/1/0)` | `794 / 794 / 794` | `0 / 0` | `67,893` (`57,591` / `8,623` / `1,676`) |
| `RhythmRecomb:k2` | `0.0` | `12.97 / 12.95 / 12.94` | `1200 (1200/0/0)` | `22920 (22920/0/0)` | `600 / 780 / 200` | `0 / 0` | `7,840` (`6,400` / `760` / `620`) |
| `RhythmRecomb:k2` | `0.0251` | `9.98 / 9.85 / 9.81` | `45 (45/0/0)` | `68 (68/0/0)` | `585 / 756 / 720` | `0 / 0` | `9,490` (`8,030` / `493` / `921`) |
| `RhythmRecomb:k2` | `0.0267` | `10.50 / 10.35 / 10.16` | `43 (43/0/0)` | `57 (56/1/0)` | `619 / 788 / 759` | `0 / 0` | `9,435` (`8,027` / `465` / `898`) |
| `RhythmRecomb:k2` | `0.0333` | `9.93 / 9.80 / 9.77` | `44 (44/0/0)` | `55 (54/1/0)` | `589 / 761 / 733` | `0 / 0` | `11,583` (`10,064` / `529` / `944`) |
| `RhythmRecomb:k2` | `0.05` | `9.10 / 8.97 / 8.95` | `38 (37/1/0)` | `45 (44/1/0)` | `563 / 704 / 684` | `0 / 0` | `10,981` (`9,674` / `483` / `786`) |
| `SharedTapLfsr:k2` | `0.0` | `7.71 / 7.71 / 7.70` | `80 (80/0/0)` | `6960 (6760/200/0)` | `440 / 660 / 420` | `0 / 0` | `4,620` (`4,180` / `280` / `140`) |
| `SharedTapLfsr:k2` | `0.0251` | `7.09 / 7.09 / 6.87` | `59 (57/2/0)` | `184 (160/4/20)` | `418 / 622 / 389` | `0 / 0` | `6,358` (`5,662` / `369` / `310`) |
| `SharedTapLfsr:k2` | `0.0267` | `7.17 / 7.17 / 6.96` | `57 (55/2/0)` | `196 (165/1/30)` | `423 / 630 / 396` | `0 / 0` | `7,538` (`6,807` / `410` / `305`) |
| `SharedTapLfsr:k2` | `0.0333` | `7.27 / 7.25 / 7.04` | `46 (45/1/0)` | `166 (158/2/6)` | `428 / 630 / 402` | `0 / 0` | `8,175` (`7,399` / `431` / `328`) |
| `SharedTapLfsr:k2` | `0.05` | `6.87 / 6.87 / 6.68` | `47 (45/2/0)` | `153 (139/12/2)` | `402 / 595 / 447` | `0 / 0` | `14,560` (`13,389` / `786` / `373`) |
| `SpatialCA:k2` | `0.0` | `10.76 / 10.75 / 10.12` | `5440 (5440/0/0)` | `0 (0/0/0)` | `560 / 460 / 700` | `0 / 0` | `3,860` (`3,400` / `380` / `60`) |
| `SpatialCA:k2` | `0.0251` | `9.85 / 9.58 / 9.06` | `41 (41/0/0)` | `35 (32/3/0)` | `576 / 777 / 685` | `0 / 0` | `7,573` (`6,657` / `418` / `482`) |
| `SpatialCA:k2` | `0.0267` | `10.04 / 9.67 / 9.82` | `38 (36/2/0)` | `32 (28/4/0)` | `581 / 773 / 671` | `0 / 2` | `7,850` (`7,018` / `378` / `438`) |
| `SpatialCA:k2` | `0.0333` | `9.92 / 9.72 / 9.14` | `47 (43/4/0)` | `27 (23/4/0)` | `573 / 770 / 648` | `0 / 0` | `9,410` (`8,372` / `535` / `483`) |
| `SpatialCA:k2` | `0.05` | `9.11 / 8.98 / 9.00` | `59 (54/5/0)` | `2 (2/0/0)` | `587 / 757 / 587` | `0 / 1` | `14,001` (`12,740` / `751` / `487`) |
| `Level2Comp:k2` | `0.0` | `16.80 / 16.80 / 16.79` | `9220 (9220/0/0)` | `11460 (11460/0/0)` | `840 / 1200 / 680` | `0 / 20` | `7,980` (`7,880` / `100` / `0`) |
| `Level2Comp:k2` | `0.0251` | `16.62 / 16.59 / 16.58` | `83 (69/14/0)` | `416 (405/11/0)` | `855 / 1265 / 909` | `1 / 46` | `51,881` (`51,029` / `578` / `274`) |
| `Level2Comp:k2` | `0.0267` | `16.82 / 16.80 / 16.80` | `80 (69/11/0)` | `315 (313/2/0)` | `861 / 1285 / 1012` | `0 / 33` | `69,441` (`68,408` / `668` / `365`) |
| `Level2Comp:k2` | `0.0333` | `17.19 / 17.18 / 17.09` | `80 (71/9/0)` | `252 (235/17/0)` | `876 / 1275 / 1039` | `1 / 28` | `76,959` (`75,864` / `766` / `329`) |
| `Level2Comp:k2` | `0.05` | `16.41 / 16.41 / 16.32` | `87 (65/22/0)` | `88 (87/1/0)` | `841 / 1193 / 1254` | `0 / 0` | `113,876` (`112,598` / `902` / `375`) |

---

## 5. Exploratory Assessment: Transition Shape, `k=1` vs `k=2`, and Reactive Entropy

1. **`q = 0` control confirms zero baseline defect:** With `NoiseModel::None`, all 6 `(source_id, k)` sources promote `20/20`, all 8 target cells bind macros `20/20`, all 7 full-lock cells pass `G4C.3` `20/20`, `Level2Composite:k2` passes `G4C.4` `20/20`, and `Level2Composite:k1` passes the scoped `k=1` L2 partial-lock/MDL metric `20/20`.
2. **Matched `q` does not equate widths (`k=1` vs `k=2`):** At matched per-bit flip rates `q ∈ {0.0251, 0.0267, 0.0333, 0.05}`, `k=2` experiences **1.5× higher `ε_symbol`**, **`~1.7×` higher `H_ch`**, and **`~1.8×` higher `H_react,port`** (`0.6621–1.0505` bits/port vs `0.3718–0.5723` bits/port at `k=1`). Yet `k=1` collapses to `0/20` (`[0.000, 0.168]`) `G4C.3` on all 4 families at the smallest nonzero point (`q = 0.0251`, `H_react,port = 0.3718` bits), while `k=2` sustains `20/20` through `q = 0.0333` (`H_react,port = 0.8065` bits) and `16/20` at `q = 0.05` (`H_react,port = 1.0505` bits) on `SharedTapLfsr:k2`, plus `11/20 -> 9/20 -> 5/20` on `SpatialCA:k2` and `12/20 -> 9/20 -> 7/20` on `Level2Composite:k2`. Thus the `k=1` Noisy zero-transfer collapse is not explained by per-bit flip rate or reactive entropy magnitude; `k=1` fails even at `H_react,port = 0.3718` bits (`src_prom` drops `20 -> 5/3/1 -> 0`, and all `4` macro-bound `RhythmRecomb:k1` episodes fail post-binding lock).
3. **Three distinct `k=2` family-specific shapes (neither uniform across families nor monotone in `H_react,port` alone):**
   - **`RhythmRecombination:k2` (abrupt target-stage transition):** `rhythm_kernel` source promotion remains `20/20` through `q = 0.0333` (`16/20` at `q = 0.05`), yet target macro binding drops abruptly from `20/20` (`q = 0`) to `4/20, 3/20, 3/20, 3/20` (`q = 0.0251..0.05`) and `G4C.3` drops from `20/20` to `1/20, 0/20, 1/20, 1/20` (with `3/4, 3/3, 2/3, 2/3` of macro-bound cases failing post-binding lock). The transition occurs **below `q = 0.0251`** (`H_react,port = 0.6621` bits) at target binding/lock, not source promotion.
   - **`SpatialCA:k2` (gradual source-driven decline to zero at `q = 0.05`):** `spatial_ca_kernel` Gate-1 promotion falls `20/20 -> 14/20 -> 10/20 -> 8/20 -> 0/20` across `q = 0..0.05`. Target `G4C.3` tracks this (`20 -> 11 -> 9 -> 5 -> 0`), with **`100%` post-binding lock success** (`pbl = T` on `20/20, 11/11, 9/9, 5/5` macro-bound episodes) and modest binding attrition on promoted seeds (`0/20, 3/14, 1/10, 3/8`).
   - **`SharedTapLfsr:k2` (high plateau with mild `q = 0.05` lock attrition):** `20/20` source promotion and `20/20` target macro binding across all 5 `q` points, and `20/20` `G4C.3` up to `q = 0.0333` (`H_react,port = 0.8065` bits), stepping down only at `q = 0.05` (`ε_symbol = 0.075`, `H_react,port = 1.0505` bits) to `16/20` due to `4` `pbl = F` episodes. Notice `SharedTapLfsr:k2` is the only cell with Arm-C `surgery_cap_exhausted` (`20, 30, 6, 2` at `q > 0`).
   - **`Level2Composite:k2` (upstream `SpatialCA` gate + mild lock attrition):** `two_family_composed` is `100%` gated on `spatial_ca_kernel` promotion (`52/52` when `CA=1, LF=1`; `0/48` when `CA=0, LF=1`), and `G4C.4` reaches `20/20 -> 12/20 -> 9/20 -> 7/20 -> 0/20` (`48/52` inside `CA=1, LF=1`, with `4` `pbl=F` failures). `H_react,union` rises from `0.8046` bits (`q=0.0251`) to `1.2324` bits (`q=0.05`), where `CA=0, LF=1` leaves `0` two-family compositions.
