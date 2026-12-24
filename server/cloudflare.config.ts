import { bindings, defineConfig, exports } from "cf/config";
import { setup } from "./scripts/setup-key.ts";

/**
 * The name is part of the address, https://<name>.<your account>.workers.dev, and the data belongs to it. The app has been called Raftmates
 * since 1.0.1, but this stays: under another name Cloudflare would start a second, empty group.
 */
const name = "be-tracker";
const own = (exportName: string) => bindings.durableObject({ worker: name, exportName });
const table = exports.durableObject({ storage: "sqlite" });

export default defineConfig(({ mode }) => {
  const test = mode === "test";
  return {
    worker: {
      name,
      entrypoint: test ? "tests/worker-entry.ts" : "src/worker/index.ts",
      compatibilityDate: "2026-12-01",
      compatibilityFlags: ["nodejs_compat"],
      observability: { enabled: true },
      // Only these paths reach the Worker. Everything else is a static file (the page behind links, and the downloads), which is free and unlimited.
      assets: { notFoundHandling: "single-page-application", runWorkerFirst: ["/api/*", "/mcp"] },
      env: {
        HUB: own("Hub"),
        FILES: own("FileStore"),
        VAULT: own("Vault"),
        ASSETS: bindings.assets(),
        // The Worker only knows the fingerprint of the setup key. The key itself stays on this computer, in setup-key.txt.
        SETUP_HASH: bindings.text(setup()),
        BUILD: bindings.text(process.env.BUILD ?? (test ? "t1" : Date.now().toString(36))),
      },
      // Where all data lives. Never take one away or rename it: Cloudflare would delete what is in it.
      exports: { Hub: table, FileStore: table, Vault: table },
    },
  };
});
