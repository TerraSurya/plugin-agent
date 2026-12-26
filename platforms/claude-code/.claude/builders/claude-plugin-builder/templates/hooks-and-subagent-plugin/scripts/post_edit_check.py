#!/usr/bin/env python3
"""Example Claude Code PostToolUse hook script."""

import json
import sys


def main() -> None:
    _payload = sys.stdin.read()
    sys.stdout.write(json.dumps({"continue": True}) + "\n")


if __name__ == "__main__":
    main()
