"""Quote-aware allowlist for the git commands a checkpoint-halted agent may still run (C).

Accepts ``git [-C <own worktree path>] <subcommand> ...`` segments joined by ``&&`` only. Anything the
tokenizer is unsure about (expansion, redirection, pipes, other separators, comments, newlines) is refused.
"""

from __future__ import annotations

from pathlib import Path

CHECKPOINT_GIT_SUBCOMMANDS = frozenset({"status", "diff", "log", "rev-parse", "branch", "show", "add", "commit"})
# `git commit` short options that consume the rest of their cluster as a value.
COMMIT_VALUE_SHORTS = frozenset("mFCctuS")
GLOB_CHARS = frozenset("*?[")


def split_and_chain(cmd: str) -> list[list[str]] | None:
    """Split into ``&&``-joined word lists the way bash would, or None when not certain."""
    if "`" in cmd or "$(" in cmd or any(c != "\t" and not c.isprintable() for c in cmd):
        return None
    segments: list[list[str]] = [[]]
    word: list[str] = []
    in_word = False
    unquoted: list[str] = []  # unquoted characters of the current word (brace/glob expansion checks)
    i, n = 0, len(cmd)

    def flush() -> bool:
        nonlocal in_word
        if not in_word:
            return True
        text, bare = "".join(word), "".join(unquoted)
        if "{" in bare and ("," in bare or ".." in bare):
            return False
        if text.startswith("-") and GLOB_CHARS & set(bare):
            return False
        segments[-1].append(text)
        word.clear()
        unquoted.clear()
        in_word = False
        return True

    while i < n:
        c = cmd[i]
        if c in " \t":
            if not flush():
                return None
        elif c == "&":
            if cmd[i + 1 : i + 2] != "&" or not flush() or not segments[-1]:
                return None
            segments.append([])
            i += 1
        elif c in "|;<>()$\\" or (c == "#" and not in_word):
            return None
        elif c == "'":
            end = cmd.find("'", i + 1)
            if end < 0:
                return None
            word.append(cmd[i + 1 : end])
            in_word, i = True, end
        elif c == '"':
            i += 1
            while i < n and cmd[i] != '"':
                if cmd[i] == "$":
                    return None
                if cmd[i] == "\\" and cmd[i + 1 : i + 2] in ('"', "\\", "$"):
                    i += 1
                word.append(cmd[i])
                i += 1
            if i >= n:
                return None
            in_word = True
        else:
            word.append(c)
            unquoted.append(c)
            in_word = True
        i += 1
    if not flush() or not segments[-1]:
        return None
    return segments


def _refused_option(sub: str, tok: str) -> bool:
    if tok.startswith("--"):
        flag = tok.split("=", 1)[0]
        # git accepts unambiguous abbreviations of long options.
        if len(flag) >= 6 and "--no-verify".startswith(flag):
            return True
        return len(flag) >= 5 and "--output".startswith(flag)  # writes a file, like a redirect
    if sub == "commit" and tok.startswith("-"):
        for ch in tok[1:]:
            if ch == "n":  # -n is --no-verify
                return True
            if ch in COMMIT_VALUE_SHORTS:
                break
    return False


def _segment_allowed(words: list[str], root: Path | None) -> bool:
    if len(words) < 2 or words[0] != "git":
        return False
    i, here = 1, root
    while i + 1 < len(words) and words[i] == "-C":
        target = words[i + 1]
        if root is None or here is None or not target or target.startswith("~") or GLOB_CHARS & set(target):
            return False
        here = (here / target).resolve()
        if here != root and root not in here.parents:
            return False
        i += 2
    if i >= len(words) or words[i] not in CHECKPOINT_GIT_SUBCOMMANDS:
        return False
    return not any(_refused_option(words[i], tok) for tok in words[i + 1 :])


def checkpoint_git_allowed(cmd: str, cwd: str) -> bool:
    """True when every ``&&`` segment is a permitted git command confined to the worktree ``cwd``."""
    segments = split_and_chain(cmd.strip())
    if not segments:
        return False
    try:
        root = Path(cwd).resolve() if cwd else None
        return all(_segment_allowed(words, root) for words in segments)
    except (OSError, RuntimeError, ValueError):
        return False
