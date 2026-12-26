import { Plugin } from "@opencode/plugin";

export default Plugin.define({
  id: "{{PLUGIN_NAME}}",
  async setup(ctx) {
    ctx.shell.hook("create.before", (event) => {
      event.timeout = Math.min(event.timeout, 60_000);
    });
  },
});
