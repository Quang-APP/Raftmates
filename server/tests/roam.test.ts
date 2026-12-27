import { afterAll, beforeAll, expect, it } from "vitest";
import { newId } from "../src/shared/model";
import { Client, PASS, invite, setup, startServer } from "./server";

/** One key, made in one place, works in every space its person is in, and in each with the rights the person has there. */
let s: Awaited<ReturnType<typeof startServer>>, an: Client, binh: Client, chi: Client, game: Client & { id: string }, blog: Client & { id: string }, key: string;
const make = async (c: Client, name: string, k: string) => { const r = await c.post("spaces", { name, key: k, lang: "en" }); return Object.assign(c.in(r.body), { id: r.body.id as string }); };
const enter = async (from: Client, c: Client, id: string, role = "member") => c.in((await c.post("spaces/join", { id, token: (await from.post("invites", { role })).body.token })).body);
const keyOf = async (c: Client, read = false) => (await c.post("agents", { name: "Máy", read })).body.token as string;
const rpc = async (k: string, method: string, params: object) => { const r = await fetch(s.url + "/mcp", { method: "POST", headers: { authorization: "Bearer " + k, "content-type": "application/json", accept: "application/json, text/event-stream" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }) }); const t = await r.text(); return { status: r.status, body: JSON.parse(t.match(/^data: (.*)$/m)?.[1] ?? t) as any }; };
const say = async (k: string, name: string, args: object = {}) => { const { body } = await rpc(k, "tools/call", { name, arguments: args }), r = body.result; return { bad: !r || !!r.isError, text: (r?.content[0].text ?? JSON.stringify(body)) as string }; };
const ask = async (k: string, name: string, args: object = {}) => { const r = await say(k, name, args); if (r.bad) throw new Error(r.text); try { return JSON.parse(r.text); } catch { return r.text; } };
const no = async (k: string, name: string, args: object, why: RegExp) => { const r = await say(k, name, args); expect(r.bad, r.text).toBe(true); expect(r.text).toMatch(why); };
const tools = async (k: string) => (await rpc(k, "tools/list", {})).body.result.tools as { name: string; inputSchema: any }[];
const titles = async (c: Client) => (await c.all()).issue.map((i: any) => i.title).sort();

beforeAll(async () => {
  s = await startServer(); an = await setup(s.url); binh = await invite(an, "Bình", "binh"); chi = await invite(an, "Chi", "chi", "viewer");
  key = await keyOf(an); // From before there was any space, as every key of 1.1.0 to 1.7.2.
}, 60_000);
afterAll(() => s?.stop());

it("asks for no space while there is only one group", async () => {
  expect((await tools(key)).every((t) => !t.inputSchema.properties?.space)).toBe(true); expect((await ask(key, "get_workspace")).spaces).toBeUndefined();
});
it("reaches every space of its person, also one made after the key", async () => {
  game = await make(an, "Game mới", "GA"); blog = await make(an, "Viết lách", "VL");
  expect((await tools(key)).every((t) => t.inputSchema.properties.space)).toBe(true);
  const w = await ask(key, "get_workspace"); expect(w.spaces).toEqual([{ name: w.group, issue_key: "BE", role: "owner", first: true }, { name: "Game mới", issue_key: "GA", role: "owner" }, { name: "Viết lách", issue_key: "VL", role: "owner" }]);
  expect(await ask(key, "get_workspace", { space: "game moi" })).toMatchObject({ group: "Game mới", issue_key: "GA", can_change: true });
  const [a, b, c] = [await ask(key, "create_issue", { title: "Nhóm đầu" }), await ask(key, "create_issue", { title: "Trong game", space: "Game mới", description: "Nhờ @an xem" }), await ask(key, "create_issue", { title: "Trong blog", space: "vl" })];
  expect([a.ref, b.ref, c.ref]).toEqual(["BE-1", "GA-1", "VL-1"]); expect(b.url).toBe(`${s.url}/s/${game.id}/issue/GA-1`);
  expect([await titles(an), await titles(game), await titles(blog)]).toEqual([["Nhóm đầu"], ["Trong game"], ["Trong blog"]]);
  // What it did there is signed with its name.
  await ask(key, "add_comment", { issue: "GA-1", text: "xong" }); expect((await game.get("issue/" + (await game.all()).issue[0].id)).body.changes.find((x: any) => x.m === "comment").v).toMatchObject({ via: "Máy", body: "xong" });
});
it("finds the space by a reference or a link", async () => {
  await ask(key, "update_issue", { issue: "GA-1", title: "Đổi theo mã" }); expect(await titles(game)).toEqual(["Đổi theo mã"]);
  await ask(key, "update_issue", { issue: `${s.url}/s/${blog.id}/issue/VL-1`, title: "Đổi theo link" }); expect(await titles(blog)).toEqual(["Đổi theo link"]);
  expect((await ask(key, "get_issue", { issue: `${s.url}/issue/BE-1` })).title).toBe("Nhóm đầu");
  const p = await ask(key, "save_page", { title: "Ý tưởng", text: "một", space: "GA" }); expect(p.url).toContain(`/s/${game.id}/page/`); expect((await ask(key, "get_page", { page: p.url })).text).toBe("một");
  await no(key, "link_issues", { issue: "GA-1", other: "VL-1", relation: "related_to" }, /different spaces/); await no(key, "get_issue", { issue: "ZZ-1" }, /no issue ZZ-1/); await no(key, "get_workspace", { space: "Không có" }, /No space is called.*Game mới.*Viết lách/);
  const up = await ask(key, "upload_file", { name: "a.png", space: "GA" }), url = up.run.match(/http\S+/)[0]; expect(url).toContain(`/api/~${game.id}/drop/`);
  const f = await (await fetch(url, { method: "PUT", body: new Uint8Array(40).fill(3) })).json() as any; expect((await game.raw("GET", "files/" + f.file)).status).toBe(200); expect((await an.get("files/" + f.file)).status).toBe(404);
});
it("has in each space the rights its person has there", async () => {
  const seen = await enter(game, binh, game.id, "viewer"), k = await keyOf(binh), eyes = await keyOf(binh, true); void seen;
  expect((await ask(k, "get_workspace")).spaces.map((x: any) => [x.name, x.role]).slice(1)).toEqual([["Game mới", "viewer"]]);
  await ask(k, "create_issue", { title: "Bình ở nhóm đầu" }); await no(k, "create_issue", { title: "x", space: "GA" }, /role in|role here is viewer|viewer/); await no(k, "save_status", { name: "x", kind: "todo" }, /member/);
  await ask(k, "add_comment", { issue: "GA-1", text: "ai xem cũng nói được" });
  // A space Bình is not in does not even show its name.
  const all = JSON.stringify([await ask(k, "get_workspace"), await say(k, "get_workspace", { space: "VL" }), await say(k, "get_issue", { issue: "VL-1" }), await say(k, "get_issue", { issue: `${s.url}/s/${blog.id}/issue/VL-1` }), await say(k, "list_issues", { space: blog.id })]);
  expect(all).not.toMatch(/Viết lách|theo link/); await no(k, "list_issues", { space: blog.id }, /No space/); await no(k, "get_issue", { issue: `${s.url}/s/${blog.id}/issue/VL-1` }, /not in/);
  // One that only reads, only reads everywhere.
  expect((await tools(eyes)).map((t) => t.name)).not.toContain("create_issue"); expect((await ask(eyes, "list_issues", { space: "GA" })).total).toBe(1); await no(eyes, "add_comment", { issue: "GA-1", text: "x" }, /./);
  // Who may only look at home can still work where they are a member.
  const c2 = await enter(game, chi, game.id); void c2; const kc = await keyOf(chi); await no(kc, "create_issue", { title: "x" }, /viewer/); expect((await ask(kc, "create_issue", { title: "Chi làm", space: "GA" })).ref).toMatch(/^GA-/);
});
it("loses a space at once when its person does", async () => {
  const k = await keyOf(chi), id = (await game.all()).user.find((u: any) => u.handle === "chi").id; expect((await ask(k, "list_issues", { space: "GA" })).total).toBeGreaterThan(0);
  await game.ops(["user.setActive", { id, active: false }]);
  expect(JSON.stringify((await ask(k, "get_workspace")).spaces)).not.toContain("Game mới"); await no(k, "list_issues", { space: "GA" }, /No space/); await no(k, "list_issues", { space: game.id }, /no longer/); await no(k, "get_issue", { issue: "GA-1" }, /no issue/);
  // And everything when the key goes.
  const l = (await an.get("agents")).body, own = l.find((x: any) => x.name === "Máy"); await an.call("DELETE", "agents/" + own.id); expect((await rpc(key, "tools/call", { name: "list_issues", arguments: { space: "GA" } })).status).toBe(401); key = await keyOf(an);
});
it("does not reach the spaces of somebody whose password was reset, until they are open again", async () => {
  const em = await invite(an, "Em", "em"), g = await make(em, "Nhật ký", "NK"), id = (await em.get("bootstrap")).body.me; await g.ops(["issue.create", { id: newId(), title: "Rất riêng" }]);
  const t = (await an.post("resets", { userId: id })).body.token, thief = new Client(s.url); await thief.post("reset", { token: t, password: "ke-trom-mat-khau" });
  const k = await keyOf(thief), all = JSON.stringify([await ask(k, "get_workspace"), await say(k, "list_issues", { space: g.id }), await say(k, "get_issue", { issue: "NK-1" })]); expect(all).not.toMatch(/Nhật ký|Rất riêng/);
  await thief.post("spaces/open", { id: g.id, password: PASS }); expect((await ask(k, "list_issues", { space: "NK" })).total).toBe(1);
});
it("keeps one count of changes for all spaces, and says which space when two are alike", async () => {
  const again = await make(an, "Game mới", "GB"); await no(key, "list_issues", { space: "Game mới" }, /More than one.*id [0-9a-z]{16}/); expect((await ask(key, "list_issues", { space: again.id })).total).toBe(0); expect((await ask(key, "list_issues", { space: "GB" })).total).toBe(0);
  const r = await Promise.all(Array.from({ length: 130 }, (_, n) => say(key, "add_comment", { issue: n % 2 ? "GA-1" : "VL-1", text: "x" }))); expect(r.filter((x) => /changes a minute/.test(x.text)).length).toBeGreaterThan(0);
});
