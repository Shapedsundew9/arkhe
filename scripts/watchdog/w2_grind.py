"""Failure-signature and token-cost aware W2 anti-grind detector."""

from __future__ import annotations

import hashlib
import re
from typing import Any

from .config import WatchdogConfig

STDOUT_HEADER_RE = re.compile(r"^----\s+(?P<name>\S+)\s+stdout\s+----\s*$", re.MULTILINE)
VOLATILE_THREAD_ID_RE = re.compile(r"\(\d{4,}\)")
VOLATILE_HEX_RE = re.compile(r"0x[0-9a-fA-F]{6,}")


def _normalize_panic_lines(block: str) -> tuple[str, str]:
    """Return (sig_hash, concise_preview) from a test's stdout failure block."""
    raw_lines = block.splitlines()
    # Anchor at the actual panic/assertion line so preceding println! diagnostic logs do not mask signature changes.
    panic_idx = next((i for i, ln in enumerate(raw_lines) if "panicked at" in ln), None)
    if panic_idx is not None:
        raw_lines = raw_lines[panic_idx:]

    kept: list[str] = []
    for raw in raw_lines:
        line = raw.strip()
        if not line:
            continue
        if line.startswith("note: run with `RUST_BACKTRACE"):
            continue
        if line.startswith("failures:"):
            break
        cleaned = VOLATILE_THREAD_ID_RE.sub("(<tid>)", line)
        cleaned = VOLATILE_HEX_RE.sub("0x<hex>", cleaned)
        kept.append(cleaned)
        if len(kept) >= 4:
            break
    if not kept:
        return "default", "failure"
    # Prefer assertion/error detail over generic thread header for preview
    preview_parts = [ln for ln in kept if not ln.startswith("thread '")] or kept
    preview = " | ".join(preview_parts[:2])[:80]
    digest = hashlib.sha1("\n".join(kept).encode("utf-8")).hexdigest()[:10]
    return digest, preview


def extract_test_failure_signatures(content: str, failed_tests: list[str]) -> dict[str, tuple[str, str]]:
    """Map each failed test name to (signature_hash, short_preview)."""
    blocks: dict[str, str] = {}
    matches = list(STDOUT_HEADER_RE.finditer(content))
    for idx, match in enumerate(matches):
        name = match.group("name")
        start = match.end()
        end = matches[idx + 1].start() if idx + 1 < len(matches) else len(content)
        blocks[name] = content[start:end]

    out: dict[str, tuple[str, str]] = {}
    for tname in failed_tests:
        block = blocks.get(tname)
        if block is None:
            # Fallback: try matching by short leaf test name if module path differs
            short = tname.split("::")[-1]
            for bname, btxt in blocks.items():
                if bname.endswith(short):
                    block = btxt
                    break
        if block:
            out[tname] = _normalize_panic_lines(block)
        else:
            out[tname] = ("default", "failure")
    return out


def ensure_worker_strike_state(ws: dict[str, Any]) -> dict[str, Any]:
    ws.setdefault("saw_edit", False)
    ws.setdefault("test_streaks", {})
    ws.setdefault("test_failures", {})
    ws.setdefault("compile_streak", 0)
    ws.setdefault("compactions", 0)
    return ws


def reset_worker_strikes(ws: dict[str, Any]) -> None:
    ws["saw_edit"] = False
    ws["test_streaks"] = {}
    ws["test_failures"] = {}
    ws["compile_streak"] = 0


def record_test_failures(
    *,
    ws: dict[str, Any],
    name: str,
    cid: str,
    step_idx: Any,
    failed_tests: list[str],
    scan_content: str,
    cum_unc: int,
    cum_out: int,
    cfg: WatchdogConfig,
    state: dict[str, Any],
    pending_alerts: dict[str, list[tuple[str, str]]],
) -> None:
    """Update signature+cost aware W2 failure state and queue candidate alerts for batch flush."""
    ensure_worker_strike_state(ws)
    sigs = extract_test_failure_signatures(scan_content, failed_tests[:5])
    had_edit = bool(ws.get("saw_edit"))
    failures: dict[str, dict[str, Any]] = ws["test_failures"]

    for tname in failed_tests[:5]:
        sig_hash, preview = sigs.get(tname, ("default", "failure"))
        entry = failures.get(tname)

        if entry is None:
            # First observed failure for this test is ALWAYS the diagnostic baseline (0 failed fix attempts),
            # even if the worker just edited files while authoring the feature/test.
            failures[tname] = {
                "last_sig": sig_hash,
                "last_preview": preview,
                "same_sig_attempts": 0,
                "total_fails": 1,
                "sig_first_unc": cum_unc,
                "sig_first_out": cum_out,
                "test_first_unc": cum_unc,
                "test_first_out": cum_out,
            }
            ws["test_streaks"][tname] = 0
            continue

        if not had_edit:
            # Re-running the test without an intervening edit is diagnostic confirmation, not a fix attempt.
            entry["last_sig"] = sig_hash
            entry["last_preview"] = preview
            continue

        entry["total_fails"] = int(entry.get("total_fails", 1)) + 1
        prev_sig = str(entry.get("last_sig") or "default")

        if sig_hash == prev_sig:
            attempts = int(entry.get("same_sig_attempts", 0)) + 1
            entry["same_sig_attempts"] = attempts
            ws["test_streaks"][tname] = attempts
            delta_unc = max(0, cum_unc - int(entry.get("sig_first_unc", cum_unc)))
            delta_out = max(0, cum_out - int(entry.get("sig_first_out", cum_out)))

            expensive_single = (
                attempts >= 1
                and (delta_unc >= cfg.w2_same_sig_token_unc or delta_out >= cfg.w2_same_sig_token_out)
            )
            if attempts >= 2 or expensive_single:
                reason = (
                    f"{attempts} same-signature fix attempts (+{delta_unc:,} unc, +{delta_out:,} out)"
                    if expensive_single and attempts == 1
                    else f"{attempts} failed fix attempts on identical signature"
                )
                akey = f"w2_test:{cid}:{tname}:{sig_hash}:{attempts}"
                if not state["alerted_keys"].get(akey):
                    msg = (
                        f"[W2_GRIND] {name} hit {reason} on `{tname}` "
                        f"(`{preview}`, step {step_idx}); halt & escalate to senior-scientist."
                    )
                    pending_alerts.setdefault(tname, []).append((akey, msg))
        else:
            # Failure signature changed -> worker made forward progress; reset same-signature streak!
            entry["last_sig"] = sig_hash
            entry["last_preview"] = preview
            entry["same_sig_attempts"] = 0
            entry["sig_first_unc"] = cum_unc
            entry["sig_first_out"] = cum_out
            ws["test_streaks"][tname] = 0

            total_fails = int(entry["total_fails"])
            total_unc = max(0, cum_unc - int(entry.get("test_first_unc", cum_unc)))
            if total_fails >= cfg.w2_thrash_fails and total_unc >= cfg.w2_thrash_token_unc:
                akey = f"w2_thrash:{cid}:{tname}:{total_fails}"
                if not state["alerted_keys"].get(akey):
                    msg = (
                        f"[W2_THRASH] {name} hit {total_fails} multi-signature failures (+{total_unc:,} unc) "
                        f"on `{tname}` (latest `{preview}`, step {step_idx}); halt & escalate to senior-scientist."
                    )
                    pending_alerts.setdefault(tname, []).append((akey, msg))

    if had_edit:
        ws["saw_edit"] = False


def record_test_pass(ws: dict[str, Any], pending_alerts: dict[str, list[tuple[str, str]]]) -> None:
    """Clear active test streaks and suppress any stale W2 alerts queued earlier in the same poll batch."""
    ensure_worker_strike_state(ws)
    ws["test_streaks"] = {}
    ws["test_failures"] = {}
    ws["compile_streak"] = 0
    pending_alerts.clear()


def flush_pending_w2_alerts(
    pending_alerts: dict[str, list[tuple[str, str]]],
    state: dict[str, Any],
    alerts_out: list[str],
) -> None:
    """Commit non-suppressed pending W2 alerts into alerted_keys and output list."""
    for entries in pending_alerts.values():
        for akey, msg in entries:
            if not state["alerted_keys"].get(akey):
                state["alerted_keys"][akey] = True
                alerts_out.append(msg)
