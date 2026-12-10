import { Plugin } from "@opencode/plugin";

export default Plugin.define({
  id: "{{PLUGIN_NAME}}",
  async setup(ctx) {
    await ctx.storage.set("loaded", true);
  },
});
