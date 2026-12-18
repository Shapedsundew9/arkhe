#!/usr/bin/env python3
"""Deterministically seed a local .codegraph/codegraph.db in a worktree or clone."""

from __future__ import annotations

import argparse
import os
import sqlite3
import subprocess
import sys
from pathlib import Path
from typing import Callable


Runner = Callable[[list[str], Path], subprocess.CompletedProcess[str]]


def run_command(command: list[str], cwd: Path) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(command, cwd=cwd, capture_output=True, text=True, check=False)
    except OSError as exc:
        return subprocess.CompletedProcess(command, 127, "", str(exc))


def discover_main_repo(worktree: Path, runner: Runner = run_command) -> Path | None:
    """Return the main repository root for a git worktree, or None if unavailable."""
    res = runner(["git", "rev-parse", "--git-common-dir"], worktree)
    if res.returncode != 0 or not res.stdout.strip():
        return None
    raw = Path(res.stdout.strip())
    common_dir = raw.resolve() if raw.is_absolute() else (worktree / raw).resolve()
    return common_dir.parent


def _cleanup_db_files(db_path: Path) -> None:
    for suffix in ("", "-wal", "-shm"):
        candidate = Path(f"{db_path}{suffix}")
        try:
            candidate.unlink()
        except FileNotFoundError:
            pass


def _backup_sqlite_db(src_db: Path, dst_db: Path) -> None:
    """Copy a live WAL-mode SQLite DB safely via SQLite's online backup API."""
    tmp_db = dst_db.parent / f".{dst_db.name}.seed.{os.getpid()}.tmp"
    src_con: sqlite3.Connection | None = None
    dst_con: sqlite3.Connection | None = None
    try:
        src_con = sqlite3.connect(f"file:{src_db}?mode=ro", uri=True, timeout=10.0)
        dst_con = sqlite3.connect(str(tmp_db), timeout=10.0)
        src_con.backup(dst_con)
        dst_con.close()
        dst_con = None
        src_con.close()
        src_con = None
        os.replace(tmp_db, dst_db)
    finally:
        if dst_con is not None:
            dst_con.close()
        if src_con is not None:
            src_con.close()
        if tmp_db.exists():
            try:
                tmp_db.unlink()
            except OSError:
                pass


def seed_worktree_codegraph(
    worktree: Path,
    source_repo: Path | None = None,
    *,
    runner: Runner = run_command,
    allow_init_fallback: bool = True,
) -> tuple[bool, str]:
    """Ensure ``worktree/.codegraph/codegraph.db`` exists and is synced cleanly.

    Uses SQLite online backup from ``source_repo/.codegraph/codegraph.db`` (~0.15s)
    followed by ``codegraph sync -q`` (~0.4s), preserving any tracked
    ``.codegraph/.gitignore`` so ``git status`` stays completely clean.
    """
    wt = worktree.resolve()
    cg_dir = wt / ".codegraph"
    dst_db = cg_dir / "codegraph.db"
    if dst_db.is_file():
        return True, "already_present"

    src_root = source_repo.resolve() if source_repo is not None else discover_main_repo(wt, runner)
    if src_root is not None and wt == src_root:
        return True, "main_repo"

    had_gitignore = (cg_dir / ".gitignore").exists()
    cg_dir.mkdir(parents=True, exist_ok=True)
    if not had_gitignore:
        # Local-only self-ignoring .gitignore keeps `git status` clean in repos
        # that do not track `.codegraph/.gitignore`.
        (cg_dir / ".gitignore").write_text("*\n", encoding="utf-8")

    src_db = (src_root / ".codegraph" / "codegraph.db") if src_root is not None else None
    backup_err: str | None = None
    if src_db is not None and src_db.is_file():
        try:
            _backup_sqlite_db(src_db, dst_db)
            sync = runner(["codegraph", "sync", "-q", str(wt)], wt)
            if sync.returncode == 0:
                return True, "seeded_and_synced"
            backup_err = (sync.stderr or sync.stdout).strip() or f"sync exit={sync.returncode}"
            _cleanup_db_files(dst_db)
        except (sqlite3.Error, OSError) as exc:
            backup_err = str(exc)
            _cleanup_db_files(dst_db)

    if not allow_init_fallback:
        return False, backup_err or f"source db missing at {src_db}"

    init_cmd = ["codegraph", "init", "--yes"]
    if not had_gitignore:
        init_cmd.append("--local-only")
    init_cmd.append(str(wt))
    init = runner(init_cmd, wt)
    if init.returncode == 0:
        return True, "initialized_fresh"
    init_err = (init.stderr or init.stdout).strip() or f"init exit={init.returncode}"
    detail = f"seed failed ({backup_err}); init failed ({init_err})" if backup_err else init_err
    return False, detail


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--worktree", type=Path, default=Path.cwd(), help="Target worktree or clone root")
    parser.add_argument("--source-repo", type=Path, help="Main repository root containing .codegraph/codegraph.db")
    parser.add_argument("--no-init-fallback", action="store_true", help="Do not fall back to `codegraph init`")
    parser.add_argument("-q", "--quiet", action="store_true", help="Suppress OK status output")
    args = parser.parse_args(argv)

    ok, detail = seed_worktree_codegraph(
        args.worktree,
        args.source_repo,
        allow_init_fallback=not args.no_init_fallback,
    )
    if not ok:
        print(f"CODEGRAPH_SEED_FAIL {detail}", file=sys.stderr)
        return 1
    if not args.quiet:
        print(f"CODEGRAPH_SEED_OK {detail}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
