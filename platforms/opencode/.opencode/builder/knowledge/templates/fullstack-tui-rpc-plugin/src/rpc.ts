import { Rpc } from "@opencode/plugin/rpc";

export const PluginRpc = Rpc.define({
  id: "{{PLUGIN_NAME}}",
  methods: {
    status: {
      input: {
        type: "object",
        properties: {},
        additionalProperties: false,
      },
      output: {
        type: "object",
        properties: { ok: { type: "boolean" } },
        required: ["ok"],
        additionalProperties: false,
      },
    },
  },
});
