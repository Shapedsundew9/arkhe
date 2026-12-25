from __future__ import annotations

import re
import subprocess
import tomllib
from pathlib import Path
from typing import Any

from . import REPO_ROOT, ValidationError

FNV1A_128_OFFSET_BASIS = 0x6C62272E07BB014262B821756295C58D
FNV1A_128_PRIME = 0x0000000001000000000000000000013B
FNV1A_128_MASK = (1 << 128) - 1

def fnv1a_128_hex(data: bytes) -> str:
    """Compute the 128-bit FNV-1a lowercase hex digest matching `scripts/build.rs`."""
    h = FNV1A_128_OFFSET_BASIS
    for b in data:
        h ^= b
        h = (h * FNV1A_128_PRIME) & FNV1A_128_MASK
    return f"{h:032x}"


def _collect_rust_sources(root: Path, directory: Path, files: list[Path]) -> None:
    if not directory.is_dir():
        return
    for entry in directory.iterdir():
        if entry.is_dir():
            _collect_rust_sources(root, entry, files)
        elif entry.suffix == ".rs":
            files.append(entry.relative_to(root))


def source_tree_fnv1a128(repo_root: Path = REPO_ROOT) -> str:
    """Compute the canonical source-tree FNV-1a-128 digest matching `scripts/build.rs`."""
    paths = [
        Path("Cargo.toml"),
        Path("Cargo.lock"),
        Path("scripts/build.rs"),
    ]
    _collect_rust_sources(repo_root, repo_root / "src", paths)
    # Match Rust `PathBuf::cmp` (component-wise lexicographical order).
    paths.sort(key=lambda p: p.parts)

    buf = bytearray()
    for rel in paths:
        full_path = repo_root / rel
        if not full_path.is_file():
            raise ValidationError(f"Missing source-tree hash input: {full_path}")
        buf.extend(rel.as_posix().encode("utf-8"))
        buf.append(0)
        buf.extend(full_path.read_bytes())
        buf.append(0)
    return fnv1a_128_hex(bytes(buf))


def cargo_lock_fnv1a128(repo_root: Path = REPO_ROOT) -> str:
    """Compute the `Cargo.lock` FNV-1a-128 digest matching `scripts/build.rs`."""
    lock_path = repo_root / "Cargo.lock"
    if not lock_path.is_file():
        return "unavailable"
    return fnv1a_128_hex(lock_path.read_bytes())


def pinned_rustc_channel(repo_root: Path = REPO_ROOT) -> str:
    """Read the exact `X.Y.Z` compiler pin from `rust-toolchain.toml`."""
    path = repo_root / "rust-toolchain.toml"
    try:
        channel = tomllib.loads(path.read_text(encoding="utf-8"))["toolchain"]["channel"]
    except (OSError, tomllib.TOMLDecodeError, KeyError, TypeError) as exc:
        raise ValidationError(f"Failed to read toolchain.channel from {path}: {exc!r}") from exc
    if not isinstance(channel, str) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", channel):
        raise ValidationError(f"toolchain.channel in {path} must be an exact X.Y.Z pin, got {channel!r}")
    return channel


def collect_live_provenance(repo_root: Path = REPO_ROOT) -> dict[str, Any]:
    """Capture live git revision, worktree cleanliness, source/lock digests and compiler pin."""
    sha_proc = subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=repo_root,
        capture_output=True,
        text=True,
    )
    if sha_proc.returncode != 0 or not sha_proc.stdout.strip():
        raise ValidationError(
            f"Failed to read git HEAD in {repo_root}: {sha_proc.stderr.strip()}"
        )

    status_proc = subprocess.run(
        ["git", "status", "--porcelain"],
        cwd=repo_root,
        capture_output=True,
        text=True,
    )
    if status_proc.returncode != 0:
        raise ValidationError(
            f"Failed to read git status in {repo_root}: {status_proc.stderr.strip()}"
        )

    return {
        "git_commit_sha": sha_proc.stdout.strip(),
        "git_dirty": bool(status_proc.stdout.strip()),
        "source_tree_fnv1a128": source_tree_fnv1a128(repo_root),
        "cargo_lock_fnv1a128": cargo_lock_fnv1a128(repo_root),
        "rustc_pin": pinned_rustc_channel(repo_root),
    }


def _validate_provenance(
    suite_name: str,
    provenance: Any,
    require_clean: bool,
    expected_provenance: dict[str, Any] | None,
    errors: list[str],
) -> None:
    # R-G4 / DR #58: limit-relaxation study runs are non-confirmatory and never acceptance evidence.
    if isinstance(provenance, dict) and provenance.get("study_overrides") is not None:
        errors.append(
            f"{suite_name}: provenance.study_overrides is set "
            f"({provenance.get('study_overrides')!r}); R-G4 study runs are non-confirmatory "
            "and are rejected as acceptance evidence"
        )
    if require_clean:
        if expected_provenance is None:
            errors.append(
                f"{suite_name}: expected_provenance is required under --require-clean"
            )
            return
        if expected_provenance.get("git_dirty") is not False:
            errors.append(
                f"{suite_name}: live worktree must be clean under --require-clean "
                f"(git_dirty={expected_provenance.get('git_dirty')!r})"
            )
        if not isinstance(provenance, dict):
            errors.append(f"{suite_name}: provenance must be a dict under --require-clean")
            return
        if provenance.get("git_dirty") is not False:
            errors.append(
                f"{suite_name}: provenance.git_dirty must be False under --require-clean, "
                f"got {provenance.get('git_dirty')!r}"
            )
    elif provenance is not None and not isinstance(provenance, dict):
        errors.append(f"{suite_name}: provenance must be a dict when present")
        return

    if expected_provenance is not None:
        if not isinstance(provenance, dict):
            errors.append(
                f"{suite_name}: provenance missing or invalid when binding against live tree "
                "(stale or malformed binary — rerun with --rebuild)"
            )
            return
        for key in ("git_commit_sha", "source_tree_fnv1a128", "cargo_lock_fnv1a128"):
            expected_val = expected_provenance.get(key)
            actual_val = provenance.get(key)
            if not isinstance(expected_val, str) or not expected_val:
                errors.append(
                    f"{suite_name}: expected_provenance[{key!r}] must be a non-empty str"
                )
            elif actual_val != expected_val:
                errors.append(
                    f"{suite_name}: stale binary or revision mismatch for provenance.{key} "
                    f"(report={actual_val!r}, live={expected_val!r}; "
                    f"rerun with --rebuild or run 'cargo build --release --locked')"
                )
        pin = expected_provenance.get("rustc_pin")
        version = provenance.get("rustc_version")
        if not isinstance(pin, str) or not pin:
            errors.append(
                f"{suite_name}: expected_provenance['rustc_pin'] must be a non-empty str "
                f"(report rustc_version={version!r}, pin={pin!r})"
            )
        elif not isinstance(version, str) or version.split()[:2] != ["rustc", pin]:
            errors.append(
                f"{suite_name}: compiler mismatch for provenance.rustc_version "
                f"(report={version!r}, pinned=rustc {pin}; rerun with --rebuild)"
            )
