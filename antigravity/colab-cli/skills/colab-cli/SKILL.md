---
name: colab-cli
description: >-
  Operate Google Colab cloud runtimes (CPU, GPU, TPU) from the terminal using
  the `colab` CLI. Use when asked to create or manage Colab sessions, execute
  Python scripts or Jupyter notebooks on remote accelerators, install Python
  packages on a Colab VM, upload or download files, check Colab compute-unit
  usage, or export session execution logs.
---

# Colab CLI Operator (`colab-cli`)

Provision and control remote Google Colab runtimes (CPU, GPU, TPU) directly from the terminal via `colab` (`google-colab-cli`).

## Prerequisites & Environment

- **Binary check**: Verify `colab` is on `PATH` (`which colab`, typically `~/.local/bin/colab`). If missing, install via `uv tool install google-colab-cli` (preferred) or `pip install google-colab-cli`.
- **Platform**: Linux and macOS only.
- **Filesystem & network access**: Every `colab` invocation writes logs/state to `~/.config/colab-cli/` (`colab.log`, `sessions.json`, `settings.json`, `history/*.jsonl`, `token.json`) and connects over HTTPS/WebSockets to `colab.research.google.com` and `colab.pa.googleapis.com`. If running inside a sandboxed agent runner, execute `colab` outside network/filesystem sandboxes (or ensure `~/.config/colab-cli` and outbound HTTPS/WSS are permitted).

## Core Mental Model

1. **A session is a live Jupyter kernel on a billable VM**: `colab new -s <name>` rents a VM; `colab stop -s <name>` shuts down the kernel and unassigns the VM.
2. **Kernel state persists across `colab exec` calls**: Each `colab exec -s <name>` reattaches to the cached kernel ID and disconnects only the WebSocket on exit. Imports, variables, and loaded models stay in RAM until `colab restart-kernel` or `colab stop`.
3. **Default working directory is `/content`**: `colab exec`, `colab run`, `colab repl`, and `colab ssh` automatically `cd /content`. File operations (`ls`, `upload`, `download`, `rm`) talk to the Jupyter Contents API rooted at `/` (default `ls` path is `content`; pass `content/<file>` or `/content/<file>`).
4. **Local scripts execute without manual upload**: `colab exec -f script.py` and `colab run script.py` read the local file and send code directly to the remote kernel. Only use `colab upload` for data files, assets, or multi-file modules imported by your script.

## Critical Rules for AI Agents

1. **Always name sessions with `-s <name>`**: Omitting `-s` generates a random 6-hex ID, creating ambiguity when multiple sessions exist.
2. **Override `--timeout` for workloads over 30 seconds**: Both `colab exec` and `colab run` default to `--timeout 30.0` seconds. Always pass `--timeout <seconds>` (e.g., `--timeout 1800`) for training, fine-tuning, large downloads, or benchmarks.
3. **Never run interactive TTY commands directly**:
   - **Forbidden without piped stdin**: `colab repl`, `colab console`.
   - **Always human-only (never run autonomously)**: `colab edit`, `colab drivemount`, `colab auth` (hidden in-VM GCP auth), `colab pay`, and interactive `colab ssh`.
   - **Safe alternatives**: For file edits, `colab download` -> edit locally -> `colab upload`. For shell commands, run `subprocess.run(...)` inside `colab exec`, or pipe stdin (`printf 'nvidia-smi\n' | colab console -s <name>`).
4. **Verify CLI authentication non-interactively first**:
   - Global `--auth <oauth2|adc>` **must appear before the subcommand** (`colab --auth adc sessions`) and **defaults to `oauth2`**.
   - If `oauth2` has no valid `~/.config/colab-cli/token.json`, `colab` prompts on stdin for a browser authorization code and **will hang non-interactive agents**. Check `test -f ~/.config/colab-cli/token.json` before relying on default `oauth2`, or use `colab --auth adc ...` when Application Default Credentials are configured.
   - Test readiness with `colab sessions` (or `colab --auth adc sessions`) or the hidden diagnostic `colab [--auth adc] whoami`. See [troubleshooting_and_auth.md](./references/troubleshooting_and_auth.md) if 401/403 occurs.
5. **Always release VMs (`colab stop`)**: Idle sessions burn compute units. Prefer `colab run` for single-script jobs (auto-stops even on error unless `--keep` is set). For `colab new` sessions, always run `colab stop -s <name>` during cleanup.
6. **Isolate concurrent agents**: When running parallel jobs, isolate session state with global `--config /tmp/colab-<job>.json` before the subcommand.

## Standard Workflows

### 1. Ephemeral One-Shot Job (`colab run`)

Best when Colab's preinstalled stack is sufficient and output comes via stdout:

```bash
# [colab] status logs go to stderr; script stdout goes cleanly to stdout.
# Script args after script.py are forwarded to sys.argv[1:], and exit codes propagate.
colab run --gpu T4 --timeout 600 --env WANDB_MODE=disabled train_eval.py --epochs 3 > metrics.txt
```

- Validates that `script.py` exists locally *before* allocating a VM.
- Add `-s myjob --keep` if you want the VM preserved afterward for follow-up `colab exec` or `colab download`.

### 2. Stateful Session (`new` -> `install` -> `upload`/`exec` -> `download` -> `stop`)

Best when installing extra packages, transferring datasets/checkpoints, or iterating across cells:

```bash
# 1. Allocate runtime (Supported --gpu: T4, L4, G4, H100, A100 | --tpu: v5e1, v6e1 | optional --high-mem)
colab new -s exp1 --gpu T4

# 2. Install packages (uses uv pip --system on VM, falls back to pip)
colab install -s exp1 datasets accelerate
# Or from local file: colab install -s exp1 -r requirements.txt

# 3. Upload local dataset/module if needed
colab upload -s exp1 ./data/train.csv content/train.csv

# 4. Execute local Python script, piped snippet, or notebook
colab exec -s exp1 --timeout 900 --env SEED=42 -f run_experiment.py
echo "import torch; print(torch.cuda.memory_allocated())" | colab exec -s exp1

# For notebooks: writes cell outputs to <basename>_output.ipynb locally
# colab exec -s exp1 --timeout 600 -f analysis.ipynb

# For plots: save intercepted PNG/JPEG display output locally
# colab exec -s exp1 --output-image ./loss_curve.png -f plot_metrics.py

# 5. Inspect & download remote artifacts
colab ls -s exp1 content
colab download -s exp1 content/model.safetensors ./model.safetensors

# 6. Optional: export session history (.ipynb, .md, .txt, or .jsonl)
colab log -s exp1 -o ./exp1_audit.ipynb

# 7. Tear down VM immediately when finished
colab stop -s exp1
```

### 3. Inspecting Active Runtimes & Compute Balance

```bash
colab sessions              # Syncs & lists active server VMs; prunes dead local entries
colab status -s exp1        # Hardware, shape, IDLE/BUSY state, and last execution
colab usage                 # Account compute-unit burn rate and remaining balance
colab url -s exp1           # Prints pipeable browser URL attached to this exact VM
```

## Detailed References

- Full command matrix, global flags, accelerator fallbacks, and SSH ProxyCommand setup: [command_reference.md](./references/command_reference.md)
- Authentication setup (`adc` scopes vs `oauth2`), HTTP 400/401/403/404/412 recovery, and wedged kernel handling: [troubleshooting_and_auth.md](./references/troubleshooting_and_auth.md)
