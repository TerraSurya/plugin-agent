# Connect Google Colab to ChatGPT

1. Select a Google Cloud project and enable `colaboratory.googleapis.com`. Configure the Google Auth Platform consent screen and audience. When using an external app in Testing, add the Google account that will sign in as a test user. [Enable the product API](https://docs.cloud.google.com/mcp/enable-disable-mcp-servers)
2. In ChatGPT Plugins, add a custom MCP server using the endpoint `https://colaboratory.googleapis.com/mcp` over Streamable HTTP. Use an account and workspace that allow custom MCP servers. Copy the redirect URI shown in the connection flow. [Connect and test an MCP server in ChatGPT](https://developers.openai.com/plugins/deploy/connect-chatgpt)
3. Create a **Web application** OAuth client in Google Auth Platform and register that exact redirect URI under **Authorized redirect URIs**. Google requires a registered client for this connection. [Google OAuth client configuration](https://docs.cloud.google.com/mcp/set-up-authentication-mcp-servers)
4. In ChatGPT's OAuth setup, provide the registered client ID and secret in the connection form. If the form requests them, use the following endpoints and scope. Keep secrets in the connection settings.
   - Authorization URL `https://accounts.google.com/o/oauth2/v2/auth`
   - Token URL `https://oauth2.googleapis.com/token`
   - OAuth scope `https://www.googleapis.com/auth/colaboratory`
5. Sign in using the Google account that will run the jobs. Start a new ChatGPT conversation with the connection enabled and call `list_runtimes` first. An empty list is a successful read-only check. If ChatGPT cannot complete the pre-registered OAuth flow, report the connection as unavailable and inspect the OAuth redirect and workspace settings before attempting any runtime allocation. [Official Colab MCP reference](https://developers.google.com/colab/api/reference/mcp)
