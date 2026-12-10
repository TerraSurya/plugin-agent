import { Plugin } from "@opencode/plugin";

export default Plugin.define({
  id: "example-command-guard",
  async setup(ctx) {
    ctx.shell.hook("create.before", (event) => {
      event.timeout = Math.min(event.timeout, 60_000);
    });

    ctx.permission.hook("evaluate", (event) => {
      if (typeof event.pattern === "string" && event.pattern.includes(".env")) {
        event.effect = "deny";
      }
    });
  },
});
