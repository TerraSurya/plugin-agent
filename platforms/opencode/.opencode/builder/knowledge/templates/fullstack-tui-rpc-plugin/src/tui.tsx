import { Plugin } from "@opencode/plugin/tui";

export default Plugin.define({
  id: "{{PLUGIN_NAME}}.tui",
  setup(context) {
    context.ui.toast.show({
      message: "{{PLUGIN_NAME}} TUI loaded",
      variant: "info",
    });
  },
});
