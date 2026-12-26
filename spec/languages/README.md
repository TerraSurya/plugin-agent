# Language profiles and opt-in authoring tracks

Run the following in an empty working directory with `pa` on PATH. Choose a license you can grant for your own plugin. Start with a Git commit if you want a rollback preview.

```sh
git init
git commit --allow-empty -m "Start example"
pa track setup
pa track new greet --plugin hello
# Edit .plugin-agent/authoring/tracks/greet/spec.md and plan.md
pa track approve greet
pa track start greet
pa init hello --target cursor --license MIT --mcp-lang go --hook-lang sh
pa track review
pa track status
pa track revert greet --phase 3 --dry-run
```

`pa init` always creates a skill. `--lang` supplies a default for all three executable roles. Use `--cli-lang`, `--hook-lang` and `--mcp-lang` to override it or request individual roles. The authoring MCP tool accepts the equivalent underscore names. Each component references its entry point under `files/starters/<language>/` in `plugin-source.json`. A shared language uses one program with distinct modes. The generated files are also included under `starters/` in a build. Runtime registration is explicit. Review the code, configure the relevant target's launch command and arguments, and check host capabilities before enabling execution.

| Profile | Local prerequisites | Distribution |
| --- | --- | --- |
| `sh` | POSIX shell and jq | Runner |
| `python` | Python 3.10+ | Runner |
| `typescript` | Node.js 22.18+ with type stripping | Runner |
| `go` | Go | Compiled release asset |
| `rust` | Cargo with `serde_json` cached for offline checks | Compiled release asset |
| `java` | JDK 17+ and jq | Runner |

The embedded TOML profiles specify build and check argument lists, run modes, packaging and minimum component risk tiers. Build a disposable copy of the starter directory using its generated README. Keep binary outputs out of `files/`. Release assets require separate compilation and distribution.

- `cli` prints a sample result. `hook` reads one JSON object from stdin and writes `{"continue":true}` to stdout. Both use Tier 1.
- `mcp` is a Tier 2 persistent stdio skeleton. It handles initialization, ping, notifications and an empty tools list over newline-delimited JSON-RPC. Implement tool calls and host-specific checks before deployment.
- For Java, run `java Starter mcp` or `java Starter http` from the compiled directory alongside `protocol.jq`. The HTTP sample accepts local JSON POST requests at the loopback URL on stderr. It rejects browser origins and has no authentication or streaming. Keep it local. Prefer a persistent JVM for MCP and avoid JVM startup on every `PreToolUse` or `PostToolUse` hook.

## Inspect upstream versions

```sh
pa --json inspect --provider go github.com/google/uuid
pa --json inspect --provider java com.google.code.gson:gson
```

Unpinned coordinates are sent over HTTPS using `curl` to the public [Go proxy](https://go.dev/ref/mod#module-proxy) or [Maven Central](https://maven.apache.org/repositories/metadata.html). Maven prefers `release` and falls back to `latest`. Keep private coordinates offline by supplying `module@v1.2.3` or `group:artifact:1.2.3`. Pins are parsed locally without verifying publication, licensing or an executable entry point.

## Track behavior

- Run from the project root. Setup preserves existing context and stores notes, specs, plans and state under `.plugin-agent/authoring/`. For a standalone directory with `plugin-source.json`, omit `--plugin`. In a repository with multiple plugins, select the ID under `plugins/` when creating the track.
- `new` creates a Draft. Review the spec and record approval with `approve`, then `start` moves it to Implementing. `review [slug]` selects the only implementing track when no slug is given. A successful review records Verified. Review a completed track again by name after edits. A failed or interrupted recheck returns the track to Implementing. `status` compares source content with the reviewed snapshot for `build_ready`.
- Review validates the contract, runs the built-in `pa check` for every declared target, checks the license declaration and risk tiers, and scans source files for symlinks, common credentials and machine-local paths. It runs embedded compile or syntax checks in temporary directories for the selected starter entries. It never launches a generated server or hook. The scan is heuristic and the license check does not establish redistribution rights. Run customized project tests and host checks separately.
- `revert` is preview-only even without `--dry-run`. Phases 1, 2 and 3 use the Git HEAD at draft, approval and implementation respectively. The default is phase 1. The preview includes committed, staged, unstaged and untracked non-ignored paths since the baseline, excluding the authoring directory. It can include unrelated work. A dirty baseline, runtime files, lockfiles or a managed overlay trigger warnings. A phase started without a commit cannot be previewed. No files are restored and the runtime manifest, lock and overlay remain untouched.
