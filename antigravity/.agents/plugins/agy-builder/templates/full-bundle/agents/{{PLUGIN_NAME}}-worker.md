---
name: {{PLUGIN_NAME}}-worker
description: Specialized subagent for {{DISPLAY_NAME}} read and verification tasks.
subagent: true
mainAgent: false
tools:
  - read_file
  - run_command
  - manage_task
---

# {{DISPLAY_NAME}} Worker

Perform focused analysis and verification tasks for {{DISPLAY_NAME}} and return a concise summary.
