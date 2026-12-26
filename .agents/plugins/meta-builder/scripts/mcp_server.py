#!/usr/bin/env python3
"""Start the authoring server for this trusted builder workspace."""
import os
from pathlib import Path

if __name__ == "__main__":
    root = Path(__file__).resolve().parents[4]
    os.execvp("pa", ["pa", "mcp-author", "--trusted-native", "--workspace", str(root)])
