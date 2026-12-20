#!/usr/bin/env python3
"""Swarm audit CLI: one entry point for Antigravity and Claude Code runs.

  python3 scripts/swarm_audit.py [--harness auto|antigravity|claude] --list
  python3 scripts/swarm_audit.py --run <id-prefix|latest> --repo /workspaces/arkhe     # Stage 1 report
  python3 scripts/swarm_audit.py --run <id> --timeline <agent|coordinator|board>      # bounded step view
  python3 scripts/swarm_audit.py --run <id> --json                                    # full report
  python3 scripts/swarm_audit.py --all [--since <date>]                               # replay: findings per run
  python3 scripts/swarm_audit.py --backfill-ledgers                                   # ledgers for retained runs

Design: docs/instructions/design/swarm-audit-architecture.md. Package: scripts/swarm_audit/.
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from swarm_audit.cli import main  # noqa: E402

if __name__ == "__main__":
    sys.exit(main())
