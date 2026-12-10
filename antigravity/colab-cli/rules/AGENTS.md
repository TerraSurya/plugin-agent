# Google Colab CLI Rules

Follow these safety and cost-control guardrails whenever invoking `colab` (`google-colab-cli`):

1. **Always Name & Release Sessions:** Always pass `-s <session-name>` to `colab new`, `colab exec`, `colab install`, `colab upload`, `colab download`, and `colab stop`. Immediately tear down rented VMs via `colab stop -s <session-name>` (or use one-shot `colab run`) so idle kernels never burn Compute Units.
2. **Never Hang on Interactive TTY Prompts:**
   - Never run `colab edit`, `colab drivemount`, `colab auth`, `colab pay`, or interactive `colab ssh` autonomously.
   - Never run `colab repl` or `colab console` without piped `stdin` (prefer `colab exec -f <script.py>` or piped `colab exec`).
   - Before relying on default `--auth oauth2`, verify `test -f ~/.config/colab-cli/token.json`; if absent, either use `colab --auth adc <subcommand>` (when 4-scope ADC is configured) or ask the user to complete one-time terminal login.
3. **Explicit Timeouts:** `colab exec` and `colab run` default to `--timeout 30.0` seconds. Always pass an explicit `--timeout <seconds>` for training, package-heavy imports, or benchmarks exceeding 30 seconds.
