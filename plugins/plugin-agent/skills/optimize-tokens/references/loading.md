# Choose skill delivery

Use native discovery for the core operator. Its `metadata` field `pa-delivery: native` keeps the skills out of gateway search, loading and resource reads. The separate `pa mcp-author` process provides authoring tools.

For a large pack, whole dependency closures, a zero-file project or a client without native lazy loading, consider one explicitly enabled read-only gateway:

```sh
pa mcp-gateway --root ./large-pack
```

Avoid mounting that same pack natively. A gateway root exposes eligible skills under it. Check `search_skills`, `load_skill` and `read_skill_resource` with a known item. Verify that its prerequisites fit the requested budget. Move long tables into local `references/` files, retain action steps in the body and compare `pa budget` before and after. Inspect the diff from `pa reduce` before adopting any rewrite.
