import { Err, json } from "./util";
export { FileStore, Vault } from "./files";
export { Hub } from "./hub";
import type { FileStore, Vault } from "./files";
import type { Hub } from "./hub";
import { dropFile, serveFile, putChunk } from "./serve";
import { MAIN, hubName, spaceOfKey, split } from "./spaces";
import { bearer } from "./util";

export interface Env {
  HUB: DurableObjectNamespace<Hub>;
  FILES: DurableObjectNamespace<FileStore>;
  VAULT: DurableObjectNamespace<Vault>;
  ASSETS: Fetcher;
  /** The fingerprint of the key that makes the group and resets the owner's password. See scripts/setup-key.ts. */
  SETUP_HASH?: string;
  BUILD?: string;
}

/**
 * The Worker itself does almost nothing: it checks where a request came from and passes it on.
 * That keeps every call far below the 10 ms of CPU the free plan allows.
 */
export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    if (!url.pathname.startsWith("/api/") && url.pathname !== "/mcp") return env.ASSETS.fetch(req);
    try {
      // Each space is an object of its own. Which one is meant stands in the address, or for agents in their key.
      const [space, path] = url.pathname === "/mcp" ? [spaceOfKey(bearer(req)), "/mcp"] : split(url.pathname), hub = env.HUB.getByName(space === MAIN ? MAIN : hubName(space));
      const f = path.match(/^\/api\/files\/([0-9a-z]{22})(?:\/(\d{1,4}))?$/);
      if (f && f[2] === undefined && (req.method === "GET" || req.method === "HEAD")) return await serveFile(req, env, hub, space, f[1]);
      if (f && f[2] !== undefined && req.method === "PUT") return await putChunk(req, env, hub, space, f[1], Number(f[2]));
      const d = path.match(/^\/api\/drop\/([\w-]{20,60})$/);
      if (d && (req.method === "PUT" || req.method === "POST")) return await dropFile(req, env, hub, space, d[1]);
      return await hub.fetch(req);
    } catch (e) {
      return fail(e);
    }
  },
} satisfies ExportedHandler<Env>;

export function fail(e: unknown): Response {
  if (e instanceof Err) return json({ error: e.code, message: e.message, ...e.extra }, e.status);
  const m = String((e as any)?.message ?? e);
  // The free plan stops with an error instead of a bill. Say so plainly.
  if (/exceeded|limit|quota|SQLITE_FULL|disk is full|Too many requests/i.test(m)) return json({ error: "quota", message: "The free daily limit is used up. It resets at 00:00 UTC." }, 503, { "retry-after": "600" });
  console.error(e);
  return json({ error: "server", message: "Something went wrong on the server" }, 500);
}
