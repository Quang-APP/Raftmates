import { execFile } from "node:child_process";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { setup } from "../scripts/setup-key.ts";
import { startServer } from "./server";

const cf = (args: string[]) => new Promise<{ code: number; out: string }>((ok) => execFile(process.execPath, ["node_modules/cf/bin/cf", ...args], { env: { ...process.env, CI: "1", CLOUDFLARE_TELEMETRY_DISABLED: "1", RAFTMATES_SETUP_KEY: "a-key-that-stays-here" } }, (e, so, se) => ok({ code: (e as any)?.code ?? 0, out: so + se })));
const all = (d: string): string[] => readdirSync(d).flatMap((n) => { const p = join(d, n); return statSync(p).isDirectory() ? all(p) : [p]; });

test("what is deployed has the fingerprint of the key, never the key or the switches of the tests", async () => {
  const r = await cf(["build"]); expect(r.code, r.out).toBe(0);
  const files = all(".cloudflare/output").map((p) => [p, readFileSync(p, "latin1")] as const), text = files.map((f) => f[1]).join("\n");
  expect(text).toContain(setup("a-key-that-stays-here")); expect(text).not.toContain("a-key-that-stays-here"); expect(text).not.toContain("__test"); expect(text).not.toContain("test-setup-key");
  const c = JSON.parse(files.find((f) => f[0].endsWith("worker.config.json"))![1]);
  expect(c.name).toBe("be-tracker"); for (const n of ["Hub", "FileStore", "Vault"]) expect(JSON.stringify(c.exports[n]), n).toContain("sqlite");
  // Files of a deployment may not be larger than 25 MiB each on the free plan.
  for (const p of all("site")) expect(statSync(p).size, p).toBeLessThan(25 * 1024 * 1024);
}, 60000);
test("the page behind a link is served with its safety headers", async () => {
  const s = await startServer("production"); try {
    const home = await fetch(s.url + "/"), html = await home.text(), csp = home.headers.get("content-security-policy")!; expect(csp).toContain("default-src 'none'"); expect(csp).toContain("frame-ancestors 'none'"); expect(home.headers.get("x-content-type-options")).toBe("nosniff"); expect(home.headers.get("referrer-policy")).toBe("no-referrer"); expect(html).not.toMatch(/<script(?![^>]*src=)/); expect(html).not.toMatch(/ on\w+=| style=/);
    const deep = await fetch(s.url + "/join"); expect(deep.status).toBe(200); expect(await deep.text()).toBe(html);
    for (const m of html.matchAll(/(?:src|href)="(\/(?!download)[^"]+)"/g)) { const r = await fetch(s.url + m[1]); expect(r.status, m[1]).toBe(200); expect(r.headers.get("content-type"), m[1]).not.toContain("text/html"); }
    expect((await fetch(s.url + "/api/state")).status).toBe(200); expect((await fetch(s.url + "/api/__test/sql", { method: "POST", body: "SELECT 1" })).status).toBe(401);
  } finally { await s.stop(); }
}, 60000);
