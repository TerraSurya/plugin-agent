# Maintaining upstream components in Plugin Agent

An *upstream* is the original source of a component, such as an MCP service provider, a package publisher or the owner of a skill repository. Use the upstream distribution when it works for the plugin target. Keep configuration, wrappers and platform-specific changes in Plugin Agent.

For routine updates, open a pull request (PR) that changes the pinned version and run the existing CI checks. Open an issue when you need to track remaining work or a decision.

## Choose an integration method

| Upstream component | How to integrate it | How to update it |
| --- | --- | --- |
| Provider-hosted remote MCP server | Configure the endpoint, transport and authentication for each target. Pin the API version if the provider supports it. | The provider updates the server. Monitor the changelog and deprecation notices. Test the tool names, input schemas and authentication that the plugin relies on. |
| Local MCP server or CLI distributed as a package | Use the upstream publisher's package. Pin the version in the manifest or launcher and commit the lockfile when available. For a user-managed CLI on `PATH`, document the tested version and how to check it. | Dependabot or Renovate can propose updates for dependencies they detect in manifests. Pins that appear only in launchers need extra configuration or a manual PR. |
| Skill, template, asset or MCP server distributed as source | Use a release artifact you have permission to distribute, or copy the required files from a specific commit (vendoring). Record the full commit SHA and retain required licenses and attribution. | Start with a manual PR. Compare the old and new snapshots, import the reviewed commit and reapply local changes. |
| Component that repeatedly needs local changes | Keep a small wrapper or patch if it meets your needs. Submit generally useful fixes upstream. | Consider a fork only if the component is essential, the changes need long-term maintenance, the license permits it and a maintainer can track releases and address security issues. |

If an update is difficult, temporarily keep a reviewed version that remains suitable. Open an issue with the reason, an owner and a date to reassess. If the component is optional and a suitable alternative exists, replace or disable the integration.

Public access to a repository alone does not grant permission to redistribute its code. If the license is unclear, obtain written permission or choose an alternative before distributing a copy. See [Choose a License](https://choosealicense.com/no-permission/).

## Record the source and version

Add an **Upstream** section to the component README. For shared sources without a README, use the plugin README. Keep runtime pins in the relevant manifest, lockfile or launcher and link to that file from the section.

Record the following details.

- Component name, upstream URL, registry or release channel and exact package name.
- Integration method and affected targets. Examples include a remote MCP server, a CLI on `PATH`, a managed package and a source snapshot.
- Tested version or commit SHA. For downloads, include a checksum from a trusted source when available. For unversioned remote services, record the contract you tested and the verification date.
- For vendored code, the original subdirectory, local destination, license or permission and local patches. The plugin and its upstream component may have different versions.
- Reviewer, test steps and instructions for restoring the last version that passed.

## Prepare an update PR

1. Read the changelog and advisories. Confirm the project and publisher, then review changes to tools, permissions, credentials and filesystem access. For skills, inspect `SKILL.md`, its references and any bundled scripts.
2. Update the plugin source in `plugins/<id>/` (core) or [plugin-agent-catalog](https://github.com/TerraSurya/plugin-agent-catalog) (application plugins). Keep target-specific changes in `variants/`. Separate source imports from local patches so reviewers can trace each change. Rebuild the packages from source.
3. Run the commands below from the repository root and any component-specific suites listed in the workflow. For MCP servers, test startup and `tools/list` with test data and no production credentials. For CLIs, test the commands the skill uses. Run smoke tests on affected targets and environments, including login or simulator checks when needed.

   ```bash
   pa catalog --verify
   python3 -m unittest discover -s tests -v
   ```

4. Include the old and new pins, a link to the upstream release or diff, the impact on each target, test results and rollback instructions. After review and CI pass, merge the PR, rebuild the packages and follow each target's installation instructions.

If a regression occurs, restore the previous pin or snapshot and its lockfile, then rebuild the packages. For a remote service, restore a configuration the provider still supports or temporarily disable the integration.

## Decide when to use issues, bots and CI

| Situation | Recommended action |
| --- | --- |
| You can test the new version and diff immediately | Open a single PR, manually or through a bot. |
| A breaking change, license, patch, migration or unavailable test blocks the update | Open one Plugin Agent issue with the current pin, intended version, blocker, owner and completion criteria. Link the update PR when ready. |
| The fix belongs upstream | Open an upstream issue or PR if none exists. Report security problems through the upstream project's private reporting channel. |
| A bot supports the dependency file | Start with weekly Dependabot checks for GitHub Actions in `/`. Dependabot proposes PRs and the [existing workflow](../.github/workflows/ci.yml) validates them. Keep review before merge. See the [Dependabot documentation](https://docs.github.com/en/code-security/concepts/supply-chain-security/about-the-dependabot-yml-file). |
| A pin appears only in a wrapper or metadata, or a skill is copied from GitHub | A [Renovate custom manager](https://docs.renovatebot.com/modules/manager/regex/) can read pins and monitor the [GitHub Releases datasource](https://docs.renovatebot.com/modules/datasource/github-releases/). Start with manual snapshot imports. If updates become frequent, schedule a check that reads release metadata and opens or updates one PR per component. Define the import and test steps separately. |

CI runs on PRs and pushes to `main`. Require these checks for update PRs. Leave automatic merging and publishing off initially, especially for changes to MCP servers, skills, launchers and snapshots. Test external changes with least-privilege tokens and no production secrets. See [Secure use of GitHub Actions](https://docs.github.com/en/actions/reference/security/secure-use).

## Priorities for current plugins

1. **Zotero Cite** — Both Antigravity launchers share a [runtime pin](https://github.com/TerraSurya/zotero-cite/blob/main/requirements-runtime.txt) in a dedicated plugin environment. Repeat the [runtime setup](https://github.com/TerraSurya/zotero-cite/blob/main/README.md#install-the-mcp-runtime) after changing the pin. PyPI version `0.18.1` was reported as compromised. If you ran that version, follow the incident response guidance from the advisory and maintainers. See [issue #8](https://github.com/TerraSurya/plugin-agent/issues/8), the [GitHub advisory](https://github.com/advisories/GHSA-997x-r2vh-w8r5) and the [upstream report](https://github.com/54yyyu/zotero-mcp/issues/955).
2. **OpenPLC & Factory I/O** — The repository no longer includes the third-party MCP source. Users clone and build the MCP server locally, then set `OPENPLC_FACTORYIO_SOURCE` as described in the [Factory I/O guide](https://github.com/TerraSurya/plugin-agent-catalog/blob/main/plugins/openplc-factoryio/files/README.md). Test the native Antigravity integration and the read-only gateway on the other local targets. See [issue #9](https://github.com/TerraSurya/plugin-agent/issues/9).
3. **Colab** — The [manifest](https://github.com/TerraSurya/plugin-agent-catalog/blob/main/plugins/colab/plugin-source.json) connects ChatGPT web to a remote MCP server and uses a CLI on `PATH` for four local targets. When the integration or service changes, follow the [web setup guide](https://github.com/TerraSurya/plugin-agent-catalog/blob/main/plugins/colab/variants/chatgpt-web/files/README.md) to test OAuth and `list_runtimes`. For local targets, record the tested CLI version and update the installation instructions if commands change.

On December 15, 2026, a review of the [OpenPLC MCP repository](https://github.com/setyanoegraha/openplc-factoryio-mcp) found no license in its GitHub metadata or at the root of its default branch. Plugin Agent therefore stopped distributing the third-party source snapshot.

Dependabot checks GitHub Actions weekly. Automate custom pins when the frequency of updates justifies it.
