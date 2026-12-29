# ADR-0001 · Record durable decisions alongside Discussions

| Field | Value |
| --- | --- |
| Owner and scope | TerraSurya/plugin-agent · repository owner · local documentation pilot |
| Status | Accepted |
| Proposed | 2026-12-28 · [Discussion #283](https://github.com/TerraSurya/plugin-agent/discussions/283) |
| Decision | 2026-12-29 · [owner approval](https://github.com/TerraSurya/plugin-agent/discussions/283#discussioncomment-20854202) · [#285](https://github.com/TerraSurya/plugin-agent/issues/285) · [Charter #255](https://github.com/TerraSurya/plugin-agent/issues/255) |
| Related records | No predecessor or successor |

## Context and alternatives

A decision can outlive the milestone that accepted it. A Discussion preserves the reasoning, but a reader checking out a release needs a stable reference for the guarantee. Copying the full decision into every Charter risks conflicting revisions.

## Decision

1. Keep proposals, alternatives and explicit owner approval in GitHub Discussions. Preserve the existing trail.
2. Maintain one reviewed statement of each new durable decision in the owning repository, indexed by stable ID. Start with this record, the [index](README.md) and [template](template.md).
3. Track delivery per consumer in issues, PRs and release evidence. A scheduled change can remain unshipped after acceptance.

## Consequences and recovery

Maintainers must keep links current. Existing Discussions and release tags keep their meaning. This pilot changes no file formats, host capabilities or approval gates. If an index link breaks, locate the record by ID in Git history and repair the link through review. A rollback of a consumer changes its delivery evidence. Retiring the pilot requires an owner decision and preservation of the existing records.

For example, if a later decision moves only the index to a shared catalog, it would replace the indexing part of clause 2. Link both records upon acceptance. Local record ownership, the Discussion trail and consumer checks would still apply. No such move has been approved.

## Delivery evidence

[Implementation #293](https://github.com/TerraSurya/plugin-agent/issues/293) tracks review and verification of the pilot. [Workflow #244](https://github.com/TerraSurya/plugin-agent/issues/244) supplies the audit process. Readers of the contributor guide and documentation index need both entry points. Other repositories retain their own policies. No release is implied by this decision.

## Worked example of OpenCode inventory

The same read-only behavior reached two Linux interfaces at different times. This example traces existing evidence without assigning an ADR retroactively.

| Consumer | Issue and Charter | Merged change | Verified scope |
| --- | --- | --- | --- |
| CLI | [#210](https://github.com/TerraSurya/plugin-agent/issues/210) · [#212](https://github.com/TerraSurya/plugin-agent/issues/212) | [PR #236](https://github.com/TerraSurya/plugin-agent/pull/236) | [v0.8.0](https://github.com/TerraSurya/plugin-agent/releases/tag/v0.8.0) introduced Linux inventory. Cockpit still needed its own delivery. |
| Cockpit and CLI | [#277](https://github.com/TerraSurya/plugin-agent/issues/277) · [#273](https://github.com/TerraSurya/plugin-agent/issues/273) | [PR #281](https://github.com/TerraSurya/plugin-agent/pull/281) | [v0.8.1](https://github.com/TerraSurya/plugin-agent/releases/tag/v0.8.1) added read-only inspection in Cockpit and corrected CLI filtering. |
| Guides and bundled skill | [#294](https://github.com/TerraSurya/plugin-agent/issues/294) · [#255](https://github.com/TerraSurya/plugin-agent/issues/255) | Follow the documentation issue for PR and checks | Track publication separately for the five platform packages. |

Check [the inventory contract](../plugin-inventory.md#inspect-opencode-configuration) against each interface. A declaration does not prove activation. If the host query fails, correct the configuration or CLI access and repeat the query. An error must never be interpreted as an empty inventory or permission to install. Existing consumers can keep reading declarations. Managed writes would require a separate decision.
