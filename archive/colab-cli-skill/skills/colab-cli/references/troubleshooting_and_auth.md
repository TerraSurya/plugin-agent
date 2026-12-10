# Colab CLI — Authentication & Troubleshooting Runbook

## 1. Choosing the Right Authentication Strategy

`colab` authenticates to Google's Colab control plane using the global `--auth` flag (placed **before** the subcommand).

### Strategy A: Cached OAuth2 (`--auth oauth2` — CLI Default)

- **Token path**: `~/.config/colab-cli/token.json`
- **How it works**: Uses the bundled Cloud SDK OAuth client (or `-c ~/.colab-cli-oauth-config.json`) with scopes `openid`, `userinfo.profile`, `userinfo.email`, `cloud-platform`, `colaboratory`, and `drive.file`.
- **Agent trap**: If `~/.config/colab-cli/token.json` exists and has a valid `refresh_token`, `colab` refreshes silently and works headlessly. If `token.json` is **missing or revoked**, `colab` prints a `https://accounts.google.com/...` URL and blocks on `input("Enter the authorization code: ")`.
- **Safe agent check**:
  ```bash
  test -f ~/.config/colab-cli/token.json && colab whoami
  ```
  If missing, either switch to `--auth adc` (below) or ask the human user to run `colab sessions` once in an interactive terminal to complete the one-time browser login.

### Strategy B: Application Default Credentials (`--auth adc` — Best for Headless / Cloud Agents)

- **Command prefix**: Always pass `colab --auth adc <subcommand>` (because the CLI defaults to `oauth2`).
- **Required scopes**: Standard `gcloud auth application-default login` omits Colab scopes and will fail with HTTP `401` or `403`. The user must mint ADC with all four required scopes:
  ```bash
  gcloud auth application-default login \
    --scopes=openid,https://www.googleapis.com/auth/cloud-platform,https://www.googleapis.com/auth/userinfo.email,https://www.googleapis.com/auth/colaboratory
  ```
  - `userinfo.email`: Required by `colab.research.google.com` session backend (otherwise `401`).
  - `colaboratory`: Required by `colab.pa.googleapis.com` RuntimeService (otherwise `403`).
  - `openid` + `cloud-platform`: Mandated by `gcloud` CLI validation.
- **Verify ADC scopes**:
  ```bash
  colab --auth adc whoami
  ```
  Confirm both `.../auth/userinfo.email` and `.../auth/colaboratory` appear under `Scopes:`.

### CLI Auth vs. In-VM Auth (Common Confusion)

- **CLI Auth (`--auth oauth2|adc`)**: Authenticates the `colab` CLI binary to provision/manage Colab VMs.
- **In-VM Auth (`colab auth -s <name>`)**: Propagates GCP credentials *into the remote Python kernel* so remote code can query GCS/BigQuery. Never run `colab auth` to fix a CLI `401`/`403` error. For headless GCS/BigQuery access inside a Colab VM, pass a scoped token or service account key via `--env` or `colab upload` instead of interactive `colab auth`.

---

## 2. Error Diagnosis & Recovery

| Symptom / Error | Root Cause | Resolution |
| :--- | :--- | :--- |
| `OSError: [Errno 30] Read-only file system: '.../.config/colab-cli'` | The agent's shell tool is running inside a filesystem sandbox where `~/.config` is read-only. | Re-run outside the sandbox (or grant read/write access to `~/.config/colab-cli` and outbound network). |
| `TimeoutError` during `colab exec` or `colab run` after ~30s | Default `--timeout` is `30.0` seconds. | Pass `--timeout <seconds>` (e.g., `--timeout 1800`). If the previous command left the kernel busy or wedged, check `colab status -s <name>` and run `colab restart-kernel -s <name>` if needed. |
| HTTP `400`: `Backend rejected accelerator '...'` | Account lacks quota/entitlement for the requested GPU/TPU (or a typo in `--gpu` silently fell back to `A100`). | Check spelling (`T4`, `L4`, `G4`, `H100`, `A100`), retry with `--gpu T4`, or omit `--gpu`/`--tpu` for a CPU runtime. Check balance with `colab usage`. |
| HTTP `412`: `Allocation refused (precondition failed)` | Too many concurrent active sessions on the account, or temporary regional capacity limit. | Run `colab sessions` to inspect active VMs (including `[?]` orphans), stop unused sessions with `colab stop -s <name>`, or retry with a different accelerator. |
| HTTP `401` / `403` on `colab sessions` or `colab new` | Missing/expired token or missing `userinfo.email` / `colaboratory` scopes on ADC. | Run `colab [--auth adc] whoami` to inspect active email and scopes; ask user to re-authenticate with the 4-scope `gcloud` command or refresh OAuth2. |
| `Session '<name>' appears to be lost (404/401). Cleaning up.` | Colab backend reclaimed an idle/expired VM. | `colab exec` automatically prunes the stale local entry. Run `colab sessions` to confirm, then provision a fresh VM with `colab new -s <name>` and re-initialize state. |
| Orphan session `[?] <endpoint>` in `colab sessions` | A VM is active on the user's Colab account from the web UI or a wiped `--config` file, so it has no local name in `sessions.json`. | Ask the user before terminating unknown sessions, or leave `[?]` untouched so you don't kill a live browser notebook. |
