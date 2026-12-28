import { defineConfig } from "@playwright/test";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// The real engine behind the real interface, with a throwaway history.
process.env.E2E_DIR ??= mkdtempSync(join(tmpdir(), "afterdisk-e2e-"));

export default defineConfig({
  testDir: "tests",
  workers: 1,
  timeout: 30_000,
  use: {
    trace: "retain-on-failure",
    baseURL: "http://localhost:5177",
    channel: process.env.CI ? undefined : "chrome",
    viewport: { width: 1280, height: 820 },
    locale: "en-US",
    timezoneId: "UTC",
  },
  webServer: [
    {
      command: "cargo run -q --release -p afterdisk-app --example bridge",
      cwd: "../..",
      port: 4877,
      timeout: 600_000,
      env: { AFTERDISK_DATA: join(process.env.E2E_DIR, "data") },
    },
    { command: "node node_modules/vite/bin/vite.js", port: 5177 },
  ],
});
