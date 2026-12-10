---
name: colab-web
description: Use when ChatGPT has the official Colab MCP connected and the user asks about available runtimes or wants to run Python in Colab from the web.
---

# Google Colab from ChatGPT

1. Start with `list_runtimes`. If the connection is unauthorized, use the ChatGPT OAuth connection flow and ask the user to sign in. Never ask for a token or client secret in chat.
2. For execution, confirm the code and the intended runtime. Reuse an authorized runtime where appropriate. Before creating one, consult `list_runtime_specs` and confirm capacity or accelerator choices that can consume quota.
3. Open and track a dedicated session for the job. Use `execute_code` and return stdout, supported text results and errors. On timeouts where work may continue, follow Google's retry contract and keep the same execution identifier for the same call.
4. Close the session created for the job when finished. Runtime deletion discards its files and every open session. Get explicit authorization before deleting a runtime. Report which resources remain active.
