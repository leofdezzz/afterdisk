import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5177,
    strictPort: true,
    // Development in a plain browser: `cargo run -p afterdisk-app --example bridge`.
    proxy: { "/rpc": "http://127.0.0.1:4877" },
  },
  build: { target: ["chrome110", "safari16"], chunkSizeWarningLimit: 800 },
});
