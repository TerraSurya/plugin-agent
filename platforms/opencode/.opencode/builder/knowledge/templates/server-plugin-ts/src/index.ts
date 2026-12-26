import { Plugin } from "@opencode/plugin";

export default Plugin.define({
  id: "{{PLUGIN_NAME}}",
  async setup(ctx) {
    await ctx.storage.set("loaded", true);

    await ctx.tool.transform((editor) => {
      editor.add({
        name: "{{TOOL_PREFIX}}_status",
        description: "Report status for {{PLUGIN_NAME}}.",
        input: {
          type: "object",
          properties: {},
          additionalProperties: false,
        },
        async execute() {
          return "{{PLUGIN_NAME}} is active.";
        },
      });
    });
  },
});
