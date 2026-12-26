import { defineConfig } from "wxt";
export default defineConfig({
  manifest: {
    name: "AIO-RPC",
    version: "0.1.0",
    description:
      "Share active media and high-level AI status with the local AIO-RPC daemon.",
    permissions: ["tabs", "storage"],
    host_permissions: ["https://*/*", "http://127.0.0.1/*"],
    browser_specific_settings: {
      gecko: {
        id: "aio-rpc@local.invalid",
        strict_min_version: "140.0",
        data_collection_permissions: { required: ["none"] },
      },
    },
  },
});
