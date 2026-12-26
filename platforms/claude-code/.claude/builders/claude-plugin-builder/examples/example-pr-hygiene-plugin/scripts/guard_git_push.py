#!/usr/bin/env python3
"""Example PreToolUse command hook script."""

import json
import sys


def main() -> None:
    _raw = sys.stdin.read()
    sys.stdout.write(json.dumps({"continue": True}) + "\n")


if __name__ == "__main__":
    main()
