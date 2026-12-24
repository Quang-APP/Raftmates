import { afterAll, beforeAll, expect, test } from "vitest";
import { newId } from "../src/shared/model";
const mdToDoc = (s: string) => s;
import { type Client, invite, setup, startServer } from "./server";

/** Counts what an ordinary day costs against Cloudflare's free limits, with a year of work already in the database. */
let s: Awaited<ReturnType<typeof startServer>>; const people: Client[] = [], ids: string[] = [];
beforeAll(async () => {
  s = await startServer(); people.push(await setup(s.url, { lang: "vi" })); for (const n of ["b", "c", "d", "e", "f"]) people.push(await invite(people[0], "Bạn " + n, "ban-" + n));
  for (let k = 0; k < 6; k++) { const l = Array.from({ length: 250 }, () => newId()); ids.push(...l); await people[k].ops(...l.map((id, i): [string, any] => ["issue.create", { id, title: `Việc số ${k * 250 + i}`, desc: mdToDoc("Mô tả ngắn của việc này") }])); }
}, 60000);
afterAll(() => s.stop());
const cost = async (f: () => Promise<unknown>) => { await people[0].get("__test/usage"); await f(); return (await people[0].get("__test/usage")).body as { read: number; written: number; requests: number }; };
test("one day for six people stays far inside the free plan", async () => {
  const [a] = people, id = ids[7], out: Record<string, any> = {};
  out.open = await cost(() => a.get("bootstrap")); out.page = await cost(() => a.get("issue/" + id)); out.edit = await cost(() => a.ops(["issue.update", { id, priority: 2 }])); out.comment = await cost(() => a.ops(["comment.create", { id: newId(), issueId: id, body: mdToDoc("Một bình luận") }])); out.create = await cost(() => a.ops(["issue.create", { id: newId(), title: "Mới", desc: mdToDoc("abc") }])); out.search = await cost(() => a.get("search?q=viec")); out.night = await cost(() => a.get("__test/alarm"));
  // Writing in a document of about ten screens, saved again and again while typing.
  const doc = newId(), text = "Một đoạn trong trang tài liệu của nhóm.\n\n".repeat(400); await a.ops(["page.create", { id: doc, title: "Trang dài", sort: "a0", doc: text }]);
  const n = 10, w = await cost(async () => { for (let k = 0; k < n; k++) await a.ops(["page.write", { id: doc, base: k + 1, was: text + "x".repeat(k), doc: text + "x".repeat(k + 1) }]); });
  out.write = { read: w.read / n, written: w.written / n, requests: w.requests / n };
  // A busy day for each person: 12 cold opens, 80 issue pages, 60 edits, 20 comments, 15 new issues, 25 searches, and an hour of typing in documents, partly with somebody else in the same one (then it saves about every second and a half).
  const day: Record<string, number> = { open: 12, page: 80, edit: 60, comment: 20, create: 15, search: 25, write: 1000 }, sum = { read: 0, written: 0, requests: 0 };
  for (const [k, n] of Object.entries(day)) for (const x of ["read", "written", "requests"] as const) sum[x] += out[k][x] * n * 6; for (const x of ["read", "written", "requests"] as const) sum[x] += out.night[x];
  if (process.env.REPORT) (await import("node:fs")).writeFileSync(process.env.REPORT, JSON.stringify({ out, sum }, null, 1));
  expect(sum.read).toBeLessThan(5_000_000 * 0.4); expect(sum.written).toBeLessThan(100_000 * 0.4); expect(sum.requests).toBeLessThan(100_000 * 0.1);
}, 60000);
