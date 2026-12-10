# Colab CLI — Complete Command & Flag Reference

## Global Options

Global flags **must** be placed *before* the subcommand (`colab [GLOBAL_OPTIONS] <command> [ARGS]`).

| Option | Default | Description |
| :--- | :--- | :--- |
| `--auth <oauth2\|adc>` | `oauth2` | CLI authentication provider (`oauth2` cached user token, or `adc` Application Default Credentials). |
| `-c, --client-oauth-config <path>` | `~/.colab-cli-oauth-config.json` | Custom OAuth client JSON for `oauth2` (falls back to bundled client config if file does not exist). |
| `--config <path>` | `~/.config/colab-cli/sessions.json` | Custom session state JSON path (use per-agent scratch paths to isolate concurrent runs). |
| `--logtostderr` | `false` | Stream internal debug logs to `stderr` (in addition to `~/.config/colab-cli/colab.log`). |

---

## Accelerators & Machine Shapes

Used by `colab new`, `colab run`, and `colab ssh` (when auto-creating a session):

- **CPU (default)**: Omit both `--gpu` and `--tpu`.
- **GPUs (`--gpu`)**: `T4`, `L4`, `G4`, `H100`, `A100` (case-insensitive).
  - **Gotcha**: Any unrecognized `--gpu` string silently maps to `A100` in the CLI, which commonly fails with HTTP `400` if the account lacks A100 entitlement. Always verify spelling.
- **TPUs (`--tpu`)**: `v5e1`, `v6e1` (unrecognized values fall back to `v6e1`).
- **High-RAM (`--high-mem`)**: Requests the `HIGH_RAM` machine shape (requires Colab Pro / Pro+). Ignored with a warning on single-shape accelerators (`L4`, `v5e1`, `v6e1`).

---

## Subcommands by Category

### 1. Session Lifecycle

| Command | Agent-Safe? | Notes |
| :--- | :---: | :--- |
| `colab new [-s NAME] [--gpu GPU] [--tpu TPU] [--high-mem]` | Yes | Allocates a VM and stores proxy credentials locally. Always pass `-s NAME`. |
| `colab sessions` | Yes | Lists server-side assignments (`[name] endpoint \| Hardware \| Shape \| Variant`), auto-prunes dead local entries, and labels untracked server VMs as `[?]`. |
| `colab status [-s NAME]` | Yes | Shows locally tracked session status (`IDLE` or `BUSY (...)`) and last execution metadata. |
| `colab restart-kernel [-s NAME]` | Yes | Keeps the VM and `/content` filesystem intact, but resets the Python kernel (clears memory/imports). |
| `colab stop [-s NAME]` | Yes | Shuts down the kernel, unassigns the VM on Colab servers, and removes local session entry. |
| `colab url [-s NAME] [--host URL] [--open]` | Yes (without `--open`) | Prints a clean, single-line browser URL attaching the Colab web UI directly to this session's VM. Omit `--open` in headless agents. |

### 2. Code & Command Execution

| Command | Agent-Safe? | Notes |
| :--- | :---: | :--- |
| `colab run [OPTIONS] SCRIPT [SCRIPT_ARGS...]` | Yes | Ephemeral runner: `new` + `exec` + `stop`. Options: `-s NAME`, `--gpu`, `--tpu`, `--high-mem`, `--keep`, `--timeout FLOAT` (default `30.0`), `--env KEY=VALUE` (repeatable; accepted before or after `SCRIPT`). Sets `__name__ == "__main__"` and `sys.argv`. Propagates `SystemExit` exit codes. Sends `[colab]` status lines to `stderr` and script stdout to `stdout`. |
| `colab exec [-s NAME] [-f FILE] [--output-image PATH] [--timeout FLOAT] [--env KEY=VALUE]` | Yes | Runs code in an existing session. Reads `-f script.py` or `-f notebook.ipynb`, or reads piped `stdin` if `-f` is omitted. Default `--timeout` is `30.0`s (`--timeout` applies per cell for `.ipynb`). Notebook execution writes `<basename>_output.ipynb` locally. |
| `colab repl [-s NAME] [--output-image PATH]` | Piped stdin only | Interactive IPython REPL when stdin is a TTY (hangs agents). Safe **only** when piping stdin (`echo "print(1)" \| colab repl -s s1`), though `colab exec` is preferred. |
| `colab console [-s NAME]` | Piped stdin only | Connects to a remote `tmux`-backed bash TTY. Hangs if interactive. For batch shell, pipe stdin (`printf 'df -h\n' \| colab console -s s1 \| grep -a /content`) or use Python `subprocess` via `colab exec`. |
| `colab ssh [-s NAME] [--proxy-mode] [-i KEY] [--gpu GPU] [--tpu TPU] [--high-mem] [--rm]` | `--proxy-mode` / non-TTY `ssh` only | Bridges SSH over WebSocket landing in `/content` as `root`. Auto-detects `~/.ssh/id_ed25519.pub` or `id_ecdsa.pub` (`ssh-rsa` is **rejected** by Colab servers). Use `ProxyCommand colab ssh --proxy-mode -s SESS` in `~/.ssh/config` for non-interactive `ssh`/`scp`/`rsync`. |

### 3. Remote File Operations (Jupyter Contents API)

| Command | Agent-Safe? | Notes |
| :--- | :---: | :--- |
| `colab ls [-s NAME] [PATH]` | Yes | Lists remote directory contents (directories suffixed with `/`). Default `PATH` is `content`. |
| `colab upload [-s NAME] LOCAL_PATH REMOTE_PATH` | Yes | Uploads a single local file to `REMOTE_PATH` (e.g., `content/data.parquet`). For directories, archive into `.tar.gz` locally, upload, and extract via `colab exec`. |
| `colab download [-s NAME] REMOTE_PATH LOCAL_PATH` | Yes | Downloads a remote file to `LOCAL_PATH`. |
| `colab rm [-s NAME] REMOTE_PATH` | Yes | Deletes a remote file via Contents API. |
| `colab edit [-s NAME] REMOTE_PATH` | **No** | Opens `$EDITOR` locally and blocks waiting for human edits. Never invoke from an agent. |

### 4. Environment Automation, Billing & Diagnostics

| Command | Agent-Safe? | Notes |
| :--- | :---: | :--- |
| `colab install [-s NAME] [PKG...] [-r REQ_FILE]` | Yes | Installs Python packages on the VM using `uv pip install --system` (automatically falls back to `python -m pip install`). Automatically uploads `-r requirements.txt` to `/content/` first. |
| `colab log [-s NAME] [-n LINES] [-t TYPE] [-o OUT_FILE]` | Yes | Without `-s`, lists sessions that have local history. With `-s`, prints events (`execution`, `file_operation`, `automation`) or exports them based on `-o` extension (`.ipynb`, `.md`, `.txt`, `.jsonl`). |
| `colab usage` | Yes | Displays Colab subscription tier, compute-unit balance, and active burn rate. |
| `colab version` | Yes | Prints the installed `google-colab-cli` version. |
| `colab update [--install]` | Check only | Checks PyPI for updates. Avoid `--install` inside automated agent runs unless explicitly requested. |
| `colab whoami` *(hidden)* | Yes | Diagnostic command: refreshes active credentials (`oauth2` or `adc`), queries Google `tokeninfo`, and prints email, scopes, audience, and token expiry. |
| `colab drivemount [-s NAME] [PATH]` | **No** | Mounts Google Drive (default `/content/drive`). Frequently triggers an interactive browser OAuth prompt reading `/dev/tty` (10-minute timeout). Ask the user to run it in their terminal if Drive is required. |
| `colab auth [-s NAME]` *(hidden)* | **No** | Runs `google.colab.auth.authenticate_user()` *inside* the VM for in-kernel GCP calls (GCS/BigQuery). Interactive; requires human browser flow. |
| `colab pay` | **No** | Opens `https://colab.research.google.com/signup` in a local web browser. |
