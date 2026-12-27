import { spawn, type ChildProcess } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { newId } from "../src/shared/model";

/** Kept aside: the screen tests put a pretend browser's fetch in its place, and other people must not use that. */
const net = globalThis.fetch;
/** Two free ports, held open together so they differ. */
const port = () => new Promise<number>((ok) => { const s = createServer().listen(0, "127.0.0.1", () => { const p = (s.address() as any).port; s.close(() => ok(p)); }); });

/** Starts Cloudflare's own local runtime with an empty database, through `cf dev`. In "test" mode the Worker has a few extra switches; "production" is what gets deployed. */
type Server = { url: string; stop: () => Promise<void>; logs: () => string };
export async function startServer(mode: "test" | "production" = "test"): Promise<Server> {
  for (let i = 0; ; i++) try { return await start(mode); } catch (e) { if (i === 3 || !/already in use/i.test(String(e))) throw e; }
}
async function start(mode: string): Promise<Server> {
  const dir = mkdtempSync(join(tmpdir(), "raftmates-")), p = await port(), ip = await port();
  const env = { ...process.env, CLOUDFLARE_TELEMETRY_DISABLED: "1", CI: "1", NO_COLOR: "1", RAFTMATES_SETUP_KEY: "test-setup-key" } as any;
  const c: ChildProcess = spawn(process.execPath, ["node_modules/cf/bin/cf", "dev", "--mode", mode, "--", "--port", String(p), "--inspector-port", String(ip), "--ip", "127.0.0.1", "--persist-to", dir, "--show-interactive-dev-session=false"], { env, detached: true, stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  c.stdout!.on("data", (d) => (log += d)); c.stderr!.on("data", (d) => (log += d));
  const url = `http://localhost:${p}`;
  const stop = async () => { try { process.kill(-c.pid!, "SIGTERM"); } catch { /* gone */ } await new Promise((r) => setTimeout(r, 300)); try { process.kill(-c.pid!, "SIGKILL"); } catch { /* gone */ } rmSync(dir, { recursive: true, force: true }); };
  for (let i = 0; i < 160; i++) {
    try { if ((await net(url + "/api/state")).ok) return { url, stop, logs: () => log }; } catch { /* not up yet */ }
    if (c.exitCode !== null) break;
    await new Promise((r) => setTimeout(r, 250));
  }
  await stop();
  throw new Error("cf dev did not start\n" + log);
}

let homes = 0;
/** One person at one computer, each with an address of its own: limits count by address. */
export class Client {
  jar = "";
  /** Where the questions go: another place when this is somebody in a space. */
  api = "/api/";
  constructor(public url: string, public ip = `10.0.${++homes >> 8}.${homes & 255}`) {}
  /** The same person in one of their spaces. */
  in(r: { id: string; token: string }) { const c = new Client(this.url, this.ip); c.jar = r.token; if (r.id !== "main") c.api = `/api/~${r.id}/`; return c; }
  async raw(method: string, path: string, body?: unknown, headers: Record<string, string> = {}): Promise<Response> {
    const h: Record<string, string> = { ...(this.jar ? { authorization: "Bearer " + this.jar } : {}), ...headers };
    let b: any = body;
    if (body !== undefined && !(body instanceof Uint8Array) && typeof body !== "string") { b = JSON.stringify(body); h["content-type"] ??= "application/json"; }
    const r = await net(this.url + this.api + path, { method, headers: h, body: b, redirect: "manual" });
    if (/^(setup|login|join|reset|recover)$/.test(path) && r.ok) this.jar = (await r.clone().json()).token ?? this.jar;
    return r;
  }
  async call(method: string, path: string, body?: unknown, headers?: Record<string, string>): Promise<{ status: number; body: any }> {
    const r = await this.raw(method, path, body, headers), t = await r.text();
    let j: any = t; try { j = JSON.parse(t); } catch { /* text */ }
    return { status: r.status, body: j };
  }
  get = (p: string) => this.call("GET", p);
  post = (p: string, b: unknown = {}) => this.call("POST", p, b);
  /** Runs operations and expects them to work. */
  async ops(...ops: [string, any][]) {
    const r = await this.try(...ops);
    if (r.status !== 200) throw new Error(`${ops.map((o) => o[0])}: ${r.status} ${JSON.stringify(r.body)}`);
    return r.body;
  }
  try = (...ops: [string, any][]) => this.post("m", { id: newId(), ops: ops.map(([op, args]) => ({ op, args })) });
  async all() { return (await this.get("bootstrap")).body.full; }
}
export const PASS = "con-thuyen-xanh-42";
export async function setup(url: string, over: any = {}) {
  const c = new Client(url);
  const r = await c.post("setup", { key: "test-setup-key", workspace: "Nhóm Bè", issueKey: "BE", name: "An", handle: "an", password: PASS, tz: "Asia/Ho_Chi_Minh", lang: "en", ...over });
  if (r.status !== 200) throw new Error("setup " + JSON.stringify(r));
  return c;
}
export async function invite(admin: Client, name: string, handle: string, role = "member") {
  const t = (await admin.post("invites", { role })).body.token, c = new Client(admin.url);
  const r = await c.post("join", { token: t, name, handle, password: PASS });
  if (r.status !== 200) throw new Error("join " + JSON.stringify(r));
  return c;
}
