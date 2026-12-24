#!/usr/bin/env python3
"""Delete stale Cargo build output from this repository's worktrees and cap the main debug build.

Runs from the Claude Code ``SessionStart`` hook (``--quiet``) and ``swarm_preflight.py --stage startup``.

* Linked worktrees (``git worktree list``, wherever they live): Cargo's output under ``target/`` goes once
  nothing in it has changed for ``--idle-hours``. Locked worktrees and any in use by a process are skipped.
* Main checkout: ``target/debug`` goes once it exceeds ``--max-debug-gb`` and no build is running.
  Nothing else under the main ``target/`` is ever touched.

Only names Cargo creates (``CARGO_ENTRIES``) are deleted: study data written under ``target/`` is kept and
reported. Worktrees themselves are never removed; clean, merged ones are listed for the User.
Cleanup is best effort, so problems print ``PRUNE_WARN`` and the exit code stays 0.
"""

from __future__ import annotations

import argparse
import contextlib
import fcntl
import fnmatch
import os
import shutil
import subprocess
import sys
import time
from collections.abc import Iterator
from dataclasses import dataclass, field
from pathlib import Path

DEFAULT_IDLE_HOURS = 24.0
DEFAULT_MAX_DEBUG_GB = 15.0
CARGO_ENTRIES = ("debug", "release", "package", "doc", "tmp", "flycheck*", ".rustc_info.json", "CACHEDIR.TAG")
# Deletion renames into this prefix first, so an interrupted run never leaves a half-deleted build
# directory behind; the next run removes the leftovers.
TRASH_PREFIX = ".pruned-"
BUILD_COMMANDS = {"cargo", "rustc", "rustdoc", "clippy-driver", "cargo-clippy"}
GB = 1e9


@dataclass(frozen=True)
class Worktree:
    path: Path
    locked: bool = False


@dataclass(frozen=True)
class Process:
    pid: int
    name: str
    cwd: str
    paths: tuple[str, ...]  # executable and open files
    cmdline: str


@dataclass
class Report:
    freed: int = 0
    lines: list[str] = field(default_factory=list)  # deletions and warnings; printed even with --quiet
    notes: list[str] = field(default_factory=list)  # why something was kept

    def warn(self, detail: str) -> None:
        self.lines.append(f"PRUNE_WARN {detail}")


def _git(root: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["git", "-C", str(root), *args], capture_output=True, text=True, check=False)


def list_worktrees(root: Path) -> list[Worktree]:
    """All worktrees of the repository, the main checkout first."""
    result = _git(root, "worktree", "list", "--porcelain")
    if result.returncode:
        raise RuntimeError(f"git worktree list failed: {result.stderr.strip()}")
    trees = []
    for block in result.stdout.strip().split("\n\n"):
        lines = block.splitlines()
        if lines and lines[0].startswith("worktree "):
            locked = any(line == "locked" or line.startswith("locked ") for line in lines)
            trees.append(Worktree(Path(lines[0].removeprefix("worktree ")), locked))
    return trees


def list_processes(proc: Path = Path("/proc")) -> list[Process] | None:
    """Every other visible process, or None where ``/proc`` is unavailable (then nothing is deleted)."""
    if not (proc / "self").exists():
        return None

    def link(path: Path) -> str:
        try:
            return os.readlink(path)
        except OSError:
            return ""

    found = []
    for entry in proc.iterdir():
        if not entry.name.isdigit() or int(entry.name) == os.getpid():
            continue
        try:
            name = (entry / "comm").read_text(errors="replace").strip()
            cmdline = (entry / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace")
        except OSError:
            continue  # exited meanwhile
        try:
            files = [link(fd) for fd in (entry / "fd").iterdir()]
        except OSError:
            files = []
        found.append(Process(int(entry.name), name, link(entry / "cwd"), (link(entry / "exe"), *files), cmdline))
    return found


def _inside(path: str, root: Path) -> bool:
    return path == str(root) or path.startswith(f"{root}/")


def worktree_user(tree: Path, processes: list[Process]) -> Process | None:
    """A process working in, running from, holding open or naming the worktree."""
    for proc in processes:
        if any(_inside(path, tree) for path in (proc.cwd, *proc.paths)):
            return proc
        if any(_inside(word, tree) for word in proc.cmdline.replace("=", " ").split()):
            return proc
    return None


def debug_user(main: Path, processes: list[Process]) -> Process | None:
    """A process using the main ``target/debug``, or a build started in the main checkout."""
    debug = main / "target" / "debug"
    for proc in processes:
        if any(_inside(path, debug) for path in (proc.cwd, *proc.paths)):
            return proc
        if proc.name in BUILD_COMMANDS and _inside(proc.cwd, main):
            return proc
    return None


def measure(paths: list[Path]) -> tuple[int, float]:
    """Disk bytes (hard links counted once) and newest modification time under ``paths``."""
    size, newest = 0, 0.0
    seen: set[tuple[int, int]] = set()
    stack = list(paths)
    while stack:
        path = stack.pop()
        try:
            stat = path.lstat()
            if path.is_dir() and not path.is_symlink():
                stack.extend(path.iterdir())
        except OSError:
            continue
        newest = max(newest, stat.st_mtime)
        if (stat.st_dev, stat.st_ino) not in seen:
            seen.add((stat.st_dev, stat.st_ino))
            size += stat.st_blocks * 512
    return size, newest


def delete(target: Path, entries: list[Path]) -> None:
    trash = target / f"{TRASH_PREFIX}{os.getpid()}"
    trash.mkdir(exist_ok=True)
    for entry in entries:
        entry.rename(trash / entry.name)
    shutil.rmtree(trash)


def _is_cargo_entry(path: Path) -> bool:
    return any(fnmatch.fnmatchcase(path.name, pattern) for pattern in CARGO_ENTRIES)


def _usable_target(tree: Path) -> Path | None:
    """``target/`` when it is a real directory with nothing tracked by git in it."""
    target = tree / "target"
    if target.is_symlink() or not target.is_dir():
        return None
    tracked = _git(tree, "ls-files", "--", "target")
    return target if tracked.returncode == 0 and not tracked.stdout.strip() else None


def _clear_leftovers(target: Path, dry_run: bool) -> None:
    if not dry_run:
        for old in target.glob(f"{TRASH_PREFIX}*"):
            shutil.rmtree(old)


def prune_worktree(tree: Worktree, processes: list[Process], *, idle_hours: float, now: float, dry_run: bool,
                   report: Report) -> None:
    target = _usable_target(tree.path)
    if target is None:
        return
    if tree.locked:
        report.notes.append(f"kept {target}: worktree is locked")
        return
    if user := worktree_user(tree.path, processes):
        report.notes.append(f"kept {target}: in use by {user.name} (pid {user.pid})")
        return
    _clear_leftovers(target, dry_run)
    children = sorted(target.iterdir())
    entries = [path for path in children if _is_cargo_entry(path)]
    others = [path.name for path in children if path not in entries and not path.name.startswith(TRASH_PREFIX)]
    if others:
        report.notes.append(f"kept {target}/{{{','.join(others)}}}: not Cargo build output")
    if not entries:
        return
    size, newest = measure(entries)
    idle = (now - newest) / 3600
    if idle < idle_hours:
        report.notes.append(f"kept {target}: {size / GB:.1f} GB, changed {max(idle, 0):.0f} h ago")
        return
    if not dry_run:
        delete(target, entries)
        with contextlib.suppress(OSError):
            target.rmdir()  # only when nothing else was in it
    report.freed += size
    report.lines.append(f"{'would delete' if dry_run else 'deleted'} {target}: {size / GB:.1f} GB, idle {idle:.0f} h")


def prune_main_debug(main: Path, processes: list[Process], *, max_debug_gb: float, dry_run: bool,
                     report: Report) -> None:
    target = _usable_target(main)
    if target is None:
        return
    _clear_leftovers(target, dry_run)
    debug = target / "debug"
    if debug.is_symlink() or not debug.is_dir():
        return
    size, _ = measure([debug])
    if size <= max_debug_gb * GB:
        report.notes.append(f"kept {debug}: {size / GB:.1f} GB, limit {max_debug_gb:g} GB")
        return
    if user := debug_user(main, processes):
        report.notes.append(f"kept {debug}: {size / GB:.1f} GB, in use by {user.name} (pid {user.pid})")
        return
    if not dry_run:
        delete(target, [debug])
    report.freed += size
    verb = "would delete" if dry_run else "deleted"
    report.lines.append(f"{verb} {debug}: {size / GB:.1f} GB, limit {max_debug_gb:g} GB")


def removable_worktrees(main: Path, trees: list[Worktree]) -> list[Path]:
    """Clean, unlocked worktrees whose every commit is on ``main``, as is or rebased."""
    found = []
    for tree in trees:
        if tree.locked or not tree.path.is_dir():
            continue
        status = _git(tree.path, "status", "--porcelain")
        head = _git(tree.path, "rev-parse", "HEAD")
        if status.returncode or status.stdout.strip() or head.returncode:
            continue
        cherry = _git(main, "cherry", "main", head.stdout.strip())
        if cherry.returncode == 0 and not any(line.startswith("+") for line in cherry.stdout.splitlines()):
            found.append(tree.path)
    return found


@contextlib.contextmanager
def _single_run(main: Path) -> Iterator[bool]:
    """Yield False when another session is already pruning this repository."""
    common = Path(_git(main, "rev-parse", "--path-format=absolute", "--git-common-dir").stdout.strip())
    with (common / "prune_build_artifacts.lock").open("w") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            yield False
            return
        yield True


def prune(root: Path, *, idle_hours: float = DEFAULT_IDLE_HOURS, max_debug_gb: float = DEFAULT_MAX_DEBUG_GB,
          dry_run: bool = False, now: float | None = None, processes: list[Process] | None = None) -> Report:
    """Prune the repository that ``root`` belongs to. Never raises: problems become ``PRUNE_WARN`` lines."""
    report = Report()
    now = time.time() if now is None else now
    try:
        main, *linked = list_worktrees(root)
        with _single_run(main.path) as acquired:
            if not acquired:
                report.notes.append("skipped: another prune is running")
                return report
            processes = list_processes() if processes is None else processes
            if processes is None:
                report.warn("skipped: cannot list processes, so builds in use can't be detected")
                return report
            for tree in linked:
                try:
                    prune_worktree(tree, processes, idle_hours=idle_hours, now=now, dry_run=dry_run, report=report)
                except OSError as exc:
                    report.warn(f"{tree.path}: {exc}")
            prune_main_debug(main.path, processes, max_debug_gb=max_debug_gb, dry_run=dry_run, report=report)
    except Exception as exc:  # noqa: BLE001 - cleanup must never block a session or a preflight
        report.warn(f"{type(exc).__name__}: {exc}")
    return report


def summary(report: Report) -> list[str]:
    """Deletions and warnings, with a total; empty when nothing happened."""
    if not report.freed:
        return report.lines
    return [*report.lines, f"PRUNE_OK {report.freed / GB:.1f} GB of stale build output"]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--idle-hours", type=float, default=DEFAULT_IDLE_HOURS)
    parser.add_argument("--max-debug-gb", type=float, default=DEFAULT_MAX_DEBUG_GB)
    parser.add_argument("--dry-run", action="store_true", help="report what would be deleted and delete nothing")
    parser.add_argument("--quiet", action="store_true", help="print only deletions and warnings")
    args = parser.parse_args(argv)
    report = prune(args.root, idle_hours=args.idle_hours, max_debug_gb=args.max_debug_gb, dry_run=args.dry_run)
    for line in summary(report):
        print(line)
    if args.quiet:
        return 0
    for note in report.notes:
        print(note)
    with contextlib.suppress(Exception):
        main_tree, *linked = list_worktrees(args.root)
        if removable := removable_worktrees(main_tree.path, linked):
            print(f"{len(removable)} clean, merged worktree(s) you can drop with `git worktree remove <path>`:")
            for path in removable:
                print(f"  {path}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
