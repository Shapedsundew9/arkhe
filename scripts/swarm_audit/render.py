"""L4 shared output: the finding section, report header and catalog table every harness report uses."""

from __future__ import annotations

from typing import Any

from swarm_audit import metrics, rules
from swarm_audit.common import dur
from swarm_audit.ledger import Run


def apply_rules(rep: dict[str, Any], run: Run, capabilities: set[str]) -> dict[str, Any]:
    """Attach the header, ranked findings and the not-measurable list to a harness report."""
    rep["findings"], rep["not_measurable"] = rules.evaluate(run, capabilities)
    rep["header"] = metrics.header(run)
    return rep


def header_lines(rep: dict[str, Any]) -> list[str]:
    h = rep.get("header")
    if not h:
        return []
    return [f"- Analyzer v{h['analyzer_version']} · ledger schema {h['ledger_schema']} · registry "
            f"`{h['registry_hash']}` · {h['harness']} ({h['cache_model']} cache)"]


def finding_line(f: dict[str, Any]) -> str:
    waste = []
    if f["waste_secs"]:
        waste.append(dur(f["waste_secs"]))
    if f["waste_wtok"]:
        waste.append(f"{f['waste_wtok']:,} wtok")
    ref = f["evidence"]["ref"]
    return (f"- **{f['sev']} {f['code']}** ({f['agent']}) {f['text']}"
            + (f" — waste: {', '.join(waste)}" if waste else "") + (f" [{ref}]" if ref else ""))


def findings_section(rep: dict[str, Any]) -> list[str]:
    lines = ["", "## Anomalies (ranked: severity, then priced waste)", ""]
    lines += [finding_line(f) for f in rep["findings"]] or ["- none"]
    if rep["not_measurable"]:
        lines += ["", "## Not measurable on this harness", ""]
        lines += [f"- `{b['code']}` needs {', '.join(b['missing'])}" for b in rep["not_measurable"]]
    return lines


def catalog_markdown() -> str:
    cat = rules.load_catalog()
    lines = ["# Swarm-audit finding catalog", "",
             "Generated from `scripts/swarm_audit/catalog.json` (`swarm_audit.py --catalog`). Severity classes: "
             "integrity → P0; contract → P1; cost → P1 when the priced waste reaches the role's fixed session "
             "cost, else P2; hygiene → P2.", "",
             "| Code | Class | Dim | Needs | Live detector | Remedy |", "| :--- | :--- | ---: | :--- | :--- | :--- |"]
    for c in cat.values():
        lines.append(f"| `{c['code']}` | {c['severity_rule']} | {c['dimension']} | {', '.join(c['requires'])} | "
                     f"{c['live_detector']} | {c['remedy']} |")
    return "\n".join(lines) + "\n"
