# Colab CLI authentication and troubleshooting

## Install and verify

If the binary is missing, the user can install it in the local executor environment with `uv tool install google-colab-cli` or `python -m pip install google-colab-cli`. Ensure the installed executable is on the executor's PATH. [Google Colab CLI](https://github.com/googlecolab/google-colab-cli)

Use a bounded executor timeout and close stdin for an automated authentication check. For example, with GNU `timeout` available:

```bash
timeout 20s colab sessions </dev/null
```

The CLI may write local logs and reconcile cached session state during the probe. If the executor's filesystem blocks those writes, explain which state directory needs write access and use the approved executor or ask the user to run the probe interactively.

## Browser OAuth

The CLI defaults to `--auth oauth2`. The user can run `colab sessions` in an interactive terminal and complete Google sign-in if prompted. Do not run the interactive sign-in flow in an automated shell. Keep the authorization code and client credentials in the terminal workflow. Current releases use the OS keyring. Unlock or configure it if the client repeatedly prompts for credentials. Older releases may use a token file. Its absence is expected on recent releases.

The CLI's hidden `colab auth -s JOB` command handles authentication from inside a Colab kernel, for example for Google Cloud Storage access. Use the account owner's interactive workflow if the job needs it.

## Application Default Credentials

Use an existing ADC setup if available and authorized. The user can obtain scoped ADC in an interactive terminal:

```bash
gcloud auth application-default login \
  --scopes=openid,https://www.googleapis.com/auth/cloud-platform,https://www.googleapis.com/auth/userinfo.email,https://www.googleapis.com/auth/colaboratory
```

Run the probe with `colab --auth adc sessions` and continue to pass `--auth adc` before each subcommand. A 401 or 403 can indicate an expired credential, the wrong account, or missing scopes. Where available, `colab --auth adc whoami` reports account and scope information. Use it for diagnosis without printing credential files.

## Execution and allocation failures

- For an allocation error, inspect the account's sessions, Compute Unit balance, and accelerator choice. Existing resources may belong to another job. Stop only the session allocated for this job, or a session the user explicitly authorizes removing.
- If Colab reclaimed an idle session, list the current sessions before allocating a replacement. Explain any lost state and repeat work only when inputs and prior effects are known.
- If a shell or kernel timeout interrupted a job, inspect the named session and retrieve any available outputs. Stop a runtime that this job allocated when it is safe to release it.
