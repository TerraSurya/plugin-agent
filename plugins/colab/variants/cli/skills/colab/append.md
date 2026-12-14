## Local executor

Use the `colab` binary from Google's [google-colab-cli](https://github.com/googlecolab/google-colab-cli). Check `command -v colab` and `colab --help` in the executor. Follow the [authentication guide](references/troubleshooting_and_auth.md) for OAuth or ADC, then run a read-only `colab sessions` probe with closed stdin and a bounded tool timeout. Check `colab usage` when the job may incur a charge.

- For a standalone `.py` script that only needs text results, use `colab run -s JOB --timeout SECONDS script.py`. Choose a unique name for `JOB`. The command normally releases the VM on exit. If interrupted or cleanup is uncertain, check the session list and stop that job's remaining VM by name.
- For a notebook, multiple steps, or downloadable files, allocate a unique named session with `colab new -s JOB`. Execute a local `.py` or `.ipynb` file with `colab exec -s JOB --timeout SECONDS -f FILE`. Notebook timeouts apply per cell, and the CLI writes execution results to `<basename>_output.ipynb` beside the input. Also bound the overall command and check for an existing output file before starting.
- Pass `-s JOB` to every session-specific command. Keep dependency installation, uploads, execution, and downloads in that session. Use `colab upload` for data that the code reads from Colab's filesystem and `colab download` for files the job creates there. Save the outputs, then run `colab stop -s JOB` with the same authentication and session configuration used for allocation.
- Keep all agent invocations non-interactive. For execution from stdin, pipe the intended Python source into `colab exec`. Leave browser login, in-kernel authentication, Drive mounting, billing, editing, and interactive shells to the user.

See the [command reference](references/command_reference.md) for command arguments and recovery steps.
