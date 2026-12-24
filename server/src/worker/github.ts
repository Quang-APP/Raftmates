import type { Issue } from "../shared/model";
import { newId } from "../shared/model";
import type { Hub } from "./hub";
import { type Ctx, updateIssue } from "./ops";
import { Err, json } from "./util";

const CLOSE = /\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?|complete[sd]?)\b[:\s]+((?:[A-Z][A-Z0-9]{0,5}-\d{1,7}(?:\s*(?:,|and|&)\s*)?)+)/gi;
export function refs(key: string, s: string): number[] {
  return [...new Set([...s.matchAll(new RegExp(`(?<![A-Za-z0-9])${key}-(\\d{1,7})(?!\\d)`, "gi"))].map((m) => Number(m[1])))];
}
const closing = (key: string, s: string) => [...s.matchAll(CLOSE)].flatMap((m) => refs(key, m[1]));

/** GitHub calls this. A pull request that names an issue moves it along. */
export async function github(hub: Hub, req: Request): Promise<Response> {
  if (Number(req.headers.get("content-length") ?? 0) > 5_000_000) throw new Err(413, "too_large");
  const body = await req.arrayBuffer();
  if (!(await hub.checkHook(req.headers.get("x-hub-signature-256") ?? "", body))) throw new Err(401, "bad_signature");
  const ev = req.headers.get("x-github-event");
  let p: any;
  try { p = JSON.parse(new TextDecoder().decode(body)); } catch { throw new Err(400, "bad_request", "Choose application/json as the content type"); }
  const key = hub.db.get("workspace", "ws")!.key;
  let touched = 0;
  const each = (nums: number[], f: (c: Ctx, i: Issue) => void) => hub.commit({ user: null, via: "github" }, (c) => {
    for (const n of nums.slice(0, 30)) { const i = c.db.list("issue", `WHERE number=? AND trashedAt IS NULL`, n)[0]; if (i) { touched++; f(c, i); } }
  });
  const move = (c: Ctx, i: Issue, to: "started" | "done") => {
    const all = c.db.list("status").sort((a, b) => (a.sort < b.sort ? -1 : 1)), cur = all.find((s) => s.id === i.statusId)!, next = all.find((s) => s.type === to);
    const ahead = to === "started" ? ["started", "done", "canceled"].includes(cur.type) : ["done", "canceled"].includes(cur.type);
    if (next && !ahead) updateIssue(c, i, { statusId: next.id });
  };
  const link = (c: Ctx, i: Issue, url: string, title: string, site: string, state: string | null) => {
    if (!/^https:\/\/[\w.-]+\//.test(url)) return;
    const old = c.db.list("link", `WHERE issueId=? AND url=?`, i.id, url)[0];
    if (old) c.db.patch("link", old, { title: title.slice(0, 300), state, source: "github" });
    else c.db.put("link", { id: newId(c.now), issueId: i.id, url, title: title.slice(0, 300), description: "", site, hasImage: false, source: "github", state, createdBy: null, createdAt: c.now });
  };
  if (ev === "pull_request" && p.pull_request) {
    const pr = p.pull_request, state = pr.merged ? "merged" : pr.state === "closed" ? "closed" : pr.draft ? "draft" : "open";
    const named = refs(key, `${pr.title ?? ""}\n${pr.head?.ref ?? ""}`), closes = closing(key, String(pr.body ?? ""));
    const nums = [...new Set([...named, ...closes])];
    if (nums.length) each(nums, (c, i) => {
      link(c, i, String(pr.html_url), `#${pr.number} ${pr.title}`, String(p.repository?.full_name ?? "GitHub").slice(0, 100), state);
      if (state === "merged") move(c, i, "done");
      else if (state === "open") move(c, i, "started");
    });
  } else if (ev === "push" && Array.isArray(p.commits) && p.ref === `refs/heads/${p.repository?.default_branch}`) {
    for (const cm of p.commits.slice(0, 50)) {
      const done = closing(key, String(cm.message ?? ""));
      if (done.length) each(done, (c, i) => { link(c, i, String(cm.url), String(cm.message).split("\n")[0], String(p.repository.full_name).slice(0, 100), null); move(c, i, "done"); });
    }
  }
  return json({ ok: true, issues: touched });
}
