---
name: colab
description: Use when the user asks to run Python in Google Colab, inspect or choose Colab runtimes, retrieve job results, or troubleshoot Colab access and execution.
---

# Google Colab

1. Identify the code or notebook, input files, expected outputs, accelerator, and time budget. Use CPU for new jobs by default. Resolve any ambiguity that would affect cost, data sharing, or results before executing.
2. Start with a read-only check of authentication and available resources. Use the user's authorized Google account. Keep OAuth codes, client secrets, tokens, and service account keys in their credential stores and out of chats, job inputs, uploaded files, environment arguments, and logs.
3. Inspect the code and inputs that will go to Colab. Transfer only what the job needs and the user has authorized for remote processing. Check dependencies, including build or package configuration, for embedded credentials. Confirm a paid accelerator or higher-memory allocation when it can consume quota the user has not already authorized.
4. Isolate each job in a named session and keep track of the resources opened for that job. Use explicit time limits where supported. On interruption or timeout, determine the state of the job before launching it again.
5. Check execution status and the requested outputs. Retrieve supported artifacts to a user-approved destination and verify them before releasing the runtime. Report errors, output limitations, and the location of saved artifacts.
6. Attempt cleanup after success or failure. Release resources allocated for the job when authorized and leave pre-existing resources in place unless the user has requested their removal. Report cleanup failures and the IDs or names of any resources still active.
