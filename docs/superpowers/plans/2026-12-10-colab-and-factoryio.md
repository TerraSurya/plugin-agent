# Colab and Factory I/O Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans for inline execution. Steps use checkbox syntax.

**Goal:** Ship Colab for Codex local and prepare its official web MCP connection. Ship OpenPLC and Factory I/O for Codex local.

**Architecture:** Use three installable packages for the two workflows. The local Colab skill uses the existing CLI. Factory I/O launches the existing TypeScript MCP server from its checkout, using the explicitly configured source path or the launcher’s own source checkout. Colab web sends MCP requests to Google's official endpoint.

**Tech Stack:** Agent Plugins 1.0, the existing Codex builder and marketplace, POSIX shell, Node.js MCP stdio, Google Colab remote MCP and OAuth.

**Approved design:** Factory I/O runs locally. Colab runs locally and can use ChatGPT web where Google OAuth is configured. The first authenticated web test lists runtimes.

## Package and verify

- [x] Add tests for marketplace entries, declared surfaces, the Google MCP endpoint, and Factory I/O trusted launcher discovery, screenshot window ownership, and tool filtering in fixtures.
- [x] Confirm those tests fail before the packages exist.
- [x] Build `codex/colab-cli` as a local skill package using the existing workflow and references. Document interactive sign-in, bounded jobs, artifact retrieval, and cleanup.
- [x] Build `codex/openplc-factoryio` as a local stdio package. Resolve the original launcher from the plugin’s source checkout or a configured absolute path. Expose only read operations. Capture only a visible simulator-owned window.
- [x] Build `codex/colab-web` against the official Colab MCP, using a provided Google OAuth client. Document runtime and session ownership, OAuth setup, and first read-only test.
- [x] Register the packages in the existing Codex marketplace. Run strict validation, the Codex tests, and installation checks in a temporary Codex profile. Verify the Google endpoint and report the result of the authenticated test separately.

## Verification outcomes

- Local Colab listed sessions using the existing Google OAuth session.
- A temporary Codex profile installed all three packages and the Factory I/O MCP returned status. The simulator process was stopped and the loopback API refused the connection, so live window capture remains unverified.
- The official Colab endpoint answered the read-only probe with an OAuth requirement. Complete the authorized ChatGPT web smoke test after registering a Google OAuth client.
- The Git repository has no initial commit. Implementation stayed in the existing checkout and installation tests ran in temporary profiles.
