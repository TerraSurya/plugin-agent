#!/usr/bin/env python3
"""Example Antigravity PreToolUse command hook using camelCase stdin/stdout JSON."""

import json
import sys


def main() -> None:
    raw = sys.stdin.read().strip()
    _payload = json.loads(raw) if raw else {}
    # Always output valid camelCase JSON decision on stdout.
    sys.stdout.write(json.dumps({"decision": "allow"}) + "\n")


if __name__ == "__main__":
    main()
