"""Run Ledger: the harness-neutral, versioned record every adapter emits (design §6.1).

Layers above L0 consume only this. Times are epoch seconds (UTC). Ledgers hold token counts,
commands and bounded text, never full tool output.
"""

from __future__ import annotations

import gzip
import json
import os
from dataclasses import asdict, dataclass, field, fields
from pathlib import Path
from typing import Any

LEDGER_SCHEMA = 1
LEDGER_DIR_ENV = "ARKHE_AUDIT_LEDGER_DIR"
TOOL_KINDS = ("read", "edit", "shell", "codegraph", "dispatch", "other")
SIGNAL_TYPES = ("alert", "hook_denial", "gate_fail", "refusal", "compaction", "quota_warning", "rate_limit",
                "quota_pause")
TEXT_BOUND = 240


@dataclass
class Agent:
    agent_id: str
    role: str | None = None
    model_family: str = "unknown"
    efforts: list[str] = field(default_factory=list)
    cache_ttl: str | None = None
    start: float | None = None
    end: float | None = None
    parent: str | None = None
    dispatch_bytes: int | None = None
    report_tag: str | None = None
    report_bytes: int | None = None
    commit: str | None = None
    subphase: str | None = None
    attempt: str | None = None
    name: str | None = None  # harness agent type or member name (role resolution input)
    model: str | None = None  # primary model as the harness reports it
    model_ref: str | None = None  # what the registry's tier and profile lookups take on this harness
    label: str = ""
    report_head: str = ""
    carried_over: bool = False  # another agent merged, cherry-picked or branched from this agent's commits


@dataclass
class Call:
    agent_id: str
    ts: float | None
    model: str | None
    effort: str | None
    in_: int = 0  # serialized as "in"
    cw: int = 0
    cw1h: int = 0
    cr: int = 0
    out: int = 0


@dataclass
class ToolEvent:
    agent_id: str
    ts: float | None
    end: float | None
    tool: str
    kind: str
    cmd: str | None = None
    exit: int | None = None
    error: bool | None = None
    bytes_out: int | None = None
    writes_guarded: bool | None = None
    full_suite: bool = False  # unscoped `cargo test`
    timeout_kill: bool = False
    merge: bool = False  # fast-forward merge into the integration branch
    guarded_files: list[str] = field(default_factory=list)


@dataclass
class Signal:
    agent_id: str
    ts: float | None
    type: str
    code: str | None = None
    text: str = ""
    count: int = 1
    value: float | None = None  # compaction: pre-compaction context tokens; quota_pause: when the wait ended


@dataclass
class Message:
    ts: float | None
    from_: str  # serialized as "from"
    to: str | None
    tag: str | None
    bytes: int
    midbody_mentions: list[str] = field(default_factory=list)
    text: str = ""  # bounded: dispatch description or hand-back head


@dataclass
class QuotaSample:
    ts: float | None
    pool: str
    pct_remaining: float | None
    resets_at: str | float | None
    source: str


@dataclass
class Run:
    harness: str
    run_id: str
    start: float | None
    end: float | None
    coordinator_agent: str | None
    cache_model: str
    source_paths: list[str] = field(default_factory=list)
    schema: int = LEDGER_SCHEMA
    agents: list[Agent] = field(default_factory=list)
    calls: list[Call] = field(default_factory=list)
    tool_events: list[ToolEvent] = field(default_factory=list)
    signals: list[Signal] = field(default_factory=list)
    messages: list[Message] = field(default_factory=list)
    quota_samples: list[QuotaSample] = field(default_factory=list)


_RENAME = {"in_": "in", "from_": "from"}
_UNRENAME = {v: k for k, v in _RENAME.items()}
_LISTS: dict[str, type] = {"agents": Agent, "calls": Call, "tool_events": ToolEvent, "signals": Signal,
                           "messages": Message, "quota_samples": QuotaSample}


def bound(text: Any) -> str:
    return str(text or "").strip().replace("\n", " ")[:TEXT_BOUND]


def to_json(run: Run) -> dict[str, Any]:
    def row(obj: Any) -> dict[str, Any]:
        return {_RENAME.get(k, k): v for k, v in asdict(obj).items()}

    doc = {f.name: getattr(run, f.name) for f in fields(Run) if f.name not in _LISTS}
    for name in _LISTS:
        doc[name] = [row(o) for o in getattr(run, name)]
    return doc


def from_json(doc: dict[str, Any]) -> Run:
    if doc.get("schema") != LEDGER_SCHEMA:
        raise ValueError(f"unsupported ledger schema {doc.get('schema')!r} (expected {LEDGER_SCHEMA})")
    kwargs = {k: v for k, v in doc.items() if k not in _LISTS}
    for name, cls in _LISTS.items():
        names = {f.name for f in fields(cls)}
        kwargs[name] = [cls(**{_UNRENAME.get(k, k): v for k, v in r.items() if _UNRENAME.get(k, k) in names})
                        for r in doc.get(name, [])]
    return Run(**kwargs)


def ledger_dir(harness: str) -> Path:
    base = os.environ.get(LEDGER_DIR_ENV)
    root = Path(base) if base else Path.home() / ".arkhe" / "swarm-ledgers"
    return root / harness


def ledger_path(harness: str, run_id: str) -> Path:
    return ledger_dir(harness) / f"{run_id}.json.gz"


def write_ledger(run: Run, path: Path | None = None) -> Path:
    path = path or ledger_path(run.harness, run.run_id)
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    # mtime=0 keeps the bytes deterministic for identical input.
    with tmp.open("wb") as raw, gzip.GzipFile(fileobj=raw, mode="wb", mtime=0) as gz:
        gz.write(json.dumps(to_json(run), sort_keys=True, default=str).encode())
    tmp.replace(path)
    return path


def read_ledger(path: Path) -> Run:
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        return from_json(json.load(fh))


def list_ledgers(harness: str) -> list[Path]:
    d = ledger_dir(harness)
    return sorted(d.glob("*.json.gz")) if d.is_dir() else []
