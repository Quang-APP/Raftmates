/** Only for tests: the real app plus two switches that no deployed build contains. */
import app, { FileStore, Hub as RealHub, Vault, type Env } from "../src/worker/index";
export { FileStore, Vault };
export class Hub extends RealHub {
  asked: string[] = [];
  callWait = 400;
  tables() { return this.db.exists() ? 1 : 0; }
  async fetch(req: Request): Promise<Response> {
    const u = new URL(req.url);
    if (u.pathname === "/api/__test/alarm") { await this.alarm(); return new Response("ok"); }
    if (u.pathname === "/api/__test/sql") return Response.json(this.db.all(await req.text()));
    if (u.pathname === "/api/__test/migrate") { this.db.migrate(); return new Response("ok"); }
    if (u.pathname === "/api/__test/usage") { const r = Response.json(this.db.usage); this.db.usage = { read: 0, written: 0, requests: 0 }; return r; }
    if (u.pathname === "/api/__test/pass") { this.passMost = Number(await req.text()); return new Response("ok"); }
    // What is left of a space that was closed: tables in its object, and pieces of one of its files.
    if (u.pathname === "/api/__test/left") { const a = await req.json<{ space: string; file: string }>(); return Response.json({ left: (await (this.env.HUB.getByName("space:" + a.space) as any).tables()) + (await this.env.FILES.getByName(a.space + "/" + a.file).sizes()).length }); }
    // A web of made-up pages: { address: [status, headers, words or base64 bytes] }. What is not in it does not exist.
    if (u.pathname === "/api/__test/net") {
      const web = await req.json<Record<string, [number, Record<string, string>, string]>>(), asked: string[] = [];
      this.net = async (a) => { asked.push(a); const p = web[a]; if (!p) throw new Error("no such host"); return new Response(p[0] >= 300 && p[0] < 400 ? null : p[2].startsWith("base64:") ? Uint8Array.from(atob(p[2].slice(7)), (c) => c.charCodeAt(0)) : p[2], { status: p[0], headers: p[1] }); };
      this.asked = asked;
      return new Response("ok");
    }
    if (u.pathname === "/api/__test/asked") return Response.json(this.asked);
    return super.fetch(req);
  }
}
export default { fetch: (r: Request, e: Env) => app.fetch(r, e) };
