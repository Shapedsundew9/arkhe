# Arkhe

Deterministic variable-width modular circuit simulator, ground-truth yardstick, compute-matched baseline harness, and online neurogenesis learner implementing the [Foundational Research Charter v3](docs/foundational_research_charter_v3.md).

**Status:** Milestones `M0`–`M5` are complete (`M5` `S4` approved under `DR #68`; [M5's `H9` attainment](docs/research_record.md#8-m5-variable--heterogeneous-width-scaling-h9-attainment-dr-6668) is recorded); `M6` (`H10`): `M6a` closed, `M6b` open ([`DR #73`](docs/decision_records.md#dr-73); [plan](docs/milestone_6_plan.md), [execution](docs/milestone_6_execution.md)). The milestone roadmap is in [Charter §7](docs/foundational_research_charter_v3.md#7-milestones), canonical parameters, bounds, and guardrails are in [docs/parameter_inventory.md](docs/parameter_inventory.md), sign-off records and derivations are in [docs/research_record.md](docs/research_record.md), and the two-level swarm escalation skills are in [.agents/skills/arkhe-orchestrator/SKILL.md](.agents/skills/arkhe-orchestrator/SKILL.md), [.agents/skills/arkhe-chief-scientist/SKILL.md](.agents/skills/arkhe-chief-scientist/SKILL.md), and [.agents/skills/arkhe-watchdog/SKILL.md](.agents/skills/arkhe-watchdog/SKILL.md).

## Overview

Arkhe provides a pure, reproducible Rust research platform over $\mathbb{Z}_{2^k}$ ($1 \le k \le 64$) with:

- **`substrate`**: Exact $\mathbb{Z}_{2^k}$ ring arithmetic, Level-0 primitives (`ADD`, `SUB`, `MUL`, `EQZ`, `SPLIT`, `DELAY`), Charter §2.5 structural invariant checks, scalar evaluator (`ScalarState`), and 64-lane bit-parallel evaluator (`BitParallel64State` at $k = 1$).
- **`structural`**: Coordinate-free graph editing over `substrate::Circuit`, metabolic reserves and retrograde sensitivity, state-preserving live surgery, causal-disjoint redundancy sprouting, wake/sleep counterfactual comparators, finite-ring residual diagnostics with progressive lag deepening, and verified local pass-through & ring-identity wake excision (`M3-E1` + `M3-E2`).
- **`env`**: Finite-state benchmark generators (`T1`, `T2`, `T2_MultiViewCoupled`, `T3b`, `T3c`), declared channel substitution & scheduled channel-fault noise (`NoiseModel`), an exact $\varepsilon$-machine solver ($C_\mu$, $h_\mu$, $L_{\text{sync}}$, scope & bounded MSP status), and **Reeds–Sloane** shift-register synthesis over $\mathbb{Z}_{2^k}$.
- **`metrics`**: Epistemic & boundary-null surprisal models ($\Delta E \equiv -\Delta L_{\text{null}}^{\text{epistemic}}$), Minimum Description Length ($L$) accounting, and standardised `Scorecard` manifests (with per-channel breakdowns) separating distributional log-loss, KT point-prediction residual loss, paired noise-oracle regret, and internal vs. boundary-lag state registers.
- **`baselines`**: Compute-matched prequential baseline harness (`RandomSearch`, `(1+λ) CGP`, `CTW`, `CrossChannelCtw`, BPTT `Rnn`, `ReedsSloane`, and certified small-circuit `Exhaustive` synthesis) over phase-exact sliding observation windows.
- **`harness`**: Shared task registry, oracle instrumentation, paired episode runners, and multi-bank execution.
- **`rng`, `config`, `stats`, and `verify_m*`**: Domain-separated portable `ChaCha8Rng` streams (`SeedBank`), TOML/JSON manifests with embedded `BuildProvenance`, regime-stratified per-task FWER (`StratifiedGateAudit`) with finite Option D `tail_metrics`, and M2a–M4c verification batteries. Registered suites are gated by `scripts/check_retained_baselines.py` against `docs/retained_baselines.json`.

## Project Structure

```text
.
├── .agents/              # generated role shims + instruction-authoring skill
├── .claude/              # generated Claude Code agents and skills
├── .devcontainer/
├── .github/              # Copilot entry file + generated agent shims
├── docs/
│   ├── archive/
│   │   ├── decision_records_m4c.md
│   │   ├── milestone_4b_plan.md
│   │   ├── milestone_4c_plan.md
│   │   ├── parameter_changelog_m2_m4c.md
│   │   ├── pre_m5_noisy_robustness_plan.md
│   │   └── wp4_disposition_memo.md
│   ├── evidence/
│   │   ├── m3_v2/
│   │   ├── m4a/
│   │   ├── m4b/
│   │   └── m4c/
│   ├── instructions/
│   │   ├── harness/          # per-harness primitive mappings
│   │   ├── roles/            # vendor-neutral agent role contracts
│   │   ├── README.md         # authoring guide for AI instructions
│   │   ├── agent_roles.json  # role → tier → per-harness model registry
│   │   ├── repo-common.md    # concise rules for all agents
│   │   └── scientific-integrity.md # scoped scientific invariants
│   ├── templates/
│   │   ├── blocker_report.md
│   │   └── milestone_plan_template.md
│   ├── decision_records.md
│   ├── foundational_research_charter_v3.md
│   ├── milestone_6_execution.md
│   ├── milestone_6_plan.md
│   ├── milestone_invariants.md
│   ├── parameter_inventory.md
│   ├── research_record.md
│   ├── retained_baselines.json
│   └── size_budgets.json
├── scripts/
│   ├── agent_roles.py
│   ├── binding_attribution.py
│   ├── binding_compare.py
│   ├── build.rs
│   ├── check_doc_links.py
│   ├── check_agent_instruction_architecture.py
│   ├── check_retained_baselines.py
│   ├── inspect_verify_json.py
│   ├── swarm_watchdog.py
│   ├── sync_agent_shims.py
│   ├── test_check_retained_baselines.py
│   ├── test_check_agent_instruction_architecture.py
│   ├── test_inspect_verify_json.py
│   └── test_swarm_watchdog.py
├── src/
│   ├── baselines/
│   ├── env/
│   ├── harness/
│   ├── metrics/
│   ├── structural/
│   ├── substrate/
│   ├── verify_m2a/
│   ├── verify_m2b/
│   ├── verify_m3/
│   ├── verify_m4a/
│   ├── verify_m4b/
│   ├── verify_m4c/
│   ├── config.rs
│   ├── lib.rs
│   ├── main.rs
│   ├── rng.rs
│   └── stats.rs
├── tests/
│   ├── fixtures/golden/
│   ├── cli.rs
│   ├── determinism.rs
│   ├── golden_traces.rs
│   ├── m2b_comparators.rs
│   ├── m3_free_riders.rs
│   ├── m4a_oracle.rs
│   ├── m4a_sleep.rs
│   ├── multi_channel_development.rs
│   ├── post-create.sh
│   └── regime_shift.rs
├── Cargo.toml
├── GEMINI.md
├── LICENSE
├── README.md
└── rust-toolchain.toml
```

## Getting Started

1. Ensure the stable Rust toolchain (`1.99.1+`, edition `2024`) is installed via [rustup](https://rustup.rs/).
2. Build the workspace in release mode:

```bash
cargo build --locked --release
```

1. Run the Milestone 2a cross-channel predictive coupling verification suite (`G2A.1`–`G2A.5`):

```bash
cargo run --locked --release -- verify-m2a --seed-offset 0 --seeds 20
cargo run --locked --release -- verify-m2a --banks 50 --seed-offset 20 --seeds 20
```

1. Run the Milestone 2b redundant derivations and counterfactual comparators suite (`G2B.1`–`G2B.5`):

```bash
cargo run --locked --release -- verify-m2b --seed-offset 0 --seeds 20
cargo run --locked --release -- verify-m2b --banks 50 --seed-offset 20 --seeds 20
cargo run --locked --release -- verify-m2b --seed-offset 20040 --seeds 20
```

1. Run the Milestone 3 free-rider resistance and verified local excision verification suite (`G3.1`–`G3.5b`):

```bash
cargo run --locked --release -- verify-m3 --seed-offset 0 --seeds 20
cargo run --locked --release -- verify-m3 --banks 50 --seed-offset 20 --seeds 20
cargo run --locked --release -- verify-m3 --banks 5 --seed-offset 20100 --seeds 20
```

1. Run the Milestone 4a wake–sleep internal falsification verification suite (`G4A.1`–`G4A.7`; confirmation `20200..=20299` passed, while `60000..=60099` is permanently closed unconditionally alongside prior holdouts, with durable `S3`/`S4` evidence archived in `docs/evidence/m4a/`):

```bash
cargo run --locked --release -- verify-m4a --seed-offset 0 --seeds 20
cargo run --locked --release -- verify-m4a --banks 10 --seed-offset 520 --seeds 20
cargo run --locked --release -- verify-m4a --banks 5 --seed-offset 20200 --seeds 20
```

1. Run the Milestone 4b theorem discovery and consolidation verification suite (`G4B.1`–`G4B.4b`; `20500..=20599` and `60100..=60199` are permanently closed unconditionally, with `S3`/`S4` evidence archived in `docs/evidence/m4b/`):

```bash
cargo run --locked --release -- verify-m4b --seed-offset 0 --seeds 20
cargo run --locked --release -- verify-m4b --banks 5 --seed-offset 2420 --seeds 20
```

1. Run the Milestone 4c cross-task transfer and Level-2 composition verification suite (`G4C.1`–`G4C.5`; `20600..=20699` and `60200..=60299` are permanently closed unconditionally, with `S3` evidence archived in `docs/evidence/m4c/`):

```bash
cargo run --locked --release -- verify-m4c --seed-offset 0 --seeds 20
cargo run --locked --release -- verify-m4c --banks 5 --seed-offset 3200 --seeds 20
```

1. Inspect analytical $\varepsilon$-machine and Reeds–Sloane ground-truth yardsticks for a generator:

```bash
cargo run --release -- yardstick --generator '{"kind":"T1_Alternating","a":0,"b":3}' --width 2 --epsilon 0.05
```

1. Execute a reproducible experiment from a TOML configuration file:

```bash
cargo run --release -- run --config path/to/experiment.toml --output path/to/report.json
```

Alternatively, install the binary locally to invoke `arkhe` directly:

```bash
cargo install --path .
arkhe --help
```

## Library Example

```rust
use arkhe::run;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run()
}
```

## Development

### Dev Container

The container image installs the Rust toolchain and components specified in `rust-toolchain.toml` during the Docker build, without self-updating rustup. Post-create setup checks the project (`cargo check`) without downloading toolchain updates.

If post-create setup previously failed, rerun it from the repository root:

```bash
bash .devcontainer/post-create.sh
```

To set your git identity in new containers, export `GIT_USER_NAME` and `GIT_USER_EMAIL` on the host where VS Code starts. Post-create setup copies each value into the container's global git config only when that setting is missing.

## Testing, Linting, and Packaging

Run unit and integration tests:

```bash
cargo test
```

Run Clippy across all targets and features with warnings denied:

```bash
cargo clippy --all-targets --all-features -- -D warnings
```

Check code formatting, documentation relative links/anchors, size budgets, and the retained-baseline regression gate (`golden_traces` plus `verify-m2a`, `verify-m2b`, `verify-m3`, `verify-m4a`, `verify-m4b`, and `verify-m4c` under `StratifiedGateAudit` against `docs/retained_baselines.json`, required clean before any `S3`/`S4` request):

```bash
cargo fmt --check
python3 scripts/check_doc_links.py
python3 scripts/check_size_budgets.py
python3 scripts/check_retained_baselines.py --require-clean
```

Check the container setup script with isolated mock commands:

```bash
bash tests/post-create.sh
```

Verify crate packaging metadata and archive contents:

```bash
cargo package --allow-dirty
```

## License

This project is licensed under the MIT License. See [LICENSE](LICENSE) for details.
