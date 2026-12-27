import { afterAll, beforeAll, describe, expect, it } from "vitest";
import WebSocket from "ws";
import { newId } from "../src/shared/model";
import { Client, PASS, invite, setup, startServer } from "./server";

/** A space is a group of its own beside the first one. Nobody outside may reach anything in it, and the first group must not notice it is there. */
let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, chi: Client;
const rest = (ms: number) => new Promise((r) => setTimeout(r, ms));
const make = async (c: Client, name: string, key = "GA") => { const r = await c.post("spaces", { name, key, lang: "en" }); if (r.status !== 200) throw new Error(JSON.stringify(r)); return Object.assign(c.in(r.body), { id: r.body.id as string, me: r.body.me as string }); };
const mine = async (c: Client) => (await c.get("spaces")).body.spaces as { id: string; name: string; role: string; people: number; locked: boolean }[];
const link = async (c: Client, role = "member", uses = 1) => (await c.post("invites", { role, uses })).body.token as string;
const enter = async (c: Client, id: string, token: string) => { const r = await c.post("spaces/join", { id, token }); if (r.status !== 200) throw new Error(JSON.stringify(r)); return c.in(r.body); };
const bytes = (n: number, x: number) => { const b = new Uint8Array(n).fill(x); b.set([0x89, 0x50, 0x4e, 0x47]); return b; };
async function upload(c: Client, id: string, b: Uint8Array, kind = "image") {
  const r = [await c.post("files", { id, kind, size: b.length, name: "a.png" }), await c.call("PUT", `files/${id}/0`, b), await c.post(`files/${id}/done`)];
  return r.map((x) => x.status);
}
async function live(c: Client) {
  const ws = new WebSocket(s.url.replace("http", "ws") + c.api + "ws", { headers: { authorization: "Bearer " + c.jar } }), heard: any[] = [], raw: Buffer[] = [];
  let shut = 0;
  ws.on("message", (d, bin) => { if (bin) raw.push(d as Buffer); else heard.push(JSON.parse(String(d))); }); ws.on("close", (n) => { shut = n; });
  await new Promise((r, e) => { ws.on("open", r); ws.on("error", e); ws.on("unexpected-response", (_q, m) => e(new Error("refused " + m.statusCode))); });
  return { ws, heard, raw, /** The number the server closed with. */ shut: () => shut || ((ws as any)._closeCode as number), send: (x: unknown) => ws.send(JSON.stringify(x)) };
}
const agent = (key: string, name: string, args: object = {}) => fetch(s.url + "/mcp", { method: "POST", headers: { authorization: "Bearer " + key, "content-type": "application/json", accept: "application/json, text/event-stream" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/call", params: { name, arguments: args } }) }).then(async (r) => ({ status: r.status, text: await r.text() }));

beforeAll(async () => {
  s = await startServer(); an = await setup(s.url); [binh, chi] = [await invite(an, "Bình", "binh"), await invite(an, "Chi", "chi", "viewer")];
  await an.ops(["issue.create", { id: newId(), title: "Bí mật của nhóm chính" }]);
}, 60_000);
afterAll(() => s?.stop());

describe("a space of its own", () => {
  it("begins empty, with nobody but the one who made it, and leaves the first group as it was", async () => {
    const before = await an.all(), g = await make(an, "Game mới");
    expect(g.id).toMatch(/^[0-9a-z]{16}$/);
    const a = await g.all();
    expect(a.user).toHaveLength(1); expect(a.user[0]).toMatchObject({ name: "An", handle: "an", role: "owner" }); expect(a.issue).toHaveLength(0); expect(a.project).toHaveLength(0); expect(a.room).toHaveLength(0);
    expect(a.workspace[0]).toMatchObject({ name: "Game mới", key: "GA" }); expect(a.status).toHaveLength(6);
    expect(await an.all()).toEqual(before);
    expect(await mine(an)).toMatchObject([{ id: g.id, name: "Game mới", role: "owner", people: 1, locked: false }]);
    expect(await mine(binh)).toEqual([]);
    // Numbers begin anew, and what is made in one is in no way in the other, not even under the same id.
    const id = newId(); await g.ops(["issue.create", { id, title: "Con bò" }]); await an.ops(["issue.create", { id, title: "Cái bè" }]);
    expect((await g.all()).issue.map((x: any) => [x.number, x.title])).toEqual([[1, "Con bò"]]);
    expect((await an.all()).issue.map((x: any) => x.title)).not.toContain("Con bò");
    await g.ops(["issue.update", { id, title: "Con bò sữa" }]); expect((await an.all()).issue.find((x: any) => x.id === id).title).toBe("Cái bè");
  });
  it("asks for a good name and code, and only members make one", async () => {
    expect((await an.post("spaces", { name: " ", key: "GA" })).body.error).toBe("bad_name");
    expect((await an.post("spaces", { name: "X", key: "1A" })).body.error).toBe("bad_key_prefix");
    expect((await chi.post("spaces", { name: "X", key: "GA" })).status).toBe(403);
    expect((await new Client(s.url).post("spaces", { name: "X", key: "GA" })).status).toBe(401);
  });
});

describe("closed to everybody outside", () => {
  let g: Awaited<ReturnType<typeof make>>, issue: string, file: string, room: string, key: string, backup: string, page: string;
  beforeAll(async () => {
    g = await make(binh, "Kín"); issue = newId(); file = newId(); room = newId(); page = newId();
    await g.ops(["issue.create", { id: issue, title: "Zebra trong không gian kín" }], ["room.create", { id: room, name: "Nói nhỏ" }], ["message.send", { id: newId(), roomId: room, body: "zebra nói nhỏ" }], ["page.create", { id: page, title: "Zebra", sort: "a0", doc: "zebra ở đây" }]);
    expect(await upload(g, file, bytes(3000, 7))).toEqual([200, 200, 200]);
    await g.ops(["file.attach", { id: file, issueId: issue }]);
    key = (await g.post("agents", { name: "Máy" })).body.token; backup = (await g.post("backups")).body.id;
  });
  it("opens nothing with a session of the first group, nor the other way round", async () => {
    const paths: [string, string, unknown?][] = [
      ["GET", "bootstrap"], ["GET", "bootstrap?since=0"], ["GET", "issue/" + issue], ["GET", "page/" + page], ["GET", "history/" + issue], ["GET", "room/" + room], ["GET", `room/${room}/files`], ["GET", "search?q=zebra&chat&pages"], ["GET", "account"], ["GET", "agents"], ["GET", "invites"], ["GET", "storage"], ["GET", "export"],
      ["GET", "backups"], ["GET", "integrations"], ["GET", "spaces"], ["GET", "files/" + file], ["GET", `files/${file}/parts`], ["GET", "preview?u=https://example.com"], ["POST", "m", { id: newId(), ops: [{ op: "issue.create", args: { id: newId(), title: "x" } }] }], ["POST", "invites", {}], ["POST", "resets", { userId: g.me }], ["POST", "agents", { name: "x" }],
      ["POST", "files", { id: newId(), kind: "image", size: 5, name: "x" }], ["PUT", `files/${file}/0`, bytes(3000, 1)], ["POST", "backups", {}], ["POST", `backups/${backup}/restore`, {}], ["POST", "restore", {}], ["POST", "storage/purge", {}], ["POST", "integrations", { github: true }], ["POST", "password", { current: PASS, next: "x".repeat(12) }], ["POST", "leave", {}], ["POST", "close", { name: "Kín" }],
      ["POST", "spaces", { name: "x", key: "X" }], ["POST", "spaces/open", { id: "main" }], ["POST", "logout", {}],
    ];
    // An owns the first group; Bình is a member there and owns the space. Neither session is worth anything at the other door.
    for (const [who, api] of [[an, g.api], [binh, g.api], [new Client(s.url), g.api], [g, "/api/"]] as const) {
      const c = new Client(s.url); c.jar = who.jar; c.api = api;
      for (const [m, p, b] of paths) { const r = await c.call(m, p, b); expect([p, r.status]).toEqual([p, 401]); expect(JSON.stringify(r.body).toLowerCase()).not.toContain("zebra"); }
      await expect(live(c)).rejects.toThrow("refused 401");
    }
    expect((await binh.get("account")).status).toBe(200); expect((await g.get("account")).status).toBe(200);
  });
  it("is in no answer of the first group", async () => {
    for (const p of ["bootstrap", "export", "search?q=zebra&chat&pages", "account", "agents", "invites", "backups", "storage"]) { const t = JSON.stringify((await an.get(p)).body); expect([p, /zebra|Kín/i.test(t), t.includes(g.id)]).toEqual([p, false, false]); }
    for (const p of [`issue/${issue}`, `page/${page}`, `room/${room}`, `files/${file}`]) expect((await an.get(p)).status).toBe(404);
    expect(await mine(an)).not.toContainEqual(expect.objectContaining({ id: g.id }));
    for (const c of [an, chi]) { expect((await c.post("spaces/open", { id: g.id })).status).toBe(404); expect((await c.post("spaces/join", { id: g.id, token: "x".repeat(32) })).body.error).toBe("bad_link"); }
    // The first group's own invitation and reset are nothing here.
    const t = await link(an); expect((await chi.post("spaces/join", { id: g.id, token: t })).body.error).toBe("bad_link");
    const out = new Client(s.url); out.api = g.api; expect((await out.post("join", { token: t, name: "X", handle: "xx", password: PASS })).body.error).toBe("bad_link");
    for (const h of ["an", "chi"]) expect((await out.post("login", { handle: h, password: PASS })).body.error).toBe("wrong_login");
  });
  it("keeps files of the same number apart", async () => {
    expect(await upload(an, file, bytes(3000, 9))).toEqual([200, 200, 200]);
    const [a, b] = [await an.raw("GET", "files/" + file), await g.raw("GET", "files/" + file)].map(async (r) => new Uint8Array(await r.arrayBuffer())[100]);
    expect([await a, await b]).toEqual([9, 7]);
  });
  it("keeps agents to the space of their key", async () => {
    const own = (await an.post("agents", { name: "Máy" })).body.token;
    expect(key).toMatch(new RegExp(`^rms_${g.id}_`)); expect(own).toMatch(/^rm_/);
    const [x, y] = [await agent(key, "list_issues", { query: "zebra" }), await agent(own, "list_issues", { query: "zebra" })];
    expect(x.status).toBe(200); expect(x.text).toContain("Zebra"); expect((await agent(key, "get_issue", { issue: `${s.url}/s/${g.id}/issue/GA-1` })).text).toContain(`/s/${g.id}/issue/GA-1`); expect(y.status).toBe(200); expect(y.text).not.toContain("Zebra");
    // The secret part alone, or with another space in front, is no key.
    const secret = key.slice(21); for (const k of ["rm_" + secret, "rms_" + "a".repeat(16) + "_" + secret, own.replace("rm_", `rms_${g.id}_`)]) expect([401, 404]).toContain((await agent(k, "list_issues", { query: "zebra" })).status);
    const up = await agent(key, "upload_file", { name: "a.png" }), url = up.text.match(/https?:\/\/[^\s"\\]+\/drop\/[\w-]+/)![0]; expect(url).toContain(`/api/~${g.id}/drop/`);
    expect((await fetch(url.replace(`/~${g.id}`, ""), { method: "PUT", body: bytes(50, 1) })).status).toBe(404);
    const d = await (await fetch(url, { method: "PUT", body: bytes(50, 3) })).json() as any; expect((await g.raw("GET", "files/" + d.file)).status).toBe(200); expect((await an.get("files/" + d.file)).status).toBe(404);
  });
  it("tells news, calls and packets only to its own people", async () => {
    const [a, b, x] = [await live(an), await live(g), await live(binh)]; for (const w of [a, b, x]) w.send({ t: "hello", seq: 0 }); await rest(200);
    const r2 = newId(); await an.ops(["room.create", { id: r2, name: "Nhóm chính nói" }]); await g.ops(["message.send", { id: newId(), roomId: room, body: "zebra lần nữa" }]);
    b.send({ t: "call", room, leg: "ggggg1" }); a.send({ t: "call", room: r2, leg: "aaaaa1" }); x.send({ t: "call", room, leg: "xxxxx1" }); await rest(200);
    a.send({ t: "sig", to: "ggggg1", d: "psst" }); const to = Buffer.from("ggggg1"), n = Buffer.alloc(4); n.writeUInt32BE(1); a.ws.send(Buffer.concat([Buffer.from([1, 6]), to, n, Buffer.from("!")])); await rest(300);
    expect(JSON.stringify(a.heard) + JSON.stringify(x.heard)).not.toMatch(/zebra|ggggg1/i); expect(x.heard.some((m) => m.t === "no" && m.why === "gone")).toBe(true);
    expect(JSON.stringify(b.heard)).not.toMatch(/Nhóm chính nói|aaaaa1|psst/); expect(b.raw).toHaveLength(0); expect(b.heard.at(-1).calls[0].who).toHaveLength(1);
    for (const w of [a, b, x]) w.ws.close();
  });
  it("answers made-up addresses without keeping anything", async () => {
    const c = new Client(s.url); c.jar = an.jar; c.api = `/api/~${"z".repeat(16)}/`;
    for (const p of ["state", "bootstrap", "export"]) expect((await c.get(p)).status).toBe(404); expect((await c.post("setup", { key: "test-setup-key", workspace: "X", issueKey: "X", name: "A", handle: "aa", password: PASS })).status).toBe(404); expect((await c.get("files/" + file)).status).toBe(401);
    expect((await an.post("spaces/join", { id: "z".repeat(16), token: "x".repeat(32) })).status).toBe(404); for (const id of ["../main", "", null, 5, "main"]) expect((await an.post("spaces/join", { id, token: "x".repeat(32) })).status).not.toBe(200);
    c.api = "/api/~short/"; expect((await c.get("state")).status).not.toBe(200);
  });
});

describe("people of a space", () => {
  it("come in with one press when they have an account, and with a new one when not", async () => {
    const g = await make(an, "Đội hai", "DH"), one = await link(g);
    const p = new Client(s.url); p.api = g.api; expect((await p.post("token/check", { token: one, kind: "invite" })).body).toEqual({ workspace: "Đội hai", by: "An", role: "member" });
    const b = await enter(binh, g.id, one); expect((await b.all()).user.map((u: any) => [u.name, u.role]).sort()).toEqual([["An", "owner"], ["Bình", "member"]]);
    expect((await mine(binh)).map((x) => x.name)).toContain("Đội hai"); expect((await chi.post("spaces/join", { id: g.id, token: one })).status).toBe(404);
    // Coming again costs no invitation.
    const two = await link(g); await enter(binh, g.id, two); expect((await b.all()).user).toHaveLength(2);
    // Two at once with a link for one.
    const three = [chi, new Client(s.url)]; three[1].api = g.api; const r = await Promise.all([chi.post("spaces/join", { id: g.id, token: two }), three[1].post("join", { token: two, name: "Dũng", handle: "dung", password: PASS })]); expect(r.map((x) => x.status).sort()).toEqual([200, 404]);
    // Somebody from outside knows this space and nothing else. The name "an" is taken here too, so it gets a number when An's namesake comes from elsewhere.
    const out = new Client(s.url); out.api = g.api; expect((await out.post("join", { token: await link(g), name: "An khác", handle: "an3", password: PASS })).status).toBe(200);
    expect((await out.get("spaces")).body).toEqual({ here: g.id, spaces: [] }); expect((await out.post("spaces/open", { id: "main" })).status).toBe(404); const old = new Client(s.url); expect((await old.post("login", { handle: "an3", password: PASS })).body.error).toBe("wrong_login");
    // They can make a space too, and be asked into the first group from there.
    const own = await make(out, "Riêng", "RI"); expect((await own.all()).user).toHaveLength(1); const m = await enter(out, "main", await link(an)); expect((await m.all()).user.map((u: any) => u.name)).toContain("An khác"); expect((await mine(out)).map((x) => x.id).sort()).toEqual([own.id, "main"].sort());
    expect((await out.post("spaces/join", { id: g.id, token: "x".repeat(32) })).body.error).toBe("already");
  });
  it("bring their picture and get a free name", async () => {
    const pic = newId(); expect(await upload(binh, pic, bytes(900, 5), "avatar")).toEqual([200, 200, 200]); await binh.ops(["user.updateMe", { avatarId: pic }]);
    const g = await make(an, "Có hình", "CH"), taken = new Client(s.url); taken.api = g.api; await taken.post("join", { token: await link(g), name: "Bình khác", handle: "binh", password: PASS });
    const b = await enter(binh, g.id, await link(g)), u = (await b.all()).user.find((x: any) => x.name === "Bình"); expect(u.handle).toBe("binh2"); expect(u.avatarId).toBeTruthy(); expect(u.avatarId).not.toBe(pic);
    expect(new Uint8Array(await (await b.raw("GET", "files/" + u.avatarId)).arrayBuffer())[50]).toBe(5); expect((await an.get("files/" + u.avatarId)).status).toBe(404);
  });
  it("are out at once when they are taken out, and come back as themselves", async () => {
    const g = await make(an, "Ra vào", "RV"), b = await enter(binh, g.id, await link(g)), id = (await b.get("bootstrap")).body.me, w = await live(b);
    await g.ops(["user.setActive", { id, active: false }]); await rest(500); expect(w.shut()).toBe(4001); expect((await b.get("bootstrap")).status).toBe(401);
    expect((await binh.post("spaces/open", { id: g.id })).body.error).toBe("not_in"); expect((await mine(binh)).some((x) => x.id === g.id)).toBe(false); expect((await binh.get("bootstrap")).status).toBe(200);
    const again = await enter(binh, g.id, await link(g, "viewer")); expect((await again.get("bootstrap")).body.me).toBe(id); expect((await again.try(["issue.create", { id: newId(), title: "x" }])).status).toBe(403);
    // By their own wish.
    expect((await again.post("leave")).status).toBe(200); expect((await again.get("bootstrap")).status).toBe(401); expect((await g.post("leave")).body.error).toBe("last_owner"); expect((await an.post("leave")).status).toBe(400);
  });
  it("stay in their space when the first group sends them away", async () => {
    const d = await invite(an, "Dương", "duong"), g = await make(d, "Của Dương", "CD"), id = (await d.get("bootstrap")).body.me; await an.ops(["user.setActive", { id, active: false }]);
    expect((await d.get("bootstrap")).status).toBe(401); expect((await g.get("bootstrap")).status).toBe(200); const c = new Client(s.url); c.api = g.api; expect((await c.post("login", { handle: "duong", password: PASS })).status).toBe(200); expect((await c.all()).user).toHaveLength(1);
  });
});

describe("one account, several doors", () => {
  it("ends what was opened from a computer that signs out, and moves with a new password", async () => {
    const e = await invite(an, "Em", "em"), g = await make(e, "Của Em", "CE"), pc = new Client(s.url); await pc.post("login", { handle: "em", password: PASS }); const there = pc.in((await pc.post("spaces/open", { id: g.id })).body);
    expect((await there.get("bootstrap")).status).toBe(200); await pc.post("logout"); expect((await there.get("bootstrap")).status).toBe(401); expect((await g.get("bootstrap")).status).toBe(200);
    await pc.post("login", { handle: "em", password: PASS }); const back = pc.in((await pc.post("spaces/open", { id: g.id })).body), next = "mat-khau-moi-77";
    expect((await e.post("password", { current: PASS, next })).status).toBe(200); expect((await back.get("bootstrap")).status).toBe(401); expect((await g.get("bootstrap")).status).toBe(200);
    const c = new Client(s.url); c.api = g.api; expect((await c.post("login", { handle: "em", password: PASS })).status).toBe(401); expect((await c.post("login", { handle: "em", password: next })).status).toBe(200);
    // Taking one computer off the list at home.
    await pc.post("login", { handle: "em", password: next }); const third = pc.in((await pc.post("spaces/open", { id: g.id })).body), l = (await e.get("account")).body.sessions.find((x: any) => !x.current); await e.call("DELETE", "session/" + l.id); expect((await third.get("bootstrap")).status).toBe(401);
  });
  it("does not open for whoever resets the password at home", async () => {
    const f = await invite(an, "Phúc", "phuc"), g = await make(f, "Nhật ký", "NK"), id = (await f.get("bootstrap")).body.me; await g.ops(["issue.create", { id: newId(), title: "Rất riêng" }]); const asked = await link(g);
    // An owns the first group and may give Phúc a new password there. That must not lead into Phúc's space.
    const t = (await an.post("resets", { userId: id })).body.token, thief = new Client(s.url); expect((await thief.post("reset", { token: t, password: "ke-trom-mat-khau" })).status).toBe(200);
    expect(await mine(thief)).toEqual([expect.objectContaining({ id: g.id, name: "", locked: true })]); expect(JSON.stringify(await mine(thief))).not.toContain("Nhật ký");
    expect((await thief.post("spaces/open", { id: g.id })).body.error).toBe("locked"); expect((await thief.post("spaces/open", { id: g.id, password: "ke-trom-mat-khau" })).body.error).toBe("wrong_password"); expect((await thief.post("spaces/join", { id: g.id, token: asked })).body.error).toBe("locked");
    await thief.post("password", { current: "ke-trom-mat-khau", next: "ke-trom-lan-hai" }); expect((await thief.post("spaces/open", { id: g.id, password: "ke-trom-lan-hai" })).body.error).toBe("wrong_password");
    const direct = new Client(s.url); direct.api = g.api; expect((await direct.post("login", { handle: "phuc", password: "ke-trom-lan-hai" })).status).toBe(401);
    // Phúc knows the old one.
    const r = await thief.post("spaces/open", { id: g.id, password: PASS }); expect(r.status).toBe(200); expect((await mine(thief))[0]).toMatchObject({ name: "Nhật ký", locked: false });
  });
  it("lets no old setup key into a space", async () => {
    const g = await make(an, "Khóa", "KH"), c = new Client(s.url); c.api = g.api; expect((await c.post("recover", { key: "test-setup-key" })).body.error).toBe("bad_key"); expect((await c.post("setup", { key: "test-setup-key" })).body.error).toBe("ready");
  });
  it("tells the other computers of a new space", async () => {
    const w = await live(binh), g = await make(binh, "Báo", "BA"); await rest(100); expect(w.heard).toContainEqual({ t: "spaces" }); const o = await live(an); await rest(50); await make(binh, "Báo hai", "BB"); await rest(100); expect(o.heard).not.toContainEqual({ t: "spaces" }); w.ws.close(); o.ws.close(); void g;
  });
});

describe("the end of a space", () => {
  it("takes everything away, for all, and only there", async () => {
    const g = await make(an, "Tạm", "TM"), b = await enter(binh, g.id, await link(g, "admin")), w = await live(b), f = newId(), keep = (await an.all()).issue.length; await upload(g, f, bytes(2000, 4)); await g.post("backups"); const key = (await g.post("agents", { name: "x" })).body.token;
    expect((await b.post("close", { name: "Tạm" })).status).toBe(403); expect((await g.post("close", { name: "tạm" })).body.error).toBe("wrong_name"); expect((await an.post("close", { name: "Nhóm Bè" })).status).toBe(403);
    expect((await g.post("close", { name: "Tạm" })).status).toBe(200); await rest(500); expect(w.shut()).toBe(4001);
    for (const c of [g, b]) for (const p of ["state", "bootstrap", "files/" + f]) expect([401, 404]).toContain((await c.get(p)).status); expect([401, 404]).toContain((await agent(key, "list_issues")).status);
    for (const c of [an, binh]) { expect((await mine(c)).some((x) => x.id === g.id)).toBe(false); expect((await c.post("spaces/open", { id: g.id })).status).toBe(404); }
    // Nothing is left of the bytes, and its room is free again.
    let left = 9; for (let i = 0; i < 60 && left; i++) { await rest(250); left = (await an.post("__test/left", { space: g.id, file: f })).body.left; } expect(left).toBe(0);
    expect((await an.all()).issue).toHaveLength(keep);
  }, 30_000);
  it("shares one limit among all, and has a most", async () => {
    const g = await make(an, "Đầy", "DA"), a0 = (await an.get("storage")).body; await upload(g, newId(), bytes(50_000, 1)); await g.post("files", { id: newId(), kind: "image", size: 10, name: "x" });
    expect((await an.get("storage")).body.cap).toBeLessThanOrEqual(a0.cap - 50_000); expect((await an.get("storage")).body.used).toBe(a0.used); expect((await an.get("storage")).body.today.requests).toBeGreaterThan(10);
    const h = await invite(an, "Hà", "ha"); let n = 0, r; for (; n < 12; n++) { r = await h.post("spaces", { name: "S" + n, key: "S" }); if (r.status !== 200) break; } expect(n).toBe(10); expect(r!.status).toBe(429);
  }, 40_000);
});
