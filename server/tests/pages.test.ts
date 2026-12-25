import { Client as Mcp, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { afterAll, beforeAll, expect, it } from "vitest";
import WebSocket from "ws";
import { newId } from "../src/shared/model";
import { type Client, invite, setup, startServer } from "./server";

let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, xem: Client, A: string, B: string;
const page = async (id: string, c = an) => (await c.all()).page.find((p: any) => p.id === id);
const mk = async (title: string, over: any = {}, c = an) => { const id = newId(); await c.ops(["page.create", { id, title, sort: "a0", ...over }]); return id; };
const text = async (id: string, c = an) => (await c.get("page/" + id)).body.changes.find((x: any) => x.m === "description").v;
beforeAll(async () => {
  s = await startServer(); an = await setup(s.url); binh = await invite(an, "Bình", "binh"); xem = await invite(an, "Xem", "xem", "viewer");
  [A, B] = await Promise.all([an, binh].map(async (c) => (await c.get("state")).body.me));
});
afterAll(() => s?.stop());

it("keeps pages in pages, and in projects", async () => {
  const pr = newId(); await an.ops(["project.create", { id: pr, name: "Bản chơi thử", sort: "a0" }]);
  const a = await mk("Thiết kế", { projectId: pr, icon: "🧭" }), b = await mk("Con thuyền", { parentId: a }), c = await mk("Cánh buồm", { parentId: b }), free = await mk("Ghi chú");
  expect(await page(b)).toMatchObject({ projectId: pr, parentId: a, createdBy: A, kind: "doc", trashedAt: null, refs: [] });
  expect((await an.try(["page.update", { id: a, parentId: c }])).body.error).toBe("loop"); expect((await an.try(["page.update", { id: a, parentId: a }])).body.error).toBe("loop");
  // Taken out of the project, all that lies in it goes along; put into another page it takes over that page's project.
  await an.ops(["page.update", { id: a, projectId: null }]); expect((await page(c)).projectId).toBeNull();
  await an.ops(["page.update", { id: a, projectId: pr }]); expect((await page(c)).projectId).toBe(pr);
  await an.ops(["page.update", { id: free, parentId: b }]); expect((await page(free)).projectId).toBe(pr);
  await an.ops(["page.update", { id: free, projectId: null }]); expect(await page(free)).toMatchObject({ projectId: null, parentId: null });
  // Thrown away together, back together; what was thrown away before stays away.
  await an.ops(["page.trash", { id: c }]); await new Promise((r) => setTimeout(r, 5)); await an.ops(["page.trash", { id: a }]);
  expect((await page(b)).trashedAt).toBeTruthy(); expect((await an.try(["page.update", { id: b, title: "x" }], ["page.write", { id: b, doc: "x" }])).body.error).toBe("trashed");
  await an.ops(["page.restore", { id: a }]); expect((await page(b)).trashedAt).toBeNull(); expect((await page(c)).trashedAt).toBeTruthy();
  await an.ops(["page.trash", { id: a }], ["page.restore", { id: c }]); expect(await page(c)).toMatchObject({ trashedAt: null, parentId: null });
  expect((await binh.try(["page.purge", { id: a }])).status).toBe(403); expect((await an.try(["page.purge", { id: c }])).status).toBe(400);
  await an.ops(["page.purge", { id: a }]); expect(await page(a)).toBeUndefined(); expect(await page(b)).toBeUndefined(); expect((await an.get("page/" + a)).status).toBe(404);
  await an.ops(["project.delete", { id: pr }]); expect(await page(c)).toBeTruthy();
  for (const bad of [{ title: "x".repeat(301) }, { projectId: newId() }, { parentId: newId() }, { kind: "sheet" }, { sort: "'" }]) expect((await an.try(["page.create", { id: newId(), title: "x", sort: "a0", ...bad }])).status, JSON.stringify(bad)).toBeGreaterThanOrEqual(400);
  expect((await xem.try(["page.create", { id: newId(), title: "x", sort: "a0" }])).status).toBe(403); expect((await xem.try(["page.write", { id: c, doc: "x" }])).status).toBe(403); expect((await xem.get("page/" + c)).status).toBe(200);
});

it("lays two people's words over each other", async () => {
  const id = await mk("Cùng viết", { doc: "Một\n\nHai" });
  expect(await text(id)).toMatchObject({ doc: "Một\n\nHai", version: 1, userId: A });
  await an.ops(["page.write", { id, doc: "Một bè\n\nHai", base: 1, was: "Một\n\nHai" }]);
  await binh.ops(["page.write", { id, doc: "Một\n\nHai con cá", base: 1, was: "Một\n\nHai" }]);
  expect(await text(id)).toMatchObject({ doc: "Một bè\n\nHai con cá", version: 3, userId: B });
  // From an old base without its text there is no telling what is new.
  expect((await binh.try(["page.write", { id, doc: "x", base: 1 }])).body).toMatchObject({ error: "conflict", version: 3 });
  // Twenty writes from both, all at once, each from the text of the beginning.
  const v = await text(id);
  await Promise.all(Array.from({ length: 20 }, (_, i) => (i % 2 ? an : binh).ops(["page.write", { id, doc: `${v.doc}\n- ý ${i}!`, base: 3, was: v.doc }])));
  const t = (await text(id)).doc as string;
  for (let i = 0; i < 20; i++) expect(t.split(`ý ${i}!`), t).toHaveLength(2);
  // Emptying it keeps what was there.
  await an.ops(["page.write", { id, doc: t + "\n" + "dài ".repeat(200) }], ["page.write", { id, doc: null }]);
  expect((await text(id)).doc).toBeNull(); expect((await an.get("history/" + id)).body[0].doc).toContain("con cá");
});

it("points back from what it names, and tells who is mentioned", async () => {
  const i = newId(), j = newId(); await an.ops(["issue.create", { id: i, title: "Vẽ bè" }], ["issue.create", { id: j, title: "Vẽ cá" }]);
  const other = await mk("Trang kia"), key = (await an.all()).workspace[0].key, n = (await an.all()).issue.find((x: any) => x.id === j).number;
  const id = await mk("Kế hoạch", { doc: `Xem #[x](issue:${i}), ${key}-${n} và #[y](page:${other}). @[Bình](user:${B})` });
  expect((await page(id)).refs).toEqual([i, j, other].sort());
  expect((await binh.all()).notification.filter((x: any) => x.issueId === id)).toMatchObject([{ kind: "mention", data: { where: "page" } }]);
  await an.ops(["page.write", { id, doc: "hết" }]); expect((await page(id)).refs).toEqual([]);
  await an.ops(["favorite.set", { id: newId(), kind: "page", targetId: id, on: true, sort: "a0" }]);
  await an.ops(["page.trash", { id }], ["page.purge", { id }]);
  expect((await binh.all()).notification.some((x: any) => x.issueId === id)).toBe(false); expect((await an.all()).favorite).toHaveLength(0);
});

it("finds words in pages, only for apps that know them", async () => {
  const id = await mk("Bến cảng", { doc: "Nơi thuyền **neo đậu** ban đêm" });
  expect((await an.get("search?q=neo dau&pages=1")).body).toMatchObject([{ pageId: id, snippet: expect.stringContaining("neo đậu") }]);
  await an.ops(["page.write", { id, doc: "Đã đổi" }], ["page.update", { id, title: "Cảng cá" }]);
  expect((await an.get("search?q=neo dau&pages=1")).body).toEqual([]); expect((await an.get("search?q=cang ca&pages=1")).body[0].pageId).toBe(id);
  expect((await an.get("search?q=cang ca")).body).toEqual([]);
  await an.ops(["page.trash", { id }]); expect((await an.get("search?q=cang ca&pages=1")).body).toEqual([]);
});

it("reaches the others while one writes, and holds files", async () => {
  const id = await mk("Trực tiếp"), ws = new WebSocket(s.url.replace("http", "ws") + "/api/ws", { headers: { authorization: "Bearer " + binh.jar } }), got: any[] = [];
  ws.on("message", (d) => got.push(JSON.parse(String(d)))); await new Promise((r) => ws.on("open", r)); ws.send(JSON.stringify({ t: "at", issue: id, edit: true }));
  const until = async (f: () => boolean) => { for (let k = 0; k < 100 && !f(); k++) await new Promise((r) => setTimeout(r, 30)); expect(f()).toBe(true); };
  await until(() => got.some((m) => m.t === "presence" && m.people.some((p: any) => p.issues.some((x: any) => x.id === id && x.edit))));
  await an.ops(["page.write", { id, doc: "chào", base: 0, was: null }]);
  await until(() => got.some((m) => m.t === "delta" && m.changes.some((x: any) => x.m === "description" && x.id === id && x.v.doc === "chào")));
  ws.close();
  const f = newId(), png = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");
  await an.post("files", { id: f, name: "a.png", size: png.length, kind: "image" }); await an.raw("PUT", `files/${f}/0`, new Uint8Array(png)); expect((await an.post(`files/${f}/done`)).status).toBe(200);
  await an.ops(["page.write", { id, doc: `chào\n\n![a.png](file:${f})`, base: 1, was: "chào" }]);
  expect((await an.get("page/" + id)).body.changes.find((x: any) => x.m === "file").v).toMatchObject({ id: f, issueId: id });
  await an.ops(["page.trash", { id }], ["page.purge", { id }]);
  expect((await an.get("export")).body.data.file.find((x: any) => x.id === f).deletedAt).toBeTruthy();
});

it("goes into backups, and older backups still work", async () => {
  const id = await mk("Quý", { doc: "đừng mất" }), file = (await an.get("export")).body;
  expect(file.data.page.some((p: any) => p.id === id)).toBe(true);
  await an.ops(["page.trash", { id }], ["page.purge", { id }]);
  expect((await an.post("restore", file)).status).toBe(200); expect((await text(id)).doc).toBe("đừng mất"); expect((await an.get("search?q=dung mat&pages=1")).body[0].pageId).toBe(id);
  const { page: _, ...data } = file.data;
  expect((await an.post("restore", { ...file, data })).status).toBe(200); expect((await an.all()).page).toEqual([]);
});

it("is open to agents", async () => {
  const key = (await an.post("agents", { name: "Claude Code", read: false })).body.token, m = new Mcp({ name: "test", version: "1" });
  await m.connect(new StreamableHTTPClientTransport(new URL(s.url + "/mcp"), { requestInit: { headers: { authorization: "Bearer " + key } } }));
  const say = async (name: string, args: object) => { const r: any = await m.callTool({ name, arguments: args as any }); return { bad: !!r.isError, text: r.content[0].text as string }; }, ask = async (name: string, args: object = {}) => { const r = await say(name, args); if (r.bad) throw new Error(r.text); try { return JSON.parse(r.text); } catch { return r.text; } };
  const i = newId(); await an.ops(["issue.create", { id: i, title: "Vẽ" }]); const all = await an.all(), ref = `${all.workspace[0].key}-${all.issue.find((x: any) => x.id === i).number}`;
  const a = await ask("save_page", { title: "Ý tưởng game", icon: "🎣", text: `# Câu cá\n\nXem ${ref}, hỏi @binh.` }), b = await ask("save_page", { title: "Chi tiết", inside: "Ý tưởng game", text: "phụ" });
  expect(a.version).toBe(1); expect(a.url).toBe(`${s.url}/page/${a.id}`); expect(b.inside).toBe("Ý tưởng game");
  const r = await ask("get_page", { page: a.url }); expect(r.text).toContain("@binh"); expect(r.inside_it).toMatchObject([{ id: b.id }]); expect((await text(a.id)).doc).toContain(`(user:${B})`);
  expect((await ask("get_issue", { issue: ref })).documents).toMatchObject([{ id: a.id }]);
  await ask("edit_page", { page: a.id, edits: [{ old: "# Câu cá", new: "# Đánh cá" }] }); expect((await text(a.id)).doc).toContain("# Đánh cá\n\nXem");
  expect((await say("edit_page", { page: a.id, edits: [{ old: "không có", new: "x" }] })).text).toMatch(/no place/); expect((await say("save_page", { page: a.id, text: "đè", version: 1 })).text).toMatch(/changed since/); expect((await say("save_page", { text: "x" })).bad).toBe(true);
  await ask("save_page", { page: "Ý tưởng game", append: "Thêm lưới." }); expect((await text(a.id)).doc).toMatch(/\n\nThêm lưới\.$/);
  expect((await ask("list_pages", { query: "luoi" })).documents).toMatchObject([{ id: a.id }]); expect((await ask("list_pages")).total).toBe(2);
  await ask("trash_page", { page: a.id }); expect((await ask("list_pages")).total).toBe(0); expect((await say("save_page", { page: a.id, text: "x" })).text).toMatch(/trash/); await ask("trash_page", { page: a.id, restore: true }); expect((await ask("list_pages")).total).toBe(2);
  await m.close();
});
