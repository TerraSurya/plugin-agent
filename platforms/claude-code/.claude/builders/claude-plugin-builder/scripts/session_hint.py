#!/usr/bin/env python3
"""Minimal non-intrusive SessionStart hook demonstrating CLAUDE_PLUGIN_ROOT usage."""

import json
import sys


def main() -> None:
    _stdin = sys.stdin.read()
    sys.stdout.write(json.dumps({"continue": True}) + "\n")


if __name__ == "__main__":
    main()
