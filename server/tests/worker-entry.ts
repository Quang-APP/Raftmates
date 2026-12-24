/** Only for tests: the real app plus two switches that no deployed build contains. */
import app, { FileStore, Hub as RealHub, Vault, type Env } from "../src/worker/index";
export { FileStore, Vault };
export class Hub extends RealHub {
  async fetch(req: Request): Promise<Response> {
    const u = new URL(req.url);
    if (u.pathname === "/api/__test/alarm") { await this.alarm(); return new Response("ok"); }
    if (u.pathname === "/api/__test/sql") return Response.json(this.db.all(await req.text()));
    if (u.pathname === "/api/__test/usage") { const r = Response.json(this.db.usage); this.db.usage = { read: 0, written: 0, requests: 0 }; return r; }
    return super.fetch(req);
  }
}
export default { fetch: (r: Request, e: Env) => app.fetch(r, e) };
