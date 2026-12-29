# Architecture decision records

Use this index to find the rule a change must preserve. For the alternatives and approval, follow the Discussion. For what actually shipped, follow the delivery issue through its merged PR to the release.

| ID and decision | Status | Accepted | Scope and successors |
| --- | --- | --- | --- |
| [ADR-0001 · Record durable decisions alongside Discussions](0001-decision-ownership.md) | Accepted | 2026-12-29 · [#255](https://github.com/TerraSurya/plugin-agent/issues/255) | Plugin Agent pilot · no successor |

## Propose a decision

1. Start with a Discussion when changing ownership, persisted formats, trust boundaries, public contracts or compatibility guarantees. Keep routine fixes in issues and PRs. Leave historical decisions where they are.
2. Copy the [template](template.md) to the next unused `NNNN-short-title.md`. Use the owning repository and stable ID together, independent of the release number. Link the record from the Discussion, delivery issues and affected Charters. Other repositories link to the owner and track their own consumers.
3. Review the text and index in a PR. Record the owner's explicit decision and date. Keep rejected and withdrawn proposals searchable. A merge alone cannot establish acceptance. A release can contain no ADRs.

## Follow a decision across releases

- Keep the acceptance date and original Charter when work moves. Update only unfinished delivery issues, their PRs, dependencies, Project fields and affected Charters. Preserve closed milestones. At audit time compare each consumer's tests, merged revision and release with the accepted scope. Report missing evidence or mismatches before changing status.
- Correct wording through review. For a changed guarantee, propose a successor. Once accepted, link both records and update the index. For partial replacement, name the replaced clauses and the consumers still bound by the original. Rejected successors leave the original in force.
- Record rollbacks against affected deliveries. For an emergency exception link the owner, reason, expiry and follow-up. Changing direction still needs a decision. Link only public, sanitized evidence.

See [the OpenCode example](0001-decision-ownership.md#worked-example-of-opencode-inventory) and [release checks](../releases.md).
