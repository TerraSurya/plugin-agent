# Colab CLI command reference

Check the installed version's help before using optional flags. Place global arguments such as `--auth adc`, `--client-oauth-config PATH`, and `--config PATH` before the subcommand. Use the same global arguments through provisioning, output retrieval, and cleanup. A private per-job `--config PATH` isolates concurrent CLI session state.

| Purpose | Command |
| --- | --- |
| List sessions without allocating a runtime | `colab sessions` |
| View Compute Units and account usage | `colab usage` |
| Allocate a CPU runtime | `colab new -s JOB` |
| Allocate a specific GPU or TPU | `colab new -s JOB --gpu T4` or `colab new -s JOB --tpu v6e1` |
| Run a one-shot Python script | `colab run -s JOB --timeout 90 job.py` |
| Run a Python script or notebook in an existing session | `colab exec -s JOB --timeout 90 -f FILE` |
| Install dependencies | `colab install -s JOB -r requirements.txt` |
| Upload a file to the runtime | `colab upload -s JOB data.csv content/data.csv` |
| List output files | `colab ls -s JOB content` |
| Retrieve a file from the runtime | `colab download -s JOB content/result.csv result.csv` |
| Inspect a session or recent execution | `colab status -s JOB` and `colab log -s JOB -n 20` |
| Release a VM allocated for the job | `colab stop -s JOB` |

Check the available GPU or TPU values and `--high-mem` support in the installed CLI. Some versions fall back to a different accelerator on a typo. A valid accelerator may still be unavailable for the account or current region. Report that limit and agree on another option if it would change the requested job or its cost.

The working directory for Python execution is normally `/content`. The file commands accept paths like `content/data.csv`. Using `exec -f` passes the local source to the kernel. Data and module files that the code reads need to be present on the runtime. Inspect requirements files for private package credentials before passing them to `colab install -r`, which transfers the file.

Use the command exit status and stderr alongside stdout. Check what the session is doing after a timeout. A `colab restart-kernel -s JOB` clears in-memory state for that session while retaining its VM files. Use it only on an owned session when resetting it is appropriate. A `[?]` entry in `colab sessions` belongs to a runtime this CLI state file does not track. Leave it alone unless the user identifies it and explicitly authorizes stopping it.

See the [upstream CLI reference](https://github.com/googlecolab/google-colab-cli/blob/main/README.md).
