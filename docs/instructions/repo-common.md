# Project Guidelines

Read `.shared/ai/core/service-instructions.md`.
Read `.shared/ai/core/common-instructions.md`.

## Freedoms

- Backwards compatibility is **NOT** necessary.
- Breaking changes are allowed.
- The project prioritizes flexibility, performance and innovation over compatibility.
- No implementation or dependency is sacred; everything can be changed if necessary.
- Nothing depends on the contents of this repo being stable or fixed.
- If something needs cleaning up or refactoring to reduce future effort, do it.

## Repository Layout

- This is a pure Rust package repository.
- The crate/package project is configured by the repository-root `Cargo.toml`.
- Reusable package code belongs in `src/lib.rs` (and submodules under `src/`).
- Executable entry points belong in `src/main.rs` (or `src/bin/`).
- Integration tests belong in `tests/` and should import the package as `arkhe`.
- Put one-off developer utilities or scripts in `scripts/`.
- Keep build artifacts such as `target/` out of commits unless the repository explicitly tracks them.
- `GEMINI.md`, `CLAUDE.md` and `.github/copilot-instructions.md` are vendor entry files that point here; keep their shared text in sync.
- When acting in a [role](roles/README.md), also read its contract and your harness document.
  For instruction changes, follow the [authoring guide](README.md); never hand-edit generated shims.

## Scientific work

For work changing or evaluating Arkhe's model, parameters, experiments, gates, or scientific evidence,
read [Scientific Integrity & Research Rules](scientific-integrity.md). Role contracts say when this
applies; mechanical orchestration, monitoring, and infrastructure tasks do not require it.

## Rust Development

- Use the official Cargo toolchain (stable Rust) managed via `rustup`.
- Build and verify the project from the repository root with `cargo check` and `cargo build`.
- Declare runtime and development dependencies in `Cargo.toml`; do not add ad hoc dependency files.
- Keep the supported Rust edition, version (`rust-version`), and package metadata in `Cargo.toml` accurate.
- Follow standard code style and public APIs (`cargo fmt`, `cargo clippy`).
- Never hard-code, print, or commit credentials, API keys, tokens, or other secrets.

## User instructions

A direct instruction from the User overrides operational limits such as quota floors, dispatch steps and record-keeping. Apply
it, say which limit it replaced, and do not ask again. If a tool blocks it, name the exact setting the User must change. This
does not relax the Charter-Core Invariants in [scientific rules](scientific-integrity.md), Rule 7, or `.githooks`.

## Validation

- Run Rust tests with `cargo test`.
- Run linter checks with `cargo clippy --all-targets --all-features -- -D warnings`.
- Check formatting with `cargo fmt --check`.
- When changing packaging metadata or preparing for release, package the crate with:
  `cargo package`.
- Inspect the generated package archive in `target/package/` when packaging changes affect included files or binaries.
- Run focused checks for the files and behavior changed before running broader validation.
- Keep intentional Markdown exceptions narrow.
- Never bypass `.githooks` with `--no-verify`. Report any `*_FAIL` line from repository tooling
  verbatim to the Coordinator or User and stop.

## Dependencies

- Prefer well-established, maintained crates when a dependency is genuinely needed.
- Add every new dependency to the appropriate section of `Cargo.toml` and verify with `cargo check`.
- Avoid introducing a dependency for functionality that is small and clear to implement with the standard library.
