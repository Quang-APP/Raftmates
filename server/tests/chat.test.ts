import { afterAll, beforeAll, expect, it } from "vitest";
import WebSocket from "ws";
import { mix, newId } from "../src/shared/model";
import { type Client, invite, setup, startServer } from "./server";

let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, chi: Client, xem: Client, A: string, B: string, C: string, X: string;
const mk = async (name: string, over: any = {}, c = an) => { const id = newId(); await c.ops(["room.create", { id, name, ...over }]); return id; };
const say = async (roomId: string, body: string, c = an, over: any = {}) => { const id = newId(); await c.ops(["message.send", { id, roomId, body, ...over }]); return id; };
const page = async (room: string, q = "", c = an) => (await c.get(`room/${room}${q}`)).body;
const msgs = async (room: string, q = "", c = an) => (await page(room, q, c)).changes.map((x: any) => x.v);
const one = async (room: string, id: string, c = an) => (await msgs(room, "?limit=120", c)).find((m: any) => m.id === id);
const room = async (id: string, c = an) => (await c.all()).room.find((r: any) => r.id === id);
const seat = async (id: string, u: string, c = an) => (await c.all()).seat.find((x: any) => x.id === mix(id, u));
const notes = async (c: Client) => (await c.all()).notification.filter((n: any) => n.kind === "chat");
/** A live connection that remembers all it heard. */
async function live(c: Client, seq?: number) {
  const ws = new WebSocket(s.url.replace("http", "ws") + "/api/ws", { headers: { authorization: "Bearer " + c.jar } }), heard: any[] = [];
  ws.on("message", (d) => { const t = String(d); if (t !== "pong") heard.push(JSON.parse(t)); });
  await new Promise((r, e) => { ws.on("open", r); ws.on("error", e); });
  const until = async (f: (m: any) => boolean) => { for (let i = 0; i < 100; i++) { const x = heard.find(f); if (x) return x; await new Promise((r) => setTimeout(r, 20)); } throw new Error("never heard: " + f + JSON.stringify(heard).slice(0, 2000)); };
  ws.send(JSON.stringify({ t: "hello", seq: seq ?? (await c.get("bootstrap")).body.seq })); await until((m) => m.hello || m.t === "resync");
  return { ws, heard, until, send: (x: unknown) => ws.send(JSON.stringify(x)), changed: (id: string) => heard.filter((m) => m.t === "delta" && !m.hello).flatMap((m) => m.changes).filter((x) => x.id === id) };
}
const rest = (ms = 150) => new Promise((r) => setTimeout(r, ms));
beforeAll(async () => {
  s = await startServer(); an = await setup(s.url); [binh, chi, xem] = [await invite(an, "Bình", "binh"), await invite(an, "Chi", "chi"), await invite(an, "Xem", "xem", "viewer")];
  [A, B, C, X] = await Promise.all([an, binh, chi, xem].map(async (c) => (await c.get("state")).body.me));
});
afterAll(() => s?.stop());

it("makes rooms, and numbers what is said in them", async () => {
  const r = await mk("Xàm xí", { icon: "🤪", topic: " gì cũng được " });
  expect(await room(r)).toMatchObject({ kind: "room", name: "Xàm xí", icon: "🤪", topic: "gì cũng được", memberIds: null, createdBy: A, n: 0, last: null, pins: [], archivedAt: null });
  expect((await an.try(["room.create", { id: newId(), name: "  " }])).status).toBe(400); expect((await xem.try(["room.create", { id: newId(), name: "x" }])).status).toBe(403);
  // Thirty at once from three people, a viewer among them: each gets a number of its own, with no hole.
  await Promise.all(Array.from({ length: 30 }, (_, i) => say(r, `câu ${i}`, [an, binh, xem][i % 3])));
  const l = await msgs(r); expect(l.map((m: any) => m.n)).toEqual(Array.from({ length: 30 }, (_, i) => i + 1));
  expect(await room(r)).toMatchObject({ n: 30, last: { id: l[29].id, text: l[29].body, u: l[29].userId, n: 30 } });
  expect((await an.try(["message.send", { id: newId(), roomId: r, body: " \n " }])).body.error).toBe("empty"); expect((await an.try(["message.send", { id: newId(), roomId: r, body: "x".repeat(10_001) }])).status).toBe(400);
  // The same change sent twice counts once.
  const id = newId(), again = { id: newId(), ops: [{ op: "message.send", args: { id, roomId: r, body: "một lần" } }] }; await an.post("m", again); expect((await an.post("m", again)).body.repeat).toBe(true); expect((await room(r)).n).toBe(31);
  await an.ops(["room.update", { id: r, archived: true }]); expect((await an.try(["message.send", { id: newId(), roomId: r, body: "x" }])).body.error).toBe("archived");
  await binh.ops(["room.update", { id: r, archived: false, name: "Xàm" }]); expect(await room(r)).toMatchObject({ archivedAt: null, name: "Xàm" });
});

it("gives a room page by page", async () => {
  const r = await mk("Dài"); await an.ops(...Array.from({ length: 150 }, (_, i): [string, any] => ["message.send", { id: newId(), roomId: r, body: `dòng ${i + 1}` }]));
  const ns = (p: any) => [p.changes[0]?.v.n, p.changes.at(-1)?.v.n, p.start, p.end];
  expect(ns(await page(r))).toEqual([91, 150, false, true]); expect(ns(await page(r, "?before=91"))).toEqual([31, 90, false, false]); expect(ns(await page(r, "?before=31"))).toEqual([1, 30, true, false]);
  expect(ns(await page(r, "?at=50&limit=20"))).toEqual([40, 59, false, false]); expect(ns(await page(r, "?after=140"))).toEqual([141, 150, false, true]); expect(ns(await page(r, "?at=2"))).toEqual([1, 31, true, false]);
  expect(await page(r, "?after=150")).toMatchObject({ changes: [], end: true }); expect(await page(r, "?before=1")).toMatchObject({ changes: [], start: true }); expect(await page(await mk("Trống"))).toMatchObject({ changes: [], start: true, end: true });
});

it("lets people answer, mend, take back, pin and react", async () => {
  const r = await mk("Tên game"), a = await say(r, "Đặt là **Bè Trôi** nhé"), b = await say(r, "Hay đó", binh, { replyTo: a });
  expect(await one(r, b)).toMatchObject({ replyTo: a, quote: { id: a, n: 1, u: A, text: "Đặt là Bè Trôi nhé" } });
  await binh.ops(["message.pin", { id: a, on: true }], ["message.pin", { id: a, on: true }]); expect((await room(r)).pins).toMatchObject([{ id: a, by: B, text: "Đặt là Bè Trôi nhé" }]);
  expect((await binh.try(["message.edit", { id: a, body: "x" }])).status).toBe(403); expect((await chi.try(["message.delete", { id: a }])).status).toBe(403);
  await an.ops(["message.edit", { id: a, body: "Đặt là Sóng nhé" }]);
  expect((await one(r, a)).editedAt).toBeGreaterThan(0); expect((await one(r, b)).quote.text).toBe("Đặt là Sóng nhé"); expect((await room(r)).pins[0]).toMatchObject({ text: "Đặt là Sóng nhé", by: B });
  await binh.ops(["message.react", { id: a, emoji: "❤️", on: true }], ["message.react", { id: a, emoji: "😂", on: true }], ["message.react", { id: a, emoji: "😂", on: false }]); await chi.ops(["message.react", { id: a, emoji: "❤️", on: true }]);
  expect((await one(r, a)).reactions).toEqual({ "❤️": [B, C] }); expect((await an.try(["message.react", { id: a, emoji: "tim", on: true }])).status).toBe(400);
  // Taken back: nothing of it is left, not in the answers, the pins or the list of rooms.
  await an.ops(["message.delete", { id: a }]);
  expect(await one(r, a)).toMatchObject({ n: 1, body: "", reactions: {}, files: [] }); expect(await one(r, b)).toMatchObject({ quote: null, body: "Hay đó" }); expect((await room(r)).pins).toEqual([]);
  await binh.ops(["message.delete", { id: b }]); expect((await room(r)).last).toMatchObject({ id: b, text: "" });
  expect((await an.try(["message.react", { id: a, emoji: "❤️", on: true }])).status).toBe(404); expect((await an.try(["message.send", { id: newId(), roomId: await mk("Khác"), body: "x", replyTo: b }])).body.error).toBe("bad_parent");
});

it("keeps a closed room closed", async () => {
  const seen = await live(chi), r = await mk("Bí mật", { memberIds: [B] }), m = await say(r, "quà sinh nhật cho Chi");
  expect((await room(r)).memberIds).toEqual([A, B]); expect(await one(r, m, binh)).toBeTruthy();
  // Chi, an admin or not, finds no trace: not in the lists, not by its address, not live, not later, not in a search, not in an export.
  await an.ops(["user.setRole", { id: C, role: "admin" }]);
  expect(await room(r, chi)).toBeUndefined(); expect((await chi.get("room/" + r)).status).toBe(404); expect((await chi.get(`room/${r}/files`)).status).toBe(404); expect(await seat(r, B, chi)).toBeUndefined();
  for (const o of [["message.send", { id: newId(), roomId: r, body: "x" }], ["message.react", { id: m, emoji: "❤️", on: true }], ["message.edit", { id: m, body: "x" }], ["message.delete", { id: m }], ["room.update", { id: r, memberIds: [C] }], ["room.delete", { id: r }], ["seat.set", { roomId: r, star: true }]] as [string, any][]) expect((await chi.try(o)).status, o[0]).toBe(404);
  expect((await chi.get("search?chat&q=sinh nhat")).body).toEqual([]); expect((await chi.get(`search?q=sinh nhat&room=${r}`)).body).toEqual([]); expect((await binh.get("search?chat&q=sinh nhat")).body).toMatchObject([{ roomId: r, messageId: m, n: 1 }]);
  const out = (await chi.get("export")).body; expect(JSON.stringify(out)).not.toContain("sinh nhật"); expect(out.hidden).toContain(r);
  await rest(); expect(seen.changed(r)).toEqual([]); expect(seen.changed(m)).toEqual([]);
  // Let in, Chi sees all of it and has nothing unread. Sent away, it is gone.
  await binh.ops(["room.update", { id: r, memberIds: [A, B, C] }]); await seen.until((x) => x.t === "delta" && x.changes.some((y: any) => y.id === r && y.v));
  expect(await seat(r, C, chi)).toMatchObject({ read: 1 }); expect(await one(r, m, chi)).toBeTruthy();
  expect((await binh.try(["room.update", { id: r, memberIds: [B, C] }])).status).toBe(403); expect((await binh.try(["room.update", { id: r, memberIds: null }])).status).toBe(403);
  await an.ops(["room.update", { id: r, memberIds: [A, B] }]); await seen.until((x) => x.t === "delta" && x.changes.some((y: any) => y.id === r && y.v === null)); expect((await chi.get("room/" + r)).status).toBe(404);
  // Leaving is everyone's own choice, and the last one turns off the light.
  await binh.ops(["room.update", { id: r, memberIds: [A] }]); expect(await room(r, binh)).toBeUndefined(); await an.ops(["room.update", { id: r, memberIds: [] }]); expect(await room(r)).toBeUndefined();
  await an.ops(["user.setRole", { id: C, role: "member" }]); seen.ws.close();
});

it("two people talk with each other in one place", async () => {
  const id = mix(A, B); expect(mix(B, A)).toBe(id);
  await Promise.all([an.ops(["room.create", { id, kind: "dm", memberIds: [B] }]), binh.ops(["room.create", { id, kind: "dm", memberIds: [A] }])]);
  expect(await room(id)).toMatchObject({ kind: "dm", name: "" }); await say(id, "ê", binh); expect(await room(id, chi)).toBeUndefined();
  expect((await an.try(["room.create", { id: newId(), kind: "dm", memberIds: [C] }])).status).toBe(400); expect((await an.try(["room.create", { id: mix(B, C), kind: "dm", memberIds: [B, C] }])).status).toBe(400); expect((await an.try(["room.update", { id, name: "x" }])).status).toBe(400);
  // Alone, it holds notes.
  await an.ops(["room.create", { id: mix(A, A), kind: "dm", memberIds: [] }]); await say(mix(A, A), "nhớ mua sữa"); expect((await room(mix(A, A))).memberIds).toEqual([A]); expect(await room(mix(A, A), binh)).toBeUndefined();
});

it("knows who has read how far, live and after coming back", async () => {
  const r = await mk("Đọc"); for (let i = 0; i < 5; i++) await say(r, "tin " + i);
  const a = await live(an), b = await live(binh), from = (await an.get("bootstrap")).body.seq;
  b.send({ t: "read", room: r, n: 3 }); expect(await a.until((m) => m.t === "read")).toEqual({ t: "read", u: B, room: r, n: 3 });
  b.send({ t: "read", room: r, n: 2 }); b.send({ t: "read", room: r, n: 99 }); await a.until((m) => m.t === "read" && m.n === 5); expect(a.heard.filter((m) => m.t === "read")).toHaveLength(2);
  expect(await seat(r, B)).toMatchObject({ read: 5, userId: B, roomId: r });
  // It is in no log, so the greeting brings it.
  const later = await live(an, from); expect(later.heard.find((m) => m.hello).changes.find((x: any) => x.id === mix(r, B)).v.read).toBe(5); expect((await an.get("bootstrap?since=" + from)).body.delta.changes.find((x: any) => x.id === mix(r, B)).v.read).toBe(5);
  // Back to unread, louder, first in the list: my own business.
  await binh.ops(["seat.set", { roomId: r, read: 2, level: "mentions", star: true }]); expect(await seat(r, B, binh)).toMatchObject({ read: 2, level: "mentions", star: true }); expect(await seat(r, B, an)).toMatchObject({ read: 2, level: "all", star: false });
  // Marks for a room behind a closed door go nowhere.
  const x = await mk("Kín", { memberIds: [B] }); await say(x, "hi"); const c = await live(chi); c.send({ t: "read", room: x, n: 1 }); b.send({ t: "read", room: x, n: 1 }); await a.until((m) => m.t === "read" && m.room === x && m.u === B); await rest();
  expect(c.heard.filter((m) => m.t === "read" && m.room === x)).toEqual([]); expect(await seat(x, C)).toBeUndefined();
  // Who joins today has nothing to catch up on.
  const moi = await invite(an, "Mới", "moi"), M = (await moi.get("state")).body.me; expect((await seat(r, M, moi)).read).toBe(5); expect(await seat(x, M, moi)).toBeUndefined();
  for (const w of [a, b, c, later]) w.ws.close();
});

it("calls those who are named, answered or all", async () => {
  const r = await mk("Gọi"), at = (u: string, n: string) => `@[${n}](user:${u})`; for (const c of [binh, chi]) { const l = await notes(c); if (l.length) await c.ops(["notification.clear", { ids: l.map((n: any) => n.id) }]); }
  const m = await say(r, `${at(B, "Bình")} xem nè`); expect(await notes(binh)).toMatchObject([{ issueId: r, actorId: A, data: { why: "mention", messageId: m, n: 1, snippet: "@Bình xem nè" } }]); expect(await notes(chi)).toEqual([]);
  const n = await say(r, "ok", chi, { replyTo: await say(r, "để mình", binh) }); expect((await notes(binh))[0].data).toMatchObject({ why: "reply", messageId: n, count: 2 });
  await say(r, `${at("everyone-here", "mọi người")} họp`, binh); expect(await notes(chi)).toMatchObject([{ data: { why: "everyone" } }]);
  // Not in a room that was made silent, and not somebody who can't see it.
  await chi.ops(["notification.clear", { ids: (await notes(chi)).map((x: any) => x.id) }], ["seat.set", { roomId: r, level: "none" }]); await say(r, at(C, "Chi")); expect(await notes(chi)).toEqual([]);
  const x = await mk("Riêng", { memberIds: [B] }), k = await say(x, `${at(C, "Chi")} ơi ${at(B, "Bình")}`); expect(await notes(chi)).toEqual([]); expect((await notes(binh)).some((q: any) => q.issueId === x)).toBe(true);
  await an.ops(["message.delete", { id: k }]); expect((await notes(binh)).some((q: any) => q.issueId === x)).toBe(false);
});

it("asks the group", async () => {
  const r = await mk("Chọn"), id = newId(), o = [{ id: "a", text: "Bún bò" }, { id: "b", text: "Phở" }], votes = async (c = an) => (await one(r, id, c)).poll.votes;
  await an.ops(["message.send", { id, roomId: r, poll: { q: "Trưa ăn gì?", opts: o } }]); expect((await room(r)).last).toMatchObject({ k: "poll", text: "Trưa ăn gì?" });
  await Promise.all([binh.ops(["poll.vote", { id, picks: ["a"] }]), chi.ops(["poll.vote", { id, picks: ["a"] }]), xem.ops(["poll.vote", { id, picks: ["b"] }])]);
  expect((await votes()).a.sort()).toEqual([B, C].sort()); await binh.ops(["poll.vote", { id, picks: ["b"] }]); expect(await votes()).toEqual({ a: [C], b: [X, B] }); await binh.ops(["poll.vote", { id, picks: [] }]); expect((await votes()).b).toEqual([X]);
  expect((await binh.try(["poll.vote", { id, picks: ["a", "b"] }])).status).toBe(400); expect((await binh.try(["poll.vote", { id, picks: ["z"] }])).status).toBe(404); expect((await binh.try(["poll.add", { id, option: { id: "c", text: "Cơm" } }])).status).toBe(403);
  expect((await binh.try(["poll.close", { id, closed: true }])).status).toBe(403); await an.ops(["poll.close", { id, closed: true }]); expect((await binh.try(["poll.vote", { id, picks: ["a"] }])).body.error).toBe("closed"); await an.ops(["poll.close", { id, closed: false }]); await binh.ops(["poll.vote", { id, picks: ["a"] }]);
  for (const bad of [{ opts: [o[0]] }, { opts: [o[0], { id: "a", text: "Khác" }] }, { opts: [o[0], { id: "b", text: "bun bo" }] }, { opts: o, ends: Date.now() - 1 }]) expect((await an.try(["message.send", { id: newId(), roomId: r, poll: { q: "x", ...bad } }])).status).toBe(400);
  // Open to new choices, several at once, and over at a set time.
  const p = newId(); await an.ops(["message.send", { id: p, roomId: r, body: "góp ý nha", poll: { q: "Tên?", opts: o, multi: true, add: true, ends: Date.now() + 1200 } }]);
  await binh.ops(["poll.add", { id: p, option: { id: "c", text: "Cơm tấm" } }], ["poll.vote", { id: p, picks: ["a", "c"] }]); expect((await binh.try(["poll.add", { id: p, option: { id: "d", text: "com tam" } }])).body.error).toBe("same"); expect((await one(r, p)).poll).toMatchObject({ opts: [...o, { id: "c", text: "Cơm tấm", by: B }], votes: { a: [B], c: [B] } });
  await rest(1250); expect((await chi.try(["poll.vote", { id: p, picks: ["a"] }])).body.error).toBe("closed"); await an.ops(["poll.close", { id: p, closed: false }]); await chi.ops(["poll.vote", { id: p, picks: ["a"] }]);
});

it("keeps a secret vote secret", async () => {
  const r = await mk("Kín đáo"), id = newId(), a = await live(an), c = await live(chi);
  await an.ops(["message.send", { id, roomId: r, poll: { q: "Ai trễ nhất?", opts: [{ id: "a", text: "An" }, { id: "b", text: "Bình" }], anon: true, multi: true, add: true } }]);
  await binh.ops(["poll.vote", { id, picks: ["a", "b"] }]); await chi.ops(["poll.vote", { id, picks: ["a"] }]); await binh.ops(["poll.add", { id, option: { id: "c", text: "Chi" } }]);
  const v = (await one(r, id, chi)).poll; expect(v.votes).toEqual({ a: ["someone-001", C], b: ["someone-001"] }); expect(v.opts[2].by).toBeNull();
  await rest(); for (const w of [a, c]) { const l = w.heard.filter((m) => m.t === "delta" && m.changes.some((x: any) => x.id === id && x.v.poll.votes.a)); expect(l.length).toBeGreaterThan(0); for (const m of l) { expect(JSON.stringify(m)).not.toContain(B); } }
  expect(JSON.stringify((await an.get("export")).body.data.message.find((m: any) => m.id === id))).not.toContain(B); a.ws.close(); c.ws.close();
});

it("carries files, and takes them along when a message goes", async () => {
  const r = await mk("Ảnh"), up = async (c: Client, name: string) => { const id = newId(), b = new TextEncoder().encode("chữ " + name); await c.post("files", { id, name, size: b.length, kind: "file" }); expect((await c.raw("PUT", `files/${id}/0`, b)).status).toBe(200); expect((await c.post(`files/${id}/done`)).status).toBe(200); return id; };
  const f = await up(an, "ghi-chu.txt"), id = await say(r, `xem ![ghi-chu.txt](file:${f})`); expect((await one(r, id)).files).toMatchObject([{ id: f, name: "ghi-chu.txt", issueId: r }]);
  const only = await say(r, `![a.txt](file:${await up(an, "a.txt")})`); expect((await room(r)).last).toMatchObject({ id: only, k: "file", text: "a.txt" });
  expect((await binh.get(`room/${r}/files`)).body.map((x: any) => x.n)).toEqual([2, 1]);
  // Somebody else's file that is nowhere yet is not mine to show.
  expect((await one(r, await say(r, `![x](file:${await up(an, "x.txt")})`, binh))).files).toEqual([]);
  // Passed on to another room, it outlives the first message; otherwise it goes with it.
  const r2 = await mk("Ảnh 2"), to = await say(r2, `![ghi-chu.txt](file:${f})`, binh, { fwd: A }); expect(await one(r2, to)).toMatchObject({ fwd: A, files: [{ id: f }] });
  await an.ops(["message.delete", { id }], ["message.delete", { id: only }]); const all = (await an.get("export")).body.data.file; expect(all.find((x: any) => x.id === f)).toMatchObject({ deletedAt: null }); expect(all.find((x: any) => x.name === "a.txt").deletedAt).toBeGreaterThan(0);
  await an.ops(["room.delete", { id: r }]); expect((await an.get("room/" + r)).status).toBe(404);
});

it("checks current room access to a chat file, and keeps it until its last live reference", async () => {
  const r = await mk("Private file", { memberIds: [B] }), r2 = await mk("Forwarded privately", { memberIds: [C] }, binh);
  const f = newId(), data = new TextEncoder().encode("private text");
  await an.post("files", { id: f, name: "secret.txt", size: data.length, kind: "file" });
  expect((await an.raw("PUT", `files/${f}/0`, data)).status).toBe(200);
  expect((await an.post(`files/${f}/done`)).status).toBe(200);
  expect((await binh.get("files/" + f)).status).toBe(404);
  const text = `![secret.txt](file:${f})`, a = await say(r, text), b = await say(r, text);
  expect((await binh.get("files/" + f)).status).toBe(200);
  expect((await chi.get("files/" + f)).status).toBe(404);
  expect((await xem.raw("HEAD", "files/" + f)).status).toBe(404);
  await an.ops(["message.delete", { id: a }]);
  expect((await binh.get("files/" + f)).body).toBe("private text");
  // An already-populated pre-upgrade database acquires the same reference index on migration.
  for (const trigger of ["chatFile_insert", "chatFile_update", "chatFile_delete"]) await an.call("POST", "__test/sql", "DROP TRIGGER " + trigger);
  await an.call("POST", "__test/sql", "DROP TABLE chatFile");
  await an.call("POST", "__test/sql", "UPDATE schema SET version=version-1");
  expect((await an.get("__test/migrate")).status).toBe(200);
  expect((await binh.get("files/" + f)).status).toBe(200);
  expect((await chi.get("files/" + f)).status).toBe(404);
  const c = await say(r2, text, binh, { fwd: A });
  expect((await chi.get("files/" + f)).status).toBe(200);
  expect((await xem.get("files/" + f)).status).toBe(404);
  expect((await xem.get("export")).status).toBe(403);
  await an.ops(["room.update", { id: r, memberIds: [A] }]);
  // B still has an independent reference in r2. A loses access after deleting the final reference in r.
  expect((await binh.get("files/" + f)).status).toBe(200);
  await an.ops(["message.edit", { id: b, body: "removed the file" }]);
  expect((await an.raw("GET", "files/" + f, undefined, { "if-none-match": `"${f}"` })).status).toBe(404);
  expect((await chi.get("files/" + f)).status).toBe(200);
  expect((await an.get("export")).body.data.file.some((x: any) => x.id === f)).toBe(false);
  await binh.ops(["room.update", { id: r2, memberIds: [B] }]);
  expect((await chi.raw("GET", "files/" + f, undefined, { range: "bytes=0-2" })).status).toBe(404);
  await binh.ops(["message.delete", { id: c }]);
  expect((await binh.get("files/" + f)).status).toBe(404);
});

it("finds what was said", async () => {
  const r = await mk("Tìm"), a = await say(r, "Mua **đèn lồng** cho sự kiện"), b = await say(r, "đèn đường bị hỏng", binh); await an.ops(["issue.create", { id: newId(), title: "Sửa đèn bàn" }]);
  const got = async (q: string, c = an) => (await c.get(`search?q=${encodeURIComponent(q)}`)).body;
  expect((await got("den&chat".replace("&chat", "") + "")).every((x: any) => x.issueId)).toBe(true); expect((await an.get("search?q=den&chat")).body.filter((x: any) => x.roomId).map((x: any) => x.messageId)).toEqual([b, a]);
  expect((await an.get(`search?q=den long&room=${r}`)).body).toMatchObject([{ messageId: a, snippet: "Mua đèn lồng cho sự kiện", n: 1 }]);
  await an.ops(["message.edit", { id: a, body: "Mua pháo hoa" }]); await binh.ops(["message.delete", { id: b }]); expect((await an.get(`search?q=den&room=${r}`)).body).toEqual([]); expect((await an.get(`search?q=phao&room=${r}`)).body).toHaveLength(1);
  const id = newId(); await an.ops(["message.send", { id, roomId: r, poll: { q: "Màu nào?", opts: [{ id: "a", text: "Tím than" }, { id: "b", text: "Đỏ" }] } }]); expect((await an.get(`search?q=tim than&room=${r}`)).body[0].messageId).toBe(id);
});

it("comes back whole from a backup, and closed rooms outlive a file that leaves them out", async () => {
  const r = await mk("Giữ"), m = await say(r, "còn đây"), x = await mk("Của Bình", { memberIds: [C] }, binh), k = await say(x, "chỉ hai đứa", binh); await an.ops(["seat.set", { roomId: r, read: 1, star: true }]);
  const file = (await an.get("export")).body; expect(file.hidden).toContain(x);
  await an.ops(["message.edit", { id: m, body: "đã đổi" }]); await say(r, "sau đó"); await say(x, "tin mới hơn", chi);
  expect((await an.post("restore", file)).status).toBe(200);
  expect((await msgs(r)).map((v: any) => v.body)).toEqual(["còn đây"]); expect(await room(r)).toMatchObject({ n: 1 }); expect(await seat(r, A)).toMatchObject({ star: true, read: 1 });
  expect((await msgs(x, "", binh)).map((v: any) => v.body)).toEqual(["chỉ hai đứa", "tin mới hơn"]); expect((await binh.get("search?chat&q=hai dua")).body[0].messageId).toBe(k); expect((await binh.get("search?chat&q=con day")).body[0].messageId).toBe(m);
  for (const [n, v] of [["message", { poll: { q: 1 } }], ["room", { kind: "x" }], ["seat", { level: "x" }], ["message", { files: [1] }]] as [string, any][]) { const bad = structuredClone(file); Object.assign(bad.data[n].find((q: any) => !q.deletedAt), v); expect((await an.post("restore", bad)).body.error, n).toBe("bad_backup"); }
  // One from before there was chat.
  const old = structuredClone(file); for (const n of ["room", "message", "seat"]) delete old.data[n]; expect((await an.post("restore", old)).status).toBe(200); expect((await an.all()).room.map((q: any) => q.id)).not.toContain(r);
});
