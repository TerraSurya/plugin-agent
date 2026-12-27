import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Plugin } from "@opencode/plugin";

const PLUGIN_DIR = path.dirname(fileURLToPath(import.meta.url));
const WORKSPACE_ROOT = path.resolve(PLUGIN_DIR, "..", "..", "..");
const BUILDER_DIR = path.join(WORKSPACE_ROOT, ".opencode", "builder");
const SCRIPTS_DIR = path.join(BUILDER_DIR, "scripts");
const KNOWLEDGE_DIR = path.join(BUILDER_DIR, "knowledge");

const ALLOWED_TOPICS = new Set([
  "server-plugin-spec",
  "tui-gui-rpc-spec",
  "sdk-embedding-spec",
  "project-customizations-spec",
  "v1-to-v2-and-host-notes",
  "opencode-config.schema",
  "plugin-package.schema",
  "frontmatter.schema",
]);

function runPythonJson(scriptName: string, args: string[]): string {
  const scriptPath = path.join(SCRIPTS_DIR, scriptName);
  return execFileSync("python3", ["-B", scriptPath, ...args], {
    encoding: "utf-8",
    cwd: WORKSPACE_ROOT,
    timeout: 60_000,
  });
}

export default Plugin.define({
  id: "opencode-plugin-builder",
  async setup(ctx) {
    await ctx.tool.transform((editor) => {
      editor.add({
        name: "opencode_builder_list_templates",
        description: "List available OpenCode v2 plugin templates from the local Plugin Builder.",
        input: {
          type: "object",
          properties: {},
          additionalProperties: false,
        },
        async execute() {
          return runPythonJson("scaffold_plugin.py", ["--list-templates"]);
        },
      });

      editor.add({
        name: "opencode_builder_scaffold",
        description: "Scaffold an OpenCode v2 plugin from a template into platforms/opencode/<name> (or an optional custom target_dir).",
        input: {
          type: "object",
          properties: {
            template: { type: "string" },
            name: { type: "string" },
            target_dir: { type: "string" },
            force: { type: "boolean" },
          },
          required: ["template", "name"],
          additionalProperties: false,
        },
        async execute(args: { template: string; name: string; target_dir?: string; force?: boolean }) {
          const cliArgs = [
            "--template",
            args.template,
            "--name",
            args.name,
            "--json",
          ];
          if (args.target_dir) {
            cliArgs.push("--target-dir", args.target_dir);
          }
          if (args.force) {
            cliArgs.push("--force");
          }
          return runPythonJson("scaffold_plugin.py", cliArgs);
        },
      });

      editor.add({
        name: "opencode_builder_validate",
        description: "Validate an OpenCode v2 plugin or .opencode project bundle strictly.",
        input: {
          type: "object",
          properties: {
            target_dir: { type: "string" },
            strict: { type: "boolean" },
          },
          required: ["target_dir"],
          additionalProperties: false,
        },
        async execute(args: { target_dir: string; strict?: boolean }) {
          const cliArgs = ["--json"];
          if (args.strict !== false) {
            cliArgs.push("--strict");
          }
          cliArgs.push("--", args.target_dir);
          return runPythonJson("validate_plugin.py", cliArgs);
        },
      });

      editor.add({
        name: "opencode_builder_reference",
        description: "Read a curated OpenCode v2 specification or schema from the local knowledge base.",
        input: {
          type: "object",
          properties: {
            topic: {
              type: "string",
              enum: [
                "server-plugin-spec",
                "tui-gui-rpc-spec",
                "sdk-embedding-spec",
                "project-customizations-spec",
                "v1-to-v2-and-host-notes",
                "opencode-config.schema",
                "plugin-package.schema",
                "frontmatter.schema",
              ],
            },
          },
          required: ["topic"],
          additionalProperties: false,
        },
        async execute(args: { topic: string }) {
          if (!ALLOWED_TOPICS.has(args.topic)) {
            throw new Error(`Unknown knowledge topic: ${args.topic}`);
          }
          const isSchema = args.topic.endsWith(".schema");
          const targetPath = isSchema
            ? path.join(KNOWLEDGE_DIR, "schemas", `${args.topic}.json`)
            : path.join(KNOWLEDGE_DIR, "references", `${args.topic}.md`);
          if (!existsSync(targetPath)) {
            throw new Error(`Unknown knowledge topic: ${args.topic}`);
          }
          return readFileSync(targetPath, "utf-8");
        },
      });
    });
  },
});
