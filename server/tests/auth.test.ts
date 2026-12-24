import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { newId } from "../src/shared/model";
import { Client, PASS, invite, setup, startServer } from "./server";

let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, vi: Client;
beforeAll(async () => { s = await startServer(); }); afterAll(() => s?.stop());

describe("first run", () => {
  it("is closed until set up, and needs the right key", async () => {
    const c = new Client(s.url);
    expect((await c.get("state")).body).toMatchObject({ setup: false, me: null });
    expect((await c.get("bootstrap")).status).toBe(401);
    const base = { workspace: "X", issueKey: "X", name: "A", handle: "aa", password: PASS };
    expect((await c.post("setup", { ...base, key: "wrong" })).body.error).toBe("bad_key");
    expect((await c.post("setup", { ...base })).body.error).toBe("bad_key");
    for (const [over, err] of [[{ password: "short" }, "weak_password"], [{ password: "password123" }, "weak_password"], [{ password: "aaaaaaaaaaaaa" }, "weak_password"], [{ handle: "A B" }, "bad_handle"], [{ name: " " }, "bad_name"], [{ issueKey: "1A" }, "bad_key_prefix"], [{ workspace: "" }, "bad_name"]] as const)
      expect((await c.post("setup", { ...base, key: "test-setup-key", ...over })).body.error).toBe(err);
    an = await setup(s.url);
    expect((await c.post("setup", { ...base, key: "test-setup-key" })).body.error).toBe("ready");
  });
  it("stores no password, token or cookie in readable form", async () => {
    const dump = JSON.stringify([await an.call("POST", "__test/sql", "SELECT * FROM cred"), await an.call("POST", "__test/sql", "SELECT * FROM session")]);
    expect(dump).not.toContain(PASS);
    expect(dump).not.toContain(an.jar);
  });
});

describe("invites", () => {
  it("lets one person in per one-person link", async () => {
    const token = (await an.post("invites", { role: "member" })).body.token;
    expect((await new Client(s.url).post("token/check", { token, kind: "invite" })).body).toEqual({ workspace: "Nhóm Bè", by: "An", role: "member" });
    const [x, y] = [new Client(s.url), new Client(s.url)];
    const r = await Promise.all([x.post("join", { token, name: "Bình", handle: "binh", password: PASS }), y.post("join", { token, name: "Khác", handle: "khac", password: PASS })]);
    expect(r.map((q) => q.status).sort()).toEqual([200, 404]);
    binh = r[0].status === 200 ? x : y;
    if (r[0].status !== 200) { await an.ops(["user.setActive", { id: r[1].body.me, active: false }]); binh = await invite(an, "Bình", "binh"); }
    expect((await new Client(s.url).post("token/check", { token, kind: "invite" })).status).toBe(404);
  });
  it("refuses taken names, bad tokens and revoked links", async () => {
    const token = (await an.post("invites", { role: "viewer" })).body.token, c = new Client(s.url);
    expect((await c.post("join", { token, name: "B", handle: "BINH", password: PASS })).body.error).toBe("handle_taken");
    expect((await c.post("join", { token: "x".repeat(32), name: "B", handle: "bb", password: PASS })).body.error).toBe("bad_link");
    expect((await c.post("join", { token: { a: 1 }, name: "B", handle: "bb", password: PASS })).status).toBe(404);
    const l = (await an.get("invites")).body;
    expect(l).toHaveLength(1);
    expect(JSON.stringify(l)).not.toContain(token);
    await an.call("DELETE", "invites/" + l[0].id);
    expect((await c.post("join", { token, name: "B", handle: "bb", password: PASS })).body.error).toBe("bad_link");
    vi = await invite(an, "Vi", "vi", "viewer");
  });
  it("only admins invite, and only the owner invites admins", async () => {
    expect((await binh.post("invites", {})).status).toBe(403);
    expect((await binh.get("invites")).status).toBe(403);
    const ad = await invite(an, "Dung", "dung", "admin");
    expect((await ad.post("invites", { role: "admin" })).status).toBe(403);
    expect((await ad.post("invites", { role: "member" })).status).toBe(200);
    expect((await an.post("invites", { role: "owner" })).status).toBe(400);
  });
});

describe("signing in", () => {
  it("works with any letter case, and says the same for a wrong name and a wrong password", async () => {
    const c = new Client(s.url);
    expect((await c.post("login", { handle: " @AN ", password: PASS })).status).toBe(200);
    const a = await new Client(s.url).post("login", { handle: "an", password: "nope-nope-nope" }), b = await new Client(s.url).post("login", { handle: "nobody", password: "nope-nope-nope" });
    expect(a.status).toBe(401); expect(a.body).toEqual(b.body);
  });
  it("sets no cookie, so no website can act for anyone", async () => {
    const r = await new Client(s.url).raw("POST", "login", { handle: "an", password: PASS }); expect(r.headers.get("set-cookie")).toBeNull();
    const { token } = await r.json() as any; expect(token).toMatch(/^[\w-]{40,}$/);
    expect((await fetch(s.url + "/api/bootstrap", { headers: { cookie: "__Host-be=" + token } })).status).toBe(401);
    expect((await fetch(s.url + "/api/bootstrap", { headers: { authorization: "Bearer x" + token } })).status).toBe(401);
    expect((await fetch(s.url + "/api/bootstrap", { headers: { authorization: "Bearer " + token } })).status).toBe(200);
  });
  it("slows down guessing", async () => {
    let last = 0;
    for (let i = 0; i < 12; i++) last = (await new Client(s.url).post("login", { handle: "vi", password: "guess-number-" + i })).status;
    expect(last).toBe(429);
    // The right password is held back too, or the wait would be pointless.
    expect((await new Client(s.url).post("login", { handle: "vi", password: PASS })).status).toBe(429);
    await an.call("POST", "__test/sql", "DELETE FROM attempt");
  });
  it("takes JSON only", async () => { expect((await an.raw("POST", "m", "id=1", { "content-type": "text/plain" })).status).toBe(415); });
  it("signs out one device and leaves the rest", async () => {
    const c = new Client(s.url);
    await c.post("login", { handle: "an", password: PASS });
    const old = c.jar;
    expect((await c.post("logout")).status).toBe(200);
    c.jar = old;
    expect((await c.get("bootstrap")).status).toBe(401);
    expect((await an.get("bootstrap")).status).toBe(200);
  });
  it("lists sessions and ends one from elsewhere", async () => {
    const c = new Client(s.url);
    await c.post("login", { handle: "binh", password: PASS });
    const l = (await binh.get("account")).body.sessions;
    expect(l.filter((x: any) => x.current)).toHaveLength(1);
    // Someone else's session can't be ended.
    const mine = (await an.get("account")).body.sessions.find((x: any) => x.current);
    await binh.call("DELETE", "session/" + mine.id);
    expect((await an.get("bootstrap")).status).toBe(200);
    await binh.call("DELETE", "session/" + l.find((x: any) => !x.current).id);
    expect((await c.get("bootstrap")).status).toBe(401);
  });
});

describe("passwords", () => {
  it("changes with the current one, and signs out the other devices", async () => {
    const c = new Client(s.url);
    await c.post("login", { handle: "binh", password: PASS });
    expect((await binh.post("password", { current: "wrong-wrong-1", next: "mat-khau-moi-9" })).body.error).toBe("wrong_password");
    expect((await binh.post("password", { current: PASS, next: "short" })).body.error).toBe("weak_password");
    expect((await binh.post("password", { current: PASS, next: "mat-khau-moi-9" })).status).toBe(200);
    expect((await binh.get("bootstrap")).status).toBe(200);
    expect((await c.get("bootstrap")).status).toBe(401);
    expect((await c.post("login", { handle: "binh", password: PASS })).status).toBe(401);
    expect((await c.post("login", { handle: "binh", password: "mat-khau-moi-9" })).status).toBe(200);
  });
  it("resets through a one-time link from an admin", async () => {
    const users = (await an.all()).user, id = (h: string) => users.find((u: any) => u.handle === h).id;
    expect((await binh.post("resets", { userId: id("vi") })).status).toBe(403);
    const dung = new Client(s.url); await dung.post("login", { handle: "dung", password: PASS });
    expect((await dung.post("resets", { userId: id("an") })).status).toBe(403);
    const { token } = (await dung.post("resets", { userId: id("binh") })).body, c = new Client(s.url);
    expect((await c.post("token/check", { token, kind: "reset" })).body).toEqual({ handle: "binh" });
    expect((await c.post("token/check", { token, kind: "invite" })).status).toBe(404);
    expect((await c.post("reset", { token, password: PASS })).status).toBe(200);
    expect((await binh.get("bootstrap")).status).toBe(401);
    expect((await new Client(s.url).post("reset", { token, password: PASS })).status).toBe(404);
    binh = c;
  });
  it("does not reopen with a used setup key", async () => {
    expect((await new Client(s.url).post("recover", { key: "test-setup-key", handle: "an", password: "hack-hack-hack-1" })).status).toBe(403);
    expect((await new Client(s.url).post("recover", { key: "nope" })).status).toBe(403);
    // A new key from the deploy script does (here: forget that this one was used).
    await an.call("POST", "__test/sql", "DELETE FROM meta WHERE k='usedKey'");
    const c = new Client(s.url);
    expect((await c.post("recover", { key: "test-setup-key" })).body.owners).toEqual([{ handle: "an", name: "An" }]);
    expect((await c.post("recover", { key: "test-setup-key", handle: "binh", password: "hack-hack-hack-1" })).status).toBe(404);
    expect((await c.post("recover", { key: "test-setup-key", handle: "an", password: PASS })).status).toBe(200);
    expect((await c.post("recover", { key: "test-setup-key", handle: "an", password: PASS })).status).toBe(403);
    an = c;
  });
});

describe("roles", () => {
  it("keeps one owner, and nobody rises by themselves", async () => {
    const users = (await an.all()).user, id = (h: string) => users.find((u: any) => u.handle === h).id;
    expect((await an.try(["user.setRole", { id: id("an"), role: "member" }])).body.error).toBe("last_owner");
    expect((await an.try(["user.setActive", { id: id("an"), active: false }])).body.error).toBe("self");
    expect((await binh.try(["user.setRole", { id: id("binh"), role: "admin" }])).status).toBe(403);
    const dung = new Client(s.url); await dung.post("login", { handle: "dung", password: PASS });
    expect((await dung.try(["user.setRole", { id: id("dung"), role: "owner" }])).status).toBe(403);
    expect((await dung.try(["user.setRole", { id: id("an"), role: "member" }])).status).toBe(403);
    expect((await dung.try(["user.setActive", { id: id("an"), active: false }])).status).toBe(403);
  });
  it("gives a read-only person exactly reading, commenting and their own things", async () => {
    vi = new Client(s.url); await vi.post("login", { handle: "vi", password: PASS });
    const i = newId(); await an.ops(["issue.create", { id: i, title: "Việc" }]);
    const st = (await an.all()).status[0].id, d = "hi";
    for (const op of [["issue.create", { id: newId(), title: "x" }], ["issue.update", { id: i, title: "x" }], ["issue.describe", { id: i, doc: d }], ["issue.trash", { id: i }], ["label.create", { id: newId(), name: "x", color: "#ffffff" }], ["project.create", { id: newId(), name: "x", sort: "a0" }], ["cycle.create", { id: newId(), startDate: "2026-01-01" }], ["status.update", { id: st, name: "x" }], ["workspace.update", { name: "x" }], ["issue.purge", { id: i }], ["issue.import", { id: newId(), title: "x" }]] as [string, any][])
      expect((await vi.try(op)).status, op[0]).toBe(403);
    expect((await vi.post("files", { id: newId(), kind: "image", size: 10, name: "a" })).status).toBe(403);
    expect((await vi.try(["comment.create", { id: newId(), issueId: i, body: d }])).status).toBe(200);
    for (const p of ["integrations", "backups", "invites"]) expect((await vi.get(p)).status, p).toBe(403);
    expect((await vi.get("export")).status).toBe(403);
    expect((await binh.post("restore", {})).status).toBe(403);
    for (const op of [["status.update", { id: st, name: "x" }], ["project.delete", { id: i }], ["issue.purge", { id: i }]] as [string, any][]) expect((await binh.try(op)).status).toBe(403);
  });
  it("shuts a removed person out at once", async () => {
    const id = (await vi.get("state")).body.me;
    await an.ops(["user.setActive", { id, active: false }]);
    expect((await vi.get("bootstrap")).status).toBe(401);
    expect((await new Client(s.url).post("login", { handle: "vi", password: PASS })).status).toBe(401);
    await an.ops(["user.setActive", { id, active: true }]);
    expect((await vi.get("bootstrap")).status).toBe(401);
  });
});
