import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { createHmac } from "node:crypto";
import WebSocket from "ws";
import { addDays, dateIn, newId } from "../src/shared/model";
const textDoc = (s: string) => s;
import { Client, invite, setup, startServer } from "./server";

let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, cam: Client, A: string, B: string, C: string, st: Record<string, any>;
const get = async (id: string, c = an) => (await c.all()).issue.find((i: any) => i.id === id);
const mk = async (title: string, over: any = {}, c = an) => { const id = newId(); await c.ops(["issue.create", { id, title, ...over }]); return id; };
const inbox = async (c: Client) => (await c.all()).notification;
beforeAll(async () => {
  s = await startServer(); an = await setup(s.url); binh = await invite(an, "Bình", "binh"); cam = await invite(an, "Cẩm", "cam");
  [A, B, C] = await Promise.all([an, binh, cam].map(async (c) => (await c.get("state")).body.me));
  st = Object.fromEntries((await an.all()).status.map((x: any) => [x.name, x]));
});
afterAll(() => s?.stop());

describe("issues", () => {
  it("numbers them in order, even when created at the same moment", async () => {
    await Promise.all(Array.from({ length: 12 }, (_, i) => mk("Song song " + i, {}, [an, binh, cam][i % 3])));
    const n = (await an.all()).issue.map((i: any) => i.number).sort((a: number, b: number) => a - b);
    expect(n).toEqual(Array.from({ length: 12 }, (_, i) => i + 1));
  });
  it("applies a repeated request once", async () => {
    const id = newId(), mid = newId(), body = { id: mid, ops: [{ op: "issue.create", args: { id, title: "Một lần" } }] };
    const r = await Promise.all([an.post("m", body), an.post("m", body), an.post("m", body)]);
    expect(r.every((x) => x.status === 200)).toBe(true);
    expect((await an.all()).issue.filter((i: any) => i.id === id)).toHaveLength(1);
  });
  it("undoes the whole request when one part fails", async () => {
    const id = newId(), before = (await an.all()).issue.length;
    expect((await an.try(["issue.create", { id, title: "ok" }], ["issue.update", { id: newId(), title: "x" }])).status).toBe(404);
    expect((await an.all()).issue).toHaveLength(before);
  });
  it("rejects bad input", async () => {
    const id = await mk("Kiểm tra");
    for (const a of [{ title: "" }, { title: "   " }, { title: "x".repeat(301) }, { priority: 9 }, { dueDate: "2026-02-30" }, { dueDate: "tomorrow" }, { estimate: -1 }, { statusId: "nope" }, { assigneeId: "nope" }, { projectId: "nope" }, { createdBy: B }, { number: 1 }, { sort: "'; DROP" }, { labelIds: "x" }])
      expect((await an.try(["issue.update", { id, ...a } as any])).status, JSON.stringify(a)).toBeGreaterThanOrEqual(400);
    expect((await an.post("m", { id: newId(), ops: [] })).status).toBe(400);
    expect((await an.post("m", { id: newId(), ops: [{ op: "constructor", args: {} }] })).body.error).toBe("unknown_op");
    expect((await an.raw("POST", "m", "{", { "content-type": "application/json" })).status).toBe(400);
  });
  it("keeps Vietnamese, emoji and very long words intact", async () => {
    const t = "Sửa lỗi hiển thị “ngã ở ngưỡng cửa” 🚣‍♀️ " + "x".repeat(200), id = await mk(t);
    expect((await get(id)).title).toBe(t);
  });
  it("tracks when work starts, finishes and reopens", async () => {
    const id = await mk("Dòng đời", { statusId: st["To do"].id });
    await an.ops(["issue.update", { id, statusId: st["In progress"].id }]);
    let i = await get(id); expect(i.startedAt).toBeTruthy(); expect(i.completedAt).toBeNull();
    await an.ops(["issue.update", { id, statusId: st.Done.id }]);
    i = await get(id); expect(i.completedAt).toBeTruthy();
    await an.ops(["issue.update", { id, statusId: st["To do"].id }]);
    expect((await get(id)).completedAt).toBeNull();
    const acts = (await an.get("issue/" + id)).body.changes.filter((c: any) => c.m === "activity").map((c: any) => c.v);
    expect(acts.filter((a: any) => a.kind === "statusId")).toHaveLength(0); // went back to where it began within three minutes
  });
  it("never loops parents", async () => {
    const [a, b, c] = [await mk("cha"), await mk("con"), await mk("cháu")];
    await an.ops(["issue.update", { id: b, parentId: a }], ["issue.update", { id: c, parentId: b }]);
    expect((await an.try(["issue.update", { id: a, parentId: c }])).body.error).toBe("loop");
    expect((await an.try(["issue.update", { id: a, parentId: a }])).body.error).toBe("loop");
  });
  it("keeps one label per group", async () => {
    const [g, x, y, z] = [newId(), newId(), newId(), newId()];
    await an.ops(["label.create", { id: g, name: "Mảng", color: "#111111", isGroup: true }], ["label.create", { id: x, name: "Godot", color: "#478cbf", groupId: g }], ["label.create", { id: y, name: "Blender", color: "#e87d0d", groupId: g }], ["label.create", { id: z, name: "gấp", color: "#ff0000" }]);
    const id = await mk("nhãn", { labelIds: [x, z, y, g] });
    expect((await get(id)).labelIds).toEqual([z, y]);
    expect((await an.try(["label.create", { id: newId(), name: "GODOT", color: "#000000", groupId: g }])).body.error).toBe("name_taken");
    await an.ops(["label.delete", { id: y }]);
    expect((await get(id)).labelIds).toEqual([z]);
  });
  it("keeps milestone and project together", async () => {
    const [p, q, m] = [newId(), newId(), newId()];
    await an.ops(["project.create", { id: p, name: "P", sort: "a0" }], ["project.create", { id: q, name: "Q", sort: "a1" }], ["milestone.create", { id: m, projectId: p, name: "M", sort: "a0" }]);
    const id = await mk("mốc", { milestoneId: m });
    expect(await get(id)).toMatchObject({ projectId: p, milestoneId: m });
    await an.ops(["issue.update", { id, projectId: q }]);
    expect(await get(id)).toMatchObject({ projectId: q, milestoneId: null });
    await an.ops(["issue.update", { id, milestoneId: m }]);
    expect((await get(id)).projectId).toBe(p);
    expect((await an.try(["project.update", { id: p, startDate: "2026-05-02", targetDate: "2026-05-01" }])).status).toBe(400);
    // An icon is an emoji, or one of the group's own as `:id:`.
    await an.ops(["project.update", { id: p, icon: `:${newId()}:` }], ["project.update", { id: q, icon: "👨‍👩‍👧‍👦" }]);
    expect((await an.try(["project.update", { id: p, icon: "x".repeat(61) }])).status).toBe(400);
    await an.ops(["project.delete", { id: p }]);
    expect(await get(id)).toMatchObject({ projectId: null, milestoneId: null });
  });
  it("trashes, restores and purges with everything attached", async () => {
    const id = await mk("rác"), kid = await mk("con", { parentId: id });
    await an.ops(["comment.create", { id: newId(), issueId: id, body: textDoc("tạm biệt nhé") }], ["issue.trash", { id }]);
    expect((await an.try(["issue.update", { id, title: "x" }])).body.error).toBe("trashed");
    await an.ops(["issue.restore", { id }]);
    expect((await get(id)).trashedAt).toBeNull();
    expect((await an.try(["issue.purge", { id }])).status).toBe(400);
    await an.ops(["issue.trash", { id }], ["issue.purge", { id }]);
    expect(await get(id)).toBeUndefined();
    expect((await get(kid)).parentId).toBeNull();
    expect((await an.get("search?q=tam biet nhe")).body).toHaveLength(0);
    for (const t of ["comment", "activity", "notification"]) expect((await an.call("POST", "__test/sql", `SELECT id FROM ${t} WHERE issueId='${id}'`)).body).toHaveLength(0);
  });
  it("moves issues when a status goes, and keeps one of each kind", async () => {
    const x = newId(); await an.ops(["status.create", { id: x, name: "Tạm", type: "started", color: "#123456", sort: "b0" }]);
    const id = await mk("đi đâu", { statusId: x });
    await an.ops(["status.delete", { id: x, moveTo: st["To do"].id }]);
    expect((await get(id)).statusId).toBe(st["To do"].id);
    expect((await an.try(["status.delete", { id: st.Done.id, moveTo: st["To do"].id }])).body.error).toBe("last");
  });
  it("edits 200 issues in one go", async () => {
    const ids = Array.from({ length: 200 }, () => newId());
    await an.ops(...ids.map((id, i) => ["issue.create", { id, title: "Loạt " + i }] as [string, any]));
    await an.ops(...ids.map((id) => ["issue.update", { id, priority: 1, statusId: st.Done.id }] as [string, any]));
    expect((await an.all()).issue.filter((i: any) => i.title.startsWith("Loạt") && i.priority === 1 && i.completedAt)).toHaveLength(200);
    await an.ops(...ids.map((id) => ["issue.trash", { id }] as [string, any]), ...ids.map((id) => ["issue.purge", { id }] as [string, any]));
  });
});

describe("texts", () => {
  it("warns instead of overwriting someone else's text, and keeps old versions", async () => {
    const id = await mk("mô tả");
    await an.ops(["issue.describe", { id, doc: textDoc("bản của An"), base: 0 }]);
    const r = await binh.try(["issue.describe", { id, doc: textDoc("bản của Bình"), base: 0 }]);
    expect(r).toMatchObject({ status: 409, body: { error: "conflict", version: 1, userId: A } });
    await binh.ops(["issue.describe", { id, doc: textDoc("bản của Bình"), base: 1 }]);
    await an.ops(["issue.describe", { id, doc: textDoc("An ghi đè"), base: 1, force: true }]);
    const h = (await an.get("history/" + id)).body;
    expect(h.map((x: any) => x.version)).toEqual([2, 1]);
    expect(h[1].doc).toEqual(textDoc("bản của An"));
  });
  it("cleans what goes in", async () => {
    const id = await mk("sạch"), read = async () => (await an.get("issue/" + id)).body.changes.find((c: any) => c.m === "description").v.doc;
    await an.ops(["issue.describe", { id, doc: "một\r\nhai\u0000\u001b[31m\tba  \n\n" }]); expect(await read()).toBe("một\nhai[31m\tba");
    for (const bad of [{ type: "doc" }, 5, ["x"], "a".repeat(210_000)]) expect((await an.try(["issue.describe", { id, doc: bad }])).status).toBe(400);
  });
  it("finds words without their accents, in titles, texts and comments", async () => {
    const id = await mk("Đèn biển ở hòn Nghệ");
    await an.ops(["issue.describe", { id, doc: textDoc("Người gác đèn quá lười biếng") }], ["comment.create", { id: newId(), issueId: id, body: textDoc("Cá mú nướng rồng") }]);
    for (const q of ["den bien", "ĐÈN", "luoi bie", "ca mu nuong", "nghệ"]) expect((await an.get("search?q=" + encodeURIComponent(q))).body.map((r: any) => r.issueId), q).toContain(id);
    expect((await an.get("search?q=" + encodeURIComponent("nuong rong"))).body[0].snippet).toContain("nướng rồng");
    for (const q of ["", "\"", "* OR (", "a\" OR \"b", "''"]) expect((await an.get("search?q=" + encodeURIComponent(q))).status).toBe(200);
  });
});

describe("comments and the inbox", () => {
  it("tells the right people, never the writer", async () => {
    const id = await mk("thông báo", { assigneeId: B }), c1 = newId();
    expect((await inbox(binh)).some((n: any) => n.issueId === id && n.kind === "assigned")).toBe(true);
    await binh.ops(["comment.create", { id: c1, issueId: id, body: `@[Cẩm](user:${C}) xem giúp` }]);
    expect((await inbox(cam)).find((n: any) => n.issueId === id)).toMatchObject({ kind: "mention", actorId: B });
    expect((await inbox(an)).find((n: any) => n.issueId === id)).toMatchObject({ kind: "comment" });
    expect((await inbox(binh)).filter((n: any) => n.issueId === id && n.kind === "comment")).toHaveLength(0);
    for (let i = 0; i < 3; i++) await binh.ops(["comment.create", { id: newId(), issueId: id, body: textDoc("nữa " + i) }]);
    const mine = (await inbox(an)).filter((n: any) => n.issueId === id && n.kind === "comment");
    expect(mine).toHaveLength(1); expect(mine[0].data.count).toBe(4);
    await binh.ops(["notification.read", { ids: [mine[0].id], read: true }]); // not theirs
    expect((await inbox(an)).find((n: any) => n.id === mine[0].id).readAt).toBeNull();
    await an.ops(["issue.subscribe", { id, on: false }], ["notification.clear", { ids: [mine[0].id] }]);
    await binh.ops(["comment.create", { id: newId(), issueId: id, body: textDoc("im lặng") }]);
    expect((await inbox(an)).filter((n: any) => n.issueId === id)).toHaveLength(0);
  });
  it("lets only the writer edit, and the writer or an admin delete", async () => {
    const id = await mk("quyền"), c = newId(), r = newId();
    await binh.ops(["comment.create", { id: c, issueId: id, body: textDoc("gốc") }]);
    await cam.ops(["comment.create", { id: r, issueId: id, parentId: c, body: textDoc("trả lời") }]);
    expect((await get(id)).commentCount).toBe(2);
    expect((await cam.try(["comment.update", { id: c, body: textDoc("phá") }])).status).toBe(403);
    expect((await an.try(["comment.update", { id: c, body: textDoc("phá") }])).status).toBe(403);
    expect((await cam.try(["comment.delete", { id: c }])).status).toBe(403);
    expect((await cam.try(["comment.create", { id: newId(), issueId: id, body: textDoc("  ") }])).body.error).toBe("empty");
    await cam.ops(["comment.react", { id: c, emoji: "🎉", on: true }], ["comment.react", { id: c, emoji: "🎉", on: true }]);
    expect((await cam.try(["comment.react", { id: c, emoji: "<b>", on: true }])).status).toBe(400);
    const v = (await an.get("issue/" + id)).body.changes.find((x: any) => x.id === c).v;
    expect(v.reactions).toEqual({ "🎉": [C] });
    // A settled talk folds for everyone, and an answer opens it again.
    expect((await cam.try(["comment.close", { id: r, on: true }])).body.error).toBe("bad_parent");
    await cam.ops(["comment.close", { id: c, on: true }]);
    const of = async (x: string) => (await an.get("issue/" + id)).body.changes.find((y: any) => y.id === x).v;
    expect(await of(c)).toMatchObject({ closedBy: C });
    expect((await of(c)).closedAt).toBeGreaterThan(0);
    await binh.ops(["comment.create", { id: newId(), issueId: id, parentId: r, body: textDoc("chưa xong") }]);
    expect(await of(c)).toMatchObject({ closedAt: null, closedBy: null });
    await an.ops(["comment.delete", { id: c }]);
    expect((await get(id)).commentCount).toBe(0);
  });
  it("says when nothing blocks an issue any more", async () => {
    const [b1, b2, t] = [await mk("chặn 1"), await mk("chặn 2"), await mk("chờ", { assigneeId: C })];
    await an.ops(["relation.create", { id: newId(), issueId: b1, relatedId: t, type: "blocks" }], ["relation.create", { id: newId(), issueId: b2, relatedId: t, type: "blocks" }]);
    await an.ops(["issue.update", { id: b1, statusId: st.Done.id }]);
    expect((await inbox(cam)).some((n: any) => n.kind === "blocked")).toBe(false);
    await an.ops(["issue.update", { id: b2, statusId: st.Done.id }]);
    expect((await inbox(cam)).some((n: any) => n.kind === "blocked" && n.issueId === t)).toBe(true);
    expect((await an.try(["relation.create", { id: newId(), issueId: t, relatedId: t, type: "blocks" }])).status).toBe(400);
  });
});

describe("private things stay private", () => {
  it("never sends one person's views, favourites or inbox to another", async () => {
    const v = newId(), id = await mk("yêu thích"), cfg = { layout: "list", groupBy: "none", sortBy: "due", filters: [], showDone: "all", showSub: true, showEmpty: false };
    await an.ops(["view.create", { id: v, name: "Riêng An", config: cfg, sort: "a0" }], ["favorite.set", { id: newId(), kind: "issue", targetId: id, on: true, sort: "a0" }]);
    let b = await binh.all(); expect(b.view).toHaveLength(0); expect(b.favorite).toHaveLength(0); expect(b.notification.every((n: any) => n.userId === B)).toBe(true);
    expect((await binh.try(["view.update", { id: v, name: "x" }])).status).toBe(403);
    expect((await binh.try(["favorite.set", { id: newId(), kind: "view", targetId: v, on: true, sort: "a0" }])).status).toBe(404);
    const seq = (await binh.get("bootstrap")).body.seq;
    await an.ops(["view.update", { id: v, shared: true }]);
    expect((await binh.get("bootstrap?since=" + seq)).body.delta.changes.find((c: any) => c.id === v).v.name).toBe("Riêng An");
    const seq2 = (await binh.get("bootstrap")).body.seq;
    await an.ops(["view.update", { id: v, shared: false }]);
    expect((await binh.get("bootstrap?since=" + seq2)).body.delta.changes.find((c: any) => c.id === v).v).toBeNull();
    const ex = (await binh.get("export")).body.data;
    expect(ex.view).toHaveLength(0); expect(ex.notification.every((n: any) => n.userId === B)).toBe(true);
    expect(JSON.stringify((await an.get("export")).body)).not.toMatch(/"salt"|"hash":"[\w-]{43}"/);
  });
});

describe("cycles", () => {
  const today = dateIn("Asia/Ho_Chi_Minh");
  it("refuses overlaps, and hands unfinished work on", async () => {
    const a = newId(); await an.ops(["cycle.create", { id: a, startDate: addDays(today, -20), endDate: addDays(today, -7) }]);
    expect((await an.try(["cycle.create", { id: newId(), startDate: addDays(today, -10) }])).body.error).toBe("overlap");
    expect((await an.try(["cycle.create", { id: newId(), startDate: today, endDate: addDays(today, -1) }])).status).toBe(400);
    const [x, y] = [await mk("xong", { cycleId: a, statusId: st.Done.id }), await mk("dở", { cycleId: a })];
    await an.ops(["cycle.complete", { id: a, moveTo: "next" }]);
    const d = await an.all(), nx = d.cycle.find((c: any) => c.id !== a);
    expect(d.cycle.find((c: any) => c.id === a).stats).toEqual({ total: 2, done: 1 });
    expect(nx.startDate).toBe(addDays(today, -6));
    expect((await get(x)).cycleId).toBe(a); expect((await get(y)).cycleId).toBe(nx.id);
    expect((await an.try(["cycle.complete", { id: a, moveTo: null }])).body.error).toBe("already");
  });
  it("does the same by itself each night when switched on, and reminds about due dates once a day", async () => {
    const due = await mk("tới hạn", { dueDate: today, assigneeId: B });
    await an.ops(["workspace.update", { cycleAuto: true, cycleWeeks: 1 }]);
    expect((await an.get("__test/alarm")).status).toBe(200);
    const open = (await an.all()).cycle.filter((c: any) => !c.completedAt).sort((a: any, b: any) => (a.startDate < b.startDate ? -1 : 1));
    expect(open[0].startDate <= today && open[0].endDate >= today).toBe(true);
    expect(open).toHaveLength(2);
    expect((await inbox(binh)).filter((n: any) => n.issueId === due && n.kind === "due")).toHaveLength(1);
    await an.get("__test/alarm");
    expect((await inbox(binh)).filter((n: any) => n.issueId === due && n.kind === "due")).toHaveLength(1);
  });
});

describe("live updates", () => {
  const open = (c: Client, seq: number | null = null) => new Promise<{ ws: WebSocket; got: any[]; wait: (f: (m: any) => boolean) => Promise<any> }>((ok, no) => {
    const ws = new WebSocket(s.url.replace("http", "ws") + "/api/ws", { headers: { authorization: "Bearer " + c.jar } }), got: any[] = [];
    ws.on("message", (d) => { if (String(d) !== "pong") got.push(JSON.parse(String(d))); });
    ws.on("open", () => { ws.send(JSON.stringify({ t: "hello", seq })); ok({ ws, got, wait: async (f) => { for (let i = 0; i < 100; i++) { const m = got.find(f); if (m) return m; await new Promise((r) => setTimeout(r, 30)); } throw new Error("nothing came: " + JSON.stringify(got).slice(0, 500)); } }); });
    ws.on("error", no);
  });
  it("reaches everyone at once, catches up after a break, shows who is here", async () => {
    const seq = (await binh.get("bootstrap")).body.seq, b = await open(binh, seq), c = await open(cam, seq);
    expect((await b.wait((m) => m.hello)).changes).toEqual([]);
    const id = await mk("trực tiếp", { assigneeId: C });
    const d = await b.wait((m) => m.changes?.some((x: any) => x.id === id));
    expect(d.changes.some((x: any) => x.m === "notification")).toBe(false);
    await c.wait((m) => m.changes?.some((x: any) => x.m === "notification" && x.v.issueId === id));
    b.ws.send(JSON.stringify({ t: "at", issue: id, edit: true }));
    await c.wait((m) => m.t === "presence" && m.people.some((p: any) => p.u === B && p.issues[0]?.edit));
    b.ws.close();
    await c.wait((m) => m.t === "presence" && c.got.indexOf(m) > 2 && !m.people.some((p: any) => p.u === B));
    await an.ops(["issue.update", { id, title: "đổi khi vắng" }]);
    const again = await open(binh, d.seq);
    expect((await again.wait((m) => m.hello)).changes.find((x: any) => x.id === id).v.title).toBe("đổi khi vắng");
    const far = await open(binh, 999999); await far.wait((m) => m.t === "resync");
    for (const x of [again, far, c]) x.ws.close();
  });
  it("needs a session and the right site, and ends with the session", async () => {
    await expect(open(new Client(s.url))).rejects.toThrow();
    const c2 = new Client(s.url); c2.jar = an.jar;
    await expect(new Promise((ok, no) => { const w = new WebSocket(s.url.replace("http", "ws") + "/api/ws", { headers: { cookie: an.jar } }); w.on("open", ok); w.on("error", no); })).rejects.toThrow();
    const t = new Client(s.url); await t.post("login", { handle: "cam", password: "con-thuyen-xanh-42" });
    const w = await open(t); const closed = new Promise<number>((r) => w.ws.on("close", (code) => r(code)));
    await t.post("logout");
    expect(await closed).toBe(4001);
  });
  it("survives junk", async () => {
    const w = await open(an); for (const j of ["{", "null", "[]", '{"t":"at","issue":{"a":1}}', '{"t":"hello","seq":"x"}']) w.ws.send(j);
    await w.wait((m) => m.t === "resync");
    w.ws.send("x".repeat(3000)); await new Promise((r) => w.ws.on("close", r));
    expect((await an.get("state")).status).toBe(200);
  });
});

describe("backups", () => {
  it("restores data, keeps accounts, and tells every open page", async () => {
    const id = await mk("quý giá"); await an.ops(["issue.describe", { id, doc: textDoc("nội dung quan trọng") }]);
    const n = (await an.all()).issue.length, bk = (await an.post("backups")).body;
    const late = await invite(an, "Muộn", "muon");
    await an.ops(["issue.trash", { id }], ["issue.purge", { id }]); await mk("sau đó");
    expect((await binh.post(`backups/${bk.id}/restore`)).status).toBe(403);
    expect((await an.post(`backups/${bk.id}/restore`)).status).toBe(200);
    const d = await an.all();
    expect(d.issue).toHaveLength(n); expect(d.issue.some((i: any) => i.id === id)).toBe(true);
    expect(d.user.some((u: any) => u.handle === "muon")).toBe(true);
    expect((await late.get("bootstrap")).status).toBe(200);
    expect((await an.get("search?q=noi dung quan")).body[0].issueId).toBe(id);
    const next = await mk("số mới"); const nums = (await an.all()).issue.map((i: any) => i.number); expect(new Set(nums).size).toBe(nums.length); expect(await get(next)).toBeTruthy();
    expect((await an.get("backups")).body.map((b: any) => b.kind)).toContain("before");
    const file = (await an.get("export")).body;
    expect(file.app).toBe("raftmates");
    expect((await an.post("restore", { ...file, app: "be" })).status, "backups from before the app got its name").toBe(200);
    expect((await an.post("restore", file)).status).toBe(200);
    for (const bad of [{}, { ...file, app: "x" }, { ...file, format: 9 }, { ...file, data: { ...file.data, issue: [{ id: "x" }] } }, { ...file, data: { ...file.data, status: [] } }]) expect((await an.post("restore", bad)).body.error).toBe("bad_backup");
    expect((await an.all()).issue.length).toBe(n + 1);
  });
});

describe("importing", () => {
  it("keeps numbers and dates, and carries on after the highest", async () => {
    const id = newId(), id2 = newId(), t = Date.UTC(2026, 0, 5);
    await an.ops(["issue.import", { id, title: "Cũ", number: 900, createdAt: t, statusId: st.Done.id, completedAt: t + 1000 }], ["issue.import", { id: id2, title: "Trùng số", number: 900 }]);
    expect(await get(id)).toMatchObject({ number: 900, createdAt: t, completedAt: t + 1000 });
    expect((await get(id2)).number).toBe(901);
    expect((await get(await mk("tiếp"))).number).toBe(902);
    expect((await binh.try(["issue.import", { id: newId(), title: "x" }])).status).toBe(403);
  });
});

describe("GitHub", () => {
  it("moves issues from signed calls only", async () => {
    const { github } = (await an.post("integrations", { github: true })).body, id = await mk("PR"), num = (await get(id)).number;
    const send = (ev: string, p: any, key = github) => { const b = JSON.stringify(p); return fetch(s.url + "/api/hooks/github", { method: "POST", body: b, headers: { "content-type": "application/json", "x-github-event": ev, "x-hub-signature-256": "sha256=" + createHmac("sha256", key).update(b).digest("hex") } }); };
    const pr = (over: any) => ({ action: "x", pull_request: { number: 7, title: "Thêm đèn", head: { ref: `an/be-${num}-den` }, state: "open", html_url: "https://github.com/a/b/pull/7", body: "", ...over }, repository: { full_name: "a/b", default_branch: "main" } });
    expect((await send("pull_request", pr({}), "wrong")).status).toBe(401);
    expect((await send("ping", { zen: 1 })).status).toBe(200);
    await send("pull_request", pr({}));
    expect((await get(id)).statusId).toBe(st["In progress"].id);
    await send("pull_request", pr({ state: "closed", merged: true }));
    expect((await get(id)).statusId).toBe(st.Done.id);
    const links = (await an.get("issue/" + id)).body.changes.filter((c: any) => c.m === "link"); expect(links).toHaveLength(1); expect(links[0].v.state).toBe("merged");
    const id2 = await mk("push"), n2 = (await get(id2)).number;
    await send("push", { ref: "refs/heads/dev", commits: [{ message: `Fixes BE-${n2}`, url: "https://github.com/a/b/commit/1" }], repository: { full_name: "a/b", default_branch: "main" } });
    expect((await get(id2)).completedAt).toBeNull();
    await send("push", { ref: "refs/heads/main", commits: [{ message: `Fixes BE-${n2}`, url: "https://github.com/a/b/commit/1" }], repository: { full_name: "a/b", default_branch: "main" } });
    expect((await get(id2)).completedAt).toBeTruthy();
    await an.post("integrations", { github: false });
    expect((await send("ping", {})).status).toBe(401);
  });
});
