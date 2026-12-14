#!/usr/bin/env python3
"""Launch the canonical Meta Builder MCP server for the root Antigravity workspace."""

import os
import sys
from pathlib import Path


def main() -> None:
    workspace = Path(__file__).resolve().parents[4]
    server = workspace / "plugins/meta-builder/files/scripts/mcp_server.py"
    os.execv(sys.executable, [sys.executable, str(server), "--workspace", str(workspace)])


if __name__ == "__main__":
    main()
