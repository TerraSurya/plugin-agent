# Upstream review

Use `pa sniff <folder>` to identify a checkout or marketplace. Inspect package metadata with `pa inspect --provider <kind> <target>`. A version proves neither provenance nor permission to redistribute. Compare the official source, exact release, license, notices and required services.

| Source | Example | Record |
| --- | --- | --- |
| Git | HTTPS repository | Immutable commit and license at that revision |
| npm, pypi, cargo, homebrew | Versioned package | Runner, platform and tested invocation |
| go, java | `example.org/tool@v1.2.3`, `org.example:tool:1.2.3` | Module or Maven coordinate, artifact and entry point |
| release-asset | Publisher download | OS, architecture, version and verified digest |
| remote-http | HTTPS MCP endpoint | Authentication scheme and external data boundary |

Unpinned Go and Java coordinates reach public registries. Avoid sending private names. Keep credentials in runtime configuration. When redistribution is uncertain, document installation and keep the dependency external.

Use one source per ID. Extend an existing wrapper or place a new lightweight adapter in the application catalog. If maintaining an independent runtime, use a dedicated project and register its tested revision. Keep private integrations local. Copy third-party code only with approval and confirmed redistribution rights.

For multiple dependencies, repeat `--upstream` with a JSON object per dependency and set each component's `upstream` to its corresponding ID. Example declaration for an external runtime:

```json
{"id":"formatter","provider":"npm","url":"prettier","runner":"npx","mode":"package","riskTier":2}
```

Pin a reviewed version before deployment. Inspect generated arguments and test stdio without network credentials before enabling host access.
