# Google Colab in ChatGPT

Connect the official Google Colab MCP server over Streamable HTTP with a registered Google OAuth web client. The [setup guide](skills/colab/references/setup.md) walks through the OAuth registration and read-only connection test.

The [Colab skill](skills/colab/SKILL.md) uses dedicated sessions and returns text results. File transfers depend on access to Google's runtime file transfer API from the ChatGPT environment.
