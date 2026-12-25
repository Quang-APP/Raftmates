import { Client as Mcp, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { afterAll, beforeAll, expect, it } from "vitest";
import WebSocket from "ws";
import { newId } from "../src/shared/model";
import { type Client, invite, setup, startServer } from "./server";

let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, xem: Client;
const mk = async (title = "Bảng") => { const id = newId(); await an.ops(["page.create", { id, kind: "board", title, sort: "a0" }]); return id; };
const things = async (id: string, c = an) => (await c.get("page/" + id)).body.changes.filter((x: any) => x.m === "tile").flatMap((x: any) => x.v.items);
const thing = async (id: string, i: string) => (await things(id)).find((x: any) => x.i === i);
const note = (i: string, over: any = {}) => ({ i, t: "note", x: 0, y: 0, w: 200, h: 200, ...over });
const cost = async (f: () => Promise<unknown>) => { await an.get("__test/usage"); await f(); return (await an.get("__test/usage")).body as { read: number; written: number }; };
beforeAll(async () => { s = await startServer(); an = await setup(s.url); binh = await invite(an, "Bình", "binh"); xem = await invite(an, "Xem", "xem", "viewer"); });
afterAll(() => s?.stop());

it("puts things on a canvas, changes and takes them away", async () => {
  const p = await mk();
  await an.ops(["board.edit", { id: p, set: [note("n001", { txt: "Ý tưởng", c: 2 }), { i: "l001", t: "line", x: 0, y: 0, w: 10, h: 10, a: ["n001", 0.5, 0.5], e: 2 }] }]);
  expect(await thing(p, "n001")).toEqual({ i: "n001", t: "note", x: 0, y: 0, w: 200, h: 200, z: 0, txt: "Ý tưởng", c: 2 });
  // Two people change the same note at once, each something else: both stay.
  await Promise.all([an.ops(["board.edit", { id: p, set: [{ i: "n001", x: 50, y: 60 }] }]), binh.ops(["board.edit", { id: p, set: [{ i: "n001", c: 5 }] }])]);
  expect(await thing(p, "n001")).toMatchObject({ x: 50, y: 60, c: 5, txt: "Ý tưởng" });
  // Null takes a field away. What it is never changes. A change of something that is gone does nothing.
  await an.ops(["board.edit", { id: p, set: [{ i: "n001", txt: null, t: "shape" }, { i: "gone1", x: 5 }] }]);
  expect(await thing(p, "n001")).toEqual({ i: "n001", t: "note", x: 50, y: 60, w: 200, h: 200, z: 0, c: 5 });
  await an.ops(["board.edit", { id: p, del: ["n001", "nobody"] }]); await binh.ops(["board.edit", { id: p, set: [{ i: "n001", x: 9 }] }]);
  expect((await things(p)).map((x: any) => x.i)).toEqual(["l001"]);
});
it("refuses what can't lie there", async () => {
  const p = await mk(), d = newId(); await an.ops(["page.create", { id: d, title: "Chữ", sort: "a0" }]);
  const no = async (x: any, c = an, id = p) => (await c.try(["board.edit", { id, ...x }])).status;
  expect(await no({ set: [note("n1")] })).toBe(400); expect(await no({ set: [note("n001", { x: 1e9 })] })).toBe(400); expect(await no({ set: [note("n001", { txt: "a".repeat(5001) })] })).toBe(400);
  expect(await no({ set: [{ i: "n001", t: "note", x: 1 }] })).toBe(400); expect(await no({ set: [note("n001", { evil: 1 })] })).toBe(400); expect(await no({ set: [note("n001", { p: "<x>" })] })).toBe(400);
  expect(await no({ set: [note("n001")] }, xem)).toBe(403); expect(await no({ set: [note("n001")] }, an, d)).toBe(400); expect(await no({ set: [note("n001")] }, an, newId())).toBe(404);
  // An app from before canvases takes one for an empty text: what it writes is refused, not hidden.
  expect((await an.try(["page.write", { id: p, doc: "chữ" }])).status).toBe(400);
  await an.ops(["page.trash", { id: p }]); expect(await no({ set: [note("n001")] })).toBe(409);
  const full = await mk(); for (let k = 0; k < 2; k++) await an.ops(["board.edit", { id: full, set: Array.from({ length: 4000 }, (_, j) => note(`f${k}_${j}xxx`)) }]);
  expect(await no({ set: [note("n001")] }, an, full)).toBe(409); expect(await no({ set: [{ i: "f0_1xxx", x: 3 }], del: ["f0_2xxx"] }, an, full)).toBe(200);
  // Moving all of it at once costs little of the day's free writes.
  const w = await cost(() => an.ops(["board.edit", { id: full, set: Array.from({ length: 4000 }, (_, j) => ({ i: `f1_${j}xxx`, x: j })) }])); expect(w.written).toBeLessThan(400);
  const one = await cost(() => an.ops(["board.edit", { id: full, set: [{ i: "f1_7xxx", x: 1 }] }])); expect(one.written).toBeLessThan(8); expect(one.read).toBeLessThan(40);
}, 30000);
it("is told to the others, points back, is searched, saved and brought back", async () => {
  const p = await mk("Bản đồ đảo"), i = newId(); await an.ops(["issue.create", { id: i, title: "Vẽ đảo" }]);
  const socks = await Promise.all([an, binh].map(async (c) => { const w = new WebSocket(s.url.replace("http", "ws") + "/api/ws", { headers: { authorization: "Bearer " + c.jar } }), got: any[] = []; w.on("message", (d) => got.push(JSON.parse(String(d)))); await new Promise((r) => w.on("open", r)); return { w, got }; }));
  const [a, b] = socks; const till = async (f: () => boolean) => { for (let k = 0; k < 100 && !f(); k++) await new Promise((r) => setTimeout(r, 20)); expect(f()).toBe(true); };
  await an.ops(["board.edit", { id: p, set: [note("n001", { txt: "Hang động bí mật" }), { i: "c001", t: "card", r: i, x: 0, y: 0, w: 280, h: 96 }] }]);
  await till(() => b.got.some((m) => m.t === "delta" && m.changes.some((x: any) => x.m === "tile")));
  // Pointers go only to who is on the same canvas.
  a.w.send(JSON.stringify({ t: "at", issue: p, edit: true })); a.w.send(JSON.stringify({ t: "cur", x: 1, y: 2 })); await new Promise((r) => setTimeout(r, 80)); expect(b.got.some((m) => m.t === "cur")).toBe(false);
  b.w.send(JSON.stringify({ t: "at", issue: p, edit: false })); await new Promise((r) => setTimeout(r, 80)); a.w.send(JSON.stringify({ t: "cur", x: 10.4, y: -20 })); a.w.send(JSON.stringify({ t: "cur", x: "10", y: 2 }));
  await till(() => b.got.some((m) => m.t === "cur")); expect(b.got.filter((m) => m.t === "cur")).toMatchObject([{ page: p, x: 10, y: -20 }]); expect(a.got.some((m) => m.t === "cur")).toBe(false); for (const x of socks) x.w.close();
  expect((await an.all()).page.find((x: any) => x.id === p).refs).toEqual([i]);
  expect((await an.get("search?q=hang+dong&pages=1")).body).toMatchObject([{ pageId: p, snippet: "Hang động bí mật" }]);
  await an.ops(["board.edit", { id: p, del: ["c001"] }]); expect((await an.all()).page.find((x: any) => x.id === p).refs).toEqual([]);
  await an.ops(["page.trash", { id: p }], ["page.purge", { id: p }]); expect((await an.get("page/" + p)).status).toBe(404);
});
it("lets an agent draw", async () => {
  const token = (await an.post("agents", { name: "Vẽ" })).body.token, m = new Mcp({ name: "t", version: "1" });
  await m.connect(new StreamableHTTPClientTransport(new URL(s.url + "/mcp"), { requestInit: { headers: { authorization: "Bearer " + token } } }));
  const ask = async (name: string, args: any) => { const r: any = await m.callTool({ name, arguments: args }); return r.isError ? r.content[0].text : JSON.parse(r.content[0].text); };
  await an.ops(["issue.create", { id: newId(), title: "Kéo lưới" }]); const n = (await an.all()).issue.find((x: any) => x.title === "Kéo lưới").number, key = (await an.all()).workspace[0].key;
  const c = await ask("edit_canvas", { title: "Vòng chơi", add: [{ id: "a", kind: "note", text: "Sáng", color: "yellow" }, { id: "b", kind: "shape", shape: "oval", text: "Trưa" }, { kind: "arrow", from: "a", to: "b", text: "rồi" }, { kind: "card", issue: `${key}-${n}` }] });
  expect(c).toMatchObject({ kind: "canvas", title: "Vòng chơi" }); const g = await ask("get_page", { page: c.id });
  expect(g.things).toHaveLength(4); const sang = g.things.find((x: any) => x.text === "Sáng"), trua = g.things.find((x: any) => x.text === "Trưa");
  expect(sang).toMatchObject({ kind: "note", color: "yellow", x: 0, y: 0, width: 200 }); expect(trua.x).toBeGreaterThan(200); expect(g.things.find((x: any) => x.kind === "arrow")).toMatchObject({ from: sang.id, to: trua.id, text: "rồi" }); expect(g.things.find((x: any) => x.kind === "card").shows).toBe(`${key}-${n}`);
  await ask("edit_canvas", { page: "Vòng chơi", add: [{ id: "c", kind: "note", text: "Tối" }, { kind: "arrow", from: trua.id, to: "c" }], change: [{ id: sang.id, text: "Sáng sớm", color: "blue" }], remove: [] });
  const h = await ask("get_page", { page: c.id }); expect(h.things.find((x: any) => x.text === "Tối").y).toBeGreaterThan(200); expect(h.things.find((x: any) => x.text === "Sáng sớm").color).toBe("blue");
  expect(await ask("edit_canvas", { page: c.id, add: [{ kind: "arrow", from: "x", to: "y" }] })).toMatch(/nothing with the id/); expect(await ask("save_page", { page: c.id, text: "x" })).toMatch(/edit_canvas/);
  await m.close();
});
