"""Board message hygiene (W1, W7, SWARM_DONE) and member/429 checks."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

import agent_roles
from swarm_common import load_json_file

from .config import (
    ERR_429_RE,
    MENTION_RE,
    RETAINED_JSON_RE,
    S3_S4_REQUEST_RE,
    SWARM_DONE_LINE1_RE,
    CheckResult,
    WatchdogConfig,
    is_chief_scientist,
    is_coordinator,
    is_monitor,
    is_scientific_role,
    is_senior_scientist,
    is_verifier,
    parse_duration_hms,
)
from .w2_grind import reset_worker_strikes


def find_midbody_mentions(text: str, live_names: set[str], author: str) -> list[str]:
    """Return any live member names mentioned outside line-1 leading address prefix."""
    lines = text.splitlines()
    if not lines:
        return []
    line1 = lines[0].lstrip()
    idx = 0
    while idx < len(line1):
        m = re.match(r"^@[a-z0-9][a-z0-9_-]{0,23}\b\s*", line1[idx:])
        if not m:
            break
        idx += m.end()
    remainder = line1[idx:] + ("\n" + "\n".join(lines[1:]) if len(lines) > 1 else "")
    found: list[str] = []
    for match in MENTION_RE.finditer(remainder):
        target = match.group(1)
        if target in live_names and target != author and target not in found:
            found.append(target)
    return found


def scan_board_messages(
    *,
    board_path: Path,
    live_members: dict[str, dict[str, Any]],
    cfg: WatchdogConfig,
    state: dict[str, Any],
    res: CheckResult,
    init_only: bool,
) -> int:
    """Scan new board.jsonl rows for SWARM_DONE, W1 hygiene, W7 evidence, and strike resets."""
    live_names = set(live_members.keys())
    new_board_msgs: list[dict[str, Any]] = []
    last_seq = int(state.get("last_board_seq", 0))
    highest_seq = last_seq
    if board_path.exists():
        for raw_line in board_path.read_text(encoding="utf-8", errors="replace").splitlines():
            raw_line = raw_line.strip()
            if not raw_line:
                continue
            try:
                row = json.loads(raw_line)
            except json.JSONDecodeError:
                continue
            seq = int(row.get("seq", 0))
            if seq > highest_seq:
                highest_seq = seq
            if seq > last_seq:
                new_board_msgs.append(row)
    res.board_head = highest_seq
    state["last_board_seq"] = highest_seq

    auth_tokens: set[str] = set(state.get("authorized_tokens") or [])
    for msg in new_board_msgs:
        author = str(msg.get("agent") or "")
        text = str(msg.get("text") or "")
        seq = int(msg.get("seq", 0))
        low = text.lower()
        line1 = text.splitlines()[0].lstrip() if text.splitlines() else ""
        line1_low = line1.lower()
        blen = len(text.encode("utf-8"))

        if is_coordinator(author) and SWARM_DONE_LINE1_RE.search(line1):
            res.swarm_done = True
        if is_coordinator(author) or is_scientific_role(author):
            for kw in (
                "golden_traces",
                "allow_with_flag",
                "holdout_banks",
                "seal ",
                "closeout",
                "tests/m4a",
                "size-budget",
            ):
                if kw in low:
                    auth_tokens.add(kw.strip())
            if "[quota-resume]" in low or "quota has reset" in low:
                state["quota_paused_reset"] = None

        if not init_only:
            if "[escalation]" in low or "[done]" in low:
                if author in state["worker_strikes"]:
                    reset_worker_strikes(state["worker_strikes"][author])

            wake_sensitive = {
                n for n in live_names if is_chief_scientist(n) or is_senior_scientist(n) or is_verifier(n)
            }
            casual = find_midbody_mentions(text, wake_sensitive, author)
            last_hyg = int(state.get("hygiene_last_seq", 0))
            if casual and (last_hyg == 0 or seq - last_hyg >= 5):
                state["hygiene_last_seq"] = seq
                res.alerts.append(
                    f"[W1_MENTION] #{seq} ({author}) mid-body @{',@'.join(casual)} wakes sleeping agent; use plain role names outside line 1."
                )

            last_size = int(state.get("size_last_seq", 0))
            if (
                not is_monitor(author)
                and blen > cfg.board_post_warn_bytes
                and (last_size == 0 or seq - last_size >= 5)
            ):
                state["size_last_seq"] = seq
                res.alerts.append(
                    f"[W1_SIZE] #{seq} ({author}) is {blen:,}B (>{cfg.board_post_warn_bytes}B); offload long briefs/specs to scratch or docs/ files."
                )

            if not is_monitor(author):
                addressed_to_cs = bool(re.match(r"^@chief[-_]scientist\b", line1_low))
                requests_gate = addressed_to_cs and bool(S3_S4_REQUEST_RE.search(text))
                claims_noreg = any(p in low for p in ("bit-identical", "no regressions", "no regression"))
                has_script = ("check_retained_baselines.py" in low and "--require-clean" in low) or (
                    bool(RETAINED_JSON_RE.search(low))
                    and any(k in low for k in ("require_clean", "git_dirty=false", "git_dirty = false"))
                )
                if requests_gate and not has_script:
                    res.alerts.append(
                        f"[W7_BASELINE] #{seq} ({author}) requests S3/S4 without check_retained_baselines.py --require-clean evidence."
                    )
                elif (
                    claims_noreg
                    and not has_script
                    and "golden_traces" not in low
                    and not is_coordinator(author)
                    and not is_scientific_role(author)
                ):
                    res.alerts.append(
                        f"[W7_PROSE] #{seq} ({author}) asserts regression/bit-identity without golden_traces or check_retained_baselines.py evidence."
                    )
                if re.search(r"excluded_cases\s*(?:=|:|>)\s*[1-9]", low):
                    res.alerts.append(
                        f"[W7_EXCLUDED] #{seq} ({author}) reports nonzero excluded_cases; must investigate before S3/S4."
                    )

    state["authorized_tokens"] = sorted(auth_tokens)

    if res.swarm_done:
        res.alerts.append(f"[SWARM_DONE] Milestone closed at board #{highest_seq}; safe to stop watcher and sleep.")
    return highest_seq


def check_members_and_429(
    *,
    live_members: dict[str, dict[str, Any]],
    msg_dir: Path,
    highest_seq: int,
    state: dict[str, Any],
    res: CheckResult,
    init_only: bool,
) -> None:
    """Enforce W1 model-tier/wake-mode hygiene and scan coordinator messages/*.json for 429 crashes."""
    for name, info in sorted(live_members.items()):
        model = str(info.get("applied_model") or info.get("model") or "")
        wake_mode = str(info.get("wake_mode") or "")
        if model:
            model_ok, model_detail = agent_roles.check_model(name, model, harness="antigravity", strict=False)
            if not model_ok:
                role_name = agent_roles.role_for_member(name)
                key = f"w1_model:{name}:{model}"
                if not state["alerted_keys"].get(key):
                    state["alerted_keys"][key] = True
                    res.alerts.append(
                        f"[W1_MODEL] {role_name} {name} runs on {model}; {model_detail} "
                        f"(registry default {agent_roles.resolve_model(role_name, 'antigravity')}). "
                        "Kill and respawn without fork."
                    )
        if is_chief_scientist(name) or is_senior_scientist(name) or is_verifier(name):
            if wake_mode == "all":
                key = f"w1_wake:{name}:{highest_seq}"
                if not state["alerted_keys"].get(key):
                    state["alerted_keys"][key] = True
                    res.alerts.append(
                        f"[W1_WAKE] {name} has wake_mode='all' (must use mentions_only: true)."
                    )

    seen_msgs: set[str] = set(state.get("seen_msg_files") or [])
    if msg_dir.exists():
        for mp in sorted(msg_dir.glob("*.json")):
            if mp.name == "read.json" or mp.name in seen_msgs:
                continue
            seen_msgs.add(mp.name)
            if init_only:
                continue
            raw_msg = load_json_file(mp, {})
            content = str(raw_msg.get("content") or "")
            m429 = ERR_429_RE.search(content)
            if m429:
                wait_s = parse_duration_hms(m429.group("resets_in"))
                res.quota_pause_triggered = True
                res.alerts.append(
                    f"[W8_429] Worker hit 429 RESOURCE_EXHAUSTED (resets in {m429.group('resets_in')} = {wait_s}s). Pause swarm & arm resume timer +{wait_s + 180}s."
                )
    state["seen_msg_files"] = sorted(seen_msgs)[-200:]
