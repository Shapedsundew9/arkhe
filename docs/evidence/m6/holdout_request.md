# M6a holdout request to Level 2 (`S3`), 2026-12-25

**Asked:** a ruling on one `verify-m6` run on `60_400..=60_499`, `M6a` only (`C1`-`C3`, `G6.1`-`G6.4`). **Nothing is authorized until that ruling:** no seal, token, holdout run or seed range.

Governing ruling: `chief_verify_m6_holdout_readiness.md` ("the readiness ruling"). Files named without a path are in `scratchpad/m6/` (not committed).

## 1. Decisions needed

1. **Does the step 1 pass still stand?** The readiness ruling, section 3, says any path other than Markdown under `docs/` voids it. Between `F` = `283ac86` and `ce46d14`, `main` changed two such files: `.devcontainer/devcontainer.json` and `.shared/devcontainer/docker-compose.shared.yml`. Read literally, the pass is void.
   - What changed: environment variables passed to the container (`BOTBATTERY_WORKER_TOKEN`, `GIT_USER_NAME`, `GIT_USER_EMAIL`). Nothing in `src/`, `tests/`, `scripts/`, `Cargo.toml` or `Cargo.lock`.
   - The source digest, recomputed at `ce46d14`, is still `49534acca64442ae6adb32073ffa8212`. It covers `src/**/*.rs`, `Cargo.toml`, `Cargo.lock` and `scripts/build.rs`, so it could not have shown this drift. A text search found no reader of either file in `src/`, `tests/` or `scripts/`.
   - Options: (i) accept these two files by name and keep the pass; (ii) order a new strict pass and full `cargo test` on the current commit (the five suites whose times are on file took 3.2 h). **Level 1 recommends (i)**: the code that would run is identical. Level 1 cannot waive the rule.
2. **Is the owed verifier `m6-final-commit-verify` covered by step 1?** It was dispatched on 2026-12-25 at 11:50Z, was killed, and left no verdict or JSON. It was dispatched right after `283ac86` was committed, for condition 1, so step 1 appears to do the same work on the same commit. No brief for it was found, so its exact scope is not confirmed. It stays **owed** until you rule.
3. **Roles.** The draft brief names a fresh verifier as runner in the main checkout, a different fresh verifier as judge, and a third as seal auditor. Accepted? A worker cannot run it: workers run only in isolated worktrees.
4. **Archive form.** The confirmation JSON is 77 MB (2.3 MB with gzip). Proposed: commit `docs/evidence/m6/verify_m6_holdout_60400_60499.json` without `records`, `active_records` and `promotion_records` (about 0.43 MB on the confirmation; every gate, count and tail stays), and record the SHA-256 of the full file in the attainment summary. The cost: per-seed records then exist only in `scratchpad/m6/`. The alternative keeps them, as a committed `.json.gz`, but the evidence allowlist in the size-budget configuration must change.
5. **Is the count in section 4 checked enough?** Level 1 recomputed it independently of yours. No verifier has checked it.

## 2. Evidence

| Item | Result | File, SHA-256 |
| :--- | :--- | :--- |
| Step 1 on `283ac86`: full `cargo test` | PASS: 565 passed, 0 failed, 2 ignored | `handback_m6-63-step1.md`, `60a6216e0a0e8d2d1521d489b53355a92ed8ab000731bd88a246c1eea5a59d32` |
| Step 1: strict baselines | `passed: true`, golden traces pass, 0 excluded, clean tree | `retained_strict_283ac86.json`, `e12b7a4f1caf562557a83bb392340cafbc98929057345d49b69e0027f27df077` |
| Confirmation, `20_800..=20_899`, at `6c06db1`, clean tree | Passed, judged alone | `verify_m6_conf_s20800.json`, `4156c94cb65242295743e2431f5aca77c0c7b9da72ded109df42c73e3bc0f37e` |
| Its Clean and Noisy per-task tables and tail values | Copied from that JSON | `s3_conf_tables.txt`, `13cc868538d0daa144dc9a365fe2532f1b56b49d3d9979679ffd04da7aec625b` |
| `inspect_verify_json.py --tails`, run on both JSON files | Confirmation: `ALL_FINITE`, 99 cells, 805 values, 0 missing keys. Baselines: 7 of 7 suites pass | - |

Per-task rates in the confirmation, all passed: Clean (target 0.95) `C2` `k1`, `k2` and `C3` `k1`, `k2`, 100/100 each. Noisy (target 0.85) `C3` `k1` 0.025, 79/79, and `k2` 0.01, 63/63. `G6.3a` has no Noisy rate stratum. **The four Clean rates carry the limit of section 4.**

**Record gaps, unchanged:** the original verifier reports for `9c1b37f`, `c7ce6ac` and `21e4e3b` are not on file; `verifier_reports_record.md` was written after the fact. The confirmation's exit code is inferred, and its seal has no audit report. The first development run failed `G6.1` and stays on record (71.23).

## 3. Draft brief and condition 5

`brief_verify_m6_holdout_DRAFT.md` has the five edits of the readiness ruling, section 7, and the roles above. Two findings from the edit:

- **Preflight is no backstop.** It checks `requires-auth` only for worker briefs. With a verifier as runner it would not refuse the draft. Only the ruling and the brief's own checks protect the bank.
- The brief now forces a rebuild and checks that the binary contains the current commit hash. A stale hash would fail the provenance test after the bank was spent.

**Condition 5:** three gated verdicts read `X`: `G6.1` and `G6.2a` for exact integrity checks, `G6.3a` for one value that must be present and has no bound. None compares `I` with `X`. The gap to `X` is confounded by masking and supports no claim.

## 4. Distinct outcomes per gated cell and arm

From the saved development files only: `verify_m6_dev_s5200_rerun.json` and `verify_m6_dev_s5300.json`, 100 seeds each, both at `5beeb21`. Step 1 holds no `verify-m6` cell, so it neither supports nor changes these counts. The two files are combined only to count repeats, not to judge a gate.

| Cell | Gate role | `I`: 5200 / 5300 / both | `I-Rand`, both | `P-S(S-A)`, both | Eligible seeds, `I`, of 200 |
| :--- | :--- | ---: | ---: | ---: | ---: |
| `C1` `k1` Clean | `G6.3a` superiority, `G6.3b` | 39 / 37 / 54 | 138 | 78 | 163 |
| `C1` `k2` Clean | `G6.3a` superiority | 30 / 42 / 56 | 96 | 65 | 192 |
| **`C2` `k1` Clean** | `G6.3a`, `G6.3b` | **1 / 1 / 1** | 26 | 37 | 200 |
| **`C2` `k2` Clean** | `G6.3a`, `G6.3b` | **1 / 1 / 1** | 27 | 33 | 200 |
| `C2` `k1` 0.01 | `G6.3a` superiority, `G6.3b` | 99 / 98 / 195 | 199 | 190 | 160 |
| `C2` `k1` 0.025 | `G6.3b` | 98 / 99 / 194 | 198 | 189 | 155 |
| `C2` `k2` 0.01 | `G6.3b` | 100 / 100 / 200 | 200 | 194 | 142 |
| **`C3` `k1` Clean** | `G6.4` | **1 / 1 / 1** | 18 | **1** | 200 |
| **`C3` `k2` Clean** | `G6.4` | **1 / 1 / 1** | 7 | **1** | 200 |
| `C3` `k1` 0.025 | `G6.4` | 100 / 100 / 199 | 200 | 173 | 155 |
| `C3` `k2` 0.01 | `G6.4` | 100 / 100 / 200 | 200 | 194 | 142 |

`G6.1` and `G6.2a` are integrity checks on all 27 cells and are not tabulated.

**Fields compared, `I` and `I-Rand` (11):** `t_lock_trigger`, `first_probe_tick`, `interventional_ticks`, `refutations`, `corroborations`, `l_eval_causal`, `l_eval_passive`, `final_sensitive_to_a`, `true_mechanism_recovered`, `refutation_count`, `eligible`. **`P-S(S-A)` (6):** `t_lock_trigger`, the two `l_eval` values, the two mechanism flags and `refutation_count`. Counts depend on the fields chosen: numbers above 1 describe variety, not a number of independent cases.

**Against the readiness ruling, section 8:**

- Confirmed: one outcome of arm `I` in all 200 seeds, in the four bold cells.
- **Corrected:** in `C2` `k1` the saved arm record is not identical apart from seed and time. `refuted_cones[0].replay.do_matches` takes 36 values. The outcome is still one.
- **Added:** in both `C3` Clean cells the comparator `P-S(S-A)` also gives one outcome, so each `G6.4` Clean non-inferiority comparison repeats one pair.
- Not reproduced: the Noisy counts 182, 165 and 173 (here 195, 199 and 200), and the random-arm range 5 to 28 (here 7 to 27). The ruling does not list its 11 fields, so a different field set may explain this. All are far from 1.

**What the holdout can still show**

- **In the four bold cells:** whether that one outcome recurs on seeds never used before. 100/100 there is one outcome repeated, **not 100 independent cases**. The printed 99% lower bound (0.955) and the planning figures of 71.14 and 71.18 assume independent seeds, so they do not apply. A failure would still be informative.
- **`C2` Clean paired tests:** arm `I` is constant, so all variation between pairs comes from the comparator arm.
- **In the other gated cells:** outcomes differ between seeds, so new seeds are new tests. They carry the limits of 71.18, 71.19 and 71.24.

## 5. Not claimed

No cause is named for the repeated outcome. `G6.2` and `G6.2b` are not called passed. No claim of H10 under noise. A holdout pass would not be `S4`. No test, seed range or `verify-*` command was run for this request.
