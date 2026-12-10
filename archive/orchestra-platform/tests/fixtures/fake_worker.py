#!/usr/bin/env python3
"""Configurable fake worker CLI for supervisor, adapter, and MCP integration tests."""

from __future__ import annotations

import json
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

_MODE_RE = re.compile(r"FAKE_MODE:([A-Za-z0-9_]+)")
_PID_FILE_RE = re.compile(r"FAKE_PID_FILE:(\S+)")
_RELEASE_FILE_RE = re.compile(r"FAKE_RELEASE_FILE:(\S+)")


def _emit_message(is_opencode: bool, text: str) -> None:
    if is_opencode:
        payload = {
            "type": "text",
            "sessionID": "ses_fake_1",
            "part": {"type": "text", "text": text},
        }
    else:
        payload = {
            "type": "item.completed",
            "item": {"type": "agent_message", "text": text},
        }
    print(json.dumps(payload), flush=True)


def _emit_error(is_opencode: bool, message: str, status_code: int = 429) -> None:
    if is_opencode:
        payload = {
            "type": "error",
            "error": {
                "name": "RateLimitError",
                "data": {"statusCode": status_code, "message": message},
            },
        }
    else:
        payload = {
            "type": "turn.failed",
            "error": {"code": status_code, "message": message},
        }
    print(json.dumps(payload), flush=True)


def main(argv: list[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)

    if "--version" in args:
        print("fake-worker 1.0.0", flush=True)
        return 0
    if args[:2] == ["login", "status"] or args[:2] == ["auth", "list"]:
        print("Logged in (fake)", flush=True)
        return 0

    is_opencode = "run" in args and "exec" not in args
    prompt = args[-1] if args else ""

    mode_match = _MODE_RE.search(prompt)
    default_mode = os.environ.get("ORCHESTRA_FAKE_MODE", "normal_edit")
    mode = mode_match.group(1) if mode_match else default_mode

    pid_match = _PID_FILE_RE.search(prompt)
    pid_file = Path(pid_match.group(1)) if pid_match else None

    release_match = _RELEASE_FILE_RE.search(prompt)
    release_file = Path(release_match.group(1)) if release_match else None

    if not is_opencode:
        print(json.dumps({"type": "thread.started", "thread_id": "thr_fake_1"}), flush=True)

    if mode == "normal_edit":
        target = Path.cwd() / "worker_output.txt"
        target.write_text("edited by fake worker\n", encoding="utf-8")
        _emit_message(is_opencode, "Edited worker_output.txt successfully.")
        return 0

    if mode == "stdin_eof":
        stdin_data = sys.stdin.read()
        _emit_message(is_opencode, f"stdin_eof_ok len={len(stdin_data)}")
        return 0

    if mode == "grandchild_sleep":
        if "FAKE_TRAP_SIGTERM" in prompt:
            signal.signal(signal.SIGTERM, signal.SIG_IGN)
        grandchild = subprocess.Popen(
            [sys.executable, "-c", "import time; time.sleep(60)"],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=False,
        )
        if pid_file is not None:
            pid_file.parent.mkdir(parents=True, exist_ok=True)
            pid_file.write_text(
                json.dumps(
                    {
                        "pid": os.getpid(),
                        "pgid": os.getpgrp(),
                        "grandchild_pid": grandchild.pid,
                    }
                ),
                encoding="utf-8",
            )
        try:
            time.sleep(60)
        finally:
            if grandchild.poll() is None:
                grandchild.kill()
        return 0

    if mode == "stdout_50mb":
        line_payload = "X" * 65_500 + "\n"
        written = 0
        target_bytes = 52_500_000
        while written < target_bytes:
            sys.stdout.write(line_payload)
            written += len(line_payload)
        sys.stdout.flush()
        _emit_message(
            is_opencode,
            "50MB stream completed secret=sk-testsecret1234567890abcdef",
        )
        return 0

    if mode == "rate_limit_429":
        _emit_error(is_opencode, "HTTP 429 Too Many Requests: rate limit exceeded", status_code=429)
        print("Error: HTTP 429 rate_limit_exceeded", file=sys.stderr, flush=True)
        return 1

    if mode == "crash_recovery_hold":
        if pid_file is not None:
            pid_file.parent.mkdir(parents=True, exist_ok=True)
            pid_file.write_text(
                json.dumps({"pid": os.getpid(), "pgid": os.getpgrp()}),
                encoding="utf-8",
            )
        deadline = time.monotonic() + 30.0
        while time.monotonic() < deadline:
            if release_file is not None and release_file.exists():
                break
            time.sleep(0.02)
        _emit_message(is_opencode, "crash recovery worker finished cleanly")
        return 0

    _emit_error(is_opencode, f"Unknown fake mode: {mode}", status_code=500)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
