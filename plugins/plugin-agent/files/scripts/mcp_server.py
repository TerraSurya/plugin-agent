#!/usr/bin/env python3
"""Deprecated compatibility launcher. New hosts invoke pa mcp-author directly."""
import os
import sys

if __name__ == "__main__":
    os.execvp("pa", ["pa", "mcp-author", *sys.argv[1:]])
