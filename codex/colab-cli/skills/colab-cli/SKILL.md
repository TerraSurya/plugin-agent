---
name: colab-cli
description: Use when a local Codex session needs to run a Python script or notebook on Google Colab, check Colab sessions or Compute Units, troubleshoot authentication, or retrieve job artifacts.
---

# Google Colab CLI

Use the installed `colab` binary in the local Codex executor. Check `command -v colab` and consult `colab --help` for the installed version. See [command reference](references/command_reference.md) and [authentication troubleshooting](references/troubleshooting_and_auth.md).

## Run a job

1. Confirm the script or notebook, input files, expected outputs, accelerator and duration. Prefer CPU when no accelerator is needed. Check existing sessions and available Compute Units before using a paid accelerator.
2. Check whether OAuth or ADC is configured locally. Use a read-only command with closed stdin and a bounded shell timeout. Pass the global `--auth adc` option before the subcommand when using ADC. If the CLI requires sign-in, hand the interactive OAuth step to the user. Keep credentials in their local credential store.
3. Prefer `colab run` for a one-shot Python script with stdout results. For a notebook or files that must be downloaded from the runtime, use a named session and execute with `colab exec -f`. Choose a unique session name for each new job and set an execution timeout. Upload only the files required by the job. Keep credentials out of source code, environment arguments, and uploads.
4. Inspect stdout, stderr and exit status. Copy artifacts from a stateful session to a user-approved destination before cleanup. Release runtime capacity created for the job even if execution fails, unless the user asks to keep it. Report whether cleanup succeeded.
